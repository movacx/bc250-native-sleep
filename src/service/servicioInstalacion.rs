// SPDX-License-Identifier: GPL-2.0-only
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::model::plataforma::{
    FamiliaDistro, GestorArranque, HerramientaInitramfs, InfoPlataforma,
};
use crate::model::suspension::{
    EstadoParcheEfi, ModoApagado, ModoDiscoHibernacion, ModoSuspension, DIR_CONFIG, RUTA_ACPI_CPIO,
    RUTA_BINARIO, RUTA_DMI_PLACA, RUTA_DROPIN_APAGAR, RUTA_DROPIN_HIBERNAR, RUTA_DROPIN_SUSPENDER,
    RUTA_SERVICIO_ARRANQUE, VERSION,
};
use crate::repository::repositorioAcpi::{construirCpioSsdt, SSDT_S3_AML};
use crate::repository::repositorioArchivos::{cargarConfiguracion, esPlacaBc250, escribirAtomico};
use crate::repository::repositorioEfivars::{asegurarParcheDcBtc, restaurarRespaldoDcBtc};
use crate::repository::repositorioKmod::escribirParametroBc250Pm;
use crate::repository::repositorioPlataforma::detectarPlataforma;
use crate::service::servicioSuspension::detectarSwapHibernacion;

const CONTENIDO_SERVICIO_ARRANQUE: &str = include_str!("../../systemd/bc250-native-sleep-boot.service");
const CONTENIDO_DROPIN_SUSPENDER: &str = include_str!("../../systemd/systemd-suspend.conf");
const CONTENIDO_DROPIN_HIBERNAR: &str = include_str!("../../systemd/systemd-hibernate.conf");
const CONTENIDO_DROPIN_APAGAR: &str = include_str!("../../systemd/systemd-poweroff.conf");

fn exigirRoot() -> Result<(), String> {
    let salida = Command::new("id").arg("-u").output().map_err(|e| e.to_string())?;
    if String::from_utf8_lossy(&salida.stdout).trim() != "0" {
        return Err("Esta operacion requiere permisos de administrador (sudo).".to_string());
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
        Err(format!("{programa} {:?} termino con estado {estado}", argumentos))
    }
}

fn instalarPaquetesDkms(info: &InfoPlataforma) -> Result<(), String> {
    let kver = &info.versionKernel;
    match info.familia {
        FamiliaDistro::Arch | FamiliaDistro::SteamOS => {
            let mut pkgs = vec!["dkms", "base-devel", "binutils"];
            if info.kernelConClang {
                pkgs.extend(["clang", "llvm", "lld"]);
            }
            let mut args = vec!["-S", "--needed", "--noconfirm"];
            args.extend(pkgs);
            ejecutarComando("pacman", &args)
        }
        FamiliaDistro::Fedora => {
            let hdr = format!("kernel-devel-{kver}");
            let mut pkgs = vec!["dkms", "gcc", "make", "elfutils-libelf-devel", "binutils"];
            if !Path::new(&format!("/lib/modules/{kver}/build/Makefile")).exists() {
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
            if !Path::new(&format!("/lib/modules/{kver}/build/Makefile")).exists() {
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
                Err(format!("apt-get install termino con estado {estado}"))
            }
        }
        FamiliaDistro::Ostree | FamiliaDistro::Generica => Ok(()),
    }
}

fn registrarModuloDkms(dirOrigen: &Path, paquete: &str, kver: &str) -> Result<(), String> {
    if !dirOrigen.is_dir() {
        return Err(format!("falta el directorio fuente del modulo: {}", dirOrigen.display()));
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
    ejecutarComando("dkms", &["install", "-m", paquete, "-v", VERSION, "-k", kver])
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

/// Inserta `initrd /bc250-s3.cpio` antes del initrd principal y agrega `nvme.poll_queues=1` y `resume=` en BLS.
pub fn actualizarEntradaSystemdBoot(contenido: &str) -> Option<String> {
    actualizarEntradaSystemdBootConResume(contenido, &resumeArgsParaKernel())
}

pub fn actualizarEntradaSystemdBootConResume(contenido: &str, resumeArgs: &str) -> Option<String> {
    let mut cambio = false;
    let mut lineas = Vec::new();
    let yaTieneCpio = contenido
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

fn configurarInitramfsYAcpi(info: &InfoPlataforma) -> Result<(), String> {
    let bytesCpio = construirCpioSsdt(SSDT_S3_AML);
    escribirAtomico(Path::new(RUTA_ACPI_CPIO), &bytesCpio)?;

    match info.initramfs {
        HerramientaInitramfs::Dracut => {
            // En dracut acpi_override NO aparece en --list-modules: es una opcion nativa de dracut.conf.d.
            escribirAtomico(&Path::new(DIR_CONFIG).join("acpi/SSDT-S3.aml"), SSDT_S3_AML)?;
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
        }
        HerramientaInitramfs::InitramfsTools => {
            let gancho = Path::new("/etc/initramfs-tools/hooks/bc250-s3");
            let script = "#!/bin/sh\nPREREQ=\"\"\ncase \"$1\" in prereqs) echo \"$PREREQ\"; exit 0;; esac\n. /usr/share/initramfs-tools/hook-functions\nmkdir -p \"${DESTDIR}/kernel/firmware/acpi\"\ncp /etc/bc250-native-sleep/acpi/SSDT-S3.aml \"${DESTDIR}/kernel/firmware/acpi/SSDT-S3.aml\"\n";
            escribirAtomico(&Path::new(DIR_CONFIG).join("acpi/SSDT-S3.aml"), SSDT_S3_AML)?;
            escribirAtomico(gancho, script.as_bytes())?;
            let _ = Command::new("chmod").args(["0755", &gancho.to_string_lossy()]).status();
            ejecutarComando("update-initramfs", &["-u", "-k", "all"])?;
        }
        HerramientaInitramfs::Mkinitcpio => {
            if info.gestorArranque == GestorArranque::Grub {
                escribirAtomico(
                    Path::new("/etc/default/grub.d/90-bc250-sleep.cfg"),
                    b"GRUB_EARLY_INITRD_LINUX_CUSTOM=\"bc250-s3.cpio\"\nGRUB_CMDLINE_LINUX_DEFAULT=\"${GRUB_CMDLINE_LINUX_DEFAULT} nvme.poll_queues=1\"\n",
                )?;
                if Path::new("/boot/grub/grub.cfg").exists() {
                    let _ = ejecutarComando("grub-mkconfig", &["-o", "/boot/grub/grub.cfg"]);
                }
            } else if info.gestorArranque == GestorArranque::Limine {
                let limine = Path::new("/etc/default/limine");
                if limine.exists() {
                    let texto = fs::read_to_string(limine).unwrap_or_default();
                    if !texto.contains("nvme.poll_queues=1") {
                        let nuevo = format!("{texto}\nKERNEL_CMDLINE[default]+=\" nvme.poll_queues=1\"\n");
                        let _ = escribirAtomico(limine, nuevo.as_bytes());
                    }
                    let _ = Command::new("limine-update").status();
                }
            }
        }
        HerramientaInitramfs::RpmOstree => {
            let actual = Command::new("rpm-ostree")
                .args(["kargs"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            if !actual.contains("nvme.poll_queues=1") {
                let _ = ejecutarComando("rpm-ostree", &["kargs", "--append=nvme.poll_queues=1"]);
            }
        }
        HerramientaInitramfs::Desconocida => {}
    }

    // En Fedora/RHEL/Nobara (grubby + BLS), persistir kargs en todas las entradas y en /etc/kernel/cmdline
    // para que sobrevivan a futuras actualizaciones de kernel.
    if Command::new("grubby").arg("--version").output().is_ok() {
        let resumeArgs = resumeArgsParaKernel();
        let mut kargs = "nvme.poll_queues=1".to_string();
        if !resumeArgs.is_empty() {
            kargs.push(' ');
            kargs.push_str(&resumeArgs);
        }
        let _ = Command::new("grubby")
            .args(["--update-kernel=ALL", &format!("--args={kargs}")])
            .status();
    }

    // Si dracut ya embebe SSDT-S3 en el initramfs, evitar inyectar tambien bc250-s3.cpio en BLS (duplicado).
    if info.gestorArranque == GestorArranque::SystemdBoot
        && info.initramfs != HerramientaInitramfs::Dracut
    {
        for (raizEsp, dirEntradas) in [
            ("/boot", "/boot/loader/entries"),
            ("/efi", "/efi/loader/entries"),
            ("/boot/efi", "/boot/efi/loader/entries"),
        ] {
            let ruta = Path::new(dirEntradas);
            if ruta.is_dir() {
                let destinoCpio = Path::new(raizEsp).join("bc250-s3.cpio");
                escribirAtomico(&destinoCpio, &bytesCpio)?;
                if let Ok(entradas) = fs::read_dir(ruta) {
                    for entrada in entradas.flatten() {
                        let ep = entrada.path();
                        if ep.extension().and_then(|s| s.to_str()) == Some("conf") {
                            let contenido = fs::read_to_string(&ep).unwrap_or_default();
                            if let Some(actualizado) = actualizarEntradaSystemdBoot(&contenido) {
                                let _ = escribirAtomico(&ep, actualizado.as_bytes());
                            }
                        }
                    }
                }
            }
        }
    } else if info.gestorArranque == GestorArranque::Grub && info.familia != FamiliaDistro::Arch {
        escribirAtomico(
            Path::new("/etc/default/grub.d/90-bc250-sleep.cfg"),
            b"GRUB_EARLY_INITRD_LINUX_CUSTOM=\"bc250-s3.cpio\"\nGRUB_CMDLINE_LINUX_DEFAULT=\"${GRUB_CMDLINE_LINUX_DEFAULT} nvme.poll_queues=1\"\n",
        )?;
        if Command::new("update-grub").status().is_err() && Path::new("/boot/grub2/grub.cfg").exists() {
            let _ = Command::new("grub2-mkconfig").args(["-o", "/boot/grub2/grub.cfg"]).status();
        }
    }
    Ok(())
}

pub fn instalar(rutaOrigen: &Path) -> Result<String, String> {
    exigirRoot()?;
    if !esPlacaBc250(Path::new(RUTA_DMI_PLACA)) {
        return Err("Instalacion cancelada: la placa DMI no es AMD BC-250.".to_string());
    }
    let info = detectarPlataforma();
    instalarPaquetesDkms(&info)?;

    if !info.familia.esInmutable() {
        registrarModuloDkms(&rutaOrigen.join("kernel/bc250_pm"), "bc250-pm", &info.versionKernel)?;
        registrarModuloDkms(&rutaOrigen.join("kernel/gfxcsb"), "bc250-gfxcsb", &info.versionKernel)?;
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

    match asegurarParcheDcBtc()? {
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

pub fn desinstalar() -> Result<Vec<String>, String> {
    exigirRoot()?;
    let mut mensajes = Vec::new();
    let _ = Command::new("systemctl").args(["disable", "bc250-native-sleep-boot.service"]).status();
    for ruta in [
        RUTA_SERVICIO_ARRANQUE,
        RUTA_DROPIN_SUSPENDER,
        RUTA_DROPIN_HIBERNAR,
        RUTA_DROPIN_APAGAR,
        RUTA_ACPI_CPIO,
        "/efi/bc250-s3.cpio",
        "/boot/efi/bc250-s3.cpio",
    ] {
        let _ = fs::remove_file(ruta);
    }
    let _ = fs::remove_file("/etc/dracut.conf.d/90-bc250-sleep.conf");
    let _ = fs::remove_file("/etc/dracut.conf.d/90-bc250-sleep-resume.conf");
    let _ = fs::remove_file("/etc/systemd/sleep.conf.d/90-bc250-native-sleep.conf");
    let _ = fs::remove_file("/etc/initramfs-tools/hooks/bc250-s3");
    let _ = fs::remove_file("/etc/default/grub.d/90-bc250-sleep.cfg");
    let _ = Command::new("systemctl").args(["daemon-reload"]).status();

    for pkg in ["bc250-pm", "bc250-gfxcsb"] {
        let _ = Command::new("dkms").args(["remove", &format!("{pkg}/{VERSION}"), "--all"]).status();
        let _ = fs::remove_dir_all(Path::new("/usr/src").join(format!("{pkg}-{VERSION}")));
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
        let res = actualizarEntradaSystemdBoot(bls).unwrap();
        let lineas: Vec<&str> = res.lines().collect();
        assert_eq!(lineas[1], "options root=UUID=123 quiet nvme.poll_queues=1");
        assert_eq!(lineas[2], "initrd /bc250-s3.cpio");
        assert_eq!(lineas[3], "initrd /initramfs.img");
        assert!(actualizarEntradaSystemdBoot(&res).is_none());
    }
}
