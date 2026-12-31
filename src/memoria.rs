//! La memoria del sistema entre un encendido y otro: ajustes, notas, el dibujo, los
//! archivos y el avance de la guía se guardan en `estado.json`, dentro de la carpeta de
//! datos. Así Óxido OS vuelve como la persona lo dejó, aunque Android cierre la app o
//! la tablet se reinicie.

use crate::shell::Vfs;
use crate::{Note, OsApp, Settings, Stroke2};
use egui::{pos2, Color32};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Versión del formato de `estado.json`.
const VERSION: u32 = 1;

/// Cada cuántos segundos se revisa si hay algo nuevo que guardar.
const CADA: f64 = 2.0;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Estado {
    pub version: u32,
    pub ajustes: Ajustes,
    pub notas: Vec<Nota>,
    pub nota_elegida: usize,
    pub guia_paso: usize,
    pub guia_hechos: Vec<bool>,
    pub trazos: Vec<Trazo>,
    pub color_dibujo: [u8; 3],
    pub ancho_dibujo: f32,
    /// Archivos y carpetas de la app Archivos: ruta → contenido (`None` = carpeta).
    pub archivos: Vec<(String, Option<String>)>,
    pub teclado_en_pantalla: bool,
    /// El de los parlantes, aunque al guardar haya audífonos puestos.
    pub volumen: f32,
    pub volumen_audifonos: f32,
    pub volumen_bluetooth: f32,
    /// A quién se le abre el puerto de diagnóstico por USB.
    pub puerto_usb: crate::plataforma::PermisoUsb,
    /// A quién se le muestran los documentos por USB.
    pub archivos_usb: crate::plataforma::PermisoUsb,
    /// Dónde quedó cada video que se dejó a medias: su nombre dentro de la carpeta Videos y el segundo.
    pub videos: Vec<(String, f64)>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Ajustes {
    pub wifi: bool,
    pub red: Option<String>,
    /// El Wi-Fi que maneja Óxido OS (sin Android): si la persona lo tiene encendido.
    pub wifi_directo: bool,
    pub bluetooth: bool,
    pub avion: bool,
    pub oscuro: bool,
    pub no_molestar: bool,
    pub rotacion: bool,
    pub ahorro: bool,
    pub brillo: f32,
    pub fondo: usize,
    pub tamano_iconos: f32,
    /// Minutos sin uso para apagar la pantalla (0 = nunca).
    pub apagar_tras: u32,
    /// Despertar la pantalla con dos toques.
    pub doble_toque: bool,
    /// Poner la hora por la red.
    pub hora_por_red: bool,
    /// Como segunda pantalla de un computador: a 1920×1200, y a la izquierda de su pantalla.
    pub pantalla_nitida: bool,
    pub pantalla_a_la_izquierda: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Nota {
    pub titulo: String,
    pub texto: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Trazo {
    pub color: [u8; 4],
    pub ancho: f32,
    /// Puntos x, y seguidos.
    pub puntos: Vec<f32>,
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes {
            wifi: true,
            red: Some("Casa".into()),
            wifi_directo: false,
            bluetooth: false,
            avion: false,
            oscuro: true,
            no_molestar: false,
            rotacion: true,
            ahorro: false,
            brillo: 0.85,
            fondo: 0,
            tamano_iconos: 76.0,
            apagar_tras: 5,
            doble_toque: true,
            hora_por_red: true,
            pantalla_nitida: false,
            pantalla_a_la_izquierda: false,
        }
    }
}

impl Default for Estado {
    fn default() -> Self {
        Estado {
            version: VERSION,
            ajustes: Ajustes::default(),
            notas: Vec::new(),
            nota_elegida: 0,
            guia_paso: 0,
            guia_hechos: Vec::new(),
            trazos: Vec::new(),
            color_dibujo: [230, 80, 60],
            ancho_dibujo: 6.0,
            archivos: Vec::new(),
            teclado_en_pantalla: true,
            volumen: 0.8,
            volumen_audifonos: crate::music::VOLUMEN_DE_AUDIFONOS,
            volumen_bluetooth: crate::music::VOLUMEN_DE_BLUETOOTH,
            puerto_usb: Default::default(),
            archivos_usb: Default::default(),
            videos: Vec::new(),
        }
    }
}

/// Lo que lleva la cuenta de qué se guardó y cuándo.
#[derive(Default)]
pub struct Registro {
    ultimo: Option<String>,
    proxima: f64,
    /// Para las pruebas y el simulador con `--screenshot`: no escribir nada.
    pub apagado: bool,
}

pub fn archivo(datos: &Path) -> PathBuf {
    datos.join("estado.json")
}

impl OsApp {
    /// Una copia de todo lo que vale la pena recordar.
    pub fn estado(&self) -> Estado {
        let s = &self.settings;
        let [volumen, volumen_audifonos, volumen_bluetooth] = self.music.volumenes();
        Estado {
            version: VERSION,
            ajustes: Ajustes {
                wifi: s.wifi,
                red: s.wifi_ssid.clone(),
                wifi_directo: s.wifi_directo,
                bluetooth: s.bluetooth,
                avion: s.airplane,
                oscuro: s.dark,
                no_molestar: s.dnd,
                rotacion: s.autorotate,
                ahorro: s.saver,
                apagar_tras: s.apagar_tras,
                doble_toque: s.doble_toque,
                hora_por_red: s.hora_por_red,
                pantalla_nitida: s.pantalla_nitida,
                pantalla_a_la_izquierda: s.pantalla_a_la_izquierda,
                brillo: s.brightness,
                fondo: s.wallpaper,
                tamano_iconos: s.icon_size,
            },
            notas: self.notes.iter().map(|n| Nota { titulo: n.title.clone(), texto: n.body.clone() }).collect(),
            nota_elegida: self.sel_note,
            guia_paso: self.guide_step,
            guia_hechos: self.guide_done.clone(),
            trazos: self
                .paint
                .strokes
                .iter()
                .map(|t| Trazo { color: t.color.to_array(), ancho: t.width, puntos: t.points.iter().flat_map(|p| [p.x, p.y]).collect() })
                .collect(),
            color_dibujo: [self.paint.color.r(), self.paint.color.g(), self.paint.color.b()],
            ancho_dibujo: self.paint.width,
            archivos: self.fs.nodes.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            teclado_en_pantalla: self.kb.enabled,
            volumen,
            volumen_audifonos,
            volumen_bluetooth,
            puerto_usb: self.puerto.permiso,
            archivos_usb: self.archivos_usb.permiso,
            videos: self.video.donde_quedaron(),
        }
    }

    /// Deja el sistema como dice `e`. Lo que venga fuera de rango se corrige o se ignora.
    pub fn aplicar_estado(&mut self, e: Estado) {
        let a = e.ajustes;
        self.settings = Settings {
            wifi: a.wifi,
            wifi_ssid: a.red,
            wifi_directo: a.wifi_directo,
            bluetooth: a.bluetooth,
            airplane: a.avion,
            dark: a.oscuro,
            dnd: a.no_molestar,
            autorotate: a.rotacion,
            saver: a.ahorro,
            apagar_tras: if crate::APAGAR_TRAS.contains(&a.apagar_tras) { a.apagar_tras } else { 5 },
            doble_toque: a.doble_toque,
            hora_por_red: a.hora_por_red,
            pantalla_nitida: a.pantalla_nitida,
            pantalla_a_la_izquierda: a.pantalla_a_la_izquierda,
            brightness: if a.brillo.is_finite() { a.brillo.clamp(0.15, 1.0) } else { 0.85 },
            wallpaper: a.fondo % crate::WALLPAPERS.len(),
            icon_size: if a.tamano_iconos.is_finite() { a.tamano_iconos.clamp(56.0, 110.0) } else { 76.0 },
            page: self.settings.page,
        };
        self.notes = e.notas.into_iter().map(|n| Note { title: n.titulo, body: n.texto }).collect();
        self.sel_note = e.nota_elegida.min(self.notes.len().saturating_sub(1));
        // La guía puede haber cambiado de largo entre versiones: se conserva lo que calce.
        let pasos = self.guide_done.len();
        if !e.guia_hechos.is_empty() {
            self.guide_done = (0..pasos).map(|i| e.guia_hechos.get(i).copied().unwrap_or(false)).collect();
        }
        self.guide_step = e.guia_paso.min(pasos.saturating_sub(1));
        self.paint.strokes = e
            .trazos
            .into_iter()
            .map(|t| Stroke2 {
                points: t.puntos.chunks_exact(2).filter(|p| p[0].is_finite() && p[1].is_finite()).map(|p| pos2(p[0], p[1])).collect(),
                color: Color32::from_rgba_premultiplied(t.color[0], t.color[1], t.color[2], t.color[3]),
                width: if t.ancho.is_finite() { t.ancho.clamp(1.0, 60.0) } else { 6.0 },
            })
            .collect();
        self.paint.color = Color32::from_rgb(e.color_dibujo[0], e.color_dibujo[1], e.color_dibujo[2]);
        self.paint.width = if e.ancho_dibujo.is_finite() { e.ancho_dibujo.clamp(1.0, 60.0) } else { 6.0 };
        if e.archivos.iter().any(|(ruta, _)| ruta == "/") {
            let mut fs = Vfs::vacio();
            for (ruta, contenido) in e.archivos {
                if ruta.starts_with('/') {
                    fs.nodes.insert(ruta, contenido);
                }
            }
            // Las carpetas reales (Documentos, Música) siguen siendo las del disco.
            let reales = std::mem::take(&mut self.fs.reales);
            self.fs = fs;
            for (en, carpeta) in reales {
                self.fs.montar(&en, carpeta);
            }
        }
        self.kb.enabled = e.teclado_en_pantalla;
        self.puerto.permiso = e.puerto_usb;
        self.archivos_usb.permiso = e.archivos_usb;
        self.music.recordar_volumenes([e.volumen, e.volumen_audifonos, e.volumen_bluetooth]);
        self.video.recordar_donde_quedaron(e.videos);
    }

    /// Lee `estado.json`, si existe y se entiende. Un archivo dañado no impide arrancar.
    pub(crate) fn recordar(&mut self) {
        let ruta = archivo(&self.data_dir);
        let Ok(texto) = std::fs::read_to_string(&ruta) else { return };
        match serde_json::from_str::<Estado>(&texto) {
            Ok(e) if e.version <= VERSION => {
                self.aplicar_estado(e);
                crate::plataforma::registrar(&format!(
                    "estado anterior recuperado: {} notas, {} trazos, modo {}",
                    self.notes.len(),
                    self.paint.strokes.len(),
                    if self.settings.dark { "oscuro" } else { "claro" }
                ));
                // Lo recién leído ya está en disco: no hace falta volver a escribirlo.
                self.guardado.ultimo = serde_json::to_string(&self.estado()).ok();
            }
            Ok(e) => crate::plataforma::registrar(&format!("estado.json es de una versión más nueva ({}); se ignora", e.version)),
            Err(err) => {
                crate::plataforma::registrar(&format!("estado.json no se entiende ({err}); se guarda aparte y se parte de cero"));
                let _ = std::fs::rename(&ruta, ruta.with_extension("json.dañado"));
            }
        }
    }

    /// Escribe el estado si cambió desde la última vez. Devuelve `true` si escribió.
    pub fn guardar_si_cambio(&mut self, ahora: f64) -> bool {
        if self.guardado.apagado || ahora < self.guardado.proxima {
            return false;
        }
        self.guardado.proxima = ahora + CADA;
        self.guardar_ahora()
    }

    /// Escribe el estado ya mismo, si cambió (al cerrar o antes de apagar).
    pub fn guardar_ahora(&mut self) -> bool {
        if self.guardado.apagado {
            return false;
        }
        let Ok(texto) = serde_json::to_string(&self.estado()) else { return false };
        if self.guardado.ultimo.as_deref() == Some(texto.as_str()) {
            return false;
        }
        // Primero a un archivo temporal y después se cambia el nombre: si se corta la
        // energía a medio escribir, el estado anterior queda intacto.
        let ruta = archivo(&self.data_dir);
        let temporal = ruta.with_extension("json.nuevo");
        let _ = std::fs::create_dir_all(&self.data_dir);
        let bien = escribir_seguro(&temporal, &ruta, texto.as_bytes()).is_ok();
        if bien {
            self.guardado.ultimo = Some(texto);
        }
        bien
    }
}

/// Escribe `datos` en `temporal`, espera a que estén de verdad en el disco y recién entonces
/// lo deja con el nombre `destino`. Sin esa espera, un corte de energía justo después de
/// guardar dejaba el archivo vacío (visto en el emulador al «desenchufarlo»).
pub(crate) fn escribir_seguro(temporal: &Path, destino: &Path, datos: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(temporal)?;
    f.write_all(datos)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(temporal, destino)?;
    // El cambio de nombre también tiene que llegar al disco: se sincroniza la carpeta.
    if let Some(carpeta) = destino.parent() {
        if let Ok(d) = std::fs::File::open(carpeta) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}
