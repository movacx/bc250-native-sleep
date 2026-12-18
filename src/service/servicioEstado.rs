// SPDX-License-Identifier: GPL-2.0-only
use std::fs;
use std::path::Path;

use crate::model::suspension::{
    EstadoSuspension, ModoApagado, DIR_EJECUCION, RUTA_DMI_BIOS, RUTA_DMI_PLACA,
    RUTA_DROPIN_APAGAR, RUTA_DROPIN_SUSPENDER, RUTA_SERVICIO_ARRANQUE, VERSION,
};
use crate::repository::repositorioAcpi::{
    hibernacionAnunciada, s3Anunciado, tablaS3Cargada,
};
use crate::repository::repositorioArchivos::{cargarConfiguracion, esPlacaBc250, leerLimpio};
use crate::repository::repositorioCpu::{contarHilosPresentes, descubrirHilosExtra};
use crate::repository::repositorioEfivars::biosSoportaParcheDcBtc;
use crate::repository::repositorioKmod::estaModuloCargado;
use crate::repository::repositorioPlataforma::detectarPlataforma;
use crate::service::servicioPausa::pausaActiva;
use crate::service::servicioSuspension::tieneSwapEnDisco;

pub fn recolectarEstado() -> EstadoSuspension {
    let info = detectarPlataforma();
    let config = cargarConfiguracion();
    let esBc250 = esPlacaBc250(Path::new(RUTA_DMI_PLACA));
    let bios = leerLimpio(Path::new(RUTA_DMI_BIOS));
    let s3Listo = s3Anunciado();
    let tablaS3 = tablaS3Cargada();
    let hibAnunciada = hibernacionAnunciada();
    let swapHib = tieneSwapEnDisco();
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let nvmePollQueues = cmdline.split_whitespace().any(|t| t == "nvme.poll_queues=1");
    let resumeConfigurado = cmdline.split_whitespace().any(|t| t.starts_with("resume="));
    let moduloPm = estaModuloCargado("bc250_pm");
    let requiereReinicio = Path::new(DIR_EJECUCION).join("reboot-required").exists();
    let hilosPresentes = contarHilosPresentes(Path::new("/sys/devices/system/cpu"));
    let hilosEnLinea = leerLimpio(Path::new("/sys/devices/system/cpu/online"));
    let desbloqueado8 = hilosPresentes > 12;
    let hilosExtra = if desbloqueado8 {
        descubrirHilosExtra(Path::new("/sys/devices/system/cpu")).len()
    } else {
        0
    };

    let mut problemas = Vec::new();
    if !esBc250 {
        problemas.push("Placa DMI no es AMD BC-250.".to_string());
    }
    if !s3Listo {
        problemas.push("S3 (deep) no disponible en este arranque (falta SSDT-S3 en initramfs; ejecute install y reinicie).".to_string());
    }
    if requiereReinicio {
        problemas.push("CPU DC BTC (690 mV) se parcheo en este arranque; reinicie una vez para activar S3.".to_string());
    }
    if !bios.is_empty() && !biosSoportaParcheDcBtc(&bios) {
        problemas.push(format!("BIOS {bios} no es P3.xx; el parche automatico CPU DC BTC solo cubre P3.xx."));
    }
    if !moduloPm {
        problemas.push("Modulo kernel bc250_pm no esta cargado.".to_string());
    }
    if desbloqueado8 && !nvmePollQueues {
        problemas.push("8-core unlock detectado sin nvme.poll_queues=1 en el kernel.".to_string());
    }
    if !swapHib {
        problemas.push("Sin particion o swapfile en disco para hibernacion S4.".to_string());
    } else if !resumeConfigurado {
        problemas.push("Falta resume= en /proc/cmdline (hibernacion S4 depende de EFI HibernateLocation).".to_string());
    }

    EstadoSuspension {
        version: VERSION,
        esPlacaBc250: esBc250,
        bios,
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
        modoDiscoHibernacion: config.modoDiscoHibernacion,
        s3Listo,
        tablaS3Cargada: tablaS3,
        hibernacionLista: hibAnunciada && swapHib,
        swapHibernacionDisponible: swapHib,
        resumeConfigurado,
        nvmePollQueues,
        pausaActiva: pausaActiva(),
        moduloPmCargado: moduloPm,
        requiereReinicio,
        desbloqueado8Nucleos: desbloqueado8,
        hilosPresentes,
        hilosEnLinea,
        cantidadHilosExtra: hilosExtra,
        problemas,
    }
}
