//! Gestor de apps de Óxido OS: ver, instalar, desinstalar, abrir, detener y borrar datos de
//! las apps. Lo instalado se guarda en la carpeta de datos del sistema y sobrevive al reinicio.

use crate::apps::{card, heading};
use crate::{app_icon, labeled, AppId, OsApp, Palette};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Rect, RichText, Sense, Stroke, Ui, UiBuilder};
use std::path::{Path, PathBuf};

/// Tiempo que tarda una instalación (segundos): copiar y preparar la app.
pub const INSTALL_SECS: f64 = 1.6;
/// Almacenamiento interno del equipo, según su perfil (32 GB si no lo dice).
pub fn storage_gb() -> f32 {
    let gb = crate::perfil::actual().almacenamiento_gb;
    if gb > 0.0 {
        gb
    } else {
        32.0
    }
}
/// Lo que ocupa el propio sistema (estimado).
pub const SYSTEM_GB: f32 = 6.4;

pub struct AppMeta {
    pub version: String,
    pub size_mb: f32,
    pub developer: &'static str,
    pub category: &'static str,
    pub summary: &'static str,
    pub description: &'static str,
    pub permissions: &'static [&'static str],
    /// Las apps del sistema no se pueden desinstalar.
    pub system: bool,
}

pub fn meta(id: AppId) -> AppMeta {
    let m = |version: &str, size_mb, developer, category, summary, description, permissions, system| AppMeta {
        version: version.to_string(),
        size_mb,
        developer,
        category,
        summary,
        description,
        permissions,
        system,
    };
    match id {
        AppId::Settings => m("0.1.0", 4.2, "Óxido OS", "Sistema", "Conexiones, pantalla y batería", "Ajustes del sistema: Wi-Fi, Bluetooth, brillo, modo oscuro, fondo de pantalla, batería y datos de la tablet.", &["Cambiar ajustes del sistema", "Ver el estado de la red"], true),
        AppId::Files => m("0.1.0", 3.1, "Óxido OS", "Sistema", "Carpetas y archivos de la tablet", "Explora las carpetas del sistema, abre y edita archivos de texto, crea carpetas y borra lo que no necesites.", &["Leer y escribir el almacenamiento"], true),
        AppId::Terminal => m("0.1.0", 2.4, "Óxido OS", "Sistema", "Línea de comandos de Óxido", "Una consola con sus propios comandos: archivos, procesos, memoria, abrir, instalar y desinstalar apps.", &["Leer y escribir el almacenamiento", "Abrir otras apps", "Instalar y quitar apps"], true),
        AppId::Store => m("0.1.0", 2.9, "Óxido OS", "Sistema", "Instala, quita y gestiona apps", "Gestiona las apps de la tablet: instala las disponibles, desinstala las que no uses, detén las abiertas, borra sus datos y mira cuánto espacio ocupan.", &["Instalar y quitar apps", "Detener apps"], true),
        AppId::Notes => m("0.1.0", 1.8, "Óxido OS", "Productividad", "Apunta ideas y listas", "Notas rápidas con título y texto. La primera nota aparece en el escritorio.", &["Guardar datos propios"], false),
        AppId::Paint => m("0.1.0", 3.6, "Óxido OS", "Creatividad", "Dibuja con el dedo", "Lienzo para dibujar con el dedo, con colores, grosor de trazo y deshacer.", &["Guardar datos propios"], false),
        AppId::Calc => m("0.1.0", 1.2, "Óxido OS", "Utilidades", "Cuentas rápidas", "Calculadora básica con suma, resta, multiplicación, división y porcentaje.", &[], false),
        AppId::Monitor => m("0.1.0", 2.0, "Óxido OS", "Utilidades", "Procesador, memoria y batería", "Mira en tiempo real el uso de los 8 núcleos, la memoria y las apps abiertas.", &["Ver las apps en uso"], false),
        AppId::Guide => m("0.3.0", 1.5, "Óxido OS", "Ayuda", "Pasos para llevar Óxido OS a la tablet", "Guía paso a paso para pasar este sistema a tu Galaxy Tab A 10.1 (SM-T510) con LineageOS.", &[], false),
        AppId::Music => m(
            "0.1.0",
            6.5,
            "Óxido OS",
            "Multimedia",
            "Escucha tu música",
            "Reproductor de música hecho en Rust: lee MP3, FLAC, OGG, WAV y AAC/M4A con Symphonia y suena con Rodio. Tiene lista de canciones, aleatorio, repetir, barra para saltar, volumen, y sigue sonando con la app en segundo plano. Trae tres canciones de ejemplo y puede copiar música de la computadora.",
            &["Reproducir sonido", "Leer y escribir la música", "Traer música de la computadora"],
            false,
        ),
        AppId::Second => m(
            "0.1.0",
            0.3,
            "Óxido OS",
            "Utilidades",
            "La tablet como otro monitor",
            "Convierte la tablet en una pantalla más de un computador con Linux, por el cable USB: se le arrastran ventanas como a cualquier monitor y los toques mueven su puntero. En el computador tiene que estar corriendo el programa que la atiende (scripts/segunda_pantalla.py --esperar, del código de Óxido OS). Para volver, se toca con tres dedos.",
            &["Mostrar la pantalla de un computador", "Mandarle los toques"],
            false,
        ),
        AppId::Photos => m(
            "0.1.0",
            1.4,
            "Óxido OS",
            "Multimedia",
            "Mira tus fotos",
            "Visor de imágenes hecho en Rust: muestra las fotos de la carpeta Fotos (JPEG, PNG, GIF, WebP y BMP) en una cuadrícula y cada una en grande. Se pasa de una a otra deslizando, se acerca con dos dedos o con dos toques, se gira y se ve a pantalla completa. Las fotos de cámara salen derechas. Trae dos imágenes de ejemplo.",
            &["Leer las fotos"],
            false,
        ),
        AppId::Video => m(
            "0.1.0",
            1.9,
            "Óxido OS",
            "Multimedia",
            "Mira tus videos",
            "Reproductor de video hecho en Rust: abre archivos MP4 (también .m4v y .mov) y MKV con video H.264 o HEVC. En la tablet las imágenes las decodifica el chip de video, sin gastar procesador. Tiene pausa, barra para saltar, diez segundos atrás o adelante y pantalla completa, y recuerda dónde quedó cada video. Trae un video de ejemplo.",
            &["Reproducir sonido", "Leer los videos"],
            false,
        ),
        AppId::Pdf => m(
            crate::version_de_pdfcraft(),
            38.0,
            "ArtCraft",
            "Documentos",
            "Lee, busca y organiza PDF",
            "El taller de PDF hecho en Rust. Lee documentos con zoom y miniaturas, busca texto, navega por marcadores, gira, borra, mueve y duplica páginas, combina PDF y extrae páginas a un documento nuevo, con deshacer y rehacer. Funciona con el motor real de PDFCraft.",
            &["Leer y escribir documentos", "Traer PDF de la computadora"],
            false,
        ),
        AppId::Grid => m(
            crate::version_de_artcraft(id),
            24.0,
            "ArtCraft",
            "Documentos",
            "Hojas de cálculo",
            "La hoja de cálculo hecha en Rust. Abre libros de Excel (xlsx, xls), de LibreOffice (ods) y archivos csv; calcula sus fórmulas, deja escribir números, textos y fórmulas en las celdas, deshace, rehace y guarda como xlsx. Funciona con el motor real de GridCraft.",
            &["Leer y escribir documentos"],
            false,
        ),
        AppId::Word => m(
            crate::version_de_artcraft(id),
            22.0,
            "ArtCraft",
            "Documentos",
            "Lee documentos de texto",
            "Lector de documentos hecho en Rust. Abre documentos de Word (docx, doc), de LibreOffice (odt), rtf, Markdown, HTML y texto; los pagina y los muestra como se imprimirían, con zoom, miniaturas, esquema de títulos y búsqueda. Funciona con el motor real de WordCraft.",
            &["Leer documentos"],
            false,
        ),
        AppId::Deck => m(
            crate::version_de_artcraft(id),
            20.0,
            "ArtCraft",
            "Documentos",
            "Mira y presenta diapositivas",
            "Visor de presentaciones hecho en Rust. Abre presentaciones de PowerPoint (pptx, ppt) y de DeckCraft, muestra sus diapositivas con las notas del orador y las presenta a pantalla completa, paso a paso. Funciona con el motor real de DeckCraft.",
            &["Leer documentos"],
            false,
        ),
    }
}

/// Instalación en curso.
pub struct Install {
    pub id: AppId,
    pub start: f64,
}

pub struct StoreState {
    pub tab: usize,
    pub detail: Option<AppId>,
    pub installing: Vec<Install>,
    pub confirm_uninstall: Option<AppId>,
    pub confirm_clear: Option<AppId>,
    pub query: String,
}

impl StoreState {
    pub fn new() -> Self {
        StoreState { tab: 0, detail: None, installing: Vec::new(), confirm_uninstall: None, confirm_clear: None, query: String::new() }
    }
}

/// Apps instaladas al estrenar el sistema: todas las que trae esta compilación.
pub fn default_installed() -> Vec<AppId> {
    AppId::ALL.to_vec()
}

fn list_path(data: &Path) -> PathBuf {
    data.join("apps-instaladas.txt")
}

fn known_path(data: &Path) -> PathBuf {
    data.join("apps-conocidas.txt")
}

/// Apps que llegaron con una actualización del sistema: en una tablet que ya estaba en uso
/// aparecen instaladas, igual que en una recién estrenada.
const ADDED_LATER: [AppId; 7] = [AppId::Music, AppId::Grid, AppId::Word, AppId::Deck, AppId::Video, AppId::Photos, AppId::Second];

pub fn load_installed(data: &Path) -> Vec<AppId> {
    let Ok(text) = std::fs::read_to_string(list_path(data)) else { return default_installed() };
    let mut list: Vec<AppId> = text.lines().filter_map(|l| AppId::from_name(l.trim())).collect();
    let known: Vec<AppId> = match std::fs::read_to_string(known_path(data)) {
        Ok(k) => k.lines().filter_map(|l| AppId::from_name(l.trim())).collect(),
        Err(_) => AppId::ALL.iter().copied().filter(|a| !ADDED_LATER.contains(a)).collect(),
    };
    for &id in AppId::ALL {
        if (meta(id).system || !known.contains(&id)) && !list.contains(&id) {
            list.push(id);
        }
    }
    list.sort_by_key(|a| AppId::ALL.iter().position(|b| b == a));
    list
}

pub fn save_installed(data: &Path, list: &[AppId]) {
    if std::fs::create_dir_all(data).is_ok() {
        let text: String = list.iter().map(|a| format!("{}\n", a.key())).collect();
        let _ = std::fs::write(list_path(data), text);
        let known: String = AppId::ALL.iter().map(|a| format!("{}\n", a.key())).collect();
        let _ = std::fs::write(known_path(data), known);
    }
}

fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p).map(|rd| rd.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()).unwrap_or(0)
}

impl OsApp {
    pub fn is_installed(&self, id: AppId) -> bool {
        self.installed.contains(&id)
    }

    pub fn install_progress(&self, id: AppId, now: f64) -> Option<f32> {
        self.store.installing.iter().find(|i| i.id == id).map(|i| ((now - i.start) / INSTALL_SECS).clamp(0.0, 1.0) as f32)
    }

    pub fn begin_install(&mut self, id: AppId, now: f64) -> Result<(), String> {
        if self.is_installed(id) {
            return Err(format!("{} ya está instalada", id.name()));
        }
        if self.store.installing.iter().any(|i| i.id == id) {
            return Err(format!("{} se está instalando", id.name()));
        }
        self.store.installing.push(Install { id, start: now });
        Ok(())
    }

    /// Termina las instalaciones que ya acabaron. Devuelve las apps recién instaladas.
    pub fn tick_installs(&mut self, now: f64) -> Vec<AppId> {
        let done: Vec<AppId> = self.store.installing.iter().filter(|i| now - i.start >= INSTALL_SECS).map(|i| i.id).collect();
        self.store.installing.retain(|i| now - i.start < INSTALL_SECS);
        for id in &done {
            if !self.installed.contains(id) {
                self.installed.push(*id);
            }
        }
        if !done.is_empty() {
            self.installed.sort_by_key(|a| AppId::ALL.iter().position(|b| b == a));
            save_installed(&self.data_dir, &self.installed);
        }
        done
    }

    pub fn uninstall(&mut self, id: AppId) -> Result<(), String> {
        if meta(id).system {
            return Err(format!("{} es parte del sistema y no se puede desinstalar", id.name()));
        }
        if !self.is_installed(id) {
            return Err(format!("{} no está instalada", id.name()));
        }
        self.close_app(id);
        self.clear_app_data(id);
        self.installed.retain(|a| *a != id);
        save_installed(&self.data_dir, &self.installed);
        Ok(())
    }

    /// Devuelve la app a como estaba recién instalada (los documentos de PDFCraft se conservan).
    pub fn clear_app_data(&mut self, id: AppId) {
        match id {
            AppId::Notes => {
                self.notes.clear();
                self.sel_note = 0;
            }
            AppId::Paint => self.paint.strokes.clear(),
            AppId::Calc => {
                self.calc.display = "0".into();
                self.calc.acc = None;
                self.calc.op = None;
                self.calc.fresh = true;
            }
            AppId::Terminal => self.term = crate::shell::Terminal::new(),
            AppId::Music => {
                self.music.stop();
                let dir = self.music.dir.clone();
                self.music = crate::music::MusicState::new(dir);
            }
            #[cfg(feature = "pdfcraft")]
            AppId::Pdf => {
                let dir = self.pdf.docs_dir.clone();
                self.pdf = crate::pdfapp::PdfState::new(dir);
            }
            AppId::Guide => {
                self.guide_step = 1;
                self.guide_done = (0..crate::guide::STEPS.len()).map(|i| i == 2 || i == 3).collect();
            }
            _ => {}
        }
    }

    pub fn apps_storage_mb(&self) -> f32 {
        self.installed.iter().map(|a| meta(*a).size_mb).sum()
    }

    pub fn docs_bytes(&self) -> u64 {
        dir_size(&self.carpeta_documentos())
    }

    // ---------------- la app ----------------
    pub fn app_store(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let now = ui.ctx().input(|i| i.time);
        if !self.store.installing.is_empty() {
            ui.ctx().request_repaint();
        }
        if let Some(id) = self.store.detail {
            self.store_detail(ui, content, pal, id, now);
            return;
        }
        // Pestañas.
        // Con Android debajo hay una pestaña más: sus apps, que Óxido OS puede abrir.
        let externas: Option<Vec<crate::plataforma::AppExterna>> = self.equipo.apps_externas().map(|l| l.to_vec());
        let tabs: &[&str] = if externas.is_some() { &["Instaladas", "Disponibles", "Almacenamiento", "Android"] } else { &["Instaladas", "Disponibles", "Almacenamiento"] };
        if self.store.tab >= tabs.len() {
            self.store.tab = 0;
        }
        let bar = Rect::from_min_size(content.min, vec2(content.width(), 56.0));
        ui.painter().rect_filled(bar, 0.0, pal.panel);
        ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, pal.line));
        let available: Vec<AppId> = AppId::ALL.iter().copied().filter(|a| !self.is_installed(*a)).collect();
        for (i, t) in tabs.iter().enumerate() {
            let label = if i == 1 && !available.is_empty() { format!("{t} ({})", available.len()) } else { t.to_string() };
            let paso = ((bar.width() - 40.0) / tabs.len() as f32).min(190.0);
            let r = Rect::from_min_size(pos2(bar.left() + 20.0 + i as f32 * paso, bar.top() + 8.0), vec2(paso - 10.0, 40.0));
            let resp = labeled(ui, r, Id::unique(("store_tab", i)), Sense::click(), t.to_string());
            let on = self.store.tab == i;
            ui.painter().rect_filled(r, 20.0, if on { pal.accent } else if resp.hovered() { pal.panel2 } else { Color32::TRANSPARENT });
            ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(15.5), if on { Color32::WHITE } else { pal.text });
            if resp.clicked() {
                self.store.tab = i;
            }
        }
        let body = Rect::from_min_max(pos2(content.left(), bar.bottom()), content.max).shrink2(vec2(28.0, 16.0));
        let mut open_detail = None;
        let mut actions: Vec<(AppId, &'static str)> = Vec::new();
        let mut abrir_externa: Option<crate::plataforma::AppExterna> = None;
        let mut releer = false;
        ui.scope_builder(UiBuilder::new().max_rect(body).id_salt(("store_body", self.store.tab)), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(body.width() - 12.0);
                match self.store.tab {
                    0 => {
                        // Primero las que se pueden quitar, las del sistema al final.
                        let mut list: Vec<AppId> = self.installed.clone();
                        list.sort_by_key(|a| meta(*a).system);
                        ui.label(RichText::new(format!("{} apps instaladas · {:.0} MB", list.len(), self.apps_storage_mb())).size(14.0).color(pal.sub));
                        ui.add_space(4.0);
                        for id in list {
                            let m = meta(id);
                            let running = self.open.contains(&id);
                            let status = if running { "Abierta".to_string() } else if m.system { "Sistema".to_string() } else { String::new() };
                            let confirming = self.store.confirm_uninstall == Some(id);
                            let btns: &[&'static str] = if m.system {
                                &["Abrir"]
                            } else if confirming {
                                &["Abrir", "Sí, desinstalar"]
                            } else {
                                &["Abrir", "Desinstalar"]
                            };
                            if let Some(a) = app_row(ui, pal, id, &m, &status, btns, None, &mut open_detail) {
                                actions.push((id, a));
                            }
                        }
                    }
                    1 => {
                        if available.is_empty() {
                            ui.add_space(30.0);
                            ui.label(RichText::new("Todas las apps disponibles ya están instaladas.").size(17.0).color(pal.sub));
                            ui.label(RichText::new("Desinstala alguna desde «Instaladas» y aparecerá aquí.").size(14.0).color(pal.sub));
                        }
                        for id in available.clone() {
                            let m = meta(id);
                            let prog = self.install_progress(id, now);
                            let status = match prog {
                                Some(p) if p < 0.5 => "Preparando…".to_string(),
                                Some(_) => "Instalando…".to_string(),
                                None => format!("{:.1} MB", m.size_mb),
                            };
                            let btns: &[&'static str] = if prog.is_some() { &[] } else { &["Instalar"] };
                            if let Some(a) = app_row(ui, pal, id, &m, &status, btns, prog, &mut open_detail) {
                                actions.push((id, a));
                            }
                        }
                    }
                    2 => self.store_storage(ui, pal),
                    _ => {
                        let lista = externas.as_deref().unwrap_or(&[]);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{} apps de Android en esta tablet", lista.len())).size(14.0).color(pal.sub));
                            if ui.button("Actualizar lista").clicked() {
                                releer = true;
                            }
                        });
                        ui.label(RichText::new("Se abren en Android; el botón Inicio de Android vuelve a Óxido OS.").size(13.0).color(pal.sub));
                        ui.add_space(4.0);
                        for app in lista {
                            if fila_externa(ui, pal, app) {
                                abrir_externa = Some(app.clone());
                            }
                        }
                    }
                }
            });
        });
        if let Some(id) = open_detail {
            self.store.detail = Some(id);
            self.store.confirm_uninstall = None;
            self.store.confirm_clear = None;
        }
        let ctx = ui.ctx().clone();
        for (id, a) in actions {
            self.store_action(&ctx, id, a, now);
        }
        if releer {
            self.equipo.actualizar_apps();
        }
        if let Some(app) = abrir_externa {
            if !self.equipo.abrir_externa(&app.id) {
                self.notify(&ctx, format!("No se pudo abrir {}", app.nombre));
            }
        }
    }

    fn store_action(&mut self, ctx: &egui::Context, id: AppId, a: &str, now: f64) {
        match a {
            "Abrir" => self.open_app(id),
            "Instalar" => {
                if let Err(e) = self.begin_install(id, now) {
                    self.notify(ctx, e);
                }
            }
            "Desinstalar" | "Sí, desinstalar" => {
                if self.store.confirm_uninstall == Some(id) {
                    self.store.confirm_uninstall = None;
                    match self.uninstall(id) {
                        Ok(()) => self.notify(ctx, format!("{} desinstalada", id.name())),
                        Err(e) => self.notify(ctx, e),
                    }
                } else {
                    self.store.confirm_uninstall = Some(id);
                }
            }
            "Detener" => {
                self.close_app(id);
                self.notify(ctx, format!("{} detenida", id.name()));
            }
            "Borrar datos" => {
                if self.store.confirm_clear == Some(id) {
                    self.store.confirm_clear = None;
                    self.close_app(id);
                    self.clear_app_data(id);
                    self.notify(ctx, format!("Datos de {} borrados", id.name()));
                } else {
                    self.store.confirm_clear = Some(id);
                }
            }
            _ => {}
        }
    }

    fn store_storage(&mut self, ui: &mut Ui, pal: Palette) {
        heading(ui, pal, "Almacenamiento");
        let apps_gb = self.apps_storage_mb() / 1024.0;
        let docs_gb = self.docs_bytes() as f32 / (1u64 << 30) as f32;
        let used = SYSTEM_GB + apps_gb + docs_gb;
        card(ui, pal, |ui| {
            ui.label(RichText::new(format!("{used:.1} GB usados de {:.0} GB", storage_gb())).size(26.0).strong().color(pal.text));
            ui.label(RichText::new(format!("Quedan {:.1} GB libres", storage_gb() - used)).size(14.0).color(pal.sub));
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, 11.0, pal.panel2);
            let parts = [(SYSTEM_GB, Color32::from_rgb(120, 130, 150)), (apps_gb, pal.accent), (docs_gb.max(0.02), Color32::from_rgb(90, 170, 255))];
            let mut x = r.left();
            for (gb, col) in parts {
                let w = r.width() * gb / storage_gb();
                p.rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2(w.max(3.0), r.height())), 4.0, col);
                x += w;
            }
            ui.add_space(8.0);
            for (name, gb, col) in [("Sistema", SYSTEM_GB, Color32::from_rgb(120, 130, 150)), ("Apps", apps_gb, pal.accent), ("Documentos PDF", docs_gb, Color32::from_rgb(90, 170, 255))] {
                ui.horizontal(|ui| {
                    let (d, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    ui.painter().circle_filled(d.center(), 6.0, col);
                    let size = if gb < 0.1 { format!("{:.0} MB", gb * 1024.0) } else { format!("{gb:.2} GB") };
                    ui.label(RichText::new(format!("{name}   {size}")).size(15.0).color(pal.text));
                });
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Lo que más ocupa").size(15.0).strong().color(pal.text));
        let mut list = self.installed.clone();
        list.sort_by(|a, b| meta(*b).size_mb.total_cmp(&meta(*a).size_mb));
        for id in list.into_iter().take(5) {
            let m = meta(id);
            card(ui, pal, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                    app_icon(ui.painter(), r, id);
                    ui.label(RichText::new(id.name()).size(15.0).color(pal.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{:.1} MB", m.size_mb)).size(14.0).color(pal.sub));
                    });
                });
            });
        }
        ui.label(RichText::new("Tamaños estimados; el total es el que dice el perfil de este equipo.").size(12.5).color(pal.sub));
    }

    fn store_detail(&mut self, ui: &mut Ui, content: Rect, pal: Palette, id: AppId, now: f64) {
        let m = meta(id);
        let installed = self.is_installed(id);
        let running = self.open.contains(&id);
        let prog = self.install_progress(id, now);
        let mut act: Option<&'static str> = None;
        let mut back = false;
        let inner = content.shrink2(vec2(28.0, 16.0));
        ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt(("store_detail", id as u8)), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(inner.width() - 12.0);
                if ui.button(RichText::new("‹ Volver a la lista").size(15.0)).clicked() {
                    back = true;
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                    app_icon(ui.painter(), r, id);
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(id.name()).size(28.0).strong().color(pal.text));
                        ui.label(RichText::new(format!("{} · {}", m.developer, m.category)).size(14.0).color(pal.sub));
                        ui.label(RichText::new(m.summary).size(15.0).color(pal.text));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let big = |t: &str| RichText::new(t.to_string()).size(16.0);
                            if let Some(p) = prog {
                                ui.add(egui::ProgressBar::new(p).desired_width(260.0).text(if p < 0.5 { "Preparando…" } else { "Instalando…" }));
                            } else if installed {
                                if ui.add(egui::Button::new(big("Abrir").color(Color32::WHITE)).fill(pal.accent)).clicked() {
                                    act = Some("Abrir");
                                }
                                if running && ui.button(big("Detener")).clicked() {
                                    act = Some("Detener");
                                }
                                if !m.system {
                                    let t = if self.store.confirm_uninstall == Some(id) { "Toca otra vez para desinstalar" } else { "Desinstalar" };
                                    if ui.button(big(t)).clicked() {
                                        act = Some("Desinstalar");
                                    }
                                }
                            } else if ui.add(egui::Button::new(big("Instalar").color(Color32::WHITE)).fill(pal.accent)).clicked() {
                                act = Some("Instalar");
                            }
                        });
                    });
                });
                ui.add_space(10.0);
                card(ui, pal, |ui| {
                    ui.label(RichText::new("Acerca de la app").size(16.0).strong().color(pal.text));
                    ui.label(RichText::new(m.description).size(14.5).color(pal.text));
                });
                card(ui, pal, |ui| {
                    egui::Grid::new(("store_facts", id as u8)).num_columns(2).spacing([40.0, 8.0]).show(ui, |ui| {
                        let rows = [
                            ("Versión", m.version.clone()),
                            ("Tamaño", format!("{:.1} MB", m.size_mb)),
                            ("Estado", if prog.is_some() { "Instalando".into() } else if running { "Instalada · abierta".into() } else if installed { "Instalada".into() } else { "No instalada".into() }),
                            ("Tipo", if m.system { "App del sistema (no se puede quitar)".into() } else { "App normal".into() }),
                        ];
                        for (k, v) in rows {
                            ui.label(RichText::new(k).size(14.0).color(pal.sub));
                            ui.label(RichText::new(v).size(14.0).color(pal.text));
                            ui.end_row();
                        }
                    });
                });
                card(ui, pal, |ui| {
                    ui.label(RichText::new("Permisos").size(16.0).strong().color(pal.text));
                    if m.permissions.is_empty() {
                        ui.label(RichText::new("No necesita permisos especiales.").size(14.0).color(pal.sub));
                    }
                    for p in m.permissions {
                        ui.label(RichText::new(format!("•  {p}")).size(14.0).color(pal.text));
                    }
                });
                if installed && matches!(id, AppId::Notes | AppId::Paint | AppId::Calc | AppId::Terminal | AppId::Pdf | AppId::Music | AppId::Guide) {
                    card(ui, pal, |ui| {
                        ui.label(RichText::new("Datos").size(16.0).strong().color(pal.text));
                        let note = if id == AppId::Pdf { "Vuelve la app a como estaba recién instalada. Tus documentos PDF se conservan." } else { "Vuelve la app a como estaba recién instalada." };
                        ui.label(RichText::new(note).size(14.0).color(pal.sub));
                        let t = if self.store.confirm_clear == Some(id) { "Toca otra vez para borrar los datos" } else { "Borrar datos" };
                        if ui.button(RichText::new(t).size(15.0)).clicked() {
                            act = Some("Borrar datos");
                        }
                    });
                }
            });
        });
        if back {
            self.store.detail = None;
            self.store.confirm_uninstall = None;
            self.store.confirm_clear = None;
        }
        if let Some(a) = act {
            let ctx = ui.ctx().clone();
            self.store_action(&ctx, id, a, now);
        }
    }
}

/// Una fila de app con icono, textos y botones. Devuelve el botón tocado.
fn app_row(
    ui: &mut Ui,
    pal: Palette,
    id: AppId,
    m: &AppMeta,
    status: &str,
    buttons: &[&'static str],
    progress: Option<f32>,
    open_detail: &mut Option<AppId>,
) -> Option<&'static str> {
    let mut hit = None;
    egui::Frame::new().fill(pal.panel).corner_radius(16.0).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            // Tocar el icono o el nombre abre la ficha de la app.
            let left = ui
                .horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                    app_icon(ui.painter(), r, id);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(id.name()).size(17.0).strong().color(pal.text));
                            ui.label(RichText::new(format!("v{}", m.version)).size(12.5).color(pal.sub));
                            if !status.is_empty() {
                                ui.label(RichText::new(status).size(12.5).color(pal.accent));
                            }
                        });
                        ui.label(RichText::new(m.summary).size(14.0).color(pal.sub));
                        if let Some(p) = progress {
                            ui.add(egui::ProgressBar::new(p).desired_width(260.0).desired_height(8.0));
                        }
                    });
                })
                .response;
            let resp = ui.interact(left.rect, Id::unique(("store_row", id as u8)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Ficha de {}", id.name())));
            if resp.clicked() {
                *open_detail = Some(id);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for b in buttons.iter().rev() {
                    let primary = *b == "Instalar" || *b == "Abrir";
                    let rt = RichText::new(*b).size(15.0).color(if primary { Color32::WHITE } else { pal.text });
                    let btn = egui::Button::new(rt).min_size(vec2(110.0, 36.0)).corner_radius(18.0).fill(if primary { pal.accent } else { pal.panel2 });
                    let r = ui.add(btn);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{b} {}", id.name())));
                    if r.clicked() {
                        hit = Some(*b);
                    }
                }
            });
        });
    });
    hit
}

/// Una fila de la pestaña «Android»: inicial en un círculo, nombre, paquete y botón Abrir.
fn fila_externa(ui: &mut Ui, pal: Palette, app: &crate::plataforma::AppExterna) -> bool {
    let mut abrir = false;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 14.0, pal.panel);
    // Color estable a partir del nombre del paquete.
    let h = app.id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let color = Color32::from_rgb(90 + (h % 120) as u8, 90 + ((h >> 8) % 120) as u8, 110 + ((h >> 16) % 120) as u8);
    let c = rect.left_center() + vec2(36.0, 0.0);
    p.circle_filled(c, 20.0, color);
    let inicial = app.nombre.chars().find(|ch| ch.is_alphanumeric()).map(|ch| ch.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    p.text(c, Align2::CENTER_CENTER, inicial, FontId::proportional(20.0), Color32::WHITE);
    p.text(rect.left_top() + vec2(70.0, 12.0), Align2::LEFT_TOP, &app.nombre, FontId::proportional(16.0), pal.text);
    p.text(rect.left_top() + vec2(70.0, 36.0), Align2::LEFT_TOP, &app.id, FontId::proportional(12.0), pal.sub);
    let boton = Rect::from_center_size(rect.right_center() - vec2(62.0, 0.0), vec2(96.0, 36.0));
    let resp = crate::labeled(ui, boton, Id::unique(("abrir_externa", &app.id)), Sense::click(), format!("Abrir {}", app.nombre));
    p.rect_filled(boton, 18.0, if resp.hovered() { crate::lerp_color(pal.accent, Color32::WHITE, 0.12) } else { pal.accent });
    p.text(boton.center(), Align2::CENTER_CENTER, "Abrir", FontId::proportional(14.5), Color32::WHITE);
    if resp.clicked() {
        abrir = true;
    }
    ui.add_space(2.0);
    abrir
}
