//! Videos: el reproductor de video de Óxido OS.
//!
//! La app es la parte que se ve: la lista de los videos de la carpeta Videos y la pantalla donde
//! corre uno, con sus controles. Leer el archivo, decodificarlo y tener cada imagen lista a su
//! hora es trabajo de `crate::video`; el sonido sale por la misma salida que usa Música, que se
//! le pide prestada mientras corre un video.

use crate::apps::heading;
use crate::music::{fmt_time, MusicState};
use crate::plataforma::registrar;
use crate::video::{Cuadro, Datos, Fabrica, Reloj, Reproductor};
use crate::{labeled, OsApp, Palette};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Order, Rect, RichText, Sense, Shape, Stroke, TextureId, Ui, UiBuilder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Las clases de archivo que abre la app: MP4 con sus varios apellidos, y Matroska (un `.webm` es
/// un Matroska con formatos de imagen que todavía no se reproducen: aparece, y dice por qué no).
pub const TIPOS: [&str; 6] = ["mp4", "m4v", "mov", "3gp", "mkv", "webm"];

/// El nombre con que la app le pide al dibujante de Óxido OS que pinte la imagen del video.
pub const TEXTURA: TextureId = TextureId::User(0x7669_6465_6f);

/// El video de ejemplo que trae la app, para que haya algo que mirar el primer día (y para ver
/// si la imagen y el sonido van juntos: un punto llega a su marca justo cuando suena un clic).
/// Lo pinta el propio dibujante de Óxido OS: `scripts/video_de_ejemplo.sh`.
const EJEMPLO: (&str, &[u8]) = ("Óxido OS - Video de ejemplo.mp4", include_bytes!("video/ejemplo.mp4"));

/// Cuántas carpetas hacia adentro se buscan videos, y cuántos se llegan a mostrar.
const HONDURA: usize = 6;
const MAXIMO: usize = 2000;
/// El tamaño de las miniaturas de la lista, en píxeles (el doble de como se muestran, para que
/// se vean nítidas en una pantalla densa).
const MINIATURA: (usize, usize) = (240, 136);

/// A lo más tantos videos llevan miniatura (cada una ocupa 130 KB de memoria); los demás, el dibujo de siempre.
const CON_MINIATURA: usize = 240;

/// Cuánto antes de su momento se pide cada imagen: lo que tarda en llegar a la pantalla desde
/// que se decide mostrarla. (Sin medir todavía en la tablet: por ahora, casi nada.)
const ADELANTO: f64 = 0.004;
/// Cuánto duran a la vista los controles mientras el video corre.
const CONTROLES_A_LA_VISTA: f64 = 3.5;

/// Un video de la carpeta.
pub struct Video {
    pub ruta: PathBuf,
    pub nombre: String,
    pub peso: u64,
    /// Sus datos, o por qué no se puede reproducir.
    pub datos: Result<Datos, String>,
    sello: Option<(u64, std::time::SystemTime)>,
}

/// El video que está abierto.
pub struct Abierto {
    pub ruta: PathBuf,
    pub titulo: String,
    reproductor: Reproductor,
    pub reproduciendo: bool,
    /// Dónde está detenido; o, corriendo sin sonido, desde dónde y desde cuándo corre el reloj.
    base: f64,
    desde: Option<f64>,
    /// Por dónde iba la última vez que se miró.
    ultima: f64,
    /// Su sonido está saliendo por la salida que presta Música: el reloj lo lleva él.
    con_sonido: bool,
    reloj: Reloj,
    /// La imagen que está en pantalla, y las anteriores que el dibujante todavía no suelta.
    actual: Option<Arc<Cuadro>>,
    viejas: Vec<Arc<Cuadro>>,
    /// En el simulador (que dibuja con el chip gráfico del PC), la imagen ya pasada a colores.
    textura: Option<(u64, egui::TextureHandle)>,
    pub completa: bool,
    controles_hasta: f64,
    /// Recién abierto, o recién saltado: se muestra la primera imagen que llegue, sea de cuando sea.
    esperando_primera: bool,
    /// Se pidió reproducir antes de que llegara la primera imagen: el sonido y el reloj esperan por ella.
    partida_pendiente: bool,
    /// Se le pidió al sonido saltar a tal momento, a tal hora: hasta que su posición ande por
    /// ahí, lo que diga es todavía del lugar anterior y no se le cree.
    salto: Option<(f64, f64)>,
    pub termino: bool,
    /// Mientras se arrastra la barra de tiempo: el momento que marca el dedo.
    arrastre: Option<f64>,
    /// Los subtítulos, si el video tiene un archivo de subtítulos al lado, y si se muestran.
    subtitulos: Option<crate::video::subtitulos::Subtitulos>,
    pub con_subtitulos: bool,
}

/// La miniatura de un video de la lista.
enum Miniatura {
    /// Pedida al hilo que las saca; todavía no llega.
    Pendiente,
    Lista(egui::TextureHandle),
    /// No se pudo sacar (no hay con qué decodificar, o el video no dio ninguna imagen).
    Ninguna,
}

/// El hilo que saca las miniaturas, una por una, sin detener la pantalla.
struct Miniaturas {
    pedidos: Sender<PathBuf>,
    listas: Receiver<(PathBuf, Result<crate::video::Miniatura, String>)>,
}

pub struct VideoState {
    pub dir: PathBuf,
    pub videos: Vec<Video>,
    mirada: bool,
    /// La miniatura de cada video, con el tamaño y la fecha del archivo del que salió.
    miniaturas: HashMap<PathBuf, (Option<(u64, std::time::SystemTime)>, Miniatura)>,
    hilo_de_miniaturas: Option<Miniaturas>,
    /// Hay un video abierto: mientras tanto no se sacan miniaturas (el decodificador es para él).
    ocupado: Arc<AtomicBool>,
    pub abierto: Option<Abierto>,
    pub mensaje: Option<String>,
    /// Quien pinta el sistema es el dibujante de Óxido OS (y no el chip gráfico de un PC): la
    /// imagen del video se le entrega tal como sale del decodificador.
    pub dibujante_propio: bool,
    /// Quien muestra el video pide que se dibuje un fotograma más cuanto antes (cambió de camino).
    pub pedir_fotograma: bool,
    /// Dónde quedó dibujado el video en este fotograma (en puntos de la pantalla) y cuánto viene
    /// girado, si quedó a la vista. Lo usa quien muestra el video en una capa aparte del equipo.
    pub a_la_vista: Option<(Rect, u16)>,
    para_el_dibujante: Option<Arc<Cuadro>>,
    quitar_del_dibujante: bool,
    /// Con qué decodificar. Vacío = con lo que tenga el equipo. (Las pruebas ponen uno de mentira.)
    pub fabrica: Option<fn() -> Fabrica>,
    /// Dónde quedó cada video la última vez que se cerró, para seguir desde ahí.
    quedo_en: HashMap<PathBuf, f64>,
    completa: bool,
    /// Si la persona quiere ver los subtítulos de los videos que los traigan (vale para el siguiente).
    con_subtitulos: bool,
}

/// Lo que el dibujante tiene que hacer con la imagen del video después de un fotograma.
pub enum ParaElDibujante {
    Nada,
    Poner(Arc<Cuadro>),
    Quitar,
}

fn es_video(p: &Path) -> bool {
    p.extension().and_then(|x| x.to_str()).is_some_and(|x| TIPOS.contains(&x.to_ascii_lowercase().as_str()))
}

fn sello(p: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn videos_en(dir: &Path, hondura: usize, salida: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if salida.len() >= MAXIMO || e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if hondura > 0 {
                videos_en(&p, hondura - 1, salida);
            }
        } else if es_video(&p) && p.is_file() {
            salida.push(p);
        }
    }
}

/// El tamaño con que se ve un video, contando su giro.
fn medidas_a_la_vista(d: &Datos) -> (f32, f32) {
    if d.giro == 90 || d.giro == 270 { (d.alto as f32, d.ancho as f32) } else { (d.ancho as f32, d.alto as f32) }
}

impl Abierto {
    fn duracion(&self) -> f64 {
        self.reproductor.datos.duracion
    }

    pub fn datos(&self) -> &Datos {
        &self.reproductor.datos
    }

    /// ¿Tiene subtítulos este video?
    pub fn tiene_subtitulos(&self) -> bool {
        self.subtitulos.is_some()
    }

    /// El subtítulo que va cuando el video está en `segundos`, si se están mostrando.
    pub fn subtitulo(&self, segundos: f64) -> Option<&str> {
        self.subtitulos.as_ref().filter(|_| self.con_subtitulos).and_then(|s| s.en((segundos * 1e6) as i64))
    }

    /// ¿Está saliendo su sonido por la salida del sistema?
    pub fn suena(&self) -> bool {
        self.reproduciendo && self.con_sonido
    }

    /// Cuántas imágenes se decodificaron y cuántas se saltaron por llegar tarde.
    pub fn cuenta(&self) -> (u64, u64) {
        self.reproductor.cuenta()
    }

    /// La imagen que está en pantalla.
    pub fn a_la_vista(&self) -> Option<&Cuadro> {
        self.actual.as_deref()
    }

    /// Por dónde va el video, en segundos.
    pub fn posicion(&mut self, ahora: f64, musica: &MusicState) -> f64 {
        if !self.reproduciendo {
            return self.base;
        }
        if self.con_sonido {
            match musica.prestada_posicion() {
                Some(del_sonido) => {
                    if let Some((destino, cuando)) = self.salto {
                        if (del_sonido - destino).abs() > 0.4 && ahora - cuando < 1.0 {
                            return self.ultima;
                        }
                        self.salto = None;
                    }
                    self.ultima = self.reloj.leer(del_sonido, ahora).clamp(0.0, self.duracion());
                    return self.ultima;
                }
                // El sonido se acabó antes que la imagen: de aquí en adelante, el reloj corriente.
                None => {
                    self.con_sonido = false;
                    self.base = self.ultima;
                    self.desde = Some(ahora);
                }
            }
        }
        self.ultima = (self.base + self.desde.map_or(0.0, |d| ahora - d)).clamp(0.0, self.duracion());
        self.ultima
    }

    /// Echa a andar el sonido del video desde `momento`, si el video trae y hay por dónde.
    fn sonar_desde(&mut self, momento: f64, musica: &mut MusicState) {
        self.con_sonido = false;
        if !self.datos().con_sonido {
            return;
        }
        match musica.prestar(&self.ruta) {
            Ok(true) => {
                if momento > 0.02 {
                    musica.prestada_saltar(momento);
                }
                self.con_sonido = true;
            }
            Ok(false) => {}
            Err(e) => registrar(&format!("video: el sonido no se pudo reproducir: {e}")),
        }
    }

    pub fn reproducir(&mut self, ahora: f64, musica: &mut MusicState) {
        if self.reproduciendo {
            return;
        }
        if self.termino {
            // Terminó: «reproducir» es verlo de nuevo desde el principio.
            self.reproductor.saltar(0.0);
            (self.base, self.ultima, self.termino, self.esperando_primera) = (0.0, 0.0, false, true);
        }
        self.reproduciendo = true;
        self.controles_hasta = ahora + CONTROLES_A_LA_VISTA;
        if self.esperando_primera {
            // Todavía no hay ninguna imagen que mostrar (el video se está abriendo): el sonido y
            // el reloj parten cuando llegue la primera, no antes. Si no, el sonido se adelanta y
            // las primeras imágenes llegan cuando su momento ya pasó.
            self.partida_pendiente = true;
            self.desde = None;
            self.reloj.olvidar();
        } else {
            self.partir(ahora, musica);
        }
    }

    /// Echa a andar el sonido y el reloj desde donde está el video.
    fn partir(&mut self, ahora: f64, musica: &mut MusicState) {
        self.partida_pendiente = false;
        // El sonido sigue donde quedó si la salida sigue prestada; si no, se pide de nuevo.
        if self.con_sonido && musica.prestada() && musica.prestada_posicion().is_some() {
            musica.prestada_seguir();
        } else {
            self.sonar_desde(self.base, musica);
        }
        self.reloj.olvidar();
        self.desde = Some(ahora);
    }

    pub fn pausar(&mut self, musica: &MusicState) {
        if !self.reproduciendo {
            return;
        }
        self.reproduciendo = false;
        self.partida_pendiente = false;
        self.base = self.ultima;
        self.desde = None;
        self.reloj.olvidar();
        if self.con_sonido {
            musica.prestada_pausar();
        }
    }

    /// Va a otro momento del video.
    pub fn saltar(&mut self, momento: f64, ahora: f64, musica: &mut MusicState) {
        let momento = momento.clamp(0.0, (self.duracion() - 0.05).max(0.0));
        self.reproductor.saltar(momento);
        self.salto = Some((momento, ahora));
        if self.con_sonido && musica.prestada() && musica.prestada_posicion().is_some() {
            musica.prestada_saltar(momento);
        } else if self.reproduciendo && !self.partida_pendiente {
            // El sonido ya había terminado (o no estaba): parte de nuevo desde ahí.
            self.sonar_desde(momento, musica);
        } else {
            self.con_sonido = false;
        }
        (self.base, self.ultima) = (momento, momento);
        self.desde = (self.reproduciendo && !self.partida_pendiente).then_some(ahora);
        self.reloj.olvidar();
        (self.esperando_primera, self.termino) = (true, false);
    }

    /// Pone en pantalla una imagen nueva. Devuelve la que queda a la vista.
    fn mostrar(&mut self, cuadro: Cuadro) -> Arc<Cuadro> {
        let nueva = Arc::new(cuadro);
        if let Some(anterior) = self.actual.replace(nueva.clone()) {
            self.viejas.push(anterior);
        }
        nueva
    }

    /// Las imágenes que ya nadie mira vuelven al reproductor, para usar su memoria de nuevo.
    fn reciclar(&mut self) {
        for vieja in std::mem::take(&mut self.viejas) {
            match Arc::try_unwrap(vieja) {
                Ok(cuadro) => self.reproductor.devolver(cuadro),
                // El dibujante todavía la tiene: se intenta en el fotograma siguiente.
                Err(vieja) if self.viejas.len() < 4 => self.viejas.push(vieja),
                Err(_) => {}
            }
        }
    }
}

impl VideoState {
    pub fn new(dir: PathBuf) -> Self {
        VideoState { dir, videos: Vec::new(), mirada: false, miniaturas: HashMap::new(), hilo_de_miniaturas: None, ocupado: Arc::new(AtomicBool::new(false)), abierto: None, mensaje: None, dibujante_propio: false, pedir_fotograma: false, a_la_vista: None, para_el_dibujante: None, quitar_del_dibujante: false, fabrica: None, quedo_en: HashMap::new(), completa: false, con_subtitulos: true }
    }

    /// La carpeta de videos lista, con el video de ejemplo la primera vez. (Si la persona lo
    /// borra, no vuelve: una marca fuera de la carpeta recuerda que ya se puso.)
    fn asegurar(&self) {
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let marca = crate::marca_de_ejemplos(&self.dir);
        if !marca.exists() {
            let _ = std::fs::write(self.dir.join(EJEMPLO.0), EJEMPLO.1);
            let _ = std::fs::write(&marca, "video de ejemplo creado\n");
        }
    }

    /// Lee la carpeta de videos. Lo que ya se leyó y no cambió no se lee de nuevo.
    pub fn mirar(&mut self) {
        self.asegurar();
        let mut rutas = Vec::new();
        videos_en(&self.dir, HONDURA, &mut rutas);
        let mut leidos: HashMap<PathBuf, Video> = std::mem::take(&mut self.videos).into_iter().map(|v| (v.ruta.clone(), v)).collect();
        let mut lista: Vec<Video> = rutas
            .into_iter()
            .map(|p| {
                if let Some(v) = leidos.remove(&p).filter(|v| v.sello.is_some() && v.sello == sello(&p)) {
                    return v;
                }
                let datos = crate::plataforma::protegido("leer un video", || crate::video::datos_de(&p)).and_then(|d| d);
                let nombre = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Video { nombre, peso: std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0), datos, sello: sello(&p), ruta: p }
            })
            .collect();
        lista.sort_by_cached_key(|v| v.ruta.strip_prefix(&self.dir).unwrap_or(&v.ruta).to_string_lossy().to_lowercase());
        self.videos = lista;
        self.mirada = true;
        self.pedir_miniaturas();
    }

    /// Pide la miniatura de cada video que se pueda reproducir y todavía no la tenga (o cuyo
    /// archivo haya cambiado), y olvida las de los videos que ya no están.
    fn pedir_miniaturas(&mut self) {
        self.miniaturas.retain(|ruta, _| self.videos.iter().any(|v| &v.ruta == ruta));
        let faltan: Vec<(PathBuf, Option<(u64, std::time::SystemTime)>)> =
            self.videos.iter().filter(|v| v.datos.is_ok() && self.miniaturas.get(&v.ruta).is_none_or(|(sello, _)| *sello != v.sello)).map(|v| (v.ruta.clone(), v.sello)).take(CON_MINIATURA.saturating_sub(self.miniaturas.len())).collect();
        if faltan.is_empty() {
            return;
        }
        if self.hilo_de_miniaturas.is_none() {
            let (pedidos, por_hacer) = channel::<PathBuf>();
            let (hechas, listas) = channel();
            let (ocupado, fabrica) = (self.ocupado.clone(), self.fabrica);
            let hilo = std::thread::Builder::new().name("video-miniaturas".into()).spawn(move || {
                for ruta in por_hacer {
                    // Con un video abierto se espera: el decodificador es para él.
                    while ocupado.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                    let fabrica = fabrica.map(|f| f());
                    let miniatura = crate::plataforma::protegido("sacar la miniatura de un video", || crate::video::miniatura(&ruta, fabrica.as_ref(), MINIATURA.0, MINIATURA.1)).and_then(|m| m);
                    if hechas.send((ruta, miniatura)).is_err() {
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
            if hilo.pedidos.send(ruta.clone()).is_ok() {
                self.miniaturas.insert(ruta, (sello, Miniatura::Pendiente));
            }
        }
    }

    /// Recoge las miniaturas que el hilo ya sacó. Devuelve si todavía falta alguna.
    fn recoger_miniaturas(&mut self, ctx: &egui::Context) -> bool {
        if let Some(hilo) = &self.hilo_de_miniaturas {
            while let Ok((ruta, miniatura)) = hilo.listas.try_recv() {
                let Some((_, lugar)) = self.miniaturas.get_mut(&ruta) else { continue };
                *lugar = match miniatura {
                    Ok(m) => Miniatura::Lista(ctx.load_texture("miniatura_de_video", egui::ColorImage::from_rgba_premultiplied([m.ancho, m.alto], &m.rgba), egui::TextureOptions::LINEAR)),
                    Err(_) => Miniatura::Ninguna,
                };
            }
        }
        self.miniaturas.values().any(|(_, m)| matches!(m, Miniatura::Pendiente))
    }

    /// ¿Tiene ya su miniatura el video de ese nombre? (Para las pruebas.)
    pub fn con_miniatura(&self, nombre: &str) -> bool {
        self.videos.iter().find(|v| v.nombre == nombre).and_then(|v| self.miniaturas.get(&v.ruta)).is_some_and(|(_, m)| matches!(m, Miniatura::Lista(_)))
    }

    /// La carpeta cambió por fuera (un computador copió o borró videos por USB).
    pub fn volver_a_mirar(&mut self) {
        self.mirada = false;
    }

    /// La imagen del video que está en pantalla, para quien la muestra en una capa del equipo.
    pub fn cuadro_a_la_vista(&self) -> Option<Arc<Cuadro>> {
        self.abierto.as_ref().and_then(|a| a.actual.clone())
    }

    /// ¿Hay un video corriendo? (Mientras corre, la pantalla no se apaga sola.)
    pub fn corriendo(&self) -> bool {
        self.abierto.as_ref().is_some_and(|a| a.reproduciendo)
    }

    /// ¿Está sonando un video por la salida de sonido?
    pub fn sonando(&self) -> bool {
        // (También mientras se abre uno que trae sonido: así un parlante Bluetooth se va preparando.)
        self.abierto.as_ref().is_some_and(|a| a.reproduciendo && (a.con_sonido || (a.partida_pendiente && a.datos().con_sonido)))
    }

    /// Abre un video y lo echa a andar.
    pub fn abrir(&mut self, ruta: &Path, ahora: f64, musica: &mut MusicState) -> Result<(), String> {
        self.cerrar(musica);
        let fabrica = self.fabrica.map(|f| f());
        let abierto = crate::plataforma::protegido("abrir un video", || match fabrica {
            Some(f) => Reproductor::abrir_con(ruta, f),
            None => Reproductor::abrir(ruta),
        })
        .and_then(|r| r);
        let reproductor = match abierto {
            Ok(r) => r,
            Err(e) => {
                let nombre = ruta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(format!("No se puede reproducir «{nombre}»: {e}"));
            }
        };
        let titulo = ruta.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut a = Abierto {
            ruta: ruta.to_path_buf(),
            titulo,
            reproductor,
            reproduciendo: false,
            base: 0.0,
            desde: None,
            ultima: 0.0,
            con_sonido: false,
            reloj: Reloj::default(),
            actual: None,
            viejas: Vec::new(),
            textura: None,
            completa: self.completa,
            controles_hasta: 0.0,
            esperando_primera: true,
            partida_pendiente: false,
            salto: None,
            termino: false,
            arrastre: None,
            subtitulos: crate::plataforma::protegido("leer los subtítulos", || crate::video::subtitulos::Subtitulos::de(ruta)).ok().flatten().map(|(_, s)| s),
            con_subtitulos: self.con_subtitulos,
        };
        // Si se dejó a medias, sigue desde ahí (salvo que estuviera recién empezado o por terminar).
        if let Some(quedo) = self.quedo_en.get(ruta).copied().filter(|q| *q > 5.0 && *q < a.duracion() - 10.0) {
            a.reproductor.saltar(quedo);
            (a.base, a.ultima) = (quedo, quedo);
        }
        a.reproducir(ahora, musica);
        self.mensaje = None;
        self.abierto = Some(a);
        self.ocupado.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Cierra el video abierto, y recuerda por dónde iba.
    pub fn cerrar(&mut self, musica: &mut MusicState) {
        let Some(a) = self.abierto.take() else { return };
        self.ocupado.store(false, Ordering::Relaxed);
        self.completa = a.completa;
        if a.subtitulos.is_some() {
            self.con_subtitulos = a.con_subtitulos;
        }
        if a.termino {
            self.quedo_en.remove(&a.ruta);
        } else {
            self.quedo_en.insert(a.ruta.clone(), a.ultima.floor());
        }
        if a.con_sonido && musica.prestada() {
            musica.recuperar();
        }
        self.para_el_dibujante = None;
        self.quitar_del_dibujante = true;
    }

    /// Pausa el video (la pantalla se apagó, o la app dejó de estar a la vista).
    pub fn pausar(&mut self, musica: &MusicState) {
        if let Some(a) = &mut self.abierto {
            a.pausar(musica);
        }
        self.anotar_donde_quedo();
    }

    /// Anota por dónde va el video abierto, si está detenido: así, si la tablet se apaga con el
    /// video en pausa, al volver sigue desde ahí. (Corriendo no se anota: sería escribir en el
    /// disco a cada rato.)
    fn anotar_donde_quedo(&mut self) {
        let Some(a) = self.abierto.as_ref().filter(|a| !a.reproduciendo) else { return };
        if a.termino {
            self.quedo_en.remove(&a.ruta);
        } else if self.quedo_en.get(&a.ruta) != Some(&a.ultima.floor()) {
            self.quedo_en.insert(a.ruta.clone(), a.ultima.floor());
        }
    }

    /// Dónde quedó cada video, para guardarlo: su nombre dentro de la carpeta Videos y el
    /// segundo. En orden, para que guardarlo dos veces dé lo mismo.
    pub fn donde_quedaron(&self) -> Vec<(String, f64)> {
        let mut lista: Vec<(String, f64)> = self.quedo_en.iter().filter_map(|(ruta, segundo)| Some((ruta.strip_prefix(&self.dir).ok()?.to_string_lossy().into_owned(), *segundo))).collect();
        lista.sort_by(|a, b| a.0.cmp(&b.0));
        lista.truncate(500);
        lista
    }

    /// Lo guardado la última vez. Lo que no sea un nombre dentro de la carpeta, o un número, se ignora.
    pub fn recordar_donde_quedaron(&mut self, guardados: Vec<(String, f64)>) {
        for (nombre, segundo) in guardados.into_iter().take(500) {
            let dentro = Path::new(&nombre).components().all(|c| matches!(c, std::path::Component::Normal(_)));
            if dentro && !nombre.is_empty() && segundo.is_finite() && segundo >= 0.0 {
                self.quedo_en.insert(self.dir.join(nombre), segundo.floor());
            }
        }
    }

    /// Lo que el dibujante de Óxido OS tiene que hacer con la imagen del video tras este fotograma.
    pub fn para_el_dibujante(&mut self) -> ParaElDibujante {
        if std::mem::take(&mut self.quitar_del_dibujante) && self.abierto.is_none() {
            return ParaElDibujante::Quitar;
        }
        match self.para_el_dibujante.take() {
            Some(c) => ParaElDibujante::Poner(c),
            None => ParaElDibujante::Nada,
        }
    }

    /// Avanza el video abierto: la imagen que toca según el reloj, el final, las fallas. Devuelve
    /// en cuánto hay que volver a dibujar (`None` = no hace falta por el video).
    fn avanzar(&mut self, ahora: f64, musica: &mut MusicState) -> Option<f64> {
        let a = self.abierto.as_mut()?;
        if let Some(falla) = a.reproductor.falla() {
            self.mensaje = Some(format!("No se pudo seguir con «{}»: {falla}", a.titulo));
            self.cerrar(musica);
            return Some(0.0);
        }
        // Alguien más tomó la salida de sonido (se puso una canción): el video queda en pausa.
        if a.reproduciendo && a.con_sonido && !musica.prestada() {
            a.con_sonido = false;
            a.pausar(musica);
        }
        // El audífono Bluetooth se fue: igual.
        if a.reproduciendo && a.con_sonido && musica.prestada_perdida() {
            a.pausar(musica);
        }
        a.reciclar();
        let mut nueva = None;
        let mut volver = None;
        // Se saltó a un momento desde el que ya no queda ninguna imagen (el sonido puede durar
        // un poco más que la imagen): es el final, aunque el video esté en pausa.
        let mut sin_mas_imagenes = false;
        // El sonido y el reloj parten en el fotograma siguiente al de la primera imagen: para
        // entonces ya está en pantalla. (Ponerla la primera vez toma su tiempo: hay que preparar
        // al escalador, o subir la imagen; si el reloj partiera antes, las siguientes llegarían tarde.)
        if a.reproduciendo && a.partida_pendiente && !a.esperando_primera {
            a.partir(ahora, musica);
        }
        if a.esperando_primera {
            match a.reproductor.primera() {
                Some(c) => {
                    a.esperando_primera = false;
                    nueva = Some(a.mostrar(c));
                    volver = Some(0.0);
                }
                None if a.reproductor.termino() => {
                    a.esperando_primera = false;
                    sin_mas_imagenes = true;
                }
                None => volver = Some(0.01),
            }
        } else if a.reproduciendo {
            let momento = a.posicion(ahora, musica);
            let turno = a.reproductor.turno(momento + ADELANTO);
            if let Some(c) = turno.cuadro {
                nueva = Some(a.mostrar(c));
            }
            // Se vuelve a dibujar cuando le toque a la siguiente; si aún no está lista, pronto.
            volver = Some(turno.falta.map_or(0.008, |f| f.clamp(0.0, 0.1)));
        }
        // El sonido puede durar un poco más que la imagen: mientras siga sonando, queda la última
        // imagen a la vista y el video no se da por terminado.
        let sigue_el_sonido = a.reproduciendo && a.con_sonido && musica.prestada() && musica.prestada_posicion().is_some();
        if sigue_el_sonido && a.reproductor.termino() {
            volver = Some(0.1);
        }
        if (a.reproduciendo || sin_mas_imagenes) && !a.esperando_primera && !sigue_el_sonido && a.reproductor.termino() {
            // Se mostró la última: el video queda detenido al final.
            a.pausar(musica);
            (a.base, a.ultima, a.termino) = (a.duracion(), a.duracion(), true);
            if a.con_sonido && musica.prestada() {
                musica.recuperar();
            }
            a.con_sonido = false;
            volver = Some(0.0);
        }
        if let Some(c) = nueva {
            if self.dibujante_propio {
                self.para_el_dibujante = Some(c);
            }
        }
        self.anotar_donde_quedo();
        volver
    }
}

/// Un botón redondo con su símbolo dibujado.
fn boton(ui: &Ui, centro: egui::Pos2, radio: f32, nombre: &str, fondo: Color32, dibujar: impl FnOnce(&egui::Painter, egui::Pos2, f32, Color32)) -> egui::Response {
    let r = Rect::from_center_size(centro, vec2(radio * 2.0, radio * 2.0));
    let resp = labeled(ui, r, Id::unique(("video_boton", nombre)), Sense::click(), nombre);
    let p = ui.painter();
    p.circle_filled(centro, radio, if resp.hovered() { crate::lerp_color(fondo, Color32::WHITE, 0.15) } else { fondo });
    dibujar(p, centro, radio, Color32::WHITE);
    resp
}

fn triangulo(p: &egui::Painter, c: egui::Pos2, s: f32, hacia: f32, color: Color32) {
    p.add(Shape::convex_polygon(vec![c + vec2(-s * 0.5 * hacia, -s * 0.6), c + vec2(s * 0.6 * hacia, 0.0), c + vec2(-s * 0.5 * hacia, s * 0.6)], color, Stroke::NONE));
}

/// Una franja que se va oscureciendo de arriba abajo (o al revés), para que los controles se
/// lean encima de cualquier imagen.
fn velo(p: &egui::Painter, r: Rect, arriba: Color32, abajo: Color32) {
    let mut malla = egui::Mesh::default();
    malla.colored_vertex(r.left_top(), arriba);
    malla.colored_vertex(r.right_top(), arriba);
    malla.colored_vertex(r.right_bottom(), abajo);
    malla.colored_vertex(r.left_bottom(), abajo);
    malla.add_triangle(0, 1, 2);
    malla.add_triangle(0, 2, 3);
    p.add(Shape::mesh(malla));
}

/// El dibujo de un video en la lista: un rectángulo oscuro con el triángulo de «reproducir».
fn caratula(p: &egui::Painter, r: Rect, se_puede: bool) {
    crate::gradient(p, r, Color32::from_rgb(46, 52, 70), Color32::from_rgb(22, 24, 34));
    let c = r.center();
    p.circle_filled(c, r.height() * 0.3, Color32::from_white_alpha(if se_puede { 40 } else { 14 }));
    triangulo(p, c + vec2(r.height() * 0.03, 0.0), r.height() * 0.26, 1.0, Color32::from_white_alpha(if se_puede { 230 } else { 70 }));
}

impl OsApp {
    /// La carpeta donde se guardan los videos.
    pub fn carpeta_videos(&self) -> PathBuf {
        self.data_dir.join("Videos")
    }

    /// Abre en la app un video elegido en otra parte (Archivos, o una orden desde fuera).
    pub fn video_abrir(&mut self, ruta: &Path, ahora: f64) -> Result<(), String> {
        self.video.abrir(ruta, ahora, &mut self.music)
    }

    /// Lo que una orden desde fuera le puede pedir al video abierto: «pausa», «sigue»,
    /// «completa», «cerrar» o «saltar» a un momento. `Err` = no hay video abierto, o no se entiende.
    pub fn video_pedir(&mut self, que: &str, momento: Option<f64>, ahora: f64) -> Result<(), ()> {
        let musica = &mut self.music;
        let Some(a) = self.video.abierto.as_mut() else { return Err(()) };
        match (que, momento) {
            ("pausa", _) => a.pausar(musica),
            ("sigue", _) => a.reproducir(ahora, musica),
            ("completa", _) => a.completa = !a.completa,
            ("saltar", Some(m)) => a.saltar(m, ahora, musica),
            ("cerrar", _) => self.video.cerrar(&mut self.music),
            _ => return Err(()),
        }
        Ok(())
    }

    /// Un botón de música (el del cable de los audífonos, los de un parlante Bluetooth): con un
    /// video a la vista, lo maneja a él. `que` es «tocar», «pausar», «alternar», «siguiente» o
    /// «anterior» (estos dos saltan diez segundos). `false` = no hay video a la vista: es para Música.
    pub fn video_boton(&mut self, que: &str, ahora: f64) -> bool {
        if self.current != Some(crate::AppId::Video) || !self.en_el_escritorio() {
            return false;
        }
        let musica = &mut self.music;
        let Some(a) = self.video.abierto.as_mut() else { return false };
        match que {
            "tocar" => a.reproducir(ahora, musica),
            "pausar" => a.pausar(musica),
            "alternar" if a.reproduciendo => a.pausar(musica),
            "alternar" => a.reproducir(ahora, musica),
            "siguiente" | "anterior" => {
                let momento = a.posicion(ahora, musica) + if que == "siguiente" { 10.0 } else { -10.0 };
                a.saltar(momento, ahora, musica);
            }
            _ => {}
        }
        true
    }

    /// Botón «Atrás» del sistema dentro de Videos. `false` si no queda nada que cerrar.
    pub fn video_back(&mut self) -> bool {
        match &mut self.video.abierto {
            Some(a) if a.completa => a.completa = false,
            Some(_) => self.video.cerrar(&mut self.music),
            None => return false,
        }
        true
    }

    /// Lo que hay que hacer con el video en cada fotograma del sistema, esté o no la app a la
    /// vista: si no lo está, un video que corría queda en pausa.
    pub fn video_al_dia(&mut self, a_la_vista: bool) {
        // Dónde queda dibujado el video lo dice la app en cada fotograma, si llega a dibujarlo.
        self.video.a_la_vista = None;
        if !a_la_vista && self.video.corriendo() {
            self.video.pausar(&self.music);
        }
    }

    pub fn app_video(&mut self, ui: &mut Ui, content: Rect, pal: Palette) {
        let ctx = ui.ctx().clone();
        let ahora = ctx.input(|i| i.time);
        if let Some(en) = self.video.avanzar(ahora, &mut self.music) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(en));
        }
        if std::mem::take(&mut self.video.pedir_fotograma) {
            ctx.request_repaint();
        }
        let Some(completa) = self.video.abierto.as_ref().map(|a| a.completa) else {
            self.video_lista(ui, content, pal, ahora);
            return;
        };
        if completa {
            // A pantalla completa: por encima de todo lo demás del sistema.
            let todo = ctx.content_rect();
            egui::Area::new(Id::unique("video_completa")).order(Order::Foreground).fixed_pos(todo.min).show(&ctx, |ui| {
                self.video_pantalla(ui, todo, ahora);
            });
        } else {
            self.video_pantalla(ui, content, ahora);
        }
    }

    /// La lista de videos de la carpeta.
    fn video_lista(&mut self, ui: &mut Ui, content: Rect, pal: Palette, ahora: f64) {
        let v = &mut self.video;
        if !v.mirada {
            v.mirar();
        }
        // Las miniaturas van llegando de a una: mientras falte alguna, se vuelve a mirar pronto.
        if v.recoger_miniaturas(ui.ctx()) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        let hay_decodificador = v.fabrica.is_some() || crate::video::hay_decodificador();
        let mut abrir: Option<PathBuf> = None;
        let mut actualizar = false;
        let adentro = content.shrink2(vec2(24.0, 14.0));
        ui.scope_builder(UiBuilder::new().max_rect(adentro).id_salt("video_lista"), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Videos").size(24.0).strong().color(pal.text));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("{}", v.videos.len())).size(15.0).color(pal.sub));
                ui.add_space(14.0);
                if ui.button(RichText::new("Actualizar").size(14.5)).clicked() {
                    actualizar = true;
                }
            });
            if !hay_decodificador {
                ui.label(RichText::new("Este equipo no tiene con qué decodificar video: los videos se pueden guardar aquí, pero no reproducir.").size(14.0).color(Color32::from_rgb(255, 170, 120)));
            }
            if let Some(m) = &v.mensaje {
                ui.label(RichText::new(m).size(14.0).color(Color32::from_rgb(255, 170, 120)));
            }
            ui.add_space(6.0);
            if v.videos.is_empty() {
                ui.add_space(30.0);
                heading(ui, pal, "Todavía no hay videos");
                ui.label(RichText::new("Conecta la tablet a un computador con el cable USB y copia tus videos a la carpeta Videos. Se reproducen los archivos MP4 (también .m4v y .mov) y MKV con video H.264 o HEVC.").size(15.0).color(pal.sub));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, video) in v.videos.iter().enumerate() {
                    let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
                    let resp = labeled(ui, fila, Id::unique(("video_fila", i)), Sense::click(), format!("Video {}", video.nombre));
                    let p = ui.painter();
                    if resp.hovered() {
                        p.rect_filled(fila, 12.0, pal.panel2);
                    }
                    let cuadro = Rect::from_min_size(fila.min + vec2(8.0, 8.0), vec2(120.0, 68.0));
                    match v.miniaturas.get(&video.ruta) {
                        Some((_, Miniatura::Lista(imagen))) => {
                            p.image(imagen.id(), cuadro, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            // El triángulo de «reproducir», chico, en una esquina.
                            let c = cuadro.left_bottom() + vec2(16.0, -16.0);
                            p.circle_filled(c, 11.0, Color32::from_black_alpha(150));
                            triangulo(p, c + vec2(1.0, 0.0), 9.0, 1.0, Color32::WHITE);
                        }
                        _ => caratula(p, cuadro, video.datos.is_ok()),
                    }
                    p.text(pos2(cuadro.right() + 16.0, fila.top() + 30.0), Align2::LEFT_CENTER, &video.nombre, FontId::proportional(17.0), pal.text);
                    let peso = crate::tamano_legible(video.peso);
                    let (detalle, color) = match &video.datos {
                        Ok(d) => {
                            let (ancho, alto) = medidas_a_la_vista(d);
                            let quedo = v.quedo_en.get(&video.ruta).filter(|q| **q > 5.0).map(|q| format!(" · quedó en {}", fmt_time(*q))).unwrap_or_default();
                            (format!("{} · {ancho:.0}×{alto:.0} · {peso}{quedo}", fmt_time(d.duracion)), pal.sub)
                        }
                        Err(e) => (format!("{peso} · no se puede reproducir: {e}"), Color32::from_rgb(255, 170, 120)),
                    };
                    p.text(pos2(cuadro.right() + 16.0, fila.top() + 56.0), Align2::LEFT_CENTER, detalle, FontId::proportional(13.5), color);
                    if resp.clicked() {
                        abrir = Some(video.ruta.clone());
                    }
                }
            });
        });
        if actualizar {
            v.volver_a_mirar();
            v.mensaje = None;
        }
        if let Some(ruta) = abrir {
            if let Err(e) = self.video.abrir(&ruta, ahora, &mut self.music) {
                self.video.mensaje = Some(e);
            }
            ui.ctx().request_repaint();
        }
    }

    /// El video abierto dentro de `zona`, con sus controles.
    fn video_pantalla(&mut self, ui: &mut Ui, zona: Rect, ahora: f64) {
        enum Pedido {
            Alternar,
            Saltar(f64),
            Completa,
            Subtitulos,
            Cerrar,
        }
        let ctx = ui.ctx().clone();
        let propio = self.video.dibujante_propio;
        let aviso = self.toast.clone();
        let musica = &mut self.music;
        let Some(a) = self.video.abierto.as_mut() else { return };
        let mut pedido: Option<Pedido> = None;
        let mut dibujado = None;
        let duracion = a.duracion();
        let posicion = a.posicion(ahora, musica);

        // Toda la zona es del video: un toque en cualquier parte muestra u oculta los controles.
        let fondo = labeled(ui, zona, Id::unique("video_fondo"), Sense::click(), "Video");
        let p = ui.painter().clone();
        p.rect_filled(zona, 0.0, Color32::BLACK);

        // La imagen, entera y sin deformarla, lo más grande que quepa.
        let (ancho, alto) = medidas_a_la_vista(a.datos());
        let escala = (zona.width() / ancho).min(zona.height() / alto);
        let donde = Rect::from_center_size(zona.center(), vec2(ancho * escala, alto * escala));
        let giro = a.datos().giro;
        if let Some(cuadro) = a.actual.clone() {
            let textura = if propio {
                Some(TEXTURA)
            } else {
                // En el simulador se pasa a colores aquí y se le entrega al chip gráfico del PC.
                if a.textura.as_ref().map(|(serie, _)| *serie) != Some(cuadro.serie) {
                    let px = cuadro.a_colores();
                    let bytes: Vec<u8> = px.iter().flat_map(|c| c.to_le_bytes()).collect();
                    let imagen = egui::ColorImage::from_rgba_premultiplied([cuadro.ancho, cuadro.alto], &bytes);
                    match &mut a.textura {
                        Some((serie, t)) => {
                            t.set(imagen, egui::TextureOptions::LINEAR);
                            *serie = cuadro.serie;
                        }
                        None => a.textura = Some((cuadro.serie, ctx.load_texture("video", imagen, egui::TextureOptions::LINEAR))),
                    }
                }
                a.textura.as_ref().map(|(_, t)| t.id())
            };
            if propio {
                dibujado = Some((donde, giro));
            }
            if let Some(id) = textura {
                // Las cuatro esquinas de la pantalla (arriba a la izquierda y siguiendo el reloj)
                // y el punto de la imagen que le toca a cada una, según el giro.
                let esquinas = [donde.left_top(), donde.right_top(), donde.right_bottom(), donde.left_bottom()];
                let de_la_imagen = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
                let corrida = match giro {
                    90 => 3,
                    180 => 2,
                    270 => 1,
                    _ => 0,
                };
                let mut malla = egui::Mesh::with_texture(id);
                for (i, esquina) in esquinas.iter().enumerate() {
                    malla.vertices.push(egui::epaint::Vertex { pos: *esquina, uv: de_la_imagen[(i + corrida) % 4], color: Color32::WHITE });
                }
                malla.indices.extend([0, 1, 2, 0, 2, 3]);
                p.add(Shape::mesh(malla));
            }
        } else {
            p.text(zona.center(), Align2::CENTER_CENTER, "Abriendo el video…", FontId::proportional(18.0), Color32::from_gray(170));
        }

        // El subtítulo de este momento, abajo y al centro de la imagen: letras blancas con borde
        // negro, para que se lean sobre cualquier cosa. Con los controles a la vista, sube un poco.
        let controles = !a.reproduciendo || ahora < a.controles_hasta || a.arrastre.is_some();
        if let Some(texto) = a.subtitulo(posicion) {
            let letra = FontId::proportional((donde.height() / 17.0).clamp(15.0, 34.0));
            let mut y = donde.bottom().min(zona.bottom() - if controles { 84.0 } else { 0.0 }) - letra.size * 0.6;
            for renglon in texto.lines().rev().take(4) {
                let letras = p.layout(renglon.to_string(), letra.clone(), Color32::WHITE, donde.width() * 0.92);
                let esquina = pos2(donde.center().x - letras.size().x / 2.0, y - letras.size().y);
                let borde = (letra.size / 14.0).max(1.2);
                for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (0.0, -1.4), (0.0, 1.4), (-1.4, 0.0), (1.4, 0.0)] {
                    p.galley_with_override_text_color(esquina + vec2(dx * borde, dy * borde), letras.clone(), Color32::BLACK);
                }
                p.galley(esquina, letras.clone(), Color32::WHITE);
                y -= letras.size().y;
            }
        }

        // Los controles: siempre a la vista con el video detenido; corriendo, un rato tras el último toque.
        if fondo.clicked() {
            a.controles_hasta = if a.reproduciendo && ahora < a.controles_hasta { 0.0 } else { ahora + CONTROLES_A_LA_VISTA };
        }
        let a_la_vista = !a.reproduciendo || ahora < a.controles_hasta || a.arrastre.is_some();
        if a_la_vista {
            let blanco = Color32::WHITE;
            let oscuro = Color32::from_black_alpha(150);
            // Arriba: volver y el nombre.
            let arriba = Rect::from_min_size(zona.min, vec2(zona.width(), 60.0));
            velo(&p, arriba, Color32::from_black_alpha(170), Color32::TRANSPARENT);
            if boton(ui, arriba.left_center() + vec2(38.0, 0.0), 22.0, "Cerrar el video", Color32::from_black_alpha(90), |p, c, r, col| {
                let s = Stroke::new(2.4, col);
                p.line_segment([c + vec2(r * 0.3, -r * 0.4), c + vec2(-r * 0.25, 0.0)], s);
                p.line_segment([c + vec2(-r * 0.25, 0.0), c + vec2(r * 0.3, r * 0.4)], s);
            })
            .clicked()
            {
                pedido = Some(Pedido::Cerrar);
            }
            p.text(arriba.left_center() + vec2(76.0, 0.0), Align2::LEFT_CENTER, &a.titulo, FontId::proportional(18.0), blanco);

            // Al medio: reproducir o pausa, y diez segundos atrás o adelante.
            let c = zona.center();
            let corriendo = a.reproduciendo;
            if boton(ui, c, 40.0, if corriendo { "Pausa" } else { "Reproducir" }, oscuro, |p, c, r, col| {
                if corriendo {
                    let w = r * 0.18;
                    p.rect_filled(Rect::from_center_size(c - vec2(w * 1.1, 0.0), vec2(w, r * 0.9)), 2.0, col);
                    p.rect_filled(Rect::from_center_size(c + vec2(w * 1.1, 0.0), vec2(w, r * 0.9)), 2.0, col);
                } else {
                    triangulo(p, c + vec2(r * 0.08, 0.0), r * 0.8, 1.0, col);
                }
            })
            .clicked()
            {
                pedido = Some(Pedido::Alternar);
            }
            for (hacia, nombre) in [(-1.0f32, "Retroceder 10 segundos"), (1.0, "Adelantar 10 segundos")] {
                if boton(ui, c + vec2(hacia * 120.0, 0.0), 28.0, nombre, oscuro, |p, c, r, col| {
                    triangulo(p, c - vec2(hacia * r * 0.22, 0.0), r * 0.5, hacia, col);
                    triangulo(p, c + vec2(hacia * r * 0.22, 0.0), r * 0.5, hacia, col);
                })
                .clicked()
                {
                    pedido = Some(Pedido::Saltar(posicion + hacia as f64 * 10.0));
                }
            }

            // Abajo: el tiempo, la barra para saltar y la pantalla completa.
            let abajo = Rect::from_min_max(pos2(zona.left(), zona.bottom() - 76.0), zona.max);
            velo(&p, abajo, Color32::TRANSPARENT, Color32::from_black_alpha(190));
            let y = abajo.bottom() - 30.0;
            // (A la derecha van la duración y los botones: uno más si el video trae subtítulos.)
            let de_botones = if a.tiene_subtitulos() { 204.0 } else { 150.0 };
            let barra = Rect::from_min_max(pos2(zona.left() + 92.0, y - 16.0), pos2(zona.right() - de_botones, y + 16.0));
            let resp = labeled(ui, barra, Id::unique("video_barra"), Sense::click_and_drag(), "Posición del video");
            let en_la_barra = |x: f32| ((x - barra.left()) / barra.width()).clamp(0.0, 1.0) as f64 * duracion;
            if resp.dragged() {
                if let Some(pt) = resp.interact_pointer_pos() {
                    a.arrastre = Some(en_la_barra(pt.x));
                }
            }
            if resp.clicked() || resp.drag_stopped() {
                let destino = resp.interact_pointer_pos().map(|pt| en_la_barra(pt.x)).or(a.arrastre);
                a.arrastre = None;
                if let Some(d) = destino {
                    pedido = Some(Pedido::Saltar(d));
                }
            }
            let marcada = a.arrastre.unwrap_or(posicion);
            let parte = if duracion > 0.0 { (marcada / duracion).clamp(0.0, 1.0) as f32 } else { 0.0 };
            let linea = Rect::from_center_size(barra.center(), vec2(barra.width(), 5.0));
            let acento = Color32::from_rgb(255, 122, 69);
            p.rect_filled(linea, 3.0, Color32::from_white_alpha(70));
            p.rect_filled(Rect::from_min_size(linea.min, vec2(linea.width() * parte, linea.height())), 3.0, acento);
            p.circle_filled(pos2(linea.left() + linea.width() * parte, linea.center().y), if resp.dragged() { 10.0 } else { 7.5 }, acento);
            p.text(pos2(zona.left() + 24.0, y), Align2::LEFT_CENTER, fmt_time(marcada), FontId::proportional(14.5), blanco);
            p.text(pos2(barra.right() + 16.0, y), Align2::LEFT_CENTER, fmt_time(duracion), FontId::proportional(14.5), blanco);
            // Si el video trae subtítulos, un botón para esconderlos o mostrarlos.
            if a.tiene_subtitulos() {
                let (se_ven, centro) = (a.con_subtitulos, pos2(zona.right() - 98.0, y));
                if boton(ui, centro, 22.0, if se_ven { "Ocultar los subtítulos" } else { "Mostrar los subtítulos" }, Color32::from_black_alpha(90), |p, c, r, col| {
                    // Un recuadro con dos renglones; tachado si están escondidos.
                    let col = if se_ven { col } else { col.gamma_multiply(0.55) };
                    let s = Stroke::new(2.0, col);
                    p.rect_stroke(Rect::from_center_size(c, vec2(r * 1.15, r * 0.82)), 3.0, s, egui::StrokeKind::Middle);
                    p.line_segment([c + vec2(-r * 0.34, -r * 0.08), c + vec2(r * 0.34, -r * 0.08)], s);
                    p.line_segment([c + vec2(-r * 0.2, r * 0.16), c + vec2(r * 0.2, r * 0.16)], s);
                    if !se_ven {
                        p.line_segment([c + vec2(-r * 0.6, r * 0.6), c + vec2(r * 0.6, -r * 0.6)], Stroke::new(2.2, Color32::WHITE));
                    }
                })
                .clicked()
                {
                    pedido = Some(Pedido::Subtitulos);
                }
            }
            let completa = a.completa;
            if boton(ui, pos2(zona.right() - 44.0, y), 22.0, if completa { "Salir de la pantalla completa" } else { "Pantalla completa" }, Color32::from_black_alpha(90), |p, c, r, col| {
                // Cuatro esquinas: hacia afuera para agrandar, hacia adentro para volver.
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
            if a.reproduciendo {
                // Para que se escondan solos cuando les toque.
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((a.controles_hasta - ahora).clamp(0.02, 0.5)));
            }
        }
        // A pantalla completa los avisos del sistema quedan tapados: el del volumen se repite aquí.
        if a.completa {
            if let Some((texto, cuando)) = aviso.filter(|(_, cuando)| ahora - cuando < 2.5) {
                let _ = cuando;
                let letras = p.layout_no_wrap(texto, FontId::proportional(15.0), Color32::WHITE);
                let caja = Rect::from_center_size(pos2(zona.center().x, zona.bottom() - 110.0), letras.size() + vec2(32.0, 18.0));
                p.rect_filled(caja, 18.0, Color32::from_black_alpha(200));
                p.galley(caja.center() - letras.size() / 2.0, letras, Color32::WHITE);
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
        // Con un teclado: espacio, flechas y Escape.
        ui.input(|i| {
            if i.key_pressed(egui::Key::Space) {
                pedido = Some(Pedido::Alternar);
            } else if i.key_pressed(egui::Key::ArrowLeft) {
                pedido = Some(Pedido::Saltar(posicion - 10.0));
            } else if i.key_pressed(egui::Key::ArrowRight) {
                pedido = Some(Pedido::Saltar(posicion + 10.0));
            } else if i.key_pressed(egui::Key::Escape) && a.completa {
                pedido = Some(Pedido::Completa);
            }
        });
        match pedido {
            Some(Pedido::Alternar) => {
                if a.reproduciendo {
                    a.pausar(musica);
                } else {
                    a.reproducir(ahora, musica);
                }
            }
            Some(Pedido::Saltar(momento)) => {
                a.saltar(momento, ahora, musica);
                a.controles_hasta = ahora + CONTROLES_A_LA_VISTA;
            }
            Some(Pedido::Completa) => a.completa = !a.completa,
            Some(Pedido::Subtitulos) => a.con_subtitulos = !a.con_subtitulos,
            Some(Pedido::Cerrar) => self.video.cerrar(&mut self.music),
            None => {}
        }
        if pedido.is_some() {
            ctx.request_repaint();
        }
        // (Si el video se cerró recién, ya no está a la vista.)
        self.video.a_la_vista = dibujado.filter(|_| self.video.abierto.is_some());
    }
}
