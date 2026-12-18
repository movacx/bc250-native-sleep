// SPDX-License-Identifier: GPL-2.0-only
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::suspension::{ModoGfxcsb, DIR_CONFIG, DIR_EJECUCION};

pub fn estaModuloCargado(nombre: &str) -> bool {
    let prefijo = format!("{nombre} ");
    fs::read_to_string("/proc/modules")
        .map(|s| s.lines().any(|l| l.starts_with(&prefijo)))
        .unwrap_or(false)
}

pub fn cargarBc250Pm(argumentos: &[&str]) -> Result<(), String> {
    if estaModuloCargado("bc250_pm") {
        return Ok(());
    }
    if Command::new("modprobe")
        .arg("bc250_pm")
        .args(argumentos)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return Ok(());
    }
    let ko = Path::new(DIR_CONFIG).join("modules/bc250_pm.ko");
    if ko.exists()
        && Command::new("insmod")
            .arg(&ko)
            .args(argumentos)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    {
        return Ok(());
    }
    Err("no se pudo cargar el modulo bc250_pm (ni por modprobe DKMS ni por insmod)".to_string())
}

pub fn recargarBc250Pm(argumentos: &[&str]) -> Result<(), String> {
    descargarModulo("bc250_pm");
    cargarBc250Pm(argumentos)
}

pub fn descargarModulo(nombre: &str) {
    if estaModuloCargado(nombre) {
        let _ = Command::new("rmmod").arg(nombre).status();
    }
}

pub fn escribirParametroBc250Pm(parametro: &str, valor: &str) -> Result<(), String> {
    let ruta = Path::new("/sys/module/bc250_pm/parameters").join(parametro);
    fs::write(&ruta, valor).map_err(|e| format!("no se pudo escribir {}: {e}", ruta.display()))
}

fn localizarModuloAmdgpu(kver: &str) -> Option<PathBuf> {
    if let Ok(sal) = Command::new("modinfo").args(["-k", kver, "-n", "amdgpu"]).output() {
        if sal.status.success() {
            let ruta = PathBuf::from(String::from_utf8_lossy(&sal.stdout).trim());
            if ruta.is_file() {
                return Some(ruta);
            }
        }
    }
    let base = Path::new("/usr/lib/modules").join(kver).join("kernel/drivers/gpu/drm/amd/amdgpu");
    for nombre in ["amdgpu.ko.zst", "amdgpu.ko.xz", "amdgpu.ko.gz", "amdgpu.ko"] {
        let cand = base.join(nombre);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn analizarDesensambladoGfx(desensamblado: &str) -> ModoGfxcsb {
    let leeEstructura = desensamblado.lines().any(|l| {
        (l.contains("cmpb ") || l.contains("testb ") || l.contains("movb ")
            || l.contains("movzbl ") || l.contains("movzbw ") || l.contains("movsbl "))
            && l.contains("(%r")
    });
    if !leeEstructura {
        return ModoGfxcsb::SiempreLimpiaEstado;
    }
    let mut vioWaitForIdle = false;
    let mut desplazamiento: Option<String> = None;
    for linea in desensamblado.lines() {
        if linea.contains("call") && linea.contains("wait_for_idle") {
            vioWaitForIdle = true;
            continue;
        }
        if vioWaitForIdle && linea.contains("movb") && linea.contains("$0x1,0x") {
            if let Some(pos) = linea.find("$0x1,0x") {
                let resto = &linea[pos + 5..];
                if let Some(fin) = resto.find("(%r") {
                    desplazamiento = Some(resto[..fin].to_string());
                    break;
                }
            }
        }
    }
    let Some(off) = desplazamiento else {
        return ModoGfxcsb::NoDisponible;
    };
    let esperado = format!("$0x0,{off}(%r");
    if desensamblado.lines().any(|l| l.contains("cmpb") && l.contains(&esperado)) {
        ModoGfxcsb::Desplazamiento(off)
    } else {
        ModoGfxcsb::NoDisponible
    }
}

pub fn sondearModoGfxcsb() -> ModoGfxcsb {
    if Path::new(DIR_EJECUCION).join("clear-state-always").exists() {
        return ModoGfxcsb::SiempreLimpiaEstado;
    }
    let kver = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let cache = Path::new(DIR_EJECUCION).join(format!("gfxcsb-offset-{kver}"));
    if let Ok(texto) = fs::read_to_string(&cache) {
        let t = texto.trim();
        if t == "none" {
            return ModoGfxcsb::SiempreLimpiaEstado;
        }
        if !t.is_empty() {
            return ModoGfxcsb::Desplazamiento(t.to_string());
        }
    }
    let Some(rutaKo) = localizarModuloAmdgpu(&kver) else {
        return ModoGfxcsb::NoDisponible;
    };
    let tmpDir = std::env::temp_dir().join(format!("bc250-gfxcsb-{}", std::process::id()));
    let _ = fs::create_dir_all(&tmpDir);
    let koDescomprimido = tmpDir.join("amdgpu.ko");

    let ext = rutaKo.extension().and_then(|s| s.to_str()).unwrap_or("");
    let ok = match ext {
        "zst" => Command::new("zstd").args(["-dcq", &rutaKo.to_string_lossy(), "-o", &koDescomprimido.to_string_lossy()]).status().map(|s| s.success()).unwrap_or(false),
        "xz" => Command::new("xz").args(["-dc", &rutaKo.to_string_lossy()]).output().ok().filter(|o| o.status.success()).and_then(|o| fs::write(&koDescomprimido, o.stdout).ok()).is_some(),
        "gz" => Command::new("gzip").args(["-dc", &rutaKo.to_string_lossy()]).output().ok().filter(|o| o.status.success()).and_then(|o| fs::write(&koDescomprimido, o.stdout).ok()).is_some(),
        _ => fs::copy(&rutaKo, &koDescomprimido).is_ok(),
    };
    if !ok {
        let _ = fs::remove_dir_all(&tmpDir);
        return ModoGfxcsb::NoDisponible;
    }

    let simbolo = Command::new("objdump")
        .args(["-t", &koDescomprimido.to_string_lossy()])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.split_whitespace().last())
                .find(|s| s.starts_with("gfx_v10_0_cp_gfx_start"))
                .map(str::to_string)
        });

    let modo = if let Some(sym) = simbolo {
        let dis = Command::new("objdump")
            .args(["-d", "--no-show-raw-insn", &format!("--disassemble={sym}"), &koDescomprimido.to_string_lossy()])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        analizarDesensambladoGfx(&dis)
    } else {
        ModoGfxcsb::NoDisponible
    };
    let _ = fs::remove_dir_all(&tmpDir);

    match &modo {
        ModoGfxcsb::SiempreLimpiaEstado => {
            let _ = fs::create_dir_all(DIR_EJECUCION);
            let _ = fs::write(Path::new(DIR_EJECUCION).join("clear-state-always"), "1\n");
            let _ = fs::write(&cache, "none\n");
        }
        ModoGfxcsb::Desplazamiento(off) => {
            let _ = fs::create_dir_all(DIR_EJECUCION);
            let _ = fs::write(&cache, format!("{off}\n"));
        }
        ModoGfxcsb::NoDisponible => {}
    }
    modo
}

pub fn cargarGfxcsbSiNecesario() -> Result<bool, String> {
    if estaModuloCargado("gfxcsb") {
        return Ok(true);
    }
    match sondearModoGfxcsb() {
        ModoGfxcsb::SiempreLimpiaEstado => Ok(false),
        ModoGfxcsb::NoDisponible => Err("desplazamiento gfxcsb no disponible para este kernel".to_string()),
        ModoGfxcsb::Desplazamiento(desp) => {
            let argOff = format!("off={desp}");
            let cargado = Command::new("modprobe")
                .args(["gfxcsb", &argOff, "clear=0"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
                || {
                    let ko = Path::new(DIR_CONFIG).join("modules/gfxcsb.ko");
                    ko.exists()
                        && Command::new("insmod")
                            .arg(&ko)
                            .args([&argOff, "clear=0"])
                            .status()
                            .map(|s| s.success())
                            .unwrap_or(false)
                };
            if !cargado {
                return Err("no se pudo cargar el modulo gfxcsb".to_string());
            }
            // Validar que el desplazamiento realmente apunta a una bandera booleana (0 o 1)
            let flag = fs::read_to_string("/sys/module/gfxcsb/parameters/flag")
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if flag == "0" || flag == "1" {
                let _ = fs::write("/sys/module/gfxcsb/parameters/clear", "1");
                Ok(true)
            } else {
                descargarModulo("gfxcsb");
                Err(format!(
                    "gfxcsb leyo un valor invalido en flag ('{flag}'); modulo descargado por seguridad"
                ))
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn detecta_amdgpu_moderno_sin_bandera_clear_state() {
        let asm = "0000000000000000 <gfx_v10_0_cp_gfx_start>:\n  push %rbp\n  callq wait_for_idle\n  retq\n";
        assert_eq!(analizarDesensambladoGfx(asm), ModoGfxcsb::SiempreLimpiaEstado);
    }

    #[test]
    fn extrae_desplazamiento_en_amdgpu_con_bandera() {
        let asm = "0000000000000000 <gfx_v10_0_cp_gfx_start>:\n  cmpb $0x0,0x12a8(%r12)\n  callq wait_for_idle\n  movb $0x1,0x12a8(%r12)\n";
        assert_eq!(
            analizarDesensambladoGfx(asm),
            ModoGfxcsb::Desplazamiento("0x12a8".to_string())
        );
    }
}
