// SPDX-License-Identifier: GPL-2.0-only
// Quick Pause ("Fake Sleep"): congela juegos Steam (SIGSTOP), silencia audio PipeWire,
// apaga la pantalla en gamescope, reduce ventiladores nct6687 con guarda termica (65 C)
// y despierta ante cualquier pulsacion o mediante `bc250-native-sleep wake`.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::model::suspension::{ConfiguracionSuspension, DIR_EJECUCION};
use crate::repository::repositorioArchivos::{escribirAtomico, leerLimpio, registrarLog};

const ARCHIVO_ESTADO_PAUSA: &str = "/run/bc250-native-sleep/pause-state.conf";
const TEMP_MAX_GUARDIA_C: f64 = 65.0;
const RPM_MIN_VENTILADOR: u32 = 300;
const DUTY_PARO_VENTILADOR: u8 = 12;

#[derive(Debug, Clone)]
struct InfoVentilador {
    hwmon: PathBuf,
    canal: u32,
    enablePrevio: u32,
    pwmPrevio: u32,
    rpmInicial: u32,
    ceroRpmEsperado: bool,
}

#[derive(Debug, Default)]
struct EstadoPausa {
    usuario: String,
    uid: u32,
    pids: Vec<i32>,
    muteadoPorNosotros: bool,
    sinkNombre: String,
    fanHwmon: String,
    fanCanal: u32,
    fanEnablePrevio: u32,
    fanPwmPrevio: u32,
}

pub fn pausaActiva() -> bool {
    Path::new(ARCHIVO_ESTADO_PAUSA).exists()
}

pub fn detectarUsuarioGamescope() -> Option<(String, u32)> {
    let entradas = fs::read_dir("/run/user").ok()?;
    for entrada in entradas.flatten() {
        let uidStr = entrada.file_name().to_string_lossy().to_string();
        let Ok(uid) = uidStr.parse::<u32>() else { continue };
        let sock = entrada.path().join("gamescope-0");
        let envFile = entrada.path().join("gamescope-environment");
        if sock.exists() || envFile.exists() {
            if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
                for linea in passwd.lines() {
                    let cols: Vec<&str> = linea.split(':').collect();
                    if cols.len() >= 3 && cols[2] == uidStr {
                        return Some((cols[0].to_string(), uid));
                    }
                }
            }
        }
    }
    None
}

fn ejecutarComoUsuario(usuario: &str, uid: u32, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("runuser");
    cmd.args(["-u", usuario, "--", "env"])
        .arg(format!("XDG_RUNTIME_DIR=/run/user/{uid}"))
        .arg("WAYLAND_DISPLAY=gamescope-0")
        .arg("DISPLAY=:0")
        .arg(format!("DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus"))
        .args(args);
    match cmd.output() {
        Ok(out) => {
            let texto = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
            .trim()
            .to_string();
            (out.status.success(), texto)
        }
        Err(e) => (false, e.to_string()),
    }
}

pub fn controlarPantallaGamescope(apagar: bool) -> bool {
    let Some((usuario, uid)) = detectarUsuarioGamescope() else {
        return false;
    };
    let val = if apagar { "1" } else { "0" };
    let (ok, _) = ejecutarComoUsuario(&usuario, uid, &["gamescopectl", "drm_sleep_external_screen", val]);
    ok
}

fn buscarProcesosJuegosSteam() -> Vec<i32> {
    let mut hijos: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    let mut raices: Vec<i32> = Vec::new();
    let Ok(entradas) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    for entrada in entradas.flatten() {
        let nombre = entrada.file_name().to_string_lossy().to_string();
        let Ok(pid) = nombre.parse::<i32>() else { continue };
        if let Ok(stat) = fs::read_to_string(entrada.path().join("stat")) {
            if let Some(pos) = stat.rfind(')') {
                let campos: Vec<&str> = stat[pos + 2..].split_whitespace().collect();
                if campos.len() >= 2 {
                    if let Ok(ppid) = campos[1].parse::<i32>() {
                        hijos.entry(ppid).or_default().push(pid);
                    }
                }
            }
        }
        if let Ok(raw) = fs::read(entrada.path().join("cmdline")) {
            let argv: Vec<String> = raw
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8_lossy(s).to_string())
                .collect();
            if argv.len() >= 3
                && Path::new(&argv[0]).file_name().and_then(|s| s.to_str()) == Some("reaper")
                && argv[1] == "SteamLaunch"
                && argv[2].starts_with("AppId=")
            {
                raices.push(pid);
            }
        }
    }
    let mut todos = BTreeSet::new();
    let mut pila = raices;
    while let Some(p) = pila.pop() {
        if todos.insert(p) {
            if let Some(sub) = hijos.get(&p) {
                pila.extend(sub.iter().copied());
            }
        }
    }
    todos.into_iter().collect()
}

fn enviarSenalPids(pids: &[i32], senal: &str) {
    if pids.is_empty() {
        return;
    }
    let mut cmd = Command::new("kill");
    cmd.arg(format!("-{senal}"));
    for p in pids {
        cmd.arg(p.to_string());
    }
    let _ = cmd.status();
}

fn leerTempMaximaDie() -> Option<f64> {
    let mut maxTemp: Option<f64> = None;
    let Ok(entradas) = fs::read_dir("/sys/class/hwmon") else {
        return None;
    };
    for entrada in entradas.flatten() {
        let nombre = leerLimpio(&entrada.path().join("name"));
        if matches!(nombre.as_str(), "k10temp" | "amdgpu") {
            if let Ok(mC) = leerLimpio(&entrada.path().join("temp1_input")).parse::<f64>() {
                let c = mC / 1000.0;
                maxTemp = Some(maxTemp.map_or(c, |m| m.max(c)));
            }
        }
    }
    maxTemp
}

fn detectarVentiladorNct() -> Option<InfoVentilador> {
    let entradas = fs::read_dir("/sys/class/hwmon").ok()?;
    for entrada in entradas.flatten() {
        let nombre = leerLimpio(&entrada.path().join("name"));
        if !matches!(nombre.as_str(), "nct6687" | "nct6686" | "nct6683") {
            continue;
        }
        for ch in 1..=8u32 {
            let rpmPath = entrada.path().join(format!("fan{ch}_input"));
            let enPath = entrada.path().join(format!("pwm{ch}_enable"));
            let pwmPath = entrada.path().join(format!("pwm{ch}"));
            let rpm = leerLimpio(&rpmPath).parse::<u32>().unwrap_or(0);
            if rpm == 0 || !enPath.exists() || !pwmPath.exists() {
                continue;
            }
            let enablePrevio = leerLimpio(&enPath).parse::<u32>().unwrap_or(2);
            let pwmPrevio = leerLimpio(&pwmPath).parse::<u32>().unwrap_or(128);
            return Some(InfoVentilador {
                hwmon: entrada.path(),
                canal: ch,
                enablePrevio,
                pwmPrevio,
                rpmInicial: rpm,
                ceroRpmEsperado: false,
            });
        }
    }
    None
}

fn restaurarVentilador(hwmon: &Path, canal: u32, enablePrevio: u32, pwmPrevio: u32) {
    if canal == 0 {
        return;
    }
    if enablePrevio == 1 {
        let _ = fs::write(hwmon.join(format!("pwm{canal}")), pwmPrevio.to_string());
    }
    let modo = if enablePrevio == 0 { 2 } else { enablePrevio };
    let _ = fs::write(hwmon.join(format!("pwm{canal}_enable")), modo.to_string());
}

fn guardarEstadoPausa(st: &EstadoPausa) {
    let pidsStr: Vec<String> = st.pids.iter().map(|p| p.to_string()).collect();
    let contenido = format!(
        "USER={}\nUID={}\nPIDS={}\nMUTED={}\nSINK={}\nFAN_HWMON={}\nFAN_CH={}\nFAN_ENABLE={}\nFAN_PWM={}\n",
        st.usuario,
        st.uid,
        pidsStr.join(","),
        if st.muteadoPorNosotros { "1" } else { "0" },
        st.sinkNombre,
        st.fanHwmon,
        st.fanCanal,
        st.fanEnablePrevio,
        st.fanPwmPrevio,
    );
    let _ = fs::create_dir_all(DIR_EJECUCION);
    let _ = escribirAtomico(Path::new(ARCHIVO_ESTADO_PAUSA), contenido.as_bytes());
}

fn cargarEstadoPausa() -> Option<EstadoPausa> {
    let texto = fs::read_to_string(ARCHIVO_ESTADO_PAUSA).ok()?;
    let mut st = EstadoPausa::default();
    for linea in texto.lines() {
        let Some((k, v)) = linea.split_once('=') else { continue };
        match k.trim() {
            "USER" => st.usuario = v.trim().to_string(),
            "UID" => st.uid = v.trim().parse().unwrap_or(1000),
            "PIDS" => {
                st.pids = v
                    .split(',')
                    .filter_map(|s| s.trim().parse::<i32>().ok())
                    .collect();
            }
            "MUTED" => st.muteadoPorNosotros = v.trim() == "1",
            "SINK" => st.sinkNombre = v.trim().to_string(),
            "FAN_HWMON" => st.fanHwmon = v.trim().to_string(),
            "FAN_CH" => st.fanCanal = v.trim().parse().unwrap_or(0),
            "FAN_ENABLE" => st.fanEnablePrevio = v.trim().parse().unwrap_or(2),
            "FAN_PWM" => st.fanPwmPrevio = v.trim().parse().unwrap_or(128),
            _ => {}
        }
    }
    Some(st)
}

fn esperarEventoEntradaOArchivo(detener: &Arc<AtomicBool>) {
    // Escucha eventos EV_KEY (value=1) en /dev/input/event* en modo no bloqueante
    // hasta que haya una pulsacion (tras 2 s de gracia) o alguien borre el estado con `wake`.
    let graciaHasta = Instant::now() + Duration::from_secs(2);
    let mut dispositivos: BTreeMap<String, fs::File> = BTreeMap::new();
    let mut ultimoEscaneo = Instant::now() - Duration::from_secs(5);
    let mut buf = [0u8; 24 * 16]; // struct input_event en x86_64 = 24 bytes

    while !detener.load(Ordering::Relaxed) && Path::new(ARCHIVO_ESTADO_PAUSA).exists() {
        if ultimoEscaneo.elapsed() >= Duration::from_secs(1) {
            ultimoEscaneo = Instant::now();
            if let Ok(entradas) = fs::read_dir("/dev/input") {
                for e in entradas.flatten() {
                    let nombre = e.file_name().to_string_lossy().to_string();
                    if !nombre.starts_with("event") || dispositivos.contains_key(&nombre) {
                        continue;
                    }
                    if let Ok(f) = OpenOptions::new()
                        .read(true)
                        .custom_flags(0o4000) // O_NONBLOCK en Linux
                        .open(e.path())
                    {
                        dispositivos.insert(nombre, f);
                    }
                }
            }
        }

        let mut eliminar = Vec::new();
        let mut pulsado = false;
        for (nombre, archivo) in &mut dispositivos {
            loop {
                match archivo.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut off = 0;
                        while off + 24 <= n {
                            let etype = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]);
                            let value = i32::from_ne_bytes([
                                buf[off + 20],
                                buf[off + 21],
                                buf[off + 22],
                                buf[off + 23],
                            ]);
                            if etype == 1 && value == 1 && Instant::now() >= graciaHasta {
                                pulsado = true;
                            }
                            off += 24;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => {
                        eliminar.push(nombre.clone());
                        break;
                    }
                }
            }
        }
        for k in eliminar {
            dispositivos.remove(&k);
        }
        if pulsado {
            registrarLog("Quick Pause: pulsacion detectada en /dev/input, despertando...");
            break;
        }
        thread::sleep(Duration::from_millis(80));
    }
}

pub fn entrarPausa(config: &ConfiguracionSuspension) -> Result<(), String> {
    if pausaActiva() {
        return Ok(());
    }
    let mut st = EstadoPausa::default();
    if let Some((usuario, uid)) = detectarUsuarioGamescope() {
        st.usuario = usuario;
        st.uid = uid;
    }

    if config.pausaCongelarJuego {
        let mut pids = buscarProcesosJuegosSteam();
        pids.sort_unstable_by(|a, b| b.cmp(a));
        enviarSenalPids(&pids, "STOP");
        st.pids = pids;
        if !st.pids.is_empty() {
            registrarLog(&format!(
                "Quick Pause: congelados {} procesos de juego (SIGSTOP).",
                st.pids.len()
            ));
        }
    }

    if config.pausaMutearAudio && !st.usuario.is_empty() {
        let (okVol, outVol) = ejecutarComoUsuario(&st.usuario, st.uid, &["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"]);
        if okVol && !outVol.contains("MUTED") {
            let (okMute, _) = ejecutarComoUsuario(&st.usuario, st.uid, &["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "1"]);
            st.muteadoPorNosotros = okMute;
        }
    }

    if !st.usuario.is_empty() {
        let _ = controlarPantallaGamescope(true);
    }

    let mut fanActivo: Option<InfoVentilador> = None;
    if config.pausaSilenciarVentiladores && leerTempMaximaDie().is_some() {
        if let Some(mut fan) = detectarVentiladorNct() {
            let duty = config.pausaFanPwm.min(128);
            if fan.pwmPrevio > duty as u32 {
                let enPath = fan.hwmon.join(format!("pwm{}_enable", fan.canal));
                let pwmPath = fan.hwmon.join(format!("pwm{}", fan.canal));
                if fs::write(&enPath, "1").is_ok() && fs::write(&pwmPath, duty.to_string()).is_ok() {
                    fan.ceroRpmEsperado = duty <= DUTY_PARO_VENTILADOR;
                    st.fanHwmon = fan.hwmon.to_string_lossy().to_string();
                    st.fanCanal = fan.canal;
                    st.fanEnablePrevio = fan.enablePrevio;
                    st.fanPwmPrevio = fan.pwmPrevio;
                    fanActivo = Some(fan);
                } else {
                    restaurarVentilador(&fan.hwmon, fan.canal, fan.enablePrevio, fan.pwmPrevio);
                }
            }
        }
    }

    let inicio = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    guardarEstadoPausa(&st);
    registrarLog(&format!(
        "Quick Pause activo (t={inicio}, juegos={}, audio_mute={}, fan_ch={}).",
        st.pids.len(),
        st.muteadoPorNosotros,
        st.fanCanal
    ));

    let detener = Arc::new(AtomicBool::new(false));
    let hiloGuardia = fanActivo.map(|fan| {
        let flag = Arc::clone(&detener);
        thread::spawn(move || {
            let inicioFan = Instant::now();
            let rpmPath = fan.hwmon.join(format!("fan{}_input", fan.canal));
            while !flag.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_secs(3));
                if flag.load(Ordering::Relaxed) {
                    break;
                }
                let temp = leerTempMaximaDie();
                let rpm = leerLimpio(&rpmPath).parse::<u32>().ok();
                let motivo = match (temp, rpm) {
                    (None, _) | (_, None) => Some("lectura de sensor fallida".to_string()),
                    (Some(t), _) if t >= TEMP_MAX_GUARDIA_C => Some(format!("die a {t:.0} C")),
                    (_, Some(r)) if inicioFan.elapsed() >= Duration::from_secs(10) => {
                        if r < RPM_MIN_VENTILADOR && !fan.ceroRpmEsperado {
                            Some(format!("ventilador detenido inesperadamente ({r} rpm)"))
                        } else if (r as f64) > (fan.rpmInicial as f64) * 0.9 {
                            Some(format!("ventilador no redujo velocidad ({} -> {r} rpm)", fan.rpmInicial))
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(m) = motivo {
                    registrarLog(&format!("Quick Pause guardia termica: {m}; devolviendo control al BIOS."));
                    restaurarVentilador(&fan.hwmon, fan.canal, fan.enablePrevio, fan.pwmPrevio);
                    break;
                }
            }
        })
    });

    esperarEventoEntradaOArchivo(&detener);
    detener.store(true, Ordering::Relaxed);
    if let Some(h) = hiloGuardia {
        let _ = h.join();
    }
    despertarPausa()
}

pub fn despertarPausa() -> Result<(), String> {
    let Some(st) = cargarEstadoPausa() else {
        return Ok(());
    };
    let _ = fs::remove_file(ARCHIVO_ESTADO_PAUSA);

    if !st.usuario.is_empty() {
        let _ = controlarPantallaGamescope(false);
    }
    let mut pids = st.pids;
    pids.sort_unstable();
    enviarSenalPids(&pids, "CONT");

    if st.fanCanal > 0 && !st.fanHwmon.is_empty() {
        restaurarVentilador(
            Path::new(&st.fanHwmon),
            st.fanCanal,
            st.fanEnablePrevio,
            st.fanPwmPrevio,
        );
    }

    if st.muteadoPorNosotros && !st.usuario.is_empty() {
        for _ in 0..4 {
            let (ok, _) = ejecutarComoUsuario(&st.usuario, st.uid, &["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
            if ok {
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }
    }

    registrarLog(&format!(
        "Quick Pause finalizado: {} procesos reanudados.",
        pids.len()
    ));
    Ok(())
}
