//! Lo que comparten las apps de ArtCraft que llegaron después de PDFCraft (GridCraft, WordCraft
//! y DeckCraft): la biblioteca de archivos de la carpeta Documentos, los botones de la barra,
//! el aviso de abajo y las tipografías que sus motores necesitan para dibujar texto.

use crate::{labeled, Palette};
use egui::{pos2, vec2, Align2, Color32, ColorImage, FontId, Id, Rect, RichText, Sense, TextureHandle, TextureOptions, Ui, UiBuilder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const BARRA: f32 = 52.0;

/// Una imagen ya subida al dibujante, con su tamaño en píxeles.
pub struct Imagen {
    pub tex: TextureHandle,
    pub size: [u32; 2],
}

/// De píxeles RGBA con el color ya multiplicado por la transparencia (así los entregan los motores).
pub fn imagen(ctx: &egui::Context, nombre: &str, ancho: u32, alto: u32, rgba: &[u8]) -> Option<Imagen> {
    if ancho == 0 || alto == 0 || rgba.len() != ancho as usize * alto as usize * 4 {
        return None;
    }
    let img = ColorImage::from_rgba_premultiplied([ancho as usize, alto as usize], rgba);
    Some(Imagen { tex: ctx.load_texture(nombre, img, TextureOptions::LINEAR), size: [ancho, alto] })
}

pub use crate::plataforma::protegido;

/// Un archivo que se está abriendo en un hilo aparte, para que la pantalla no se detenga
/// mientras el motor lo lee (un documento de cien páginas tarda unos tres segundos en la tablet).
pub struct Apertura<T> {
    pub path: PathBuf,
    resultado: std::sync::mpsc::Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Apertura<T> {
    /// Empieza a abrir `path` con `leer`, en su propio hilo. `que` dice qué se hace, para el
    /// aviso si falla («abrir el documento»).
    pub fn empezar(path: &Path, que: &'static str, leer: impl FnOnce(&Path) -> Result<T, String> + Send + 'static) -> Apertura<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        let ruta = path.to_path_buf();
        // Con pila holgada: paginar un documento con tablas dentro de tablas baja muchos niveles.
        let hilo = std::thread::Builder::new().name("oxido-abrir".into()).stack_size(16 << 20).spawn(move || {
            let r = protegido(que, || leer(&ruta)).and_then(|r| r);
            let _ = tx.send(r);
        });
        if let Err(e) = hilo {
            // Sin hilo no hay quién conteste: el receptor queda cerrado y `lista` lo dice.
            crate::plataforma::registrar(&format!("artcraft: no se pudo crear el hilo para abrir: {e}"));
        }
        Apertura { path: path.to_path_buf(), resultado: rx }
    }

    /// El resultado, si ya está. Se pregunta en cada fotograma.
    pub fn lista(&mut self) -> Option<Result<T, String>> {
        match self.resultado.try_recv() {
            Ok(r) => Some(r),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("No se pudo abrir el archivo".into())),
        }
    }

    /// Espera el resultado (para quien no tiene pantalla que atender: las pruebas).
    pub fn esperar(self) -> Result<T, String> {
        self.resultado.recv().unwrap_or_else(|_| Err("No se pudo abrir el archivo".into()))
    }
}

/// El aviso de que se está abriendo un archivo, sobre la app. Se queda con los toques.
pub fn abriendo(ui: &mut Ui, content: Rect, pal: Palette, id: &str, path: &Path) {
    labeled(ui, content, Id::unique((id, "abriendo")), Sense::click_and_drag(), "Abriendo");
    let p = ui.painter();
    p.rect_filled(content, 0.0, Color32::from_black_alpha(120));
    let nombre = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let g = p.layout(format!("Abriendo «{nombre}»…"), FontId::proportional(17.0), pal.text, (content.width() - 120.0).max(120.0));
    let caja = Rect::from_center_size(content.center(), g.size() + vec2(56.0, 36.0));
    p.rect_filled(caja, 16.0, pal.panel);
    p.galley(caja.center() - g.size() / 2.0, g, pal.text);
    // Se vuelve a mirar pronto si ya terminó.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
}

/// Un archivo de la biblioteca de una app.
pub struct Entrada {
    pub path: PathBuf,
    pub nombre: String,
    /// La extensión, en minúsculas.
    pub ext: String,
    pub bytes: u64,
    pub modificado: std::time::SystemTime,
}

fn extension(path: &Path) -> String {
    path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// ¿Es `path` un archivo de alguno de estos tipos? (Por su extensión, sin importar mayúsculas.)
pub fn es_de_tipo(path: &Path, tipos: &[&str]) -> bool {
    tipos.contains(&extension(path).as_str())
}

/// Los archivos de `carpeta` de los tipos dados, primero los más nuevos.
pub fn listar(carpeta: &Path, tipos: &[&str]) -> Vec<Entrada> {
    let mut lista = Vec::new();
    if let Ok(rd) = std::fs::read_dir(carpeta) {
        for e in rd.flatten() {
            let path = e.path();
            let nombre = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            // Los que empiezan con punto o con «~$» son archivos de trabajo de otros programas.
            if !path.is_file() || !es_de_tipo(&path, tipos) || nombre.starts_with('.') || nombre.starts_with("~$") {
                continue;
            }
            let meta = e.metadata().ok();
            lista.push(Entrada {
                ext: extension(&path),
                nombre,
                bytes: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                modificado: meta.and_then(|m| m.modified().ok()).unwrap_or(std::time::UNIX_EPOCH),
                path,
            });
        }
    }
    lista.sort_by(|a, b| b.modificado.cmp(&a.modificado).then(a.nombre.cmp(&b.nombre)));
    lista
}

/// La marca de que una app ya dejó sus archivos de ejemplo en Documentos. Va al lado de la
/// carpeta, no dentro: adentro solo va lo de la persona. Una por app, porque cada una llegó en
/// un momento distinto.
pub fn marca_de_ejemplos(carpeta: &Path, app: &str) -> PathBuf {
    let nombre = carpeta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    carpeta.with_file_name(format!("{nombre}.ejemplos-{app}"))
}

/// Un nombre de archivo que todavía no existe en `carpeta`: «nombre.ext», «nombre (2).ext»…
pub fn ruta_libre(carpeta: &Path, nombre: &str, ext: &str) -> PathBuf {
    let mut p = carpeta.join(format!("{nombre}.{ext}"));
    let mut k = 2;
    while p.exists() {
        p = carpeta.join(format!("{nombre} ({k}).{ext}"));
        k += 1;
    }
    p
}

/// Botón de barra de herramientas con nombre accesible.
pub fn boton(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, rotulo: &str, activo: bool, marcado: bool, pal: Palette) -> bool {
    boton_nombrado(ui, rect, id, rotulo, rotulo, activo, marcado, pal)
}

/// Un botón cuyo rótulo es un signo: `nombre` es lo que dice de él un lector de pantalla.
#[allow(clippy::too_many_arguments)]
pub fn boton_nombrado(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, rotulo: &str, nombre: &str, activo: bool, marcado: bool, pal: Palette) -> bool {
    let resp = labeled(ui, rect, Id::unique(("artcraft_boton", id)), if activo { Sense::click() } else { Sense::hover() }, nombre);
    let p = ui.painter();
    let fondo = if marcado {
        pal.accent
    } else if resp.hovered() && activo {
        pal.panel2
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, 10.0, fondo);
    let color = if !activo {
        pal.sub.gamma_multiply(0.5)
    } else if marcado {
        Color32::WHITE
    } else {
        pal.text
    };
    p.text(rect.center(), Align2::CENTER_CENTER, rotulo, FontId::proportional(14.5), color);
    activo && resp.clicked()
}

/// El ancho que ocupa un botón de la barra con ese rótulo.
pub fn ancho_de_boton(ui: &Ui, s: &str) -> f32 {
    ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(14.5), Color32::WHITE).size().x + 24.0
}

/// Pone botones de derecha a izquierda en una barra. Devuelve dónde quedó el borde libre.
pub struct Derecha {
    x: f32,
    y: f32,
}

impl Derecha {
    pub fn new(barra: Rect, y: f32) -> Self {
        Derecha { x: barra.right() - 10.0, y }
    }

    pub fn boton(&mut self, ui: &Ui, id: &str, rotulo: &str, activo: bool, marcado: bool, pal: Palette) -> bool {
        let w = ancho_de_boton(ui, rotulo).max(40.0);
        let r = Rect::from_min_size(pos2(self.x - w, self.y + 8.0), vec2(w, BARRA - 16.0));
        self.x -= w + 4.0;
        boton(ui, r, id, rotulo, activo, marcado, pal)
    }

    /// Un texto fijo (sin tocar) de ancho `w`. Devuelve su lugar.
    pub fn hueco(&mut self, w: f32) -> Rect {
        let r = Rect::from_min_size(pos2(self.x - w, self.y), vec2(w, BARRA));
        self.x -= w + 4.0;
        r
    }

    pub fn borde(&self) -> f32 {
        self.x
    }
}

/// El aviso de abajo (lo último que pasó: guardado, error…). Tocarlo lo cierra.
pub fn aviso(ui: &Ui, content: Rect, mensaje: &mut Option<(String, bool)>, id: &str) {
    let Some((msg, error)) = mensaje.clone() else { return };
    let p = ui.painter();
    let g = p.layout(msg, FontId::proportional(14.5), Color32::WHITE, (content.width() - 80.0).max(120.0));
    let r = Rect::from_center_size(pos2(content.center().x, content.bottom() - 24.0 - g.size().y / 2.0 - 9.0), g.size() + vec2(40.0, 18.0));
    let resp = labeled(ui, r, Id::unique(("artcraft_aviso", id)), Sense::click(), "Cerrar aviso");
    p.rect_filled(r, 16.0, if error { Color32::from_rgb(170, 50, 45) } else { Color32::from_rgba_unmultiplied(20, 22, 30, 235) });
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    if resp.clicked() {
        *mensaje = None;
    }
}

fn tamano(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", (b / 1024).max(1))
    }
}

/// Lo que la persona pidió en la biblioteca.
pub enum Pedido {
    Abrir(PathBuf),
    Borrar(PathBuf),
    /// El botón propio de la app (por ejemplo «Hoja nueva»).
    Propio,
    Actualizar,
}

/// Cómo se ve la biblioteca de una app.
pub struct Biblioteca<'a> {
    /// Prefijo de los identificadores, distinto por app.
    pub id: &'a str,
    pub titulo: &'a str,
    pub detalle: String,
    /// Rótulo del botón propio de la app, si tiene.
    pub propio: Option<&'a str>,
    pub vacia: &'a str,
    /// Color de la tarjeta de un archivo sin miniatura.
    pub color: Color32,
    /// Proporción (alto / ancho) del recuadro de la miniatura.
    pub proporcion: f32,
}

/// Dibuja la biblioteca: una tarjeta por archivo, con su miniatura si ya está hecha. `falta`
/// recibe el primer archivo visible que todavía no tiene miniatura (para hacer una por fotograma).
pub fn biblioteca(
    ui: &mut Ui,
    body: Rect,
    pal: Palette,
    como: &Biblioteca,
    entradas: &[Entrada],
    miniaturas: Option<&HashMap<PathBuf, Option<Imagen>>>,
    confirmar_borrar: &mut Option<PathBuf>,
    falta: &mut Option<PathBuf>,
) -> Option<Pedido> {
    let mut pedido = None;
    let inner = body.shrink2(vec2(28.0, 16.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt((como.id, "biblioteca")), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(como.titulo).size(24.0).strong().color(pal.text));
            ui.add_space(16.0);
            ui.label(RichText::new(&como.detalle).size(14.0).color(pal.sub));
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if let Some(propio) = como.propio {
                if ui.button(RichText::new(propio).size(15.0)).clicked() {
                    pedido = Some(Pedido::Propio);
                }
            }
            if ui.button(RichText::new("Actualizar").size(15.0)).clicked() {
                pedido = Some(Pedido::Actualizar);
            }
        });
        ui.add_space(10.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let card_w = 196.0;
            let alto_mini = ((card_w - 28.0) * como.proporcion).round();
            let card_h = alto_mini + 100.0;
            let cols = ((ui.available_width() + 18.0) / (card_w + 18.0)).floor().max(1.0) as usize;
            let filas = entradas.len().div_ceil(cols);
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), filas as f32 * (card_h + 18.0)), Sense::hover());
            for (i, e) in entradas.iter().enumerate() {
                let r = Rect::from_min_size(
                    area.min + vec2((i % cols) as f32 * (card_w + 18.0), (i / cols) as f32 * (card_h + 18.0)),
                    vec2(card_w, card_h),
                );
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let resp = labeled(ui, r, Id::unique((como.id, "doc", i)), Sense::click(), format!("Abrir {}", e.nombre));
                let p = ui.painter();
                p.rect_filled(r, 16.0, if resp.hovered() { pal.panel2 } else { pal.panel });
                let tr = Rect::from_min_size(r.min + vec2(14.0, 14.0), vec2(card_w - 28.0, alto_mini));
                p.rect_filled(tr, 6.0, pal.bg);
                match miniaturas.map(|m| m.get(&e.path)) {
                    Some(Some(Some(t))) => {
                        let s = (tr.width() / t.size[0] as f32).min(tr.height() / t.size[1] as f32);
                        let ir = Rect::from_center_size(tr.center(), vec2(t.size[0] as f32 * s, t.size[1] as f32 * s));
                        p.rect_filled(ir.translate(vec2(0.0, 2.0)), 2.0, Color32::from_black_alpha(50));
                        p.image(t.tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    Some(None) => {
                        if falta.is_none() {
                            *falta = Some(e.path.clone());
                        }
                        p.text(tr.center(), Align2::CENTER_CENTER, "…", FontId::proportional(22.0), pal.sub);
                    }
                    // Sin miniatura (la app no las hace, o este archivo no se pudo dibujar): su tipo.
                    Some(Some(None)) | None => {
                        let hoja = Rect::from_center_size(tr.center(), vec2(tr.height() * 0.62, tr.height() * 0.8).min(tr.size() * 0.86));
                        p.rect_filled(hoja, 6.0, como.color);
                        p.text(hoja.center(), Align2::CENTER_CENTER, e.ext.to_uppercase(), FontId::proportional(18.0), Color32::WHITE);
                    }
                }
                let nombre = p.layout(e.nombre.clone(), FontId::proportional(15.0), pal.text, card_w - 28.0);
                let clip = Rect::from_min_max(pos2(r.left(), tr.bottom()), pos2(r.right(), r.bottom() - 34.0));
                p.with_clip_rect(clip).galley(pos2(r.left() + 14.0, tr.bottom() + 10.0), nombre, pal.text);
                p.text(pos2(r.left() + 14.0, r.bottom() - 18.0), Align2::LEFT_CENTER, format!("{} · {}", e.ext, tamano(e.bytes)), FontId::proportional(12.5), pal.sub);
                let del = Rect::from_center_size(pos2(r.right() - 40.0, r.bottom() - 18.0), vec2(64.0, 26.0));
                let confirmando = confirmar_borrar.as_ref() == Some(&e.path);
                let dr = labeled(ui, del, Id::unique((como.id, "del", i)), Sense::click(), format!("Borrar {}", e.nombre));
                p.rect_filled(del, 13.0, if confirmando { Color32::from_rgb(200, 60, 50) } else if dr.hovered() { pal.line } else { pal.panel2 });
                p.text(del.center(), Align2::CENTER_CENTER, if confirmando { "¿Seguro?" } else { "Borrar" }, FontId::proportional(12.5), if confirmando { Color32::WHITE } else { pal.text });
                if dr.clicked() {
                    if confirmando {
                        *confirmar_borrar = None;
                        pedido = Some(Pedido::Borrar(e.path.clone()));
                    } else {
                        *confirmar_borrar = Some(e.path.clone());
                    }
                } else if resp.clicked() {
                    pedido = Some(Pedido::Abrir(e.path.clone()));
                }
            }
            if entradas.is_empty() {
                ui.label(RichText::new(como.vacia).size(16.0).color(pal.sub));
            }
        });
    });
    pedido
}

/// Una pregunta a pantalla completa de la app, con dos o tres salidas. Devuelve el índice de
/// la respuesta tocada.
pub fn pregunta(ui: &mut Ui, content: Rect, pal: Palette, id: &str, titulo: &str, texto: &str, respuestas: &[&str]) -> Option<usize> {
    let mut elegida = None;
    labeled(ui, content, Id::unique((id, "fondo")), Sense::click_and_drag(), "Fondo de la pregunta");
    ui.painter().rect_filled(content, 0.0, Color32::from_black_alpha(150));
    let caja = Rect::from_center_size(content.center(), vec2((content.width() - 32.0).min(520.0), 210.0));
    ui.painter().rect_filled(caja, 18.0, pal.panel);
    let dentro = caja.shrink(22.0);
    ui.scope_builder(UiBuilder::new().max_rect(dentro).id_salt((id, "pregunta")), |ui| {
        ui.label(RichText::new(titulo).size(20.0).color(pal.text));
        ui.add_space(4.0);
        ui.label(RichText::new(texto).size(15.0).color(pal.sub));
    });
    let n = respuestas.len().max(1) as f32;
    let ancho = (dentro.width() - 12.0 * (n - 1.0)) / n;
    for (i, r) in respuestas.iter().enumerate() {
        let rect = Rect::from_min_size(pos2(dentro.left() + i as f32 * (ancho + 12.0), dentro.bottom() - 44.0), vec2(ancho, 44.0));
        let ultimo = i + 1 == respuestas.len();
        let b = egui::Button::new(RichText::new(*r).size(15.5).color(if ultimo { Color32::WHITE } else { pal.text })).fill(if ultimo { pal.accent } else { pal.panel2 });
        if ui.put(rect, b).clicked() {
            elegida = Some(i);
        }
    }
    elegida
}

// ---------------------------------------------------------------------------------------------
// Tipografías
// ---------------------------------------------------------------------------------------------

/// Las tipografías que los motores de WordCraft y DeckCraft pueden usar para dibujar texto, como
/// bytes de archivos TrueType u OpenType.
///
/// La tablet no tiene tipografías instaladas, así que salen de tres lugares: las que egui trae
/// incrustadas (siempre), las que se incrustaron al compilar (rasgo «tipografias», ver
/// `scripts/tipografias.sh`) y las que la persona deje en la carpeta `Tipografías` de los datos.
#[cfg(any(feature = "wordcraft", feature = "deckcraft"))]
pub fn tipografias(carpeta: &Path) -> Vec<std::sync::Arc<Vec<u8>>> {
    use std::sync::Arc;
    let mut todas: Vec<Arc<Vec<u8>>> = Vec::new();
    #[cfg(feature = "tipografias")]
    for bytes in INCRUSTADAS {
        todas.push(Arc::new(bytes.to_vec()));
    }
    // Las de egui van al final: sirven de respaldo para signos y emojis.
    let de_egui = egui::FontDefinitions::default();
    let mut nombres: Vec<&String> = de_egui.font_data.keys().collect();
    nombres.sort();
    let respaldo: Vec<Arc<Vec<u8>>> = nombres.into_iter().map(|n| Arc::new((*de_egui.font_data[n].font).as_ref().to_vec())).collect();
    let mut archivos: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(carpeta) {
        archivos.extend(rd.flatten().map(|e| e.path()).filter(|p| es_de_tipo(p, &["ttf", "otf", "ttc"])));
    }
    archivos.sort();
    for a in archivos.into_iter().take(200) {
        if let Ok(bytes) = std::fs::read(&a) {
            todas.push(Arc::new(bytes));
        }
    }
    todas.extend(respaldo);
    todas
}

/// Las tipografías incrustadas al compilar: de las mismas medidas que las más usadas en
/// documentos de oficina (Carlito por Calibri, Liberation por Arial, Times New Roman y Courier
/// New, Caladea por Cambria), para que los renglones y las páginas corten donde deben.
#[cfg(feature = "tipografias")]
const INCRUSTADAS: &[&[u8]] = &[
    include_bytes!("../externos/tipografias/Carlito-Regular.ttf"),
    include_bytes!("../externos/tipografias/Carlito-Bold.ttf"),
    include_bytes!("../externos/tipografias/Carlito-Italic.ttf"),
    include_bytes!("../externos/tipografias/Carlito-BoldItalic.ttf"),
    include_bytes!("../externos/tipografias/LiberationSans-Regular.ttf"),
    include_bytes!("../externos/tipografias/LiberationSans-Bold.ttf"),
    include_bytes!("../externos/tipografias/LiberationSans-Italic.ttf"),
    include_bytes!("../externos/tipografias/LiberationSans-BoldItalic.ttf"),
    include_bytes!("../externos/tipografias/LiberationSerif-Regular.ttf"),
    include_bytes!("../externos/tipografias/LiberationSerif-Bold.ttf"),
    include_bytes!("../externos/tipografias/LiberationSerif-Italic.ttf"),
    include_bytes!("../externos/tipografias/LiberationSerif-BoldItalic.ttf"),
    include_bytes!("../externos/tipografias/LiberationMono-Regular.ttf"),
    include_bytes!("../externos/tipografias/LiberationMono-Bold.ttf"),
    include_bytes!("../externos/tipografias/Caladea-Regular.ttf"),
    include_bytes!("../externos/tipografias/Caladea-Bold.ttf"),
];
