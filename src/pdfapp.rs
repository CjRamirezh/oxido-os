//! PDFCraft instalado como app de Óxido OS.
//!
//! La interfaz está hecha para la tablet (dedo, pantalla de 10,1"), pero todo el trabajo con
//! los documentos lo hace el motor real de PDFCraft: `pdfcraft-engine` abre, edita, deshace y
//! guarda; `pdfcraft-render` dibuja las páginas y lee su texto para buscar.

use crate::apps::heading;
use crate::{labeled, OsApp, Palette};
use egui::{
    self, pos2, vec2, Align2, Color32, ColorImage, FontId, Id, Rect, RichText, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, UiBuilder,
};
use pdfcraft_engine::{DocId, Edit, FieldConflicts, Session};
use pdfcraft_render::{PageRenderer, PageText, RenderConfig, RenderRequest, RequestKind};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const TOOLBAR_H: f32 = 52.0;
const THUMB_W: f32 = 112.0;
const SIDE_W: f32 = 150.0;
const PANEL_W: f32 = 280.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PdfView {
    Library,
    Read,
    Organize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SidePanel {
    None,
    Bookmarks,
    Search,
    Info,
}

pub struct Raster {
    pub tex: TextureHandle,
    pub size: [u32; 2],
}

pub struct LibEntry {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub modified: std::time::SystemTime,
}

pub struct OpenDoc {
    pub id: DocId,
    pub path: PathBuf,
    pub name: String,
}

pub struct SearchHit {
    pub page: usize,
    pub snippet: String,
    /// Recuadros del resultado en la página (puntos, y hacia abajo).
    pub rects: Vec<[f32; 4]>,
}

pub struct PdfState {
    pub docs_dir: PathBuf,
    session: Option<Session>,
    pub view: PdfView,
    pub panel: SidePanel,
    pub library: Vec<LibEntry>,
    library_scanned: bool,
    lib_thumbs: HashMap<PathBuf, Option<Raster>>,
    pub doc: Option<OpenDoc>,
    /// Sube con cada cambio del documento: invalida páginas, miniaturas y texto.
    pub rev: u64,
    renderer: Option<(u64, PageRenderer)>,
    thumbs: HashMap<usize, Raster>,
    pages: HashMap<usize, (f32, Raster)>,
    texts: HashMap<usize, Arc<PageText>>,
    pub zoom: f32,
    pub page: usize,
    scroll_to: Option<usize>,
    pub selected: BTreeSet<usize>,
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub searched: Option<String>,
    pub message: Option<(String, bool)>,
    pub confirm_delete: Option<PathBuf>,
    pub confirm_close: bool,
    pub importing: bool,
    host_pdfs: Vec<PathBuf>,
    pub combining: bool,
    pub password_for: Option<PathBuf>,
    pub password: String,
    last_ppp: f32,
}

/// Lo que se pidió en la interfaz durante un fotograma; se aplica al final.
#[derive(Clone, Debug)]
enum Act {
    Open(PathBuf),
    OpenWithPassword(PathBuf),
    Close,
    ForceClose,
    Save,
    Undo,
    Redo,
    Edit(Edit, &'static str),
    Extract,
    Combine(PathBuf),
    Import(PathBuf),
    Delete(PathBuf),
    Search,
    GoTo(usize),
}

impl PdfState {
    pub fn new(docs_dir: PathBuf) -> Self {
        PdfState {
            docs_dir,
            session: None,
            view: PdfView::Library,
            panel: SidePanel::None,
            library: Vec::new(),
            library_scanned: false,
            lib_thumbs: HashMap::new(),
            doc: None,
            rev: 0,
            renderer: None,
            thumbs: HashMap::new(),
            pages: HashMap::new(),
            texts: HashMap::new(),
            zoom: 1.0,
            page: 0,
            scroll_to: None,
            selected: BTreeSet::new(),
            query: String::new(),
            hits: Vec::new(),
            searched: None,
            message: None,
            confirm_delete: None,
            confirm_close: false,
            importing: false,
            host_pdfs: Vec::new(),
            combining: false,
            password_for: None,
            password: String::new(),
            last_ppp: 1.0,
        }
    }

    /// Carpeta de documentos lista, con los PDF de ejemplo la primera vez.
    pub fn ensure_docs(&mut self) {
        if std::fs::create_dir_all(&self.docs_dir).is_err() {
            return;
        }
        let marker = crate::marca_de_ejemplos(&self.docs_dir);
        if !marker.exists() {
            let _ = std::fs::write(self.docs_dir.join("Bienvenida a PDFCraft.pdf"), crate::samples::welcome());
            let _ = std::fs::write(self.docs_dir.join("Ficha técnica SM-T510.pdf"), crate::samples::tablet_sheet());
            let _ = std::fs::write(&marker, "PDF de ejemplo creados\n");
        }
    }

    /// La carpeta cambió por fuera (un computador copió o borró archivos por USB): la próxima
    /// vez que se muestre la biblioteca, se vuelve a leer.
    pub fn volver_a_mirar(&mut self) {
        self.library_scanned = false;
    }

    pub fn scan_library(&mut self) {
        self.ensure_docs();
        let mut list = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.docs_dir) {
            for e in rd.flatten() {
                let path = e.path();
                if path.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("pdf")) != Some(true) {
                    continue;
                }
                let meta = e.metadata().ok();
                list.push(LibEntry {
                    name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                    bytes: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                    modified: meta.and_then(|m| m.modified().ok()).unwrap_or(std::time::UNIX_EPOCH),
                    path,
                });
            }
        }
        list.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
        self.library = list;
        self.library_scanned = true;
    }

    fn session(&mut self) -> &mut Session {
        self.session.get_or_insert_with(Session::new)
    }

    pub fn doc_pages(&self) -> usize {
        let Some(d) = &self.doc else { return 0 };
        self.session.as_ref().and_then(|s| s.get(d.id)).map(|x| x.info.pages.len()).unwrap_or(0)
    }

    pub fn dirty(&self) -> bool {
        let Some(d) = &self.doc else { return false };
        self.session.as_ref().and_then(|s| s.get(d.id)).map(|x| x.dirty).unwrap_or(false)
    }

    /// Tamaño de la página tal como se ve (con su giro), en puntos.
    pub fn page_size(&self, i: usize) -> Option<(f32, f32)> {
        let d = self.doc.as_ref()?;
        let doc = self.session.as_ref()?.get(d.id)?;
        let p = doc.info.pages.get(i)?;
        // El motor ya da el tamaño mostrado (con el giro aplicado).
        Some((p.width.max(1.0), p.height.max(1.0)))
    }

    fn invalidate(&mut self) {
        self.rev += 1;
        self.renderer = None;
        self.thumbs.clear();
        self.pages.clear();
        self.texts.clear();
        self.hits.clear();
        self.searched = None;
    }

    fn renderer(&mut self) -> Option<&mut PageRenderer> {
        let needs = !matches!(&self.renderer, Some((r, _)) if *r == self.rev);
        if needs {
            let d = self.doc.as_ref()?;
            let doc = self.session.as_ref()?.get(d.id)?;
            let config = RenderConfig { password: doc.password.as_deref().map(Arc::from), ..RenderConfig::default() }.on_screen();
            self.renderer = Some((self.rev, PageRenderer::new(doc.display.clone(), config)));
        }
        self.renderer.as_mut().map(|(_, r)| r)
    }

    fn rasterize(&mut self, ctx: &egui::Context, page: usize, scale: f32, name: &str) -> Option<Raster> {
        let r = self.renderer()?;
        // Protegido: una falla interna del motor con una página rara no debe botar el sistema.
        let Ok(out) = crate::plataforma::protegido("dibujar una página de un PDF", || r.render(RenderRequest { page, kind: RequestKind::Pixels, scale, preview: false, ..Default::default() })) else {
            // El dibujante pudo quedar a medias: la próxima vez se arma uno nuevo.
            self.renderer = None;
            return None;
        };
        if out.error.is_some() || out.width == 0 || out.height == 0 {
            return None;
        }
        Some(to_raster(ctx, name, out.width, out.height, &out.rgba))
    }

    pub fn page_text(&mut self, page: usize) -> Option<Arc<PageText>> {
        if let Some(t) = self.texts.get(&page) {
            return Some(t.clone());
        }
        let r = self.renderer()?;
        let Ok(out) = crate::plataforma::protegido("leer el texto de una página de un PDF", || r.render(RenderRequest { page, kind: RequestKind::Text, scale: 1.0, ..Default::default() })) else {
            self.renderer = None;
            return None;
        };
        let t = out.text?;
        self.texts.insert(page, t.clone());
        Some(t)
    }

    /// Abre un documento con el motor de PDFCraft.
    pub fn open(&mut self, path: &Path, password: Option<&str>) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Documento".into());
        if let Some(d) = self.doc.take() {
            self.session().close(d.id);
        }
        let shown = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let sesion = self.session();
        // El error del motor pasa tal cual (por su texto se sabe si falta la contraseña).
        let id = crate::plataforma::protegido("abrir el PDF", || sesion.open(shown, Some(path.to_string_lossy().into_owned()), Arc::new(bytes), password).map_err(|e| e.to_string()))??;
        self.doc = Some(OpenDoc { id, path: path.to_path_buf(), name });
        self.invalidate();
        self.page = 0;
        self.zoom = 1.0;
        self.scroll_to = Some(0);
        self.selected.clear();
        self.query.clear();
        self.view = PdfView::Read;
        self.confirm_close = false;
        Ok(())
    }

    pub fn close(&mut self) {
        if let Some(d) = self.doc.take() {
            self.session().close(d.id);
        }
        self.invalidate();
        self.view = PdfView::Library;
        self.panel = SidePanel::None;
        self.confirm_close = false;
        self.selected.clear();
        self.library_scanned = false;
    }

    pub fn apply(&mut self, edit: Edit) -> Result<(), String> {
        let id = self.doc.as_ref().ok_or("No hay documento abierto")?.id;
        self.session().apply(id, edit).map_err(|e| e.to_string())?;
        self.invalidate();
        let n = self.doc_pages();
        self.page = self.page.min(n.saturating_sub(1));
        self.selected.retain(|p| *p < n);
        Ok(())
    }

    pub fn undo(&mut self) -> Result<String, String> {
        let id = self.doc.as_ref().ok_or("No hay documento abierto")?.id;
        let l = self.session().undo(id).map_err(|e| e.to_string())?;
        self.invalidate();
        self.selected.clear();
        Ok(format!("Deshecho: {l}"))
    }

    pub fn redo(&mut self) -> Result<String, String> {
        let id = self.doc.as_ref().ok_or("No hay documento abierto")?.id;
        let l = self.session().redo(id).map_err(|e| e.to_string())?;
        self.invalidate();
        self.selected.clear();
        Ok(format!("Rehecho: {l}"))
    }

    pub fn save(&mut self) -> Result<(), String> {
        let (id, path) = {
            let d = self.doc.as_ref().ok_or("No hay documento abierto")?;
            (d.id, d.path.clone())
        };
        let bytes = self.session().save_full_bytes(id).map_err(|e| e.to_string())?;
        std::fs::write(&path, bytes.as_slice()).map_err(|e| format!("No se pudo guardar: {e}"))?;
        self.session().mark_saved(id, bytes, Some(path.to_string_lossy().into_owned())).map_err(|e| e.to_string())?;
        self.library_scanned = false;
        Ok(())
    }

    /// Guarda las páginas elegidas en un PDF nuevo junto al original.
    pub fn extract(&mut self) -> Result<PathBuf, String> {
        let (id, name) = {
            let d = self.doc.as_ref().ok_or("No hay documento abierto")?;
            (d.id, d.name.clone())
        };
        if self.selected.is_empty() {
            return Err("Elige primero las páginas que quieres extraer".into());
        }
        let n = self.doc_pages();
        let keep = self.selected.clone();
        let bytes = self.session().save_full_bytes(id).map_err(|e| e.to_string())?;
        let s = self.session();
        let tmp = s.open("extracto.pdf", None, bytes, None).map_err(|e| e.to_string())?;
        let drop: Vec<usize> = (0..n).filter(|p| !keep.contains(p)).collect();
        let result = (|| {
            if !drop.is_empty() {
                s.apply(tmp, Edit::DeletePages { pages: drop }).map_err(|e| e.to_string())?;
            }
            s.save_full_bytes(tmp).map_err(|e| e.to_string())
        })();
        s.close(tmp);
        let out = result?;
        let path = unique_path(&self.docs_dir, &format!("{name} (páginas)"));
        std::fs::write(&path, out.as_slice()).map_err(|e| format!("No se pudo guardar: {e}"))?;
        self.library_scanned = false;
        Ok(path)
    }

    pub fn combine(&mut self, other: &Path) -> Result<usize, String> {
        let bytes = std::fs::read(other).map_err(|e| format!("No se pudo leer: {e}"))?;
        let at = self.doc_pages();
        let name = other.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.apply(Edit::InsertPagesFrom { name, bytes: Arc::new(bytes), pages: None, at, field_conflicts: FieldConflicts::Rename })?;
        Ok(self.doc_pages() - at)
    }

    pub fn search(&mut self) {
        let q = self.query.trim().to_string();
        self.hits.clear();
        if q.is_empty() {
            self.searched = None;
            return;
        }
        let n = self.doc_pages().min(500);
        for page in 0..n {
            let Some(text) = self.page_text(page) else { continue };
            for range in text.find(&q).into_iter().take(50) {
                let rects = range.clone().filter_map(|i| text.glyphs.get(i).map(|g| g.rect)).collect();
                let from = range.start.saturating_sub(28);
                let to = (range.end + 40).min(text.glyphs.len());
                let mut snippet = text.text_of(from..to).replace('\n', " ");
                if from > 0 {
                    snippet.insert(0, '…');
                }
                if to < text.glyphs.len() {
                    snippet.push('…');
                }
                self.hits.push(SearchHit { page, snippet, rects });
            }
        }
        self.searched = Some(q);
    }

    pub fn import(&mut self, from: &Path) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.docs_dir).map_err(|e| e.to_string())?;
        let stem = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Documento".into());
        let to = unique_path(&self.docs_dir, &stem);
        std::fs::copy(from, &to).map_err(|e| format!("No se pudo copiar: {e}"))?;
        self.library_scanned = false;
        Ok(to)
    }

    /// PDF de la computadora (carpetas habituales del usuario), para traerlos a la tablet.
    fn scan_host(&mut self) {
        let mut out = Vec::new();
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) {
            for sub in ["Documents", "Documentos", "Downloads", "Descargas", "Desktop", "Escritorio"] {
                if let Ok(rd) = std::fs::read_dir(home.join(sub)) {
                    for e in rd.flatten() {
                        let p = e.path();
                        if p.is_file() && p.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("pdf")) == Some(true) {
                            out.push(p);
                        }
                    }
                }
            }
        }
        out.sort();
        out.truncate(300);
        self.host_pdfs = out;
    }
}

fn unique_path(dir: &Path, stem: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.pdf"));
    let mut k = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({k}).pdf"));
        k += 1;
    }
    p
}

fn to_raster(ctx: &egui::Context, name: &str, w: u32, h: u32, rgba: &[u8]) -> Raster {
    let img = ColorImage::from_rgba_premultiplied([w as usize, h as usize], rgba);
    Raster { tex: ctx.load_texture(name, img, TextureOptions::LINEAR), size: [w, h] }
}

/// Primera página de un PDF en pequeño, para la biblioteca.
fn library_thumb(ctx: &egui::Context, path: &Path) -> Option<Raster> {
    let bytes = std::fs::read(path).ok()?;
    let out = crate::plataforma::protegido("dibujar la miniatura de un PDF", || {
        let mut r = PageRenderer::new(Arc::new(bytes), RenderConfig::default().on_screen());
        if r.page_count() == 0 {
            return None;
        }
        Some(r.render(RenderRequest { page: 0, kind: RequestKind::Pixels, scale: 0.42, preview: true, ..Default::default() }))
    })
    .ok()??;
    if out.error.is_some() || out.width == 0 {
        return None;
    }
    Some(to_raster(ctx, "lib_thumb", out.width, out.height, &out.rgba))
}

fn fmt_size(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", (b / 1024).max(1))
    }
}

/// Botón de barra de herramientas con nombre accesible.
fn tool(ui: &Ui, rect: Rect, id: &str, label: &str, enabled: bool, active: bool, pal: Palette) -> bool {
    let resp = labeled(ui, rect, Id::unique(("pdf_tool", id)), if enabled { Sense::click() } else { Sense::hover() }, label);
    let p = ui.painter();
    let bg = if active {
        pal.accent
    } else if resp.hovered() && enabled {
        pal.panel2
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, 10.0, bg);
    let col = if !enabled {
        pal.sub.gamma_multiply(0.5)
    } else if active {
        Color32::WHITE
    } else {
        pal.text
    };
    p.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.5), col);
    enabled && resp.clicked()
}

fn text_w(ui: &Ui, s: &str) -> f32 {
    ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(14.5), Color32::WHITE).size().x + 24.0
}

impl OsApp {
    pub fn app_pdf(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let ctx = ui.ctx().clone();
        let st = &mut self.pdf;
        st.last_ppp = ctx.pixels_per_point();
        if !st.library_scanned {
            st.scan_library();
        }
        if st.doc.is_none() && st.view != PdfView::Library {
            st.view = PdfView::Library;
        }
        let mut acts: Vec<Act> = Vec::new();

        // ----- barra de herramientas -----
        // En vertical (pantalla estrecha) los botones van en una segunda fila.
        let narrow = st.doc.is_some() && content.width() < 1050.0;
        let bar = Rect::from_min_size(content.min, vec2(content.width(), if narrow { TOOLBAR_H * 2.0 } else { TOOLBAR_H }));
        let row2 = if narrow { bar.top() + TOOLBAR_H } else { bar.top() };
        ui.painter().rect_filled(bar, 0.0, pal.panel);
        ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, pal.line));
        let has_doc = st.doc.is_some();
        let mut x = bar.left() + 10.0;
        let tabs = [(PdfView::Library, "Biblioteca"), (PdfView::Read, "Leer"), (PdfView::Organize, "Organizar")];
        for (v, name) in tabs {
            let w = text_w(ui, name);
            let r = Rect::from_min_size(pos2(x, bar.top() + 8.0), vec2(w, TOOLBAR_H - 16.0));
            let enabled = v == PdfView::Library || has_doc;
            if tool(ui, r, name, name, enabled, st.view == v, pal) {
                if v == PdfView::Library && st.dirty() {
                    st.confirm_close = true;
                } else if v == PdfView::Library {
                    acts.push(Act::Close);
                } else {
                    st.view = v;
                }
            }
            x += w + 6.0;
        }
        if let Some(d) = &st.doc {
            let dirty = if st.dirty() { " •" } else { "" };
            let n = st.doc_pages();
            let page_txt = format!("página {} de {n}", (st.page + 1).min(n.max(1)));
            let full_title = format!("{}{dirty}   ·   {page_txt}", d.name);
            let title_x = x + 16.0;
            // Derecha: zoom, deshacer, rehacer, guardar, paneles.
            let rx = std::cell::Cell::new(bar.right() - 10.0);
            let right = |label: &'static str, enabled: bool, active: bool, ui: &Ui| -> bool {
                let w = text_w(ui, label).max(40.0);
                let r = Rect::from_min_size(pos2(rx.get() - w, row2 + 8.0), vec2(w, TOOLBAR_H - 16.0));
                rx.set(rx.get() - w - 4.0);
                tool(ui, r, label, label, enabled, active, pal)
            };
            let session_doc = st.session.as_ref().and_then(|s| s.get(d.id));
            let can_undo = session_doc.map(|x| x.can_undo().is_some()).unwrap_or(false);
            let can_redo = session_doc.map(|x| x.can_redo().is_some()).unwrap_or(false);
            let dirty = session_doc.map(|x| x.dirty).unwrap_or(false);
            if right("Guardar", dirty, false, ui) {
                acts.push(Act::Save);
            }
            if right("Rehacer", can_redo, false, ui) {
                acts.push(Act::Redo);
            }
            if right("Deshacer", can_undo, false, ui) {
                acts.push(Act::Undo);
            }
            if st.view == PdfView::Read {
                if right("+", st.zoom < 4.0, false, ui) {
                    st.zoom = (st.zoom * 1.25).min(4.0);
                }
                let pct = format!("{:.0}%", st.zoom * 100.0);
                let w = 56.0;
                let r = Rect::from_min_size(pos2(rx.get() - w, row2), vec2(w, TOOLBAR_H));
                let rr = labeled(ui, r, Id::unique("pdf_zoom_reset"), Sense::click(), "Ajustar al ancho");
                ui.painter().text(r.center(), Align2::CENTER_CENTER, pct, FontId::proportional(14.0), pal.text);
                if rr.clicked() {
                    st.zoom = 1.0;
                }
                rx.set(rx.get() - w - 4.0);
                if right("–", st.zoom > 0.3, false, ui) {
                    st.zoom = (st.zoom / 1.25).max(0.3);
                }
                for (panel, label) in [(SidePanel::Info, "Info"), (SidePanel::Search, "Buscar"), (SidePanel::Bookmarks, "Marcadores")] {
                    if right(label, true, st.panel == panel, ui) {
                        st.panel = if st.panel == panel { SidePanel::None } else { panel };
                    }
                }
            }
            // Título del documento en el hueco que quede (si no cabe, solo la página).
            let room = if narrow { bar.right() - 10.0 - title_x } else { rx.get() - 12.0 - title_x };
            let painter = ui.painter();
            let font = FontId::proportional(15.0);
            let g = painter.layout_no_wrap(full_title, font.clone(), pal.sub);
            let g = if g.size().x <= room { g } else { painter.layout_no_wrap(page_txt, font, pal.sub) };
            if g.size().x <= room {
                painter.galley(pos2(title_x, bar.top() + TOOLBAR_H / 2.0 - g.size().y / 2.0), g, pal.sub);
            }
        }

        let body = Rect::from_min_max(pos2(content.left(), bar.bottom()), content.max);
        match st.view {
            PdfView::Library => self.pdf_library(ui, body, pal, &mut acts),
            PdfView::Read => self.pdf_reader(ui, body, pal, &mut acts),
            PdfView::Organize => self.pdf_organize(ui, body, pal, &mut acts),
        }
        self.pdf_overlays(ui, content, pal, &mut acts);

        // Mensaje inferior.
        if let Some((msg, err)) = self.pdf.message.clone() {
            let p = ui.painter();
            let g = p.layout_no_wrap(msg, FontId::proportional(14.5), Color32::WHITE);
            let r = Rect::from_center_size(pos2(content.center().x, content.bottom() - 34.0), g.size() + vec2(40.0, 18.0));
            let resp = labeled(ui, r, Id::unique("pdf_msg"), Sense::click(), "Cerrar aviso");
            p.rect_filled(r, 16.0, if err { Color32::from_rgb(170, 50, 45) } else { Color32::from_rgba_unmultiplied(20, 22, 30, 235) });
            p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
            if resp.clicked() {
                self.pdf.message = None;
            }
        }

        for a in acts {
            self.pdf_do(&ctx, a);
        }
    }

    fn pdf_do(&mut self, ctx: &egui::Context, a: Act) {
        let st = &mut self.pdf;
        let say = |st: &mut PdfState, r: Result<String, String>| {
            st.message = Some(match r {
                Ok(m) => (m, false),
                Err(e) => (e, true),
            });
        };
        match a {
            Act::Open(p) => match st.open(&p, None) {
                Ok(()) => st.message = None,
                Err(e) if e.contains("password") => {
                    st.password_for = Some(p);
                    st.password.clear();
                }
                Err(e) => say(st, Err(format!("No se pudo abrir: {e}"))),
            },
            Act::OpenWithPassword(p) => match st.open(&p, Some(&st.password.clone())) {
                Ok(()) => {
                    st.password_for = None;
                    st.message = None;
                }
                Err(_) => say(st, Err("Contraseña incorrecta".into())),
            },
            Act::Close => st.close(),
            Act::ForceClose => st.close(),
            Act::Save => {
                let r = st.save().map(|_| "Documento guardado".to_string());
                say(st, r);
            }
            Act::Undo => {
                let r = st.undo();
                say(st, r);
            }
            Act::Redo => {
                let r = st.redo();
                say(st, r);
            }
            Act::Edit(e, done) => {
                let r = st.apply(e).map(|_| done.to_string());
                say(st, r);
            }
            Act::Extract => {
                let r = st.extract().map(|p| format!("Guardado «{}» en la biblioteca", p.file_stem().unwrap_or_default().to_string_lossy()));
                say(st, r);
            }
            Act::Combine(p) => {
                st.combining = false;
                let r = st.combine(&p).map(|n| format!("Añadidas {n} páginas al final"));
                say(st, r);
            }
            Act::Import(p) => {
                st.importing = false;
                match st.import(&p) {
                    Ok(to) => {
                        let _ = st.open(&to, None);
                        say(st, Ok("PDF traído a la tablet".into()));
                    }
                    Err(e) => say(st, Err(e)),
                }
            }
            Act::Delete(p) => {
                st.confirm_delete = None;
                let r = std::fs::remove_file(&p).map(|_| "Documento borrado".to_string()).map_err(|e| e.to_string());
                st.lib_thumbs.remove(&p);
                st.library_scanned = false;
                say(st, r);
            }
            Act::Search => st.search(),
            Act::GoTo(p) => {
                st.page = p;
                st.scroll_to = Some(p);
                if st.view != PdfView::Read {
                    st.view = PdfView::Read;
                }
            }
        }
        let _ = ctx;
    }

    // ---------------- Biblioteca ----------------
    fn pdf_library(&mut self, ui: &mut Ui, body: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let st = &mut self.pdf;
        let inner = body.shrink2(vec2(28.0, 16.0));
        ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt("pdf_lib"), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mis documentos").size(24.0).strong().color(pal.text));
                ui.add_space(16.0);
                ui.label(RichText::new(format!("{} PDF · motor PDFCraft {}", st.library.len(), pdfcraft_engine::build_info::VERSION)).size(14.0).color(pal.sub));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Traer PDF de la computadora").size(15.0)).clicked() {
                    st.scan_host();
                    st.importing = true;
                }
                if ui.button(RichText::new("Actualizar").size(15.0)).clicked() {
                    st.library_scanned = false;
                }
            });
            ui.add_space(10.0);
            let mut thumb_budget = 1;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let card_w = 196.0;
                let card_h = 300.0;
                let cols = ((ui.available_width() + 18.0) / (card_w + 18.0)).floor().max(1.0) as usize;
                let rows = st.library.len().div_ceil(cols);
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * (card_h + 18.0)), Sense::hover());
                for (i, e) in st.library.iter().enumerate() {
                    let r = Rect::from_min_size(
                        area.min + vec2((i % cols) as f32 * (card_w + 18.0), (i / cols) as f32 * (card_h + 18.0)),
                        vec2(card_w, card_h),
                    );
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let resp = labeled(ui, r, Id::unique(("pdf_doc", i)), Sense::click(), format!("Abrir {}", e.name));
                    let p = ui.painter();
                    p.rect_filled(r, 16.0, if resp.hovered() { pal.panel2 } else { pal.panel });
                    let tr = Rect::from_min_size(r.min + vec2(14.0, 14.0), vec2(card_w - 28.0, 200.0));
                    p.rect_filled(tr, 6.0, pal.bg);
                    if !st.lib_thumbs.contains_key(&e.path) && thumb_budget > 0 {
                        thumb_budget -= 1;
                        st.lib_thumbs.insert(e.path.clone(), library_thumb(&ctx, &e.path));
                    }
                    match st.lib_thumbs.get(&e.path) {
                        Some(Some(t)) => {
                            let s = (tr.width() / t.size[0] as f32).min(tr.height() / t.size[1] as f32);
                            let ir = Rect::from_center_size(tr.center(), vec2(t.size[0] as f32 * s, t.size[1] as f32 * s));
                            p.rect_filled(ir.translate(vec2(0.0, 2.0)), 2.0, Color32::from_black_alpha(50));
                            p.image(t.tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        Some(None) => {
                            p.text(tr.center(), Align2::CENTER_CENTER, "No se puede mostrar", FontId::proportional(13.0), pal.sub);
                        }
                        None => {
                            p.text(tr.center(), Align2::CENTER_CENTER, "…", FontId::proportional(22.0), pal.sub);
                        }
                    }
                    let name = p.layout(e.name.clone(), FontId::proportional(15.0), pal.text, card_w - 28.0);
                    p.galley(pos2(r.left() + 14.0, tr.bottom() + 10.0), name, pal.text);
                    p.text(pos2(r.left() + 14.0, r.bottom() - 18.0), Align2::LEFT_CENTER, fmt_size(e.bytes), FontId::proportional(12.5), pal.sub);
                    let del = Rect::from_center_size(pos2(r.right() - 40.0, r.bottom() - 18.0), vec2(64.0, 26.0));
                    let confirming = st.confirm_delete.as_ref() == Some(&e.path);
                    let dr = labeled(ui, del, Id::unique(("pdf_del", i)), Sense::click(), format!("Borrar {}", e.name));
                    p.rect_filled(del, 13.0, if confirming { Color32::from_rgb(200, 60, 50) } else if dr.hovered() { pal.line } else { pal.panel2 });
                    p.text(del.center(), Align2::CENTER_CENTER, if confirming { "¿Seguro?" } else { "Borrar" }, FontId::proportional(12.5), if confirming { Color32::WHITE } else { pal.text });
                    if dr.clicked() {
                        if confirming {
                            acts.push(Act::Delete(e.path.clone()));
                        } else {
                            st.confirm_delete = Some(e.path.clone());
                        }
                    } else if resp.clicked() {
                        acts.push(Act::Open(e.path.clone()));
                    }
                }
                if st.library.is_empty() {
                    ui.label(RichText::new("No hay documentos. Trae un PDF de la computadora.").size(16.0).color(pal.sub));
                }
            });
            if thumb_budget == 0 {
                ctx.request_repaint();
            }
        });
    }

    // ---------------- Lector ----------------
    fn pdf_reader(&mut self, ui: &mut Ui, body: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let st = &mut self.pdf;
        let n = st.doc_pages();
        let p = ui.painter().clone();

        // Columna de miniaturas.
        let side = Rect::from_min_size(body.min, vec2(SIDE_W, body.height()));
        p.rect_filled(side, 0.0, pal.panel);
        p.line_segment([side.right_top(), side.right_bottom()], Stroke::new(1.0, pal.line));
        let mut budget = 2usize;
        ui.scope_builder(UiBuilder::new().max_rect(side.shrink2(vec2(0.0, 6.0))).id_salt("pdf_side"), |ui| {
            egui::ScrollArea::vertical().id_salt("pdf_thumbs").auto_shrink([false, false]).show(ui, |ui| {
                for i in 0..n {
                    let (pw, ph) = st.page_size(i).unwrap_or((595.0, 842.0));
                    let w = THUMB_W - 12.0;
                    let h = w * ph / pw;
                    let (cell, _) = ui.allocate_exact_size(vec2(SIDE_W - 14.0, h + 30.0), Sense::hover());
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    let r = Rect::from_min_size(pos2(cell.center().x - w / 2.0, cell.top() + 6.0), vec2(w, h));
                    let resp = labeled(ui, cell, Id::unique(("pdf_thumb", i)), Sense::click(), format!("Página {}", i + 1));
                    draw_thumb(st, ui, &ctx, i, r, &mut budget);
                    let stroke = if st.page == i { Stroke::new(3.0, pal.accent) } else { Stroke::new(1.0, pal.line) };
                    ui.painter().rect_stroke(r, 2.0, stroke, StrokeKind::Outside);
                    ui.painter().text(pos2(cell.center().x, r.bottom() + 13.0), Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(13.0), if st.page == i { pal.accent } else { pal.sub });
                    if resp.clicked() {
                        acts.push(Act::GoTo(i));
                    }
                }
            });
        });

        // Panel derecho (marcadores, buscar, info).
        let right = if st.panel != SidePanel::None { PANEL_W } else { 0.0 };
        let view = Rect::from_min_max(pos2(side.right(), body.top()), pos2(body.right() - right, body.bottom()));
        p.rect_filled(view, 0.0, Color32::from_gray(if self.settings.dark { 50 } else { 200 }));

        // Pellizcar para hacer zoom (dos dedos en la tablet, Ctrl+rueda en la computadora).
        let st = &mut self.pdf;
        if ui.rect_contains_pointer(view) {
            let z = ctx.input(|i| i.zoom_delta());
            if (z - 1.0).abs() > 0.001 {
                st.zoom = (st.zoom * z).clamp(0.3, 4.0);
            }
        }

        let gap = 18.0;
        let fit_w = (view.width() - 48.0).max(100.0);
        let page_w = |st: &PdfState, i: usize| -> (f32, f32) {
            let (pw, ph) = st.page_size(i).unwrap_or((595.0, 842.0));
            // Ancho de página: ajustado al ancho, pero sin pasar de un tamaño de lectura cómodo.
            let base = fit_w.min(820.0) * st.zoom;
            (base, base * ph / pw)
        };
        let mut tops = Vec::with_capacity(n);
        let mut y = gap;
        let mut max_w: f32 = 0.0;
        for i in 0..n {
            tops.push(y);
            let (w, h) = page_w(st, i);
            max_w = max_w.max(w);
            y += h + gap;
        }
        let total_h = y;
        let mut sa = egui::ScrollArea::both().id_salt(("pdf_view", st.rev.min(0))).auto_shrink([false, false]);
        if let Some(t) = st.scroll_to.take() {
            if let Some(top) = tops.get(t) {
                sa = sa.vertical_scroll_offset((top - gap).max(0.0));
            }
        }
        let mut page_budget = 1usize;
        let mut current = st.page;
        ui.scope_builder(UiBuilder::new().max_rect(view).id_salt("pdf_viewport"), |ui| {
            sa.show_viewport(ui, |ui, viewport| {
                let content_w = (max_w + 48.0).max(view.width());
                ui.set_min_size(vec2(content_w, total_h));
                let origin = ui.min_rect().min;
                let visible = viewport.translate(origin.to_vec2());
                let mid = visible.center().y;
                for i in 0..n {
                    let (w, h) = page_w(st, i);
                    let r = Rect::from_min_size(pos2(origin.x + (content_w - w) / 2.0, origin.y + tops[i]), vec2(w, h));
                    if r.top() <= mid && r.bottom() + gap >= mid {
                        current = i;
                    }
                    if !visible.intersects(r) {
                        continue;
                    }
                    let painter = ui.painter();
                    painter.rect_filled(r.translate(vec2(0.0, 3.0)), 2.0, Color32::from_black_alpha(70));
                    painter.rect_filled(r, 0.0, Color32::WHITE);
                    let (pw, _) = st.page_size(i).unwrap_or((595.0, 842.0));
                    let scale = ((w / pw) * ppp * 20.0).round() / 20.0;
                    let ready = matches!(st.pages.get(&i), Some((s, _)) if (*s - scale).abs() < 0.01);
                    if !ready && page_budget > 0 {
                        page_budget -= 1;
                        if let Some(rs) = st.rasterize(&ctx, i, scale, "pdf_page") {
                            st.pages.insert(i, (scale, rs));
                        }
                    }
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    if let Some((_, rs)) = st.pages.get(&i) {
                        painter.image(rs.tex.id(), r, uv, Color32::WHITE);
                    } else if let Some(t) = st.thumbs.get(&i) {
                        painter.image(t.tex.id(), r, uv, Color32::WHITE);
                    }
                    // Resultados de búsqueda resaltados.
                    if st.searched.is_some() {
                        let k = w / pw;
                        for hit in st.hits.iter().filter(|h| h.page == i) {
                            for g in &hit.rects {
                                let hr = Rect::from_min_max(r.min + vec2(g[0] * k, g[1] * k), r.min + vec2(g[2] * k, g[3] * k));
                                painter.rect_filled(hr.expand(1.0), 1.0, Color32::from_rgba_unmultiplied(255, 200, 0, 90));
                            }
                        }
                    }
                }
                if page_budget == 0 {
                    ctx.request_repaint();
                }
            });
        });
        let st = &mut self.pdf;
        st.page = current.min(n.saturating_sub(1));
        if budget == 0 {
            ctx.request_repaint();
        }

        // Botones flotantes de página anterior / siguiente.
        for (k, label) in [(-1i32, "Página anterior"), (1, "Página siguiente")] {
            let c = pos2(view.right() - 44.0, view.bottom() - if k < 0 { 116.0 } else { 56.0 });
            let r = Rect::from_center_size(c, vec2(48.0, 48.0));
            let target = st.page as i32 + k;
            let enabled = target >= 0 && (target as usize) < n;
            let resp = labeled(ui, r, Id::unique(("pdf_pg", k)), Sense::click(), label);
            let pnt = ui.painter();
            pnt.circle_filled(c, 24.0, Color32::from_black_alpha(if resp.hovered() && enabled { 170 } else { 120 }));
            let col = if enabled { Color32::WHITE } else { Color32::from_white_alpha(70) };
            let d = k as f32;
            pnt.line_segment([c + vec2(-8.0, -4.0 * d), c + vec2(0.0, 4.0 * d)], Stroke::new(2.6, col));
            pnt.line_segment([c + vec2(0.0, 4.0 * d), c + vec2(8.0, -4.0 * d)], Stroke::new(2.6, col));
            if resp.clicked() && enabled {
                acts.push(Act::GoTo(target as usize));
            }
        }

        if right > 0.0 {
            let pr = Rect::from_min_max(pos2(body.right() - right, body.top()), body.max);
            self.pdf_panel(ui, pr, pal, acts);
        }
    }

    fn pdf_panel(&mut self, ui: &mut Ui, pr: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let p = ui.painter().clone();
        p.rect_filled(pr, 0.0, pal.panel);
        p.line_segment([pr.left_top(), pr.left_bottom()], Stroke::new(1.0, pal.line));
        let panel = self.pdf.panel;
        let inner = pr.shrink2(vec2(16.0, 14.0));
        let field_id = Id::unique("pdf_search_field");
        let mut submit = false;
        ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt(("pdf_panel", panel as u8)), |ui| {
            let st = &mut self.pdf;
            let Some(d) = &st.doc else { return };
            let id = d.id;
            match panel {
                SidePanel::Search => {
                    heading(ui, pal, "Buscar");
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut st.query).id(field_id).hint_text("Palabra o frase").desired_width(f32::INFINITY),
                    );
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Texto a buscar"));
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if ui.button(RichText::new("Buscar en el documento").size(15.0)).clicked() {
                        submit = true;
                    }
                    ui.add_space(6.0);
                    if let Some(q) = &st.searched {
                        let pages: BTreeSet<usize> = st.hits.iter().map(|h| h.page).collect();
                        ui.label(
                            RichText::new(if st.hits.is_empty() {
                                format!("Sin resultados para «{q}»")
                            } else {
                                format!("{} resultados en {} páginas", st.hits.len(), pages.len())
                            })
                            .size(13.0)
                            .color(pal.sub),
                        );
                    }
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        for (k, h) in st.hits.iter().enumerate() {
                            let resp = egui::Frame::new()
                                .fill(pal.panel2)
                                .corner_radius(10.0)
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(format!("Página {}", h.page + 1)).size(13.0).strong().color(pal.accent));
                                    ui.label(RichText::new(&h.snippet).size(13.0).color(pal.text));
                                })
                                .response;
                            let r = labeled(ui, resp.rect, Id::unique(("pdf_hit", k)), Sense::click(), format!("Resultado {} página {}", k + 1, h.page + 1));
                            if r.clicked() {
                                acts.push(Act::GoTo(h.page));
                            }
                        }
                    });
                }
                SidePanel::Bookmarks => {
                    heading(ui, pal, "Marcadores");
                    let outline = st.session.as_ref().and_then(|s| s.get(id)).map(|d| d.info.outline.clone()).unwrap_or_default();
                    if outline.is_empty() {
                        ui.label(RichText::new("Este documento no tiene marcadores.").size(14.0).color(pal.sub));
                    }
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        fn walk(ui: &mut Ui, items: &[pdfcraft_render::OutlineItem], depth: usize, pal: Palette, acts: &mut Vec<Act>) {
                            for it in items {
                                ui.horizontal(|ui| {
                                    ui.add_space(depth as f32 * 14.0);
                                    let txt = match it.page {
                                        Some(pg) => format!("{}   ·  {}", it.title, pg + 1),
                                        None => it.title.clone(),
                                    };
                                    let b = ui.add(egui::Button::new(RichText::new(txt).size(14.5).color(pal.text)).frame(false));
                                    if b.clicked() {
                                        if let Some(pg) = it.page {
                                            acts.push(Act::GoTo(pg));
                                        }
                                    }
                                });
                                walk(ui, &it.children, depth + 1, pal, acts);
                            }
                        }
                        walk(ui, &outline, 0, pal, acts);
                    });
                }
                SidePanel::Info => {
                    heading(ui, pal, "Documento");
                    let Some(doc) = st.session.as_ref().and_then(|s| s.get(id)) else { return };
                    let i = &doc.info;
                    let none = "—".to_string();
                    let rows = [
                        ("Título", i.title.clone().unwrap_or(none.clone())),
                        ("Autor", i.author.clone().unwrap_or(none.clone())),
                        ("Creado con", i.creator.clone().unwrap_or(none.clone())),
                        ("Versión PDF", i.pdf_version.clone()),
                        ("Páginas", i.pages.len().to_string()),
                        ("Tamaño", fmt_size(i.file_size as u64)),
                        ("Protegido", if i.encrypted { "Sí".into() } else { "No".into() }),
                        ("Marcadores", i.outline.len().to_string()),
                        ("Fuentes", i.fonts.len().to_string()),
                        ("Comentarios", i.annotations.len().to_string()),
                    ];
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        for (k, v) in rows {
                            ui.label(RichText::new(k).size(12.5).color(pal.sub));
                            ui.label(RichText::new(v).size(14.5).color(pal.text));
                            ui.add_space(4.0);
                        }
                        if let Some(pg) = i.pages.first() {
                            ui.label(RichText::new("Primera página").size(12.5).color(pal.sub));
                            ui.label(RichText::new(format!("{:.0} × {:.0} pt ({:.0} × {:.0} mm)", pg.width, pg.height, pg.width / 72.0 * 25.4, pg.height / 72.0 * 25.4)).size(14.5).color(pal.text));
                        }
                    });
                }
                SidePanel::None => {}
            }
        });
        if submit {
            acts.push(Act::Search);
        }
    }

    // ---------------- Organizar ----------------
    fn pdf_organize(&mut self, ui: &mut Ui, body: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let n = self.pdf.doc_pages();
        let p = ui.painter().clone();
        // Herramientas: en filas que se reparten el ancho (dos filas en vertical).
        let sel: Vec<usize> = self.pdf.selected.iter().copied().collect();
        let has = !sel.is_empty();
        let label = if sel.len() == 1 { "1 elegida".to_string() } else if has { format!("{} elegidas", sel.len()) } else { "Toca páginas para elegirlas".to_string() };
        let label_w = 210.0;
        let first = sel.first().copied().unwrap_or(0);
        let all_selected = has && sel.len() == n;
        let tools: [(&str, bool); 10] = [
            ("Elegir todas", n > 0),
            ("Ninguna", has),
            ("Girar", has),
            ("Borrar", has && !all_selected),
            ("Mover antes", has && first > 0),
            ("Mover después", has && first + sel.len() < n),
            ("Duplicar", has),
            ("En blanco", true),
            ("Combinar", true),
            ("Extraer", has),
        ];
        // Coloca los botones de izquierda a derecha, saltando de fila cuando no caben.
        let left = body.left() + 20.0 + label_w;
        let right_edge = body.right() - 10.0;
        let mut spots = Vec::new();
        let (mut x, mut row) = (left, 0usize);
        for (name, _) in tools.iter() {
            let w = text_w(ui, name);
            if x + w > right_edge && x > left {
                row += 1;
                x = left;
            }
            spots.push(Rect::from_min_size(pos2(x, body.top() + 9.0 + row as f32 * 44.0), vec2(w, 38.0)));
            x += w + 4.0;
        }
        let tools_r = Rect::from_min_size(body.min, vec2(body.width(), 56.0 + row as f32 * 44.0));
        p.rect_filled(tools_r, 0.0, pal.panel2);
        let lg = p.layout(label, FontId::proportional(15.0), pal.text, label_w - 10.0);
        p.galley(pos2(body.left() + 20.0, body.top() + 28.0 - lg.size().y / 2.0), lg, pal.text);
        let mut clicked = None;
        for (k, (name, en)) in tools.iter().enumerate() {
            if tool(ui, spots[k], name, name, *en, false, pal) {
                clicked = Some(k);
            }
        }
        let size_of_first = self.pdf.page_size(0).unwrap_or((595.0, 842.0));
        match clicked {
            Some(0) => self.pdf.selected = (0..n).collect(),
            Some(1) => self.pdf.selected.clear(),
            Some(2) => acts.push(Act::Edit(Edit::RotatePages { pages: sel.clone(), degrees: 90 }, "Páginas giradas")),
            Some(3) => {
                acts.push(Act::Edit(Edit::DeletePages { pages: sel.clone() }, "Páginas borradas"));
                self.pdf.selected.clear();
            }
            Some(4) | Some(5) => {
                let to = if clicked == Some(4) { first - 1 } else { first + 1 };
                acts.push(Act::Edit(Edit::MovePages { pages: sel.clone(), to }, "Páginas movidas"));
                self.pdf.selected = (to..to + sel.len()).collect();
            }
            Some(6) => {
                acts.push(Act::Edit(Edit::DuplicatePages { pages: sel.clone(), at: None }, "Páginas duplicadas"));
            }
            Some(7) => acts.push(Act::Edit(
                Edit::InsertBlankPage { at: n, width: size_of_first.0 as f64, height: size_of_first.1 as f64 },
                "Página en blanco añadida al final",
            )),
            Some(8) => {
                self.pdf.library_scanned = false;
                self.pdf.combining = true;
            }
            Some(9) => acts.push(Act::Extract),
            _ => {}
        }

        // Rejilla de páginas.
        let grid = Rect::from_min_max(pos2(body.left(), tools_r.bottom()), body.max).shrink2(vec2(20.0, 12.0));
        let st = &mut self.pdf;
        let mut budget = 2usize;
        ui.scope_builder(UiBuilder::new().max_rect(grid).id_salt("pdf_org"), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let cw = 170.0;
                let ch = 250.0;
                let cols = ((ui.available_width() + 14.0) / (cw + 14.0)).floor().max(1.0) as usize;
                let rows = n.div_ceil(cols);
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * (ch + 14.0)), Sense::hover());
                for i in 0..n {
                    let cell = Rect::from_min_size(area.min + vec2((i % cols) as f32 * (cw + 14.0), (i / cols) as f32 * (ch + 14.0)), vec2(cw, ch));
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    let picked = st.selected.contains(&i);
                    let resp = labeled(ui, cell, Id::unique(("pdf_org_page", i)), Sense::click(), format!("Elegir página {}", i + 1));
                    let pnt = ui.painter();
                    pnt.rect_filled(cell, 14.0, if picked { pal.accent.gamma_multiply(0.25) } else if resp.hovered() { pal.panel2 } else { pal.panel });
                    let (pw, ph) = st.page_size(i).unwrap_or((595.0, 842.0));
                    let box_r = Rect::from_min_size(cell.min + vec2(12.0, 12.0), vec2(cw - 24.0, ch - 50.0));
                    let s = (box_r.width() / pw).min(box_r.height() / ph);
                    let r = Rect::from_center_size(box_r.center(), vec2(pw * s, ph * s));
                    draw_thumb(st, ui, &ctx, i, r, &mut budget);
                    ui.painter().rect_stroke(r, 2.0, Stroke::new(if picked { 3.0 } else { 1.0 }, if picked { pal.accent } else { pal.line }), StrokeKind::Outside);
                    ui.painter().text(pos2(cell.center().x, cell.bottom() - 20.0), Align2::CENTER_CENTER, format!("Página {}", i + 1), FontId::proportional(14.0), if picked { pal.accent } else { pal.text });
                    if picked {
                        let c = r.right_top() + vec2(-14.0, 14.0);
                        ui.painter().circle_filled(c, 12.0, pal.accent);
                        ui.painter().line_segment([c + vec2(-5.0, 0.0), c + vec2(-1.0, 4.0)], Stroke::new(2.4, Color32::WHITE));
                        ui.painter().line_segment([c + vec2(-1.0, 4.0), c + vec2(6.0, -4.0)], Stroke::new(2.4, Color32::WHITE));
                    }
                    if resp.double_clicked() {
                        acts.push(Act::GoTo(i));
                    } else if resp.clicked() {
                        if picked {
                            st.selected.remove(&i);
                        } else {
                            st.selected.insert(i);
                        }
                    }
                }
            });
        });
        if budget == 0 {
            ctx.request_repaint();
        }
    }

    // ---------------- Ventanas superpuestas ----------------
    fn pdf_overlays(&mut self, ui: &mut Ui, content: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let st = &mut self.pdf;
        let modal = st.importing || st.combining || st.confirm_close || st.password_for.is_some();
        if !modal {
            return;
        }
        let p = ui.painter().clone();
        let bg = labeled(ui, content, Id::unique("pdf_modal_bg"), Sense::click(), "Cerrar ventana");
        p.rect_filled(content, 0.0, Color32::from_black_alpha(140));
        let size = if st.confirm_close || st.password_for.is_some() { vec2(480.0, 220.0) } else { vec2(640.0, (content.height() - 80.0).min(520.0)) };
        let win = Rect::from_center_size(content.center(), size);
        let _block = labeled(ui, win, Id::unique("pdf_modal_win"), Sense::click(), "Ventana");
        p.rect_filled(win, 20.0, pal.panel);
        let mut cancel = false;
        ui.scope_builder(UiBuilder::new().max_rect(win.shrink(22.0)).id_salt("pdf_modal"), |ui| {
            if st.confirm_close {
                heading(ui, pal, "¿Guardar los cambios?");
                ui.label(RichText::new("El documento tiene cambios sin guardar.").size(15.0).color(pal.sub));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Guardar y cerrar").size(15.0)).clicked() {
                        acts.push(Act::Save);
                        acts.push(Act::Close);
                    }
                    if ui.button(RichText::new("Descartar cambios").size(15.0)).clicked() {
                        acts.push(Act::ForceClose);
                    }
                    if ui.button(RichText::new("Seguir editando").size(15.0)).clicked() {
                        cancel = true;
                    }
                });
            } else if let Some(path) = st.password_for.clone() {
                heading(ui, pal, "Documento protegido");
                ui.label(RichText::new("Escribe la contraseña para abrirlo.").size(15.0).color(pal.sub));
                let r = ui.add(egui::TextEdit::singleline(&mut st.password).password(true).desired_width(f32::INFINITY));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Contraseña"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(RichText::new("Abrir").size(15.0)).clicked() || enter {
                        acts.push(Act::OpenWithPassword(path.clone()));
                    }
                    if ui.button(RichText::new("Cancelar").size(15.0)).clicked() {
                        cancel = true;
                    }
                });
            } else {
                let importing = st.importing;
                heading(ui, pal, if importing { "Traer PDF de la computadora" } else { "Combinar: añadir otro PDF al final" });
                ui.label(
                    RichText::new(if importing {
                        "PDF de tus carpetas Documentos, Descargas y Escritorio. Se copian a la tablet."
                    } else {
                        "Elige el documento cuyas páginas se añadirán al final."
                    })
                    .size(14.0)
                    .color(pal.sub),
                );
                ui.add_space(6.0);
                let list: Vec<(PathBuf, String)> = if importing {
                    st.host_pdfs.iter().map(|p| (p.clone(), p.file_name().unwrap_or_default().to_string_lossy().into_owned())).collect()
                } else {
                    let current = st.doc.as_ref().map(|d| d.path.clone());
                    st.library.iter().filter(|e| Some(&e.path) != current.as_ref()).map(|e| (e.path.clone(), e.name.clone())).collect()
                };
                egui::ScrollArea::vertical().max_height(win.height() - 150.0).auto_shrink([false, true]).show(ui, |ui| {
                    if list.is_empty() {
                        ui.label(RichText::new("No se encontraron PDF.").size(15.0).color(pal.sub));
                    }
                    for (k, (path, name)) in list.iter().enumerate() {
                        let row = egui::Frame::new()
                            .fill(pal.panel2)
                            .corner_radius(12.0)
                            .inner_margin(egui::Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(name).size(15.0).color(pal.text));
                            })
                            .response
                            .rect;
                        if labeled(ui, row, Id::unique(("pdf_pick", k)), Sense::click(), format!("Elegir {name}")).clicked() {
                            acts.push(if importing { Act::Import(path.clone()) } else { Act::Combine(path.clone()) });
                        }
                    }
                });
                ui.add_space(6.0);
                if ui.button(RichText::new("Cancelar").size(15.0)).clicked() {
                    cancel = true;
                }
            }
        });
        if cancel || (bg.clicked() && !st.confirm_close) {
            st.importing = false;
            st.combining = false;
            st.confirm_close = false;
            st.password_for = None;
        }
    }
}

/// Miniatura de una página (la dibuja el motor de PDFCraft si aún no está lista).
fn draw_thumb(st: &mut PdfState, ui: &Ui, ctx: &egui::Context, i: usize, r: Rect, budget: &mut usize) {
    ui.painter().rect_filled(r, 0.0, Color32::WHITE);
    if !st.thumbs.contains_key(&i) && *budget > 0 {
        *budget -= 1;
        let (pw, _) = st.page_size(i).unwrap_or((595.0, 842.0));
        let scale = (THUMB_W * 1.6 / pw).max(0.1);
        if let Some(rs) = st.rasterize(ctx, i, scale, "pdf_thumb") {
            st.thumbs.insert(i, rs);
        }
    }
    if let Some(t) = st.thumbs.get(&i) {
        ui.painter().image(t.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

impl OsApp {
    /// Botón «Atrás» del sistema dentro de PDFCraft. `false` si no queda nada que cerrar.
    pub fn pdf_back(&mut self) -> bool {
        let st = &mut self.pdf;
        if st.importing || st.combining || st.password_for.is_some() || st.confirm_close {
            st.importing = false;
            st.combining = false;
            st.password_for = None;
            st.confirm_close = false;
            return true;
        }
        match st.view {
            PdfView::Organize => st.view = PdfView::Read,
            PdfView::Read if st.panel != SidePanel::None => st.panel = SidePanel::None,
            PdfView::Read if st.dirty() => st.confirm_close = true,
            PdfView::Read => st.close(),
            PdfView::Library => return false,
        }
        true
    }
}

/// Usado por el gestor de apps: nombre visible del motor.
pub fn engine_version() -> &'static str {
    pdfcraft_engine::build_info::VERSION
}
