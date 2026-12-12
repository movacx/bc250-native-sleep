// SPDX-License-Identifier: GPL-2.0-only
use std::collections::BTreeMap;
use std::path::Path;

use crate::model::plataforma::{
    FamiliaDistro, GestorArranque, HerramientaInitramfs, InfoPlataforma,
};

pub fn analizarOsRelease(contenido: &str) -> BTreeMap<String, String> {
    let mut mapa = BTreeMap::new();
    for linea in contenido.lines() {
        let linea = linea.trim();
        if linea.is_empty() || linea.starts_with('#') {
            continue;
        }
        if let Some((clave, valor)) = linea.split_once('=') {
            let limpio = valor.trim().trim_matches('"').trim_matches('\'').to_string();
            mapa.insert(clave.trim().to_string(), limpio);
        }
    }
    mapa
}

pub fn clasificarFamilia(osRelease: &BTreeMap<String, String>, ostreeActivo: bool) -> FamiliaDistro {
    let id = osRelease.get("ID").map(String::as_str).unwrap_or("").to_ascii_lowercase();
    let idLike = osRelease.get("ID_LIKE").map(String::as_str).unwrap_or("").to_ascii_lowercase();
    let nombre = osRelease.get("NAME").map(String::as_str).unwrap_or("").to_ascii_lowercase();
    let variante = osRelease.get("VARIANT_ID").map(String::as_str).unwrap_or("").to_ascii_lowercase();
    let combinado = format!("{id} {idLike} {nombre} {variante}");

    if combinado.contains("steamos") || combinado.contains("steamdeck") || combinado.contains("holo") {
        return FamiliaDistro::SteamOS;
    }
    if ostreeActivo
        || combinado.contains("bazzite")
        || combinado.contains("ublue")
        || combinado.contains("silverblue")
        || combinado.contains("kinoite")
    {
        return FamiliaDistro::Ostree;
    }
    let tokens: Vec<&str> = idLike.split_whitespace().collect();
    if matches!(id.as_str(), "arch" | "cachyos" | "manjaro" | "artix" | "endeavouros" | "garuda")
        || tokens.contains(&"arch")
    {
        return FamiliaDistro::Arch;
    }
    if id == "ubuntu" || tokens.contains(&"ubuntu") {
        return FamiliaDistro::Ubuntu;
    }
    if id == "debian" || id == "devuan" || tokens.contains(&"debian") {
        return FamiliaDistro::Debian;
    }
    if id == "fedora" || id == "nobara" || tokens.contains(&"fedora") {
        return FamiliaDistro::Fedora;
    }
    FamiliaDistro::Generica
}

pub fn detectarInitramfs(raiz: &Path, familia: FamiliaDistro) -> HerramientaInitramfs {
    if familia == FamiliaDistro::Ostree {
        return HerramientaInitramfs::RpmOstree;
    }
    if raiz.join("etc/mkinitcpio.conf").exists() || raiz.join("usr/bin/mkinitcpio").exists() {
        return HerramientaInitramfs::Mkinitcpio;
    }
    if raiz.join("usr/bin/dracut").exists()
        || raiz.join("usr/sbin/dracut").exists()
        || raiz.join("etc/dracut.conf.d").exists()
    {
        return HerramientaInitramfs::Dracut;
    }
    if raiz.join("usr/sbin/update-initramfs").exists() || raiz.join("etc/initramfs-tools").exists() {
        return HerramientaInitramfs::InitramfsTools;
    }
    HerramientaInitramfs::Desconocida
}

pub fn detectarGestorArranque(raiz: &Path) -> GestorArranque {
    if raiz.join("etc/default/limine").exists()
        || raiz.join("boot/limine.conf").exists()
        || raiz.join("boot/limine/limine.conf").exists()
    {
        return GestorArranque::Limine;
    }
    if raiz.join("boot/loader/entries").is_dir()
        || raiz.join("efi/loader/entries").is_dir()
        || raiz.join("boot/efi/loader/entries").is_dir()
    {
        return GestorArranque::SystemdBoot;
    }
    if raiz.join("boot/grub").is_dir()
        || raiz.join("boot/grub2").is_dir()
        || raiz.join("etc/default/grub").exists()
    {
        return GestorArranque::Grub;
    }
    if raiz.join("boot/efi/EFI/refind/refind.conf").exists() {
        return GestorArranque::Refind;
    }
    GestorArranque::Desconocido
}

pub fn detectarPlataforma() -> InfoPlataforma {
    let textoOsRelease = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    let mapa = analizarOsRelease(&textoOsRelease);
    let idDistro = mapa.get("ID").cloned().unwrap_or_default();
    let ostreeActivo = Path::new("/run/ostree-booted").exists();
    let familia = clasificarFamilia(&mapa, ostreeActivo);
    let raiz = Path::new("/");
    let initramfs = detectarInitramfs(raiz, familia);
    let gestorArranque = detectarGestorArranque(raiz);
    let versionKernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let rutaKconfig = Path::new("/lib/modules").join(&versionKernel).join("build/.config");
    let kernelConClang = std::fs::read_to_string(&rutaKconfig)
        .map(|c| c.lines().any(|l| l.trim() == "CONFIG_CC_IS_CLANG=y"))
        .unwrap_or_else(|_| {
            std::fs::read_to_string("/proc/version")
                .map(|v| v.to_ascii_lowercase().contains("clang"))
                .unwrap_or(false)
        });
    InfoPlataforma {
        idDistro,
        familia,
        initramfs,
        gestorArranque,
        versionKernel,
        kernelConClang,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn clasifica_todas_las_familias_y_derivadas() {
        for (texto, esperado) in [
            ("ID=steamos\n", FamiliaDistro::SteamOS),
            ("ID=bazzite\nID_LIKE=fedora\n", FamiliaDistro::Ostree),
            ("ID=cachyos\nID_LIKE=arch\n", FamiliaDistro::Arch),
            ("ID=fedora\n", FamiliaDistro::Fedora),
            ("ID=nobara\nID_LIKE=fedora\n", FamiliaDistro::Fedora),
            ("ID=ubuntu\nID_LIKE=debian\n", FamiliaDistro::Ubuntu),
            ("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n", FamiliaDistro::Ubuntu),
            ("ID=debian\n", FamiliaDistro::Debian),
            ("ID=devuan\nID_LIKE=debian\n", FamiliaDistro::Debian),
        ] {
            let mapa = analizarOsRelease(texto);
            assert_eq!(clasificarFamilia(&mapa, false), esperado);
        }
    }
}
