// SPDX-License-Identifier: GPL-2.0-only
use std::path::Path;

use crate::model::suspension::{
    EstadoSuspension, ModoApagado, DIR_EJECUCION, RUTA_DMI_BIOS, RUTA_DMI_PLACA,
    RUTA_DROPIN_APAGAR, RUTA_DROPIN_SUSPENDER, RUTA_SERVICIO_ARRANQUE, VERSION,
};
use crate::repository::repositorioAcpi::{
    hibernacionAnunciada, s3Anunciado, tablaS3Cargada,
};
use crate::repository::repositorioArchivos::{cargarConfiguracion, esPlacaBc250, leerLimpio};
use crate::repository::repositorioCpu::descubrirHilosExtra;
use crate::repository::repositorioKmod::estaModuloCargado;
use crate::repository::repositorioPlataforma::detectarPlataforma;

pub fn recolectarEstado() -> EstadoSuspension {
    let info = detectarPlataforma();
    let config = cargarConfiguracion();
    EstadoSuspension {
        version: VERSION,
        esPlacaBc250: esPlacaBc250(Path::new(RUTA_DMI_PLACA)),
        bios: leerLimpio(Path::new(RUTA_DMI_BIOS)),
        distro: info.idDistro,
        familia: info.familia.comoTexto().to_string(),
        initramfs: info.initramfs.comoTexto().to_string(),
        gestorArranque: info.gestorArranque.comoTexto().to_string(),
        instalado: Path::new(RUTA_DROPIN_SUSPENDER).exists()
            && Path::new(RUTA_SERVICIO_ARRANQUE).exists(),
        modo: config.modo,
        modoApagado: if Path::new(RUTA_DROPIN_APAGAR).exists() {
            ModoApagado::DespertarUsb
        } else {
            ModoApagado::Normal
        },
        s3Listo: s3Anunciado(),
        tablaS3Cargada: tablaS3Cargada(),
        hibernacionLista: hibernacionAnunciada(),
        moduloPmCargado: estaModuloCargado("bc250_pm"),
        requiereReinicio: Path::new(DIR_EJECUCION).join("reboot-required").exists(),
        cantidadHilosExtra: descubrirHilosExtra(Path::new("/sys/devices/system/cpu")).len(),
    }
}
