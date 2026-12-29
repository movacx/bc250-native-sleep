// SPDX-License-Identifier: GPL-2.0-only
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::repository::repositorioArchivos::registrarLog;
use crate::repository::repositorioKmod::{cargarBc250Pm, escribirParametroBc250Pm};
use crate::service::servicioSuspension::armarDespertarUsb;

fn buscarParticionSwap() -> Option<String> {
    let swaps = fs::read_to_string("/proc/swaps").ok()?;
    for linea in swaps.lines().skip(1) {
        let mut partes = linea.split_whitespace();
        let dispositivo = partes.next()?;
        let tipo = partes.next()?;
        if tipo == "partition" {
            return Some(dispositivo.to_string());
        }
    }
    None
}

fn obtenerMayorMenor(dispositivo: &str) -> Option<String> {
    let salida = Command::new("lsblk")
        .args(["-dno", "MAJ:MIN", dispositivo])
        .output()
        .ok()?;
    if !salida.status.success() {
        return None;
    }
    let texto = String::from_utf8_lossy(&salida.stdout).trim().to_string();
    if texto.is_empty() { None } else { Some(texto) }
}

pub fn apagarConDespertarUsb() {
    if let Err(err) = cargarBc250Pm(&["gpe=11", "gpe_s5=1", "rwdt=0"]) {
        registrarLog(&format!("apagado: bc250_pm no disponible ({err}); apagado normal."));
        return;
    }
    let _ = escribirParametroBc250Pm("gpe", "11");
    let _ = escribirParametroBc250Pm("gpe_s5", "1");
    let _ = escribirParametroBc250Pm("rwdt", "0");
    armarDespertarUsb();

    let mut dispositivoZram: Option<String> = None;
    let swap = match buscarParticionSwap() {
        Some(s) => s,
        None => {
            let _ = Command::new("modprobe").arg("zram").status();
            let Ok(salida) = Command::new("zramctl").args(["--find", "--size", "2G"]).output() else {
                registrarLog("apagado: zramctl fallo; apagado normal.");
                return;
            };
            if !salida.status.success() {
                registrarLog("apagado: sin dispositivo zram; apagado normal.");
                return;
            }
            let dev = String::from_utf8_lossy(&salida.stdout).trim().to_string();
            if dev.is_empty() {
                return;
            }
            let mk = Command::new("mkswap").arg(&dev).status().map(|s| s.success()).unwrap_or(false);
            let on = Command::new("swapon").arg(&dev).status().map(|s| s.success()).unwrap_or(false);
            if !mk || !on {
                registrarLog("apagado: no se pudo activar swap en zram; apagado normal.");
                return;
            }
            dispositivoZram = Some(dev.clone());
            dev
        }
    };

    let limpiarZram = |zram: &Option<String>| {
        if let Some(dev) = zram {
            let _ = Command::new("swapoff").arg(dev).status();
        }
    };

    let Some(numeroDispositivo) = obtenerMayorMenor(&swap) else {
        registrarLog("apagado: no se pudo resolver MAJ:MIN; apagado normal.");
        limpiarZram(&dispositivoZram);
        return;
    };

    let _ = fs::write("/sys/power/resume_offset", "0");
    if fs::write("/sys/power/resume", &numeroDispositivo).is_err()
        || fs::write("/sys/power/image_size", "0").is_err()
        || fs::write("/sys/power/disk", "platform").is_err()
    {
        registrarLog("apagado: el kernel rechazo los parametros de imagen; apagado normal.");
        limpiarZram(&dispositivoZram);
        return;
    }

    let _ = Command::new("sync").status();
    let _ = fs::write("/proc/sys/vm/drop_caches", "3");
    let _ = Command::new("sync").status();

    registrarLog(&format!("apagado: entrando a S4 con despertar USB via {swap} ({numeroDispositivo})"));
    if let Err(err) = fs::write(Path::new("/sys/power/state"), "disk") {
        registrarLog(&format!("apagado: retorno inesperado ({err}); apagado normal."));
        limpiarZram(&dispositivoZram);
    }
}
