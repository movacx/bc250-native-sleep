// SPDX-License-Identifier: GPL-2.0-only

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FamiliaDistro {
    SteamOS,
    Ostree,
    Arch,
    Fedora,
    Ubuntu,
    Debian,
    Generica,
}

impl FamiliaDistro {
    pub fn comoTexto(self) -> &'static str {
        match self {
            FamiliaDistro::SteamOS => "steamos",
            FamiliaDistro::Ostree => "ostree",
            FamiliaDistro::Arch => "arch",
            FamiliaDistro::Fedora => "fedora",
            FamiliaDistro::Ubuntu => "ubuntu",
            FamiliaDistro::Debian => "debian",
            FamiliaDistro::Generica => "generic",
        }
    }

    pub fn esInmutable(self) -> bool {
        matches!(self, FamiliaDistro::SteamOS | FamiliaDistro::Ostree)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HerramientaInitramfs {
    Mkinitcpio,
    Dracut,
    InitramfsTools,
    RpmOstree,
    Desconocida,
}

impl HerramientaInitramfs {
    pub fn comoTexto(self) -> &'static str {
        match self {
            HerramientaInitramfs::Mkinitcpio => "mkinitcpio",
            HerramientaInitramfs::Dracut => "dracut",
            HerramientaInitramfs::InitramfsTools => "initramfs-tools",
            HerramientaInitramfs::RpmOstree => "rpm-ostree",
            HerramientaInitramfs::Desconocida => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestorArranque {
    Grub,
    SystemdBoot,
    Limine,
    Refind,
    Desconocido,
}

impl GestorArranque {
    pub fn comoTexto(self) -> &'static str {
        match self {
            GestorArranque::Grub => "grub",
            GestorArranque::SystemdBoot => "systemd-boot",
            GestorArranque::Limine => "limine",
            GestorArranque::Refind => "refind",
            GestorArranque::Desconocido => "unknown",
        }
    }
}

#[derive(Debug, Clone)]
pub struct InfoPlataforma {
    pub idDistro: String,
    pub familia: FamiliaDistro,
    pub initramfs: HerramientaInitramfs,
    pub gestorArranque: GestorArranque,
    pub versionKernel: String,
    pub kernelConClang: bool,
}
