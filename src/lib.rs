//! Óxido OS — escritorio de un sistema operativo en Rust. Nació para la Samsung Galaxy
//! Tab A 10.1 (2019), SM-T510, que es su equipo de referencia; lo propio de cada equipo
//! vive en su perfil (`equipos/`, `src/perfil.rs`).
//!
//! El mismo código se usa de tres maneras:
//! - en el PC, como simulador en una ventana (`cargo run`);
//! - en el equipo, como app de Android/LineageOS (`scripts/android.sh`);
//! - en el equipo sin Android, dibujando directo en la pantalla (`src/directo`).
//!
//! La pantalla de la tablet de referencia mide 1920×1200 px a densidad 1,5 = 1280×800 puntos.

pub mod perfil;
pub mod plataforma;
pub mod raster;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod directo;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod sonido;

mod apps;
pub mod bloqueo;
pub mod bluetooth;
mod guide;
mod keyboard;
pub mod memoria;
pub mod movimiento;
mod music;
mod pin;
mod tunes;
pub mod segunda;
pub mod video;
pub mod wifi;
// PDFCraft es un proyecto aparte: solo entra en la compilación «con PDFCraft»
// (con-pdfcraft/Cargo.toml). Sin él, el sistema es el mismo con una app menos.
#[cfg(feature = "pdfcraft")]
mod pdfapp;
#[cfg(feature = "pdfcraft")]
mod samples;
// Las otras apps de ArtCraft (GridCraft, WordCraft, DeckCraft): solo entran en la compilación
// «con ArtCraft» (con-artcraft/Cargo.toml), cada una con su rasgo.
#[cfg(any(feature = "gridcraft", feature = "wordcraft", feature = "deckcraft"))]
mod artcraft;
#[cfg(feature = "gridcraft")]
mod gridapp;
#[cfg(feature = "wordcraft")]
mod wordapp;
#[cfg(feature = "deckcraft")]
mod deckapp;
mod shell;
mod store;
mod fotosapp;
mod videoapp;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_perfil;
#[cfg(test)]
mod tests_movimiento;
#[cfg(test)]
mod tests_wifi;
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod tests_directo;
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod tests_bluetooth;
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod tests_puerto;
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod tests_archivos_usb;
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod tests_sonido;
#[cfg(test)]
mod tests_video;
#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod tests_segunda;
// Capturas de las apps de ArtCraft, para mirarlas sin la tablet (no corre sola).
#[cfg(all(test, feature = "gridcraft", feature = "wordcraft", feature = "deckcraft", any(target_os = "linux", target_os = "android")))]
mod tests_capturas_artcraft;
// El generador de las capturas de shots/ (scripts/capturas.sh): muestra el sistema base.
#[cfg(all(test, not(feature = "pdfcraft"), any(target_os = "linux", target_os = "android")))]
mod tests_capturas;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, LayerId, Order, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, UiBuilder,
};
use shell::{SysInfo, TermAction, Terminal, Vfs};

/// Versión del motor de PDFCraft de esta compilación (vacía si no lo trae).
pub fn version_de_pdfcraft() -> &'static str {
    #[cfg(feature = "pdfcraft")]
    {
        pdfapp::engine_version()
    }
    #[cfg(not(feature = "pdfcraft"))]
    {
        ""
    }
}

/// Sin PDFCraft la app no está en la lista de apps, así que nada llega a abrirla;
/// esto solo deja completo lo que el resto del sistema nombra.
#[cfg(not(feature = "pdfcraft"))]
impl OsApp {
    fn app_pdf(&mut self, _ui: &mut Ui, _content: Rect, _pal: Palette) {}

    fn pdf_back(&mut self) -> bool {
        false
    }
}

/// Lo mismo para las otras apps de ArtCraft cuando la compilación no las trae.
#[cfg(not(feature = "gridcraft"))]
impl OsApp {
    fn app_grid(&mut self, _ui: &mut Ui, _content: Rect, _pal: Palette) {}

    fn grid_back(&mut self) -> bool {
        false
    }
}

#[cfg(not(feature = "wordcraft"))]
impl OsApp {
    fn app_word(&mut self, _ui: &mut Ui, _content: Rect, _pal: Palette) {}

    fn word_back(&mut self) -> bool {
        false
    }
}

#[cfg(not(feature = "deckcraft"))]
impl OsApp {
    fn app_deck(&mut self, _ui: &mut Ui, _content: Rect, _pal: Palette) {}

    fn deck_back(&mut self) -> bool {
        false
    }
}

/// La app de esta compilación que abre ese archivo, según su extensión. Los de texto (txt, md,
/// html) no cuentan: esos los abre y edita la app Archivos.
pub fn app_que_abre(ruta: &str) -> Option<AppId> {
    let ext = std::path::Path::new(ruta).extension()?.to_string_lossy().to_lowercase();
    let ext = ext.as_str();
    #[cfg(feature = "pdfcraft")]
    if ext == "pdf" {
        return Some(AppId::Pdf);
    }
    #[cfg(feature = "gridcraft")]
    if gridapp::TIPOS.contains(&ext) {
        return Some(AppId::Grid);
    }
    #[cfg(feature = "wordcraft")]
    if wordapp::TIPOS.contains(&ext) {
        return Some(AppId::Word);
    }
    #[cfg(feature = "deckcraft")]
    if deckapp::TIPOS.contains(&ext) {
        return Some(AppId::Deck);
    }
    if videoapp::TIPOS.contains(&ext) {
        return Some(AppId::Video);
    }
    if fotosapp::TIPOS.contains(&ext) {
        return Some(AppId::Photos);
    }
    None
}

/// Qué versión de cada app de ArtCraft trae esta compilación (vacía si no la trae).
pub fn version_de_artcraft(id: AppId) -> &'static str {
    match id {
        AppId::Pdf => version_de_pdfcraft(),
        #[cfg(feature = "gridcraft")]
        AppId::Grid => gridapp::VERSION,
        #[cfg(feature = "wordcraft")]
        AppId::Word => wordapp::VERSION,
        #[cfg(feature = "deckcraft")]
        AppId::Deck => deckapp::VERSION,
        _ => "",
    }
}

pub const STATUS_H: f32 = 30.0;
pub const NAV_H: f32 = 48.0;

/// Zona táctil dibujada a mano con nombre accesible (lectores de pantalla y pruebas).
pub fn labeled(ui: &Ui, rect: Rect, id: Id, sense: Sense, label: impl Into<String>) -> egui::Response {
    let resp = ui.interact(rect, id, sense);
    let label: String = label.into();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
    resp
}

pub fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    ctx.set_global_style(style);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppId {
    Settings,
    Notes,
    Terminal,
    Paint,
    Calc,
    Files,
    Monitor,
    Guide,
    Pdf,
    Grid,
    Word,
    Deck,
    Music,
    Video,
    Photos,
    /// La tablet como otro monitor de un computador (`segunda.rs`).
    Second,
    Store,
}

impl AppId {
    /// Las apps que trae esta compilación, en el orden del escritorio.
    pub const ALL: &'static [AppId] = &[
        AppId::Settings,
        AppId::Notes,
        AppId::Terminal,
        AppId::Paint,
        AppId::Calc,
        AppId::Files,
        AppId::Monitor,
        AppId::Guide,
        #[cfg(feature = "pdfcraft")]
        AppId::Pdf,
        #[cfg(feature = "gridcraft")]
        AppId::Grid,
        #[cfg(feature = "wordcraft")]
        AppId::Word,
        #[cfg(feature = "deckcraft")]
        AppId::Deck,
        AppId::Music,
        AppId::Video,
        AppId::Photos,
        AppId::Second,
        AppId::Store,
    ];

    /// Nombre corto, sin espacios ni tildes (archivo de apps instaladas y terminal).
    pub fn key(self) -> &'static str {
        match self {
            AppId::Settings => "ajustes",
            AppId::Notes => "notas",
            AppId::Terminal => "terminal",
            AppId::Paint => "dibujo",
            AppId::Calc => "calculadora",
            AppId::Files => "archivos",
            AppId::Monitor => "monitor",
            AppId::Guide => "guia",
            AppId::Pdf => "pdfcraft",
            AppId::Grid => "gridcraft",
            AppId::Word => "wordcraft",
            AppId::Deck => "deckcraft",
            AppId::Music => "musica",
            AppId::Video => "videos",
            AppId::Photos => "fotos",
            AppId::Second => "segunda",
            AppId::Store => "apps",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AppId::Settings => "Ajustes",
            AppId::Notes => "Notas",
            AppId::Terminal => "Terminal",
            AppId::Paint => "Dibujo",
            AppId::Calc => "Calculadora",
            AppId::Files => "Archivos",
            AppId::Monitor => "Monitor",
            AppId::Guide => "Guía tablet",
            AppId::Pdf => "PDFCraft",
            AppId::Grid => "GridCraft",
            AppId::Word => "WordCraft",
            AppId::Deck => "DeckCraft",
            AppId::Music => "Música",
            AppId::Video => "Videos",
            AppId::Photos => "Fotos",
            AppId::Second => "Segunda pantalla",
            AppId::Store => "Gestor de apps",
        }
    }

    pub fn colors(self) -> (Color32, Color32) {
        match self {
            AppId::Settings => (Color32::from_rgb(120, 130, 150), Color32::from_rgb(70, 78, 96)),
            AppId::Notes => (Color32::from_rgb(255, 205, 80), Color32::from_rgb(235, 150, 40)),
            AppId::Terminal => (Color32::from_rgb(60, 64, 78), Color32::from_rgb(24, 26, 34)),
            AppId::Paint => (Color32::from_rgb(255, 120, 160), Color32::from_rgb(190, 60, 200)),
            AppId::Calc => (Color32::from_rgb(90, 200, 140), Color32::from_rgb(30, 140, 110)),
            AppId::Files => (Color32::from_rgb(90, 170, 255), Color32::from_rgb(40, 100, 220)),
            AppId::Monitor => (Color32::from_rgb(160, 120, 255), Color32::from_rgb(90, 60, 200)),
            AppId::Guide => (Color32::from_rgb(255, 140, 70), Color32::from_rgb(200, 70, 40)),
            AppId::Pdf => (Color32::from_rgb(214, 48, 64), Color32::from_rgb(140, 16, 36)),
            AppId::Grid => (Color32::from_rgb(40, 170, 110), Color32::from_rgb(14, 100, 66)),
            AppId::Word => (Color32::from_rgb(60, 130, 235), Color32::from_rgb(24, 70, 170)),
            AppId::Deck => (Color32::from_rgb(240, 130, 50), Color32::from_rgb(190, 70, 20)),
            AppId::Music => (Color32::from_rgb(255, 110, 140), Color32::from_rgb(120, 50, 200)),
            AppId::Video => (Color32::from_rgb(235, 70, 80), Color32::from_rgb(110, 24, 60)),
            AppId::Photos => (Color32::from_rgb(250, 190, 60), Color32::from_rgb(210, 90, 40)),
            AppId::Second => (Color32::from_rgb(40, 190, 170), Color32::from_rgb(16, 110, 120)),
            AppId::Store => (Color32::from_rgb(70, 200, 220), Color32::from_rgb(30, 120, 190)),
        }
    }

    pub fn from_name(s: &str) -> Option<AppId> {
        let s = s.trim().to_lowercase().replace('í', "i").replace('á', "a").replace(' ', "");
        // Una app que esta compilación no trae (PDFCraft, sin su código) es como si no existiera.
        Self::por_nombre(&s).filter(|id| AppId::ALL.contains(id))
    }

    fn por_nombre(s: &str) -> Option<AppId> {
        Some(match s {
            // Cada app se puede nombrar en español o en inglés.
            "ajustes" | "configuracion" | "settings" => AppId::Settings,
            "notas" | "notes" => AppId::Notes,
            "terminal" => AppId::Terminal,
            "dibujo" | "pintar" | "paint" | "draw" => AppId::Paint,
            "calculadora" | "calc" | "calculator" => AppId::Calc,
            "archivos" | "files" => AppId::Files,
            "monitor" => AppId::Monitor,
            "guia" | "guiatablet" | "tablet" | "guide" => AppId::Guide,
            "pdfcraft" | "pdf" => AppId::Pdf,
            "gridcraft" | "hojas" | "hojadecalculo" | "grid" => AppId::Grid,
            "wordcraft" | "documentos" | "word" => AppId::Word,
            "deckcraft" | "presentaciones" | "diapositivas" | "deck" => AppId::Deck,
            "musica" | "música" | "reproductor" | "music" => AppId::Music,
            "videos" | "video" | "peliculas" | "movies" => AppId::Video,
            "fotos" | "foto" | "imagenes" | "galeria" | "photos" => AppId::Photos,
            "segunda" | "segundapantalla" | "pantalla" | "monitorexterno" | "secondscreen" | "display" => AppId::Second,
            "apps" | "gestor" | "gestordeapps" | "tienda" | "store" => AppId::Store,
            _ => return None,
        })
    }
}

#[derive(PartialEq)]
enum Phase {
    Boot(f64),
    Lock,
    Desktop,
}

pub const WALLPAPERS: [(&str, Color32, Color32); 4] = [
    ("Atardecer óxido", Color32::from_rgb(255, 128, 72), Color32::from_rgb(76, 28, 110)),
    ("Océano", Color32::from_rgb(20, 70, 140), Color32::from_rgb(10, 180, 170)),
    ("Grafito", Color32::from_rgb(40, 42, 54), Color32::from_rgb(90, 92, 120)),
    ("Bosque", Color32::from_rgb(30, 110, 70), Color32::from_rgb(190, 215, 90)),
];

pub struct Settings {
    pub wifi: bool,
    pub wifi_ssid: Option<String>,
    /// El Wi-Fi que maneja Óxido OS (sin Android): si la persona lo tiene encendido. Viene
    /// apagado. (`wifi` es lo que informa el equipo, o lo que muestra el simulador.)
    pub wifi_directo: bool,
    pub bluetooth: bool,
    pub airplane: bool,
    pub dark: bool,
    pub dnd: bool,
    pub autorotate: bool,
    pub saver: bool,
    pub brightness: f32,
    pub wallpaper: usize,
    pub icon_size: f32,
    /// Minutos sin usarla tras los que la pantalla se apaga sola (0 = nunca).
    pub apagar_tras: u32,
    /// Dormida, la pantalla se despierta con dos toques (en los equipos cuyo panel lo permite).
    pub doble_toque: bool,
    /// Con el Wi-Fi conectado, el sistema le pregunta la hora a un servidor público y corrige el reloj.
    pub hora_por_red: bool,
    /// Como segunda pantalla de un computador: un punto del computador por cada punto de la
    /// tablet (1920×1200), y a qué lado de su pantalla principal queda.
    pub pantalla_nitida: bool,
    pub pantalla_a_la_izquierda: bool,
    pub page: usize,
}

/// Lo que se puede elegir en Ajustes para `apagar_tras`, en minutos.
pub const APAGAR_TRAS: [u32; 6] = [1, 2, 5, 10, 30, 0];

pub struct Note {
    pub title: String,
    pub body: String,
}

pub struct Stroke2 {
    pub points: Vec<Pos2>,
    pub color: Color32,
    pub width: f32,
}

pub struct PaintState {
    pub strokes: Vec<Stroke2>,
    pub color: Color32,
    pub width: f32,
}

pub struct CalcState {
    pub display: String,
    pub acc: Option<f64>,
    pub op: Option<char>,
    pub fresh: bool,
}

pub struct FilesState {
    pub cwd: String,
    pub open: Option<String>,
    pub buf: String,
    pub new_name: String,
    /// El archivo abierto no es texto (o es enorme): se muestra qué es, sin editarlo.
    pub no_es_texto: bool,
}

pub struct MonitorState {
    pub hist: Vec<f32>,
    pub last_sample: f64,
    pub cores: [f32; 8],
    /// Uso y programas reales, cuando el equipo deja medirlos (si no, lo de arriba es simulado).
    pub real: Option<plataforma::Actividad>,
    pub real_sample: f64,
}

pub struct OsApp {
    phase: Phase,
    pub open: Vec<AppId>,
    pub current: Option<AppId>,
    show_recents: bool,
    quick_panel: bool,
    pub settings: Settings,
    pub notes: Vec<Note>,
    pub sel_note: usize,
    pub term: Terminal,
    pub term_focus: bool,
    pub fs: Vfs,
    pub paint: PaintState,
    pub calc: CalcState,
    pub files: FilesState,
    pub monitor: MonitorState,
    pub guide_step: usize,
    pub guide_done: Vec<bool>,
    pub kb: keyboard::Keyboard,
    #[cfg(feature = "pdfcraft")]
    pub pdf: pdfapp::PdfState,
    #[cfg(feature = "gridcraft")]
    pub grid: gridapp::GridState,
    #[cfg(feature = "wordcraft")]
    pub word: wordapp::WordState,
    #[cfg(feature = "deckcraft")]
    pub deck: deckapp::DeckState,
    pub music: music::MusicState,
    pub video: videoapp::VideoState,
    /// La tablet como otro monitor de un computador (ver `segunda.rs`).
    pub segunda: segunda::SegundaPantalla,
    pub fotos: fotosapp::FotosState,
    pub store: store::StoreState,
    pub installed: Vec<AppId>,
    pub data_dir: std::path::PathBuf,
    /// Lo último que se guardó en disco (para no reescribir si nada cambió).
    pub(crate) guardado: memoria::Registro,
    /// El equipo real (batería, memoria, brillo) o, en el PC, uno simulado.
    pub equipo: plataforma::Equipo,
    /// Acciones pedidas desde el panel rápido que debe atender quien dibuja el sistema
    /// (el modo directo): «girar», «dormir», «salir».
    pub pedidos: Vec<String>,
    /// El puerto de diagnóstico por USB: su permiso y lo que está pasando con él.
    pub puerto: plataforma::PuertoUsb,
    /// Los archivos por USB: Documentos, Música, Videos y Fotos, en el administrador de archivos de un computador.
    pub archivos_usb: plataforma::PuertoUsb,
    /// El Bluetooth, cuando lo maneja Óxido OS.
    pub bluetooth: bluetooth::Bluetooth,
    /// El Wi-Fi, cuando lo maneja Óxido OS.
    pub wifi: wifi::Wifi,
    pub charging: bool,
    pub battery: f32,
    pub boot_time: f64,
    pub toast: Option<(String, f64)>,
    rng: u64,
    lock_drag: f32,
    /// El PIN de la pantalla de bloqueo, si la persona puso uno.
    pub bloqueo: bloqueo::Bloqueo,
    /// El teclado de números: en la pantalla de bloqueo, o en Ajustes al cambiar el PIN.
    pub(crate) teclado_pin: Option<pin::TecladoPin>,
    /// Óxido OS maneja la pantalla del equipo y la puede apagar sola. (En el PC y en Android la
    /// maneja otro.)
    pub apaga_la_pantalla: bool,
    /// El panel táctil de este equipo sabe despertar la pantalla con dos toques, y Óxido OS se lo puede pedir.
    pub doble_toque_disponible: bool,
    shot_path: Option<String>,
    frame: u64,
    shot_requested_at: Option<u64>,
    shot_slot: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}

impl OsApp {
    #[cfg(all(feature = "ventana", not(target_os = "android")))]
    fn new(cc: &eframe::CreationContext<'_>, shot_path: Option<String>) -> Self {
        apply_style(&cc.egui_ctx);
        Self::create(shot_path)
    }

    /// Crea el sistema sin ventana (lo usan también las pruebas).
    pub fn create(shot_path: Option<String>) -> Self {
        Self::create_in(shot_path, data_dir())
    }

    /// Crea el sistema guardando sus datos (apps instaladas, documentos) en `data`.
    pub fn create_in(shot_path: Option<String>, data: std::path::PathBuf) -> Self {
        let mut os = Self::de_fabrica(shot_path, data);
        // Lo que la persona dejó la última vez (ajustes, notas, dibujo, archivos).
        os.recordar();
        // Las carpetas Documentos y Música del árbol de archivos son las del disco: las mismas
        // que usan las apps y las que se le muestran a un computador por USB.
        let (documentos, musica) = (os.carpeta_documentos(), os.carpeta_musica());
        // (Las marcas internas que versiones anteriores dejaban dentro de las carpetas de la
        // persona se sacan de ahí desde ya.)
        for carpeta in [&documentos, &musica] {
            if carpeta.is_dir() {
                marca_de_ejemplos(carpeta);
            }
        }
        os.fs.montar("/home/usuario/Documentos", documentos);
        os.fs.montar("/home/usuario/Música", musica);
        os.fs.montar("/home/usuario/Videos", os.carpeta_videos());
        os.fs.montar("/home/usuario/Fotos", os.carpeta_fotos());
        os
    }

    /// El sistema recién estrenado, sin mirar lo guardado.
    fn de_fabrica(shot_path: Option<String>, data: std::path::PathBuf) -> Self {
        let skip_intro = shot_path.is_some();
        OsApp {
            #[cfg(feature = "pdfcraft")]
            pdf: pdfapp::PdfState::new(data.join("Documentos")),
            #[cfg(feature = "gridcraft")]
            grid: gridapp::GridState::new(data.join("Documentos")),
            #[cfg(feature = "wordcraft")]
            word: wordapp::WordState::new(data.join("Documentos"), data.join("Tipografías")),
            #[cfg(feature = "deckcraft")]
            deck: deckapp::DeckState::new(data.join("Documentos"), data.join("Tipografías")),
            music: music::MusicState::new(data.join("Música")),
            video: videoapp::VideoState::new(data.join("Videos")),
            segunda: Default::default(),
            fotos: fotosapp::FotosState::new(data.join("Fotos"), data.join("cache").join("fotos")),
            store: store::StoreState::new(),
            installed: store::load_installed(&data),
            bloqueo: bloqueo::Bloqueo::leer(&data),
            teclado_pin: None,
            apaga_la_pantalla: false,
            doble_toque_disponible: false,
            data_dir: data,
            guardado: memoria::Registro::default(),
            equipo: plataforma::Equipo::simulado(),
            pedidos: Vec::new(),
            puerto: plataforma::PuertoUsb::default(),
            archivos_usb: plataforma::PuertoUsb::default(),
            bluetooth: Default::default(),
            wifi: Default::default(),
            charging: false,
            phase: if skip_intro { Phase::Desktop } else { Phase::Boot(0.0) },
            open: Vec::new(),
            current: None,
            show_recents: false,
            quick_panel: false,
            settings: Settings {
                wifi: true,
                wifi_ssid: Some("Casa".into()),
                wifi_directo: false,
                bluetooth: false,
                airplane: false,
                dark: true,
                dnd: false,
                autorotate: true,
                saver: false,
                apagar_tras: 5,
                doble_toque: true,
                hora_por_red: true,
                pantalla_nitida: false,
                pantalla_a_la_izquierda: false,
                brightness: 0.85,
                wallpaper: 0,
                icon_size: 76.0,
                page: 0,
            },
            notes: vec![
                Note {
                    title: "Mi OS".into(),
                    body: "Ideas para Óxido OS:\n- Teclado en pantalla\n- Gestos con tres dedos\n- Modo lectura".into(),
                },
                Note { title: "Compras".into(), body: "Cable USB-C de datos\nTarjeta microSD".into() },
            ],
            sel_note: 0,
            term: Terminal::new(),
            term_focus: false,
            fs: Vfs::new(),
            paint: PaintState { strokes: Vec::new(), color: Color32::from_rgb(230, 80, 60), width: 6.0 },
            calc: CalcState { display: "0".into(), acc: None, op: None, fresh: true },
            files: FilesState { cwd: "/home/usuario".into(), open: None, buf: String::new(), new_name: String::new(), no_es_texto: false },
            monitor: MonitorState { hist: vec![0.2; 60], last_sample: 0.0, cores: [0.2; 8], real: None, real_sample: -10.0 },
            // La tablet ya está desbloqueada y lleva LineageOS: los pasos 3 y 4 vienen hechos.
            guide_step: 1,
            guide_done: (0..guide::STEPS.len()).map(|i| i == 2 || i == 3).collect(),
            kb: keyboard::Keyboard::new(),
            battery: 87.0,
            boot_time: 0.0,
            toast: None,
            rng: 0x2545F4914F6CDD1D,
            lock_drag: 0.0,
            shot_path,
            frame: 0,
            shot_requested_at: None,
            shot_slot: Default::default(),
        }
    }

    pub fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % 10_000) as f32 / 10_000.0
    }

    pub fn open_app(&mut self, id: AppId) {
        if !self.installed.contains(&id) {
            return;
        }
        self.open.retain(|a| *a != id);
        self.open.push(id);
        self.current = Some(id);
        self.show_recents = false;
        self.quick_panel = false;
        if id == AppId::Terminal {
            self.term_focus = true;
        }
        // Abrir «Segunda pantalla» es pedirla: se le avisa al computador de inmediato.
        if id == AppId::Second {
            self.segunda_pedir();
        }
    }

    pub fn close_app(&mut self, id: AppId) {
        if id == AppId::Music {
            self.music.stop();
        }
        if id == AppId::Video {
            self.video.cerrar(&mut self.music);
        }
        if id == AppId::Photos {
            self.fotos.cerrar();
        }
        self.open.retain(|a| *a != id);
        if self.current == Some(id) {
            self.current = None;
        }
    }

    /// Carpeta de documentos de la persona (la biblioteca de PDFCraft vive aquí).
    pub fn carpeta_documentos(&self) -> std::path::PathBuf {
        self.data_dir.join("Documentos")
    }

    pub fn notify(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        let t = ctx.input(|i| i.time);
        self.toast = Some((msg.into(), t));
    }

    /// Un aviso en pantalla dado desde fuera del dibujo. `t` es la hora del sistema de dibujo
    /// (la misma que usa `notify`).
    pub fn avisar_a(&mut self, msg: impl Into<String>, t: f64) {
        self.toast = Some((msg.into(), t));
    }

    /// Algo cambió en Documentos o en Música sin pasar por las apps (un computador copió o
    /// borró archivos por USB): lo que las apps tengan leído de esas carpetas ya no vale.
    pub fn archivos_cambiaron(&mut self) {
        #[cfg(feature = "pdfcraft")]
        self.pdf.volver_a_mirar();
        #[cfg(feature = "gridcraft")]
        self.grid.volver_a_mirar();
        #[cfg(feature = "wordcraft")]
        self.word.volver_a_mirar();
        #[cfg(feature = "deckcraft")]
        self.deck.volver_a_mirar();
        self.music.volver_a_mirar();
        self.video.volver_a_mirar();
        self.fotos.volver_a_mirar();
    }

    /// La carpeta donde la app Música guarda las canciones.
    pub fn carpeta_musica(&self) -> std::path::PathBuf {
        self.data_dir.join("Música")
    }

    /// Un botón físico de volumen: sube o baja un paso y lo avisa en pantalla.
    /// `t` es la hora del sistema de dibujo (la misma que usa `notify`).
    pub fn boton_de_volumen(&mut self, sube: bool, t: f64) {
        let paso = if sube { 1.0 } else { -1.0 };
        self.music.set_volume(((self.music.volume * 10.0).round() + paso) / 10.0);
        self.avisar_volumen(t);
    }

    /// Dice en pantalla en cuánto quedó el volumen.
    pub fn avisar_volumen(&mut self, t: f64) {
        // Sin sonido (un equipo cuyo perfil no dice cómo sacarlo) se dice, para no aparentar.
        let nota = if self.music.audio_off { " · el sonido aún no está disponible" } else { "" };
        let de_que = match self.music.destino {
            plataforma::Destino::Parlante => "Volumen",
            plataforma::Destino::Audifonos => "Volumen de los audífonos",
            plataforma::Destino::Bluetooth => "Volumen por Bluetooth",
        };
        self.toast = Some((format!("{de_que} {:.0} %{nota}", self.music.volume * 100.0), t));
    }

    /// Cambió por dónde sale el sonido (audífonos enchufados, uno por Bluetooth, o ya no): la
    /// música cambia de salida, y se avisa.
    pub fn salida_de_sonido(&mut self, destino: plataforma::Destino, t: f64) {
        use plataforma::Destino;
        let antes = self.music.destino;
        if antes == destino {
            return;
        }
        let sonaba = self.music.playing;
        // Lo mismo vale para un video: si se van los audífonos, queda en pausa en vez de seguir
        // sonando por los parlantes.
        let sonaba_un_video = self.video.sonando();
        if destino == Destino::Parlante && sonaba_un_video {
            self.video.pausar(&self.music);
        }
        self.music.usar_salida(destino, t);
        let volumen = format!("volumen {:.0} %", self.music.volume * 100.0);
        let fuera = if antes == Destino::Bluetooth { "Bluetooth desconectado" } else { "Audífonos fuera" };
        self.avisar_a(
            match destino {
                Destino::Audifonos => format!("Audífonos puestos · {volumen}"),
                Destino::Bluetooth => {
                    let nombre = self.bluetooth.vista.con_sonido().map(|a| a.nombre.as_str()).unwrap_or("Bluetooth");
                    format!("El sonido sale por «{nombre}» · {volumen}")
                }
                Destino::Parlante if sonaba => format!("{fuera}: la música quedó en pausa"),
                Destino::Parlante if sonaba_un_video => format!("{fuera}: el video quedó en pausa"),
                Destino::Parlante => fuera.to_string(),
            },
            t,
        );
    }

    /// Memoria total del equipo en MiB: la real, o la de la tablet en el simulador.
    pub fn mem_total(&self) -> u32 {
        // La medida en el equipo real; si no, la del perfil; y si el perfil no la dice, la del equipo de referencia.
        let del_perfil = Some(perfil::actual().memoria.mib).filter(|m| *m > 0);
        self.equipo.lectura.mem_total_mib.or(del_perfil).unwrap_or(perfil::de_referencia().memoria.mib)
    }

    pub fn mem_used(&self) -> u32 {
        if let Some(m) = self.equipo.lectura.mem_usada_mib {
            return m;
        }
        let per = |a: &AppId| match a {
            AppId::Paint => 180,
            AppId::Monitor => 90,
            AppId::Guide => 70,
            AppId::Pdf => 240,
            AppId::Grid | AppId::Word | AppId::Deck => 160,
            AppId::Music => 110,
            AppId::Video => 140,
            AppId::Photos => 150,
            _ => 60,
        };
        820 + self.open.iter().map(per).sum::<u32>()
    }

    pub fn sys_info(&self, now: f64) -> SysInfo {
        SysInfo {
            uptime_s: now - self.boot_time,
            open_apps: self.open.iter().map(|a| a.name().to_string()).collect(),
            mem_used_mb: self.mem_used(),
            mem_total_mb: self.mem_total(),
            battery: self.battery,
            wifi: if self.settings.wifi && !self.settings.airplane { self.settings.wifi_ssid.clone() } else { None },
            installed: self.installed.iter().map(|a| (a.name().to_string(), store::meta(*a).version)).collect(),
            origen: self.equipo.origen().to_string(),
        }
    }

    pub fn run_terminal(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let info = self.sys_info(now);
        match self.term.run(&mut self.fs, &info) {
            TermAction::None => {}
            TermAction::Open(name) => match AppId::from_name(&name) {
                Some(id) if self.installed.contains(&id) => {
                    self.term.lines.push(format!("abriendo {}…", id.name()));
                    self.open_app(id);
                }
                Some(id) => self.term.lines.push(format!("abrir: {} no está instalada (prueba 'instalar {}')", id.name(), id.key())),
                None => self.term.lines.push(format!("abrir: no existe la app '{name}'")),
            },
            TermAction::Install(name) => match AppId::from_name(&name) {
                Some(id) => match self.begin_install(id, now) {
                    Ok(()) => self.term.lines.push(format!("instalando {} {}…", id.name(), store::meta(id).version)),
                    Err(e) => self.term.lines.push(format!("instalar: {e}")),
                },
                None => self.term.lines.push(format!("instalar: no existe la app '{name}'")),
            },
            TermAction::Uninstall(name) => match AppId::from_name(&name) {
                Some(id) => match self.uninstall(id) {
                    Ok(()) => self.term.lines.push(format!("{} desinstalada", id.name())),
                    Err(e) => self.term.lines.push(format!("desinstalar: {e}")),
                },
                None => self.term.lines.push(format!("desinstalar: no existe la app '{name}'")),
            },
            TermAction::Reboot => self.reboot(now),
            TermAction::Recovery => {
                // Solo tiene sentido cuando Óxido OS es el primer programa del equipo (lo
                // atiende el bucle del modo directo); ahí también se ofrece apagar.
                if self.equipo.acciones().iter().any(|(id, _)| *id == "apagar") {
                    self.term.lines.push("reiniciando en la recuperación del equipo…".into());
                    self.pedidos.push("recuperacion".to_string());
                } else {
                    self.term.lines.push("recuperacion: solo cuando Óxido OS arranca solo en el equipo".into());
                }
            }
            TermAction::Lock => {
                self.term.lines.push("pantalla bloqueada".into());
                self.bloquear();
            }
        }
    }

    pub fn reboot(&mut self, now: f64) {
        self.open.clear();
        self.current = None;
        self.show_recents = false;
        self.quick_panel = false;
        self.teclado_pin = None;
        self.phase = Phase::Boot(now);
    }

    /// Muestra la pantalla de bloqueo.
    pub fn bloquear(&mut self) {
        // Un video que corría queda en pausa: nadie lo está mirando.
        self.video.pausar(&self.music);
        self.phase = Phase::Lock;
        self.teclado_pin = None;
        self.lock_drag = 0.0;
    }

    /// Está bloqueada y hace falta el PIN para entrar.
    pub fn pide_pin(&self) -> bool {
        self.phase != Phase::Desktop && self.bloqueo.hay_pin()
    }

    /// ¿Está a la vista el escritorio (o una app), y no la pantalla de bloqueo ni el arranque?
    pub fn en_el_escritorio(&self) -> bool {
        self.phase == Phase::Desktop
    }

    /// Entra al escritorio sin pasar por la pantalla de bloqueo (una orden desde fuera, una
    /// opción al partir). Con la tablet bloqueada con PIN no entra, y devuelve `false`.
    pub fn entrar(&mut self) -> bool {
        if self.pide_pin() {
            return false;
        }
        self.phase = Phase::Desktop;
        true
    }

    fn colors(&self) -> Palette {
        Palette::new(self.settings.dark)
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub panel2: Color32,
    pub text: Color32,
    pub sub: Color32,
    pub accent: Color32,
    pub line: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Palette {
                bg: Color32::from_rgb(22, 23, 30),
                panel: Color32::from_rgb(32, 34, 44),
                panel2: Color32::from_rgb(44, 47, 60),
                text: Color32::from_rgb(236, 238, 245),
                sub: Color32::from_rgb(150, 155, 172),
                accent: Color32::from_rgb(255, 122, 69),
                line: Color32::from_rgb(58, 61, 76),
            }
        } else {
            Palette {
                bg: Color32::from_rgb(244, 245, 249),
                panel: Color32::from_rgb(255, 255, 255),
                panel2: Color32::from_rgb(232, 234, 242),
                text: Color32::from_rgb(28, 30, 38),
                sub: Color32::from_rgb(110, 115, 130),
                accent: Color32::from_rgb(226, 88, 38),
                line: Color32::from_rgb(215, 218, 228),
            }
        }
    }
}

// ---------- utilidades de dibujo ----------

pub fn gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mid = lerp_color(top, bottom, 0.5);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), mid);
    mesh.colored_vertex(rect.left_bottom(), mid);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn app_icon(painter: &egui::Painter, rect: Rect, id: AppId) {
    let (a, b) = id.colors();
    let r = CornerRadius::same((rect.width() * 0.26) as u8);
    painter.rect_filled(rect.translate(vec2(0.0, 3.0)), r, Color32::from_black_alpha(60));
    painter.rect_filled(rect, r, b);
    let top = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.center().y + rect.height() * 0.1));
    painter.rect_filled(
        top,
        CornerRadius { nw: r.nw, ne: r.ne, sw: 0, se: 0 },
        a,
    );
    draw_symbol(painter, rect, id);
}

/// Símbolos de las apps dibujados con formas: se ven igual en cualquier
/// pantalla, sin depender de que el sistema tenga fuentes de emoji.
fn draw_symbol(p: &egui::Painter, rect: Rect, id: AppId) {
    let c = rect.center();
    let s = rect.width();
    let w = Color32::WHITE;
    let (_, dark) = id.colors();
    let st = Stroke::new((s * 0.06).max(1.5), w);
    match id {
        AppId::Settings => {
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * s * 0.16, c + d * s * 0.30], Stroke::new(s * 0.1, w));
            }
            p.circle_filled(c, s * 0.22, w);
            p.circle_filled(c, s * 0.09, dark);
        }
        AppId::Notes => {
            let page = Rect::from_center_size(c, vec2(s * 0.44, s * 0.54));
            p.rect_filled(page, s * 0.05, w);
            for k in 0..3 {
                let y = page.top() + page.height() * (0.3 + k as f32 * 0.22);
                p.line_segment([pos2(page.left() + s * 0.07, y), pos2(page.right() - s * 0.07, y)], Stroke::new(s * 0.04, dark));
            }
        }
        AppId::Terminal | AppId::Calc => {
            let (t, k) = if id == AppId::Terminal { (">_", 0.42) } else { ("÷", 0.5) };
            p.text(c, Align2::CENTER_CENTER, t, FontId::monospace(s * k), w);
        }
        AppId::Paint => {
            p.circle_filled(c, s * 0.27, w);
            let dots = [
                (vec2(-0.11, -0.09), Color32::from_rgb(230, 70, 70)),
                (vec2(0.04, -0.14), Color32::from_rgb(250, 200, 40)),
                (vec2(0.14, -0.02), Color32::from_rgb(60, 150, 240)),
                (vec2(-0.12, 0.07), Color32::from_rgb(70, 190, 100)),
            ];
            for (o, col) in dots {
                p.circle_filled(c + o * s, s * 0.05, col);
            }
            p.circle_filled(c + vec2(0.07, 0.11) * s, s * 0.06, dark);
        }
        AppId::Files => {
            let body = Rect::from_center_size(c + vec2(0.0, s * 0.04), vec2(s * 0.56, s * 0.38));
            let tab = Rect::from_min_size(body.left_top() - vec2(0.0, s * 0.07), vec2(s * 0.22, s * 0.12));
            p.rect_filled(tab, s * 0.03, w);
            p.rect_filled(body, s * 0.05, w);
        }
        AppId::Monitor => {
            let r = Rect::from_center_size(c, vec2(s * 0.56, s * 0.44));
            p.line_segment([r.left_bottom(), r.right_bottom()], st);
            let pts = [0.75, 0.45, 0.6, 0.2, 0.4, 0.1]
                .iter()
                .enumerate()
                .map(|(i, v)| pos2(r.left() + r.width() * i as f32 / 5.0, r.top() + r.height() * v))
                .collect();
            p.add(Shape::line(pts, st));
        }
        AppId::Pdf => {
            // Hoja con la esquina doblada y la palabra PDF.
            let page = Rect::from_center_size(c - vec2(0.0, s * 0.02), vec2(s * 0.44, s * 0.56));
            let fold = s * 0.13;
            p.add(Shape::convex_polygon(
                vec![
                    page.left_top(),
                    pos2(page.right() - fold, page.top()),
                    pos2(page.right(), page.top() + fold),
                    page.right_bottom(),
                    page.left_bottom(),
                ],
                w,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![pos2(page.right() - fold, page.top()), pos2(page.right(), page.top() + fold), pos2(page.right() - fold, page.top() + fold)],
                Color32::from_rgb(240, 180, 185),
                Stroke::NONE,
            ));
            let band = Rect::from_center_size(pos2(c.x, page.bottom() - s * 0.13), vec2(s * 0.56, s * 0.17));
            p.rect_filled(band, s * 0.03, dark);
            p.text(band.center(), Align2::CENTER_CENTER, "PDF", FontId::proportional(s * 0.15), w);
        }
        AppId::Grid => {
            // Una hoja cuadriculada con la fila de títulos y una celda marcada.
            let hoja = Rect::from_center_size(c, vec2(s * 0.58, s * 0.5));
            p.rect_filled(hoja, s * 0.04, w);
            let titulos = Rect::from_min_max(hoja.min, pos2(hoja.right(), hoja.top() + hoja.height() / 4.0));
            p.rect_filled(titulos, s * 0.04, Color32::from_rgb(190, 235, 210));
            let raya = Stroke::new(s * 0.022, dark);
            for k in 1..4 {
                let y = hoja.top() + hoja.height() * k as f32 / 4.0;
                p.line_segment([pos2(hoja.left(), y), pos2(hoja.right(), y)], raya);
            }
            for k in 1..3 {
                let x = hoja.left() + hoja.width() * k as f32 / 3.0;
                p.line_segment([pos2(x, hoja.top()), pos2(x, hoja.bottom())], raya);
            }
            let celda = Rect::from_min_size(pos2(hoja.left() + hoja.width() / 3.0, hoja.top() + hoja.height() / 2.0), vec2(hoja.width() / 3.0, hoja.height() / 4.0));
            p.rect_filled(celda.shrink(s * 0.012), 0.0, dark);
        }
        AppId::Word => {
            // Una hoja con un título y renglones de texto.
            let hoja = Rect::from_center_size(c, vec2(s * 0.44, s * 0.58));
            p.rect_filled(hoja, s * 0.04, w);
            let x0 = hoja.left() + s * 0.07;
            let x1 = hoja.right() - s * 0.07;
            p.line_segment([pos2(x0, hoja.top() + s * 0.11), pos2(x0 + (x1 - x0) * 0.6, hoja.top() + s * 0.11)], Stroke::new(s * 0.05, dark));
            for (k, largo) in [1.0, 1.0, 0.85, 1.0, 0.5].iter().enumerate() {
                let y = hoja.top() + s * (0.21 + 0.07 * k as f32);
                p.line_segment([pos2(x0, y), pos2(x0 + (x1 - x0) * largo, y)], Stroke::new(s * 0.026, dark.gamma_multiply(0.75)));
            }
        }
        AppId::Deck => {
            // Una pantalla de proyección con un gráfico de barras, sobre su pie.
            let pantalla = Rect::from_center_size(c - vec2(0.0, s * 0.05), vec2(s * 0.6, s * 0.4));
            p.rect_filled(pantalla, s * 0.04, w);
            let base = pantalla.bottom() - s * 0.07;
            for (k, alto) in [0.1, 0.2, 0.15, 0.26].iter().enumerate() {
                let x = pantalla.left() + s * (0.1 + 0.11 * k as f32);
                p.rect_filled(Rect::from_min_max(pos2(x, base - s * alto), pos2(x + s * 0.07, base)), 0.0, dark);
            }
            let st = Stroke::new(s * 0.04, w);
            p.line_segment([pos2(c.x, pantalla.bottom()), pos2(c.x, pantalla.bottom() + s * 0.1)], st);
            p.line_segment([pos2(c.x - s * 0.12, pantalla.bottom() + s * 0.12), pos2(c.x + s * 0.12, pantalla.bottom() + s * 0.12)], st);
        }
        AppId::Music => {
            // Corchea doble dibujada con formas.
            let st = Stroke::new(s * 0.06, w);
            let a = c + vec2(-s * 0.16, s * 0.16);
            let b = c + vec2(s * 0.16, s * 0.10);
            p.circle_filled(a, s * 0.09, w);
            p.circle_filled(b, s * 0.09, w);
            let ta = a + vec2(s * 0.075, -s * 0.36);
            let tb = b + vec2(s * 0.075, -s * 0.36);
            p.line_segment([a + vec2(s * 0.075, 0.0), ta], st);
            p.line_segment([b + vec2(s * 0.075, 0.0), tb], st);
            p.add(Shape::convex_polygon(vec![ta - vec2(0.0, s * 0.03), tb - vec2(0.0, s * 0.03), tb + vec2(0.0, s * 0.07), ta + vec2(0.0, s * 0.07)], w, Stroke::NONE));
        }
        AppId::Photos => {
            // Un marco con un sol y un cerro.
            let marco = Rect::from_center_size(c, vec2(s * 0.62, s * 0.48));
            p.rect_stroke(marco, s * 0.06, st, StrokeKind::Middle);
            p.circle_filled(marco.left_top() + vec2(s * 0.17, s * 0.15), s * 0.055, w);
            p.add(Shape::convex_polygon(vec![marco.left_bottom() + vec2(s * 0.08, -s * 0.06), marco.left_bottom() + vec2(s * 0.3, -s * 0.27), marco.left_bottom() + vec2(s * 0.52, -s * 0.06)], w, Stroke::NONE));
        }
        AppId::Second => {
            // Un monitor con su pie y, delante, una tablet.
            let monitor = Rect::from_center_size(c + vec2(-s * 0.06, -s * 0.07), vec2(s * 0.5, s * 0.34));
            p.rect_stroke(monitor, s * 0.05, st, StrokeKind::Middle);
            p.line_segment([pos2(monitor.center().x, monitor.bottom()), pos2(monitor.center().x, monitor.bottom() + s * 0.1)], st);
            p.line_segment([pos2(monitor.center().x - s * 0.12, monitor.bottom() + s * 0.11), pos2(monitor.center().x + s * 0.12, monitor.bottom() + s * 0.11)], st);
            p.rect_filled(Rect::from_center_size(c + vec2(s * 0.17, s * 0.1), vec2(s * 0.34, s * 0.25)), s * 0.045, w);
        }
        AppId::Video => {
            // Una pantalla con el triángulo de «reproducir».
            let pantalla = Rect::from_center_size(c, vec2(s * 0.62, s * 0.44));
            p.rect_stroke(pantalla, s * 0.07, st, StrokeKind::Middle);
            let t = s * 0.13;
            p.add(Shape::convex_polygon(vec![c + vec2(-t * 0.7, -t), c + vec2(t, 0.0), c + vec2(-t * 0.7, t)], w, Stroke::NONE));
        }
        AppId::Store => {
            let k = s * 0.17;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)] {
                p.rect_filled(Rect::from_center_size(c + vec2(dx, dy) * k * 0.68, vec2(k, k)), k * 0.28, w);
            }
            // Cuarto cuadro: un "+" para instalar.
            let q = c + vec2(1.0, 1.0) * k * 0.68;
            p.line_segment([q - vec2(k * 0.5, 0.0), q + vec2(k * 0.5, 0.0)], Stroke::new(s * 0.06, w));
            p.line_segment([q - vec2(0.0, k * 0.5), q + vec2(0.0, k * 0.5)], Stroke::new(s * 0.06, w));
        }
        AppId::Guide => {
            let h = s * 0.4;
            let top = c.y - h / 2.0;
            let bot = c.y + h / 2.0;
            let x0 = c.x - s * 0.3;
            let x1 = c.x + s * 0.3;
            p.add(Shape::convex_polygon(
                vec![pos2(x0, top), pos2(c.x - s * 0.02, top + s * 0.05), pos2(c.x - s * 0.02, bot + s * 0.05), pos2(x0, bot)],
                w,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![pos2(c.x + s * 0.02, top + s * 0.05), pos2(x1, top), pos2(x1, bot), pos2(c.x + s * 0.02, bot + s * 0.05)],
                w,
                Stroke::NONE,
            ));
        }
    }
}

fn wallpaper(painter: &egui::Painter, rect: Rect, idx: usize) {
    let (_, top, bottom) = WALLPAPERS[idx % WALLPAPERS.len()];
    gradient(painter, rect, top, bottom);
    // Formas suaves decorativas.
    let s = rect.width().min(rect.height());
    painter.circle_filled(rect.right_top() + vec2(-s * 0.18, s * 0.22), s * 0.42, Color32::from_white_alpha(14));
    painter.circle_filled(rect.left_bottom() + vec2(s * 0.12, -s * 0.10), s * 0.55, Color32::from_black_alpha(26));
    painter.circle_filled(rect.center() + vec2(s * 0.25, s * 0.18), s * 0.16, Color32::from_white_alpha(10));
}

fn dias(n: u32) -> &'static str {
    ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"][n as usize % 7]
}

fn meses(n: u32) -> &'static str {
    [
        "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre",
        "noviembre", "diciembre",
    ][(n as usize + 11) % 12]
}

/// Zona horaria elegida a mano (p. ej. «America/Santiago»). Sin ella se usa la del sistema
/// anfitrión; hace falta cuando Óxido OS corre sin Android, que es quien la sabría.
static ZONA: std::sync::OnceLock<chrono_tz::Tz> = std::sync::OnceLock::new();

/// Fija la zona horaria por su nombre IANA. `false` si el nombre no existe (o ya había una).
pub fn fijar_zona(nombre: &str) -> bool {
    nombre.trim().parse::<chrono_tz::Tz>().map(|z| ZONA.set(z).is_ok()).unwrap_or(false)
}

/// La fecha y hora locales de este momento.
pub fn ahora_local() -> chrono::NaiveDateTime {
    // Con OXIDO_HORA_FIJA=2026-12-25T10:30 el reloj queda clavado en esa hora local: así las
    // capturas de pantalla (scripts/capturas.sh) salen iguales cada vez que se rehacen.
    static FIJA: std::sync::OnceLock<Option<chrono::NaiveDateTime>> = std::sync::OnceLock::new();
    let fija = FIJA.get_or_init(|| std::env::var("OXIDO_HORA_FIJA").ok().and_then(|t| chrono::NaiveDateTime::parse_from_str(t.trim(), "%Y-%m-%dT%H:%M").ok()));
    fija.unwrap_or_else(|| hora_local_de(chrono::Utc::now()))
}

/// La hora local que corresponde a un instante dado.
pub fn hora_local_de(instante: chrono::DateTime<chrono::Utc>) -> chrono::NaiveDateTime {
    match ZONA.get() {
        Some(z) => instante.with_timezone(z).naive_local(),
        None => instante.with_timezone(&chrono::Local).naive_local(),
    }
}

/// Dónde se anota que una app ya dejó sus archivos de ejemplo en su carpeta: al lado de la
/// carpeta, no dentro (adentro solo va lo de la persona). Si la marca estaba adentro, de una
/// versión anterior, se saca.
pub(crate) fn marca_de_ejemplos(carpeta: &std::path::Path) -> std::path::PathBuf {
    let nombre = carpeta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let marca = carpeta.with_file_name(format!("{nombre}.ejemplos"));
    let vieja = carpeta.join(".ejemplos");
    if vieja.exists() {
        if marca.exists() {
            let _ = std::fs::remove_file(&vieja);
        } else {
            let _ = std::fs::rename(&vieja, &marca);
        }
    }
    marca
}

/// Un tamaño en bytes, dicho corto: «1,2 MB».
pub(crate) fn tamano_legible(bytes: u64) -> String {
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if b < 1024.0 * 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", b / (1024.0 * 1024.0)).replace('.', ",")
    } else {
        format!("{:.1} GB", b / (1024.0 * 1024.0 * 1024.0)).replace('.', ",")
    }
}

/// El instante que corresponde a una hora local (si esa hora existe: en un cambio de hora
/// hay horas que no).
pub fn instante_de_hora_local(local: chrono::NaiveDateTime) -> Option<chrono::DateTime<chrono::Utc>> {
    use chrono::TimeZone;
    match ZONA.get() {
        Some(z) => z.from_local_datetime(&local).earliest().map(|i| i.with_timezone(&chrono::Utc)),
        None => chrono::Local.from_local_datetime(&local).earliest().map(|i| i.with_timezone(&chrono::Utc)),
    }
}

pub fn fecha_larga() -> String {
    use chrono::Datelike;
    let n = ahora_local();
    format!("{} {} de {}", dias(n.weekday().num_days_from_monday()), n.day(), meses(n.month()))
}

pub fn hora() -> String {
    ahora_local().format("%H:%M").to_string()
}

#[cfg(feature = "ventana")]
impl eframe::App for OsApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

impl OsApp {
    /// Dibuja un fotograma completo del sistema.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let pal = self.colors();
        ctx.set_visuals(if self.settings.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        // Teclas pulsadas en el teclado en pantalla durante el fotograma anterior.
        self.kb.begin_frame(&ctx);
        // La música sigue sonando aunque la app esté en segundo plano.
        if self.music.tick(now) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        // Un video corre solo mientras su app está a la vista.
        self.video_al_dia(self.phase == Phase::Desktop && self.current == Some(AppId::Video));
        // Instalaciones del gestor de apps que terminaron.
        for id in self.tick_installs(now) {
            self.notify(&ctx, format!("{} instalada", id.name()));
            if self.current == Some(AppId::Terminal) {
                self.term.lines.push(format!("{} instalada", id.name()));
            }
        }

        // Datos del equipo: reales si los hay (tablet); si no, batería simulada.
        if self.equipo.actualizar(now) {
            let l = self.equipo.lectura.clone();
            if let Some(b) = l.bateria {
                self.battery = b;
            }
            self.charging = l.cargando.unwrap_or(false);
            if let Some(w) = l.wifi {
                self.settings.wifi = w;
                self.settings.wifi_ssid = w.then(|| l.red.clone().unwrap_or_else(|| "Red Wi-Fi".into()));
            }
        }
        if self.equipo.lectura.bateria.is_none() {
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            let drain = if self.settings.saver { 0.004 } else { 0.008 + 0.01 * self.settings.brightness };
            self.battery = (self.battery - drain * dt).max(1.0);
        }
        self.equipo.poner_brillo(self.settings.brightness);
        // Guardar lo que cambió (a lo más una vez cada par de segundos).
        self.guardar_si_cambio(now);
        // La tecla «atrás» de Android (o Escape en el PC) hace lo mismo que el botón Atrás.
        if self.phase == Phase::Desktop && ctx.input(|i| i.key_pressed(egui::Key::BrowserBack)) {
            self.go_back();
        }

        // El sistema ocupa siempre la pantalla entera, de borde a borde.
        let full = ctx.content_rect();
        ui.scope_builder(UiBuilder::new().max_rect(full), |ui| {
            ui.set_clip_rect(full);
            ui.painter().rect_filled(full, 0.0, pal.bg);
            match self.phase {
                Phase::Boot(start) => self.ui_boot(ui, full, now, start),
                Phase::Lock => self.ui_lock(ui, full),
                Phase::Desktop => self.ui_desktop(ui, full, now, pal),
            }
        });
        if self.phase == Phase::Desktop {
            self.kb.end_frame(&ctx);
        } else {
            self.kb.target = None;
        }
        // La pantalla de un computador, si está transmitiendo: tapa todo lo demás.
        self.segunda_al_dia(&ctx, full, now);
        // Un PC pide pasar por el puerto de diagnóstico: se pregunta por encima de todo,
        // también de la pantalla de bloqueo, salvo que tenga PIN: ahí contesta solo quien lo
        // sabe. Para ver los archivos se pregunta solo con el equipo desbloqueado.
        if self.puerto.pregunta && !self.pide_pin() {
            self.ui_pregunta_usb(&ctx, full, pal, false);
        } else if self.archivos_usb.pregunta && self.phase == Phase::Desktop {
            self.ui_pregunta_usb(&ctx, full, pal, true);
        } else if self.phase == Phase::Desktop {
            self.ui_pregunta_bluetooth(&ctx, full, pal);
        }

        // El teclado del PIN, cuando se pone o se cambia desde Ajustes.
        if self.phase == Phase::Desktop && self.teclado_pin.is_some() {
            self.ui_cambiar_pin(&ctx, full, pal, now);
        }

        // Brillo: si el equipo no cambia el brillo de verdad, se oscurece el dibujo.
        let dim = ((1.0 - self.settings.brightness) * 0.65 * 255.0) as u8;
        if dim > 0 && !self.equipo.brillo_real {
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("brillo")));
            p.rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(dim));
        }

        let animating = matches!(self.phase, Phase::Boot(_)) || self.current == Some(AppId::Monitor) || self.toast.is_some() || !self.store.installing.is_empty();
        if animating {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        self.handle_screenshot(&ctx);
    }
}

impl OsApp {
    /// «¿Dejar pasar a este computador?», para el puerto de diagnóstico o para los documentos.
    /// La respuesta queda en `puerto.respuesta` o en `archivos_usb.respuesta`.
    fn ui_pregunta_usb(&mut self, ctx: &egui::Context, full: Rect, pal: Palette, documentos: bool) {
        let (titulo, explicacion) = if documentos {
            (
                "¿Mostrarle tus archivos a este computador?",
                "Un computador conectado por el cable USB pide ver los archivos de la tablet. Podrá ver, copiar, cambiar y borrar lo que hay en Documentos, en Música, en Videos y en Fotos, y nada más, hasta que se desconecte.",
            )
        } else {
            (
                "¿Dejar pasar a este computador?",
                "Un computador conectado por el cable USB pide usar el puerto de diagnóstico. Podrá ver la pantalla, manejar la tablet y leer y cambiar sus datos, hasta que se desconecte.",
            )
        };
        if let Some(si) = pregunta_encima(ctx, full, pal, titulo, explicacion, "No permitir", Some("Permitir")) {
            let puerta = if documentos { &mut self.archivos_usb } else { &mut self.puerto };
            puerta.respuesta = Some(si);
            puerta.pregunta = false;
        }
    }

    /// Lo que un aparato Bluetooth necesita que la persona conteste para emparejarse.
    fn ui_pregunta_bluetooth(&mut self, ctx: &egui::Context, full: Rect, pal: Palette) {
        let Some(p) = &self.bluetooth.vista.pregunta else { return };
        let (nombre, codigo) = (&p.nombre, p.codigo);
        let codigo = format!("{:03} {:03}", codigo / 1000, codigo % 1000);
        let respuesta = if p.escribirlo {
            let texto = format!("Escribe este número en «{nombre}» y confirma ahí:\n\n{codigo}");
            pregunta_encima(ctx, full, pal, "Emparejar por Bluetooth", &texto, "Cancelar", None)
        } else {
            let texto = format!("¿«{nombre}» muestra este mismo número?\n\n{codigo}\n\nSi es otro, alguien más podría estar metiéndose entre los dos.");
            pregunta_encima(ctx, full, pal, "Emparejar por Bluetooth", &texto, "No es el mismo", Some("Es el mismo"))
        };
        if let Some(si) = respuesta {
            self.bluetooth.vista.pregunta = None;
            self.bluetooth.pedir(bluetooth::Pedido::Contestar(si));
        }
    }

    /// Lo que se le dice a la persona, en la barra de arriba, sobre el cable USB.
    fn letrero_usb(&self) -> Option<&'static str> {
        match (self.puerto.conectado, self.archivos_usb.conectado) {
            (true, true) => Some("USB: un computador conectado y viendo tus archivos"),
            (true, false) => Some("USB: un computador conectado"),
            (false, true) => Some("USB: un computador viendo tus archivos"),
            (false, false) => None,
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot_path.clone() else { return };
        self.frame += 1;
        ctx.request_repaint();
        let image = self.shot_slot.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = image {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| {
                let [r, g, b, _] = c.to_array();
                [r, g, b, 255]
            }).collect();
            if let Some(dir) = std::path::Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match image::save_buffer(&path, &bytes, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
                Ok(()) => eprintln!("captura guardada en {path}"),
                Err(e) => eprintln!("no se pudo guardar la captura: {e}"),
            }
            self.shot_path = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let due = match self.shot_requested_at {
            None => self.frame >= 120,
            Some(f) => self.frame >= f + 60,
        };
        if due {
            let slot = self.shot_slot.clone();
            let c2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
                c2.request_repaint();
            });
            self.shot_requested_at = Some(self.frame);
        }
        if self.frame > 2000 {
            eprintln!("no llegó la captura; saliendo");
            std::process::exit(1);
        }
    }

    // ---------- arranque ----------
    fn ui_boot(&mut self, ui: &mut Ui, full: Rect, now: f64, start: f64) {
        let start = if start == 0.0 && now > 0.0 && self.boot_time == 0.0 {
            self.phase = Phase::Boot(now);
            now
        } else {
            start
        };
        let t = (now - start) as f32;
        let p = ui.painter();
        p.rect_filled(full, 0.0, Color32::from_rgb(10, 10, 14));
        let c = full.center() - vec2(0.0, 90.0);
        // Engranaje.
        let ang = t * 0.8;
        let orange = Color32::from_rgb(255, 122, 69);
        for i in 0..12 {
            let a = ang + i as f32 * std::f32::consts::TAU / 12.0;
            let d = vec2(a.cos(), a.sin());
            p.line_segment([c + d * 44.0, c + d * 62.0], Stroke::new(12.0, orange));
        }
        p.circle_filled(c, 50.0, orange);
        p.circle_filled(c, 26.0, Color32::from_rgb(10, 10, 14));
        p.text(c + vec2(0.0, 100.0), Align2::CENTER_CENTER, "Óxido OS", FontId::proportional(40.0), Color32::WHITE);
        p.text(
            c + vec2(0.0, 138.0),
            Align2::CENTER_CENTER,
            format!("para {}", perfil::actual().linea_breve()),
            FontId::proportional(16.0),
            Color32::from_gray(150),
        );
        let total = 4.0;
        let prog = (t / total).clamp(0.0, 1.0);
        let bar = Rect::from_center_size(c + vec2(0.0, 180.0), vec2(320.0, 6.0));
        p.rect_filled(bar, 3.0, Color32::from_gray(40));
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * prog, 6.0)), 3.0, orange);

        let log = [
            "[0.000] oxido 0.2.0 — hola desde Rust",
            &format!("[0.012] {}", perfil::actual().linea_nucleos_del_arranque()),
            &format!("[0.031] memoria: {} MiB detectados", self.mem_total()),
            &format!("[0.140] pantalla: panel de {}x{}, 32 bits por punto", perfil::actual().pantalla.ancho, perfil::actual().pantalla.alto),
            "[0.402] táctil: panel capacitivo listo",
            "[0.760] almacenamiento: eMMC montado en /",
            "[1.120] wlan0: interfaz Wi-Fi lista",
            "[1.500] iniciando compositor y escritorio…",
        ];
        let shown = ((t / total) * log.len() as f32 * 1.1) as usize;
        for (i, l) in log.iter().take(shown.min(log.len())).enumerate() {
            p.text(
                pos2(full.left() + 24.0, full.bottom() - 24.0 - (log.len() - i) as f32 * 18.0),
                Align2::LEFT_CENTER,
                *l,
                FontId::monospace(12.0),
                Color32::from_rgb(120, 200, 140),
            );
        }
        let skip = labeled(ui, full, Id::unique("boot"), Sense::click(), "Saltar arranque");
        if t > total + 0.4 || skip.clicked() {
            self.boot_time = now;
            self.bloquear();
        }
    }

    // ---------- pantalla de bloqueo ----------
    fn ui_lock(&mut self, ui: &mut Ui, full: Rect) {
        if self.teclado_pin.is_some() {
            self.ui_lock_pin(ui, full);
            return;
        }
        let resp = labeled(ui, full, Id::unique("lock"), Sense::click_and_drag(), "Desbloquear");
        if resp.dragged() {
            self.lock_drag = (self.lock_drag - resp.drag_delta().y).max(0.0);
        }
        if resp.drag_stopped() {
            if self.lock_drag > 120.0 {
                self.abrir_bloqueo();
            }
            self.lock_drag = 0.0;
        }
        if resp.clicked() || ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter)) {
            self.abrir_bloqueo();
            self.lock_drag = 0.0;
        }
        let off = -self.lock_drag;
        let p = ui.painter();
        wallpaper(p, full, self.settings.wallpaper);
        p.rect_filled(full, 0.0, Color32::from_black_alpha(70));
        let c = pos2(full.center().x, full.top() + full.height() * 0.30 + off);
        p.text(c, Align2::CENTER_CENTER, hora(), FontId::proportional(110.0), Color32::WHITE);
        p.text(c + vec2(0.0, 80.0), Align2::CENTER_CENTER, fecha_larga(), FontId::proportional(24.0), Color32::from_white_alpha(220));
        // Notificaciones.
        let card = Rect::from_center_size(c + vec2(0.0, 170.0), vec2(420.0, 64.0));
        p.rect_filled(card, 16.0, Color32::from_white_alpha(30));
        app_icon(p, Rect::from_center_size(card.left_center() + vec2(36.0, 0.0), vec2(36.0, 36.0)), AppId::Guide);
        p.text(card.left_top() + vec2(66.0, 14.0), Align2::LEFT_TOP, "Guía tablet", FontId::proportional(15.0), Color32::WHITE);
        let done = self.guide_done.iter().filter(|d| **d).count();
        p.text(
            card.left_top() + vec2(66.0, 36.0),
            Align2::LEFT_TOP,
            format!("{} de {} pasos hechos para llevar Óxido OS a tu tablet", done, self.guide_done.len()),
            FontId::proportional(13.0),
            Color32::from_white_alpha(200),
        );
        // Candado y pista.
        let lc = pos2(full.center().x, full.bottom() - 110.0 + off);
        p.rect_filled(Rect::from_center_size(lc + vec2(0.0, 6.0), vec2(30.0, 24.0)), 5.0, Color32::WHITE);
        p.circle_stroke(lc - vec2(0.0, 8.0), 9.0, Stroke::new(3.5, Color32::WHITE));
        p.text(
            lc + vec2(0.0, 50.0),
            Align2::CENTER_CENTER,
            "Desliza hacia arriba o toca para desbloquear",
            FontId::proportional(16.0),
            Color32::from_white_alpha(220),
        );
        // Bloqueada, pero si un computador la está manejando o mirando por USB, que se vea.
        let pide_pasar = self.puerto.pregunta && self.bloqueo.hay_pin();
        if let Some(letrero) = if pide_pasar { Some("Un computador pide pasar: desbloquea para contestarle") } else { self.letrero_usb() } {
            p.text(lc + vec2(0.0, 84.0), Align2::CENTER_CENTER, letrero, FontId::proportional(13.0), Color32::from_rgb(255, 196, 120));
        }
    }

    // ---------- escritorio ----------
    fn ui_desktop(&mut self, ui: &mut Ui, full: Rect, now: f64, pal: Palette) {
        let status = Rect::from_min_size(full.min, vec2(full.width(), STATUS_H));
        let nav = Rect::from_min_max(pos2(full.left(), full.bottom() - NAV_H), full.max);
        // Con el teclado abierto, la app se encoge para que el campo no quede tapado.
        let kb_h = if self.kb.visible() && !self.show_recents {
            keyboard::HEIGHT.min((full.height() - STATUS_H - NAV_H) * 0.55)
        } else {
            0.0
        };
        let area = Rect::from_min_max(pos2(full.left(), status.bottom()), pos2(full.right(), nav.top() - kb_h));

        wallpaper(ui.painter(), full, self.settings.wallpaper);

        if let Some(id) = self.current {
            self.ui_app_frame(ui, area, id, pal);
        } else {
            self.ui_home(ui, area);
        }
        if self.show_recents {
            self.ui_recents(ui, area);
        }
        if kb_h > 0.0 {
            let kb_rect = Rect::from_min_max(pos2(full.left(), area.bottom()), pos2(full.right(), nav.top()));
            self.kb.ui(ui, kb_rect, pal);
        }

        self.ui_status_bar(ui, status);
        self.ui_nav_bar(ui, nav);
        if self.quick_panel {
            self.ui_quick_panel(ui, full, status);
        }
        // Aviso flotante.
        if let Some((msg, t)) = self.toast.clone() {
            if now - t > 2.5 {
                self.toast = None;
            } else {
                let p = ui.painter();
                let galley = p.layout_no_wrap(msg, FontId::proportional(15.0), Color32::WHITE);
                let r = Rect::from_center_size(
                    pos2(full.center().x, nav.top() - 40.0),
                    galley.size() + vec2(32.0, 18.0),
                );
                p.rect_filled(r, 18.0, Color32::from_black_alpha(200));
                p.galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
            }
        }
    }

    fn ui_home(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        // Widget de reloj.
        let tl = area.left_top() + vec2(56.0, 40.0);
        p.text(tl, Align2::LEFT_TOP, hora(), FontId::proportional(84.0), Color32::WHITE);
        p.text(tl + vec2(4.0, 100.0), Align2::LEFT_TOP, fecha_larga(), FontId::proportional(22.0), Color32::from_white_alpha(230));

        // Tarjetas: a la derecha en horizontal; bajo el reloj, una al lado de la otra, en vertical.
        let portrait = area.width() < area.height();
        let card_w = if portrait { ((area.width() - 126.0) / 2.0).min(300.0) } else { 300.0 };
        let c1 = if portrait {
            Rect::from_min_size(pos2(area.left() + 56.0, area.top() + 170.0), vec2(card_w, 120.0))
        } else {
            Rect::from_min_size(pos2(area.right() - card_w - 56.0, area.top() + 40.0), vec2(card_w, 120.0))
        };
        p.rect_filled(c1, 20.0, Color32::from_black_alpha(70));
        p.text(c1.left_top() + vec2(18.0, 14.0), Align2::LEFT_TOP, "Tablet", FontId::proportional(14.0), Color32::from_white_alpha(180));
        p.text(c1.left_top() + vec2(18.0, 36.0), Align2::LEFT_TOP, format!("Batería {:.0}%", self.battery), FontId::proportional(22.0), Color32::WHITE);
        let bar = Rect::from_min_size(c1.left_top() + vec2(18.0, 72.0), vec2(card_w - 36.0, 8.0));
        p.rect_filled(bar, 4.0, Color32::from_white_alpha(40));
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * self.battery / 100.0, 8.0)), 4.0, Color32::from_rgb(120, 230, 140));
        p.text(
            c1.left_top() + vec2(18.0, 90.0),
            Align2::LEFT_TOP,
            format!("Memoria {} / {} MiB · {} apps abiertas", self.mem_used(), self.mem_total(), self.open.len()),
            FontId::proportional(13.0),
            Color32::from_white_alpha(200),
        );
        let c2 = if portrait {
            Rect::from_min_size(c1.right_top() + vec2(14.0, 0.0), vec2(card_w, 120.0))
        } else {
            Rect::from_min_size(c1.left_bottom() + vec2(0.0, 14.0), vec2(card_w, 96.0))
        };
        let note_resp = labeled(ui, c2, Id::unique("note_widget"), Sense::click(), "Widget de notas");
        p.rect_filled(c2, 20.0, Color32::from_rgba_unmultiplied(255, 205, 80, if note_resp.hovered() { 70 } else { 50 }));
        let (title, body) = self
            .notes
            .first()
            .map(|n| (n.title.clone(), n.body.lines().take(3).map(|l| l.trim_start_matches("- ").trim_end_matches(':')).collect::<Vec<_>>().join(" · ")))
            .unwrap_or(("Notas".into(), "Sin notas".into()));
        p.text(c2.left_top() + vec2(18.0, 14.0), Align2::LEFT_TOP, title, FontId::proportional(16.0), Color32::WHITE);
        let g = p.layout(body, FontId::proportional(13.0), Color32::from_white_alpha(220), card_w - 36.0);
        p.galley(c2.left_top() + vec2(18.0, 42.0), g, Color32::WHITE);
        if note_resp.clicked() {
            self.sel_note = 0;
            self.open_app(AppId::Notes);
        }

        // Rejilla de apps.
        let size = self.settings.icon_size;
        let cell = vec2(size + 64.0, size + 46.0);
        let home_apps: Vec<AppId> = AppId::ALL.iter().copied().filter(|a| self.installed.contains(a)).collect();
        // Cuatro columnas; con la tablet apaisada, las que hagan falta para que las apps quepan
        // en tres filas sin llegar a la barra de abajo (mientras el ancho alcance).
        let caben = (((c1.left() - 16.0) - (area.left() + 16.0)) / cell.x).floor().max(4.0) as usize;
        let cols = if portrait { 4usize } else { home_apps.len().div_ceil(3).clamp(4, caben) };
        let grid_w = cell.x * cols as f32;
        let dock_h = size + 28.0;
        let grid_top = if portrait { c2.bottom() + 50.0 } else { area.top() + 210.0 };
        // Centrada, pero sin llegar nunca a las tarjetas de la derecha.
        let centered = area.center().x - grid_w / 2.0;
        let left = if portrait { centered } else { centered.min(c1.left() - 16.0 - grid_w).max(area.left() + 16.0) };
        let mut clicked = None;
        for (i, id) in home_apps.iter().enumerate() {
            let (r, c) = (i / cols, i % cols);
            let cell_rect = Rect::from_min_size(pos2(left + c as f32 * cell.x, grid_top + r as f32 * cell.y), cell);
            let icon = Rect::from_center_size(pos2(cell_rect.center().x, cell_rect.top() + size / 2.0 + 4.0), vec2(size, size));
            let resp = labeled(ui, cell_rect, Id::unique(("icon", i)), Sense::click(), id.name());
            let icon = if resp.hovered() { icon.expand(3.0) } else { icon };
            app_icon(&p, icon, *id);
            let lp = pos2(cell_rect.center().x, icon.bottom() + 16.0);
            p.text(lp + vec2(1.0, 1.0), Align2::CENTER_CENTER, id.name(), FontId::proportional(14.0), Color32::from_black_alpha(120));
            p.text(lp, Align2::CENTER_CENTER, id.name(), FontId::proportional(14.0), Color32::WHITE);
            if resp.clicked() {
                clicked = Some(*id);
            }
        }
        // Dock.
        let dock_apps: Vec<AppId> = [AppId::Files, AppId::Pdf, AppId::Notes, AppId::Terminal, AppId::Store]
            .into_iter()
            .filter(|a| self.installed.contains(a))
            .collect();
        let dsize = size * 0.8;
        let dock_w = dock_apps.len() as f32 * (dsize + 26.0) + 26.0;
        let dock = Rect::from_center_size(pos2(area.center().x, area.bottom() - dock_h / 2.0 - 14.0), vec2(dock_w, dock_h));
        p.rect_filled(dock, 28.0, Color32::from_white_alpha(38));
        for (i, id) in dock_apps.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(dock.left() + 26.0 + i as f32 * (dsize + 26.0), dock.center().y - dsize / 2.0),
                vec2(dsize, dsize),
            );
            let resp = labeled(ui, r, Id::unique(("dock", i)), Sense::click(), format!("Dock {}", id.name()));
            app_icon(&p, if resp.hovered() { r.expand(3.0) } else { r }, *id);
            if self.open.contains(id) {
                p.circle_filled(pos2(r.center().x, r.bottom() + 7.0), 2.5, Color32::WHITE);
            }
            if resp.clicked() {
                clicked = Some(*id);
            }
        }
        if let Some(id) = clicked {
            self.open_app(id);
        }
    }

    fn ui_app_frame(&mut self, ui: &mut Ui, area: Rect, id: AppId, pal: Palette) {
        let p = ui.painter().clone();
        p.rect_filled(area, 0.0, pal.bg);
        let title = Rect::from_min_size(area.min, vec2(area.width(), 46.0));
        let (a, b) = id.colors();
        gradient(&p, title, a, b);
        app_icon(&p, Rect::from_center_size(title.left_center() + vec2(30.0, 0.0), vec2(28.0, 28.0)), id);
        p.text(title.left_center() + vec2(56.0, 0.0), Align2::LEFT_CENTER, id.name(), FontId::proportional(19.0), Color32::WHITE);
        // Botones de la barra de título.
        let close = Rect::from_center_size(title.right_center() - vec2(28.0, 0.0), vec2(34.0, 34.0));
        let minim = close.translate(vec2(-44.0, 0.0));
        let rc = labeled(ui, close, Id::unique("app_close"), Sense::click(), "Cerrar app");
        let rm = labeled(ui, minim, Id::unique("app_min"), Sense::click(), "Minimizar app");
        if rc.hovered() {
            p.circle_filled(close.center(), 17.0, Color32::from_white_alpha(40));
        }
        if rm.hovered() {
            p.circle_filled(minim.center(), 17.0, Color32::from_white_alpha(40));
        }
        let s = Stroke::new(2.2, Color32::WHITE);
        let cc = close.center();
        p.line_segment([cc + vec2(-7.0, -7.0), cc + vec2(7.0, 7.0)], s);
        p.line_segment([cc + vec2(7.0, -7.0), cc + vec2(-7.0, 7.0)], s);
        let mc = minim.center();
        p.line_segment([mc + vec2(-8.0, 0.0), mc + vec2(8.0, 0.0)], s);
        if rc.clicked() {
            self.close_app(id);
            return;
        }
        if rm.clicked() {
            self.current = None;
            return;
        }

        let content = Rect::from_min_max(pos2(area.left(), title.bottom()), area.max);
        ui.scope_builder(UiBuilder::new().max_rect(content).id_salt(("app", id as u8)), |ui| {
            ui.set_clip_rect(content);
            match id {
                AppId::Settings => self.app_settings(ui, content, pal),
                AppId::Notes => self.app_notes(ui, content, pal),
                AppId::Terminal => self.app_terminal(ui, content, pal),
                AppId::Paint => self.app_paint(ui, content, pal),
                AppId::Calc => self.app_calc(ui, content, pal),
                AppId::Files => self.app_files(ui, content, pal),
                AppId::Monitor => self.app_monitor(ui, content, pal),
                AppId::Guide => self.app_guide(ui, content, pal),
                AppId::Pdf => self.app_pdf(ui, content, pal),
                AppId::Grid => self.app_grid(ui, content, pal),
                AppId::Word => self.app_word(ui, content, pal),
                AppId::Deck => self.app_deck(ui, content, pal),
                AppId::Music => self.app_music(ui, content, pal),
                AppId::Video => self.app_video(ui, content, pal),
                AppId::Photos => self.app_fotos(ui, content, pal),
                AppId::Second => self.app_segunda(ui, content, pal),
                AppId::Store => self.app_store(ui, content, pal),
            }
        });
    }

    fn ui_recents(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        let block = labeled(ui, area, Id::unique("recents_bg"), Sense::click(), "Fondo recientes");
        p.rect_filled(area, 0.0, Color32::from_black_alpha(170));
        if self.open.is_empty() {
            p.text(area.center(), Align2::CENTER_CENTER, "No hay apps recientes", FontId::proportional(22.0), Color32::WHITE);
            if block.clicked() {
                self.show_recents = false;
            }
            return;
        }
        let list: Vec<AppId> = self.open.iter().rev().copied().collect();
        let card = vec2(250.0, 360.0);
        let gap = 28.0;
        let total = list.len() as f32 * (card.x + gap) - gap;
        let start_x = (area.center().x - total / 2.0).max(area.left() + 30.0);
        let mut action: Option<(AppId, bool)> = None;
        for (i, id) in list.iter().enumerate() {
            let r = Rect::from_min_size(pos2(start_x + i as f32 * (card.x + gap), area.center().y - card.y / 2.0 - 10.0), card);
            let resp = labeled(ui, r, Id::unique(("recent", *id as u8)), Sense::click(), format!("Reciente {}", id.name()));
            let pal = self.colors();
            p.rect_filled(r.translate(vec2(0.0, 6.0)), 18.0, Color32::from_black_alpha(80));
            p.rect_filled(r, 18.0, pal.panel);
            let head = Rect::from_min_size(r.min, vec2(r.width(), 44.0));
            let (a, b) = id.colors();
            p.rect_filled(head, CornerRadius { nw: 18, ne: 18, sw: 0, se: 0 }, lerp_color(a, b, 0.5));
            p.text(head.left_center() + vec2(16.0, 0.0), Align2::LEFT_CENTER, id.name(), FontId::proportional(16.0), Color32::WHITE);
            app_icon(&p, Rect::from_center_size(r.center() + vec2(0.0, 20.0), vec2(90.0, 90.0)), *id);
            if resp.hovered() {
                p.rect_stroke(r, 18.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
            }
            let x = Rect::from_center_size(head.right_center() - vec2(22.0, 0.0), vec2(28.0, 28.0));
            let xr = labeled(ui, x, Id::unique(("recent_x", *id as u8)), Sense::click(), format!("Cerrar {}", id.name()));
            p.circle_filled(x.center(), 13.0, Color32::from_black_alpha(if xr.hovered() { 120 } else { 60 }));
            let xc = x.center();
            let xs = Stroke::new(2.0, Color32::WHITE);
            p.line_segment([xc + vec2(-5.0, -5.0), xc + vec2(5.0, 5.0)], xs);
            p.line_segment([xc + vec2(5.0, -5.0), xc + vec2(-5.0, 5.0)], xs);
            if xr.clicked() {
                action = Some((*id, true));
            } else if resp.clicked() {
                action = Some((*id, false));
            }
        }
        let all = Rect::from_center_size(pos2(area.center().x, area.bottom() - 40.0), vec2(160.0, 40.0));
        let ar = labeled(ui, all, Id::unique("close_all"), Sense::click(), "Cerrar todo");
        p.rect_filled(all, 20.0, Color32::from_white_alpha(if ar.hovered() { 70 } else { 45 }));
        p.text(all.center(), Align2::CENTER_CENTER, "Cerrar todo", FontId::proportional(16.0), Color32::WHITE);
        if ar.clicked() {
            self.open.clear();
            self.current = None;
            self.show_recents = false;
            return;
        }
        match action {
            Some((id, true)) => self.close_app(id),
            Some((id, false)) => self.open_app(id),
            None => {
                if block.clicked() {
                    self.show_recents = false;
                }
            }
        }
    }

    fn ui_status_bar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let resp = labeled(ui, r, Id::unique("status"), Sense::click_and_drag(), "Panel rápido");
        if resp.clicked() || (resp.dragged() && resp.drag_delta().y > 2.0) {
            self.quick_panel = !self.quick_panel || resp.dragged();
        }
        let solid = self.current.is_some();
        p.rect_filled(r, 0.0, if solid { Color32::from_black_alpha(200) } else { Color32::from_black_alpha(40) });
        let y = r.center().y;
        p.text(pos2(r.left() + 18.0, y), Align2::LEFT_CENTER, hora(), FontId::proportional(15.0), Color32::WHITE);
        let mut izquierda = r.left() + 70.0;
        if self.settings.dnd {
            let escrito = p.text(pos2(izquierda, y), Align2::LEFT_CENTER, "No molestar", FontId::proportional(12.0), Color32::WHITE);
            izquierda = escrito.right() + 14.0;
        }
        // Que se note siempre cuando un computador está manejando la tablet o viendo sus archivos.
        if let Some(letrero) = self.letrero_usb() {
            p.text(pos2(izquierda, y), Align2::LEFT_CENTER, letrero, FontId::proportional(12.0), Color32::from_rgb(255, 196, 120));
        }
        // Derecha: batería, wifi, bluetooth.
        let mut x = r.right() - 16.0;
        let pct = format!("{:.0}%", self.battery);
        let tr = p.text(pos2(x, y), Align2::RIGHT_CENTER, pct, FontId::proportional(14.0), Color32::WHITE);
        x = tr.left() - 8.0;
        let bat = Rect::from_min_size(pos2(x - 26.0, y - 6.0), vec2(24.0, 12.0));
        p.rect_stroke(bat, 3.0, Stroke::new(1.4, Color32::WHITE), StrokeKind::Inside);
        p.rect_filled(Rect::from_min_size(pos2(bat.right(), y - 3.0), vec2(2.0, 6.0)), 1.0, Color32::WHITE);
        let fill_col = if self.charging {
            Color32::from_rgb(120, 230, 140) // cargando
        } else if self.battery < 15.0 {
            Color32::from_rgb(255, 90, 80)
        } else {
            Color32::WHITE
        };
        p.rect_filled(
            Rect::from_min_size(bat.min + vec2(2.5, 2.5), vec2((bat.width() - 5.0) * self.battery / 100.0, bat.height() - 5.0)),
            1.0,
            fill_col,
        );
        x = bat.left() - 14.0;
        if self.settings.airplane {
            p.text(pos2(x, y), Align2::RIGHT_CENTER, "Avión", FontId::proportional(12.0), Color32::WHITE);
            x -= 44.0;
        } else if self.wifi.disponible {
            // Donde lo maneja Óxido OS: se ve si está encendido de verdad, y las barras dicen con
            // cuánta fuerza llega la red (apagadas todas = encendido, sin conexión).
            if self.wifi.vista.encendido == wifi::Encendido::Listo {
                let barras = self.wifi.vista.conexion.as_ref().map(|c| c.barras().max(1)).unwrap_or(0);
                for i in 0..4u8 {
                    let h = 3.0 + i as f32 * 3.0;
                    let bx = x - 17.0 + i as f32 * 4.5;
                    let col = if i < barras { Color32::WHITE } else { Color32::from_white_alpha(70) };
                    p.rect_filled(Rect::from_min_size(pos2(bx, y + 6.0 - h), vec2(3.2, h)), 1.0, col);
                }
                x -= 28.0;
            }
        } else if self.settings.wifi {
            // Icono Wi-Fi: tres barras crecientes.
            for i in 0..3 {
                let h = 4.0 + i as f32 * 4.0;
                let bx = x - 14.0 + i as f32 * 5.0;
                let col = if self.settings.wifi_ssid.is_some() { Color32::WHITE } else { Color32::from_white_alpha(90) };
                p.rect_filled(Rect::from_min_size(pos2(bx, y + 6.0 - h), vec2(3.5, h)), 1.0, col);
            }
            x -= 26.0;
        }
        // Donde lo maneja Óxido OS, se ve si está andando de verdad y si hay algo conectado.
        let bt = if self.bluetooth.disponible {
            use bluetooth::{Encendido, Enlace};
            let v = &self.bluetooth.vista;
            let conectado = v.aparatos.iter().any(|a| matches!(a.enlace, Enlace::Conectado | Enlace::Sonido));
            (v.encendido == Encendido::Listo).then_some(if conectado { Color32::WHITE } else { Color32::from_white_alpha(90) })
        } else {
            (self.settings.bluetooth && !self.settings.airplane).then_some(Color32::WHITE)
        };
        if let Some(color) = bt {
            p.text(pos2(x, y), Align2::RIGHT_CENTER, "BT", FontId::proportional(12.0), color);
        }
        let ch = r.center();
        let cs = Stroke::new(1.5, Color32::from_white_alpha(120));
        p.line_segment([ch + vec2(-6.0, -2.0), ch + vec2(0.0, 3.0)], cs);
        p.line_segment([ch + vec2(0.0, 3.0), ch + vec2(6.0, -2.0)], cs);
    }

    fn ui_nav_bar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0.0, Color32::from_black_alpha(if self.current.is_some() { 230 } else { 60 }));
        let c = r.center();
        let spots = [c - vec2(150.0, 0.0), c, c + vec2(150.0, 0.0)];
        let s = Stroke::new(2.4, Color32::WHITE);
        for (i, pt) in spots.iter().enumerate() {
            let hit = Rect::from_center_size(*pt, vec2(90.0, NAV_H));
            let resp = labeled(ui, hit, Id::unique(("nav", i)), Sense::click(), ["Atrás", "Inicio", "Recientes"][i]);
            if resp.hovered() {
                p.circle_filled(*pt, 19.0, Color32::from_white_alpha(35));
            }
            match i {
                0 => {
                    // Atrás
                    p.add(Shape::convex_polygon(
                        vec![*pt + vec2(7.0, -9.0), *pt + vec2(7.0, 9.0), *pt + vec2(-9.0, 0.0)],
                        Color32::TRANSPARENT,
                        s,
                    ));
                }
                1 => {
                    p.circle_stroke(*pt, 9.0, s);
                }
                _ => {
                    p.rect_stroke(Rect::from_center_size(*pt, vec2(16.0, 16.0)), 3.0, s, StrokeKind::Inside);
                }
            }
            if resp.clicked() {
                match i {
                    0 => self.go_back(),
                    1 => {
                        self.current = None;
                        self.show_recents = false;
                        self.quick_panel = false;
                    }
                    _ => {
                        self.show_recents = !self.show_recents;
                        self.quick_panel = false;
                    }
                }
            }
        }
    }

    /// El botón Atrás de la barra de abajo.
    pub fn atras(&mut self) {
        self.go_back();
    }

    /// El botón Inicio: al escritorio, con los paneles cerrados (las apps siguen abiertas).
    pub fn ir_al_escritorio(&mut self) {
        self.quick_panel = false;
        self.show_recents = false;
        self.current = None;
    }

    fn go_back(&mut self) {
        if self.quick_panel {
            self.quick_panel = false;
        } else if self.show_recents {
            self.show_recents = false;
        } else if self.current == Some(AppId::Files) && self.files.open.is_some() {
            self.files.open = None;
        } else if self.current == Some(AppId::Files) && self.files.cwd != "/" {
            self.files.cwd = Vfs::parent(&self.files.cwd);
        } else if self.current == Some(AppId::Store) && self.store.detail.is_some() {
            self.store.detail = None;
        } else if self.current == Some(AppId::Pdf) && self.pdf_back() {
            // PDFCraft cerró una ventana o volvió a la biblioteca.
        } else if (self.current == Some(AppId::Grid) && self.grid_back())
            || (self.current == Some(AppId::Word) && self.word_back())
            || (self.current == Some(AppId::Deck) && self.deck_back())
            || (self.current == Some(AppId::Video) && self.video_back())
            || (self.current == Some(AppId::Photos) && self.fotos_back())
        {
            // Lo mismo en las otras apps de ArtCraft.
        } else {
            self.current = None;
        }
    }

    fn ui_quick_panel(&mut self, ui: &mut Ui, full: Rect, status: Rect) {
        let p = ui.painter().clone();
        let below = Rect::from_min_max(pos2(full.left(), status.bottom()), full.max);
        let bg = labeled(ui, below, Id::unique("qp_bg"), Sense::click(), "Cerrar panel");
        p.rect_filled(below, 0.0, Color32::from_black_alpha(110));
        let acciones = self.equipo.acciones();
        let alto_panel = if acciones.is_empty() { 400.0 } else { 458.0 };
        let panel = Rect::from_min_size(pos2(full.center().x - 340.0, status.bottom() + 6.0), vec2(680.0, alto_panel));
        let inside = labeled(ui, panel, Id::unique("qp_panel"), Sense::click(), "Panel");
        let _ = inside;
        p.rect_filled(panel, 24.0, Color32::from_rgba_unmultiplied(28, 30, 40, 245));
        p.text(panel.left_top() + vec2(24.0, 22.0), Align2::LEFT_CENTER, format!("{} · {}", hora(), fecha_larga()), FontId::proportional(16.0), Color32::WHITE);

        let toggles: [(&str, bool); 6] = [
            ("Wi-Fi", if self.wifi.disponible { self.settings.wifi_directo } else { self.settings.wifi }),
            ("Bluetooth", self.settings.bluetooth),
            ("Modo avión", self.settings.airplane),
            ("Modo oscuro", self.settings.dark),
            ("No molestar", self.settings.dnd),
            ("Rotación", self.settings.autorotate),
        ];
        let tile = vec2(98.0, 86.0);
        let mut flip = None;
        for (i, (name, on)) in toggles.iter().enumerate() {
            let r = Rect::from_min_size(panel.left_top() + vec2(20.0 + i as f32 * (tile.x + 7.0), 48.0), tile);
            let resp = labeled(ui, r, Id::unique(("qt", i)), Sense::click(), name.to_string());
            let col = if *on { Color32::from_rgb(255, 122, 69) } else { Color32::from_rgb(52, 55, 70) };
            p.rect_filled(r, 18.0, if resp.hovered() { lerp_color(col, Color32::WHITE, 0.1) } else { col });
            // Pequeño interruptor dibujado.
            let sw = Rect::from_center_size(r.center() - vec2(0.0, 14.0), vec2(34.0, 18.0));
            p.rect_filled(sw, 9.0, Color32::from_white_alpha(if *on { 90 } else { 40 }));
            let kx = if *on { sw.right() - 9.0 } else { sw.left() + 9.0 };
            p.circle_filled(pos2(kx, sw.center().y), 7.0, Color32::WHITE);
            p.text(r.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, *name, FontId::proportional(13.0), Color32::WHITE);
            p.text(
                r.center() + vec2(0.0, 32.0),
                Align2::CENTER_CENTER,
                if i == 0 && self.wifi.disponible {
                    let mut texto = self.wifi.en_una_palabra(*on && !self.settings.airplane);
                    if texto.chars().count() > 15 {
                        texto = texto.chars().take(14).chain(['…']).collect();
                    }
                    texto
                } else if i == 1 && self.bluetooth.disponible {
                    self.bluetooth.en_una_palabra(*on && !self.settings.airplane).to_string()
                } else if *on {
                    "Activado".to_string()
                } else {
                    "Desactivado".to_string()
                },
                FontId::proportional(10.5),
                Color32::from_white_alpha(190),
            );
            if resp.clicked() {
                flip = Some(i);
            }
        }
        // Con un equipo real, Wi-Fi, Bluetooth y modo avión no son interruptores de mentira: o los
        // maneja Android (se abren sus ajustes), o Óxido OS (el Bluetooth, en los equipos cuyo
        // perfil dice cómo), o todavía no se pueden cambiar.
        if let (Some(i), true) = (flip, self.equipo.es_real()) {
            let propio = match i {
                0 => self.wifi.disponible,
                1 => self.bluetooth.disponible,
                // El modo avión apaga lo que Óxido OS maneja.
                _ => self.wifi.disponible || self.bluetooth.disponible,
            };
            if i <= 2 && !propio {
                flip = None;
                if self.equipo.accion("ajustes-android") {
                    self.quick_panel = false;
                } else {
                    let ctx = ui.ctx().clone();
                    self.notify(&ctx, if i == 1 { "Óxido OS no sabe manejar el Bluetooth de este equipo" } else { "Óxido OS no sabe manejar el Wi-Fi de este equipo" });
                }
            }
        }
        if let Some(i) = flip {
            let s = &mut self.settings;
            match i {
                0 if self.wifi.disponible => s.wifi_directo = !s.wifi_directo,
                0 => s.wifi = !s.wifi,
                1 => s.bluetooth = !s.bluetooth,
                2 => s.airplane = !s.airplane,
                3 => s.dark = !s.dark,
                4 => s.dnd = !s.dnd,
                _ => s.autorotate = !s.autorotate,
            }
        }
        // Brillo.
        let br = Rect::from_min_size(panel.left_top() + vec2(20.0, 150.0), vec2(panel.width() - 40.0, 40.0));
        ui.scope_builder(UiBuilder::new().max_rect(br), |ui| {
            ui.horizontal_centered(|ui| {
                let l = ui.label(egui::RichText::new("Brillo").color(Color32::WHITE).size(15.0));
                ui.spacing_mut().slider_width = br.width() - 130.0;
                ui.add(egui::Slider::new(&mut self.settings.brightness, 0.15..=1.0).show_value(false)).labelled_by(l.id);
            });
        });
        // Notificaciones.
        p.text(panel.left_top() + vec2(24.0, 214.0), Align2::LEFT_CENTER, "Notificaciones", FontId::proportional(14.0), Color32::from_gray(170));
        let done = self.guide_done.iter().filter(|d| **d).count();
        let next = guide::STEPS.get(self.guide_step).map(|s| s.title).unwrap_or("");
        let mut items = [
            (AppId::Guide, "Guía tablet".to_string(), format!("{done}/{} pasos · siguiente: {next}", guide::STEPS.len())),
            (
                AppId::Settings,
                "Sistema".to_string(),
                match self.equipo.origen() {
                    "simulador" => "Óxido OS 0.2 funcionando en modo simulador".to_string(),
                    "Android" => "Óxido OS 0.2 sobre Android · datos reales de la tablet".to_string(),
                    _ => "Óxido OS 0.2 directo sobre el kernel · sin Android".to_string(),
                },
            ),
        ];
        // Con música sonando, su aviso ocupa el lugar del de sistema.
        if let (true, Some(t)) = (self.music.playing, self.music.track()) {
            items[1] = (AppId::Music, "Música".to_string(), format!("Sonando: {} · {}", t.title, t.artist));
        }
        let mut open = None;
        for (i, (id, t, body)) in items.iter().enumerate() {
            let r = Rect::from_min_size(panel.left_top() + vec2(20.0, 234.0 + i as f32 * 74.0), vec2(panel.width() - 40.0, 64.0));
            let resp = labeled(ui, r, Id::unique(("notif", i)), Sense::click(), t.to_string());
            p.rect_filled(r, 16.0, Color32::from_rgb(if resp.hovered() { 56 } else { 44 }, 47, 60));
            app_icon(&p, Rect::from_center_size(r.left_center() + vec2(32.0, 0.0), vec2(34.0, 34.0)), *id);
            p.text(r.left_top() + vec2(62.0, 14.0), Align2::LEFT_TOP, t, FontId::proportional(15.0), Color32::WHITE);
            p.text(r.left_top() + vec2(62.0, 36.0), Align2::LEFT_TOP, body, FontId::proportional(13.0), Color32::from_gray(190));
            if resp.clicked() {
                open = Some(*id);
            }
        }
        // Acciones del equipo (girar la pantalla, abrir los ajustes de Android…).
        let mut pedida = None;
        let n = acciones.len().max(1) as f32;
        let ancho = (panel.width() - 40.0 - (n - 1.0) * 8.0) / n;
        for (i, (id, texto)) in acciones.iter().enumerate() {
            let r = Rect::from_min_size(panel.left_top() + vec2(20.0 + i as f32 * (ancho + 8.0), 392.0), vec2(ancho, 46.0));
            let resp = labeled(ui, r, Id::unique(("accion", i)), Sense::click(), texto.to_string());
            p.rect_filled(r, 14.0, Color32::from_rgb(if resp.hovered() { 70 } else { 56 }, 60, 78));
            p.text(r.center(), Align2::CENTER_CENTER, *texto, FontId::proportional(14.0), Color32::WHITE);
            if resp.clicked() {
                pedida = Some(*id);
            }
        }
        if let Some(id) = pedida {
            self.quick_panel = false;
            if !self.equipo.accion(id) {
                self.pedidos.push(id.to_string());
            }
        }
        if let Some(id) = open {
            self.open_app(id);
        } else if bg.clicked() {
            self.quick_panel = false;
        }
    }
}

/// Carpeta de datos del sistema: `OXIDO_DATA` si está definida; si no, `oxido-datos` junto
/// al programa (así todo queda dentro de la carpeta del proyecto).
pub fn data_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("OXIDO_DATA") {
        return d.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("oxido-datos")))
        .unwrap_or_else(|| std::path::PathBuf::from("oxido-datos"))
}

/// El simulador en una ventana del PC.
#[cfg(all(feature = "ventana", not(target_os = "android")))]
pub fn desktop_main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let shot = args.iter().position(|a| a == "--screenshot").map(|i| {
        args.get(i + 1).cloned().unwrap_or_else(|| "captura.png".to_string())
    });
    let open_arg = args
        .iter()
        .position(|a| a == "--abrir")
        .and_then(|i| args.get(i + 1).cloned());
    #[cfg(feature = "pdfcraft")]
    let pdf_arg = args.iter().position(|a| a == "--pdf").and_then(|i| args.get(i + 1).cloned());

    // `--equipo <id>` simula otro equipo (por defecto, el de referencia o el de OXIDO_EQUIPO).
    if let Some(id) = args.iter().position(|a| a == "--equipo").and_then(|i| args.get(i + 1)) {
        match perfil::por_pedido(id) {
            Some(p) => {
                perfil::fijar(p);
            }
            None => {
                let hay: Vec<&str> = perfil::todos().iter().map(|p| p.id.as_str()).collect();
                eprintln!("no hay perfil para el equipo «{id}» (hay: {})", hay.join(", "));
            }
        }
    }
    let equipo = perfil::actual();
    // La ventana mide lo que la pantalla del equipo en horizontal, en puntos.
    let (ancho, alto) = if equipo.pantalla.ancho > 0 { equipo.puntos() } else { (1280.0, 800.0) };
    let titulo = if equipo.modelo.is_empty() {
        format!("Óxido OS — simulador para {}", equipo.nombre_breve())
    } else {
        format!("Óxido OS — simulador para {} ({})", equipo.nombre_breve(), equipo.modelo)
    };
    let mut vp = egui::ViewportBuilder::default()
        .with_inner_size([ancho, alto])
        .with_min_inner_size([600.0, 600.0])
        .with_title(titulo);
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions::default();
    if shot.is_some() {
        vp = vp.with_active(false);
        #[cfg(target_os = "windows")]
        {
            vp = vp.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|b| {
                let _ = b;
            }));
        }
    }
    options.viewport = vp;
    eframe::run_native(
        "Óxido OS",
        options,
        Box::new(move |cc| {
            let mut app = OsApp::new(cc, shot);
            // `--abrir <app>` abre una app al empezar (p. ej. --abrir guia).
            if let Some(id) = open_arg.as_deref().and_then(AppId::from_name) {
                if app.entrar() {
                    app.open_app(id);
                }
            }
            // `--pdf <archivo>` abre ese PDF en PDFCraft (o uno de la biblioteca por su nombre).
            #[cfg(feature = "pdfcraft")]
            if let Some(f) = pdf_arg.as_deref().filter(|_| app.entrar()) {
                app.open_app(AppId::Pdf);
                app.pdf.ensure_docs();
                let direct = std::path::PathBuf::from(f);
                let path = if direct.is_file() { direct } else { app.pdf.docs_dir.join(format!("{f}.pdf")) };
                if let Err(e) = app.pdf.open(&path, None) {
                    eprintln!("no se pudo abrir {}: {e}", path.display());
                }
                if args.iter().any(|a| a == "--organizar") {
                    app.pdf.view = pdfapp::PdfView::Organize;
                    app.pdf.selected.insert(1);
                }
            }
            Ok(Box::new(app))
        }),
    )
}

/// Una pregunta por encima de todo lo demás. Devuelve lo que la persona contestó, cuando contesta.
fn pregunta_encima(ctx: &egui::Context, full: Rect, pal: Palette, titulo: &str, explicacion: &str, no_dice: &str, si_dice: Option<&str>) -> Option<bool> {
    let mut respuesta = None;
    egui::Area::new(Id::unique("pregunta_del_puerto")).order(Order::Foreground).fixed_pos(full.min).show(ctx, |ui| {
        // El fondo se oscurece y se queda con los toques: nada de atrás responde mientras tanto.
        labeled(ui, full, Id::unique("pregunta_del_puerto_fondo"), Sense::click_and_drag(), "Fondo de la pregunta");
        ui.painter().rect_filled(full, 0.0, Color32::from_black_alpha(170));
        let caja = Rect::from_center_size(full.center(), vec2(full.width().min(560.0) - 32.0, 250.0));
        ui.painter().rect_filled(caja, 18.0, pal.panel);
        ui.painter().rect_stroke(caja, 18.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);
        let dentro = caja.shrink(24.0);
        ui.scope_builder(UiBuilder::new().max_rect(dentro), |ui| {
            ui.label(egui::RichText::new(titulo).size(21.0).color(pal.text));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(explicacion).size(15.0).color(pal.sub));
        });
        let alto = 46.0;
        let ancho = (dentro.width() - 16.0) / 2.0;
        let no = Rect::from_min_size(pos2(dentro.left(), dentro.bottom() - alto), vec2(ancho, alto));
        let si = Rect::from_min_size(pos2(no.right() + 16.0, no.top()), vec2(ancho, alto));
        if ui.put(no, egui::Button::new(egui::RichText::new(no_dice).size(16.0).color(pal.text)).fill(pal.panel2)).clicked() {
            respuesta = Some(false);
        }
        if let Some(si_dice) = si_dice {
            if ui.put(si, egui::Button::new(egui::RichText::new(si_dice).size(16.0).color(Color32::WHITE)).fill(pal.accent)).clicked() {
                respuesta = Some(true);
            }
        }
    });
    respuesta
}
