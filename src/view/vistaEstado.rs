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
            "Modo suspension:  {} (S3 listo: {}, S4 listo: {}, Quick Pause activo: {})",
            estado.modo.comoTexto(),
            estado.s3Listo,
            estado.hibernacionLista,
            estado.pausaActiva
        ),
        format!(
            "Disco S4:         {} (swap disco: {}, resume=: {})",
            estado.modoDiscoHibernacion.comoTexto(),
            estado.swapHibernacionDisponible,
            estado.resumeConfigurado
        ),
        format!(
            "Modo apagado:     {}",
            if estado.modoApagado == ModoApagado::DespertarUsb {
                "wake (despertar por USB/mando)"
            } else {
                "default (normal, GPE S5 desactivado)"
            }
        ),
        format!(
            "Modulos / CPU:    bc250_pm={} · hilos={} (en linea: {}) · 8-core unlock={} · nvme.poll_queues=1={}",
            estado.moduloPmCargado,
            estado.hilosPresentes,
            estado.hilosEnLinea,
            estado.desbloqueado8Nucleos,
            estado.nvmePollQueues
        ),
    ];
    if !estado.problemas.is_empty() {
        lineas.push("Avisos / problemas detectados:".to_string());
        for p in &estado.problemas {
            lineas.push(format!("  - {p}"));
        }
    }
    lineas.join("\n")
}

pub fn renderizarEstadoJson(estado: &EstadoSuspension) -> String {
    let problemasJson: Vec<String> = estado.problemas.iter().map(|p| escaparJson(p)).collect();
    format!(
        "{{\n  \"version\": {},\n  \"board_bc250\": {},\n  \"bios\": {},\n  \"distro\": {},\n  \"family\": {},\n  \"initramfs\": {},\n  \"bootloader\": {},\n  \"installed\": {},\n  \"mode\": {},\n  \"shutdown_mode\": {},\n  \"hibernate_disk_mode\": {},\n  \"s3_ready\": {},\n  \"s3_table_loaded\": {},\n  \"hibernate_ready\": {},\n  \"hibernate_swap_available\": {},\n  \"resume_configured\": {},\n  \"nvme_poll_queues\": {},\n  \"pause_active\": {},\n  \"bc250_pm_loaded\": {},\n  \"reboot_required\": {},\n  \"unlocked_8_cores\": {},\n  \"cpu_threads_present\": {},\n  \"cpu_threads_online\": {},\n  \"spare_cpus_count\": {},\n  \"problems\": [{}]\n}}",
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
        escaparJson(estado.modoDiscoHibernacion.comoTexto()),
        estado.s3Listo,
        estado.tablaS3Cargada,
        estado.hibernacionLista,
        estado.swapHibernacionDisponible,
        estado.resumeConfigurado,
        estado.nvmePollQueues,
        estado.pausaActiva,
        estado.moduloPmCargado,
        estado.requiereReinicio,
        estado.desbloqueado8Nucleos,
        estado.hilosPresentes,
        escaparJson(&estado.hilosEnLinea),
        estado.cantidadHilosExtra,
        problemasJson.join(", "),
    )
}

pub fn renderizarAyuda() -> String {
    format!(
        "bc250-native-sleep {VERSION}\n\n\
         Uso:\n\
           bc250-native-sleep sleep                           Suspender segun modo activo (s3|hibernate|pause)\n\
           bc250-native-sleep hibernate                       Hibernar ahora (S4, conserva 8 nucleos)\n\
           bc250-native-sleep pause                           Activar Quick Pause (Fake Sleep instantaneo)\n\
           bc250-native-sleep wake                            Despertar desde Quick Pause\n\
           bc250-native-sleep boot                            Ejecutar verificacion de arranque y BIOS\n\
           bc250-native-sleep poweroff                        Apagar dejando despertar por USB/mando\n\
           bc250-native-sleep status [--json]                 Mostrar estado y diagnostico del arranque\n\
           bc250-native-sleep mode [s3|hibernate|pause]       Ver o cambiar el modo de suspension\n\
           bc250-native-sleep hibernate-mode [platform|shutdown] Ver o cambiar el apagado S4 (/sys/power/disk)\n\
           bc250-native-sleep shutdown [default|wake]         Ver o cambiar el modo de apagado\n\
           bc250-native-sleep install [RUTA_FUENTE]           Instalar modulos DKMS, ACPI y systemd\n\
           bc250-native-sleep uninstall                       Desinstalar y restaurar respaldo BIOS"
    )
}
