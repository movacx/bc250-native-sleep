// SPDX-License-Identifier: GPL-2.0-only
use std::env;
use std::path::PathBuf;

use crate::repository::repositorioArchivos::cargarConfiguracion;
use crate::service::{
    servicioApagado, servicioEstado, servicioInstalacion, servicioPausa, servicioSuspension,
};
use crate::view::vistaEstado::{renderizarAyuda, renderizarEstadoJson, renderizarEstadoTexto};

pub fn despachar(argumentos: &[String]) -> Result<i32, String> {
    let Some(comando) = argumentos.first().map(String::as_str) else {
        eprintln!("{}", renderizarAyuda());
        return Ok(2);
    };

    match comando {
        "sleep" => servicioSuspension::suspenderSistema().map(|()| 0),
        "hibernate" => servicioSuspension::hibernarSistema().map(|()| 0),
        "pause" => {
            let cfg = cargarConfiguracion();
            servicioPausa::entrarPausa(&cfg).map(|()| 0)
        }
        "wake" => servicioPausa::despertarPausa().map(|()| 0),
        "boot" => servicioSuspension::ejecutarVerificacionArranque().map(|()| 0),
        "poweroff" => {
            servicioApagado::apagarConDespertarUsb();
            Ok(0)
        }
        "status" => {
            let estado = servicioEstado::recolectarEstado();
            if argumentos.iter().any(|a| a == "--json") {
                println!("{}", renderizarEstadoJson(&estado));
            } else {
                println!("{}", renderizarEstadoTexto(&estado));
            }
            Ok(0)
        }
        "mode" => {
            let modo = servicioInstalacion::gestionarModo(argumentos.get(1).map(String::as_str))?;
            println!("{}", modo.comoTexto());
            Ok(0)
        }
        "hibernate-mode" => {
            let modo = servicioInstalacion::gestionarModoDiscoHibernacion(
                argumentos.get(1).map(String::as_str),
            )?;
            println!("{}", modo.comoTexto());
            Ok(0)
        }
        "shutdown" => {
            let modo = servicioInstalacion::gestionarApagado(argumentos.get(1).map(String::as_str))?;
            println!("{}", modo.comoTexto());
            Ok(0)
        }
        "install" => {
            let origen = argumentos
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let mensaje = servicioInstalacion::instalar(&origen)?;
            println!("{mensaje}");
            Ok(0)
        }
        "uninstall" => {
            for mensaje in servicioInstalacion::desinstalar()? {
                println!("{mensaje}");
            }
            Ok(0)
        }
        "-h" | "--help" | "help" => {
            println!("{}", renderizarAyuda());
            Ok(0)
        }
        otro => Err(format!("Subcomando desconocido: {otro}")),
    }
}
