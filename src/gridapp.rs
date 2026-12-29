//! GridCraft instalado como app de Óxido OS: hojas de cálculo.
//!
//! La interfaz está hecha para la tablet (dedo, pantalla de 10,1"), pero todo el trabajo con
//! los libros lo hace el motor real de GridCraft (`gridcraft-engine`): abre xlsx, xls, ods y
//! csv, calcula las fórmulas, deshace, rehace y guarda. Aquí solo se dibuja la cuadrícula y se
//! le pasan al motor sus órdenes («cell.set», «edit.undo», «file.save»…).

use crate::artcraft::{self, Biblioteca, Derecha, Entrada, Pedido, BARRA};
use crate::{OsApp, Palette};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use gridcraft_engine::core::{CellRef, RangeRef, Value, MAX_COLS, MAX_ROWS};
use gridcraft_engine::formula::{self, FormulaLocale};
use gridcraft_chart::Prim;
use gridcraft_engine::model::{BorderLine, BorderStyle, HAlign, LineIndex, PatternType, Sheet, Visibility, Workbook};
use gridcraft_engine::{display, Session};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Los tipos de archivo que GridCraft abre.
pub const TIPOS: &[&str] = &["xlsx", "xlsm", "xltx", "xls", "xlsb", "ods", "csv", "tsv"];
/// La versión de GridCraft con que está probada esta app (su motor no la dice él mismo).
pub const VERSION: &str = "0.20.0";

const ALTO_ENTRADA: f32 = 46.0;
const ALTO_HOJAS: f32 = 44.0;
const VERDE: Color32 = Color32::from_rgb(24, 128, 84);

pub struct Abierto {
    /// Dónde está guardado; `None` si es nuevo o vino de un formato que no se puede escribir.
    pub path: Option<PathBuf>,
    pub nombre: String,
}

/// Dónde quedó dibujada la cuadrícula en el último fotograma (para saber qué celda se tocó).
#[derive(Clone, Copy)]
pub struct Cuadricula {
    /// La zona de las celdas, sin los encabezados.
    pub zona: Rect,
    /// Cuánto se ha corrido la hoja, en puntos de pantalla.
    pub corrida: egui::Vec2,
    pub zoom: f32,
}

/// Un resumen de lo que hay en un gráfico: cuántos rectángulos chicos con relleno (barras y
/// marcas de la leyenda) y qué textos.
#[derive(Debug, Default)]
pub struct FormasDeGrafico {
    pub barras: usize,
    pub textos: Vec<String>,
}

pub struct GridState {
    pub docs_dir: PathBuf,
    sesion: Option<Session>,
    pub abierto: Option<Abierto>,
    pub biblioteca: Vec<Entrada>,
    mirada: bool,
    /// La celda elegida: (fila, columna), desde cero.
    pub sel: (u32, u32),
    /// Lo que hay en la barra de entrada.
    pub entrada: String,
    /// La barra de entrada tiene algo distinto de lo que hay en la celda.
    pub editando: bool,
    pedir_foco: bool,
    pub mensaje: Option<(String, bool)>,
    confirmar_borrar: Option<PathBuf>,
    pub confirmar_cierre: bool,
    pub zoom: f32,
    /// Hay que correr la hoja hasta que se vea la celda elegida.
    mostrar_sel: bool,
    pub cuadricula: Cuadricula,
}

enum Act {
    Abrir(PathBuf),
    Nueva,
    Cerrar,
    Guardar,
    Deshacer,
    Rehacer,
    Escribir { seguir: bool },
    Cancelar,
    Elegir(u32, u32),
    Hoja(usize),
    Borrar(PathBuf),
}

impl GridState {
    pub fn new(docs_dir: PathBuf) -> Self {
        GridState {
            docs_dir,
            sesion: None,
            abierto: None,
            biblioteca: Vec::new(),
            mirada: false,
            sel: (0, 0),
            entrada: String::new(),
            editando: false,
            pedir_foco: false,
            mensaje: None,
            confirmar_borrar: None,
            confirmar_cierre: false,
            zoom: 1.3,
            mostrar_sel: false,
            cuadricula: Cuadricula { zona: Rect::NOTHING, corrida: egui::Vec2::ZERO, zoom: 1.0 },
        }
    }

    fn sesion(&mut self) -> &mut Session {
        self.sesion.get_or_insert_with(Session::new)
    }

    /// La carpeta de documentos lista, con un libro de ejemplo la primera vez.
    pub fn asegurar_ejemplos(&mut self) {
        if std::fs::create_dir_all(&self.docs_dir).is_err() {
            return;
        }
        let marca = artcraft::marca_de_ejemplos(&self.docs_dir, "gridcraft");
        if marca.exists() {
            return;
        }
        let destino = self.docs_dir.join("Presupuesto de ejemplo.xlsx");
        if !destino.exists() {
            if let Err(e) = escribir_ejemplo(&destino) {
                crate::plataforma::registrar(&format!("gridcraft: no se pudo crear el libro de ejemplo: {e}"));
            }
        }
        let _ = std::fs::write(&marca, "Libro de ejemplo creado\n");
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

    fn cerrar_todo(&mut self) {
        if let Some(s) = self.sesion.as_mut() {
            for i in (0..s.documents().len()).rev() {
                s.close_document(i);
            }
        }
        self.abierto = None;
        self.editando = false;
        self.confirmar_cierre = false;
    }

    /// Abre un libro con el motor de GridCraft.
    pub fn abrir(&mut self, path: &Path) -> Result<(), String> {
        self.cerrar_todo();
        let ruta = path.to_string_lossy().into_owned();
        let s = self.sesion();
        artcraft::protegido("abrir el libro", || s.execute_headless("file.open", json!({ "path": ruta })).map(|_| ()).map_err(|e| e.to_string()))??;
        let nombre = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Libro".into());
        // El motor dice si ese archivo se puede volver a escribir tal cual (un xls o un ods, no).
        let guardable = self.sesion().doc().map(|d| d.path.is_some()).unwrap_or(false);
        self.abierto = Some(Abierto { path: guardable.then(|| path.to_path_buf()), nombre });
        self.elegir(0, 0);
        self.mostrar_sel = true;
        Ok(())
    }

    /// Un libro nuevo, vacío. Se guarda en Documentos la primera vez que se toca «Guardar».
    pub fn nueva(&mut self) {
        self.cerrar_todo();
        self.sesion().new_workbook();
        self.abierto = Some(Abierto { path: None, nombre: "Hoja nueva".into() });
        self.elegir(0, 0);
        self.mostrar_sel = true;
    }

    pub fn cerrar(&mut self) {
        self.cerrar_todo();
    }

    pub fn sucio(&self) -> bool {
        self.sesion.as_ref().and_then(|s| s.active()).map(|d| d.is_dirty()).unwrap_or(false)
    }

    pub fn puede_deshacer(&self) -> bool {
        self.sesion.as_ref().is_some_and(|s| gridcraft_engine::cmd::can_undo(s).is_ok())
    }

    pub fn puede_rehacer(&self) -> bool {
        self.sesion.as_ref().is_some_and(|s| gridcraft_engine::cmd::can_redo(s).is_ok())
    }

    /// Los nombres de las hojas visibles, con su número dentro del libro.
    pub fn hojas(&self) -> Vec<(usize, String)> {
        let Some(d) = self.sesion.as_ref().and_then(|s| s.active()) else { return Vec::new() };
        d.wb.sheets.iter().enumerate().filter(|(_, sh)| sh.visibility == Visibility::Visible).map(|(i, sh)| (i, sh.name.clone())).collect()
    }

    pub fn hoja_activa(&self) -> usize {
        self.sesion.as_ref().and_then(|s| s.active()).map(|d| d.wb.active_sheet()).unwrap_or(0)
    }

    pub fn activar_hoja(&mut self, i: usize) -> Result<(), String> {
        self.sesion().execute("sheet.activate", json!({ "sheet": i })).map_err(|e| e.to_string())?;
        self.elegir(0, 0);
        self.mostrar_sel = true;
        Ok(())
    }

    /// Cuántos gráficos tiene la hoja activa.
    pub fn graficos(&self) -> usize {
        self.sesion.as_ref().and_then(|s| s.active()).and_then(|d| d.wb.active().map(|sh| sh.charts.len())).unwrap_or(0)
    }

    /// Qué formas arma el motor para el gráfico `i` de la hoja activa (a 420 × 260).
    pub fn formas_del_grafico(&self, i: usize) -> Option<FormasDeGrafico> {
        let d = self.sesion.as_ref()?.active()?;
        let grafico = d.wb.active()?.charts.get(i)?;
        let datos = gridcraft_chart::resolve(&d.wb, d.wb.active_sheet(), grafico);
        let formas = gridcraft_chart::render(grafico, &datos, 420.0, 260.0, &gridcraft_chart::ApproxMeasure);
        let mut resumen = FormasDeGrafico::default();
        for f in formas {
            match f {
                Prim::Rect { fill: Some(_), w, h, .. } if w < 200.0 && h < 250.0 => resumen.barras += 1,
                Prim::Text { text, .. } => resumen.textos.push(text),
                _ => {}
            }
        }
        Some(resumen)
    }

    /// Lo que la celda muestra (el resultado de su fórmula, con su formato de número).
    pub fn texto(&self, fila: u32, col: u32) -> String {
        let Some(d) = self.sesion.as_ref().and_then(|s| s.active()) else { return String::new() };
        let Some(sh) = d.wb.active() else { return String::new() };
        display::cell_text(&d.wb, sh, CellRef::new(fila, col))
    }

    /// Lo que se edita de la celda (su fórmula, o el valor tal como se escribió).
    pub fn texto_de_entrada(&self, fila: u32, col: u32) -> String {
        let Some(d) = self.sesion.as_ref().and_then(|s| s.active()) else { return String::new() };
        let Some(sh) = d.wb.active() else { return String::new() };
        let c = CellRef::new(fila, col);
        if display::formula_hidden(&d.wb, sh, c) {
            return String::new();
        }
        display::edit_text(&d.wb, sh, c)
    }

    /// Elige una celda y deja en la barra de entrada lo que tiene.
    pub fn elegir(&mut self, fila: u32, col: u32) {
        self.sel = (fila.min(MAX_ROWS - 1), col.min(MAX_COLS - 1));
        self.entrada = self.texto_de_entrada(self.sel.0, self.sel.1);
        self.editando = false;
    }

    /// Escribe en la celda elegida lo que hay en la barra de entrada.
    pub fn escribir(&mut self) -> Result<(), String> {
        let (fila, col) = self.sel;
        let celda = CellRef::new(fila, col).a1();
        let hoja = self.hoja_activa();
        let crudo = self.entrada.clone();
        let s = self.sesion();
        // Una fórmula se lee primero a la española (SUMA, punto y coma entre argumentos, coma
        // decimal), que es como se escribe aquí; si así no se entiende, se le pasa al motor tal
        // cual, en su escritura (inglés: SUM, coma entre argumentos).
        let texto = match crudo.starts_with('=').then(|| formula_desde_espanol(s, hoja, &crudo)).flatten() {
            Some(canonica) => canonica,
            None => como_lo_espera_el_motor(&crudo),
        };
        let r = s.execute("cell.set", json!({ "cell": celda, "input": texto })).map(|_| ()).map_err(|e| e.to_string());
        r.map_err(|e| format!("No se pudo escribir en {celda}: {e}"))?;
        self.elegir(fila, col);
        Ok(())
    }

    pub fn deshacer(&mut self) -> Result<(), String> {
        self.sesion().execute("edit.undo", json!({})).map_err(|e| e.to_string())?;
        self.elegir(self.sel.0, self.sel.1);
        Ok(())
    }

    pub fn rehacer(&mut self) -> Result<(), String> {
        self.sesion().execute("edit.redo", json!({})).map_err(|e| e.to_string())?;
        self.elegir(self.sel.0, self.sel.1);
        Ok(())
    }

    /// Guarda el libro. Uno nuevo, o uno que vino de un formato que GridCraft solo lee (xls,
    /// ods…), se guarda como xlsx en Documentos, sin tocar el original.
    pub fn guardar(&mut self) -> Result<PathBuf, String> {
        let Some(a) = self.abierto.as_ref() else { return Err("No hay un libro abierto".into()) };
        let de_hojas = a.path.as_ref().is_some_and(|p| artcraft::es_de_tipo(p, &["xlsx", "xlsm", "xltx"]));
        let destino = match &a.path {
            Some(p) if de_hojas => p.clone(),
            _ => {
                std::fs::create_dir_all(&self.docs_dir).map_err(|e| e.to_string())?;
                artcraft::ruta_libre(&self.docs_dir, &a.nombre, "xlsx")
            }
        };
        let ruta = destino.to_string_lossy().into_owned();
        self.sesion().execute_headless("file.saveAs", json!({ "path": ruta })).map_err(|e| e.to_string())?;
        if let Some(a) = self.abierto.as_mut() {
            a.nombre = destino.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            a.path = Some(destino.clone());
        }
        self.mirada = false;
        Ok(destino)
    }

    /// Qué celda hay bajo un punto de la pantalla (según el último fotograma dibujado).
    fn celda_en(&self, p: egui::Pos2) -> Option<(u32, u32)> {
        let g = self.cuadricula;
        if !g.zona.contains(p) || g.zoom <= 0.0 {
            return None;
        }
        let d = self.sesion.as_ref()?.active()?;
        let sh = d.wb.active()?;
        let (filas, cols) = lineas(sh);
        let x = ((p.x - g.zona.left() + g.corrida.x) / g.zoom) as f64;
        let y = ((p.y - g.zona.top() + g.corrida.y) / g.zoom) as f64;
        Some((filas.at(y), cols.at(x)))
    }

    /// Dónde está dibujada una celda en la pantalla (según el último fotograma).
    pub fn rect_de_celda(&self, fila: u32, col: u32) -> Option<Rect> {
        let g = self.cuadricula;
        let d = self.sesion.as_ref()?.active()?;
        let sh = d.wb.active()?;
        let (filas, cols) = lineas(sh);
        let min = pos2(
            g.zona.left() - g.corrida.x + cols.start(col) as f32 * g.zoom,
            g.zona.top() - g.corrida.y + filas.start(fila) as f32 * g.zoom,
        );
        Some(Rect::from_min_size(min, vec2(sh.col_width(col) * g.zoom, sh.row_height(fila) * g.zoom)))
    }
}

fn lineas(sh: &Sheet) -> (LineIndex, LineIndex) {
    (LineIndex::new(&sh.rows, sh.default_row_height, MAX_ROWS), LineIndex::new(&sh.cols, sh.default_col_width, MAX_COLS))
}

/// El motor lee los números a la manera inglesa (punto decimal). Aquí se escribe «12,5»: si lo
/// escrito es un número con coma decimal, se le pasa con punto. Lo demás va tal cual.
fn como_lo_espera_el_motor(texto: &str) -> String {
    let t = texto.trim();
    if t.starts_with('=') || t.matches(',').count() != 1 || t.contains('.') {
        return texto.to_string();
    }
    let con_punto = t.replace(',', ".");
    let numero = con_punto.strip_suffix('%').unwrap_or(&con_punto);
    if numero.parse::<f64>().is_ok_and(f64::is_finite) {
        con_punto
    } else {
        texto.to_string()
    }
}

/// Una fórmula escrita a la española («=SUMA(A1;2,5)»), pasada a como la guarda el motor.
fn formula_desde_espanol(s: &Session, hoja: usize, texto: &str) -> Option<String> {
    let d = s.active()?;
    let wb = &d.wb;
    let conocido = |n: &str| wb.name(n, hoja).is_some() || wb.table(n).is_some();
    let expr = formula::parse_closing_parens(texto, |t| formula::parse_input(t, FormulaLocale::Es, conocido)).ok()?;
    Some(format!("={}", formula::print(&expr)))
}

/// Escribe el libro de ejemplo con el propio motor.
fn escribir_ejemplo(destino: &Path) -> Result<(), String> {
    let mut s = Session::new();
    s.new_workbook();
    let e = |e: gridcraft_engine::EngineError| e.to_string();
    let filas = json!([
        ["Presupuesto del mes", null, null, null],
        [null, null, null, null],
        ["Concepto", "Previsto", "Gastado", "Diferencia"],
        ["Arriendo", 450000, 450000, "=B4-C4"],
        ["Comida", 220000, 241500, "=B5-C5"],
        ["Transporte", 60000, 48200, "=B6-C6"],
        ["Luz y agua", 55000, 61300, "=B7-C7"],
        ["Internet", 25000, 25000, "=B8-C8"],
        ["Otros", 40000, 18900, "=B9-C9"],
        ["Total", "=SUM(B4:B9)", "=SUM(C4:C9)", "=SUM(D4:D9)"],
        [null, null, null, null],
        ["Toca una celda y escribe arriba: un número, un texto o una fórmula como =SUMA(B4:B9).", null, null, null]
    ]);
    s.execute("range.setValues", json!({ "range": "A1", "values": filas })).map_err(e)?;
    for rango in ["A1", "A3:D3", "A10:D10"] {
        s.execute("home.bold", json!({ "range": rango, "on": true })).map_err(e)?;
    }
    s.execute("home.fillColor", json!({ "range": "A3:D3", "color": "#DDEBF7" })).map_err(e)?;
    s.execute("home.numberFormat", json!({ "range": "B4:D10", "code": "#,##0" })).map_err(e)?;
    s.execute("home.columnWidth", json!({ "cols": "A:A", "width": 130 })).map_err(e)?;
    s.execute("home.columnWidth", json!({ "cols": "B:D", "width": 90 })).map_err(e)?;
    s.execute("home.borders", json!({ "range": "A10:D10", "preset": "topDoubleBottom" })).map_err(e)?;
    s.execute("insert.chart", json!({ "range": "A3:C9", "type": "column", "title": "Previsto y gastado", "at": "F3", "width": 420, "height": 260 })).map_err(e)?;
    s.execute("sheet.rename", json!({ "name": "Presupuesto" })).map_err(e)?;
    s.execute("selection.set", json!({ "range": "A1" })).map_err(e)?;
    s.execute_headless("file.saveAs", json!({ "path": destino.to_string_lossy() })).map_err(e)?;
    Ok(())
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl OsApp {
    pub fn app_grid(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let st = &mut self.grid;
        if !st.mirada {
            st.mirar();
        }
        let mut acts: Vec<Act> = Vec::new();

        // ----- barra de herramientas -----
        let barra = Rect::from_min_size(content.min, vec2(content.width(), BARRA));
        ui.painter().rect_filled(barra, 0.0, pal.panel);
        ui.painter().line_segment([barra.left_bottom(), barra.right_bottom()], Stroke::new(1.0, pal.line));
        let w = artcraft::ancho_de_boton(ui, "Biblioteca");
        let r = Rect::from_min_size(pos2(barra.left() + 10.0, barra.top() + 8.0), vec2(w, BARRA - 16.0));
        if artcraft::boton(ui, r, "grid_biblioteca", "Biblioteca", true, st.abierto.is_none(), pal) && st.abierto.is_some() {
            if st.sucio() {
                st.confirmar_cierre = true;
            } else {
                acts.push(Act::Cerrar);
            }
        }
        if let Some(a) = &st.abierto {
            let mut der = Derecha::new(barra, barra.top());
            if der.boton(ui, "grid_guardar", "Guardar", st.sucio() || a.path.is_none(), false, pal) {
                acts.push(Act::Guardar);
            }
            if der.boton(ui, "grid_rehacer", "Rehacer", st.puede_rehacer(), false, pal) {
                acts.push(Act::Rehacer);
            }
            if der.boton(ui, "grid_deshacer", "Deshacer", st.puede_deshacer(), false, pal) {
                acts.push(Act::Deshacer);
            }
            let mut zoom = st.zoom;
            if der.boton(ui, "grid_mas", "+", zoom < 3.0, false, pal) {
                zoom = (zoom * 1.2).min(3.0);
            }
            let pct = der.hueco(56.0);
            ui.painter().text(pct.center(), Align2::CENTER_CENTER, format!("{:.0}%", zoom * 100.0), FontId::proportional(14.0), pal.text);
            if der.boton(ui, "grid_menos", "–", zoom > 0.6, false, pal) {
                zoom = (zoom / 1.2).max(0.6);
            }
            let sucio = if st.sucio() { " •" } else { "" };
            let titulo = format!("{}{sucio}", a.nombre);
            let x = r.right() + 18.0;
            let g = ui.painter().layout_no_wrap(titulo, FontId::proportional(15.0), pal.sub);
            if g.size().x <= der.borde() - 12.0 - x {
                ui.painter().galley(pos2(x, barra.center().y - g.size().y / 2.0), g, pal.sub);
            }
            st.zoom = zoom;
        }

        let body = Rect::from_min_max(pos2(content.left(), barra.bottom()), content.max);
        if self.grid.abierto.is_none() {
            let st = &mut self.grid;
            let como = Biblioteca {
                id: "grid",
                titulo: "Mis hojas de cálculo",
                detalle: format!("{} libros · motor GridCraft {VERSION}", st.biblioteca.len()),
                propio: Some("Hoja nueva"),
                vacia: "No hay hojas de cálculo. Crea una, o copia las tuyas a Documentos por USB.",
                color: VERDE,
                proporcion: 0.75,
            };
            match artcraft::biblioteca(ui, body, pal, &como, &st.biblioteca, None, &mut st.confirmar_borrar, &mut None) {
                Some(Pedido::Abrir(p)) => acts.push(Act::Abrir(p)),
                Some(Pedido::Borrar(p)) => acts.push(Act::Borrar(p)),
                Some(Pedido::Propio) => acts.push(Act::Nueva),
                Some(Pedido::Actualizar) => st.mirada = false,
                None => {}
            }
        } else {
            self.grid_hoja(ui, body, pal, &mut acts);
        }

        if self.grid.confirmar_cierre {
            match artcraft::pregunta(ui, content, pal, "grid_cierre", "Hay cambios sin guardar", "Si vuelves a la biblioteca sin guardar, se pierden.", &["Seguir aquí", "Salir sin guardar", "Guardar"]) {
                Some(0) => self.grid.confirmar_cierre = false,
                Some(1) => acts.push(Act::Cerrar),
                Some(_) => {
                    acts.push(Act::Guardar);
                    acts.push(Act::Cerrar);
                }
                None => {}
            }
        }
        artcraft::aviso(ui, content, &mut self.grid.mensaje, "grid");

        for a in acts {
            self.grid_hacer(a);
        }
    }

    fn grid_hacer(&mut self, a: Act) {
        let st = &mut self.grid;
        let decir = |st: &mut GridState, r: Result<Option<String>, String>| match r {
            Ok(None) => {}
            Ok(Some(m)) => st.mensaje = Some((m, false)),
            Err(e) => st.mensaje = Some((e, true)),
        };
        match a {
            Act::Abrir(p) => {
                let r = st.abrir(&p).map(|_| None).map_err(|e| format!("No se pudo abrir: {e}"));
                if r.is_ok() {
                    st.mensaje = None;
                }
                decir(st, r);
            }
            Act::Nueva => st.nueva(),
            Act::Cerrar => {
                // Si antes de cerrar se pidió guardar y falló, el libro se queda abierto.
                if !st.mensaje.as_ref().is_some_and(|(_, error)| *error) || !st.confirmar_cierre {
                    st.cerrar();
                }
                st.confirmar_cierre = false;
            }
            Act::Guardar => {
                let r = st.guardar().map(|p| Some(format!("Guardado «{}»", p.file_name().unwrap_or_default().to_string_lossy())));
                decir(st, r);
            }
            Act::Deshacer => {
                let r = st.deshacer().map(|_| None);
                decir(st, r);
            }
            Act::Rehacer => {
                let r = st.rehacer().map(|_| None);
                decir(st, r);
            }
            Act::Escribir { seguir } => match st.escribir() {
                Ok(()) => {
                    st.mensaje = None;
                    if seguir {
                        // Con la tecla Intro se sigue escribiendo en la celda de abajo.
                        st.elegir(st.sel.0 + 1, st.sel.1);
                        st.mostrar_sel = true;
                        st.pedir_foco = true;
                    }
                }
                Err(e) => {
                    st.pedir_foco = true;
                    st.mensaje = Some((e, true));
                }
            },
            Act::Cancelar => st.elegir(st.sel.0, st.sel.1),
            Act::Elegir(f, c) => {
                st.elegir(f, c);
                st.mostrar_sel = true;
            }
            Act::Hoja(i) => {
                let r = st.activar_hoja(i).map(|_| None);
                decir(st, r);
            }
            Act::Borrar(p) => {
                let r = std::fs::remove_file(&p).map(|_| Some("Libro borrado".to_string())).map_err(|e| e.to_string());
                st.mirada = false;
                decir(st, r);
            }
        }
    }

    /// El libro abierto: barra de entrada, cuadrícula y pestañas de las hojas.
    fn grid_hoja(&mut self, ui: &mut Ui, body: Rect, pal: Palette, acts: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let st = &mut self.grid;
        let p = ui.painter().clone();

        // ----- barra de entrada: la celda elegida y lo que tiene -----
        let fila_entrada = Rect::from_min_size(body.min, vec2(body.width(), ALTO_ENTRADA));
        p.rect_filled(fila_entrada, 0.0, pal.panel);
        p.line_segment([fila_entrada.left_bottom(), fila_entrada.right_bottom()], Stroke::new(1.0, pal.line));
        let nombre = Rect::from_min_size(fila_entrada.min + vec2(10.0, 7.0), vec2(74.0, ALTO_ENTRADA - 14.0));
        p.rect_filled(nombre, 8.0, pal.panel2);
        p.text(nombre.center(), Align2::CENTER_CENTER, CellRef::new(st.sel.0, st.sel.1).a1(), FontId::proportional(15.0), pal.text);
        let ancho_ok = artcraft::ancho_de_boton(ui, "Aceptar");
        let ancho_no = artcraft::ancho_de_boton(ui, "Cancelar");
        let botones = if st.editando { ancho_ok + ancho_no + 12.0 } else { 0.0 };
        let campo = Rect::from_min_max(pos2(nombre.right() + 10.0, nombre.top()), pos2(fila_entrada.right() - 10.0 - botones, nombre.bottom()));
        let id_campo = Id::unique("grid_entrada");
        let antes = st.entrada.clone();
        let resp = ui.put(
            campo,
            egui::TextEdit::singleline(&mut st.entrada).id(id_campo).font(FontId::proportional(16.0)).hint_text("Número, texto o fórmula (=SUMA(A1:A5))").desired_width(campo.width()),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Contenido de la celda"));
        if st.entrada != antes {
            st.editando = true;
        }
        if st.pedir_foco {
            st.pedir_foco = false;
            resp.request_focus();
            // Con todo lo que hay en la celda marcado: lo que se escriba lo reemplaza, y para
            // corregirlo basta tocar dentro del campo.
            if let Some(mut estado) = egui::TextEdit::load_state(ui.ctx(), id_campo) {
                let todo = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(st.entrada.chars().count()));
                estado.cursor.set_char_range(Some(todo));
                estado.store(ui.ctx(), id_campo);
            }
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            acts.push(Act::Escribir { seguir: true });
        } else if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            acts.push(Act::Cancelar);
        }
        if st.editando {
            let ok = Rect::from_min_size(pos2(fila_entrada.right() - 10.0 - ancho_ok, nombre.top()), vec2(ancho_ok, nombre.height()));
            let no = Rect::from_min_size(pos2(ok.left() - 6.0 - ancho_no, nombre.top()), vec2(ancho_no, nombre.height()));
            if artcraft::boton_nombrado(ui, ok, "grid_ok", "Aceptar", "Escribir en la celda", true, true, pal) {
                acts.push(Act::Escribir { seguir: false });
            }
            if artcraft::boton_nombrado(ui, no, "grid_no", "Cancelar", "Dejar la celda como estaba", true, false, pal) {
                acts.push(Act::Cancelar);
            }
        }

        // ----- pestañas de las hojas -----
        let fila_hojas = Rect::from_min_max(pos2(body.left(), body.bottom() - ALTO_HOJAS), body.max);
        p.rect_filled(fila_hojas, 0.0, pal.panel);
        p.line_segment([fila_hojas.left_top(), fila_hojas.right_top()], Stroke::new(1.0, pal.line));
        let hojas = st.hojas();
        let activa = st.hoja_activa();
        ui.scope_builder(UiBuilder::new().max_rect(fila_hojas.shrink2(vec2(8.0, 0.0))).id_salt("grid_hojas"), |ui| {
            egui::ScrollArea::horizontal().id_salt("grid_hojas_sa").auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (i, nombre) in &hojas {
                        let w = artcraft::ancho_de_boton(ui, nombre).max(60.0);
                        let (r, _) = ui.allocate_exact_size(vec2(w, ALTO_HOJAS - 12.0), Sense::hover());
                        if artcraft::boton(ui, r, ("grid_hoja", *i), nombre, true, *i == activa, pal) && *i != activa {
                            acts.push(Act::Hoja(*i));
                        }
                    }
                });
            });
        });

        // ----- la cuadrícula -----
        let zona_total = Rect::from_min_max(fila_entrada.left_bottom(), fila_hojas.right_top());
        let z = st.zoom;
        let enc_w = (46.0 * z).round();
        let enc_h = (22.0 * z).round();
        let zona = Rect::from_min_max(zona_total.min + vec2(enc_w, enc_h), zona_total.max);
        let Some(d) = st.sesion.as_ref().and_then(|s| s.active()) else { return };
        let wb = d.wb.clone();
        let Some(sh) = wb.active() else { return };
        let (filas, cols) = lineas(sh);
        let usado = sh.used_range();
        // La hoja no tiene fin: se ofrece lo usado más un margen, y más allá si la celda elegida está lejos.
        let ult_fila = (usado.map(|u| u.end.row).unwrap_or(0).max(st.sel.0) + 60).min(MAX_ROWS - 1);
        let ult_col = (usado.map(|u| u.end.col).unwrap_or(0).max(st.sel.1) + 12).min(MAX_COLS - 1);
        let total = vec2(cols.start(ult_col + 1) as f32 * z, filas.start(ult_fila + 1) as f32 * z);

        p.rect_filled(zona_total, 0.0, Color32::WHITE);
        let mut sa = egui::ScrollArea::both().id_salt(("grid_cuadricula", activa)).auto_shrink([false, false]);
        if st.mostrar_sel {
            st.mostrar_sel = false;
            // Corre la hoja lo justo para que la celda elegida quede a la vista.
            let antes = st.cuadricula.corrida;
            let (x0, y0) = (cols.start(st.sel.1) as f32 * z, filas.start(st.sel.0) as f32 * z);
            let (x1, y1) = (x0 + sh.col_width(st.sel.1) * z, y0 + sh.row_height(st.sel.0) * z);
            let x = if x0 < antes.x { x0 } else if x1 > antes.x + zona.width() { x1 - zona.width() } else { antes.x };
            let y = if y0 < antes.y { y0 } else if y1 > antes.y + zona.height() { y1 - zona.height() } else { antes.y };
            sa = sa.scroll_offset(vec2(x.max(0.0), y.max(0.0)));
        }
        let mut corrida = egui::Vec2::ZERO;
        let mut tocada: Option<(egui::Pos2, bool)> = None;
        let sel = st.sel;
        ui.scope_builder(UiBuilder::new().max_rect(zona).id_salt("grid_zona"), |ui| {
            sa.show_viewport(ui, |ui, vista| {
                let (todo, resp) = ui.allocate_exact_size(total, Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Table, true, "Cuadrícula"));
                corrida = vista.min.to_vec2();
                if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.double_clicked()) {
                    tocada = Some((pos, resp.double_clicked()));
                }
                let origen = todo.min;
                let pintor = ui.painter().with_clip_rect(zona);
                let f0 = filas.at((vista.top() / z) as f64);
                let f1 = filas.at((vista.bottom() / z) as f64).min(ult_fila);
                let c0 = cols.at((vista.left() / z) as f64);
                let c1 = cols.at((vista.right() / z) as f64).min(ult_col);
                let rect_de = |a: CellRef, b: CellRef| -> Rect {
                    Rect::from_min_max(
                        origen + vec2(cols.start(a.col) as f32 * z, filas.start(a.row) as f32 * z),
                        origen + vec2(cols.start(b.col + 1) as f32 * z, filas.start(b.row + 1) as f32 * z),
                    )
                };
                let raya = Stroke::new(1.0, Color32::from_gray(222));
                let visibles_f: Vec<u32> = filas.visible(f0, f1).collect();
                let visibles_c: Vec<u32> = cols.visible(c0, c1).collect();
                // Primero los fondos y las rayas; después los textos, que pueden pasar por encima
                // de las celdas vacías de al lado.
                let mut textos: Vec<(Rect, CellRef, bool)> = Vec::new();
                let mut con_borde: Vec<(Rect, CellRef)> = Vec::new();
                for &f in &visibles_f {
                    for &c in &visibles_c {
                        let celda = CellRef::new(f, c);
                        if sh.merge_at(celda).is_some() {
                            continue;
                        }
                        let r = rect_de(celda, celda);
                        if pintar_fondo(&pintor, &wb, sh, celda, r) {
                            con_borde.push((r, celda));
                        }
                        if sh.show_gridlines {
                            pintor.line_segment([r.right_top(), r.right_bottom()], raya);
                            pintor.line_segment([r.left_bottom(), r.right_bottom()], raya);
                        }
                        if sh.value_ref(celda).is_some_and(|v| !v.is_empty()) {
                            textos.push((r, celda, false));
                        }
                    }
                }
                let a_la_vista = RangeRef::new(CellRef::new(f0, c0), CellRef::new(f1, c1));
                for m in sh.merges.iter().filter(|m| m.start.row <= a_la_vista.end.row && m.end.row >= a_la_vista.start.row && m.start.col <= a_la_vista.end.col && m.end.col >= a_la_vista.start.col) {
                    let r = rect_de(m.start, m.end);
                    pintor.rect_filled(r, 0.0, Color32::WHITE);
                    if pintar_fondo(&pintor, &wb, sh, m.start, r) {
                        con_borde.push((r, m.start));
                    }
                    pintor.rect_stroke(r, 0.0, raya, StrokeKind::Inside);
                    textos.push((r, m.start, true));
                }
                // Los bordes van sobre las rayas de la cuadrícula y bajo el texto.
                for (r, celda) in con_borde {
                    pintar_bordes(&pintor, &wb, sh, celda, r, z);
                }
                for (r, celda, unida) in textos {
                    pintar_texto(&pintor, &wb, sh, celda, r, z, unida, c1, &|a, b| rect_de(a, b));
                }
                // Los gráficos de la hoja, cada uno anclado a su celda.
                for grafico in &sh.charts {
                    let a = &grafico.anchor;
                    let esquina = origen + vec2((cols.start(a.cell.col) as f32 + a.dx) * z, (filas.start(a.cell.row) as f32 + a.dy) * z);
                    let r = Rect::from_min_size(esquina, vec2(a.width * z, a.height * z));
                    if r.intersects(zona) && r.width() > 8.0 && r.height() > 8.0 {
                        pintar_grafico(&pintor, &wb, activa, grafico, r, z);
                    }
                }
                // La celda elegida.
                let elegida = CellRef::new(sel.0, sel.1);
                let r = match sh.merge_at(elegida) {
                    Some(m) => rect_de(m.start, m.end),
                    None => rect_de(elegida, elegida),
                };
                pintor.rect_stroke(r, 0.0, Stroke::new(2.5, VERDE), StrokeKind::Inside);
            });
        });

        // ----- encabezados de columnas y filas, fijos -----
        let fuente = FontId::proportional((12.0 * z).clamp(10.0, 18.0));
        let arriba = Rect::from_min_max(pos2(zona.left(), zona_total.top()), pos2(zona.right(), zona.top()));
        let lado = Rect::from_min_max(pos2(zona_total.left(), zona.top()), pos2(zona.left(), zona.bottom()));
        p.rect_filled(Rect::from_min_max(zona_total.min, pos2(zona_total.right(), zona.top())), 0.0, pal.panel2);
        p.rect_filled(lado, 0.0, pal.panel2);
        let c0 = cols.at((corrida.x / z) as f64);
        let c1 = cols.at(((corrida.x + zona.width()) / z) as f64).min(ult_col);
        let pc = p.with_clip_rect(arriba);
        for c in cols.visible(c0, c1) {
            let x0 = zona.left() - corrida.x + cols.start(c) as f32 * z;
            let x1 = zona.left() - corrida.x + cols.start(c + 1) as f32 * z;
            let r = Rect::from_min_max(pos2(x0, arriba.top()), pos2(x1, arriba.bottom()));
            let elegida = c == sel.1;
            if elegida {
                pc.rect_filled(r, 0.0, VERDE.gamma_multiply(0.35));
            }
            pc.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, pal.line));
            pc.text(r.center(), Align2::CENTER_CENTER, gridcraft_engine::core::addr::col_to_letters(c), fuente.clone(), if elegida { pal.text } else { pal.sub });
        }
        let f0 = filas.at((corrida.y / z) as f64);
        let f1 = filas.at(((corrida.y + zona.height()) / z) as f64).min(ult_fila);
        let pf = p.with_clip_rect(lado);
        for f in filas.visible(f0, f1) {
            let y0 = zona.top() - corrida.y + filas.start(f) as f32 * z;
            let y1 = zona.top() - corrida.y + filas.start(f + 1) as f32 * z;
            let r = Rect::from_min_max(pos2(lado.left(), y0), pos2(lado.right(), y1));
            let elegida = f == sel.0;
            if elegida {
                pf.rect_filled(r, 0.0, VERDE.gamma_multiply(0.35));
            }
            pf.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, pal.line));
            pf.text(r.center(), Align2::CENTER_CENTER, format!("{}", f + 1), fuente.clone(), if elegida { pal.text } else { pal.sub });
        }
        p.line_segment([arriba.left_bottom(), arriba.right_bottom()], Stroke::new(1.0, pal.line));
        p.line_segment([lado.right_top(), lado.right_bottom()], Stroke::new(1.0, pal.line));

        let st = &mut self.grid;
        st.cuadricula = Cuadricula { zona, corrida, zoom: z };
        if let Some((pos, doble)) = tocada {
            if let Some((f, c)) = st.celda_en(pos) {
                if st.editando {
                    // Tocar otra celda con algo a medio escribir lo escribe primero, como en
                    // cualquier hoja de cálculo.
                    acts.push(Act::Escribir { seguir: false });
                }
                acts.push(Act::Elegir(f, c));
                if doble {
                    st.pedir_foco = true;
                    ctx.request_repaint();
                }
            }
        }
    }

    /// Botón «Atrás» del sistema dentro de GridCraft. `false` si no queda nada que cerrar.
    pub fn grid_back(&mut self) -> bool {
        let st = &mut self.grid;
        if st.confirmar_cierre {
            st.confirmar_cierre = false;
        } else if st.abierto.is_none() {
            return false;
        } else if st.editando {
            st.elegir(st.sel.0, st.sel.1);
        } else if st.sucio() {
            st.confirmar_cierre = true;
        } else {
            st.cerrar();
        }
        true
    }

    /// Abre en GridCraft un libro elegido en otra app (Archivos).
    pub fn grid_abrir(&mut self, path: &Path) -> Result<(), String> {
        self.grid.abrir(path)
    }
}

/// Pinta el fondo de una celda, si tiene. Devuelve si además tiene algún borde.
fn pintar_fondo(pintor: &egui::Painter, wb: &Workbook, sh: &Sheet, celda: CellRef, r: Rect) -> bool {
    let estilo = wb.styles.get(sh.style_id(celda));
    if estilo.fill.pattern != PatternType::None {
        if let Some(c) = estilo.fill.fg.resolve(&wb.theme) {
            pintor.rect_filled(r, 0.0, rgb(c));
        }
    }
    let b = &estilo.borders;
    [&b.left, &b.right, &b.top, &b.bottom].iter().any(|l| l.style != BorderStyle::None)
}

/// Los cuatro bordes de una celda, cada uno con su grosor, su color y su trazo.
fn pintar_bordes(pintor: &egui::Painter, wb: &Workbook, sh: &Sheet, celda: CellRef, r: Rect, z: f32) {
    let b = &wb.styles.get(sh.style_id(celda)).borders;
    let lados: [(&BorderLine, egui::Pos2, egui::Pos2); 4] =
        [(&b.left, r.left_top(), r.left_bottom()), (&b.right, r.right_top(), r.right_bottom()), (&b.top, r.left_top(), r.right_top()), (&b.bottom, r.left_bottom(), r.right_bottom())];
    for (linea, desde, hasta) in lados {
        let (grosor, trazo): (f32, Option<(f32, f32)>) = match linea.style {
            BorderStyle::None => continue,
            BorderStyle::Hair => (0.6, None),
            BorderStyle::Thin => (1.0, None),
            BorderStyle::Medium => (2.0, None),
            BorderStyle::Thick | BorderStyle::Double => (3.0, None),
            BorderStyle::Dotted => (1.0, Some((1.5, 2.5))),
            BorderStyle::Dashed | BorderStyle::DashDot | BorderStyle::DashDotDot => (1.0, Some((5.0, 3.0))),
            BorderStyle::MediumDashed | BorderStyle::MediumDashDot | BorderStyle::MediumDashDotDot | BorderStyle::SlantDashDot => (2.0, Some((6.0, 3.0))),
        };
        let color = linea.color.resolve(&wb.theme).map(rgb).unwrap_or(Color32::from_gray(20));
        let pluma = Stroke::new((grosor * z.max(0.8)).max(1.0), color);
        match trazo {
            None if linea.style == BorderStyle::Double => {
                // Dos rayas finas con un claro entre ellas.
                let lado = if desde.x == hasta.x { vec2(1.2 * z, 0.0) } else { vec2(0.0, 1.2 * z) };
                let fina = Stroke::new(1.0, color);
                pintor.line_segment([desde - lado, hasta - lado], fina);
                pintor.line_segment([desde + lado, hasta + lado], fina);
            }
            None => {
                pintor.line_segment([desde, hasta], pluma);
            }
            Some((raya, claro)) => {
                pintor.extend(egui::Shape::dashed_line(&[desde, hasta], pluma, raya * z, claro * z));
            }
        }
    }
}

/// Mide los textos de un gráfico con las letras de verdad, para que el motor reparta bien el espacio.
struct Medida<'a>(&'a egui::Painter);

impl gridcraft_chart::Measure for Medida<'_> {
    fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let ancho = self.0.layout_no_wrap(text.to_string(), FontId::proportional(size.clamp(1.0, 200.0)), Color32::BLACK).size().x;
        if bold {
            ancho * 1.06
        } else {
            ancho
        }
    }
}

fn rgba(c: gridcraft_chart::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// Un gráfico del libro. El motor de GridCraft lee las series de las celdas y decide qué formas
/// van y dónde; aquí solo se pintan.
fn pintar_grafico(pintor: &egui::Painter, wb: &Workbook, hoja: usize, grafico: &gridcraft_chart::Chart, r: Rect, z: f32) {
    let formas = match artcraft::protegido("armar un gráfico", || {
        let datos = gridcraft_chart::resolve(wb, hoja, grafico);
        gridcraft_chart::render(grafico, &datos, r.width() / z, r.height() / z, &Medida(pintor))
    }) {
        Ok(f) => f,
        Err(_) => return,
    };
    let p = pintor.with_clip_rect(r.intersect(pintor.clip_rect()));
    p.rect_filled(r, 0.0, Color32::WHITE);
    let en = |x: f32, y: f32| pos2(r.left() + x * z, r.top() + y * z);
    let pluma = |s: &Option<(gridcraft_chart::Rgba, f32)>| s.map(|(c, w)| Stroke::new((w * z).max(0.5), rgba(c))).unwrap_or(Stroke::NONE);
    for forma in &formas {
        match forma {
            Prim::Rect { x, y, w, h, fill, stroke, radius } => {
                let rr = Rect::from_min_size(en(*x, *y), vec2(w * z, h * z));
                if let Some(c) = fill {
                    p.rect_filled(rr, radius * z, rgba(*c));
                }
                if stroke.is_some() {
                    p.rect_stroke(rr, radius * z, pluma(stroke), StrokeKind::Middle);
                }
            }
            Prim::Line { pts, color, width, dash } => {
                let puntos: Vec<egui::Pos2> = pts.iter().map(|q| en(q[0], q[1])).collect();
                let s = Stroke::new((width * z).max(0.5), rgba(*color));
                if *dash {
                    p.extend(egui::Shape::dashed_line(&puntos, s, 5.0 * z, 3.0 * z));
                } else {
                    p.add(egui::Shape::line(puntos, s));
                }
            }
            Prim::Polygon { pts, fill, stroke } => {
                let puntos: Vec<egui::Pos2> = pts.iter().map(|q| en(q[0], q[1])).collect();
                // Un área bajo una curva no es convexa: se pinta por triángulos.
                for t in triangulos(&puntos) {
                    p.add(egui::Shape::convex_polygon(t.to_vec(), rgba(*fill), Stroke::NONE));
                }
                if stroke.is_some() {
                    p.add(egui::Shape::closed_line(puntos, pluma(stroke)));
                }
            }
            Prim::Wedge { cx, cy, r_outer, r_inner, a0, a1, fill, stroke } => {
                // Un sector de torta, en tajadas delgadas (cada una sí es convexa). El ángulo 0
                // es hacia arriba y crece en el sentido del reloj.
                let punta = |radio: f32, a: f32| en(cx + radio * a.sin(), cy - radio * a.cos());
                let pasos = (((a1 - a0).abs() / 0.12).ceil() as usize).clamp(1, 120);
                let mut borde_fuera = Vec::with_capacity(pasos + 1);
                let mut borde_dentro = Vec::with_capacity(pasos + 1);
                for k in 0..=pasos {
                    let a = a0 + (a1 - a0) * k as f32 / pasos as f32;
                    borde_fuera.push(punta(*r_outer, a));
                    borde_dentro.push(punta(*r_inner, a));
                }
                for k in 0..pasos {
                    let tajada = vec![borde_dentro[k], borde_fuera[k], borde_fuera[k + 1], borde_dentro[k + 1]];
                    p.add(egui::Shape::convex_polygon(tajada, rgba(*fill), Stroke::NONE));
                }
                if stroke.is_some() {
                    let mut contorno = borde_fuera.clone();
                    contorno.extend(borde_dentro.iter().rev());
                    p.add(egui::Shape::closed_line(contorno, pluma(stroke)));
                }
            }
            Prim::Circle { cx, cy, r: radio, fill, stroke } => {
                if let Some(c) = fill {
                    p.circle_filled(en(*cx, *cy), radio * z, rgba(*c));
                }
                if stroke.is_some() {
                    p.circle_stroke(en(*cx, *cy), radio * z, pluma(stroke));
                }
            }
            Prim::Text { x, y, text, size, color, bold, align, valign, rotation } => {
                let g = p.layout_no_wrap(text.clone(), FontId::proportional((size * z).clamp(4.0, 120.0)), rgba(*color));
                let ax = match align {
                    gridcraft_chart::HAlign::Left => 0.0,
                    gridcraft_chart::HAlign::Center => 0.5,
                    gridcraft_chart::HAlign::Right => 1.0,
                };
                let ay = match valign {
                    gridcraft_chart::VAlign::Top => 0.0,
                    gridcraft_chart::VAlign::Middle => 0.5,
                    gridcraft_chart::VAlign::Bottom => 1.0,
                };
                let ancla = en(*x, *y);
                let corrido = vec2(-g.size().x * ax, -g.size().y * ay);
                let (sen, cos) = rotation.sin_cos();
                let girado = vec2(corrido.x * cos - corrido.y * sen, corrido.x * sen + corrido.y * cos);
                let mut forma = egui::epaint::TextShape::new(ancla + girado, g.clone(), rgba(*color));
                forma.angle = *rotation;
                p.add(forma.clone());
                if *bold {
                    // Las letras incrustadas no traen negrita: se imita repintando un poco corrido.
                    forma.pos += vec2(0.5 * z.max(1.0) * cos, 0.5 * z.max(1.0) * sen);
                    p.add(forma);
                }
            }
        }
    }
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(190)), StrokeKind::Inside);
}

/// Parte un polígono simple (convexo o no) en triángulos, cortando «orejas».
fn triangulos(puntos: &[egui::Pos2]) -> Vec<[egui::Pos2; 3]> {
    let mut indices: Vec<usize> = (0..puntos.len()).collect();
    // Sin el punto final repetido, si viene cerrado.
    if indices.len() > 1 && puntos[0] == puntos[puntos.len() - 1] {
        indices.pop();
    }
    let cruz = |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let area: f32 = (0..indices.len()).map(|i| { let (a, b) = (puntos[indices[i]], puntos[indices[(i + 1) % indices.len()]]); a.x * b.y - b.x * a.y }).sum();
    let giro = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut salida = Vec::new();
    let mut vueltas = 0;
    while indices.len() > 3 && vueltas < 10_000 {
        vueltas += 1;
        let n = indices.len();
        let mut cortada = false;
        for i in 0..n {
            let (a, b, c) = (puntos[indices[(i + n - 1) % n]], puntos[indices[i]], puntos[indices[(i + 1) % n]]);
            if cruz(a, b, c) * giro <= 0.0 {
                continue; // esta esquina entra hacia adentro: no es una oreja
            }
            // Ningún otro punto puede quedar dentro del triángulo.
            let dentro = indices.iter().any(|&j| {
                let q = puntos[j];
                q != a && q != b && q != c && cruz(a, b, q) * giro >= 0.0 && cruz(b, c, q) * giro >= 0.0 && cruz(c, a, q) * giro >= 0.0
            });
            if !dentro {
                salida.push([a, b, c]);
                indices.remove(i);
                cortada = true;
                break;
            }
        }
        if !cortada {
            break; // un polígono que se cruza a sí mismo: se pinta lo que se alcanzó
        }
    }
    if indices.len() == 3 {
        salida.push([puntos[indices[0]], puntos[indices[1]], puntos[indices[2]]]);
    }
    salida
}

/// El texto de una celda, con su tipo de letra, color y alineación. Un texto largo sigue por
/// encima de las celdas vacías de su derecha, como en cualquier hoja de cálculo.
#[allow(clippy::too_many_arguments)]
fn pintar_texto(
    pintor: &egui::Painter,
    wb: &gridcraft_engine::model::Workbook,
    sh: &Sheet,
    celda: CellRef,
    r: Rect,
    z: f32,
    unida: bool,
    ultima_col: u32,
    rect_de: &dyn Fn(CellRef, CellRef) -> Rect,
) {
    let texto = display::cell_text(wb, sh, celda);
    if texto.is_empty() {
        return;
    }
    let estilo = wb.styles.get(sh.style_id(celda));
    let color = estilo.font.color.resolve(&wb.theme).map(rgb).unwrap_or(Color32::from_gray(20));
    let puntos = if estilo.font.size > 0.0 { estilo.font.size } else { 11.0 };
    // El tamaño viene en puntos de imprenta; la hoja se mide en píxeles de 96 por pulgada.
    let fuente = FontId::proportional((puntos * 96.0 / 72.0 * z * 0.92).clamp(6.0, 96.0));
    let valor = sh.value_ref(celda);
    let es_numero = matches!(valor, Some(Value::Number(_)));
    let al_centro = matches!(valor, Some(Value::Bool(_)) | Some(Value::Error(_)));
    let alinear = match estilo.align.h {
        HAlign::Left => Align2::LEFT_CENTER,
        HAlign::Center | HAlign::CenterAcross => Align2::CENTER_CENTER,
        HAlign::Right => Align2::RIGHT_CENTER,
        _ if es_numero => Align2::RIGHT_CENTER,
        _ if al_centro => Align2::CENTER_CENTER,
        _ => Align2::LEFT_CENTER,
    };
    let margen = 3.0 * z;
    let ajustar = estilo.align.wrap || unida;
    let ancho = if ajustar { (r.width() - 2.0 * margen).max(4.0) } else { f32::INFINITY };
    let mut trabajo = egui::text::LayoutJob::simple(texto, fuente, color, ancho);
    trabajo.halign = alinear.x();
    let g = pintor.layout_job(trabajo);
    let mut recorte = r;
    if !ajustar && !es_numero && alinear == Align2::LEFT_CENTER && g.size().x + 2.0 * margen > r.width() {
        // Se extiende por las celdas vacías de la derecha.
        let mut c = celda.col;
        while c < ultima_col && recorte.right() < r.left() + g.size().x + 2.0 * margen {
            let vecina = CellRef::new(celda.row, c + 1);
            if sh.value_ref(vecina).is_some_and(|v| !v.is_empty()) || sh.merge_at(vecina).is_some() {
                break;
            }
            c += 1;
            recorte = recorte.union(rect_de(vecina, vecina));
        }
    } else if es_numero && g.size().x + margen > r.width() {
        // Un número que no cabe no se muestra cortado (se leería otro número).
        pintor.with_clip_rect(r.intersect(pintor.clip_rect())).text(r.center(), Align2::CENTER_CENTER, "####", FontId::proportional(12.0 * z), color);
        return;
    }
    let x = match alinear.x() {
        egui::Align::Min => r.left() + margen,
        egui::Align::Center => r.center().x,
        egui::Align::Max => r.right() - margen,
    };
    let y = if ajustar && g.size().y > r.height() { r.top() + 1.0 } else { r.center().y - g.size().y / 2.0 };
    let pintor = pintor.with_clip_rect(recorte.intersect(pintor.clip_rect()));
    pintor.galley(pos2(x, y), g.clone(), color);
    if estilo.font.bold {
        // Las letras incrustadas no traen negrita: se imita repintando un poco corrido.
        pintor.galley(pos2(x + 0.6 * z.max(1.0), y), g, color);
    }
}
