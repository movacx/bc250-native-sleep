// SPDX-License-Identifier: GPL-2.0-only
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const NOMBRE_PLACA: &str = "AMD BC-250";
pub const DIR_CONFIG: &str = "/etc/bc250-native-sleep";
pub const DIR_ESTADO: &str = "/var/lib/bc250-native-sleep";
pub const DIR_EJECUCION: &str = "/run/bc250-native-sleep";
pub const RUTA_BINARIO: &str = "/usr/local/bin/bc250-native-sleep";
pub const RUTA_ACPI_CPIO: &str = "/boot/bc250-s3.cpio";
pub const RUTA_SERVICIO_ARRANQUE: &str = "/etc/systemd/system/bc250-native-sleep-boot.service";
pub const RUTA_DROPIN_SUSPENDER: &str = "/etc/systemd/system/systemd-suspend.service.d/bc250-native-sleep.conf";
pub const RUTA_DROPIN_HIBERNAR: &str = "/etc/systemd/system/systemd-hibernate.service.d/bc250-native-sleep.conf";
pub const RUTA_DROPIN_APAGAR: &str = "/etc/systemd/system/systemd-poweroff.service.d/bc250-native-sleep.conf";
pub const RUTA_DMI_PLACA: &str = "/sys/class/dmi/id/board_name";
pub const RUTA_DMI_BIOS: &str = "/sys/class/dmi/id/bios_version";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoSuspension {
    S3,
    Hibernar,
    Pausa,
}

impl ModoSuspension {
    pub fn comoTexto(self) -> &'static str {
        match self {
            ModoSuspension::S3 => "s3",
            ModoSuspension::Hibernar => "hibernate",
            ModoSuspension::Pausa => "pause",
        }
    }

    pub fn analizar(texto: &str) -> Option<Self> {
        match texto.trim().to_ascii_lowercase().as_str() {
            "s3" | "deep" => Some(ModoSuspension::S3),
            "hibernate" | "hibernar" | "disk" | "s4" => Some(ModoSuspension::Hibernar),
            "pause" | "pausa" | "fake" | "fake-sleep" => Some(ModoSuspension::Pausa),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoDiscoHibernacion {
    Platform,
    Shutdown,
}

impl ModoDiscoHibernacion {
    pub fn comoTexto(self) -> &'static str {
        match self {
            ModoDiscoHibernacion::Platform => "platform",
            ModoDiscoHibernacion::Shutdown => "shutdown",
        }
    }

    pub fn analizar(texto: &str) -> Option<Self> {
        match texto.trim().to_ascii_lowercase().as_str() {
            "platform" | "acpi" => Some(ModoDiscoHibernacion::Platform),
            "shutdown" | "poweroff" => Some(ModoDiscoHibernacion::Shutdown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoApagado {
    Normal,
    DespertarUsb,
}

impl ModoApagado {
    pub fn comoTexto(self) -> &'static str {
        match self {
            ModoApagado::Normal => "default",
            ModoApagado::DespertarUsb => "wake",
        }
    }

    pub fn analizar(texto: &str) -> Option<Self> {
        match texto.trim().to_ascii_lowercase().as_str() {
            "default" | "normal" => Some(ModoApagado::Normal),
            "wake" | "usb" | "despertar" => Some(ModoApagado::DespertarUsb),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfiguracionSuspension {
    pub modo: ModoSuspension,
    pub modoDiscoHibernacion: ModoDiscoHibernacion,
    pub unidadesDetener: Vec<String>,
    pub unidadesReiniciar: Vec<String>,
    pub pausaCongelarJuego: bool,
    pub pausaMutearAudio: bool,
    pub pausaSilenciarVentiladores: bool,
    pub pausaFanPwm: u8,
}

impl Default for ConfiguracionSuspension {
    fn default() -> Self {
        Self {
            modo: ModoSuspension::S3,
            modoDiscoHibernacion: ModoDiscoHibernacion::Platform,
            unidadesDetener: vec![
                "cyan-skillfish-governor-smu.service".to_string(),
                "bc250-cu-live-manager.service".to_string(),
                "bc250-smu-oc.service".to_string(),
                "bc250-fan-control.service".to_string(),
                "coolercontrold.service".to_string(),
            ],
            unidadesReiniciar: vec!["bc250-cu-live-manager.service".to_string()],
            pausaCongelarJuego: true,
            pausaMutearAudio: true,
            pausaSilenciarVentiladores: true,
            pausaFanPwm: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoParcheEfi {
    YaParcheado,
    ParcheadoRequiereReinicio,
    BiosNoSoportada,
    NoEncontrado,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModoGfxcsb {
    SiempreLimpiaEstado,
    Desplazamiento(String),
    NoDisponible,
}

#[derive(Debug, Clone)]
pub struct EstadoSuspension {
    pub version: &'static str,
    pub esPlacaBc250: bool,
    pub bios: String,
    pub distro: String,
    pub familia: String,
    pub initramfs: String,
    pub gestorArranque: String,
    pub instalado: bool,
    pub modo: ModoSuspension,
    pub modoApagado: ModoApagado,
    pub modoDiscoHibernacion: ModoDiscoHibernacion,
    pub s3Listo: bool,
    pub tablaS3Cargada: bool,
    pub hibernacionLista: bool,
    pub swapHibernacionDisponible: bool,
    pub resumeConfigurado: bool,
    pub nvmePollQueues: bool,
    pub pausaActiva: bool,
    pub moduloPmCargado: bool,
    pub requiereReinicio: bool,
    pub desbloqueado8Nucleos: bool,
    pub hilosPresentes: usize,
    pub hilosEnLinea: String,
    pub cantidadHilosExtra: usize,
    pub problemas: Vec<String>,
}
