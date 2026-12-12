// SPDX-License-Identifier: GPL-2.0-only
use std::fs;
use std::path::Path;

pub const SSDT_S3_AML: &[u8] = include_bytes!("../../acpi/SSDT-S3.aml");
pub const MIEMBRO_CPIO_SSDT: &str = "kernel/firmware/acpi/SSDT-S3.aml";

fn alinearA4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn agregarEntradaCpio(buf: &mut Vec<u8>, nombre: &str, modo: u32, datos: &[u8]) {
    let tamNombre = nombre.len() + 1;
    let tamDatos = datos.len();
    let cabecera = format!(
        "070701{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}{:08X}",
        0u32, modo, 0u32, 0u32, 1u32, 0u32, tamDatos, 0u32, 0u32, 0u32, 0u32, tamNombre, 0u32
    );
    buf.extend_from_slice(cabecera.as_bytes());
    buf.extend_from_slice(nombre.as_bytes());
    buf.push(0);
    alinearA4(buf);
    buf.extend_from_slice(datos);
    alinearA4(buf);
}

pub fn construirCpioSsdt(aml: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(512 + aml.len());
    agregarEntradaCpio(&mut buf, "kernel", 0o040755, &[]);
    agregarEntradaCpio(&mut buf, "kernel/firmware", 0o040755, &[]);
    agregarEntradaCpio(&mut buf, "kernel/firmware/acpi", 0o040755, &[]);
    agregarEntradaCpio(&mut buf, MIEMBRO_CPIO_SSDT, 0o100644, aml);
    agregarEntradaCpio(&mut buf, "TRAILER!!!", 0, &[]);
    while buf.len() % 512 != 0 {
        buf.push(0);
    }
    buf
}

pub fn s3Anunciado() -> bool {
    fs::read_to_string("/sys/power/mem_sleep")
        .map(|s| s.split_whitespace().any(|tok| tok.trim_matches(['[', ']']) == "deep"))
        .unwrap_or(false)
}

pub fn hibernacionAnunciada() -> bool {
    fs::read_to_string("/sys/power/state")
        .map(|s| s.split_whitespace().any(|tok| tok == "disk"))
        .unwrap_or(false)
}

pub fn tablaS3Cargada() -> bool {
    Path::new("/sys/firmware/acpi/tables/SSDT1").exists() || s3Anunciado()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn archivo_cpio_inicia_con_magia_newc_e_incluye_ssdt_y_trailer() {
        let archivo = construirCpioSsdt(SSDT_S3_AML);
        assert!(archivo.starts_with(b"070701"));
        assert_eq!(archivo.len() % 512, 0);
        assert!(archivo.windows(MIEMBRO_CPIO_SSDT.len()).any(|w| w == MIEMBRO_CPIO_SSDT.as_bytes()));
        assert!(archivo.windows(b"TRAILER!!!".len()).any(|w| w == b"TRAILER!!!"));
        assert!(archivo.windows(SSDT_S3_AML.len()).any(|w| w == SSDT_S3_AML));
    }
}
