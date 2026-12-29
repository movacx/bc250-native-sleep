// SPDX-License-Identifier: GPL-2.0-only
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::model::suspension::{
    ConfiguracionSuspension, EstadoParcheEfi, ModoSuspension, DIR_EJECUCION, DIR_ESTADO,
    RUTA_DMI_PLACA, RUTA_DROPIN_APAGAR,
};
use crate::repository::repositorioAcpi::{hibernacionAnunciada, s3Anunciado};
use crate::repository::repositorioArchivos::{
    cargarConfiguracion, esPlacaBc250, escribirAtomico, leerLimpio, registrarLog,
};
use crate::repository::repositorioCpu::{
    cambiarEstadoHilos, contarHilosPresentes, descubrirHilosExtra, parsearListaRangosCpu,
};
use crate::repository::repositorioEfivars::asegurarParcheDcBtc;
use crate::repository::repositorioKmod::{
    cargarBc250Pm, cargarGfxcsbSiNecesario, descargarModulo, escribirParametroBc250Pm,
    estaModuloCargado, recargarBc250Pm,
};
use crate::service::servicioPausa::{
    controlarPantallaGamescope, despertarPausa, entrarPausa, pausaActiva,
};

const RUTA_RELOJ_ACTUAL: &str = "/sys/devices/system/clocksource/clocksource0/current_clocksource";
const RUTA_RELOJES_DISP: &str = "/sys/devices/system/clocksource/clocksource0/available_clocksource";
const RUTA_DESVINCULAR_RELOJ: &str = "/sys/devices/system/clocksource/clocksource0/unbind_clocksource";
const RUTA_PM_ASYNC: &str = "/sys/power/pm_async";
const RUTA_FW_PATH: &str = "/sys/module/firmware_class/parameters/path";
const RUTA_ULTIMO_DESPERTAR: &str = "/run/bc250-native-sleep/ultimo-despertar";
const RUTA_LOCK: &str = "/run/bc250-native-sleep/sleep.lock";
const RUTA_CPUS_MUERTAS_S3: &str = "/var/lib/bc250-native-sleep/s3-dead-cpus";
const ENFRIAMIENTO_S3_SEGS: u64 = 180;
const PCI_GPU: &str = "0000:01:00.0";
const PCI_AUDIO: &str = "0000:01:00.1";
const MARCA_KMSG: &str = "bc250-native-sleep: mark for the kernel log";

struct CerrojoSuspension;

impl CerrojoSuspension {
    fn adquirir() -> Result<Self, String> {
        let _ = fs::create_dir_all(DIR_EJECUCION);
        let ruta = Path::new(RUTA_LOCK);
        if let Ok(raw) = fs::read_to_string(ruta) {
            if let Ok(pid) = raw.trim().parse::<u32>() {
                if pid != std::process::id() && Path::new(&format!("/proc/{pid}")).exists() {
                    return Err(format!("Ya hay una suspension en curso (PID {pid})."));
                }
            }
            let _ = fs::remove_file(ruta);
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(ruta)
            .map_err(|_| "Ya hay una suspension en curso.".to_string())?;
        let _ = writeln!(f, "{}", std::process::id());
        Ok(Self)
    }
}

impl Drop for CerrojoSuspension {
    fn drop(&mut self) {
        let _ = fs::remove_file(RUTA_LOCK);
    }
}

fn gpeS5Arg() -> &'static str {
    if Path::new(RUTA_DROPIN_APAGAR).exists() {
        "gpe_s5=1"
    } else {
        "gpe_s5=0"
    }
}

fn gpeS5Val() -> &'static str {
    if Path::new(RUTA_DROPIN_APAGAR).exists() {
        "1"
    } else {
        "0"
    }
}

pub fn ejecutarVerificacionArranque() -> Result<(), String> {
    if !esPlacaBc250(Path::new(RUTA_DMI_PLACA)) {
        return Ok(());
    }
    let _ = fs::create_dir_all(DIR_EJECUCION);

    // Si no tenemos nvme.poll_queues=1 en este boot, no debemos usar s3-dead-cpus
    // (apagar CPUs sin cola polled puede colgar el NVMe al despertar).
    let nvmePoll = fs::read_to_string("/proc/cmdline")
        .map(|s| s.split_whitespace().any(|t| t == "nvme.poll_queues=1"))
        .unwrap_or(false);
    if !nvmePoll && Path::new(RUTA_CPUS_MUERTAS_S3).exists() {
        registrarLog("Aviso: s3-dead-cpus presente sin nvme.poll_queues=1; se omitira hasta tener poll_queues=1.");
    }

    if pausaActiva() {
        let _ = despertarPausa();
    }

    match asegurarParcheDcBtc() {
        Ok(EstadoParcheEfi::ParcheadoRequiereReinicio) => {
            registrarLog("Se restauro CPU DC BTC (690 mV) en BIOS tras corte de corriente; S3 funcionara desde el proximo reinicio.");
            let _ = escribirAtomico(&Path::new(DIR_EJECUCION).join("reboot-required"), b"1\n");
        }
        Ok(EstadoParcheEfi::YaParcheado) => {
            let _ = fs::remove_file(Path::new(DIR_EJECUCION).join("reboot-required"));
        }
        Ok(EstadoParcheEfi::BiosNoSoportada) => {
            registrarLog("BIOS distinta de P3 detectada; se omite el parche DC BTC de AmdSetup.");
        }
        Ok(EstadoParcheEfi::NoEncontrado) => {
            registrarLog("No se encontro la variable AmdSetup en efivars.");
        }
        Err(err) => registrarLog(&format!("Aviso en verificacion efivars al arrancar: {err}")),
    }

    // En sistemas Ostree (Bazzite), asegurar que cualquier nueva entrada BLS generada
    // por rpm-ostree upgrade/kargs conserve `initrd /bc250-s3.cpio` para el próximo arranque.
    if Path::new("/run/ostree-booted").exists() {
        let _ = crate::service::servicioInstalacion::asegurarEntradasBlsOstree();
    }

    // Cargar bc250_pm en arranque con rwdt=0 (el watchdog solo se arma durante S3)
    // y gpe_s5 segun el modo de apagado elegido (evita encendidos espontaneos en S5 normal).
    let gpeS5 = gpeS5Arg();
    if let Err(err) = cargarBc250Pm(&["fch=1", "gpe=11", gpeS5, "rwdt=0"]) {
        registrarLog(&format!("Aviso al precargar bc250_pm en arranque: {err}"));
    } else {
        let _ = escribirParametroBc250Pm("fch", "1");
        let _ = escribirParametroBc250Pm("gpe", "11");
        let _ = escribirParametroBc250Pm("gpe_s5", gpeS5Val());
        let _ = escribirParametroBc250Pm("rwdt", "0");
    }
    Ok(())
}

pub fn armarDespertarUsb() {
    if let Ok(entradas) = fs::read_dir("/sys/bus/pci/devices") {
        for entrada in entradas.flatten() {
            let clase = leerLimpio(&entrada.path().join("class"));
            if clase.starts_with("0x0c03") {
                let rutaWake = entrada.path().join("power/wakeup");
                if leerLimpio(&rutaWake) != "enabled" {
                    let _ = fs::write(rutaWake, "enabled");
                }
            }
        }
    }
    if let Ok(entradas) = fs::read_dir("/sys/bus/usb/devices") {
        for entrada in entradas.flatten() {
            let rutaWake = entrada.path().join("power/wakeup");
            if rutaWake.exists() && leerLimpio(&rutaWake) != "enabled" {
                let _ = fs::write(rutaWake, "enabled");
            }
        }
    }
}

fn evitarHpetEnSuspension() -> Option<String> {
    let actual = leerLimpio(Path::new(RUTA_RELOJ_ACTUAL));
    if actual == "hpet" {
        let disponibles = leerLimpio(Path::new(RUTA_RELOJES_DISP));
        for candidato in ["tsc", "acpi_pm"] {
            if disponibles.split_whitespace().any(|c| c == candidato)
                && fs::write(RUTA_RELOJ_ACTUAL, candidato).is_ok()
            {
                break;
            }
        }
    }
    let _ = fs::write(RUTA_DESVINCULAR_RELOJ, "hpet");
    if actual == "hpet" { Some(actual) } else { None }
}

fn leerModoMemSleepActual() -> String {
    let raw = leerLimpio(Path::new("/sys/power/mem_sleep"));
    for tok in raw.split_whitespace() {
        if let Some(inner) = tok.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            return inner.to_string();
        }
    }
    String::new()
}

fn marcarLogKernel() {
    if let Ok(mut kmsg) = OpenOptions::new().write(true).open("/dev/kmsg") {
        let _ = writeln!(kmsg, "{MARCA_KMSG}");
    }
}

fn verificarAnilloGpu() -> bool {
    let Ok(out) = Command::new("dmesg").output() else {
        return true;
    };
    let texto = String::from_utf8_lossy(&out.stdout);
    let tramo = match texto.rfind(MARCA_KMSG) {
        Some(pos) => &texto[pos..],
        None => return true,
    };
    let fallo = tramo.lines().any(|l| {
        l.contains("IB test failed")
            || (l.contains("ring ") && l.contains("test failed"))
    });
    if fallo {
        registrarLog("ERROR CRITICO: amdgpu no recupero el anillo GFX tras despertar (ring/IB test failed).");
    }
    !fallo
}

fn repararColasNvme() {
    // Tras S3, el bloque blk-mq puede dejar colas NVMe inactivas aunque sus CPUs esten en linea.
    // Solo tocamos CPUs que esten confirmados en /sys/devices/system/cpu/online y nunca en offline/s3-dead-cpus.
    let enLinea = parsearListaRangosCpu(&leerLimpio(Path::new("/sys/devices/system/cpu/online")));
    let fueraLinea = parsearListaRangosCpu(&leerLimpio(Path::new("/sys/devices/system/cpu/offline")));
    let muertos = parsearListaRangosCpu(&leerLimpio(Path::new(RUTA_CPUS_MUERTAS_S3)));
    let Ok(bloques) = fs::read_dir("/sys/block") else {
        return;
    };
    for dev in bloques.flatten() {
        let nombre = dev.file_name().to_string_lossy().to_string();
        if !nombre.starts_with("nvme") {
            continue;
        }
        let mqDir = dev.path().join("mq");
        let Ok(colas) = fs::read_dir(&mqDir) else { continue };
        for cola in colas.flatten() {
            let lista = leerLimpio(&cola.path().join("cpu_list"));
            for tok in lista.split(',') {
                let cpuStr = tok.trim();
                let Ok(cpu) = cpuStr.parse::<u32>() else { continue };
                if cpu == 0
                    || !enLinea.contains(&cpu)
                    || fueraLinea.contains(&cpu)
                    || muertos.contains(&cpu)
                {
                    continue;
                }
                let rutaOnline = format!("/sys/devices/system/cpu/cpu{cpu}/online");
                if leerLimpio(Path::new(&rutaOnline)) == "1" {
                    let _ = fs::write(&rutaOnline, "0");
                    let _ = fs::write(&rutaOnline, "1");
                    break;
                }
            }
        }
    }
}

fn kickDisplayClock() {
    if escribirParametroBc250Pm("kick", "1").is_ok() {
        thread::sleep(Duration::from_millis(500));
    }
}

fn programarAlarmaPrueba() {
    let archivoAlarma = Path::new(DIR_EJECUCION).join("alarm");
    if let Ok(texto) = fs::read_to_string(&archivoAlarma) {
        let _ = fs::remove_file(&archivoAlarma);
        if let Ok(segundos) = texto.trim().parse::<u64>() {
            if segundos > 0 {
                let _ = fs::write("/sys/class/rtc/rtc0/wakealarm", "0");
                let _ = Command::new("rtcwake")
                    .args(["-m", "no", "-s", &segundos.to_string()])
                    .status();
            }
        }
    }
}

fn gestionarUnidades(unidades: &[String], accion: &str) -> Vec<String> {
    if unidades.is_empty() {
        return Vec::new();
    }
    if accion == "stop" {
        let salida = Command::new("systemctl")
            .arg("is-active")
            .args(unidades)
            .output();
        let activas: Vec<String> = match salida {
            Ok(o) => String::from_utf8_lossy(&o.stdout)
                .lines()
                .zip(unidades.iter())
                .filter(|(estado, _)| estado.trim() == "active")
                .map(|(_, u)| u.clone())
                .collect(),
            Err(_) => Vec::new(),
        };
        if !activas.is_empty() {
            let _ = Command::new("systemctl").arg("stop").args(&activas).status();
        }
        return activas;
    }
    if accion == "restart" {
        let salida = Command::new("systemctl")
            .arg("is-enabled")
            .args(unidades)
            .output();
        let habilitadas: Vec<String> = match salida {
            Ok(o) => String::from_utf8_lossy(&o.stdout)
                .lines()
                .zip(unidades.iter())
                .filter(|(estado, _)| estado.trim() == "enabled")
                .map(|(_, u)| u.clone())
                .collect(),
            Err(_) => Vec::new(),
        };
        if !habilitadas.is_empty() {
            let _ = Command::new("systemctl")
                .args(["restart", "--no-block"])
                .args(&habilitadas)
                .status();
        }
        return habilitadas;
    }
    Vec::new()
}

fn desarmarWatchdog() -> Result<(), String> {
    // 1. Apagar WDT_RUN directamente en el registro MMIO del southbridge via bc250_pm.
    let _ = escribirParametroBc250Pm("rwdt", "0");
    let _ = escribirParametroBc250Pm("wdt_stop", "1");

    // 2. Enviar Magic Close 'V' a /dev/watchdog para sincronizar el estado de sp5100_tco.
    if Path::new("/dev/watchdog").exists() {
        let mut f = OpenOptions::new()
            .write(true)
            .open("/dev/watchdog")
            .map_err(|e| format!("no se pudo abrir /dev/watchdog: {e}"))?;
        f.write_all(b"V")
            .map_err(|e| format!("no se pudo escribir Magic Close 'V' en /dev/watchdog: {e}"))?;
        let _ = f.flush();
    }
    Ok(())
}

fn ejecutarSuspensionS3(config: &ConfiguracionSuspension) -> Result<(), String> {
    if !s3Anunciado() {
        return Err("S3 (deep) no esta disponible en /sys/power/mem_sleep; se aborta para evitar cuelgue.".to_string());
    }
    if Path::new(DIR_EJECUCION).join("reboot-required").exists() {
        return Err("Se parcheo CPU DC BTC en este arranque; reinicie antes de usar S3.".to_string());
    }
    let saltarEnfriamiento = std::env::var("BC250_SKIP_COOLDOWN")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if !saltarEnfriamiento {
        if let Ok(raw) = fs::read_to_string(RUTA_ULTIMO_DESPERTAR) {
            if let Ok(previo) = raw.trim().parse::<u64>() {
                let ahora = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let transcurrido = ahora.saturating_sub(previo);
                if transcurrido < ENFRIAMIENTO_S3_SEGS {
                    let restante = ENFRIAMIENTO_S3_SEGS - transcurrido;
                    let msg = format!(
                        "Enfriamiento S3 activo: faltan {restante} s tras el ultimo despertar (evita cuelgue del firmware)."
                    );
                    registrarLog(&msg);
                    return Err(msg);
                }
            }
        }
    }

    let inicioPrep = Instant::now();
    let cfg = config;
    let tieneWatchdog = Path::new("/dev/watchdog").exists();
    let gpeS5 = gpeS5Arg();
    let mut args = vec!["fch=1", "gpe=11", gpeS5];
    if tieneWatchdog {
        args.push("rwdt=240");
    } else {
        args.push("rwdt=0");
    }
    cargarBc250Pm(&args)?;
    let _ = escribirParametroBc250Pm("fch", "1");
    let _ = escribirParametroBc250Pm("gpe", "11");
    let _ = escribirParametroBc250Pm("gpe_s5", gpeS5Val());
    let _ = escribirParametroBc250Pm("rwdt", if tieneWatchdog { "240" } else { "0" });

    let mut requiereDesvincularGpu = std::env::var("BC250_FORCE_UNBIND")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
        || Path::new("/etc/bc250-native-sleep/force-unbind").exists();
    if !requiereDesvincularGpu {
        match cargarGfxcsbSiNecesario() {
            Ok(true) => registrarLog("gfxcsb activo; se mantiene la sesion grafica viva durante S3."),
            Ok(false) => registrarLog("amdgpu moderno detectado (clear-state-always); sesion grafica intacta."),
            Err(motivo) => {
                registrarLog(&format!("Respaldo sin gfxcsb ({motivo}): desvinculando amdgpu para S3."));
                requiereDesvincularGpu = true;
            }
        }
    } else {
        registrarLog("Modo force-unbind activo: deteniendo sesion grafica y desvinculando amdgpu para S3.");
    }

    // Solo detener unidades del sistema si se va a desvincular amdgpu (modo viejo KEEP=0).
    let unidadesDetenidas = if requiereDesvincularGpu {
        let det = gestionarUnidades(&cfg.unidadesDetener, "stop");
        if !det.is_empty() {
            registrarLog(&format!("Servicios detenidos antes de S3 (unbind): {:?}", det));
        }
        det
    } else {
        Vec::new()
    };

    if requiereDesvincularGpu {
        let fwDir = Path::new("/var/lib/bc250-native-sleep/fw/amdgpu");
        let _ = fs::create_dir_all(fwDir);
        let discSrc = Path::new("/sys/kernel/debug/dri/0000:01:00.0/amdgpu_discovery");
        let discDst = fwDir.join("ip_discovery.bin");
        if let Ok(bytes) = fs::read(discSrc) {
            if !bytes.is_empty() {
                let _ = escribirAtomico(&discDst, &bytes);
            }
        }
        let _ = Command::new("systemctl").args(["stop", "display-manager.service"]).status();
        let _ = fs::write("/sys/bus/pci/drivers/snd_hda_intel/unbind", PCI_AUDIO);
        let _ = fs::write("/sys/bus/pci/drivers/amdgpu/unbind", PCI_GPU);
    }

    armarDespertarUsb();
    let pmAsyncPrevio = leerLimpio(Path::new(RUTA_PM_ASYNC));
    let _ = fs::write(RUTA_PM_ASYNC, "0");
    let relojPrevio = evitarHpetEnSuspension();

    // Desactivar hilos del 8-core unlock y los hilos aprendidos en s3-dead-cpus antes de S3
    // (protegido por nvme.poll_queues=1) para evitar 40 s de timeout del kernel al despertar.
    let nvmePoll = fs::read_to_string("/proc/cmdline")
        .map(|s| s.split_whitespace().any(|t| t == "nvme.poll_queues=1"))
        .unwrap_or(false);
    let mut hilosParaApagar = if contarHilosPresentes(Path::new("/sys/devices/system/cpu")) > 12 {
        descubrirHilosExtra(Path::new("/sys/devices/system/cpu"))
    } else {
        Vec::new()
    };
    if nvmePoll {
        for cpu in parsearListaRangosCpu(&leerLimpio(Path::new(RUTA_CPUS_MUERTAS_S3))) {
            if !hilosParaApagar.contains(&cpu) {
                hilosParaApagar.push(cpu);
            }
        }
    }
    hilosParaApagar.sort_unstable();
    let hilosApagados = if !hilosParaApagar.is_empty() {
        registrarLog(&format!(
            "Desactivando hilos no compatibles con S3 antes de dormir: {:?}",
            hilosParaApagar
        ));
        cambiarEstadoHilos(&hilosParaApagar, false)
    } else {
        Vec::new()
    };

    programarAlarmaPrueba();
    marcarLogKernel();
    let memSleepPrevio = leerModoMemSleepActual();
    let _ = fs::write("/sys/power/mem_sleep", "deep");
    let _ = Command::new("sync").status();
    registrarLog(&format!(
        "Entrando en suspension ACPI S3 (preparacion={} ms, hilos={})...",
        inicioPrep.elapsed().as_millis(),
        leerLimpio(Path::new("/sys/devices/system/cpu/online"))
    ));
    let inicioS3 = Instant::now();
    let resultado = fs::write("/sys/power/state", "mem");
    let duracionS3Ms = inicioS3.elapsed().as_millis();
    let inicioRetorno = Instant::now();

    if !pmAsyncPrevio.is_empty() {
        let _ = fs::write(RUTA_PM_ASYNC, &pmAsyncPrevio);
    }
    if !memSleepPrevio.is_empty() {
        let _ = fs::write("/sys/power/mem_sleep", &memSleepPrevio);
    }

    if let Err(err) = desarmarWatchdog() {
        registrarLog(&format!("ADVERTENCIA watchdog: {err}"));
    } else if tieneWatchdog {
        registrarLog("Watchdog de hardware desarmado (MMIO + Magic Close).");
    }

    if resultado.is_err() && !hilosApagados.is_empty() {
        let _ = cambiarEstadoHilos(&hilosApagados, true);
    } else if resultado.is_ok() {
        // Si el kernel dejo hilos offline tras S3 (timeout de 10 s cada uno), guardarlos para
        // desactivarlos antes de futuros S3 y mantener el despertar en ~6-12 s.
        let offlineTrasS3 = leerLimpio(Path::new("/sys/devices/system/cpu/offline"));
        if !offlineTrasS3.is_empty() {
            let _ = fs::create_dir_all(DIR_ESTADO);
            let _ = escribirAtomico(
                Path::new(RUTA_CPUS_MUERTAS_S3),
                format!("{offlineTrasS3}\n").as_bytes(),
            );
            registrarLog(&format!(
                "Hilos que no respondieron en S3 guardados ({offlineTrasS3}) para despertar rapido."
            ));
        }
    }

    repararColasNvme();

    let ahoraSegs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = escribirAtomico(Path::new(RUTA_ULTIMO_DESPERTAR), format!("{ahoraSegs}\n").as_bytes());
    registrarLog(&format!(
        "Regreso desde ACPI S3 (ok={}, tiempo={} ms, hilos={}).",
        resultado.is_ok(),
        duracionS3Ms,
        leerLimpio(Path::new("/sys/devices/system/cpu/online"))
    ));

    if requiereDesvincularGpu {
        let fwPathPrevio = leerLimpio(Path::new(RUTA_FW_PATH));
        let discoveryPrevio = leerLimpio(Path::new("/sys/module/bc250_pm/parameters/discovery"));
        let _ = fs::write(RUTA_FW_PATH, "/var/lib/bc250-native-sleep/fw");
        let _ = escribirParametroBc250Pm("discovery", "2");
        let _ = fs::write("/sys/bus/pci/drivers/snd_hda_intel/bind", PCI_AUDIO);
        let _ = fs::write("/sys/bus/pci/drivers/amdgpu/bind", PCI_GPU);
        let _ = fs::write(RUTA_FW_PATH, &fwPathPrevio);
        if !discoveryPrevio.is_empty() {
            let _ = escribirParametroBc250Pm("discovery", &discoveryPrevio);
        }
        kickDisplayClock();
        let _ = Command::new("systemctl")
            .args(["start", "--no-block", "display-manager.service"])
            .status();
    } else {
        kickDisplayClock();
        let _ = verificarAnilloGpu();
    }

    let pendientes: Vec<String> = unidadesDetenidas
        .into_iter()
        .filter(|u| !cfg.unidadesReiniciar.contains(u))
        .collect();
    if !pendientes.is_empty() {
        let _ = Command::new("systemctl")
            .args(["start", "--no-block"])
            .args(&pendientes)
            .status();
    }
    if let Some(previo) = relojPrevio {
        let _ = fs::write(RUTA_RELOJ_ACTUAL, previo);
    }
    let _ = gestionarUnidades(&cfg.unidadesReiniciar, "restart");
    descargarModulo("gfxcsb");
    registrarLog(&format!(
        "Post-retorno S3 completado en {} ms.",
        inicioRetorno.elapsed().as_millis()
    ));

    resultado.map_err(|e| format!("Fallo la suspension S3: {e}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoSwapHibernacion {
    pub rutaSwap: String,
    pub devMajMin: String,
    pub uuid: String,
    pub offset: String,
}

pub fn limpiarDispositivoBtrfs(fuente: &str) -> String {
    fuente
        .trim()
        .split('[')
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

pub fn parsearOffsetFilefrag(salida: &str) -> Option<String> {
    for linea in salida.lines() {
        let limpia = linea.trim();
        if !limpia.starts_with("0:") {
            continue;
        }
        let partes: Vec<&str> = limpia.split(':').collect();
        if partes.len() >= 3 {
            let campo = partes[2].trim();
            if let Some(inicio) = campo.split("..").next() {
                let num = inicio.trim();
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    return Some(num.to_string());
                }
            }
        }
    }
    None
}

fn obtenerMajMin(dispositivo: &str) -> Option<String> {
    let sal = Command::new("lsblk")
        .args(["-dno", "MAJ:MIN", dispositivo])
        .output()
        .ok()?;
    if !sal.status.success() {
        return None;
    }
    let val = String::from_utf8_lossy(&sal.stdout).trim().to_string();
    if val.is_empty() { None } else { Some(val) }
}

pub fn tieneSwapEnDisco() -> bool {
    fs::read_to_string("/proc/swaps")
        .map(|s| {
            s.lines().skip(1).any(|linea| {
                let ruta = linea.split_whitespace().next().unwrap_or("");
                !ruta.is_empty() && !ruta.contains("zram")
            })
        })
        .unwrap_or(false)
}

pub fn detectarSwapHibernacion() -> Option<InfoSwapHibernacion> {
    let swaps = fs::read_to_string("/proc/swaps").ok()?;
    for linea in swaps.lines().skip(1) {
        let mut partes = linea.split_whitespace();
        let Some(ruta) = partes.next() else { continue };
        let Some(tipo) = partes.next() else { continue };
        if ruta.contains("zram") {
            continue;
        }
        if tipo == "partition" {
            let devMajMin = obtenerMajMin(ruta)?;
            let uuid = Command::new("blkid")
                .args(["-s", "UUID", "-o", "value", ruta])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            return Some(InfoSwapHibernacion {
                rutaSwap: ruta.to_string(),
                devMajMin,
                uuid,
                offset: "0".to_string(),
            });
        }
        if tipo == "file" {
            let findmnt = Command::new("findmnt")
                .args(["-no", "FSTYPE,UUID,SOURCE", "-T", ruta])
                .output()
                .ok()?;
            if !findmnt.status.success() {
                continue;
            }
            let texto = String::from_utf8_lossy(&findmnt.stdout);
            let cols: Vec<&str> = texto.split_whitespace().collect();
            if cols.len() < 3 {
                continue;
            }
            let fstype = cols[0];
            let uuid = cols[1].to_string();
            let dev = limpiarDispositivoBtrfs(cols[2]);
            let devMajMin = obtenerMajMin(&dev)?;
            let offset = if fstype == "btrfs" {
                let btrfsOut = Command::new("btrfs")
                    .args(["inspect-internal", "map-swapfile", "-r", ruta])
                    .output()
                    .ok()?;
                if !btrfsOut.status.success() {
                    continue;
                }
                String::from_utf8_lossy(&btrfsOut.stdout).trim().to_string()
            } else {
                let ffOut = Command::new("filefrag").args(["-v", ruta]).output().ok()?;
                if !ffOut.status.success() {
                    continue;
                }
                parsearOffsetFilefrag(&String::from_utf8_lossy(&ffOut.stdout))?
            };
            if offset.is_empty() {
                continue;
            }
            return Some(InfoSwapHibernacion {
                rutaSwap: ruta.to_string(),
                devMajMin,
                uuid,
                offset,
            });
        }
    }
    None
}

fn memTotalBytes() -> Option<String> {
    let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
    for linea in meminfo.lines() {
        if let Some(resto) = linea.strip_prefix("MemTotal:") {
            if let Some(kbStr) = resto.split_whitespace().next() {
                if let Ok(kb) = kbStr.parse::<u64>() {
                    return Some((kb * 1024).to_string());
                }
            }
        }
    }
    None
}

fn ejecutarHibernacion(config: &ConfiguracionSuspension) -> Result<(), String> {
    if !hibernacionAnunciada() {
        return Err("La hibernacion (disk) no esta anunciada en /sys/power/state.".to_string());
    }
    let offline = leerLimpio(Path::new("/sys/devices/system/cpu/offline"));
    if !offline.is_empty() {
        return Err(format!(
            "Hay hilos CPU apagados tras un S3 previo ({offline}); hibernar en este estado puede colgar el firmware."
        ));
    }
    let swap = detectarSwapHibernacion().ok_or_else(|| {
        "No se encontro un swap en disco valido (particion o swapfile con resume_offset) para hibernar.".to_string()
    })?;

    let modoPrueba = std::env::var("BC250_HIBERNATE_TEST")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let inicioPrep = Instant::now();
    let _ = controlarPantallaGamescope(true);

    // Detener servicios que hablan con SMU/GPU/ventiladores antes de congelar la imagen S4.
    let unidadesDetenidas = gestionarUnidades(&config.unidadesDetener, "stop");
    if !unidadesDetenidas.is_empty() {
        registrarLog(&format!("S4: servicios detenidos antes de hibernar: {:?}", unidadesDetenidas));
    }

    // Descargar modulos SMU out-of-tree (bc250_memory inyecta payload en RAM del SMU que se pierde en S4).
    let mut modulosSmuDescargados = Vec::new();
    for modulo in ["bc250_memory", "bc250_vrm"] {
        if estaModuloCargado(modulo) {
            descargarModulo(modulo);
            if !estaModuloCargado(modulo) {
                modulosSmuDescargados.push(modulo);
            }
        }
    }
    if !modulosSmuDescargados.is_empty() {
        registrarLog(&format!(
            "S4: modulos SMU descargados temporalmente: {:?}",
            modulosSmuDescargados
        ));
    }

    armarDespertarUsb();
    let relojPrevio = evitarHpetEnSuspension();

    // En S4 bc250_pm debe correr solo con gpe=11 (fch=0, rwdt=0) para no interferir con la imagen S4.
    let _ = recargarBc250Pm(&["fch=0", "gpe=11", "gpe_s5=0", "rwdt=0"]);

    let _ = fs::write("/sys/power/resume_offset", &swap.offset);
    fs::write("/sys/power/resume", &swap.devMajMin)
        .map_err(|e| format!("El kernel rechazo /sys/power/resume={}: {e}", swap.devMajMin))?;

    let modoDisco = if modoPrueba {
        "test_resume"
    } else {
        config.modoDiscoHibernacion.comoTexto()
    };
    let _ = fs::write("/sys/power/disk", modoDisco);

    // Asegurar que systemd-sleep respete HibernateMode (platform o shutdown).
    if !modoPrueba {
        let _ = escribirAtomico(
            Path::new("/etc/systemd/sleep.conf.d/90-bc250-native-sleep.conf"),
            format!("[Sleep]\nHibernateMode={modoDisco}\n").as_bytes(),
        );
    }

    let imageSizePrevio = leerLimpio(Path::new("/sys/power/image_size"));
    if let Some(total) = memTotalBytes() {
        let _ = fs::write("/sys/power/image_size", total);
    }

    let _ = Command::new("sync").status();
    let _ = fs::write("/proc/sys/vm/drop_caches", "3");
    let _ = Command::new("sync").status();
    programarAlarmaPrueba();
    marcarLogKernel();

    registrarLog(&format!(
        "Entrando en hibernacion S4 (disk={modoDisco}) via {} (dev={} offset={}, preparacion={} ms)...",
        swap.rutaSwap,
        swap.devMajMin,
        swap.offset,
        inicioPrep.elapsed().as_millis()
    ));

    let inicioS4 = Instant::now();
    // En test_resume escribir directo a /sys/power/state; en S4 real usar systemd-sleep hibernate
    // (salvo que no exista el binario) para que configure HibernateLocation en EFI.
    let resultado: Result<(), String> = if modoPrueba || !Path::new("/usr/lib/systemd/systemd-sleep").is_file() {
        fs::write("/sys/power/state", "disk").map_err(|e| e.to_string())
    } else {
        match Command::new("/usr/lib/systemd/systemd-sleep")
            .arg("hibernate")
            .status()
        {
            Ok(st) if st.success() => Ok(()),
            Ok(st) => Err(format!("systemd-sleep hibernate devolvio {st}")),
            Err(e) => Err(format!("no se pudo ejecutar systemd-sleep: {e}")),
        }
    };
    let duracionMs = inicioS4.elapsed().as_millis();

    if !imageSizePrevio.is_empty() {
        let _ = fs::write("/sys/power/image_size", &imageSizePrevio);
    }

    // Restaurar bc250_pm en modo normal tras volver de S4 (rwdt=0).
    let gpeS5 = gpeS5Arg();
    let _ = recargarBc250Pm(&["fch=1", "gpe=11", gpeS5, "rwdt=0"]);

    // Recargar modulos SMU descargados antes de S4.
    for modulo in &modulosSmuDescargados {
        let _ = Command::new("modprobe").arg(modulo).status();
    }

    if let Some(previo) = relojPrevio {
        let _ = fs::write(RUTA_RELOJ_ACTUAL, previo);
    }

    let pendientes: Vec<String> = unidadesDetenidas
        .into_iter()
        .filter(|u| !config.unidadesReiniciar.contains(u))
        .collect();
    if !pendientes.is_empty() {
        let _ = Command::new("systemctl")
            .args(["start", "--no-block"])
            .args(&pendientes)
            .status();
    }

    if resultado.is_err() {
        let _ = controlarPantallaGamescope(false);
        return Err(format!(
            "Fallo la hibernacion S4: {}",
            resultado.unwrap_err()
        ));
    }

    kickDisplayClock();
    let _ = gestionarUnidades(&config.unidadesReiniciar, "restart");
    let _ = verificarAnilloGpu();
    let _ = controlarPantallaGamescope(false);
    thread::sleep(Duration::from_secs(1));
    kickDisplayClock();

    registrarLog(&format!(
        "Regreso exitoso desde hibernacion S4 (disk={modoDisco}, tiempo={} ms, hilos={}).",
        duracionMs,
        leerLimpio(Path::new("/sys/devices/system/cpu/online"))
    ));
    Ok(())
}

pub fn hibernarSistema() -> Result<(), String> {
    if !esPlacaBc250(Path::new(RUTA_DMI_PLACA)) {
        return Err("Esta placa no es una AMD BC-250.".to_string());
    }
    let _lock = CerrojoSuspension::adquirir()?;
    let config = cargarConfiguracion();
    ejecutarHibernacion(&config)
}

pub fn suspenderSistema() -> Result<(), String> {
    if !esPlacaBc250(Path::new(RUTA_DMI_PLACA)) {
        return Err("Esta placa no es una AMD BC-250.".to_string());
    }
    let _lock = CerrojoSuspension::adquirir()?;
    let config = cargarConfiguracion();
    match config.modo {
        ModoSuspension::Pausa => entrarPausa(&config),
        ModoSuspension::Hibernar => match ejecutarHibernacion(&config) {
            Ok(()) => Ok(()),
            Err(motivo) => {
                registrarLog(&format!(
                    "Hibernacion no usada ({motivo}); usando S3 como respaldo."
                ));
                ejecutarSuspensionS3(&config)
            }
        },
        ModoSuspension::S3 => ejecutarSuspensionS3(&config),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn limpia_subvolumen_btrfs_de_source() {
        assert_eq!(limpiarDispositivoBtrfs("/dev/nvme0n1p3[/root]"), "/dev/nvme0n1p3");
        assert_eq!(limpiarDispositivoBtrfs("/dev/nvme0n1p2"), "/dev/nvme0n1p2");
    }

    #[test]
    fn extrae_offset_fisico_de_filefrag() {
        let salida = "Filesystem type is: ef53\nFile size of /swapfile is 17179869184 (4194304 blocks of 4096 bytes)\n ext:     logical_offset:        physical_offset: length:   expected: flags:\n   0:        0..   32767:    1048576..   1081343:  32768:\n";
        assert_eq!(parsearOffsetFilefrag(salida), Some("1048576".to_string()));
    }
}
