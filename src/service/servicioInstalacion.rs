// SPDX-License-Identifier: GPL-2.0-only
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::plataforma::{
    FamiliaDistro, GestorArranque, HerramientaInitramfs, InfoPlataforma,
};
use crate::model::suspension::{
    EstadoParcheEfi, ModoApagado, ModoDiscoHibernacion, ModoSuspension, DIR_CONFIG, DIR_ESTADO,
    RUTA_ACPI_CPIO, RUTA_BINARIO, RUTA_DMI_PLACA, RUTA_DROPIN_APAGAR, RUTA_DROPIN_HIBERNAR,
    RUTA_DROPIN_SUSPENDER, RUTA_SERVICIO_ARRANQUE, VERSION,
};
use crate::repository::repositorioAcpi::{construirCpioSsdt, SSDT_S3_AML};
use crate::repository::repositorioArchivos::{
    cargarConfiguracion, esPlacaBc250, escribirAtomico, registrarLog,
};
use crate::repository::repositorioEfivars::{asegurarParcheDcBtc, restaurarRespaldoDcBtc};
use crate::repository::repositorioKmod::{
    compilarModulosLocalesParaKernelActual, descargarModulo, escribirParametroBc250Pm,
};
use crate::repository::repositorioPlataforma::detectarPlataforma;
use crate::service::servicioSuspension::{detectarSwapHibernacion, ejecutarVerificacionArranque};

const CONTENIDO_SERVICIO_ARRANQUE: &str = include_str!("../../systemd/bc250-native-sleep-boot.service");
const CONTENIDO_DROPIN_SUSPENDER: &str = include_str!("../../systemd/systemd-suspend.conf");
const CONTENIDO_DROPIN_HIBERNAR: &str = include_str!("../../systemd/systemd-hibernate.conf");
const CONTENIDO_DROPIN_APAGAR: &str = include_str!("../../systemd/systemd-poweroff.conf");

const RUTA_MODULES_LOAD: &str = "/etc/modules-load.d/bc250-native-sleep.conf";
const RUTA_ACPI_CPIO_ETC: &str = "/etc/bc250-native-sleep/acpi/bc250-s3.cpio";
const RUTA_MKINITCPIO_POST: &str = "/etc/initcpio/post/bc250-native-sleep";
const RUTA_MKINITCPIO_RESUME: &str = "/etc/mkinitcpio.conf.d/90-bc250-native-sleep.conf";
const RUTA_INITRAMFS_RESUME: &str = "/etc/initramfs-tools/conf.d/bc250-native-sleep-resume";
const RUTA_STEAMOS_KEEP: &str = "/etc/atomic-update.conf.d/bc250-native-sleep.conf";
const RUTA_STEAMOS_GRUB_CFG: &str = "/efi/EFI/steamos/grub.cfg";
const MARCA_BLOQUE_INICIO: &str = "# BEGIN BC250 NATIVE SLEEP";
const MARCA_BLOQUE_FIN: &str = "# END BC250 NATIVE SLEEP";

struct GuardiaSteamosSoloLectura {
    restaurar: bool,
}

impl GuardiaSteamosSoloLectura {
    fn desbloquearSiNecesario(familia: FamiliaDistro) -> Self {
        if familia != FamiliaDistro::SteamOS {
            return Self { restaurar: false };
        }
        let estabaActivo = Command::new("steamos-readonly")
            .arg("status")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
            .unwrap_or(false);
        if estabaActivo {
            let _ = Command::new("steamos-readonly").arg("disable").status();
        }
        Self {
            restaurar: estabaActivo,
        }
    }
}

impl Drop for GuardiaSteamosSoloLectura {
    fn drop(&mut self) {
        if self.restaurar {
            let _ = Command::new("steamos-readonly").arg("enable").status();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EstadoMontajeBoot {
    SeparadoSoloLectura,
    SeparadoEscritura,
    NoSeparado,
}

fn estadoMontajeBootDesdeMountinfo(mountinfo: &str) -> EstadoMontajeBoot {
    let mut estado = EstadoMontajeBoot::NoSeparado;
    for linea in mountinfo.lines() {
        let partes: Vec<&str> = linea.split_whitespace().collect();
        if partes.len() < 7 || partes[4] != "/boot" {
            continue;
        }
        let mountOptsSoloLectura = partes[5].split(',').any(|o| o == "ro");
        let superOptsSoloLectura = partes
            .iter()
            .position(|&p| p == "-")
            .and_then(|sep| partes.get(sep + 3))
            .map(|opts| opts.split(',').any(|o| o == "ro"))
            .unwrap_or(false);
        estado = if mountOptsSoloLectura || superOptsSoloLectura {
            EstadoMontajeBoot::SeparadoSoloLectura
        } else {
            EstadoMontajeBoot::SeparadoEscritura
        };
    }
    estado
}

struct GuardiaBootEscritura {
    restaurar: bool,
}

impl GuardiaBootEscritura {
    fn habilitarSiNecesario() -> Result<Self, String> {
        let mountinfo = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        if estadoMontajeBootDesdeMountinfo(&mountinfo) != EstadoMontajeBoot::SeparadoSoloLectura {
            return Ok(Self { restaurar: false });
        }
        let ok = Command::new("mount")
            .args(["-o", "remount,rw", "/boot"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return Err(
                "/boot/bc250-s3.cpio: Read-only file system. No se pudo remontar /boot en modo escritura."
                    .to_string(),
            );
        }
        Ok(Self { restaurar: true })
    }
}

impl Drop for GuardiaBootEscritura {
    fn drop(&mut self) {
        if self.restaurar {
            let ok = Command::new("mount")
                .args(["-o", "remount,ro", "/boot"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                registrarLog("ADVERTENCIA: no se pudo restaurar /boot a solo lectura tras la operación.");
            }
        }
    }
}

fn exigirRoot() -> Result<(), String> {
    let salida = Command::new("id").arg("-u").output().map_err(|e| e.to_string())?;
    if String::from_utf8_lossy(&salida.stdout).trim() != "0" {
        return Err("Esta operación requiere permisos de administrador (sudo).".to_string());
    }
    Ok(())
}

fn ejecutarComando(programa: &str, argumentos: &[&str]) -> Result<(), String> {
    let estado = Command::new(programa)
        .args(argumentos)
        .status()
        .map_err(|e| format!("no se pudo ejecutar {programa}: {e}"))?;
    if estado.success() {
        Ok(())
    } else {
        Err(format!("{programa} {:?} terminó con estado {estado}", argumentos))
    }
}

fn tieneCabecerasKernel(kver: &str) -> bool {
    Path::new(&format!("/usr/lib/modules/{kver}/build/Makefile")).is_file()
        || Path::new(&format!("/lib/modules/{kver}/build/Makefile")).is_file()
}

fn paqueteCabecerasArch(kver: &str) -> Option<String> {
    let vmlinuz = format!("/usr/lib/modules/{kver}/vmlinuz");
    let propietario = Command::new("pacman")
        .args(["-Qqo", &vmlinuz])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    if !propietario.is_empty() {
        let verKernel = Command::new("pacman")
            .args(["-Q", &propietario])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .split_whitespace()
                    .nth(1)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let pkgHeaders = format!("{propietario}-headers");
        let verRepo = Command::new("pacman")
            .env("LC_ALL", "C")
            .args(["-Si", &pkgHeaders])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .find_map(|l| l.strip_prefix("Version").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim().to_string()))
            })
            .unwrap_or_default();
        if !verKernel.is_empty() && verKernel == verRepo {
            return Some(pkgHeaders);
        }
        return None;
    }
    for (sufijo, paquete) in [
        ("-cachyos-rc-bc250", "linux-cachyos-rc-bc250-headers"),
        ("-cachyos-bore-bc250", "linux-cachyos-bore-bc250-headers"),
        ("-cachyos-bc250", "linux-cachyos-bc250-headers"),
    ] {
        if kver.ends_with(sufijo) {
            return Some(paquete.to_string());
        }
    }
    None
}

fn instalarPaquetesDkms(info: &InfoPlataforma) -> Result<(), String> {
    let kver = &info.versionKernel;
    match info.familia {
        FamiliaDistro::Arch => {
            let mut pkgs: Vec<String> = vec!["dkms".into(), "base-devel".into(), "binutils".into()];
            if !tieneCabecerasKernel(kver) {
                if let Some(hdr) = paqueteCabecerasArch(kver) {
                    pkgs.push(hdr);
                }
            }
            if info.kernelConClang {
                pkgs.extend(["clang".into(), "llvm".into(), "lld".into()]);
            }
            let mut args: Vec<&str> = vec!["-S", "--needed", "--noconfirm"];
            for p in &pkgs {
                args.push(p.as_str());
            }
            ejecutarComando("pacman", &args)
        }
        FamiliaDistro::SteamOS => {
            if !tieneCabecerasKernel(kver) {
                return Ok(());
            }
            let mut pkgs = vec!["dkms", "base-devel", "gcc", "make", "kmod", "binutils"];
            if info.kernelConClang {
                pkgs.extend(["clang", "llvm", "lld"]);
            }
            let mut args = vec!["-S", "--needed", "--noconfirm"];
            args.extend(pkgs);
            let _ = ejecutarComando("pacman", &args);
            Ok(())
        }
        FamiliaDistro::Fedora => {
            let hdr = format!("kernel-devel-{kver}");
            let mut pkgs = vec!["dkms", "gcc", "make", "elfutils-libelf-devel", "binutils"];
            if !tieneCabecerasKernel(kver) {
                pkgs.push(&hdr);
            }
            if info.kernelConClang {
                pkgs.extend(["clang", "llvm", "lld"]);
            }
            let mut args = vec!["install", "-y"];
            args.extend(pkgs);
            ejecutarComando("dnf", &args)
        }
        FamiliaDistro::Debian | FamiliaDistro::Ubuntu => {
            ejecutarComando("apt-get", &["update"])?;
            let hdr = format!("linux-headers-{kver}");
            let mut pkgs = vec!["dkms", "build-essential", "bc", "libelf-dev", "binutils"];
            if !tieneCabecerasKernel(kver) {
                pkgs.push(&hdr);
            }
            if info.kernelConClang {
                pkgs.extend(["clang", "llvm", "lld"]);
            }
            let estado = Command::new("apt-get")
                .env("DEBIAN_FRONTEND", "noninteractive")
                .arg("install")
                .arg("-y")
                .args(pkgs)
                .status()
                .map_err(|e| format!("no se pudo ejecutar apt-get: {e}"))?;
            if estado.success() {
                Ok(())
            } else {
                Err(format!("apt-get install terminó con estado {estado}"))
            }
        }
        FamiliaDistro::Ostree | FamiliaDistro::Generica => Ok(()),
    }
}

fn otrosKernelsConCabeceras(kverActual: &str) -> Vec<String> {
    let mut salida = Vec::new();
    for raiz in ["/usr/lib/modules", "/lib/modules"] {
        let Ok(entradas) = fs::read_dir(raiz) else { continue };
        for ent in entradas.flatten() {
            let nombre = ent.file_name().to_string_lossy().to_string();
            if nombre.is_empty() || nombre == kverActual || salida.contains(&nombre) {
                continue;
            }
            if ent.path().join("build/Makefile").is_file() {
                salida.push(nombre);
            }
        }
    }
    salida
}

fn registrarModuloDkms(dirOrigen: &Path, paquete: &str, kver: &str) -> Result<(), String> {
    if !dirOrigen.is_dir() {
        return Err(format!("falta el directorio fuente del módulo: {}", dirOrigen.display()));
    }
    let destino = Path::new("/usr/src").join(format!("{paquete}-{VERSION}"));
    let _ = Command::new("dkms").args(["remove", &format!("{paquete}/{VERSION}"), "--all"]).status();
    if destino.exists() {
        fs::remove_dir_all(&destino).map_err(|e| format!("no se pudo limpiar {}: {e}", destino.display()))?;
    }
    fs::create_dir_all(&destino).map_err(|e| format!("no se pudo crear {}: {e}", destino.display()))?;
    for entrada in fs::read_dir(dirOrigen).map_err(|e| e.to_string())?.flatten() {
        let ruta = entrada.path();
        if ruta.is_file() {
            if let Some(nombre) = ruta.file_name() {
                fs::copy(&ruta, destino.join(nombre))
                    .map_err(|e| format!("no se pudo copiar {}: {e}", ruta.display()))?;
            }
        }
    }
    ejecutarComando("dkms", &["add", "-m", paquete, "-v", VERSION])?;
    ejecutarComando("dkms", &["install", "-m", paquete, "-v", VERSION, "-k", kver])?;
    for otro in otrosKernelsConCabeceras(kver) {
        let _ = Command::new("dkms")
            .args(["install", "-m", paquete, "-v", VERSION, "-k", &otro])
            .status();
    }
    Ok(())
}

fn guardarFuentesKmodLocales(rutaOrigen: &Path) -> Result<(), String> {
    let destinoRaiz = Path::new(DIR_ESTADO).join("kmod-src");
    for subdir in ["bc250_pm", "gfxcsb"] {
        let src = rutaOrigen.join("kernel").join(subdir);
        if !src.is_dir() {
            continue;
        }
        let dst = destinoRaiz.join(subdir);
        let _ = fs::remove_dir_all(&dst);
        fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
        for ent in fs::read_dir(&src).map_err(|e| e.to_string())?.flatten() {
            let p = ent.path();
            if p.is_file() {
                if let Some(n) = p.file_name() {
                    fs::copy(&p, dst.join(n)).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}

fn resumeArgsParaKernel() -> String {
    let Some(swap) = detectarSwapHibernacion() else {
        return String::new();
    };
    if swap.uuid.is_empty() {
        return String::new();
    }
    if swap.offset != "0" {
        format!("resume=UUID={} resume_offset={}", swap.uuid, swap.offset)
    } else {
        format!("resume=UUID={}", swap.uuid)
    }
}

fn argumentosKernelDeseados() -> String {
    let resume = resumeArgsParaKernel();
    if resume.is_empty() {
        "nvme.poll_queues=1".to_string()
    } else {
        format!("nvme.poll_queues=1 {resume}")
    }
}

pub fn reemplazarBloqueMarcado(contenido: &str, lineaInterna: Option<&str>) -> String {
    let mut salida = Vec::new();
    let mut dentro = false;
    for linea in contenido.lines() {
        if linea.trim() == MARCA_BLOQUE_INICIO {
            dentro = true;
            continue;
        }
        if dentro {
            if linea.trim() == MARCA_BLOQUE_FIN {
                dentro = false;
            }
            continue;
        }
        salida.push(linea);
    }
    while salida.last().is_some_and(|l| l.is_empty()) {
        salida.pop();
    }
    if let Some(linea) = lineaInterna {
        salida.push(MARCA_BLOQUE_INICIO);
        salida.push(linea);
        salida.push(MARCA_BLOQUE_FIN);
    }
    if salida.is_empty() {
        String::new()
    } else {
        salida.join("\n") + "\n"
    }
}

fn grubSoportaDropins() -> bool {
    for bin in [
        "/usr/sbin/grub-mkconfig",
        "/usr/bin/grub-mkconfig",
        "/usr/sbin/grub2-mkconfig",
        "/usr/bin/grub2-mkconfig",
    ] {
        if let Ok(texto) = fs::read_to_string(bin) {
            return texto.contains("default/grub.d");
        }
    }
    true
}

fn configurarGrub(incluirEarlyInitrd: bool, esSteamOs: bool) -> Result<(), String> {
    let kargs = argumentosKernelDeseados();
    let mut lineas = Vec::new();
    if incluirEarlyInitrd {
        lineas.push("GRUB_EARLY_INITRD_LINUX_CUSTOM=\"bc250-s3.cpio\"".to_string());
    }
    lineas.push(format!(
        "GRUB_CMDLINE_LINUX_DEFAULT=\"${{GRUB_CMDLINE_LINUX_DEFAULT}} {kargs}\""
    ));
    let cuerpo = lineas.join("\n");

    if grubSoportaDropins() {
        escribirAtomico(
            Path::new("/etc/default/grub.d/90-bc250-sleep.cfg"),
            format!("{cuerpo}\n").as_bytes(),
        )?;
        if Path::new("/etc/default/grub").is_file() {
            let original = fs::read_to_string("/etc/default/grub").unwrap_or_default();
            let limpio = reemplazarBloqueMarcado(&original, None);
            if limpio != original {
                let _ = escribirAtomico(Path::new("/etc/default/grub"), limpio.as_bytes());
            }
        }
    } else if Path::new("/etc/default/grub").is_file() {
        let original = fs::read_to_string("/etc/default/grub").unwrap_or_default();
        let nuevo = reemplazarBloqueMarcado(&original, Some(&cuerpo));
        escribirAtomico(Path::new("/etc/default/grub"), nuevo.as_bytes())?;
    }

    if esSteamOs && Path::new(RUTA_STEAMOS_GRUB_CFG).exists() {
        escribirAtomico(
            Path::new(RUTA_STEAMOS_KEEP),
            b"/etc/bc250-native-sleep\n/etc/default/grub.d/90-bc250-sleep.cfg\n/etc/systemd/system/bc250-native-sleep-boot.service\n/etc/systemd/system/systemd-suspend.service.d/bc250-native-sleep.conf\n/etc/systemd/system/systemd-hibernate.service.d/bc250-native-sleep.conf\n/usr/local/bin/bc250-native-sleep\n",
        )?;
        let _ = ejecutarComando("grub-mkconfig", &["-o", RUTA_STEAMOS_GRUB_CFG]);
        return Ok(());
    }

    if Command::new("update-grub").status().is_ok() {
        return Ok(());
    }
    for (bin, cfg) in [
        ("grub-mkconfig", "/boot/grub/grub.cfg"),
        ("grub2-mkconfig", "/boot/grub2/grub.cfg"),
    ] {
        if Path::new(cfg).exists() {
            let _ = Command::new(bin).args(["-o", cfg]).status();
            break;
        }
    }
    Ok(())
}

fn configurarLimine() -> Result<(), String> {
    let kargs = argumentosKernelDeseados();
    let limineDefault = Path::new("/etc/default/limine");
    if limineDefault.is_file() {
        let original = fs::read_to_string(limineDefault).unwrap_or_default();
        let linea = format!("KERNEL_CMDLINE[default]+=\" {kargs}\"");
        let nuevo = reemplazarBloqueMarcado(&original, Some(&linea));
        escribirAtomico(limineDefault, nuevo.as_bytes())?;
        if Command::new("limine-mkinitcpio").status().is_err() {
            let _ = Command::new("limine-update").status();
        }
        return Ok(());
    }
    for cand in [
        "/boot/limine.conf",
        "/boot/limine/limine.conf",
        "/efi/limine.conf",
        "/efi/limine/limine.conf",
        "/boot/efi/limine.conf",
        "/boot/efi/limine/limine.conf",
    ] {
        let p = Path::new(cand);
        if !p.is_file() {
            continue;
        }
        let texto = fs::read_to_string(p).unwrap_or_default();
        let mut cambio = false;
        let mut nuevas = Vec::new();
        for linea in texto.lines() {
            let rec = linea.trim_start();
            if rec.starts_with("cmdline:") || rec.starts_with("kernel_cmdline:") {
                let mut l = linea.to_string();
                for tok in kargs.split_whitespace() {
                    let clave = tok.split('=').next().unwrap_or(tok);
                    if !l.contains(clave) {
                        l.push(' ');
                        l.push_str(tok);
                        cambio = true;
                    }
                }
                nuevas.push(l);
            } else {
                nuevas.push(linea.to_string());
            }
        }
        if cambio {
            escribirAtomico(p, (nuevas.join("\n") + "\n").as_bytes())?;
        }
        break;
    }
    Ok(())
}

/// Inserta `initrd /bc250-s3.cpio` antes del initrd principal y agrega `nvme.poll_queues=1` y `resume=` en BLS.
#[allow(dead_code)]
pub fn actualizarEntradaSystemdBoot(contenido: &str) -> Option<String> {
    actualizarEntradaSystemdBootOpciones(contenido, &resumeArgsParaKernel(), true)
}

#[cfg(test)]
pub fn actualizarEntradaSystemdBootConResume(contenido: &str, resumeArgs: &str) -> Option<String> {
    actualizarEntradaSystemdBootOpciones(contenido, resumeArgs, true)
}

pub fn actualizarEntradaSystemdBootOpciones(
    contenido: &str,
    resumeArgs: &str,
    insertarCpio: bool,
) -> Option<String> {
    let mut cambio = false;
    let mut lineas = Vec::new();
    let yaTieneCpio = !insertarCpio
        || contenido
            .lines()
            .any(|l| l.trim_start().starts_with("initrd ") && l.contains("bc250-s3.cpio"));
    let mut cpioInsertado = yaTieneCpio;

    for linea in contenido.lines() {
        let recorte = linea.trim_start();
        if recorte.starts_with("initrd ") && !cpioInsertado {
            lineas.push("initrd /bc250-s3.cpio".to_string());
            cpioInsertado = true;
            cambio = true;
        }
        if recorte.starts_with("options ") {
            let mut nueva = linea.to_string();
            if !nueva.contains("nvme.poll_queues=1") {
                nueva.push_str(" nvme.poll_queues=1");
                cambio = true;
            }
            if !resumeArgs.is_empty() && !nueva.contains("resume=") {
                nueva.push(' ');
                nueva.push_str(resumeArgs);
                cambio = true;
            }
            lineas.push(nueva);
        } else {
            lineas.push(linea.to_string());
        }
    }
    if !cpioInsertado {
        lineas.push("initrd /bc250-s3.cpio".to_string());
        cambio = true;
    }
    if cambio {
        Some(lineas.join("\n") + "\n")
    } else {
        None
    }
}

fn actualizarEntradasBlsEnDisco(bytesCpio: &[u8], insertarCpio: bool) -> Result<(), String> {
    let resumeArgs = resumeArgsParaKernel();
    for (raizEsp, dirEntradas) in [
        ("/boot", "/boot/loader/entries"),
        ("/efi", "/efi/loader/entries"),
        ("/boot/efi", "/boot/efi/loader/entries"),
    ] {
        let ruta = Path::new(dirEntradas);
        if !ruta.is_dir() {
            continue;
        }
        if insertarCpio {
            let destinoCpio = Path::new(raizEsp).join("bc250-s3.cpio");
            escribirAtomico(&destinoCpio, bytesCpio)?;
        }
        if let Ok(entradas) = fs::read_dir(ruta) {
            for entrada in entradas.flatten() {
                let ep = entrada.path();
                if ep.extension().and_then(|s| s.to_str()) == Some("conf") {
                    let contenido = fs::read_to_string(&ep).unwrap_or_default();
                    if let Some(actualizado) =
                        actualizarEntradaSystemdBootOpciones(&contenido, &resumeArgs, insertarCpio)
                    {
                        let _ = escribirAtomico(&ep, actualizado.as_bytes());
                    }
                }
            }
        }
    }
    Ok(())
}

fn entradasBlsRequierenActualizacion(bytesCpio: &[u8], resumeArgs: &str) -> bool {
    for (raizEsp, dirEntradas) in [
        ("/boot", "/boot/loader/entries"),
        ("/efi", "/efi/loader/entries"),
        ("/boot/efi", "/boot/efi/loader/entries"),
    ] {
        let ruta = Path::new(dirEntradas);
        if !ruta.is_dir() {
            continue;
        }
        let destinoCpio = Path::new(raizEsp).join("bc250-s3.cpio");
        if fs::read(&destinoCpio).map(|b| b != bytesCpio).unwrap_or(true) {
            return true;
        }
        if let Ok(entradas) = fs::read_dir(ruta) {
            for entrada in entradas.flatten() {
                let ep = entrada.path();
                if ep.extension().and_then(|s| s.to_str()) == Some("conf") {
                    let contenido = fs::read_to_string(&ep).unwrap_or_default();
                    if actualizarEntradaSystemdBootOpciones(&contenido, resumeArgs, true).is_some() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn asegurarEntradasBlsOstree() -> Result<(), String> {
    if !Path::new(RUTA_SERVICIO_ARRANQUE).exists() {
        return Ok(());
    }
    let bytesCpio = construirCpioSsdt(SSDT_S3_AML);
    let resumeArgs = resumeArgsParaKernel();
    if !entradasBlsRequierenActualizacion(&bytesCpio, &resumeArgs) {
        return Ok(());
    }
    let _guardiaBoot = GuardiaBootEscritura::habilitarSiNecesario()?;
    actualizarEntradasBlsEnDisco(&bytesCpio, true)
}

fn mkinitcpioUsaHookResume() -> bool {
    let mut hooks = Vec::new();
    let mut archivos = vec![PathBuf::from("/etc/mkinitcpio.conf")];
    if let Ok(entradas) = fs::read_dir("/etc/mkinitcpio.conf.d") {
        let mut extras: Vec<PathBuf> = entradas
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("conf"))
            .collect();
        extras.sort();
        archivos.extend(extras);
    }
    for arch in archivos {
        let Ok(texto) = fs::read_to_string(&arch) else { continue };
        for linea in texto.lines() {
            let t = linea.trim();
            if t.starts_with('#') {
                continue;
            }
            if let Some(resto) = t.strip_prefix("HOOKS+=(").and_then(|s| s.split(')').next()) {
                hooks.extend(resto.split_whitespace().map(str::to_string));
            } else if let Some(resto) = t.strip_prefix("HOOKS=(").and_then(|s| s.split(')').next()) {
                hooks = resto.split_whitespace().map(str::to_string).collect();
            }
        }
    }
    hooks.iter().any(|h| h == "systemd" || h == "resume")
}

fn instalarHookMkinitcpio() -> Result<(), String> {
    let postScript = format!(
        "#!/usr/bin/env bash\n# bc250-native-sleep: prepend uncompressed early ACPI SSDT-S3 cpio\nset -euo pipefail\nimg=\"${{2:-}}\"\ncpio_src=\"{RUTA_ACPI_CPIO_ETC}\"\n[[ -n \"$img\" && -f \"$img\" && -f \"$cpio_src\" ]] || exit 0\nif head -c 65536 \"$img\" 2>/dev/null | grep -aq 'kernel/firmware/acpi/SSDT-S3.aml'; then\n  exit 0\nfi\ntmp=\"$(mktemp \"${{img}}.bc250.XXXXXX\")\"\ntrap 'rm -f -- \"$tmp\"' EXIT\ncat \"$cpio_src\" \"$img\" > \"$tmp\"\nchmod --reference=\"$img\" \"$tmp\" 2>/dev/null || chmod 0600 \"$tmp\"\nmv -f -- \"$tmp\" \"$img\"\ntrap - EXIT\n"
    );
    escribirAtomico(Path::new(RUTA_MKINITCPIO_POST), postScript.as_bytes())?;
    let _ = Command::new("chmod").args(["0755", RUTA_MKINITCPIO_POST]).status();

    if Path::new("/usr/lib/initcpio/install/resume").is_file() && !mkinitcpioUsaHookResume() {
        escribirAtomico(Path::new(RUTA_MKINITCPIO_RESUME), b"HOOKS+=(resume)\n")?;
    }
    Ok(())
}

fn initramfsToolsTienePrependEarly() -> bool {
    fs::read_to_string("/usr/share/initramfs-tools/hook-functions")
        .map(|s| s.contains("prepend_earlyinitramfs"))
        .unwrap_or(false)
}

fn configurarInitramfsYAcpi(info: &InfoPlataforma) -> Result<(), String> {
    let _guardiaBoot = GuardiaBootEscritura::habilitarSiNecesario()?;
    let bytesCpio = construirCpioSsdt(SSDT_S3_AML);
    escribirAtomico(&Path::new(DIR_CONFIG).join("acpi/SSDT-S3.aml"), SSDT_S3_AML)?;
    escribirAtomico(Path::new(RUTA_ACPI_CPIO_ETC), &bytesCpio)?;
    escribirAtomico(Path::new(RUTA_ACPI_CPIO), &bytesCpio)?;

    let mut cpioEmbebidoEnInitramfs = false;

    match info.initramfs {
        HerramientaInitramfs::Dracut => {
            escribirAtomico(
                Path::new("/etc/dracut.conf.d/90-bc250-sleep.conf"),
                b"# bc250-native-sleep: early ACPI S3 table\nearly_microcode=\"yes\"\nacpi_override=\"yes\"\nacpi_table_dir=\"/etc/bc250-native-sleep/acpi\"\n",
            )?;
            let modulosDracut = Command::new("dracut")
                .arg("--list-modules")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            if modulosDracut.lines().any(|l| l.trim() == "resume") {
                escribirAtomico(
                    Path::new("/etc/dracut.conf.d/90-bc250-sleep-resume.conf"),
                    b"add_dracutmodules+=\" resume \"\n",
                )?;
            }
            ejecutarComando("dracut", &["--force", "--regenerate-all"])?;
            cpioEmbebidoEnInitramfs = true;
        }
        HerramientaInitramfs::InitramfsTools => {
            let tienePrepend = initramfsToolsTienePrependEarly();
            let gancho = Path::new("/etc/initramfs-tools/hooks/bc250-s3");
            let script = if tienePrepend {
                format!(
                    "#!/bin/sh\nPREREQ=\"\"\ncase \"$1\" in prereqs) echo \"$PREREQ\"; exit 0;; esac\n. /usr/share/initramfs-tools/hook-functions\nif [ -f \"{RUTA_ACPI_CPIO_ETC}\" ]; then\n  prepend_earlyinitramfs \"{RUTA_ACPI_CPIO_ETC}\"\nfi\n"
                )
            } else {
                "#!/bin/sh\nPREREQ=\"\"\ncase \"$1\" in prereqs) echo \"$PREREQ\"; exit 0;; esac\n".to_string()
            };
            escribirAtomico(gancho, script.as_bytes())?;
            let _ = Command::new("chmod").args(["0755", &gancho.to_string_lossy()]).status();

            if let Some(swap) = detectarSwapHibernacion() {
                if !swap.uuid.is_empty() {
                    let confResume = if swap.offset != "0" {
                        format!("RESUME=UUID={}\nRESUME_OFFSET={}\n", swap.uuid, swap.offset)
                    } else {
                        format!("RESUME=UUID={}\n", swap.uuid)
                    };
                    escribirAtomico(Path::new(RUTA_INITRAMFS_RESUME), confResume.as_bytes())?;
                }
            }
            ejecutarComando("update-initramfs", &["-u", "-k", "all"])?;
            cpioEmbebidoEnInitramfs = tienePrepend;
        }
        HerramientaInitramfs::Mkinitcpio => {
            instalarHookMkinitcpio()?;
            ejecutarComando("mkinitcpio", &["-P"])?;
            cpioEmbebidoEnInitramfs = true;
        }
        HerramientaInitramfs::RpmOstree => {
            // También dejamos la configuración de dracut lista por si el usuario habilita
            // `rpm-ostree initramfs --enable` (por ejemplo con Dynamic UMA).
            escribirAtomico(
                Path::new("/etc/dracut.conf.d/90-bc250-sleep.conf"),
                b"# bc250-native-sleep: early ACPI S3 table\nearly_microcode=\"yes\"\nacpi_override=\"yes\"\nacpi_table_dir=\"/etc/bc250-native-sleep/acpi\"\n",
            )?;
            let actual = Command::new("rpm-ostree")
                .args(["kargs"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            let mut kargsNuevos: Vec<String> = Vec::new();
            if !actual.split_whitespace().any(|t| t == "nvme.poll_queues=1") {
                kargsNuevos.push("--append-if-missing=nvme.poll_queues=1".to_string());
            }
            for tok in resumeArgsParaKernel().split_whitespace() {
                let prefijo = tok.split('=').next().unwrap_or(tok);
                if !actual.split_whitespace().any(|t| t.starts_with(&format!("{prefijo}="))) {
                    kargsNuevos.push(format!("--append-if-missing={tok}"));
                }
            }
            if !kargsNuevos.is_empty() {
                let mut args: Vec<&str> = vec!["kargs"];
                for k in &kargsNuevos {
                    args.push(k.as_str());
                }
                let _ = ejecutarComando("rpm-ostree", &args);
            }
            // Actualizar BLS después de `rpm-ostree kargs` para que el deployment recién creado
            // ya incluya `initrd /bc250-s3.cpio`.
            actualizarEntradasBlsEnDisco(&bytesCpio, true)?;
            return Ok(());
        }
        HerramientaInitramfs::Desconocida => {}
    }

    if Command::new("grubby").arg("--version").output().is_ok() {
        let kargs = argumentosKernelDeseados();
        let _ = Command::new("grubby")
            .args(["--update-kernel=ALL", &format!("--args={kargs}")])
            .status();
    }

    match info.gestorArranque {
        GestorArranque::Limine => {
            configurarLimine()?;
        }
        GestorArranque::SystemdBoot => {
            actualizarEntradasBlsEnDisco(&bytesCpio, !cpioEmbebidoEnInitramfs)?;
        }
        GestorArranque::Grub => {
            configurarGrub(!cpioEmbebidoEnInitramfs, info.familia == FamiliaDistro::SteamOS)?;
        }
        GestorArranque::Refind | GestorArranque::Desconocido => {
            if info.familia == FamiliaDistro::SteamOS && Path::new(RUTA_STEAMOS_GRUB_CFG).exists() {
                configurarGrub(!cpioEmbebidoEnInitramfs, true)?;
            }
        }
    }
    Ok(())
}

pub fn instalar(rutaOrigen: &Path) -> Result<String, String> {
    exigirRoot()?;
    if !esPlacaBc250(Path::new(RUTA_DMI_PLACA)) {
        return Err("Instalación cancelada: la placa DMI no es AMD BC-250.".to_string());
    }
    let info = detectarPlataforma();
    let _guardiaSteamos = GuardiaSteamosSoloLectura::desbloquearSiNecesario(info.familia);

    guardarFuentesKmodLocales(rutaOrigen)?;
    instalarPaquetesDkms(&info)?;

    if !info.familia.esInmutable() {
        registrarModuloDkms(&rutaOrigen.join("kernel/bc250_pm"), "bc250-pm", &info.versionKernel)?;
        registrarModuloDkms(&rutaOrigen.join("kernel/gfxcsb"), "bc250-gfxcsb", &info.versionKernel)?;
        escribirAtomico(Path::new(RUTA_MODULES_LOAD), b"# bc250-native-sleep\nbc250_pm\n")?;
    } else if info.familia == FamiliaDistro::SteamOS
        && tieneCabecerasKernel(&info.versionKernel)
        && Command::new("dkms").arg("--version").output().is_ok()
    {
        if registrarModuloDkms(&rutaOrigen.join("kernel/bc250_pm"), "bc250-pm", &info.versionKernel).is_ok() {
            let _ = registrarModuloDkms(&rutaOrigen.join("kernel/gfxcsb"), "bc250-gfxcsb", &info.versionKernel);
            let _ = escribirAtomico(Path::new(RUTA_MODULES_LOAD), b"# bc250-native-sleep\nbc250_pm\n");
        } else {
            let _ = compilarModulosLocalesParaKernelActual();
        }
    } else {
        let _ = compilarModulosLocalesParaKernelActual();
    }

    configurarInitramfsYAcpi(&info)?;

    if let Ok(exe) = std::env::current_exe() {
        let destino = Path::new(RUTA_BINARIO);
        if exe != destino {
            let bytes = fs::read(&exe).map_err(|e| format!("no se pudo leer {}: {e}", exe.display()))?;
            escribirAtomico(destino, &bytes)?;
            let _ = Command::new("chmod").args(["0755", RUTA_BINARIO]).status();
        }
    }

    escribirAtomico(Path::new(RUTA_SERVICIO_ARRANQUE), CONTENIDO_SERVICIO_ARRANQUE.as_bytes())?;
    escribirAtomico(Path::new(RUTA_DROPIN_SUSPENDER), CONTENIDO_DROPIN_SUSPENDER.as_bytes())?;
    escribirAtomico(Path::new(RUTA_DROPIN_HIBERNAR), CONTENIDO_DROPIN_HIBERNAR.as_bytes())?;
    let _ = ejecutarComando("systemctl", &["daemon-reload"]);
    let _ = ejecutarComando("systemctl", &["enable", "bc250-native-sleep-boot.service"]);

    let estadoEfi = asegurarParcheDcBtc()?;
    // Cargar bc250_pm inmediatamente en esta sesión para que `status` y los parámetros queden listos ya.
    let _ = ejecutarVerificacionArranque();

    match estadoEfi {
        EstadoParcheEfi::ParcheadoRequiereReinicio => Ok(
            "OK: CPU DC BTC (690 mV) parcheado en BIOS con respaldo guardado. Reinicie una vez para activar S3.".to_string()
        ),
        _ => Ok(format!(
            "OK: bc250-native-sleep instalado en {} ({}).",
            info.idDistro,
            info.familia.comoTexto()
        )),
    }
}

fn limpiarEntradasBlsCpio() {
    for dirEntradas in [
        "/boot/loader/entries",
        "/efi/loader/entries",
        "/boot/efi/loader/entries",
    ] {
        let ruta = Path::new(dirEntradas);
        let Ok(entradas) = fs::read_dir(ruta) else { continue };
        for entrada in entradas.flatten() {
            let ep = entrada.path();
            if ep.extension().and_then(|s| s.to_str()) != Some("conf") {
                continue;
            }
            let Ok(contenido) = fs::read_to_string(&ep) else { continue };
            let filtradas: Vec<&str> = contenido
                .lines()
                .filter(|l| !(l.trim_start().starts_with("initrd ") && l.contains("bc250-s3.cpio")))
                .collect();
            let nuevo = filtradas.join("\n") + "\n";
            if nuevo != contenido {
                let _ = escribirAtomico(&ep, nuevo.as_bytes());
            }
        }
    }
}

pub fn desinstalar() -> Result<Vec<String>, String> {
    exigirRoot()?;
    let info = detectarPlataforma();
    let _guardiaSteamos = GuardiaSteamosSoloLectura::desbloquearSiNecesario(info.familia);
    let _guardiaBoot = GuardiaBootEscritura::habilitarSiNecesario()?;

    let mut mensajes = Vec::new();
    let _ = Command::new("systemctl").args(["disable", "--now", "bc250-native-sleep-boot.service"]).status();
    descargarModulo("gfxcsb");
    descargarModulo("bc250_pm");

    for ruta in [
        RUTA_SERVICIO_ARRANQUE,
        RUTA_DROPIN_SUSPENDER,
        RUTA_DROPIN_HIBERNAR,
        RUTA_DROPIN_APAGAR,
        RUTA_MODULES_LOAD,
        RUTA_ACPI_CPIO,
        RUTA_ACPI_CPIO_ETC,
        "/efi/bc250-s3.cpio",
        "/boot/efi/bc250-s3.cpio",
        "/etc/dracut.conf.d/90-bc250-sleep.conf",
        "/etc/dracut.conf.d/90-bc250-sleep-resume.conf",
        "/etc/systemd/sleep.conf.d/90-bc250-native-sleep.conf",
        "/etc/initramfs-tools/hooks/bc250-s3",
        RUTA_INITRAMFS_RESUME,
        RUTA_MKINITCPIO_POST,
        RUTA_MKINITCPIO_RESUME,
        RUTA_STEAMOS_KEEP,
        "/etc/default/grub.d/90-bc250-sleep.cfg",
    ] {
        let _ = fs::remove_file(ruta);
    }

    for archivoBloque in ["/etc/default/limine", "/etc/default/grub"] {
        let p = Path::new(archivoBloque);
        if p.is_file() {
            let original = fs::read_to_string(p).unwrap_or_default();
            let limpio = reemplazarBloqueMarcado(&original, None);
            if limpio != original {
                let _ = escribirAtomico(p, limpio.as_bytes());
            }
        }
    }
    limpiarEntradasBlsCpio();
    let _ = fs::remove_dir_all(Path::new(DIR_ESTADO).join("modules"));
    let _ = fs::remove_dir_all(Path::new(DIR_ESTADO).join("kmod-src"));
    let _ = Command::new("systemctl").args(["daemon-reload"]).status();

    for pkg in ["bc250-pm", "bc250-gfxcsb"] {
        let _ = Command::new("dkms").args(["remove", &format!("{pkg}/{VERSION}"), "--all"]).status();
        let _ = fs::remove_dir_all(Path::new("/usr/src").join(format!("{pkg}-{VERSION}")));
    }

    match info.initramfs {
        HerramientaInitramfs::InitramfsTools => {
            let _ = Command::new("update-initramfs").args(["-u", "-k", "all"]).status();
        }
        HerramientaInitramfs::Mkinitcpio => {
            let _ = Command::new("mkinitcpio").arg("-P").status();
            if info.gestorArranque == GestorArranque::Limine {
                if Command::new("limine-mkinitcpio").status().is_err() {
                    let _ = Command::new("limine-update").status();
                }
            }
        }
        HerramientaInitramfs::Dracut => {
            let _ = Command::new("dracut").args(["--force", "--regenerate-all"]).status();
        }
        _ => {}
    }
    if info.gestorArranque == GestorArranque::Grub {
        if info.familia == FamiliaDistro::SteamOS && Path::new(RUTA_STEAMOS_GRUB_CFG).exists() {
            let _ = Command::new("grub-mkconfig").args(["-o", RUTA_STEAMOS_GRUB_CFG]).status();
        } else if Command::new("update-grub").status().is_err() {
            for (bin, cfg) in [
                ("grub-mkconfig", "/boot/grub/grub.cfg"),
                ("grub2-mkconfig", "/boot/grub2/grub.cfg"),
            ] {
                if Path::new(cfg).exists() {
                    let _ = Command::new(bin).args(["-o", cfg]).status();
                    break;
                }
            }
        }
    }

    if restaurarRespaldoDcBtc()? {
        mensajes.push("OK: bytes originales de BIOS AmdSetup restaurados desde el respaldo.".to_string());
    }
    mensajes.push("OK: bc250-native-sleep desinstalado.".to_string());
    Ok(mensajes)
}

pub fn gestionarModo(arg: Option<&str>) -> Result<ModoSuspension, String> {
    match arg {
        None => Ok(cargarConfiguracion().modo),
        Some(raw) => {
            exigirRoot()?;
            let modo = ModoSuspension::analizar(raw).ok_or_else(|| {
                format!("Modo no soportado '{raw}'. Use 's3', 'hibernate' o 'pause'.")
            })?;
            escribirAtomico(
                &Path::new(DIR_CONFIG).join("mode"),
                format!("{}\n", modo.comoTexto()).as_bytes(),
            )?;
            Ok(modo)
        }
    }
}

pub fn gestionarModoDiscoHibernacion(arg: Option<&str>) -> Result<ModoDiscoHibernacion, String> {
    match arg {
        None => Ok(cargarConfiguracion().modoDiscoHibernacion),
        Some(raw) => {
            exigirRoot()?;
            let modo = ModoDiscoHibernacion::analizar(raw).ok_or_else(|| {
                format!("Modo de disco S4 no soportado '{raw}'. Use 'platform' o 'shutdown'.")
            })?;
            escribirAtomico(
                &Path::new(DIR_CONFIG).join("hibernate-mode"),
                format!("{}\n", modo.comoTexto()).as_bytes(),
            )?;
            escribirAtomico(
                Path::new("/etc/systemd/sleep.conf.d/90-bc250-native-sleep.conf"),
                format!("[Sleep]\nHibernateMode={}\n", modo.comoTexto()).as_bytes(),
            )?;
            Ok(modo)
        }
    }
}

pub fn gestionarApagado(arg: Option<&str>) -> Result<ModoApagado, String> {
    let actual = if Path::new(RUTA_DROPIN_APAGAR).exists() {
        ModoApagado::DespertarUsb
    } else {
        ModoApagado::Normal
    };
    match arg {
        None => Ok(actual),
        Some(raw) => {
            exigirRoot()?;
            let modo = ModoApagado::analizar(raw)
                .ok_or_else(|| format!("Modo de apagado no soportado '{raw}'. Use 'default' o 'wake'."))?;
            match modo {
                ModoApagado::DespertarUsb => {
                    escribirAtomico(Path::new(RUTA_DROPIN_APAGAR), CONTENIDO_DROPIN_APAGAR.as_bytes())?;
                    let _ = escribirParametroBc250Pm("gpe_s5", "1");
                }
                ModoApagado::Normal => {
                    let _ = fs::remove_file(RUTA_DROPIN_APAGAR);
                    let _ = escribirParametroBc250Pm("gpe_s5", "0");
                }
            }
            let _ = Command::new("systemctl").args(["daemon-reload"]).status();
            Ok(modo)
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn inserta_cpio_antes_del_initrd_principal_en_systemd_boot() {
        let bls = "title Fedora\noptions root=UUID=123 quiet\ninitrd /initramfs.img\n";
        let res = actualizarEntradaSystemdBootConResume(bls, "").unwrap();
        let lineas: Vec<&str> = res.lines().collect();
        assert_eq!(lineas[1], "options root=UUID=123 quiet nvme.poll_queues=1");
        assert_eq!(lineas[2], "initrd /bc250-s3.cpio");
        assert_eq!(lineas[3], "initrd /initramfs.img");
        assert!(actualizarEntradaSystemdBootConResume(&res, "").is_none());
    }

    #[test]
    fn systemd_boot_con_cpio_ya_embebido_solo_actualiza_options_y_resume() {
        let bls = "title CachyOS\noptions root=UUID=123 quiet\ninitrd /initramfs-linux-cachyos.img\n";
        let res = actualizarEntradaSystemdBootOpciones(bls, "resume=UUID=abc resume_offset=1024", false).unwrap();
        assert!(!res.contains("bc250-s3.cpio"));
        assert!(res.contains("nvme.poll_queues=1 resume=UUID=abc resume_offset=1024"));
        assert!(actualizarEntradaSystemdBootOpciones(&res, "resume=UUID=abc resume_offset=1024", false).is_none());
    }

    #[test]
    fn bloque_marcado_es_idempotente_y_reversible() {
        let orig = "TIMEOUT=3\n";
        let conBloque = reemplazarBloqueMarcado(
            orig,
            Some("KERNEL_CMDLINE[default]+=\" nvme.poll_queues=1 resume=UUID=999\""),
        );
        assert!(conBloque.contains(MARCA_BLOQUE_INICIO));
        assert!(conBloque.contains("resume=UUID=999"));
        let actualizado = reemplazarBloqueMarcado(
            &conBloque,
            Some("KERNEL_CMDLINE[default]+=\" nvme.poll_queues=1\""),
        );
        assert!(!actualizado.contains("resume=UUID=999"));
        let restaurado = reemplazarBloqueMarcado(&actualizado, None);
        assert_eq!(restaurado, orig);
    }

    #[test]
    fn detecta_montaje_boot_solo_lectura_en_mountinfo() {
        let bazziteRo = "29 1 0:26 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p3 rw\n\
                         58 29 259:2 / /boot ro,relatime shared:35 - ext4 /dev/nvme0n1p2 rw,seclabel\n";
        assert_eq!(
            estadoMontajeBootDesdeMountinfo(bazziteRo),
            EstadoMontajeBoot::SeparadoSoloLectura
        );

        let bazziteRw = "58 29 259:2 / /boot rw,relatime shared:35 - ext4 /dev/nvme0n1p2 rw,seclabel\n";
        assert_eq!(
            estadoMontajeBootDesdeMountinfo(bazziteRw),
            EstadoMontajeBoot::SeparadoEscritura
        );

        let superRo = "58 29 259:2 / /boot rw,relatime shared:35 - ext4 /dev/nvme0n1p2 ro,seclabel\n";
        assert_eq!(
            estadoMontajeBootDesdeMountinfo(superRo),
            EstadoMontajeBoot::SeparadoSoloLectura
        );

        let sinBootSeparado = "29 1 0:26 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p3 rw\n";
        assert_eq!(
            estadoMontajeBootDesdeMountinfo(sinBootSeparado),
            EstadoMontajeBoot::NoSeparado
        );
    }
}
