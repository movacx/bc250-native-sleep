// SPDX-License-Identifier: GPL-2.0-only
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::suspension::{
    ConfiguracionSuspension, ModoDiscoHibernacion, ModoSuspension, DIR_CONFIG, DIR_ESTADO,
    NOMBRE_PLACA,
};

pub fn leerLimpio(ruta: &Path) -> String {
    fs::read_to_string(ruta)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn escribirAtomico(ruta: &Path, datos: &[u8]) -> Result<(), String> {
    if let Some(padre) = ruta.parent() {
        fs::create_dir_all(padre)
            .map_err(|e| format!("no se pudo crear el directorio {}: {e}", padre.display()))?;
    }
    let temporal = PathBuf::from(format!("{}.tmp.{}", ruta.display(), std::process::id()));
    let mut archivo = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temporal)
        .map_err(|e| format!("no se pudo abrir {}: {e}", temporal.display()))?;
    archivo
        .write_all(datos)
        .and_then(|_| archivo.sync_all())
        .map_err(|e| format!("no se pudo escribir {}: {e}", temporal.display()))?;
    fs::rename(&temporal, ruta)
        .map_err(|e| format!("no se pudo reemplazar {}: {e}", ruta.display()))
}

pub fn registrarLog(mensaje: &str) {
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let segs = ahora.as_secs();
    let ms = ahora.subsec_millis();
    // Formato legible UTC/local aproximado HH:MM:SS.mmm + epoch en segundos
    let hh = (segs % 86400) / 3600;
    let mm = (segs % 3600) / 60;
    let ss = segs % 60;
    let linea = format!("[{segs} {hh:02}:{mm:02}:{ss:02}.{ms:03}] {mensaje}\n");
    let _ = fs::create_dir_all(DIR_ESTADO);
    if let Ok(mut archivo) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(Path::new(DIR_ESTADO).join("sleep.log"))
    {
        let _ = archivo.write_all(linea.as_bytes());
    }
    if let Ok(mut kmsg) = OpenOptions::new().write(true).open("/dev/kmsg") {
        let _ = writeln!(kmsg, "bc250-native-sleep: {mensaje}");
    }
}

pub fn esPlacaBc250(rutaPlaca: &Path) -> bool {
    leerLimpio(rutaPlaca) == NOMBRE_PLACA
}

pub fn cargarConfiguracion() -> ConfiguracionSuspension {
    let mut config = ConfiguracionSuspension::default();
    if let Ok(modoEnv) = std::env::var("BC250_SLEEP_MODE") {
        if let Some(m) = ModoSuspension::analizar(&modoEnv) {
            config.modo = m;
        }
    } else {
        let archivoModo = Path::new(DIR_CONFIG).join("mode");
        if let Some(m) = ModoSuspension::analizar(&leerLimpio(&archivoModo)) {
            config.modo = m;
        }
    }
    if let Ok(diskEnv) = std::env::var("BC250_HIBERNATE_DISK_MODE") {
        if let Some(dm) = ModoDiscoHibernacion::analizar(&diskEnv) {
            config.modoDiscoHibernacion = dm;
        }
    } else {
        let archivoDisco = Path::new(DIR_CONFIG).join("hibernate-mode");
        if let Some(dm) = ModoDiscoHibernacion::analizar(&leerLimpio(&archivoDisco)) {
            config.modoDiscoHibernacion = dm;
        }
    }
    let archivoConfig = Path::new(DIR_CONFIG).join("config");
    if let Ok(texto) = fs::read_to_string(archivoConfig) {
        for linea in texto.lines() {
            let linea = linea.trim();
            if linea.is_empty() || linea.starts_with('#') {
                continue;
            }
            if let Some((clave, valor)) = linea.split_once('=') {
                let limpio = valor.trim().trim_matches('"').trim_matches('\'');
                match clave.trim() {
                    "BC250_STOP_UNITS" => {
                        config.unidadesDetener = limpio.split_whitespace().map(str::to_string).collect();
                    }
                    "BC250_RESTART_UNITS" => {
                        config.unidadesReiniciar = limpio.split_whitespace().map(str::to_string).collect();
                    }
                    "BC250_HIBERNATE_DISK_MODE" => {
                        if let Some(dm) = ModoDiscoHibernacion::analizar(limpio) {
                            config.modoDiscoHibernacion = dm;
                        }
                    }
                    "BC250_PAUSE_FREEZE_GAME" => {
                        config.pausaCongelarJuego = matches!(limpio, "1" | "true" | "yes" | "on");
                    }
                    "BC250_PAUSE_MUTE_AUDIO" => {
                        config.pausaMutearAudio = matches!(limpio, "1" | "true" | "yes" | "on");
                    }
                    "BC250_PAUSE_QUIET_FANS" => {
                        config.pausaSilenciarVentiladores = matches!(limpio, "1" | "true" | "yes" | "on");
                    }
                    "BC250_PAUSE_FAN_PWM" => {
                        if let Ok(pwm) = limpio.parse::<u8>() {
                            config.pausaFanPwm = pwm.min(128);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    config
}
