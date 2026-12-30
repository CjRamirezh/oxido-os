//! Música: reproductor de Óxido OS.
//!
//! Suena de verdad: Symphonia lee los archivos (MP3, FLAC, OGG, WAV, AAC/M4A…) y Rodio los
//! reproduce por la salida de sonido. La música sigue sonando al volver al escritorio.

use crate::apps::heading;
use crate::plataforma::Destino;
use crate::{labeled, lerp_color, OsApp, Palette};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder};
use std::path::{Path, PathBuf};

const EXTS: [&str; 9] = ["mp3", "flac", "ogg", "oga", "opus", "wav", "m4a", "aac", "aiff"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub secs: f64,
    /// En qué carpeta está, dentro de la de la música. Vacía = suelta.
    carpeta: String,
    /// Su lugar en el disco (el disco por mil, más la pista). 0 = no se sabe.
    orden: u32,
    /// Tamaño y fecha del archivo cuando se leyó: si no cambiaron, no hace falta leerlo de nuevo.
    sello: Option<(u64, std::time::SystemTime)>,
}

/// Cuántas carpetas hacia adentro se busca música, y cuántas canciones se llegan a mostrar.
const HONDURA: usize = 8;
const MAXIMO: usize = 5000;

/// Con qué volumen parten los audífonos. Bastante más bajo que los parlantes: van pegados al
/// oído, y nadie espera un golpe de sonido al ponérselos.
pub const VOLUMEN_DE_AUDIFONOS: f32 = 0.4;
/// Y los que van por Bluetooth: tienen además su propio volumen, con sus propios botones.
pub const VOLUMEN_DE_BLUETOOTH: f32 = 0.6;

pub struct MusicState {
    pub dir: PathBuf,
    pub tracks: Vec<Track>,
    scanned: bool,
    pub current: Option<usize>,
    pub playing: bool,
    /// El volumen de lo que está en uso (`destino`).
    pub volume: f32,
    /// Por dónde sale el sonido.
    pub destino: Destino,
    /// El volumen de cada salida, para cuando vuelva a estar en uso (en el orden de `Destino`).
    volumenes: [f32; 3],
    /// El volumen lo pone el propio aparato (uno por Bluetooth que se deja manejar): las muestras se
    /// le mandan enteras, y este volumen es el suyo, no uno que se recuerde aquí.
    volumen_aparte: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Sin salida de sonido (pruebas, o si la tablet no tiene una): el tiempo avanza en silencio.
    pub audio_off: bool,
    out: Option<salida::Salida>,
    /// La salida de sonido la está usando el reproductor de video (ver `prestar`).
    prestada: bool,
    silent_pos: f64,
    silent_since: Option<f64>,
    pub message: Option<String>,
    pub importing: bool,
    host: Vec<PathBuf>,
    rng: u64,
    pub played: Vec<usize>,
}

fn is_audio(p: &Path) -> bool {
    p.extension().and_then(|x| x.to_str()).map(|x| EXTS.contains(&x.to_ascii_lowercase().as_str())) == Some(true)
}

fn sello(p: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Las canciones de una carpeta y de las que tenga adentro (un disco suele venir en la suya). Lo
/// oculto no cuenta, ni los enlaces a otras carpetas.
fn canciones_en(dir: &Path, hondura: usize, salida: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if salida.len() >= MAXIMO || e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if hondura > 0 {
                canciones_en(&p, hondura - 1, salida);
            }
        } else if is_audio(&p) && p.is_file() {
            salida.push(p);
        }
    }
}

/// «01. Título», «01 - Título» o «1) Título»: el número de pista y lo que sigue.
fn numero_adelante(nombre: &str) -> Option<(u32, &str)> {
    let cifras = nombre.len() - nombre.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let n = nombre.get(..cifras).filter(|c| (1..=3).contains(&c.len()))?.parse().ok()?;
    let resto = nombre[cifras..].trim_start().strip_prefix(['.', '-', ')', '_'])?.trim();
    (!resto.is_empty()).then_some((n, resto))
}

/// Lee título, artista, álbum y duración con Symphonia. Si el archivo no trae etiquetas, usa
/// el nombre: «Artista - Título», con el número de pista adelante si lo tiene.
pub fn read_track(path: &Path) -> Track {
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::{MetadataOptions, StandardTagKey};
    use symphonia::core::probe::Hint;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (mut pista, nombre) = numero_adelante(&stem).unwrap_or((0, stem.as_str()));
    let mut disco = 1u32;
    let (mut artist, mut title) = match nombre.split_once(" - ") {
        Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
        None => (String::new(), nombre.to_string()),
    };
    // «3» o «3/17».
    let numero = |v: &str| v.split('/').next().and_then(|n| n.trim().parse::<u32>().ok()).filter(|n| (1..1000).contains(n));
    let mut album = String::new();
    let mut secs = 0.0;
    if let Ok(file) = std::fs::File::open(path) {
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        if let Ok(mut probed) = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()) {
            let mut tags = Vec::new();
            if let Some(m) = probed.metadata.get() {
                if let Some(r) = m.current() {
                    tags.extend(r.tags().iter().cloned());
                }
            }
            if let Some(r) = probed.format.metadata().current() {
                tags.extend(r.tags().iter().cloned());
            }
            for t in tags {
                let v = t.value.to_string().trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
                if v.is_empty() {
                    continue;
                }
                match t.std_key {
                    Some(StandardTagKey::TrackTitle) => title = v,
                    Some(StandardTagKey::Artist) | Some(StandardTagKey::AlbumArtist) if artist.is_empty() || t.std_key == Some(StandardTagKey::Artist) => artist = v,
                    Some(StandardTagKey::Album) => album = v,
                    Some(StandardTagKey::TrackNumber) => pista = numero(&v).unwrap_or(pista),
                    Some(StandardTagKey::DiscNumber) => disco = numero(&v).unwrap_or(disco),
                    _ => {}
                }
            }
            if let Some(track) = probed.format.default_track() {
                let p = &track.codec_params;
                if let (Some(n), Some(rate)) = (p.n_frames, p.sample_rate) {
                    secs = n as f64 / rate as f64;
                }
            }
        }
    }
    if artist.is_empty() {
        artist = "Artista desconocido".into();
    }
    let orden = if pista > 0 { disco * 1000 + pista } else { 0 };
    Track { path: path.to_path_buf(), title, artist, album, secs, carpeta: String::new(), orden, sello: sello(path) }
}

pub fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl MusicState {
    pub fn new(dir: PathBuf) -> Self {
        MusicState {
            dir,
            tracks: Vec::new(),
            scanned: false,
            current: None,
            playing: false,
            volume: 0.8,
            destino: Destino::Parlante,
            volumenes: [0.8, VOLUMEN_DE_AUDIFONOS, VOLUMEN_DE_BLUETOOTH],
            shuffle: false,
            repeat: Repeat::All,
            audio_off: std::env::var_os("OXIDO_SIN_SONIDO").is_some(),
            out: None,
            prestada: false,
            silent_pos: 0.0,
            silent_since: None,
            message: None,
            importing: false,
            host: Vec::new(),
            rng: 0x9E3779B97F4A7C15,
            volumen_aparte: false,
            played: Vec::new(),
        }
    }

    /// Carpeta de música lista, con las canciones de ejemplo la primera vez.
    pub fn ensure_music(&mut self) {
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let marker = crate::marca_de_ejemplos(&self.dir);
        if !marker.exists() {
            for (file, bytes) in crate::tunes::all() {
                let _ = std::fs::write(self.dir.join(file), bytes);
            }
            let _ = std::fs::write(&marker, "canciones de ejemplo creadas\n");
        }
    }

    pub fn scan(&mut self) {
        self.ensure_music();
        let playing_path = self.current.and_then(|i| self.tracks.get(i)).map(|t| t.path.clone());
        let mut rutas = Vec::new();
        canciones_en(&self.dir, HONDURA, &mut rutas);
        // Lo que ya se leyó y no cambió no se lee de nuevo: mientras llega un disco por USB, la lista
        // se rehace con cada canción.
        let mut leidas: std::collections::HashMap<PathBuf, Track> = std::mem::take(&mut self.tracks).into_iter().map(|t| (t.path.clone(), t)).collect();
        let mut list: Vec<Track> = rutas
            .into_iter()
            .map(|p| {
                if let Some(t) = leidas.remove(&p).filter(|t| t.sello.is_some() && t.sello == sello(&p)) {
                    return t;
                }
                let mut t = read_track(&p);
                let carpeta = p.parent().and_then(|c| c.strip_prefix(&self.dir).ok()).unwrap_or(Path::new(""));
                t.carpeta = carpeta.to_string_lossy().into_owned();
                if t.album.is_empty() {
                    t.album = carpeta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                }
                t
            })
            .collect();
        // Primero las sueltas, por artista; después cada carpeta, en el orden de su disco.
        list.sort_by_cached_key(|t| {
            let (artista, titulo) = (t.artist.to_lowercase(), t.title.to_lowercase());
            let nombre = t.path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if t.carpeta.is_empty() { (String::new(), 0, artista, titulo) } else { (t.carpeta.to_lowercase(), t.orden, nombre, titulo) }
        });
        self.current = playing_path.and_then(|p| list.iter().position(|t| t.path == p));
        self.tracks = list;
        self.scanned = true;
    }

    /// La carpeta cambió por fuera (un computador copió o borró canciones por USB): la próxima
    /// vez que se muestre la lista, se vuelve a leer.
    pub fn volver_a_mirar(&mut self) {
        self.scanned = false;
    }

    pub fn ensure_scanned(&mut self) {
        if !self.scanned {
            self.scan();
        }
    }

    pub fn track(&self) -> Option<&Track> {
        self.current.and_then(|i| self.tracks.get(i))
    }

    /// Segundos reproducidos de la canción actual.
    pub fn position(&self, now: f64) -> f64 {
        match &self.out {
            Some(salida) => salida.posicion(),
            None => self.silent_pos + self.silent_since.map(|t| now - t).unwrap_or(0.0),
        }
    }

    fn rand(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn open_output(&mut self) -> bool {
        if self.audio_off {
            return false;
        }
        if self.out.is_none() {
            match salida::Salida::abrir() {
                Ok(salida) => self.out = Some(salida),
                Err(e) => {
                    self.audio_off = true;
                    self.message = Some(format!("No hay salida de sonido ({e}); la música avanza en silencio"));
                    return false;
                }
            }
        }
        true
    }

    /// Empieza a sonar la canción `i` desde el principio.
    pub fn play_index(&mut self, i: usize, now: f64) {
        let Some(t) = self.tracks.get(i).cloned() else { return };
        self.current = Some(i);
        self.played.push(i);
        self.silent_pos = 0.0;
        self.silent_since = Some(now);
        self.playing = true;
        // Si el reproductor de video tenía la salida, la pierde: suena la canción.
        self.prestada = false;
        if self.open_output() {
            let salida = self.out.as_ref().expect("salida abierta");
            match salida.sonar(&t.path, self.ganancia()) {
                Ok(()) => {
                    self.message = None;
                }
                Err(e) => {
                    self.playing = false;
                    self.message = Some(format!("No se puede reproducir «{}»: {e}", t.title));
                }
            }
        }
    }

    pub fn toggle(&mut self, now: f64) {
        if self.current.is_none() {
            if !self.tracks.is_empty() {
                let first = if self.shuffle { (self.rand() % self.tracks.len() as u64) as usize } else { 0 };
                self.play_index(first, now);
            }
            return;
        }
        if self.playing {
            self.silent_pos = self.position(now);
            self.silent_since = None;
            if let Some(s) = &self.out {
                s.pausar();
            }
            self.playing = false;
        } else {
            let ended = self.out.as_ref().map(|s| s.vacia()).unwrap_or(false);
            if ended {
                let i = self.current.unwrap_or(0);
                self.play_index(i, now);
                return;
            }
            self.silent_since = Some(now);
            if let Some(s) = &self.out {
                s.seguir();
            }
            self.playing = true;
        }
    }

    pub fn stop(&mut self) {
        if let Some(s) = &self.out {
            s.limpiar();
        }
        self.playing = false;
        self.silent_pos = 0.0;
        self.silent_since = None;
    }

    pub fn next(&mut self, now: f64, by_user: bool) {
        let n = self.tracks.len();
        if n == 0 {
            return;
        }
        let cur = self.current.unwrap_or(0);
        if !by_user && self.repeat == Repeat::One {
            self.play_index(cur, now);
            return;
        }
        let next = if self.shuffle && n > 1 {
            let mut k = (self.rand() % n as u64) as usize;
            if k == cur {
                k = (k + 1) % n;
            }
            k
        } else {
            cur + 1
        };
        if next >= n {
            if self.repeat == Repeat::Off && !by_user {
                self.stop();
                self.current = Some(cur);
                return;
            }
            self.play_index(0, now);
        } else {
            self.play_index(next, now);
        }
    }

    pub fn prev(&mut self, now: f64) {
        let n = self.tracks.len();
        if n == 0 {
            return;
        }
        // Como en cualquier reproductor: pasados 3 segundos, «anterior» vuelve al principio.
        let cur = self.current.unwrap_or(0);
        if self.position(now) > 3.0 {
            self.play_index(cur, now);
        } else {
            self.play_index((cur + n - 1) % n, now);
        }
    }

    pub fn seek(&mut self, secs: f64, now: f64) {
        let secs = secs.max(0.0);
        if let Some(s) = &self.out {
            if !s.saltar(secs) {
                self.message = Some("Esta canción no permite saltar a otro momento".into());
            }
        }
        self.silent_pos = secs;
        self.silent_since = if self.playing { Some(now) } else { None };
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        if let Some(s) = &self.out {
            s.volumen(self.ganancia());
        }
    }

    /// Por cuánto se multiplican las muestras.
    fn ganancia(&self) -> f32 {
        if self.volumen_aparte { 1.0 } else { self.volume }
    }

    /// Quién pone el volumen de lo que está en uso: el aparato (`Some`, con el que tiene) o la tablet.
    pub fn volumen_del_aparato(&mut self, suyo: Option<f32>) {
        match suyo {
            Some(v) => {
                if !self.volumen_aparte {
                    self.volumenes[self.destino as usize] = self.volume;
                    self.volumen_aparte = true;
                }
                self.set_volume(v);
            }
            None if self.volumen_aparte => {
                self.volumen_aparte = false;
                self.set_volume(self.volumenes[self.destino as usize]);
            }
            None => {}
        }
    }

    /// ¿Sale el sonido por algo que se lleva puesto o que está aparte de la tablet?
    pub fn con_audifonos(&self) -> bool {
        self.destino != Destino::Parlante
    }

    /// Cambió por dónde sale el sonido: se enchufaron los audífonos, se conectó uno por Bluetooth,
    /// o se fueron. Cada salida recuerda su volumen. Al llegar, la canción sigue por ellos; al
    /// irse se pausa, para que no se ponga a sonar por los parlantes sin que nadie lo pida.
    pub fn usar_salida(&mut self, destino: Destino, now: f64) {
        if self.destino == destino {
            return;
        }
        if destino == Destino::Parlante && self.playing {
            self.toggle(now);
        }
        self.volumen_del_aparato(None);
        self.volumenes[self.destino as usize] = self.volume;
        self.destino = destino;
        self.volume = self.volumenes[destino as usize];
        if let Some(s) = &self.out {
            s.volumen(self.ganancia());
        }
        salida::por(self.out.as_ref(), destino);
    }

    /// Los volúmenes, para guardarlos: parlantes, audífonos y Bluetooth.
    pub fn volumenes(&self) -> [f32; 3] {
        let mut v = self.volumenes;
        if !self.volumen_aparte {
            v[self.destino as usize] = self.volume;
        }
        v
    }

    /// Los volúmenes guardados la última vez. Lo que no sea un número se ignora.
    pub fn recordar_volumenes(&mut self, guardados: [f32; 3]) {
        self.volumenes = self.volumenes();
        for (guardado, destino) in guardados.into_iter().zip(&mut self.volumenes) {
            if guardado.is_finite() {
                *destino = guardado.clamp(0.0, 1.0);
            }
        }
        if !self.volumen_aparte {
            self.volume = self.volumenes[self.destino as usize];
        }
    }

    /// Le presta la salida de sonido al reproductor de video, para el sonido de `ruta` (un video:
    /// Symphonia saca de ahí la pista de sonido). La salida es una sola para todo el sistema, así
    /// que la música se detiene. `Ok(false)` = no hay salida de sonido: el video corre callado.
    pub fn prestar(&mut self, ruta: &Path) -> Result<bool, String> {
        self.stop();
        self.prestada = false;
        if !self.open_output() {
            return Ok(false);
        }
        self.out.as_ref().expect("salida abierta").sonar(ruta, self.ganancia())?;
        self.prestada = true;
        Ok(true)
    }

    /// ¿Sigue la salida de sonido en manos del reproductor de video? (Deja de estarlo si la
    /// persona pone una canción.)
    pub fn prestada(&self) -> bool {
        self.prestada
    }

    fn de_prestado(&self) -> Option<&salida::Salida> {
        self.out.as_ref().filter(|_| self.prestada)
    }

    /// El reproductor de video ya no usa la salida de sonido.
    pub fn recuperar(&mut self) {
        if let Some(s) = self.de_prestado() {
            s.limpiar();
        }
        self.prestada = false;
    }

    pub fn prestada_pausar(&self) {
        if let Some(s) = self.de_prestado() {
            s.pausar();
        }
    }

    pub fn prestada_seguir(&self) {
        if let Some(s) = self.de_prestado() {
            s.seguir();
        }
    }

    pub fn prestada_saltar(&self, segundos: f64) {
        if let Some(s) = self.de_prestado() {
            s.saltar(segundos);
        }
    }

    /// Por dónde va el sonido prestado, en segundos; `None` si ya terminó (o no hay).
    pub fn prestada_posicion(&self) -> Option<f64> {
        self.de_prestado().filter(|s| !s.vacia()).map(|s| s.posicion_fina())
    }

    /// El audífono Bluetooth por el que salía el sonido prestado se fue. Preguntarlo lo borra.
    pub fn prestada_perdida(&self) -> bool {
        self.de_prestado().is_some_and(|s| s.perdida())
    }

    /// Avanza solo: al terminar una canción pasa a la siguiente (según repetir/aleatorio).
    pub fn tick(&mut self, now: f64) -> bool {
        if !self.playing {
            return false;
        }
        // El audífono Bluetooth se fue o dejó de recibir: la canción queda donde iba.
        if self.out.as_ref().is_some_and(|s| s.perdida()) {
            self.toggle(now);
            return false;
        }
        let ended = match &self.out {
            Some(s) => s.vacia(),
            None => self.track().map(|t| t.secs > 0.0 && self.position(now) >= t.secs).unwrap_or(false),
        };
        if ended {
            self.next(now, false);
        }
        true
    }

    pub fn import(&mut self, from: &Path) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let name = from.file_name().ok_or("archivo sin nombre")?;
        let mut to = self.dir.join(name);
        let mut k = 2;
        while to.exists() {
            let stem = from.file_stem().unwrap_or_default().to_string_lossy();
            let ext = from.extension().unwrap_or_default().to_string_lossy();
            to = self.dir.join(format!("{stem} ({k}).{ext}"));
            k += 1;
        }
        std::fs::copy(from, &to).map_err(|e| format!("No se pudo copiar: {e}"))?;
        self.scanned = false;
        Ok(())
    }

    fn scan_host(&mut self) {
        let mut out = Vec::new();
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) {
            for sub in ["Music", "Música", "Musica", "Downloads", "Descargas"] {
                let base = home.join(sub);
                let mut stack = vec![(base, 0)];
                while let Some((d, depth)) = stack.pop() {
                    let Ok(rd) = std::fs::read_dir(&d) else { continue };
                    for e in rd.flatten() {
                        let p = e.path();
                        if p.is_dir() && depth < 2 {
                            stack.push((p, depth + 1));
                        } else if p.is_file() && is_audio(&p) {
                            out.push(p);
                        }
                    }
                }
            }
        }
        out.sort();
        out.truncate(400);
        self.host = out;
    }
}

/// Carátula: degradado propio de cada canción con un disco (gira mientras suena).
fn cover(p: &egui::Painter, r: Rect, seed: &str, angle: f32) {
    let h = seed.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let hue = |k: u32| Color32::from_rgb(90 + (k % 140) as u8, 60 + ((k / 7) % 150) as u8, 110 + ((k / 13) % 130) as u8);
    let (a, b) = (hue(h), hue(h / 3 + 77));
    crate::gradient(p, r, a, b);
    let c = r.center();
    let rad = r.width() * 0.34;
    p.circle_filled(c, rad, Color32::from_rgb(24, 24, 30));
    for k in 1..5 {
        p.circle_stroke(c, rad * (0.45 + k as f32 * 0.12), Stroke::new(1.0, Color32::from_white_alpha(22)));
    }
    let d = vec2(angle.cos(), angle.sin());
    p.line_segment([c + d * rad * 0.42, c + d * rad * 0.92], Stroke::new(2.0, Color32::from_white_alpha(60)));
    p.circle_filled(c, rad * 0.32, lerp_color(a, b, 0.5));
    p.circle_filled(c, rad * 0.06, Color32::from_rgb(24, 24, 30));
}

/// Botón redondo dibujado: símbolo de reproducir, pausa, anterior, siguiente…
fn round_button(ui: &Ui, c: egui::Pos2, r: f32, label: &str, fill: Color32, on: bool, draw: impl FnOnce(&egui::Painter, egui::Pos2, f32, Color32)) -> bool {
    let rect = Rect::from_center_size(c, vec2(r * 2.0, r * 2.0));
    let resp = labeled(ui, rect, Id::unique(("music_btn", label)), Sense::click(), label);
    let p = ui.painter();
    let bg = if resp.hovered() { lerp_color(fill, Color32::WHITE, 0.12) } else { fill };
    if fill != Color32::TRANSPARENT || resp.hovered() {
        p.circle_filled(c, r, if fill == Color32::TRANSPARENT { Color32::from_white_alpha(25) } else { bg });
    }
    draw(p, c, r, if on { Color32::from_rgb(255, 140, 90) } else { Color32::WHITE });
    resp.clicked()
}

fn tri(p: &egui::Painter, c: egui::Pos2, s: f32, dir: f32, col: Color32) {
    p.add(Shape::convex_polygon(vec![c + vec2(-s * 0.5 * dir, -s * 0.6), c + vec2(s * 0.6 * dir, 0.0), c + vec2(-s * 0.5 * dir, s * 0.6)], col, Stroke::NONE));
}

impl OsApp {
    pub fn app_music(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let now = ui.ctx().input(|i| i.time);
        let m = &mut self.music;
        m.ensure_scanned();
        let p = ui.painter().clone();
        let portrait = content.width() < content.height();

        // Reproductor (arriba en vertical, a la derecha en horizontal).
        let player = if portrait {
            Rect::from_min_size(content.min, vec2(content.width(), 470.0))
        } else {
            Rect::from_min_max(pos2(content.right() - 520.0, content.top()), content.max)
        };
        let list_r = if portrait {
            Rect::from_min_max(pos2(content.left(), player.bottom()), content.max)
        } else {
            Rect::from_min_max(content.min, pos2(player.left(), content.bottom()))
        };
        p.rect_filled(player, 0.0, pal.panel);

        let track = m.track().cloned();
        let pos = m.position(now);
        let dur = track.as_ref().map(|t| t.secs).unwrap_or(0.0);
        let art = (player.width() - 120.0).min(if portrait { 220.0 } else { 300.0 });
        let art_r = Rect::from_center_size(pos2(player.center().x, player.top() + 30.0 + art / 2.0), vec2(art, art));
        let angle = if m.playing { (pos as f32) * 1.4 } else { 0.0 };
        cover(&p, art_r, track.as_ref().map(|t| t.title.as_str()).unwrap_or("Óxido"), angle);
        let mut y = art_r.bottom() + 26.0;
        let (title, artist) = match &track {
            Some(t) => (t.title.clone(), if t.album.is_empty() { t.artist.clone() } else { format!("{} · {}", t.artist, t.album) }),
            None => ("Elige una canción".to_string(), format!("{} canciones en la tablet", m.tracks.len())),
        };
        p.text(pos2(player.center().x, y), Align2::CENTER_CENTER, title, FontId::proportional(22.0), pal.text);
        y += 28.0;
        p.text(pos2(player.center().x, y), Align2::CENTER_CENTER, artist, FontId::proportional(15.0), pal.sub);
        y += 30.0;

        // Barra de tiempo (tocar o arrastrar para saltar).
        let bar = Rect::from_center_size(pos2(player.center().x, y), vec2(player.width() - 110.0, 22.0));
        let resp = labeled(ui, bar, Id::unique("music_seek"), Sense::click_and_drag(), "Posición");
        let frac = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let line = Rect::from_center_size(bar.center(), vec2(bar.width(), 5.0));
        p.rect_filled(line, 3.0, pal.line);
        p.rect_filled(Rect::from_min_size(line.min, vec2(line.width() * frac, line.height())), 3.0, pal.accent);
        p.circle_filled(pos2(line.left() + line.width() * frac, line.center().y), if resp.hovered() || resp.dragged() { 9.0 } else { 7.0 }, pal.accent);
        if (resp.clicked() || resp.drag_stopped()) && dur > 0.0 {
            if let Some(pt) = resp.interact_pointer_pos() {
                let f = ((pt.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64;
                m.seek(f * dur, now);
            }
        }
        p.text(pos2(line.left(), y + 20.0), Align2::LEFT_CENTER, fmt_time(pos.min(dur.max(pos))), FontId::proportional(12.5), pal.sub);
        p.text(pos2(line.right(), y + 20.0), Align2::RIGHT_CENTER, fmt_time(dur), FontId::proportional(12.5), pal.sub);
        y += 66.0;

        // Controles.
        let c = pos2(player.center().x, y);
        let playing = m.playing;
        let accent = pal.accent;
        if round_button(ui, c, 34.0, if playing { "Pausa" } else { "Reproducir" }, accent, false, |p, c, r, col| {
            if playing {
                let w = r * 0.18;
                p.rect_filled(Rect::from_center_size(c - vec2(w * 1.1, 0.0), vec2(w, r * 0.9)), 2.0, col);
                p.rect_filled(Rect::from_center_size(c + vec2(w * 1.1, 0.0), vec2(w, r * 0.9)), 2.0, col);
            } else {
                tri(p, c + vec2(r * 0.08, 0.0), r * 0.8, 1.0, col);
            }
        }) {
            m.toggle(now);
        }
        if round_button(ui, c - vec2(90.0, 0.0), 26.0, "Anterior", Color32::TRANSPARENT, false, |p, c, r, col| {
            tri(p, c + vec2(r * 0.1, 0.0), r * 0.7, -1.0, col);
            p.rect_filled(Rect::from_center_size(c - vec2(r * 0.42, 0.0), vec2(r * 0.12, r * 0.84)), 1.0, col);
        }) {
            m.prev(now);
        }
        if round_button(ui, c + vec2(90.0, 0.0), 26.0, "Siguiente", Color32::TRANSPARENT, false, |p, c, r, col| {
            tri(p, c - vec2(r * 0.1, 0.0), r * 0.7, 1.0, col);
            p.rect_filled(Rect::from_center_size(c + vec2(r * 0.42, 0.0), vec2(r * 0.12, r * 0.84)), 1.0, col);
        }) {
            m.next(now, true);
        }
        let shuffle = m.shuffle;
        if round_button(ui, c - vec2(170.0, 0.0), 22.0, "Aleatorio", Color32::TRANSPARENT, shuffle, |p, c, r, col| {
            let s = Stroke::new(2.2, col);
            p.line_segment([c + vec2(-r * 0.5, -r * 0.35), c + vec2(r * 0.5, r * 0.35)], s);
            p.line_segment([c + vec2(-r * 0.5, r * 0.35), c + vec2(r * 0.5, -r * 0.35)], s);
            p.circle_filled(c + vec2(r * 0.5, r * 0.35), 2.5, col);
            p.circle_filled(c + vec2(r * 0.5, -r * 0.35), 2.5, col);
        }) {
            m.shuffle = !m.shuffle;
        }
        let rep = m.repeat;
        let rep_label = match rep {
            Repeat::Off => "Repetir: no",
            Repeat::All => "Repetir: todas",
            Repeat::One => "Repetir: una",
        };
        if round_button(ui, c + vec2(170.0, 0.0), 22.0, "Repetir", Color32::TRANSPARENT, rep != Repeat::Off, |p, c, r, col| {
            let rr = Rect::from_center_size(c, vec2(r * 1.1, r * 0.75));
            p.rect_stroke(rr, 4.0, Stroke::new(2.2, col), egui::StrokeKind::Middle);
            tri(p, rr.right_top() - vec2(r * 0.2, 0.0), r * 0.3, 1.0, col);
            if rep == Repeat::One {
                p.text(c, Align2::CENTER_CENTER, "1", FontId::proportional(r * 0.6), col);
            }
        }) {
            m.repeat = match rep {
                Repeat::Off => Repeat::All,
                Repeat::All => Repeat::One,
                Repeat::One => Repeat::Off,
            };
        }
        p.text(c + vec2(170.0, 34.0), Align2::CENTER_CENTER, rep_label, FontId::proportional(11.5), pal.sub);
        y += 66.0;

        // Volumen.
        let vol_r = Rect::from_center_size(pos2(player.center().x, y), vec2(player.width() - 110.0, 30.0));
        let mut vol = m.volume;
        let de_que = match m.destino {
            Destino::Parlante => "Volumen",
            Destino::Audifonos => "Audífonos",
            Destino::Bluetooth => "Bluetooth",
        };
        ui.scope_builder(UiBuilder::new().max_rect(vol_r).id_salt("music_vol"), |ui| {
            ui.horizontal_centered(|ui| {
                let l = ui.label(RichText::new(de_que).size(14.0).color(pal.sub));
                ui.spacing_mut().slider_width = vol_r.width() - 150.0;
                ui.add(egui::Slider::new(&mut vol, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0))).labelled_by(l.id);
            });
        });
        if (vol - m.volume).abs() > f32::EPSILON {
            m.set_volume(vol);
        }
        if let Some(msg) = m.message.clone() {
            let g = p.layout(msg, FontId::proportional(13.0), Color32::from_rgb(255, 170, 120), player.width() - 60.0);
            p.galley(pos2(player.left() + 30.0, (y + 26.0).min(player.bottom() - g.size().y - 10.0)), g, Color32::WHITE);
        }

        // Lista de canciones.
        let inner = list_r.shrink2(vec2(24.0, 14.0));
        let mut play: Option<usize> = None;
        let mut import: Option<PathBuf> = None;
        let mut refresh = false;
        ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt("music_list"), |ui| {
            if m.importing {
                heading(ui, pal, "Traer música de la computadora");
                ui.label(RichText::new("De tus carpetas Música y Descargas. Se copia a la tablet.").size(14.0).color(pal.sub));
                if ui.button(RichText::new("Cancelar").size(15.0)).clicked() {
                    m.importing = false;
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if m.host.is_empty() {
                        ui.label(RichText::new("No se encontró música en la computadora.").size(15.0).color(pal.sub));
                    }
                    for (k, h) in m.host.iter().enumerate() {
                        let name = h.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        let b = ui.add(egui::Button::new(RichText::new(&name).size(14.5).color(pal.text)).frame(false));
                        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Traer {name}")));
                        if b.clicked() {
                            import = Some(h.clone());
                        }
                        let _ = k;
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("Canciones").size(24.0).strong().color(pal.text));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("{}", m.tracks.len())).size(15.0).color(pal.sub));
            });
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Traer música de la computadora").size(14.5)).clicked() {
                    m.scan_host();
                    m.importing = true;
                }
                if ui.button(RichText::new("Actualizar").size(14.5)).clicked() {
                    refresh = true;
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, t) in m.tracks.iter().enumerate() {
                    let cur = m.current == Some(i);
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                    let resp = labeled(ui, row, Id::unique(("music_row", i)), Sense::click(), format!("Canción {}", t.title));
                    let pp = ui.painter();
                    if cur {
                        pp.rect_filled(row, 12.0, pal.accent.gamma_multiply(0.22));
                    } else if resp.hovered() {
                        pp.rect_filled(row, 12.0, pal.panel2);
                    }
                    let thumb = Rect::from_min_size(row.min + vec2(8.0, 7.0), vec2(44.0, 44.0));
                    cover(pp, thumb, &t.title, 0.0);
                    let col = if cur { pal.accent } else { pal.text };
                    pp.text(pos2(thumb.right() + 14.0, row.top() + 19.0), Align2::LEFT_CENTER, &t.title, FontId::proportional(16.0), col);
                    let de_quien = if t.album.is_empty() { t.artist.clone() } else { format!("{} · {}", t.artist, t.album) };
                    pp.text(pos2(thumb.right() + 14.0, row.top() + 40.0), Align2::LEFT_CENTER, de_quien, FontId::proportional(13.0), pal.sub);
                    pp.text(pos2(row.right() - 14.0, row.center().y), Align2::RIGHT_CENTER, fmt_time(t.secs), FontId::proportional(13.5), pal.sub);
                    if resp.clicked() {
                        play = Some(i);
                    }
                }
            });
        });
        if let Some(i) = play {
            m.play_index(i, now);
        }
        if let Some(h) = import {
            m.importing = false;
            match m.import(&h) {
                Ok(()) => m.message = Some("Canción traída a la tablet".into()),
                Err(e) => m.message = Some(e),
            }
            m.scan();
        }
        if refresh {
            m.scan();
        }
    }
}


/// La salida de sonido real (altavoces del PC o de la tablet), con Rodio.
#[cfg(feature = "sonido")]
mod salida {
    use std::path::Path;
    use std::time::Duration;

    pub struct Salida {
        _flujo: rodio::OutputStream,
        cola: rodio::Sink,
    }

    /// De llevar el sonido a los audífonos se encarga el sistema de abajo (Android, o el del PC).
    pub fn por(_salida: Option<&Salida>, _destino: crate::plataforma::Destino) {}

    impl Salida {
        pub fn abrir() -> Result<Salida, String> {
            let mut flujo = rodio::OutputStreamBuilder::open_default_stream().map_err(|e| e.to_string())?;
            flujo.log_on_drop(false);
            let cola = rodio::Sink::connect_new(flujo.mixer());
            Ok(Salida { _flujo: flujo, cola })
        }

        /// Deja de sonar lo anterior y empieza el archivo `ruta`.
        pub fn sonar(&self, ruta: &Path, volumen: f32) -> Result<(), String> {
            let resultado = std::fs::File::open(ruta).map_err(|e| e.to_string()).and_then(|f| rodio::Decoder::try_from(f).map_err(|e| e.to_string()));
            self.cola.clear();
            let dec = resultado?;
            self.cola.set_volume(volumen);
            self.cola.append(dec);
            self.cola.play();
            Ok(())
        }

        pub fn limpiar(&self) {
            self.cola.clear();
        }
        pub fn pausar(&self) {
            self.cola.pause();
        }
        pub fn seguir(&self) {
            self.cola.play();
        }
        pub fn vacia(&self) -> bool {
            self.cola.empty()
        }
        pub fn perdida(&self) -> bool {
            false
        }
        pub fn posicion(&self) -> f64 {
            self.cola.get_pos().as_secs_f64()
        }
        pub fn posicion_fina(&self) -> f64 {
            self.posicion()
        }
        pub fn saltar(&self, segundos: f64) -> bool {
            self.cola.try_seek(Duration::from_secs_f64(segundos)).is_ok()
        }
        pub fn volumen(&self, v: f32) {
            self.cola.set_volume(v);
        }
    }
}

/// Sin biblioteca de sonido de por medio: Óxido OS directo sobre el kernel. El sonido lo saca
/// el propio sistema (`crate::sonido`), si el perfil del equipo dice cómo llegar al parlante.
#[cfg(all(not(feature = "sonido"), any(target_os = "linux", target_os = "android")))]
mod salida {
    use std::path::Path;

    pub struct Salida {
        motor: crate::sonido::Motor,
    }

    /// Lleva el sonido a los audífonos (con cable o por Bluetooth), o de vuelta a los parlantes.
    pub fn por(salida: Option<&Salida>, destino: crate::plataforma::Destino) {
        use crate::sonido;
        sonido::elegir_destino(destino);
        match (salida, crate::perfil::actual().sonido.as_ref()) {
            // Con el hilo de sonido andando, lo hace él: puede tener la salida abierta.
            (Some(s), _) => s.motor.cambiar_de_destino(),
            // Sin él, solo si el camino ya se armó (un tono de prueba); si no, se arma al sonar.
            (None, Some(config)) if sonido::camino_armado() => {
                if let Err(e) = sonido::preparar(config, false) {
                    crate::plataforma::registrar(&format!("sonido: no se pudo cambiar el camino: {e}"));
                }
            }
            _ => {}
        }
    }

    impl Salida {
        pub fn abrir() -> Result<Salida, String> {
            crate::sonido::Motor::abrir(crate::perfil::actual().sonido.as_ref()).map(|motor| Salida { motor })
        }
        pub fn sonar(&self, ruta: &Path, volumen: f32) -> Result<(), String> {
            let fuente = crate::sonido::abrir_fuente(ruta)?;
            self.motor.sonar(fuente, volumen);
            Ok(())
        }
        pub fn limpiar(&self) {
            self.motor.limpiar();
        }
        pub fn pausar(&self) {
            self.motor.pausar();
        }
        pub fn seguir(&self) {
            self.motor.seguir();
        }
        pub fn vacia(&self) -> bool {
            self.motor.vacia()
        }
        pub fn perdida(&self) -> bool {
            self.motor.perdida()
        }
        pub fn posicion(&self) -> f64 {
            self.motor.posicion()
        }
        pub fn posicion_fina(&self) -> f64 {
            self.motor.posicion_fina()
        }
        pub fn saltar(&self, segundos: f64) -> bool {
            self.motor.saltar(segundos);
            true
        }
        pub fn volumen(&self, v: f32) {
            self.motor.volumen(v);
        }
    }
}

/// En un sistema sin ninguna de las dos cosas, nunca hay salida: Música avanza en silencio.
#[cfg(all(not(feature = "sonido"), not(any(target_os = "linux", target_os = "android"))))]
mod salida {
    use std::path::Path;

    pub struct Salida;

    pub fn por(_salida: Option<&Salida>, _destino: crate::plataforma::Destino) {}

    impl Salida {
        pub fn abrir() -> Result<Salida, String> {
            Err("esta versión no trae sonido".into())
        }
        pub fn sonar(&self, _ruta: &Path, _volumen: f32) -> Result<(), String> {
            Ok(())
        }
        pub fn limpiar(&self) {}
        pub fn pausar(&self) {}
        pub fn seguir(&self) {}
        pub fn vacia(&self) -> bool {
            false
        }
        pub fn perdida(&self) -> bool {
            false
        }
        pub fn posicion(&self) -> f64 {
            0.0
        }
        pub fn posicion_fina(&self) -> f64 {
            0.0
        }
        pub fn saltar(&self, _segundos: f64) -> bool {
            true
        }
        pub fn volumen(&self, _v: f32) {}
    }
}
