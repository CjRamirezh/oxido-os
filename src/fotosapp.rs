//! Fotos: el visor de imágenes de Óxido OS.
//!
//! Muestra las imágenes de la carpeta Fotos (JPEG, PNG, GIF, WebP y BMP) en una cuadrícula de
//! miniaturas, y cada una en grande: se pasa de una a otra deslizando, se acerca con dos dedos o
//! con dos toques, se gira y se ve a pantalla completa.
//!
//! Abrir una foto de cámara es trabajo de verdad para la tablet (doce millones de puntos, medio
//! segundo), así que nada de eso se hace en el hilo que dibuja: las miniaturas las saca un hilo
//! aparte, de a una, y la foto que se abre se lee en otro. Las miniaturas se guardan además en el
//! disco, para no sacarlas de nuevo en cada encendido.
//!
//! Para mostrarla, una foto se achica a lo que la pantalla puede aprovechar: una de cámara,
//! entera, ocuparía 48 MB de memoria, y la pantalla tiene dos millones de puntos.

use crate::apps::heading;
use crate::{labeled, OsApp, Palette};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Order, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

/// Las clases de archivo que abre la app.
pub const TIPOS: [&str; 6] = ["jpg", "jpeg", "png", "gif", "webp", "bmp"];

const HONDURA: usize = 6;
const MAXIMO: usize = 5000;
/// El lado de una miniatura, en píxeles, y cuántas se tienen a la vez en memoria (262 KB cada una).
const MINIATURA: u32 = 256;
const CON_MINIATURA: usize = 400;
/// El lado mayor con que se muestra una foto: más que eso la pantalla no lo aprovecha, ni acercándola.
const LADO_MAYOR: u32 = 2560;
/// Una imagen que al abrirse pida más memoria que esta no se abre (un archivo dañado, o hecho para eso).
const TOPE_DE_MEMORIA: u64 = 512 * 1024 * 1024;
const ZOOM_MAXIMO: f32 = 8.0;

pub struct Foto {
    pub ruta: PathBuf,
    pub nombre: String,
    pub peso: u64,
    sello: Option<(u64, std::time::SystemTime)>,
}

/// Una imagen leída y lista para mostrar: sus puntos (rojo, verde, azul y transparencia, ya
/// multiplicados) y cuánto medía el original.
pub struct Leida {
    pub ancho: u32,
    pub alto: u32,
    pub rgba: Vec<u8>,
    pub original: (u32, u32),
}

/// Lee una imagen, derecha (las cámaras anotan cómo estaban tomadas) y achicada para que su
/// lado mayor no pase de `lado_mayor`.
pub fn leer(ruta: &Path, lado_mayor: u32) -> Result<Leida, String> {
    use image::{DynamicImage, GenericImageView, ImageDecoder};
    let mut lector = image::ImageReader::open(ruta).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
    let mut limites = image::Limits::default();
    limites.max_alloc = Some(TOPE_DE_MEMORIA);
    limites.max_image_width = Some(32768);
    limites.max_image_height = Some(32768);
    lector.limits(limites);
    let mut decodificador = lector.into_decoder().map_err(|e| format!("no se entiende la imagen ({e})"))?;
    let orientacion = decodificador.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut imagen = DynamicImage::from_decoder(decodificador).map_err(|e| format!("no se entiende la imagen ({e})"))?;
    imagen.apply_orientation(orientacion);
    let original = imagen.dimensions();
    if original.0 == 0 || original.1 == 0 {
        return Err("la imagen no mide nada".into());
    }
    if original.0.max(original.1) > lado_mayor {
        // Primero un achicado rápido hasta cerca del tamaño, y después el fino.
        if original.0.max(original.1) > lado_mayor * 3 {
            imagen = imagen.thumbnail(lado_mayor * 2, lado_mayor * 2);
        }
        imagen = imagen.resize(lado_mayor, lado_mayor, image::imageops::FilterType::Triangle);
    }
    let mut rgba = imagen.into_rgba8();
    // Los colores van multiplicados por su transparencia, que es como los quiere el dibujante.
    for p in rgba.pixels_mut() {
        let a = p[3] as u32;
        if a < 255 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * a + 127) / 255) as u8;
            }
        }
    }
    let (ancho, alto) = rgba.dimensions();
    Ok(Leida { ancho, alto, rgba: rgba.into_raw(), original })
}

/// La miniatura de una imagen: un cuadrado de `MINIATURA` de lado, recortando lo que sobre.
fn miniatura_de(ruta: &Path) -> Result<Leida, String> {
    let l = leer(ruta, MINIATURA * 3)?;
    let imagen = image::RgbaImage::from_raw(l.ancho, l.alto, l.rgba).ok_or("imagen incompleta")?;
    let cuadrada = image::DynamicImage::ImageRgba8(imagen).resize_to_fill(MINIATURA, MINIATURA, image::imageops::FilterType::Triangle).into_rgba8();
    Ok(Leida { ancho: MINIATURA, alto: MINIATURA, rgba: cuadrada.into_raw(), original: l.original })
}

/// Dónde se guarda la miniatura de un archivo: su nombre sale de la ruta, el tamaño y la fecha
/// del archivo, así que si la foto cambia, la miniatura guardada deja de valer sola.
fn guardada_en(cache: &Path, ruta: &Path, sello: Option<(u64, std::time::SystemTime)>) -> PathBuf {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let fecha = sello.and_then(|(_, f)| f.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    for b in ruta.to_string_lossy().bytes().chain(sello.map_or(0, |s| s.0).to_le_bytes()).chain(fecha.to_le_bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    cache.join(format!("{h:016x}.jpg"))
}

/// La miniatura de una foto: la guardada, si está; si no, se saca y se guarda.
fn miniatura(cache: &Path, ruta: &Path, sello: Option<(u64, std::time::SystemTime)>) -> Result<Leida, String> {
    let guardada = guardada_en(cache, ruta, sello);
    if let Ok(l) = leer(&guardada, MINIATURA).and_then(|l| if (l.ancho, l.alto) == (MINIATURA, MINIATURA) { Ok(l) } else { Err(String::new()) }) {
        return Ok(l);
    }
    let l = miniatura_de(ruta)?;
    // Guardarla es un favor para la próxima vez: si no se puede, no importa.
    let _ = std::fs::create_dir_all(cache);
    let rgb: Vec<u8> = l.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    if let Ok(mut archivo) = std::fs::File::create(&guardada) {
        let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut archivo, 82).encode(&rgb, MINIATURA, MINIATURA, image::ExtendedColorType::Rgb8);
    }
    Ok(l)
}

enum Miniatura {
    Pendiente,
    Lista(egui::TextureHandle),
    Ninguna,
}

struct Miniaturas {
    pedidos: Sender<(PathBuf, Option<(u64, std::time::SystemTime)>)>,
    listas: Receiver<(PathBuf, Result<Leida, String>)>,
}

/// La foto que está abierta en grande.
pub struct Abierta {
    pub indice: usize,
    /// La imagen, cuando termina de leerse: su textura, cuánto mide así y cuánto medía el archivo.
    imagen: Option<(egui::TextureHandle, (u32, u32), (u32, u32))>,
    pub falla: Option<String>,
    /// Desde dónde llega la imagen que se está leyendo, y a qué foto corresponde.
    llegada: Option<(usize, Receiver<Result<Leida, String>>)>,
    /// Cuánto está acercada (1 = entera a la vista) y cuánto corrida desde el centro, en puntos.
    pub zoom: f32,
    corrida: Vec2,
    /// Cuartos de vuelta a la derecha que le dio la persona.
    pub giro: u8,
    pub completa: bool,
    controles: bool,
}

pub struct FotosState {
    pub dir: PathBuf,
    /// Dónde se guardan las miniaturas ya sacadas.
    cache: PathBuf,
    pub fotos: Vec<Foto>,
    mirada: bool,
    miniaturas: HashMap<PathBuf, (Option<(u64, std::time::SystemTime)>, Miniatura)>,
    hilo_de_miniaturas: Option<Miniaturas>,
    pub abierta: Option<Abierta>,
    pub mensaje: Option<String>,
    completa: bool,
}

fn es_foto(p: &Path) -> bool {
    p.extension().and_then(|x| x.to_str()).is_some_and(|x| TIPOS.contains(&x.to_ascii_lowercase().as_str()))
}

fn sello(p: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn fotos_en(dir: &Path, hondura: usize, salida: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if salida.len() >= MAXIMO || e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if hondura > 0 {
                fotos_en(&p, hondura - 1, salida);
            }
        } else if es_foto(&p) && p.is_file() {
            salida.push(p);
        }
    }
}

/// Una imagen de ejemplo, pintada aquí mismo: un degradado con el engranaje de Óxido OS. Así la
/// app tiene algo que mostrar el primer día sin traer fotos de nadie.
fn ejemplo(ancho: u32, alto: u32, arriba: [f32; 3], abajo: [f32; 3], engranaje: [f32; 3]) -> image::RgbImage {
    let (cx, cy, lado) = (ancho as f32 / 2.0, alto as f32 / 2.0, ancho.min(alto) as f32);
    image::RgbImage::from_fn(ancho, alto, |x, y| {
        // El fondo: de un color a otro, en diagonal.
        let t = ((x as f32 / ancho as f32) * 0.45 + (y as f32 / alto as f32) * 0.55).clamp(0.0, 1.0);
        let mut c = [0.0f32; 3];
        for i in 0..3 {
            c[i] = arriba[i] + (abajo[i] - arriba[i]) * t;
        }
        // El engranaje: un anillo con doce dientes. Cuánto lo cubre cada punto sale de su distancia al borde.
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let (r, angulo) = ((dx * dx + dy * dy).sqrt() / lado, dy.atan2(dx));
        let diente = ((angulo * 12.0).cos() * 4.0).clamp(-1.0, 1.0) * 0.5 + 0.5;
        let borde = 0.215 + 0.045 * diente;
        let cubre = ((borde - r) * lado / 1.5).clamp(0.0, 1.0) * ((r - 0.105) * lado / 1.5).clamp(0.0, 1.0);
        for i in 0..3 {
            c[i] += (engranaje[i] - c[i]) * cubre;
        }
        image::Rgb([c[0] as u8, c[1] as u8, c[2] as u8])
    })
}

impl FotosState {
    pub fn new(dir: PathBuf, cache: PathBuf) -> Self {
        FotosState { dir, cache, fotos: Vec::new(), mirada: false, miniaturas: HashMap::new(), hilo_de_miniaturas: None, abierta: None, mensaje: None, completa: false }
    }

    /// La carpeta lista, con dos imágenes de ejemplo la primera vez. (Si la persona las borra, no vuelven.)
    fn asegurar(&self) {
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let marca = crate::marca_de_ejemplos(&self.dir);
        if !marca.exists() {
            let ejemplos: [(&str, [f32; 3], [f32; 3], [f32; 3]); 2] = [
                ("Óxido OS - Atardecer.jpg", [255.0, 128.0, 72.0], [76.0, 28.0, 110.0], [255.0, 236.0, 220.0]),
                ("Óxido OS - Océano.jpg", [20.0, 70.0, 140.0], [10.0, 180.0, 170.0], [255.0, 122.0, 69.0]),
            ];
            for (nombre, arriba, abajo, engranaje) in ejemplos {
                let imagen = ejemplo(1600, 1000, arriba, abajo, engranaje);
                if let Ok(mut archivo) = std::fs::File::create(self.dir.join(nombre)) {
                    let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut archivo, 90).encode(imagen.as_raw(), 1600, 1000, image::ExtendedColorType::Rgb8);
                }
            }
            let _ = std::fs::write(&marca, "fotos de ejemplo creadas\n");
        }
    }

    /// Lee la carpeta de fotos.
    pub fn mirar(&mut self) {
        self.asegurar();
        let abierta = self.abierta.as_ref().and_then(|a| self.fotos.get(a.indice)).map(|f| f.ruta.clone());
        let mut rutas = Vec::new();
        fotos_en(&self.dir, HONDURA, &mut rutas);
        rutas.sort_by_cached_key(|p| p.strip_prefix(&self.dir).unwrap_or(p).to_string_lossy().to_lowercase());
        self.fotos = rutas
            .into_iter()
            .map(|p| Foto { nombre: p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), peso: std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0), sello: sello(&p), ruta: p })
            .collect();
        self.mirada = true;
        // La que estaba abierta sigue siendo la misma, aunque hayan llegado otras; si ya no está, se cierra.
        match (abierta.and_then(|r| self.fotos.iter().position(|f| f.ruta == r)), &mut self.abierta) {
            (Some(i), Some(a)) => a.indice = i,
            (None, Some(_)) => self.abierta = None,
            _ => {}
        }
        self.pedir_miniaturas();
    }

    pub fn volver_a_mirar(&mut self) {
        self.mirada = false;
    }

    fn pedir_miniaturas(&mut self) {
        self.miniaturas.retain(|ruta, _| self.fotos.iter().any(|f| &f.ruta == ruta));
        let faltan: Vec<(PathBuf, Option<(u64, std::time::SystemTime)>)> =
            self.fotos.iter().filter(|f| self.miniaturas.get(&f.ruta).is_none_or(|(s, _)| *s != f.sello)).map(|f| (f.ruta.clone(), f.sello)).take(CON_MINIATURA.saturating_sub(self.miniaturas.len())).collect();
        if faltan.is_empty() {
            return;
        }
        if self.hilo_de_miniaturas.is_none() {
            let (pedidos, por_hacer) = channel::<(PathBuf, Option<(u64, std::time::SystemTime)>)>();
            let (hechas, listas) = channel();
            let cache = self.cache.clone();
            let hilo = std::thread::Builder::new().name("fotos-miniaturas".into()).spawn(move || {
                // Con calma: que sacar miniaturas no le quite el procesador a lo que la persona está haciendo.
                unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, 10) };
                for (ruta, sello) in por_hacer {
                    let m = crate::plataforma::protegido("sacar la miniatura de una foto", || miniatura(&cache, &ruta, sello)).and_then(|m| m);
                    if hechas.send((ruta, m)).is_err() {
                        break;
                    }
                }
            });
            if hilo.is_ok() {
                self.hilo_de_miniaturas = Some(Miniaturas { pedidos, listas });
            }
        }
        let Some(hilo) = &self.hilo_de_miniaturas else { return };
        for (ruta, sello) in faltan {
            if hilo.pedidos.send((ruta.clone(), sello)).is_ok() {
                self.miniaturas.insert(ruta, (sello, Miniatura::Pendiente));
            }
        }
    }

    fn recoger_miniaturas(&mut self, ctx: &egui::Context) -> bool {
        if let Some(hilo) = &self.hilo_de_miniaturas {
            while let Ok((ruta, m)) = hilo.listas.try_recv() {
                let Some((_, lugar)) = self.miniaturas.get_mut(&ruta) else { continue };
                *lugar = match m {
                    Ok(l) => Miniatura::Lista(ctx.load_texture("miniatura_de_foto", egui::ColorImage::from_rgba_premultiplied([l.ancho as usize, l.alto as usize], &l.rgba), egui::TextureOptions::LINEAR)),
                    Err(_) => Miniatura::Ninguna,
                };
            }
        }
        self.miniaturas.values().any(|(_, m)| matches!(m, Miniatura::Pendiente))
    }

    /// ¿Tiene ya su miniatura la foto de ese nombre? (Para las pruebas.)
    pub fn con_miniatura(&self, nombre: &str) -> bool {
        self.fotos.iter().find(|f| f.nombre == nombre).and_then(|f| self.miniaturas.get(&f.ruta)).is_some_and(|(_, m)| matches!(m, Miniatura::Lista(_)))
    }

    /// Abre en grande la foto número `indice`. La imagen se lee en otro hilo.
    pub fn abrir(&mut self, indice: usize) {
        let Some(foto) = self.fotos.get(indice) else { return };
        let (envio, llegada) = channel();
        let ruta = foto.ruta.clone();
        let lanzado = std::thread::Builder::new().name("fotos-abrir".into()).spawn(move || {
            let _ = envio.send(crate::plataforma::protegido("abrir una foto", || leer(&ruta, LADO_MAYOR)).and_then(|l| l));
        });
        let completa = self.abierta.as_ref().map_or(self.completa, |a| a.completa);
        let controles = self.abierta.as_ref().is_none_or(|a| a.controles);
        self.abierta = Some(Abierta { indice, imagen: None, falla: lanzado.err().map(|e| e.to_string()), llegada: Some((indice, llegada)), zoom: 1.0, corrida: Vec2::ZERO, giro: 0, completa, controles });
        self.mensaje = None;
    }

    /// Abre la foto que está en esa ruta (elegida en Archivos). `Err` si no es de la carpeta.
    pub fn abrir_ruta(&mut self, ruta: &Path) -> Result<(), String> {
        self.mirar();
        let Some(i) = self.fotos.iter().position(|f| f.ruta == ruta) else {
            return Err("Fotos muestra las imágenes de la carpeta Fotos: esta está en otra parte".into());
        };
        self.abrir(i);
        Ok(())
    }

    pub fn cerrar(&mut self) {
        if let Some(a) = self.abierta.take() {
            self.completa = a.completa;
        }
    }

    /// La foto de al lado (`paso` = 1 la siguiente, -1 la anterior), si hay.
    pub fn pasar(&mut self, paso: i32) {
        let Some(a) = &self.abierta else { return };
        let nuevo = a.indice as i64 + paso as i64;
        if nuevo >= 0 && (nuevo as usize) < self.fotos.len() {
            self.abrir(nuevo as usize);
        }
    }

    /// ¿Ya llegó la imagen de la foto abierta? (Para las pruebas.)
    pub fn a_la_vista(&self) -> Option<((u32, u32), (u32, u32))> {
        self.abierta.as_ref().and_then(|a| a.imagen.as_ref()).map(|(_, mostrada, original)| (*mostrada, *original))
    }
}

fn boton(ui: &Ui, centro: egui::Pos2, radio: f32, nombre: &str, dibujar: impl FnOnce(&egui::Painter, egui::Pos2, f32, Color32)) -> egui::Response {
    let r = Rect::from_center_size(centro, vec2(radio * 2.0, radio * 2.0));
    let resp = labeled(ui, r, Id::unique(("foto_boton", nombre)), Sense::click(), nombre);
    let p = ui.painter();
    p.circle_filled(centro, radio, Color32::from_black_alpha(if resp.hovered() { 170 } else { 120 }));
    dibujar(p, centro, radio, Color32::WHITE);
    resp
}

fn flecha(p: &egui::Painter, c: egui::Pos2, r: f32, hacia: f32, col: Color32) {
    let s = Stroke::new(2.4, col);
    p.line_segment([c + vec2(-hacia * r * 0.2, -r * 0.4), c + vec2(hacia * r * 0.25, 0.0)], s);
    p.line_segment([c + vec2(hacia * r * 0.25, 0.0), c + vec2(-hacia * r * 0.2, r * 0.4)], s);
}

impl OsApp {
    /// La carpeta donde se guardan las fotos.
    pub fn carpeta_fotos(&self) -> PathBuf {
        self.data_dir.join("Fotos")
    }

    /// Botón «Atrás» del sistema dentro de Fotos. `false` si no queda nada que cerrar.
    pub fn fotos_back(&mut self) -> bool {
        match &mut self.fotos.abierta {
            Some(a) if a.completa => a.completa = false,
            Some(_) => self.fotos.cerrar(),
            None => return false,
        }
        true
    }

    pub fn app_fotos(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let ctx = ui.ctx().clone();
        if !self.fotos.mirada {
            self.fotos.mirar();
        }
        match self.fotos.abierta.as_ref().map(|a| a.completa) {
            None => self.fotos_cuadricula(ui, content, pal),
            Some(true) => {
                let todo = ctx.content_rect();
                egui::Area::new(Id::unique("foto_completa")).order(Order::Foreground).fixed_pos(todo.min).show(&ctx, |ui| self.fotos_grande(ui, todo));
            }
            Some(false) => self.fotos_grande(ui, content),
        }
    }

    /// La cuadrícula de miniaturas.
    fn fotos_cuadricula(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let f = &mut self.fotos;
        if f.recoger_miniaturas(ui.ctx()) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut abrir = None;
        let mut actualizar = false;
        let adentro = content.shrink2(vec2(24.0, 14.0));
        ui.scope_builder(UiBuilder::new().max_rect(adentro).id_salt("fotos_cuadricula"), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Fotos").size(24.0).strong().color(pal.text));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("{}", f.fotos.len())).size(15.0).color(pal.sub));
                ui.add_space(14.0);
                if ui.button(RichText::new("Actualizar").size(14.5)).clicked() {
                    actualizar = true;
                }
            });
            if let Some(m) = &f.mensaje {
                ui.label(RichText::new(m).size(14.0).color(Color32::from_rgb(255, 170, 120)));
            }
            ui.add_space(6.0);
            if f.fotos.is_empty() {
                ui.add_space(30.0);
                heading(ui, pal, "Todavía no hay fotos");
                ui.label(RichText::new("Conecta la tablet a un computador con el cable USB y copia tus fotos a la carpeta Fotos. Se ven las imágenes JPEG, PNG, GIF, WebP y BMP.").size(15.0).color(pal.sub));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // Tantas columnas como quepan, con las miniaturas de unos 150 puntos.
                let ancho = ui.available_width();
                let columnas = ((ancho + 8.0) / 158.0).floor().max(2.0) as usize;
                let lado = (ancho - 8.0 * (columnas - 1) as f32) / columnas as f32;
                for (fila, de_la_fila) in f.fotos.chunks(columnas).enumerate() {
                    let (zona, _) = ui.allocate_exact_size(vec2(ancho, lado), Sense::hover());
                    // Solo se dibujan las filas que están a la vista.
                    if !ui.is_rect_visible(zona) {
                        continue;
                    }
                    for (columna, foto) in de_la_fila.iter().enumerate() {
                        let i = fila * columnas + columna;
                        let r = Rect::from_min_size(zona.min + vec2(columna as f32 * (lado + 8.0), 0.0), vec2(lado, lado));
                        let resp = labeled(ui, r, Id::unique(("foto_celda", i)), Sense::click(), format!("Foto {}", foto.nombre));
                        let p = ui.painter();
                        match f.miniaturas.get(&foto.ruta) {
                            Some((_, Miniatura::Lista(t))) => {
                                p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            Some((_, Miniatura::Ninguna)) => {
                                p.rect_filled(r, 0.0, pal.panel2);
                                p.text(r.center(), Align2::CENTER_CENTER, "No se puede\nmostrar", FontId::proportional(13.0), pal.sub);
                            }
                            _ => {
                                p.rect_filled(r, 0.0, pal.panel2);
                            }
                        }
                        if resp.hovered() {
                            p.rect_stroke(r, 0.0, Stroke::new(2.0, pal.accent), egui::StrokeKind::Inside);
                        }
                        if resp.clicked() {
                            abrir = Some(i);
                        }
                    }
                }
            });
        });
        if actualizar {
            f.volver_a_mirar();
            f.mensaje = None;
        }
        if let Some(i) = abrir {
            f.abrir(i);
            ui.ctx().request_repaint();
        }
    }

    /// La foto abierta, dentro de `zona`.
    fn fotos_grande(&mut self, ui: &mut Ui, zona: Rect) {
        enum Pedido {
            Pasar(i32),
            Girar,
            Zoom(f32),
            Completa,
            Cerrar,
        }
        let ctx = ui.ctx().clone();
        let cuantas = self.fotos.fotos.len();
        let Some(a) = self.fotos.abierta.as_mut() else { return };
        let Some(foto) = self.fotos.fotos.get(a.indice) else {
            self.fotos.cerrar();
            return;
        };
        // ¿Llegó la imagen que se estaba leyendo?
        if let Some((indice, llegada)) = &a.llegada {
            match llegada.try_recv() {
                Ok(Ok(l)) if *indice == a.indice => {
                    let textura = ctx.load_texture("foto", egui::ColorImage::from_rgba_premultiplied([l.ancho as usize, l.alto as usize], &l.rgba), egui::TextureOptions::LINEAR);
                    a.imagen = Some((textura, (l.ancho, l.alto), l.original));
                    a.llegada = None;
                }
                Ok(Ok(_)) => a.llegada = None,
                Ok(Err(e)) => {
                    a.falla = Some(e);
                    a.llegada = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(30)),
                Err(_) => {
                    a.falla = Some("no se pudo leer la imagen".into());
                    a.llegada = None;
                }
            }
        }
        let mut pedido: Option<Pedido> = None;
        let fondo = labeled(ui, zona, Id::unique("foto_fondo"), Sense::click_and_drag(), "Foto");
        let p = ui.painter().clone();
        p.rect_filled(zona, 0.0, Color32::BLACK);
        // Con dos dedos (o la rueda con Ctrl, en un PC) se acerca y se aleja.
        let de_dos_dedos = ui.input(|i| i.zoom_delta());
        if fondo.hovered() && (de_dos_dedos - 1.0).abs() > 0.001 {
            a.zoom = (a.zoom * de_dos_dedos).clamp(1.0, ZOOM_MAXIMO);
        }
        if let Some((textura, (ancho, alto), _)) = &a.imagen {
            // Las medidas con que se ve, contando los giros; entera en la zona con zoom 1.
            let (ancho, alto) = if a.giro % 2 == 1 { (*alto as f32, *ancho as f32) } else { (*ancho as f32, *alto as f32) };
            let escala = (zona.width() / ancho).min(zona.height() / alto) * a.zoom;
            let medida = vec2(ancho * escala, alto * escala);
            // Corrida: solo lo que sobra por cada lado; si cabe entera en un sentido, queda al centro.
            if fondo.dragged() && a.zoom > 1.0 {
                a.corrida += fondo.drag_delta();
            }
            let tope = ((medida - zona.size()) / 2.0).max(Vec2::ZERO);
            a.corrida = a.corrida.clamp(-tope, tope);
            let donde = Rect::from_center_size(zona.center() + a.corrida, medida);
            let esquinas = [donde.left_top(), donde.right_top(), donde.right_bottom(), donde.left_bottom()];
            let de_la_imagen = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
            let corrida = (4 - a.giro as usize % 4) % 4;
            let mut malla = egui::Mesh::with_texture(textura.id());
            for (i, esquina) in esquinas.iter().enumerate() {
                malla.vertices.push(egui::epaint::Vertex { pos: *esquina, uv: de_la_imagen[(i + corrida) % 4], color: Color32::WHITE });
            }
            malla.indices.extend([0, 1, 2, 0, 2, 3]);
            p.with_clip_rect(zona).add(Shape::mesh(malla));
        } else if let Some(falla) = &a.falla {
            p.text(zona.center(), Align2::CENTER_CENTER, format!("No se puede mostrar «{}»\n{falla}", foto.nombre), FontId::proportional(17.0), Color32::from_rgb(255, 170, 120));
        } else {
            p.text(zona.center(), Align2::CENTER_CENTER, "Abriendo la foto…", FontId::proportional(18.0), Color32::from_gray(170));
        }
        // Los gestos: un toque muestra u oculta los controles; dos, acercan o devuelven; deslizar
        // con la foto entera pasa a la de al lado.
        if fondo.double_clicked() {
            pedido = Some(Pedido::Zoom(if a.zoom > 1.01 { 1.0 } else { 2.5 }));
        } else if fondo.clicked() {
            a.controles = !a.controles;
        }
        if fondo.drag_stopped() && a.zoom <= 1.01 {
            let arrastre = ui.input(|i| i.pointer.press_origin().zip(i.pointer.interact_pos()).map(|(de, a)| a - de)).unwrap_or(Vec2::ZERO);
            if arrastre.x.abs() > 80.0 && arrastre.x.abs() > arrastre.y.abs() * 1.5 {
                pedido = Some(Pedido::Pasar(if arrastre.x < 0.0 { 1 } else { -1 }));
            }
        }
        if a.controles {
            let arriba = Rect::from_min_size(zona.min, vec2(zona.width(), 60.0));
            p.rect_filled(arriba, 0.0, Color32::from_black_alpha(110));
            if boton(ui, arriba.left_center() + vec2(38.0, 0.0), 22.0, "Cerrar la foto", |p, c, r, col| flecha(p, c, r, -1.0, col)).clicked() {
                pedido = Some(Pedido::Cerrar);
            }
            let medidas = a.imagen.as_ref().map(|(_, _, (w, h))| format!(" · {w}×{h}")).unwrap_or_default();
            p.text(arriba.left_center() + vec2(76.0, 0.0), Align2::LEFT_CENTER, format!("{} · {} de {cuantas}{medidas} · {}", foto.nombre, a.indice + 1, crate::tamano_legible(foto.peso)), FontId::proportional(16.0), Color32::WHITE);
            // A los lados, la anterior y la siguiente.
            if a.indice > 0 && boton(ui, pos2(zona.left() + 44.0, zona.center().y), 26.0, "Foto anterior", |p, c, r, col| flecha(p, c, r, -1.0, col)).clicked() {
                pedido = Some(Pedido::Pasar(-1));
            }
            if a.indice + 1 < cuantas && boton(ui, pos2(zona.right() - 44.0, zona.center().y), 26.0, "Foto siguiente", |p, c, r, col| flecha(p, c, r, 1.0, col)).clicked() {
                pedido = Some(Pedido::Pasar(1));
            }
            // Abajo: alejar, acercar, girar y pantalla completa.
            let y = zona.bottom() - 40.0;
            let cx = zona.center().x;
            if boton(ui, pos2(cx - 96.0, y), 22.0, "Alejar", |p, c, r, col| {
                p.line_segment([c - vec2(r * 0.4, 0.0), c + vec2(r * 0.4, 0.0)], Stroke::new(2.4, col));
            })
            .clicked()
            {
                pedido = Some(Pedido::Zoom(a.zoom / 1.6));
            }
            if boton(ui, pos2(cx - 32.0, y), 22.0, "Acercar", |p, c, r, col| {
                p.line_segment([c - vec2(r * 0.4, 0.0), c + vec2(r * 0.4, 0.0)], Stroke::new(2.4, col));
                p.line_segment([c - vec2(0.0, r * 0.4), c + vec2(0.0, r * 0.4)], Stroke::new(2.4, col));
            })
            .clicked()
            {
                pedido = Some(Pedido::Zoom(a.zoom * 1.6));
            }
            if boton(ui, pos2(cx + 32.0, y), 22.0, "Girar la foto", |p, c, r, col| {
                // Tres cuartos de círculo con una punta de flecha.
                let puntos: Vec<egui::Pos2> = (0..=18).map(|k| k as f32 / 18.0 * 4.7 - 1.57).map(|t| c + vec2(t.cos(), t.sin()) * r * 0.42).collect();
                p.add(Shape::line(puntos, Stroke::new(2.2, col)));
                p.add(Shape::convex_polygon(vec![c + vec2(-r * 0.12, -r * 0.62), c + vec2(r * 0.2, -r * 0.42), c + vec2(-r * 0.12, -r * 0.22)], col, Stroke::NONE));
            })
            .clicked()
            {
                pedido = Some(Pedido::Girar);
            }
            let completa = a.completa;
            if boton(ui, pos2(cx + 96.0, y), 22.0, if completa { "Salir de la pantalla completa" } else { "Pantalla completa" }, |p, c, r, col| {
                let s = Stroke::new(2.2, col);
                let (lejos, cerca) = if completa { (r * 0.2, r * 0.5) } else { (r * 0.5, r * 0.2) };
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let esquina = c + vec2(sx * lejos, sy * lejos);
                    p.line_segment([esquina, c + vec2(sx * cerca, sy * lejos)], s);
                    p.line_segment([esquina, c + vec2(sx * lejos, sy * cerca)], s);
                }
            })
            .clicked()
            {
                pedido = Some(Pedido::Completa);
            }
        }
        // Con un teclado: flechas, más y menos, y Escape.
        ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowRight) {
                pedido = Some(Pedido::Pasar(1));
            } else if i.key_pressed(egui::Key::ArrowLeft) {
                pedido = Some(Pedido::Pasar(-1));
            } else if i.key_pressed(egui::Key::Escape) && a.completa {
                pedido = Some(Pedido::Completa);
            }
        });
        match pedido {
            Some(Pedido::Pasar(paso)) => self.fotos.pasar(paso),
            Some(Pedido::Girar) => {
                a.giro = (a.giro + 1) % 4;
                a.corrida = Vec2::ZERO;
            }
            Some(Pedido::Zoom(z)) => {
                a.zoom = z.clamp(1.0, ZOOM_MAXIMO);
                if a.zoom <= 1.01 {
                    a.corrida = Vec2::ZERO;
                }
            }
            Some(Pedido::Completa) => a.completa = !a.completa,
            Some(Pedido::Cerrar) => self.fotos.cerrar(),
            None => {}
        }
        if pedido.is_some() {
            ctx.request_repaint();
        }
    }
}
