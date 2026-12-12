// SPDX-License-Identifier: GPL-2.0-only
use crate::model::suspension::{EstadoSuspension, ModoApagado, VERSION};

fn escaparJson(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len() + 2);
    salida.push('"');
    for caracter in texto.chars() {
        match caracter {
            '"' => salida.push_str("\\\""),
            '\\' => salida.push_str("\\\\"),
            '\n' => salida.push_str("\\n"),
            '\r' => salida.push_str("\\r"),
            '\t' => salida.push_str("\\t"),
            c => salida.push(c),
        }
    }
    salida.push('"');
    salida
}

pub fn renderizarEstadoTexto(estado: &EstadoSuspension) -> String {
    let mut lineas = vec![
        format!("bc250-native-sleep {}", estado.version),
        format!(
            "Placa:            {} (BIOS: {})",
            if estado.esPlacaBc250 { "AMD BC-250" } else { "Otra" },
            if estado.bios.is_empty() { "desconocida" } else { &estado.bios }
        ),
        format!(
            "Plataforma:       {} ({}) · initramfs: {} · arranque: {}",
            estado.distro, estado.familia, estado.initramfs, estado.gestorArranque
        ),
        format!("Instalado:        {}", if estado.instalado { "si" } else { "no" }),
        format!(
            "Modo suspension:  {} (S3 listo: {}, Hibernacion lista: {})",
            estado.modo.comoTexto(),
            estado.s3Listo,
            estado.hibernacionLista
        ),
        format!(
            "Modo apagado:     {}",
            if estado.modoApagado == ModoApagado::DespertarUsb {
                "wake (despertar por USB/mando)"
            } else {
                "default (normal)"
            }
        ),
        format!(
            "Modulos kernel:   bc250_pm={} · hilos extra={}",
            estado.moduloPmCargado, estado.cantidadHilosExtra
        ),
    ];
    if estado.requiereReinicio {
        lineas.push("Accion pendiente: Reinicie el equipo para aplicar el ajuste CPU DC BTC de la BIOS.".to_string());
    }
    lineas.join("\n")
}

pub fn renderizarEstadoJson(estado: &EstadoSuspension) -> String {
    format!(
        "{{\n  \"version\": {},\n  \"board_bc250\": {},\n  \"bios\": {},\n  \"distro\": {},\n  \"family\": {},\n  \"initramfs\": {},\n  \"bootloader\": {},\n  \"installed\": {},\n  \"mode\": {},\n  \"shutdown_mode\": {},\n  \"s3_ready\": {},\n  \"s3_table_loaded\": {},\n  \"hibernate_ready\": {},\n  \"bc250_pm_loaded\": {},\n  \"reboot_required\": {},\n  \"spare_cpus_count\": {}\n}}",
        escaparJson(estado.version),
        estado.esPlacaBc250,
        escaparJson(&estado.bios),
        escaparJson(&estado.distro),
        escaparJson(&estado.familia),
        escaparJson(&estado.initramfs),
        escaparJson(&estado.gestorArranque),
        estado.instalado,
        escaparJson(estado.modo.comoTexto()),
        escaparJson(estado.modoApagado.comoTexto()),
        estado.s3Listo,
        estado.tablaS3Cargada,
        estado.hibernacionLista,
        estado.moduloPmCargado,
        estado.requiereReinicio,
        estado.cantidadHilosExtra,
    )
}

pub fn renderizarAyuda() -> String {
    format!(
        "bc250-native-sleep {VERSION}\n\n\
         Uso:\n\
           bc250-native-sleep sleep                    Suspender ahora (S3 o hibernacion)\n\
           bc250-native-sleep hibernate                Hibernar ahora (S4 con despertar USB)\n\
           bc250-native-sleep boot                     Ejecutar verificacion de arranque y BIOS\n\
           bc250-native-sleep poweroff                 Apagar dejando despertar por USB/mando\n\
           bc250-native-sleep status [--json]          Mostrar estado actual del sistema\n\
           bc250-native-sleep mode [s3|hibernate]      Ver o cambiar el modo de suspension\n\
           bc250-native-sleep shutdown [default|wake]  Ver o cambiar el modo de apagado\n\
           bc250-native-sleep install [RUTA_FUENTE]    Instalar modulos DKMS, ACPI y systemd\n\
           bc250-native-sleep uninstall                Desinstalar y restaurar respaldo BIOS"
    )
}
