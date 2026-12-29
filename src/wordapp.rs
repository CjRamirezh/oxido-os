//! WordCraft instalado como app de Óxido OS: lector de documentos de texto.
//!
//! La interfaz está hecha para la tablet, pero el trabajo lo hacen las piezas reales de
//! WordCraft: sus lectores de formatos (docx, doc, odt, rtf, Markdown, HTML…), su paginador
//! (`wordcraft-layout`) y su dibujante de páginas (`wordcraft-render`). Es un lector: el
//! documento se ve como se imprimiría, pero no se edita aquí.

use crate::artcraft::{self, Apertura, Biblioteca, Derecha, Entrada, Imagen, Pedido, BARRA};
use crate::{labeled, OsApp, Palette};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use wordcraft_doc::{Document, StoryRef};
use wordcraft_layout::{DocLayout, LayoutCache, LayoutOptions};
use wordcraft_render::RenderOptions;

/// Los tipos de archivo que WordCraft abre.
pub const TIPOS: &[&str] = &["docx", "docm", "dotx", "doc", "dot", "odt", "ott", "fodt", "rtf", "md", "markdown", "html", "htm", "txt"];
/// La versión de WordCraft con que está probada esta app (sus piezas no la dicen ellas mismas).
pub const VERSION: &str = "0.21.0";

const MINI_W: f32 = 112.0;
const LADO_W: f32 = 150.0;
const PANEL_W: f32 = 290.0;
const AZUL: Color32 = Color32::from_rgb(36, 96, 200);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Ninguno,
    Esquema,
    Buscar,
}

/// Un título del documento: su nivel (1 es el más alto), su texto y la página donde está.
pub struct Titulo {
    pub nivel: u8,
    pub texto: String,
    pub pagina: usize,
}

pub struct Hallazgo {
    pub pagina: usize,
    pub trozo: String,
}

pub struct Abierto {
    pub path: PathBuf,
    pub nombre: String,
    doc: Document,
    paginado: DocLayout,
    pub esquema: Vec<Titulo>,
    /// El texto de cada página, leído la primera vez que se busca.
    textos: Option<Vec<String>>,
}

impl Abierto {
    pub fn paginas(&self) -> usize {
        self.paginado.pages.len()
    }

    /// El tamaño de una página, en puntos de imprenta.
    pub fn tamano(&self, i: usize) -> Option<(f32, f32)> {
        self.paginado.pages.get(i).map(|p| (p.w.max(1.0), p.h.max(1.0)))
    }

    /// El texto de una página, renglón por renglón.
    pub fn texto_de_pagina(&self, i: usize) -> String {
        let Some(pagina) = self.paginado.pages.get(i) else { return String::new() };
        let mut t = String::new();
        for h in wordcraft_layout::hit::page_lines(pagina, StoryRef::Body) {
            let (Some(p), Some(l)) = (self.doc.para(h.story, h.path), h.para.lines.get(h.li)) else { continue };
            t.push_str(p.text.get(l.start..l.stop).unwrap_or(""));
            t.push('\n');
        }
        t
    }
}

pub struct WordState {
    pub docs_dir: PathBuf,
    tipografias_dir: PathBuf,
    pub biblioteca: Vec<Entrada>,
    mirada: bool,
    pub doc: Option<Abierto>,
    miniaturas: HashMap<usize, Imagen>,
    paginas: HashMap<usize, (f32, Imagen)>,
    pub zoom: f32,
    pub pagina: usize,
    ir_a: Option<usize>,
    pub panel: Panel,
    pub consulta: String,
    pub hallazgos: Vec<Hallazgo>,
    pub buscado: Option<String>,
    pub mensaje: Option<(String, bool)>,
    confirmar_borrar: Option<PathBuf>,
    /// El documento que se está abriendo en su hilo, si hay uno.
    abriendo: Option<Apertura<Leido>>,
}

/// Un documento leído y paginado, con sus títulos.
type Leido = (Document, DocLayout, Vec<Titulo>);

enum Act {
    Abrir(PathBuf),
    Cerrar,
    Borrar(PathBuf),
    Buscar,
    IrA(usize),
}

/// Las tipografías se le entregan una sola vez al motor (su catálogo es uno para todo el programa).
fn preparar_tipografias(carpeta: &Path) {
    static UNA_VEZ: std::sync::Once = std::sync::Once::new();
    UNA_VEZ.call_once(|| {
        let db = wordcraft_fonts::FontDb::global();
        for (i, bytes) in artcraft::tipografias(carpeta).into_iter().enumerate() {
            // Una que el motor ya trae, o un archivo que no es una tipografía, se salta sin más.
            let _ = db.install_font(&format!("oxido-{i}.ttf"), &bytes);
        }
    });
}

/// Lee un documento según su tipo. Los lectores son los de WordCraft.
fn leer(path: &Path) -> Result<Document, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut doc = match ext.as_str() {
        "docx" | "docm" | "dotx" | "dotm" => {
            if wordcraft_docx::is_encrypted(&bytes) {
                return Err("El documento tiene contraseña; aquí todavía no se pueden abrir".into());
            }
            wordcraft_docx::read(&bytes).map_err(|e| e.to_string())?
        }
        "doc" | "dot" => wordcraft_docbin::read(&bytes).map_err(|e| e.to_string())?,
        otra => match wordcraft_formats::import(otra, &bytes) {
            Some(r) => r?,
            None => return Err(format!("WordCraft no abre archivos .{otra}")),
        },
    };
    doc.ensure_nonempty();
    // Las tipografías que el documento trae dentro.
    let propias: Vec<(Vec<u8>, String)> = wordcraft_docx::embedded_fonts(&doc)
        .into_iter()
        .filter_map(|f| wordcraft_fonts::decode_font_file(&f.data).ok().map(|d| (d, f.name)))
        .collect();
    if !propias.is_empty() {
        wordcraft_fonts::FontDb::global().add_document_fonts(propias);
    }
    Ok(doc)
}

fn esquema_de(doc: &Document, paginado: &DocLayout) -> Vec<Titulo> {
    let mut titulos = Vec::new();
    for (i, nivel) in wordcraft_layout::outline::levels(doc).into_iter().enumerate() {
        if nivel >= wordcraft_layout::outline::BODY {
            continue;
        }
        let Some(p) = doc.body.get(i).and_then(|b| b.as_para()) else { continue };
        let texto = p.plain_text().trim().to_string();
        if texto.is_empty() {
            continue;
        }
        let pagina = paginado.page_of(&wordcraft_doc::Pos::body(i, 0)).unwrap_or(0);
        titulos.push(Titulo { nivel, texto, pagina });
    }
    titulos
}

impl WordState {
    pub fn new(docs_dir: PathBuf, tipografias_dir: PathBuf) -> Self {
        WordState {
            docs_dir,
            tipografias_dir,
            biblioteca: Vec::new(),
            mirada: false,
            doc: None,
            miniaturas: HashMap::new(),
            paginas: HashMap::new(),
            zoom: 1.0,
            pagina: 0,
            ir_a: None,
            panel: Panel::Ninguno,
            consulta: String::new(),
            hallazgos: Vec::new(),
            buscado: None,
            mensaje: None,
            confirmar_borrar: None,
            abriendo: None,
        }
    }

    /// La carpeta de documentos lista, con un documento de ejemplo la primera vez.
    pub fn asegurar_ejemplos(&mut self) {
        if std::fs::create_dir_all(&self.docs_dir).is_err() {
            return;
        }
        let marca = artcraft::marca_de_ejemplos(&self.docs_dir, "wordcraft");
        if marca.exists() {
            return;
        }
        let destino = self.docs_dir.join("Bienvenida a WordCraft.docx");
        if !destino.exists() {
            // El documento de ejemplo se escribe en Markdown y lo convierte a docx el propio WordCraft.
            let hecho = match wordcraft_formats::import("md", EJEMPLO.as_bytes()) {
                Some(Ok(doc)) => wordcraft_docx::write(&doc).map_err(|e| e.to_string()).and_then(|b| std::fs::write(&destino, b).map_err(|e| e.to_string())),
                Some(Err(e)) => Err(e),
                None => Err("sin lector de Markdown".into()),
            };
            if let Err(e) = hecho {
                crate::plataforma::registrar(&format!("wordcraft: no se pudo crear el documento de ejemplo: {e}"));
            }
        }
        let _ = std::fs::write(&marca, "Documento de ejemplo creado\n");
    }

    /// La carpeta cambió por fuera (un computador copió o borró archivos por USB).
    pub fn volver_a_mirar(&mut self) {
        self.mirada = false;
    }

    pub fn mirar(&mut self) {
        self.asegurar_ejemplos();
        self.biblioteca = artcraft::listar(&self.docs_dir, TIPOS);
        self.mirada = true;
    }

    /// Abre un documento: lo lee y lo pagina entero con las piezas de WordCraft. Espera a que
    /// termine; la app, que tiene una pantalla que atender, usa `empezar_a_abrir`.
    pub fn abrir(&mut self, path: &Path) -> Result<(), String> {
        self.empezar_a_abrir(path);
        let leido = self.abriendo.take().map(Apertura::esperar).unwrap_or_else(|| Err("No se pudo abrir el archivo".into()));
        self.recibir(path, leido)
    }

    /// Empieza a abrir un documento en un hilo aparte. `atender` lo recibe cuando está listo.
    pub fn empezar_a_abrir(&mut self, path: &Path) {
        preparar_tipografias(&self.tipografias_dir);
        self.abriendo = Some(Apertura::empezar(path, "abrir el documento", |path| {
            let doc = leer(path)?;
            let paginado = wordcraft_layout::layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
            let esquema = esquema_de(&doc, &paginado);
            Ok((doc, paginado, esquema))
        }));
    }

    /// ¿Se está abriendo un documento?
    pub fn ocupada(&self) -> bool {
        self.abriendo.is_some()
    }

    /// Recibe el documento que se estaba abriendo, si ya está. Se llama en cada fotograma.
    fn atender(&mut self) {
        let Some(a) = self.abriendo.as_mut() else { return };
        let Some(leido) = a.lista() else { return };
        let path = a.path.clone();
        self.abriendo = None;
        match self.recibir(&path, leido) {
            Ok(()) => self.mensaje = None,
            Err(e) => self.mensaje = Some((format!("No se pudo abrir: {e}"), true)),
        }
    }

    fn recibir(&mut self, path: &Path, leido: Result<Leido, String>) -> Result<(), String> {
        let (doc, paginado, esquema) = leido?;
        if paginado.pages.is_empty() {
            return Err("El documento no tiene páginas".into());
        }
        let nombre = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Documento".into());
        self.cerrar();
        self.doc = Some(Abierto { path: path.to_path_buf(), nombre, doc, paginado, esquema, textos: None });
        self.ir_a = Some(0);
        Ok(())
    }

    pub fn cerrar(&mut self) {
        self.doc = None;
        self.miniaturas.clear();
        self.paginas.clear();
        self.pagina = 0;
        self.zoom = 1.0;
        self.panel = Panel::Ninguno;
        self.consulta.clear();
        self.hallazgos.clear();
        self.buscado = None;
    }

    /// Busca `consulta` en el texto de todas las páginas, sin distinguir mayúsculas.
    pub fn buscar(&mut self) {
        self.hallazgos.clear();
        let q = self.consulta.trim().to_lowercase();
        let Some(d) = self.doc.as_mut() else { return };
        if q.is_empty() {
            self.buscado = None;
            return;
        }
        if d.textos.is_none() {
            d.textos = Some(artcraft::protegido("leer el texto del documento", || (0..d.paginas()).map(|i| d.texto_de_pagina(i)).collect()).unwrap_or_default());
        }
        for (pagina, texto) in d.textos.iter().flatten().enumerate() {
            let plano: String = texto.split_whitespace().collect::<Vec<_>>().join(" ");
            let minus = plano.to_lowercase();
            let mut desde = 0;
            while let Some(k) = minus[desde..].find(&q) {
                let en = desde + k;
                // El trozo que se muestra: unas letras antes y después (en límites de letra).
                let mut a = en.saturating_sub(30);
                while !minus.is_char_boundary(a) {
                    a -= 1;
                }
                let mut b = (en + q.len() + 40).min(minus.len());
                while !minus.is_char_boundary(b) {
                    b += 1;
                }
                // `plano` y `minus` casi siempre miden lo mismo; si no, se muestra el de minúsculas.
                let trozo = plano.get(a..b).unwrap_or(&minus[a..b]).to_string();
                self.hallazgos.push(Hallazgo { pagina, trozo });
                desde = en + q.len();
                if self.hallazgos.len() >= 200 {
                    break;
                }
            }
        }
        self.buscado = Some(self.consulta.trim().to_string());
    }

    /// La página `i` dibujada por WordCraft, con `escala` píxeles por punto de imprenta.
    fn pixeles(&self, i: usize, escala: f32) -> Option<wordcraft_render::Rendered> {
        let d = self.doc.as_ref()?;
        let pagina = d.paginado.pages.get(i)?;
        let mut ro = RenderOptions::default();
        // Encabezados y pies con su color de verdad (atenuados es para cuando se edita el cuerpo).
        ro.display.dim_header = false;
        artcraft::protegido("dibujar una página", || wordcraft_render::render_page(&d.doc, pagina, escala, &ro)).ok()
    }

    fn dibujar(&self, ctx: &egui::Context, i: usize, escala: f32, nombre: &str) -> Option<Imagen> {
        let img = self.pixeles(i, escala)?;
        artcraft::imagen(ctx, nombre, img.width, img.height, &img.pixels)
    }

    /// Cuántos píxeles de la página dibujada son oscuros (letras), y cuántos tiene en total.
    pub fn tinta_de_pagina(&self, i: usize, escala: f32) -> Option<(usize, usize)> {
        let img = self.pixeles(i, escala)?;
        let oscuros = img.pixels.chunks_exact(4).filter(|p| p[3] > 200 && (p[0] as u32 + p[1] as u32 + p[2] as u32) < 384).count();
        Some((oscuros, img.pixels.len() / 4))
    }
}

const EJEMPLO: &str = "# Bienvenida a WordCraft\n\nEste documento lo escribió la propia tablet la primera vez que abriste la app. Lo que ves es una página de verdad: WordCraft leyó el archivo, lo repartió en páginas y dibujó cada una, igual que lo haría con un documento tuyo.\n\n## Qué documentos abre\n\n- Documentos de Word: **docx** y **doc**.\n- Documentos de LibreOffice: **odt**.\n- Texto con formato **rtf**, páginas **html** y archivos **Markdown** o de texto simple.\n\nPara traer los tuyos, conecta la tablet a un computador con el cable USB y cópialos a la carpeta *Documentos*. Aparecen aquí solos.\n\n## Cómo se usa\n\n1. Toca un documento de la biblioteca para abrirlo.\n2. Desliza con el dedo para pasar las páginas, o toca una miniatura de la izquierda.\n3. Separa dos dedos para acercar; o usa los botones **+** y **–** de arriba.\n4. Con **Esquema** saltas de un título a otro, y con **Buscar** encuentras una palabra en todo el documento.\n\n## Lo que todavía no hace\n\nPor ahora WordCraft en Óxido OS es un lector: muestra los documentos pero no los cambia. Para escribir notas rápidas está la app *Notas*.\n\n> Óxido OS y WordCraft están hechos en Rust, y este programa no necesita Internet para nada de lo anterior.\n";

impl OsApp {
    pub fn app_word(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let st = &mut self.word;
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
        if artcraft::boton(ui, r, "word_biblioteca", "Biblioteca", true, st.doc.is_none(), pal) && st.doc.is_some() {
            acts.push(Act::Cerrar);
        }
        if let Some(d) = &st.doc {
            let n = d.paginas();
            let mut der = Derecha::new(barra, barra.top());
            for (panel, rotulo) in [(Panel::Buscar, "Buscar"), (Panel::Esquema, "Esquema")] {
                if der.boton(ui, rotulo, rotulo, true, st.panel == panel, pal) {
                    st.panel = if st.panel == panel { Panel::Ninguno } else { panel };
                }
            }
            if der.boton(ui, "word_mas", "+", st.zoom < 4.0, false, pal) {
                st.zoom = (st.zoom * 1.25).min(4.0);
            }
            let pct = der.hueco(56.0);
            let rr = labeled(ui, pct, Id::unique("word_zoom"), Sense::click(), "Ajustar al ancho");
            ui.painter().text(pct.center(), Align2::CENTER_CENTER, format!("{:.0}%", st.zoom * 100.0), FontId::proportional(14.0), pal.text);
            if rr.clicked() {
                st.zoom = 1.0;
            }
            if der.boton(ui, "word_menos", "–", st.zoom > 0.3, false, pal) {
                st.zoom = (st.zoom / 1.25).max(0.3);
            }
            let pag = format!("página {} de {n}", (st.pagina + 1).min(n.max(1)));
            let x = r.right() + 18.0;
            let lugar = der.borde() - 12.0 - x;
            let fuente = FontId::proportional(15.0);
            let g = ui.painter().layout_no_wrap(format!("{}   ·   {pag}", d.nombre), fuente.clone(), pal.sub);
            let g = if g.size().x <= lugar { g } else { ui.painter().layout_no_wrap(pag, fuente, pal.sub) };
            if g.size().x <= lugar {
                ui.painter().galley(pos2(x, barra.center().y - g.size().y / 2.0), g, pal.sub);
            }
        }

        let body = Rect::from_min_max(pos2(content.left(), barra.bottom()), content.max);
        if self.word.doc.is_none() {
            let st = &mut self.word;
            let como = Biblioteca {
                id: "word",
                titulo: "Mis documentos de texto",
                detalle: format!("{} documentos · motor WordCraft {VERSION}", st.biblioteca.len()),
                propio: None,
                vacia: "No hay documentos. Copia los tuyos a Documentos por USB.",
                color: AZUL,
                proporcion: 0.75,
            };
            match artcraft::biblioteca(ui, body, pal, &como, &st.biblioteca, None, &mut st.confirmar_borrar, &mut None) {
                Some(Pedido::Abrir(p)) => acts.push(Act::Abrir(p)),
                Some(Pedido::Borrar(p)) => acts.push(Act::Borrar(p)),
                Some(Pedido::Actualizar) => st.mirada = false,
                Some(Pedido::Propio) | None => {}
            }
        } else {
            self.word_lector(ui, body, pal, &mut acts);
        }
        if let Some(a) = &self.word.abriendo {
            artcraft::abriendo(ui, content, pal, "word", &a.path);
        }
        artcraft::aviso(ui, content, &mut self.word.mensaje, "word");

        for a in acts {
            let st = &mut self.word;
            match a {
                Act::Abrir(p) => st.empezar_a_abrir(&p),
                Act::Cerrar => st.cerrar(),
                Act::Borrar(p) => {
                    st.mirada = false;
                    st.mensaje = Some(match std::fs::remove_file(&p) {
                        Ok(()) => ("Documento borrado".into(), false),
                        Err(e) => (e.to_string(), true),
                    });
                }
                Act::Buscar => st.buscar(),
                Act::IrA(p) => {
                    st.pagina = p;
                    st.ir_a = Some(p);
                }
            }
        }
    }

    fn word_lector(&mut self, ui: &mut Ui, body: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let oscuro = self.settings.dark;
        let st = &mut self.word;
        let Some(d) = st.doc.as_ref() else { return };
        let n = d.paginas();
        let tamanos: Vec<(f32, f32)> = (0..n).map(|i| d.tamano(i).unwrap_or((612.0, 792.0))).collect();
        let p = ui.painter().clone();
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

        // Columna de miniaturas (en pantallas angostas no cabe).
        let con_lado = body.width() >= 700.0;
        let lado = Rect::from_min_size(body.min, vec2(if con_lado { LADO_W } else { 0.0 }, body.height()));
        let mut cupo_minis = 2usize;
        if con_lado {
            p.rect_filled(lado, 0.0, pal.panel);
            p.line_segment([lado.right_top(), lado.right_bottom()], Stroke::new(1.0, pal.line));
            ui.scope_builder(UiBuilder::new().max_rect(lado.shrink2(vec2(0.0, 6.0))).id_salt("word_lado"), |ui| {
                egui::ScrollArea::vertical().id_salt("word_minis").auto_shrink([false, false]).show(ui, |ui| {
                    for (i, (pw, ph)) in tamanos.iter().enumerate() {
                        let w = MINI_W - 12.0;
                        let h = w * ph / pw;
                        let (celda, _) = ui.allocate_exact_size(vec2(LADO_W - 14.0, h + 30.0), Sense::hover());
                        if !ui.is_rect_visible(celda) {
                            continue;
                        }
                        let r = Rect::from_min_size(pos2(celda.center().x - w / 2.0, celda.top() + 6.0), vec2(w, h));
                        let resp = labeled(ui, celda, Id::unique(("word_mini", i)), Sense::click(), format!("Página {}", i + 1));
                        ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                        if !st.miniaturas.contains_key(&i) && cupo_minis > 0 {
                            cupo_minis -= 1;
                            if let Some(img) = st.dibujar(&ctx, i, (w / pw * ppp).max(0.05), "word_mini") {
                                st.miniaturas.insert(i, img);
                            }
                        }
                        if let Some(t) = st.miniaturas.get(&i) {
                            ui.painter().image(t.tex.id(), r, uv, Color32::WHITE);
                        }
                        let borde = if st.pagina == i { Stroke::new(3.0, pal.accent) } else { Stroke::new(1.0, pal.line) };
                        ui.painter().rect_stroke(r, 2.0, borde, StrokeKind::Outside);
                        ui.painter().text(pos2(celda.center().x, r.bottom() + 13.0), Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(13.0), if st.pagina == i { pal.accent } else { pal.sub });
                        if resp.clicked() {
                            acts.push(Act::IrA(i));
                        }
                    }
                });
            });
        }

        let derecha = if st.panel != Panel::Ninguno { PANEL_W.min(body.width() * 0.5) } else { 0.0 };
        let vista = Rect::from_min_max(pos2(lado.right(), body.top()), pos2(body.right() - derecha, body.bottom()));
        p.rect_filled(vista, 0.0, Color32::from_gray(if oscuro { 50 } else { 200 }));

        // Separar dos dedos acerca (Ctrl + rueda en un computador).
        if ui.rect_contains_pointer(vista) {
            let z = ctx.input(|i| i.zoom_delta());
            if (z - 1.0).abs() > 0.001 {
                st.zoom = (st.zoom * z).clamp(0.3, 4.0);
            }
        }

        let hueco = 18.0;
        let base = (vista.width() - 48.0).max(100.0).min(820.0) * st.zoom;
        let mut arribas = Vec::with_capacity(n);
        let mut y = hueco;
        for (pw, ph) in &tamanos {
            arribas.push(y);
            y += base * ph / pw + hueco;
        }
        let alto_total = y;
        let mut sa = egui::ScrollArea::both().id_salt("word_vista").auto_shrink([false, false]);
        if let Some(t) = st.ir_a.take() {
            if let Some(arriba) = arribas.get(t) {
                sa = sa.vertical_scroll_offset((arriba - hueco).max(0.0));
            }
        }
        let mut cupo = 1usize;
        let mut actual = st.pagina;
        ui.scope_builder(UiBuilder::new().max_rect(vista).id_salt("word_ventana"), |ui| {
            sa.show_viewport(ui, |ui, ventana| {
                let ancho = (base + 48.0).max(vista.width());
                ui.set_min_size(vec2(ancho, alto_total));
                let origen = ui.min_rect().min;
                let visible = ventana.translate(origen.to_vec2());
                let medio = visible.center().y;
                for (i, (pw, ph)) in tamanos.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(origen.x + (ancho - base) / 2.0, origen.y + arribas[i]), vec2(base, base * ph / pw));
                    if r.top() <= medio && r.bottom() + hueco >= medio {
                        actual = i;
                    }
                    if !visible.intersects(r) {
                        continue;
                    }
                    let pintor = ui.painter();
                    pintor.rect_filled(r.translate(vec2(0.0, 3.0)), 2.0, Color32::from_black_alpha(70));
                    pintor.rect_filled(r, 0.0, Color32::WHITE);
                    let escala = ((base / pw) * ppp * 20.0).round() / 20.0;
                    let lista = matches!(st.paginas.get(&i), Some((e, _)) if (*e - escala).abs() < 0.01);
                    if !lista && cupo > 0 {
                        cupo -= 1;
                        if let Some(img) = st.dibujar(&ctx, i, escala, "word_pagina") {
                            st.paginas.insert(i, (escala, img));
                        }
                    }
                    if let Some((_, img)) = st.paginas.get(&i) {
                        pintor.image(img.tex.id(), r, uv, Color32::WHITE);
                    } else if let Some(t) = st.miniaturas.get(&i) {
                        pintor.image(t.tex.id(), r, uv, Color32::WHITE);
                    }
                }
                // Las páginas dibujadas que quedaron lejos se sueltan: cada una ocupa varios megas.
                st.paginas.retain(|i, _| i.abs_diff(actual) <= 3);
                if cupo == 0 {
                    ctx.request_repaint();
                }
            });
        });
        st.pagina = actual.min(n.saturating_sub(1));
        if cupo_minis == 0 {
            ctx.request_repaint();
        }

        // Botones flotantes de página anterior y siguiente.
        for (k, rotulo) in [(-1i32, "Página anterior"), (1, "Página siguiente")] {
            let c = pos2(vista.right() - 44.0, vista.bottom() - if k < 0 { 116.0 } else { 56.0 });
            let r = Rect::from_center_size(c, vec2(48.0, 48.0));
            let destino = st.pagina as i32 + k;
            let activo = destino >= 0 && (destino as usize) < n;
            let resp = labeled(ui, r, Id::unique(("word_pag", k)), Sense::click(), rotulo);
            let pnt = ui.painter();
            pnt.circle_filled(c, 24.0, Color32::from_black_alpha(if resp.hovered() && activo { 170 } else { 120 }));
            let col = if activo { Color32::WHITE } else { Color32::from_white_alpha(70) };
            let s = k as f32;
            pnt.line_segment([c + vec2(-8.0, -4.0 * s), c + vec2(0.0, 4.0 * s)], Stroke::new(2.6, col));
            pnt.line_segment([c + vec2(0.0, 4.0 * s), c + vec2(8.0, -4.0 * s)], Stroke::new(2.6, col));
            if resp.clicked() && activo {
                acts.push(Act::IrA(destino as usize));
            }
        }

        if derecha > 0.0 {
            let pr = Rect::from_min_max(pos2(body.right() - derecha, body.top()), body.max);
            self.word_panel(ui, pr, pal, acts);
        }
    }

    fn word_panel(&mut self, ui: &mut Ui, pr: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let p = ui.painter().clone();
        p.rect_filled(pr, 0.0, pal.panel);
        p.line_segment([pr.left_top(), pr.left_bottom()], Stroke::new(1.0, pal.line));
        let st = &mut self.word;
        let panel = st.panel;
        ui.scope_builder(UiBuilder::new().max_rect(pr.shrink(14.0)).id_salt("word_panel"), |ui| {
            let Some(d) = &st.doc else { return };
            match panel {
                Panel::Esquema => {
                    crate::apps::heading(ui, pal, "Esquema");
                    if d.esquema.is_empty() {
                        ui.label(RichText::new("Este documento no tiene títulos.").size(14.0).color(pal.sub));
                    }
                    egui::ScrollArea::vertical().id_salt("word_esquema").auto_shrink([false, false]).show(ui, |ui| {
                        for (k, t) in d.esquema.iter().enumerate() {
                            let sangria = (t.nivel.saturating_sub(1)) as f32 * 14.0;
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                            let resp = labeled(ui, r, Id::unique(("word_titulo", k)), Sense::click(), format!("{}   ·  {}", t.texto, t.pagina + 1));
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 8.0, pal.panel2);
                            }
                            let lugar = Rect::from_min_max(pos2(r.left() + 6.0 + sangria, r.top()), pos2(r.right() - 36.0, r.bottom()));
                            ui.painter().with_clip_rect(lugar).text(lugar.left_center(), Align2::LEFT_CENTER, &t.texto, FontId::proportional(if t.nivel <= 1 { 15.0 } else { 14.0 }), pal.text);
                            ui.painter().text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, format!("{}", t.pagina + 1), FontId::proportional(13.0), pal.sub);
                            if resp.clicked() {
                                acts.push(Act::IrA(t.pagina));
                            }
                        }
                    });
                }
                Panel::Buscar => {
                    crate::apps::heading(ui, pal, "Buscar");
                    let resp = ui.add(egui::TextEdit::singleline(&mut st.consulta).id(Id::unique("word_consulta")).hint_text("Palabra o frase").desired_width(f32::INFINITY));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Texto a buscar"));
                    let mut buscar = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(RichText::new("Buscar en el documento").size(15.0)).clicked() {
                        buscar = true;
                    }
                    if buscar {
                        acts.push(Act::Buscar);
                    }
                    ui.add_space(6.0);
                    if let Some(q) = &st.buscado {
                        let paginas: std::collections::BTreeSet<usize> = st.hallazgos.iter().map(|h| h.pagina).collect();
                        ui.label(
                            RichText::new(if st.hallazgos.is_empty() {
                                format!("Sin resultados para «{q}»")
                            } else {
                                format!("{} resultados en {} páginas", st.hallazgos.len(), paginas.len())
                            })
                            .size(13.5)
                            .color(pal.sub),
                        );
                    }
                    egui::ScrollArea::vertical().id_salt("word_hallazgos").auto_shrink([false, false]).show(ui, |ui| {
                        for (k, h) in st.hallazgos.iter().enumerate() {
                            let g = ui.painter().layout(format!("…{}…", h.trozo), FontId::proportional(13.5), pal.text, ui.available_width() - 12.0);
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 30.0), Sense::hover());
                            let resp = labeled(ui, r, Id::unique(("word_hallazgo", k)), Sense::click(), format!("Resultado {} página {}", k + 1, h.pagina + 1));
                            ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), 8.0, if resp.hovered() { pal.line } else { pal.panel2 });
                            ui.painter().text(r.min + vec2(8.0, 6.0), Align2::LEFT_TOP, format!("Página {}", h.pagina + 1), FontId::proportional(12.0), pal.accent);
                            ui.painter().galley(r.min + vec2(8.0, 22.0), g, pal.text);
                            if resp.clicked() {
                                acts.push(Act::IrA(h.pagina));
                            }
                        }
                    });
                }
                Panel::Ninguno => {}
            }
        });
    }

    /// Botón «Atrás» del sistema dentro de WordCraft. `false` si no queda nada que cerrar.
    pub fn word_back(&mut self) -> bool {
        let st = &mut self.word;
        if st.abriendo.take().is_some() {
            // Se deja de esperar el documento que se estaba abriendo.
            return true;
        }
        if st.doc.is_none() {
            return false;
        }
        if st.panel != Panel::Ninguno {
            st.panel = Panel::Ninguno;
        } else {
            st.cerrar();
        }
        true
    }

    /// Abre en WordCraft un documento elegido en otra app (Archivos).
    pub fn word_abrir(&mut self, path: &Path) -> Result<(), String> {
        self.word.empezar_a_abrir(path);
        Ok(())
    }
}
