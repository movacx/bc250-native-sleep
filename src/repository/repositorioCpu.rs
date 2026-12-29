// SPDX-License-Identifier: GPL-2.0-only
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const DIR_SYS_CPU: &str = "/sys/devices/system/cpu";
const NUCLEOS_FIRMWARE: usize = 6;

pub fn descubrirHilosExtra(raizCpu: &Path) -> Vec<u32> {
    let mut hilosPorNucleo: Vec<(u32, u32)> = Vec::new();
    let Ok(entradas) = fs::read_dir(raizCpu) else {
        return Vec::new();
    };
    for entrada in entradas.flatten() {
        let nombre = entrada.file_name();
        let texto = nombre.to_string_lossy();
        if let Some(numStr) = texto.strip_prefix("cpu") {
            if let Ok(idCpu) = numStr.parse::<u32>() {
                let rutaNucleo = entrada.path().join("topology/core_id");
                let idNucleo = fs::read_to_string(&rutaNucleo)
                    .ok()
                    .and_then(|v| v.trim().parse::<u32>().ok())
                    .unwrap_or(idCpu / 2);
                hilosPorNucleo.push((idCpu, idNucleo));
            }
        }
    }
    hilosPorNucleo.sort_by_key(|&(cpu, _)| cpu);
    let nucleosUnicos: BTreeSet<u32> = hilosPorNucleo.iter().map(|&(_, n)| n).collect();
    if nucleosUnicos.len() <= NUCLEOS_FIRMWARE {
        return Vec::new();
    }
    // En la BC-250 los 6 nucleos de fabrica son core_id 0, 1, 2 (CCX0) y 4, 5, 6 (CCX1).
    // Los 2 nucleos desbloqueados son siempre core_id 3 y 7.
    let nucleosFabrica: BTreeSet<u32> = [0, 1, 2, 4, 5, 6].into_iter().collect();
    let nucleosBase: BTreeSet<u32> = if nucleosFabrica.is_subset(&nucleosUnicos) {
        nucleosFabrica
    } else {
        nucleosUnicos.into_iter().take(NUCLEOS_FIRMWARE).collect()
    };
    hilosPorNucleo
        .into_iter()
        .filter(|&(_, n)| !nucleosBase.contains(&n))
        .map(|(cpu, _)| cpu)
        .collect()
}

pub fn contarHilosPresentes(raizCpu: &Path) -> usize {
    if let Ok(raw) = fs::read_to_string(raizCpu.join("present")) {
        let lista = parsearListaRangosCpu(&raw);
        if !lista.is_empty() {
            return lista.len();
        }
    }
    fs::read_dir(raizCpu)
        .ok()
        .map(|it| {
            it.flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .strip_prefix("cpu")
                        .map(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

pub fn parsearListaRangosCpu(raw: &str) -> Vec<u32> {
    let mut resultado = Vec::new();
    for parte in raw.trim().split(',') {
        let p = parte.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((ini, fin)) = p.split_once('-') {
            if let (Ok(a), Ok(b)) = (ini.trim().parse::<u32>(), fin.trim().parse::<u32>()) {
                for cpu in a..=b {
                    resultado.push(cpu);
                }
            }
        } else if let Ok(cpu) = p.parse::<u32>() {
            resultado.push(cpu);
        }
    }
    resultado
}

pub fn cambiarEstadoHilos(cpus: &[u32], enLinea: bool) -> Vec<u32> {
    let mut modificados = Vec::new();
    let valor = if enLinea { "1" } else { "0" };
    for &cpu in cpus {
        if cpu == 0 {
            continue;
        }
        let ruta = Path::new(DIR_SYS_CPU).join(format!("cpu{cpu}/online"));
        if let Ok(actual) = fs::read_to_string(&ruta) {
            if actual.trim() == valor {
                continue;
            }
        }
        if fs::write(&ruta, valor).is_ok() {
            modificados.push(cpu);
        }
    }
    modificados
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn detecta_hilos_extra_cuando_hay_ocho_nucleos() {
        let tmp = std::env::temp_dir().join(format!("bc250-cpu-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        for cpu in 0..16u32 {
            let topo = tmp.join(format!("cpu{cpu}/topology"));
            fs::create_dir_all(&topo).unwrap();
            // SMT contiguo real en BC-250: cpu 0-1 -> core 0, ..., cpu 6-7 -> core 3, ..., cpu 14-15 -> core 7
            fs::write(topo.join("core_id"), format!("{}\n", cpu / 2)).unwrap();
        }
        assert_eq!(descubrirHilosExtra(&tmp), vec![6, 7, 14, 15]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn devuelve_vacio_cuando_solo_hay_seis_nucleos() {
        let tmp = std::env::temp_dir().join(format!("bc250-cpu6-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        for cpu in 0..12u32 {
            let topo = tmp.join(format!("cpu{cpu}/topology"));
            fs::create_dir_all(&topo).unwrap();
            fs::write(topo.join("core_id"), format!("{}\n", cpu % 6)).unwrap();
        }
        assert!(descubrirHilosExtra(&tmp).is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
