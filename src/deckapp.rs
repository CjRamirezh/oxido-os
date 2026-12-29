//! DeckCraft instalado como app de Óxido OS: ver y presentar diapositivas.
//!
//! La interfaz está hecha para la tablet, pero el trabajo lo hacen las piezas reales de
//! DeckCraft: sus lectores de pptx, ppt y de su formato propio, su dibujante de diapositivas
//! (`deckcraft-render`) y su control de la presentación (`deckcraft-anim`: los pasos de cada
//! diapositiva, las ocultas, el orden). Es un visor: las presentaciones no se editan aquí.

use crate::artcraft::{self, Apertura, Biblioteca, Derecha, Entrada, Imagen, Pedido, BARRA};
use crate::{labeled, OsApp, Palette};
use deckcraft_anim::{ShowAction, ShowState, Timeline};
use deckcraft_model::{Presentation, ShapeId};
use deckcraft_render::{ParaState, RenderOpts, ShapeState};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Order, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Los tipos de archivo que DeckCraft abre.
pub const TIPOS: &[&str] = &["pptx", "ppsx", "potx", "ppt", "pps", "pot", "deckcraft"];
/// La versión de DeckCraft con que está probada esta app (sus piezas no la dicen ellas mismas).
pub const VERSION: &str = "0.20.0";

const MINI_W: f32 = 168.0;
const LADO_W: f32 = 200.0;
const NARANJA: Color32 = Color32::from_rgb(214, 96, 30);
/// Sobre este tamaño no se hace miniatura en la biblioteca: abrir el archivo tarda demasiado.
const TOPE_MINIATURA: u64 = 40 << 20;

pub struct Abierto {
    pub path: PathBuf,
    pub nombre: String,
    pres: Arc<Presentation>,
    /// Lo que el lector no pudo traer del archivo (para avisarlo una vez).
    pub avisos: Vec<String>,
}

impl Abierto {
    pub fn diapositivas(&self) -> usize {
        self.pres.slides.len()
    }

    pub fn titulo(&self, i: usize) -> String {
        self.pres.slides.get(i).map(|s| s.title()).unwrap_or_default()
    }

    pub fn notas(&self, i: usize) -> String {
        self.pres.slides.get(i).map(|s| s.notes_text()).unwrap_or_default()
    }

    pub fn oculta(&self, i: usize) -> bool {
        self.pres.slides.get(i).is_some_and(|s| s.hidden)
    }

    /// Ancho y alto de las diapositivas, en puntos de imprenta.
    pub fn tamano(&self) -> (f32, f32) {
        (self.pres.slide_size.width.max(1.0) as f32, self.pres.slide_size.height.max(1.0) as f32)
    }
}

/// La presentación en marcha: en qué diapositiva y en qué paso va.
pub struct EnMarcha {
    pub show: ShowState,
    /// La imagen de lo que se está mostrando: (diapositiva, paso, ancho en píxeles).
    imagen: Option<((usize, usize, u32), Imagen)>,
}

pub struct DeckState {
    pub docs_dir: PathBuf,
    tipografias_dir: PathBuf,
    pub biblioteca: Vec<Entrada>,
    mirada: bool,
    de_biblioteca: HashMap<PathBuf, Option<Imagen>>,
    pub doc: Option<Abierto>,
    miniaturas: HashMap<usize, Imagen>,
    grande: Option<((usize, u32), Imagen)>,
    pub actual: usize,
    mostrar_actual: bool,
    pub con_notas: bool,
    pub presentando: Option<EnMarcha>,
    pub mensaje: Option<(String, bool)>,
    confirmar_borrar: Option<PathBuf>,
    /// La presentación que se está abriendo en su hilo, si hay una.
    abriendo: Option<Apertura<(Presentation, Vec<String>)>>,
}

enum Act {
    Abrir(PathBuf),
    Cerrar,
    Borrar(PathBuf),
    IrA(usize),
    Presentar,
}

/// Las tipografías se le entregan una sola vez al motor (su catálogo es uno para todo el programa).
fn preparar_tipografias(carpeta: &Path) {
    static UNA_VEZ: std::sync::Once = std::sync::Once::new();
    UNA_VEZ.call_once(|| {
        let db = deckcraft_fonts::FontDb::global();
        for bytes in artcraft::tipografias(carpeta) {
            db.add_font(bytes.to_vec());
        }
    });
}

/// Lee una presentación según lo que el archivo es (no según su nombre).
fn leer(path: &Path) -> Result<(Presentation, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
    let (mut pres, avisos) = if deckcraft_format::sniff(&bytes) {
        deckcraft_format::load_checked(&bytes).map_err(|e| e.to_string())?
    } else if deckcraft_pptx::is_encrypted(&bytes) {
        return Err("La presentación tiene contraseña; aquí todavía no se pueden abrir".into());
    } else if deckcraft_pptx::sniff(&bytes) {
        let (p, perdidas, mut avisos) = deckcraft_pptx::import_report(&bytes).map_err(|e| e.to_string())?;
        avisos.extend(perdidas);
        (p, avisos)
    } else if deckcraft_ppt::sniff(&bytes) {
        deckcraft_ppt::import_checked(&bytes).map_err(|e| e.to_string())?
    } else {
        return Err("No es una presentación que DeckCraft sepa leer".into());
    };
    // Lo mismo que hace el motor de DeckCraft tras leer: deja la presentación completa (patrón,
    // diseños, tamaños dentro de lo razonable) aunque el archivo venga a medias.
    deckcraft_format::repair(&mut pres);
    // Las tipografías que la presentación trae dentro.
    let db = deckcraft_fonts::FontDb::global();
    let mut vistas = std::collections::HashSet::new();
    for fuente in &pres.embedded_fonts {
        for id in fuente.faces().into_iter().flatten() {
            if !vistas.insert(id) {
                continue;
            }
            if let Some(sfnt) = pres.media(id).and_then(|item| deckcraft_fonts::embedded_sfnt(&item.data)) {
                db.add_font(sfnt.to_vec());
            }
        }
    }
    Ok((pres, avisos))
}

/// Cuántos hilos usa el dibujante para una diapositiva grande.
fn hilos() -> u16 {
    std::thread::available_parallelism().map(|n| n.get().min(8) as u16).unwrap_or(1)
}

/// Dibuja la diapositiva `i` con `ancho` píxeles de ancho. Con `paso`, tal como se ve en ese
/// momento de la presentación (lo que todavía no «entra» no aparece); sin él, con todo a la vista.
fn dibujar(pres: &Presentation, i: usize, ancho: u32, paso: Option<usize>, hilos: u16) -> Option<deckcraft_render::Image> {
    let escala = f64::from(ancho.max(8)) / pres.slide_size.width.max(1.0);
    let linea = paso.filter(|_| !pres.show.without_animation).map(|k| (ShowState::timeline(pres, i), k)).filter(|(tl, _)| tl.steps() > 0);
    let estado = |id: ShapeId| -> ShapeState {
        let Some((tl, k)) = &linea else { return ShapeState::default() };
        estado_de(tl, id, *k)
    };
    let opts = RenderOpts { scale: escala, threads: hilos, state: if linea.is_some() { Some(&estado) } else { None }, ..Default::default() };
    let img = artcraft::protegido("dibujar una diapositiva", || deckcraft_render::render_slide(pres, i, &opts)).ok()?;
    (img.width > 0 && img.height > 0).then_some(img)
}

/// Cómo se ve una forma cuando ya pasaron `paso` pasos de su diapositiva.
fn estado_de(tl: &Timeline, id: ShapeId, paso: usize) -> ShapeState {
    let a = tl.state(id, None, paso, 0.0);
    ShapeState { paras: tl.paragraph_targets(id).into_iter().map(|p| (p, ParaState::from(tl.state(id, Some(p), paso, 0.0)))).collect(), ..ShapeState::from(a) }
}

fn a_imagen(ctx: &egui::Context, nombre: &str, img: &deckcraft_render::Image) -> Option<Imagen> {
    artcraft::imagen(ctx, nombre, img.width, img.height, &img.pixels)
}

impl DeckState {
    pub fn new(docs_dir: PathBuf, tipografias_dir: PathBuf) -> Self {
        DeckState {
            docs_dir,
            tipografias_dir,
            biblioteca: Vec::new(),
            mirada: false,
            de_biblioteca: HashMap::new(),
            doc: None,
            miniaturas: HashMap::new(),
            grande: None,
            actual: 0,
            mostrar_actual: false,
            con_notas: true,
            presentando: None,
            mensaje: None,
            confirmar_borrar: None,
            abriendo: None,
        }
    }

    /// La carpeta de documentos lista, con una presentación de ejemplo la primera vez.
    pub fn asegurar_ejemplos(&mut self) {
        if std::fs::create_dir_all(&self.docs_dir).is_err() {
            return;
        }
        let marca = artcraft::marca_de_ejemplos(&self.docs_dir, "deckcraft");
        if marca.exists() {
            return;
        }
        let destino = self.docs_dir.join("Bienvenida a DeckCraft.pptx");
        if !destino.exists() {
            // Hecha con el propio DeckCraft; las órdenes que la arman están junto al archivo.
            let _ = std::fs::write(&destino, include_bytes!("ejemplos/bienvenida-deckcraft.pptx"));
        }
        let _ = std::fs::write(&marca, "Presentación de ejemplo creada\n");
    }

    /// La carpeta cambió por fuera (un computador copió o borró archivos por USB).
    pub fn volver_a_mirar(&mut self) {
        self.mirada = false;
    }

    pub fn mirar(&mut self) {
        self.asegurar_ejemplos();
        self.biblioteca = artcraft::listar(&self.docs_dir, TIPOS);
        // Las miniaturas de archivos que cambiaron o ya no están se rehacen.
        self.de_biblioteca.clear();
        self.mirada = true;
    }

    /// Abre una presentación con los lectores de DeckCraft. Espera a que termine; la app, que
    /// tiene una pantalla que atender, usa `empezar_a_abrir`.
    pub fn abrir(&mut self, path: &Path) -> Result<(), String> {
        self.empezar_a_abrir(path);
        let leida = self.abriendo.take().map(Apertura::esperar).unwrap_or_else(|| Err("No se pudo abrir el archivo".into()));
        self.recibir(path, leida)
    }

    /// Empieza a abrir una presentación en un hilo aparte. `atender` la recibe cuando está lista.
    pub fn empezar_a_abrir(&mut self, path: &Path) {
        preparar_tipografias(&self.tipografias_dir);
        self.abriendo = Some(Apertura::empezar(path, "abrir la presentación", leer));
    }

    /// ¿Se está abriendo una presentación?
    pub fn ocupada(&self) -> bool {
        self.abriendo.is_some()
    }

    /// Recibe la presentación que se estaba abriendo, si ya está. Se llama en cada fotograma.
    fn atender(&mut self) {
        let Some(a) = self.abriendo.as_mut() else { return };
        let Some(leida) = a.lista() else { return };
        let path = a.path.clone();
        self.abriendo = None;
        match self.recibir(&path, leida) {
            Ok(()) => {
                // Si el lector dejó algo fuera, se dice una vez, sin detalle técnico.
                let algo = self.doc.as_ref().is_some_and(|d| !d.avisos.is_empty());
                self.mensaje = algo.then(|| ("Algunas partes de esta presentación no se pudieron leer y no se muestran".to_string(), false));
            }
            Err(e) => self.mensaje = Some((format!("No se pudo abrir: {e}"), true)),
        }
    }

    fn recibir(&mut self, path: &Path, leida: Result<(Presentation, Vec<String>), String>) -> Result<(), String> {
        let (pres, avisos) = leida?;
        if pres.slides.is_empty() {
            return Err("La presentación no tiene diapositivas".into());
        }
        let nombre = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Presentación".into());
        self.cerrar();
        self.doc = Some(Abierto { path: path.to_path_buf(), nombre, pres: Arc::new(pres), avisos });
        Ok(())
    }

    pub fn cerrar(&mut self) {
        self.doc = None;
        self.miniaturas.clear();
        self.grande = None;
        self.actual = 0;
        self.mostrar_actual = true;
        self.presentando = None;
    }

    /// Cuántos pasos tiene una diapositiva al presentarla (cosas que entran con cada toque).
    pub fn pasos(&self, i: usize) -> usize {
        self.doc.as_ref().map(|d| ShowState::steps(&d.pres, i)).unwrap_or(0)
    }

    /// Empieza a presentar desde la diapositiva que se está viendo.
    pub fn presentar(&mut self) {
        let Some(d) = &self.doc else { return };
        let partida = artcraft::protegido("empezar la presentación", || {
            let mut show = ShowState::start_at(&d.pres, self.actual);
            terminar_paso(&mut show, &d.pres);
            show
        });
        match partida {
            Ok(show) => self.presentando = Some(EnMarcha { show, imagen: None }),
            Err(e) => self.mensaje = Some((e, true)),
        }
    }

    /// Un paso adelante: lo siguiente de la diapositiva, o la diapositiva siguiente. Después de
    /// la última queda la pantalla de fin, y un paso más termina la presentación.
    pub fn avanzar(&mut self) {
        let (Some(d), Some(m)) = (&self.doc, self.presentando.as_mut()) else { return };
        let accion = artcraft::protegido("avanzar la presentación", || {
            let accion = m.show.next(&d.pres);
            terminar_paso(&mut m.show, &d.pres);
            accion
        });
        // Si el control de la presentación falla, se termina en vez de quedar a medias.
        if !matches!(accion, Ok(a) if a != ShowAction::Exit) {
            self.dejar_de_presentar();
        }
    }

    /// Un paso atrás.
    pub fn retroceder(&mut self) {
        let (Some(d), Some(m)) = (&self.doc, self.presentando.as_mut()) else { return };
        let hecho = artcraft::protegido("retroceder la presentación", || {
            m.show.prev(&d.pres);
            terminar_paso(&mut m.show, &d.pres);
        });
        if hecho.is_err() {
            self.dejar_de_presentar();
        }
    }

    /// Termina la presentación y deja a la vista la diapositiva en que quedó.
    pub fn dejar_de_presentar(&mut self) {
        if let Some(m) = self.presentando.take() {
            let n = self.doc.as_ref().map(|d| d.diapositivas()).unwrap_or(0);
            self.actual = m.show.slide.min(n.saturating_sub(1));
            self.mostrar_actual = true;
        }
    }

    /// Cuántos píxeles de la diapositiva dibujada no son del color del fondo (el de su primera
    /// esquina), y cuántos tiene en total.
    pub fn tinta_de_diapositiva(&self, i: usize, ancho: u32) -> Option<(usize, usize)> {
        self.tinta_del_paso(i, None, ancho)
    }

    /// Lo mismo, con la diapositiva tal como se ve cuando ya pasaron `paso` pasos de la
    /// presentación (sin `paso`: con todo a la vista).
    pub fn tinta_del_paso(&self, i: usize, paso: Option<usize>, ancho: u32) -> Option<(usize, usize)> {
        let img = dibujar(&self.doc.as_ref()?.pres, i, ancho, paso, 0)?;
        let fondo = img.pixels.get(..4)?.to_vec();
        let distintos = img.pixels.chunks_exact(4).filter(|p| p.iter().zip(&fondo).any(|(a, b)| a.abs_diff(*b) > 24)).count();
        Some((distintos, img.pixels.len() / 4))
    }

    /// Marca una diapositiva como oculta (las presentaciones no se editan aquí: es para las pruebas).
    #[cfg(test)]
    pub fn ocultar_para_probar(&mut self, i: usize) {
        if let Some(d) = self.doc.as_mut() {
            let pres = Arc::make_mut(&mut d.pres);
            if let Some(s) = pres.slides.get_mut(i) {
                Arc::make_mut(s).hidden = true;
            }
        }
    }

    /// Primera diapositiva de un archivo, en pequeño, para la biblioteca.
    fn miniatura_de_biblioteca(&self, ctx: &egui::Context, path: &Path) -> Option<Imagen> {
        preparar_tipografias(&self.tipografias_dir);
        let (pres, _) = artcraft::protegido("abrir una presentación para su miniatura", || leer(path)).ok()?.ok()?;
        let img = dibujar(&pres, 0, (168.0 * ctx.pixels_per_point()) as u32, None, 0)?;
        a_imagen(ctx, "deck_biblioteca", &img)
    }
}

/// Aquí los pasos no se animan: lo que entra, aparece de una vez.
fn terminar_paso(show: &mut ShowState, pres: &Presentation) {
    let mut vueltas = 0;
    while show.playing && vueltas < 64 {
        show.step_done(pres);
        vueltas += 1;
    }
}

impl OsApp {
    pub fn app_deck(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let ctx = ui.ctx().clone();
        let st = &mut self.deck;
        if !st.mirada {
            st.mirar();
        }
        st.atender();
        let mut acts: Vec<Act> = Vec::new();

        let barra = Rect::from_min_size(content.min, vec2(content.width(), BARRA));
        ui.painter().rect_filled(barra, 0.0, pal.panel);
        ui.painter().line_segment([barra.left_bottom(), barra.right_bottom()], Stroke::new(1.0, pal.line));
        let w = artcraft::ancho_de_boton(ui, "Biblioteca");
        let r = Rect::from_min_size(pos2(barra.left() + 10.0, barra.top() + 8.0), vec2(w, BARRA - 16.0));
        if artcraft::boton(ui, r, "deck_biblioteca", "Biblioteca", true, st.doc.is_none(), pal) && st.doc.is_some() {
            acts.push(Act::Cerrar);
        }
        if let Some(d) = &st.doc {
            let n = d.diapositivas();
            let mut der = Derecha::new(barra, barra.top());
            if der.boton(ui, "deck_presentar", "Presentar", true, true, pal) {
                acts.push(Act::Presentar);
            }
            if der.boton(ui, "deck_notas", "Notas", true, st.con_notas, pal) {
                st.con_notas = !st.con_notas;
            }
            let cual = format!("diapositiva {} de {n}", st.actual + 1);
            let x = r.right() + 18.0;
            let lugar = der.borde() - 12.0 - x;
            let fuente = FontId::proportional(15.0);
            let g = ui.painter().layout_no_wrap(format!("{}   ·   {cual}", d.nombre), fuente.clone(), pal.sub);
            let g = if g.size().x <= lugar { g } else { ui.painter().layout_no_wrap(cual, fuente, pal.sub) };
            if g.size().x <= lugar {
                ui.painter().galley(pos2(x, barra.center().y - g.size().y / 2.0), g, pal.sub);
            }
        }

        let body = Rect::from_min_max(pos2(content.left(), barra.bottom()), content.max);
        if self.deck.doc.is_none() {
            let st = &mut self.deck;
            let como = Biblioteca {
                id: "deck",
                titulo: "Mis presentaciones",
                detalle: format!("{} presentaciones · motor DeckCraft {VERSION}", st.biblioteca.len()),
                propio: None,
                vacia: "No hay presentaciones. Copia las tuyas a Documentos por USB.",
                color: NARANJA,
                proporcion: 0.5625,
            };
            // Los archivos muy grandes se quedan sin miniatura.
            for e in st.biblioteca.iter().filter(|e| e.bytes > TOPE_MINIATURA) {
                st.de_biblioteca.entry(e.path.clone()).or_insert(None);
            }
            let mut falta = None;
            match artcraft::biblioteca(ui, body, pal, &como, &st.biblioteca, Some(&st.de_biblioteca), &mut st.confirmar_borrar, &mut falta) {
                Some(Pedido::Abrir(p)) => acts.push(Act::Abrir(p)),
                Some(Pedido::Borrar(p)) => acts.push(Act::Borrar(p)),
                Some(Pedido::Actualizar) => st.mirada = false,
                Some(Pedido::Propio) | None => {}
            }
            // Una miniatura por fotograma, para no trabar la pantalla.
            if let Some(path) = falta {
                let mini = st.miniatura_de_biblioteca(&ctx, &path);
                st.de_biblioteca.insert(path, mini);
                ctx.request_repaint();
            }
        } else {
            self.deck_visor(ui, body, pal, &mut acts);
        }
        if let Some(a) = &self.deck.abriendo {
            artcraft::abriendo(ui, content, pal, "deck", &a.path);
        }
        artcraft::aviso(ui, content, &mut self.deck.mensaje, "deck");

        for a in acts {
            let st = &mut self.deck;
            match a {
                Act::Abrir(p) => st.empezar_a_abrir(&p),
                Act::Cerrar => st.cerrar(),
                Act::Borrar(p) => {
                    st.mirada = false;
                    st.mensaje = Some(match std::fs::remove_file(&p) {
                        Ok(()) => ("Presentación borrada".into(), false),
                        Err(e) => (e.to_string(), true),
                    });
                }
                Act::IrA(i) => {
                    st.actual = i;
                    st.mostrar_actual = true;
                }
                Act::Presentar => st.presentar(),
            }
        }

        if self.deck.presentando.is_some() {
            self.deck_presentacion(&ctx);
        }
    }

    /// La presentación abierta: miniaturas a la izquierda, la diapositiva elegida y sus notas.
    fn deck_visor(&mut self, ui: &mut Ui, body: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let oscuro = self.settings.dark;
        let st = &mut self.deck;
        let Some(d) = st.doc.as_ref() else { return };
        let pres = d.pres.clone();
        let n = d.diapositivas();
        let (sw, sh) = d.tamano();
        let p = ui.painter().clone();
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

        // Columna de miniaturas (en pantallas angostas, más delgada).
        let lado_w = if body.width() >= 760.0 { LADO_W } else { 132.0 };
        let mini_w = lado_w - (LADO_W - MINI_W);
        let lado = Rect::from_min_size(body.min, vec2(lado_w, body.height()));
        p.rect_filled(lado, 0.0, pal.panel);
        p.line_segment([lado.right_top(), lado.right_bottom()], Stroke::new(1.0, pal.line));
        let mut cupo = 1usize;
        let mostrar = std::mem::take(&mut st.mostrar_actual);
        ui.scope_builder(UiBuilder::new().max_rect(lado.shrink2(vec2(0.0, 6.0))).id_salt("deck_lado"), |ui| {
            egui::ScrollArea::vertical().id_salt("deck_minis").auto_shrink([false, false]).show(ui, |ui| {
                for i in 0..n {
                    let h = mini_w * sh / sw;
                    let (celda, _) = ui.allocate_exact_size(vec2(lado_w - 14.0, h + 16.0), Sense::hover());
                    if mostrar && i == st.actual {
                        ui.scroll_to_rect(celda, None);
                    }
                    if !ui.is_rect_visible(celda) {
                        continue;
                    }
                    let r = Rect::from_min_size(pos2(celda.right() - mini_w, celda.top() + 8.0), vec2(mini_w, h));
                    let titulo = d.titulo(i);
                    let nombre = if titulo.is_empty() { format!("Diapositiva {}", i + 1) } else { format!("Diapositiva {}: {titulo}", i + 1) };
                    let resp = labeled(ui, celda, Id::unique(("deck_mini", i)), Sense::click(), nombre);
                    ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                    if !st.miniaturas.contains_key(&i) && cupo > 0 {
                        cupo -= 1;
                        if let Some(img) = dibujar(&pres, i, (mini_w * ppp) as u32, None, 0).and_then(|img| a_imagen(&ctx, "deck_mini", &img)) {
                            st.miniaturas.insert(i, img);
                        }
                    }
                    if let Some(t) = st.miniaturas.get(&i) {
                        let tinte = if d.oculta(i) { Color32::from_white_alpha(110) } else { Color32::WHITE };
                        ui.painter().image(t.tex.id(), r, uv, tinte);
                    }
                    let borde = if st.actual == i { Stroke::new(3.0, pal.accent) } else { Stroke::new(1.0, pal.line) };
                    ui.painter().rect_stroke(r, 2.0, borde, StrokeKind::Outside);
                    ui.painter().text(pos2(celda.left() + 2.0, r.top() + 2.0), Align2::LEFT_TOP, format!("{}", i + 1), FontId::proportional(12.5), if st.actual == i { pal.accent } else { pal.sub });
                    if resp.clicked() {
                        acts.push(Act::IrA(i));
                    }
                }
            });
        });
        if cupo == 0 {
            ctx.request_repaint();
        }

        // La diapositiva elegida, lo más grande que quepa, y debajo sus notas.
        let resto = Rect::from_min_max(pos2(lado.right(), body.top()), body.max);
        p.rect_filled(resto, 0.0, Color32::from_gray(if oscuro { 50 } else { 200 }));
        let notas = d.notas(st.actual);
        let alto_notas = if st.con_notas && !notas.trim().is_empty() { (resto.height() * 0.24).clamp(70.0, 190.0) } else { 0.0 };
        let zona = Rect::from_min_max(resto.min, pos2(resto.right(), resto.bottom() - alto_notas)).shrink(18.0);
        let k = (zona.width() / sw).min(zona.height() / sh).max(0.05);
        let r = Rect::from_center_size(zona.center(), vec2(sw * k, sh * k));
        p.rect_filled(r.translate(vec2(0.0, 3.0)), 2.0, Color32::from_black_alpha(70));
        p.rect_filled(r, 0.0, Color32::WHITE);
        // El ancho en píxeles se redondea a decenas para no redibujar por un cambio mínimo.
        let ancho = (((r.width() * ppp) / 10.0).round() * 10.0).max(40.0) as u32;
        let clave = (st.actual, ancho);
        if st.grande.as_ref().map(|(c, _)| *c) != Some(clave) {
            if let Some(img) = dibujar(&pres, st.actual, ancho, None, hilos()).and_then(|img| a_imagen(&ctx, "deck_grande", &img)) {
                st.grande = Some((clave, img));
            }
        }
        if let Some((_, img)) = &st.grande {
            p.image(img.tex.id(), r, uv, Color32::WHITE);
        }
        if d.oculta(st.actual) {
            p.text(r.left_top() + vec2(10.0, 10.0), Align2::LEFT_TOP, "Oculta: no sale al presentar", FontId::proportional(13.0), Color32::from_rgb(170, 50, 45));
        }

        // Anterior y siguiente.
        for (paso, rotulo) in [(-1i32, "Diapositiva anterior"), (1, "Diapositiva siguiente")] {
            let c = pos2(if paso < 0 { zona.left() + 18.0 } else { zona.right() - 18.0 }, zona.center().y);
            let rr = Rect::from_center_size(c, vec2(48.0, 48.0));
            let destino = st.actual as i32 + paso;
            let activo = destino >= 0 && (destino as usize) < n;
            let resp = labeled(ui, rr, Id::unique(("deck_paso", paso)), Sense::click(), rotulo);
            let pnt = ui.painter();
            pnt.circle_filled(c, 24.0, Color32::from_black_alpha(if resp.hovered() && activo { 170 } else { 110 }));
            let col = if activo { Color32::WHITE } else { Color32::from_white_alpha(70) };
            let s = paso as f32;
            pnt.line_segment([c + vec2(-4.0 * s, -8.0), c + vec2(4.0 * s, 0.0)], Stroke::new(2.6, col));
            pnt.line_segment([c + vec2(4.0 * s, 0.0), c + vec2(-4.0 * s, 8.0)], Stroke::new(2.6, col));
            if resp.clicked() && activo {
                acts.push(Act::IrA(destino as usize));
            }
        }

        if alto_notas > 0.0 {
            let caja = Rect::from_min_max(pos2(resto.left(), resto.bottom() - alto_notas), resto.max);
            p.rect_filled(caja, 0.0, pal.panel);
            p.line_segment([caja.left_top(), caja.right_top()], Stroke::new(1.0, pal.line));
            ui.scope_builder(UiBuilder::new().max_rect(caja.shrink2(vec2(18.0, 10.0))).id_salt("deck_notas"), |ui| {
                egui::ScrollArea::vertical().id_salt(("deck_notas_sa", st.actual)).auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(RichText::new("Notas").size(12.5).color(pal.accent));
                    ui.label(RichText::new(notas.trim()).size(15.0).color(pal.text));
                });
            });
        }
    }

    /// La presentación a pantalla completa, por encima de todo lo demás del sistema.
    fn deck_presentacion(&mut self, ctx: &egui::Context) {
        let todo = ctx.content_rect();
        let ppp = ctx.pixels_per_point();
        let mut pedido: Option<i32> = None;
        let st = &mut self.deck;
        let (Some(d), Some(m)) = (st.doc.as_ref(), st.presentando.as_mut()) else { return };
        let pres = d.pres.clone();
        let (sw, sh) = d.tamano();
        let fin = m.show.ended;
        let k = (todo.width() / sw).min(todo.height() / sh);
        let r = Rect::from_center_size(todo.center(), vec2(sw * k, sh * k));
        if !fin {
            let ancho = ((r.width() * ppp).round() as u32).max(40);
            let clave = (m.show.slide, m.show.step, ancho);
            if m.imagen.as_ref().map(|(c, _)| *c) != Some(clave) {
                if let Some(img) = dibujar(&pres, m.show.slide, ancho, Some(m.show.step), hilos()).and_then(|img| a_imagen(ctx, "deck_presentando", &img)) {
                    m.imagen = Some((clave, img));
                }
            }
        }
        egui::Area::new(Id::unique("deck_presentacion")).order(Order::Foreground).fixed_pos(todo.min).show(ctx, |ui| {
            // Toda la pantalla es de la presentación: nada de atrás recibe los toques.
            let fondo = labeled(ui, todo, Id::unique("deck_presentacion_fondo"), Sense::click(), "Presentación");
            let p = ui.painter();
            p.rect_filled(todo, 0.0, Color32::BLACK);
            if fin {
                p.text(todo.center(), Align2::CENTER_CENTER, "Fin de la presentación. Toca para salir.", FontId::proportional(20.0), Color32::from_gray(200));
            } else if let Some((_, img)) = &m.imagen {
                p.image(img.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            // Las zonas de tocar: el tercio izquierdo vuelve, el resto avanza.
            let izq = Rect::from_min_max(todo.min, pos2(todo.left() + todo.width() * 0.3, todo.bottom()));
            let der = Rect::from_min_max(pos2(izq.right(), todo.top()), todo.max);
            let salir = Rect::from_min_size(pos2(todo.right() - 64.0, todo.top() + 8.0), vec2(56.0, 56.0));
            let atras = labeled(ui, izq, Id::unique("deck_atras"), Sense::click(), "Paso anterior");
            let adelante = labeled(ui, der, Id::unique("deck_adelante"), Sense::click(), "Paso siguiente");
            let equis = labeled(ui, salir, Id::unique("deck_salir"), Sense::click(), "Terminar la presentación");
            let c = salir.center();
            ui.painter().circle_filled(c, 20.0, Color32::from_black_alpha(if equis.hovered() { 170 } else { 90 }));
            let trazo = Stroke::new(2.4, Color32::from_white_alpha(200));
            ui.painter().line_segment([c + vec2(-7.0, -7.0), c + vec2(7.0, 7.0)], trazo);
            ui.painter().line_segment([c + vec2(-7.0, 7.0), c + vec2(7.0, -7.0)], trazo);
            let _ = fondo;
            if equis.clicked() {
                pedido = Some(0);
            } else if atras.clicked() {
                pedido = Some(-1);
            } else if adelante.clicked() {
                pedido = Some(1);
            }
            // Con un teclado: flechas, espacio y Escape.
            ui.input(|i| {
                if i.key_pressed(egui::Key::Escape) {
                    pedido = Some(0);
                } else if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::PageUp) {
                    pedido = Some(-1);
                } else if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::PageDown) || i.key_pressed(egui::Key::Space) {
                    pedido = Some(1);
                }
            });
        });
        match pedido {
            Some(0) => st.dejar_de_presentar(),
            Some(-1) => st.retroceder(),
            Some(_) => st.avanzar(),
            None => {}
        }
        if pedido.is_some() {
            ctx.request_repaint();
        }
    }

    /// Botón «Atrás» del sistema dentro de DeckCraft. `false` si no queda nada que cerrar.
    pub fn deck_back(&mut self) -> bool {
        let st = &mut self.deck;
        if st.abriendo.take().is_some() {
            // Se deja de esperar la presentación que se estaba abriendo.
        } else if st.presentando.is_some() {
            st.dejar_de_presentar();
        } else if st.doc.is_some() {
            st.cerrar();
        } else {
            return false;
        }
        true
    }

    /// Abre en DeckCraft una presentación elegida en otra app (Archivos).
    pub fn deck_abrir(&mut self, path: &Path) -> Result<(), String> {
        self.deck.empezar_a_abrir(path);
        Ok(())
    }
}
