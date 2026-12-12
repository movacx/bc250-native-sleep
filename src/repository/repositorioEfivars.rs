// SPDX-License-Identifier: GPL-2.0-only
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::suspension::{EstadoParcheEfi, DIR_ESTADO, RUTA_DMI_BIOS};
use crate::repository::repositorioArchivos::{escribirAtomico, leerLimpio};

pub const DIR_EFIVARS: &str = "/sys/firmware/efi/efivars";
pub const DESPLAZAMIENTO_AMD_SETUP: usize = 0x6f6;
pub const BYTES_S3_DC_BTC: [u8; 3] = [0x01, 0xb2, 0x02];
pub const ARCHIVO_RESPALDO_BIOS: &str = "bios-before.bin";

pub fn buscarVariableAmdSetup(dirEfivars: &Path) -> Option<PathBuf> {
    let entradas = fs::read_dir(dirEfivars).ok()?;
    for entrada in entradas.flatten() {
        let nombre = entrada.file_name();
        if nombre.to_string_lossy().starts_with("AmdSetup-") {
            return Some(entrada.path());
        }
    }
    None
}

pub fn biosSoportaParcheDcBtc(versionBios: &str) -> bool {
    versionBios.trim().to_ascii_lowercase().starts_with("p3.")
}

pub fn aplicarBytesDcBtc(datos: &mut [u8]) -> Result<(bool, [u8; 3]), String> {
    if datos.len() < 4 + DESPLAZAMIENTO_AMD_SETUP + 3 {
        return Err(format!("variable EFI AmdSetup demasiado corta ({} bytes)", datos.len()));
    }
    let tramo = &mut datos[4 + DESPLAZAMIENTO_AMD_SETUP..4 + DESPLAZAMIENTO_AMD_SETUP + 3];
    let original = [tramo[0], tramo[1], tramo[2]];
    if original == BYTES_S3_DC_BTC {
        return Ok((false, original));
    }
    tramo.copy_from_slice(&BYTES_S3_DC_BTC);
    Ok((true, original))
}

fn quitarAtributoInmutable(ruta: &Path) {
    let _ = Command::new("chattr").arg("-i").arg(ruta).status();
}

pub fn asegurarParcheDcBtc() -> Result<EstadoParcheEfi, String> {
    let bios = leerLimpio(Path::new(RUTA_DMI_BIOS));
    if !biosSoportaParcheDcBtc(&bios) {
        return Ok(EstadoParcheEfi::BiosNoSoportada);
    }
    let Some(rutaVar) = buscarVariableAmdSetup(Path::new(DIR_EFIVARS)) else {
        return Ok(EstadoParcheEfi::NoEncontrado);
    };
    let mut datos = fs::read(&rutaVar)
        .map_err(|e| format!("no se pudo leer {}: {e}", rutaVar.display()))?;
    let (modificado, original) = aplicarBytesDcBtc(&mut datos)?;
    if !modificado {
        return Ok(EstadoParcheEfi::YaParcheado);
    }
    let rutaRespaldo = Path::new(DIR_ESTADO).join(ARCHIVO_RESPALDO_BIOS);
    if !rutaRespaldo.exists() {
        escribirAtomico(&rutaRespaldo, &original)?;
    }
    quitarAtributoInmutable(&rutaVar);
    fs::write(&rutaVar, &datos)
        .map_err(|e| format!("no se pudo escribir {}: {e}", rutaVar.display()))?;
    Ok(EstadoParcheEfi::ParcheadoRequiereReinicio)
}

pub fn restaurarRespaldoDcBtc() -> Result<bool, String> {
    let rutaRespaldo = Path::new(DIR_ESTADO).join(ARCHIVO_RESPALDO_BIOS);
    if !rutaRespaldo.exists() {
        return Ok(false);
    }
    let orig = fs::read(&rutaRespaldo)
        .map_err(|e| format!("no se pudo leer {}: {e}", rutaRespaldo.display()))?;
    if orig.len() != 3 {
        return Err("longitud corrupta en el respaldo de BIOS".to_string());
    }
    let Some(rutaVar) = buscarVariableAmdSetup(Path::new(DIR_EFIVARS)) else {
        return Ok(false);
    };
    let mut datos = fs::read(&rutaVar)
        .map_err(|e| format!("no se pudo leer {}: {e}", rutaVar.display()))?;
    if datos.len() < 4 + DESPLAZAMIENTO_AMD_SETUP + 3 {
        return Err("variable AmdSetup demasiado corta al restaurar".to_string());
    }
    let tramo = &mut datos[4 + DESPLAZAMIENTO_AMD_SETUP..4 + DESPLAZAMIENTO_AMD_SETUP + 3];
    if tramo != orig.as_slice() {
        tramo.copy_from_slice(&orig);
        quitarAtributoInmutable(&rutaVar);
        fs::write(&rutaVar, &datos)
            .map_err(|e| format!("no se pudo restaurar {}: {e}", rutaVar.display()))?;
    }
    let _ = fs::remove_file(&rutaRespaldo);
    Ok(true)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn parchea_y_detecta_bytes_ya_parcheados() {
        let mut buf = vec![0u8; 4 + DESPLAZAMIENTO_AMD_SETUP + 16];
        buf[4 + DESPLAZAMIENTO_AMD_SETUP..4 + DESPLAZAMIENTO_AMD_SETUP + 3]
            .copy_from_slice(&[0x00, 0x10, 0x00]);
        let (modificado, orig) = aplicarBytesDcBtc(&mut buf).unwrap();
        assert!(modificado);
        assert_eq!(orig, [0x00, 0x10, 0x00]);
        assert_eq!(
            &buf[4 + DESPLAZAMIENTO_AMD_SETUP..4 + DESPLAZAMIENTO_AMD_SETUP + 3],
            &BYTES_S3_DC_BTC
        );
        let (modificado2, _) = aplicarBytesDcBtc(&mut buf).unwrap();
        assert!(!modificado2);
    }
}
