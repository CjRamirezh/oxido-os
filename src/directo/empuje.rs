//! Empujar los procesadores: subirles el piso de frecuencia mientras dura un trabajo.
//!
//! El kernel baja la frecuencia de los procesadores cuando hay poco que hacer y la sube cuando
//! ve trabajo sostenido. Un trabajo en ráfagas cortas (una por cuadro de video, por ejemplo) no
//! alcanza a hacerla subir. Android lo resuelve con un servicio que le avisa al kernel; aquí
//! se le puede subir el piso a cada grupo de procesadores, y devolvérselo después.
//!
//! Hoy esto es una herramienta de diagnóstico (`adb shell procesadores`), no algo que el
//! sistema haga solo. Se escribió para el video, y medido en la SM-T510 no alcanzó: con los
//! procesadores a fondo, pintar un cuadro y llevarlo a la pantalla seguía tomando más de lo que
//! dura un cuadro. Lo que resolvió el video fue no pintarlo con el procesador (`escalador.rs`).
//!
//! El piso de cada grupo de procesadores es un archivo del kernel
//! (`/sys/devices/system/cpu/cpuN/cpufreq/scaling_min_freq`), igual en cualquier Linux.

use crate::plataforma::registrar;
use std::path::PathBuf;

/// Un grupo de procesadores que comparten frecuencia (en la tablet hay dos: seis chicos y dos grandes).
struct Grupo {
    carpeta: PathBuf,
    /// El piso que tenía, para devolvérselo; y las frecuencias que acepta, de menor a mayor.
    piso: String,
    frecuencias: Vec<u32>,
}

/// Los pisos de frecuencia de los procesadores, y si están subidos.
pub struct Empuje {
    grupos: Vec<Grupo>,
    puesto: bool,
}

fn leer(ruta: PathBuf) -> Option<String> {
    std::fs::read_to_string(ruta).ok().map(|t| t.trim().to_string())
}

impl Empuje {
    /// Mira qué grupos de procesadores hay. En un equipo que no deja cambiar la frecuencia
    /// (o en el PC), no hay ninguno y empujar no hace nada.
    pub fn nuevo() -> Empuje {
        let mut grupos: Vec<Grupo> = Vec::new();
        let mut vistos: Vec<String> = Vec::new();
        for n in 0..64 {
            let carpeta = PathBuf::from(format!("/sys/devices/system/cpu/cpu{n}/cpufreq"));
            // Los procesadores de un mismo grupo dicen lo mismo aquí: basta uno por grupo.
            let Some(juntos) = leer(carpeta.join("related_cpus")) else { continue };
            if vistos.contains(&juntos) {
                continue;
            }
            let (Some(piso), Some(tope)) = (leer(carpeta.join("scaling_min_freq")), leer(carpeta.join("cpuinfo_max_freq")).and_then(|t| t.parse::<u32>().ok())) else { continue };
            let mut frecuencias: Vec<u32> = leer(carpeta.join("scaling_available_frequencies")).map(|t| t.split_whitespace().filter_map(|f| f.parse().ok()).collect()).unwrap_or_default();
            if frecuencias.is_empty() {
                frecuencias.push(tope);
            }
            frecuencias.sort_unstable();
            vistos.push(juntos);
            grupos.push(Grupo { carpeta, piso, frecuencias });
        }
        Empuje { grupos, puesto: false }
    }

    /// Sube el piso de cada grupo a `parte` de su máximo (de 0 a 1), o lo devuelve a como estaba.
    /// Repetir el mismo pedido no hace nada.
    pub fn poner(&mut self, si: bool, parte: f32) {
        if si == self.puesto {
            return;
        }
        self.puesto = si;
        for g in &self.grupos {
            let valor = if si {
                // La primera frecuencia que llega a esa parte del máximo.
                let tope = *g.frecuencias.last().unwrap_or(&0);
                let pedida = (tope as f32 * parte.clamp(0.0, 1.0)) as u32;
                g.frecuencias.iter().copied().find(|f| *f >= pedida).unwrap_or(tope).to_string()
            } else {
                g.piso.clone()
            };
            if let Err(e) = std::fs::write(g.carpeta.join("scaling_min_freq"), &valor) {
                registrar(&format!("procesadores: no se pudo cambiar el piso de frecuencia ({}): {e}", g.carpeta.display()));
            }
        }
    }

    /// Cómo están los procesadores, en una línea por grupo.
    pub fn estado(&self) -> String {
        let mut t = String::new();
        for g in &self.grupos {
            let dato = |nombre: &str| leer(g.carpeta.join(nombre)).unwrap_or_else(|| "?".into());
            t += &format!("procesadores {}: ahora {} kHz · piso {} · tope {} · de fábrica el piso es {}\n", dato("related_cpus"), dato("scaling_cur_freq"), dato("scaling_min_freq"), dato("scaling_max_freq"), g.piso);
        }
        if t.is_empty() {
            t = "este equipo no deja ver ni cambiar la frecuencia de sus procesadores\n".into();
        }
        t
    }
}

impl Drop for Empuje {
    fn drop(&mut self) {
        self.poner(false, 0.0);
    }
}
