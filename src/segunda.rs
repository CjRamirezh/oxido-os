//! La segunda pantalla: la tablet como otro monitor de un computador.
//!
//! El computador agrega una pantalla más a su escritorio, la va capturando y manda la imagen
//! comprimida (H.264) por el cable USB, por el mismo puerto de diagnóstico que usa `adb`. La
//! tablet la decodifica con su chip de video y la muestra a pantalla completa; los toques sobre
//! la imagen viajan de vuelta y allá mueven el puntero. El programa del computador es
//! `scripts/segunda_pantalla.py`.
//!
//! Aquí está lo que no depende del equipo: el formato de lo que viaja (`trama`, `Receptor`), lo
//! que comparten los tres hilos que participan (`Enlace`), el hilo que decodifica y la pantalla
//! completa con sus toques. Mostrar la imagen lo hace quien dibuja el sistema, igual que con un
//! video: con el escalador y una capa de la pantalla si el equipo los tiene, o pintándola.
//!
//! **Lo que viaja.** El computador abre en el puerto el servicio `pantalla:<ancho>x<alto>`. De
//! ahí en adelante, en los dos sentidos, van mensajes de un byte de tipo, cuatro de largo (el
//! menor primero) y los datos:
//!
//! | sentido | tipo | datos |
//! |---|---|---|
//! | PC → tablet | `V` | una marca de ocho bytes (la hora del PC, en millonésimas) y una imagen H.264 con sus separadores |
//! | PC → tablet | `P` | nada, o cuatro bytes con el atraso que mide el PC, en milésimas: es la ocasión de la tablet para hablar |
//! | tablet → PC | `H` | el saludo, en texto: `version=1 pantalla=<ancho>x<alto>` (la pantalla de la tablet, como está puesta) |
//! | tablet → PC | `T` | un dedo: su número, la fase (0 toca, 1 se mueve, 2 se levanta) y dónde, en dos números de 16 bits (0 a 65535 a lo ancho y a lo alto de la imagen) |
//! | tablet → PC | `M` | la marca de la imagen que se acaba de mostrar |
//! | los dos | `F` | se acabó |

use crate::plataforma::registrar;
use crate::video::mp4::Codec;
use crate::video::{Cuadro, Datos, Decodificador, Recogida};
use crate::videoapp::ParaElDibujante;
use crate::{labeled, OsApp};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Order, Pos2, Rect, Sense, TextureId, TouchPhase};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// El nombre con que el dibujante de Óxido OS conoce la imagen del computador.
pub const TEXTURA: TextureId = TextureId::User(0x7365_6775_6e64_61);

/// El servicio del puerto de diagnóstico por el que llega la imagen.
pub const SERVICIO: &str = "pantalla:";

/// El mensaje más grande que se acepta: una imagen comprimida no pasa de esto.
pub const MAX_MENSAJE: usize = 4 * 1024 * 1024;
/// La imagen más grande que se acepta, por lado.
const MAX_LADO: usize = 4096;
/// Cuántas imágenes comprimidas pueden estar esperando al decodificador antes de frenar al PC.
const MAX_EN_COLA: usize = 6;

pub const T_VIDEO: u8 = b'V';
pub const T_PASO: u8 = b'P';
pub const T_FIN: u8 = b'F';
pub const T_SALUDO: u8 = b'H';
pub const T_DEDO: u8 = b'T';
pub const T_MOSTRADA: u8 = b'M';

/// Arma un mensaje: tipo, largo y datos.
pub fn trama(tipo: u8, datos: &[u8]) -> Vec<u8> {
    let mut t = Vec::with_capacity(5 + datos.len());
    t.push(tipo);
    t.extend_from_slice(&(datos.len() as u32).to_le_bytes());
    t.extend_from_slice(datos);
    t
}

/// Las medidas que pide el nombre del servicio (`pantalla:1280x800`), si son razonables.
pub fn medidas_del_servicio(nombre: &str) -> Option<(usize, usize)> {
    let (ancho, alto) = nombre.strip_prefix(SERVICIO)?.trim().split_once('x')?;
    let (ancho, alto) = (ancho.parse::<usize>().ok()?, alto.parse::<usize>().ok()?);
    (ancho >= 64 && alto >= 64 && ancho <= MAX_LADO && alto <= MAX_LADO).then_some((ancho, alto))
}

/// Una imagen comprimida que espera al decodificador.
struct Entrada {
    marca: i64,
    datos: Vec<u8>,
}

/// Las cuentas de una transmisión, para saber cómo va sin mirarla.
#[derive(Default)]
pub struct Cuenta {
    pub recibidas: AtomicU64,
    pub bytes: AtomicU64,
    pub decodificadas: AtomicU64,
    pub mostradas: AtomicU64,
    /// El atraso que mide el PC entre capturar una imagen y saber que se mostró, en milésimas.
    pub atraso_ms: AtomicU64,
    /// Cuánto se ha esperado en total al decodificador (millonésimas), y cuántas veces la
    /// imagen de lo recién entregado no salió en el tiempo que se le da.
    pub espera_us: AtomicU64,
    pub sin_salir: AtomicU64,
}

/// Lo que comparten el hilo del puerto (que recibe), el hilo que decodifica y el sistema (que
/// muestra y manda los toques). Vive lo que dura una transmisión.
pub struct Enlace {
    /// Las medidas de la imagen que anunció el computador.
    pub ancho: usize,
    pub alto: usize,
    cola: Mutex<VecDeque<Entrada>>,
    /// Entró algo a la cola, o se acabó.
    llego: Condvar,
    /// Salió algo de la cola: hay lugar.
    salio: Condvar,
    /// Lo que hay que decirle al computador.
    saliente: Mutex<VecDeque<Vec<u8>>>,
    /// La última imagen decodificada.
    cuadro: Mutex<Option<Arc<Cuadro>>>,
    terminado: AtomicBool,
    motivo: Mutex<Option<String>>,
    pub cuenta: Cuenta,
}

fn con<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Enlace {
    pub fn nuevo(ancho: usize, alto: usize) -> Arc<Enlace> {
        Arc::new(Enlace {
            ancho,
            alto,
            cola: Mutex::new(VecDeque::new()),
            llego: Condvar::new(),
            salio: Condvar::new(),
            saliente: Mutex::new(VecDeque::new()),
            cuadro: Mutex::new(None),
            terminado: AtomicBool::new(false),
            motivo: Mutex::new(None),
            cuenta: Cuenta::default(),
        })
    }

    pub fn terminado(&self) -> bool {
        self.terminado.load(Ordering::SeqCst)
    }

    /// Da por terminada la transmisión. El primer motivo que se da es el que queda.
    pub fn terminar(&self, motivo: &str) {
        if !self.terminado.swap(true, Ordering::SeqCst) {
            *con(&self.motivo) = Some(motivo.to_string());
        }
        self.llego.notify_all();
        self.salio.notify_all();
        despertar();
    }

    pub fn motivo(&self) -> String {
        con(&self.motivo).clone().unwrap_or_default()
    }

    /// Una imagen comprimida que llegó del computador. Si el decodificador va atrasado, espera
    /// a que haya lugar (así el computador también espera). `false` = la transmisión terminó.
    pub fn entregar(&self, marca: i64, datos: Vec<u8>) -> bool {
        let mut cola = con(&self.cola);
        let limite = std::time::Instant::now() + Duration::from_secs(3);
        while cola.len() >= MAX_EN_COLA && !self.terminado() {
            let falta = limite.saturating_duration_since(std::time::Instant::now());
            if falta.is_zero() {
                drop(cola);
                self.terminar("el decodificador dejó de recibir");
                return false;
            }
            cola = self.salio.wait_timeout(cola, falta).unwrap_or_else(|e| e.into_inner()).0;
        }
        if self.terminado() {
            return false;
        }
        self.cuenta.recibidas.fetch_add(1, Ordering::Relaxed);
        self.cuenta.bytes.fetch_add(datos.len() as u64, Ordering::Relaxed);
        cola.push_back(Entrada { marca, datos });
        self.llego.notify_one();
        true
    }

    /// La próxima imagen comprimida, esperándola. `None` = la transmisión terminó.
    fn esperar_entrada(&self) -> Option<Entrada> {
        let mut cola = con(&self.cola);
        loop {
            if self.terminado() {
                return None;
            }
            if let Some(e) = cola.pop_front() {
                self.salio.notify_one();
                return Some(e);
            }
            cola = self.llego.wait_timeout(cola, Duration::from_millis(500)).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// Deja un mensaje para el computador. Sale cuando el computador dé la ocasión.
    pub fn decir(&self, tipo: u8, datos: &[u8]) {
        let mut s = con(&self.saliente);
        // Si el computador dejó de escuchar, no se junta sin fin.
        if s.len() < 4096 {
            s.push_back(trama(tipo, datos));
        }
    }

    /// Lo que hay para mandarle al computador, junto, sin pasar de `max` bytes.
    pub fn por_decir(&self, max: usize) -> Option<Vec<u8>> {
        let mut s = con(&self.saliente);
        let mut junto = s.pop_front()?;
        while s.front().is_some_and(|m| junto.len() + m.len() <= max) {
            junto.extend_from_slice(&s.pop_front().unwrap());
        }
        Some(junto)
    }

    /// La última imagen decodificada.
    pub fn cuadro(&self) -> Option<Arc<Cuadro>> {
        con(&self.cuadro).clone()
    }

    /// Publica una imagen recién decodificada y devuelve la anterior, si ya nadie la usa
    /// (para decodificar la siguiente en su misma memoria).
    fn publicar(&self, cuadro: Cuadro) -> Option<Cuadro> {
        let anterior = con(&self.cuadro).replace(Arc::new(cuadro));
        self.cuenta.decodificadas.fetch_add(1, Ordering::Relaxed);
        despertar();
        anterior.and_then(|a| Arc::try_unwrap(a).ok())
    }
}

// ---------- Del puerto al sistema ----------

/// Con qué se despierta al bucle del sistema cuando hay una imagen nueva (en la tablet, un
/// aviso sobre el que ese bucle espera).
static DESPERTADOR: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);
/// La transmisión que el puerto acaba de aceptar y que el sistema todavía no toma.
static OFRECIDO: Mutex<Option<Arc<Enlace>>> = Mutex::new(None);

pub fn fijar_despertador(f: Box<dyn Fn() + Send>) {
    *con(&DESPERTADOR) = Some(f);
}

fn despertar() {
    if let Some(f) = con(&DESPERTADOR).as_ref() {
        f();
    }
}

/// El hilo del puerto deja aquí la transmisión que le piden abrir, y le avisa al sistema.
pub fn ofrecer(enlace: Arc<Enlace>) {
    *con(&OFRECIDO) = Some(enlace);
}

/// El sistema toma la transmisión ofrecida.
pub fn tomar_ofrecido() -> Option<Arc<Enlace>> {
    con(&OFRECIDO).take()
}

/// Quien recibe por el puerto lo que manda el computador: junta los bytes en mensajes y los
/// reparte. Cuando se suelta (el computador cerró, o se desenchufó), la transmisión termina.
pub struct Receptor {
    enlace: Arc<Enlace>,
    a_medias: Vec<u8>,
}

impl Receptor {
    pub fn nuevo(enlace: Arc<Enlace>) -> Receptor {
        Receptor { enlace, a_medias: Vec::new() }
    }

    /// Llegaron bytes del computador. `false` = hay que cerrar el canal.
    pub fn recibir(&mut self, datos: &[u8]) -> bool {
        if self.enlace.terminado() {
            return false;
        }
        self.a_medias.extend_from_slice(datos);
        let mut pos = 0;
        while self.a_medias.len() - pos >= 5 {
            let largo = u32::from_le_bytes(self.a_medias[pos + 1..pos + 5].try_into().unwrap()) as usize;
            if largo > MAX_MENSAJE {
                self.enlace.terminar("el computador mandó un mensaje mal formado");
                return false;
            }
            if self.a_medias.len() - pos < 5 + largo {
                break;
            }
            let (tipo, cuerpo) = (self.a_medias[pos], &self.a_medias[pos + 5..pos + 5 + largo]);
            match tipo {
                T_VIDEO if cuerpo.len() > 8 => {
                    let marca = i64::from_le_bytes(cuerpo[..8].try_into().unwrap());
                    if !self.enlace.entregar(marca, cuerpo[8..].to_vec()) {
                        return false;
                    }
                }
                T_PASO => {
                    if let Ok(ms) = <[u8; 4]>::try_from(cuerpo) {
                        self.enlace.cuenta.atraso_ms.store(u32::from_le_bytes(ms) as u64, Ordering::Relaxed);
                    }
                }
                T_FIN => {
                    self.enlace.terminar("el computador dejó de transmitir");
                    return false;
                }
                _ => {}
            }
            pos += 5 + largo;
        }
        self.a_medias.drain(..pos);
        true
    }

    /// Lo que hay para mandarle al computador (a lo más `max` bytes).
    pub fn por_enviar(&mut self, max: usize) -> Option<Vec<u8>> {
        self.enlace.por_decir(max)
    }
}

impl Drop for Receptor {
    fn drop(&mut self) {
        self.enlace.terminar("el computador dejó de transmitir");
    }
}

// ---------- El hilo que decodifica ----------

/// Quien sabe armar el decodificador (en la tablet, el chip de video; las pruebas ponen otro).
pub type Fabrica = Arc<dyn Fn(&Datos) -> Result<Box<dyn Decodificador>, String> + Send + Sync>;

/// Decodifica lo que va llegando hasta que la transmisión termina. Cada imagen que sale
/// reemplaza a la anterior: lo que importa es la última.
fn decodificar(enlace: Arc<Enlace>, fabrica: Fabrica) {
    let pista = Datos { ancho: enlace.ancho, alto: enlace.alto, giro: 0, duracion: 0.0, con_sonido: false, codec: Codec::H264, cuadros_por_segundo: 60.0 };
    let mut decodificador = match fabrica(&pista) {
        Ok(d) => d,
        Err(e) => {
            enlace.terminar(&format!("no se pudo abrir el decodificador de video: {e}"));
            return;
        }
    };
    let mut cuadro = Cuadro::default();
    // Recoge las imágenes que estén listas, esperando la primera a lo más `espera`.
    let recoger = |decodificador: &mut Box<dyn Decodificador>, cuadro: &mut Cuadro, mut espera: Duration| -> Result<bool, String> {
        let partida = std::time::Instant::now();
        let mut salio = false;
        loop {
            match decodificador.recoger(cuadro, espera)? {
                Recogida::Imagen(marca) => {
                    cuadro.pts = marca.unwrap_or(0);
                    if let Some(libre) = enlace.publicar(std::mem::take(cuadro)) {
                        *cuadro = libre;
                    }
                    if !salio {
                        enlace.cuenta.espera_us.fetch_add(partida.elapsed().as_micros() as u64, Ordering::Relaxed);
                    }
                    salio = true;
                    espera = Duration::ZERO;
                }
                Recogida::Nada => {
                    if !salio {
                        enlace.cuenta.espera_us.fetch_add(partida.elapsed().as_micros() as u64, Ordering::Relaxed);
                        enlace.cuenta.sin_salir.fetch_add(1, Ordering::Relaxed);
                    }
                    return Ok(true);
                }
                Recogida::Fin => return Ok(false),
            }
        }
    };
    while let Some(entrada) = enlace.esperar_entrada() {
        let resultado = (|| -> Result<bool, String> {
            let mut intentos = 0;
            while !decodificador.entregar(&entrada.datos, entrada.marca)? {
                // No tiene dónde ponerla: se recogen imágenes hasta que tenga.
                intentos += 1;
                if intentos > 100 || !recoger(&mut decodificador, &mut cuadro, Duration::from_millis(20))? {
                    return Err("el decodificador no recibe más imágenes".into());
                }
            }
            // La imagen de lo recién entregado sale en unas milésimas: se la espera aquí, para
            // no mostrarla recién cuando llegue la siguiente.
            recoger(&mut decodificador, &mut cuadro, Duration::from_millis(40))
        })();
        match resultado {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                enlace.terminar(&format!("falló el decodificador de video: {e}"));
                break;
            }
        }
    }
    enlace.terminar("la transmisión terminó");
}

// ---------- En el sistema ----------

/// La segunda pantalla, vista desde el sistema.
#[derive(Default)]
pub struct SegundaPantalla {
    enlace: Option<Arc<Enlace>>,
    /// Con qué se decodifica. Sin nada puesto, con el decodificador del equipo.
    pub fabrica: Option<Fabrica>,
    /// Dónde quedó dibujada la imagen en este fotograma, en puntos.
    pub a_la_vista: Option<Rect>,
    /// La imagen que hay que pasarle al dibujante tras este fotograma, y cuál fue la última.
    para_el_dibujante: Option<Arc<Cuadro>>,
    puesta: u64,
    quitar: bool,
    /// Hasta cuándo se muestra el letrero con el botón de salir.
    letrero_hasta: f64,
    /// Los dedos que están sobre la imagen: el nombre que les da el panel, el número con que
    /// viajan y lo último que se mandó de ellos.
    dedos: Vec<(u64, u8, (u16, u16))>,
    /// Dedos que siguen apoyados pero ya no cuentan (los del gesto de tres dedos).
    ignorados: Vec<u64>,
    /// La marca de la última imagen que se avisó como mostrada.
    avisada: i64,
}

impl SegundaPantalla {
    pub fn activa(&self) -> bool {
        self.enlace.is_some()
    }

    /// Las medidas de la imagen del computador, si hay una transmisión.
    pub fn medidas(&self) -> Option<(usize, usize)> {
        self.enlace.as_ref().map(|e| (e.ancho, e.alto))
    }

    /// Empieza a mostrar lo que mande el computador. `pantalla` son las medidas de la pantalla
    /// de la tablet tal como está puesta: se le cuentan al computador.
    pub fn empezar(&mut self, enlace: Arc<Enlace>, pantalla: (usize, usize), ahora: f64) -> Result<(), String> {
        self.salir("empieza otra transmisión");
        let fabrica: Fabrica = match &self.fabrica {
            Some(f) => f.clone(),
            None => {
                if !crate::video::hay_decodificador() {
                    return Err("este equipo no tiene con qué decodificar video".into());
                }
                Arc::new(crate::video::decodificador_al_instante)
            }
        };
        enlace.decir(T_SALUDO, format!("version=1 pantalla={}x{}", pantalla.0, pantalla.1).as_bytes());
        let para_el_hilo = enlace.clone();
        std::thread::Builder::new().name("segunda-pantalla".into()).spawn(move || decodificar(para_el_hilo, fabrica)).map_err(|e| format!("no se pudo lanzar el hilo que decodifica: {e}"))?;
        registrar(&format!("segunda pantalla: un computador empieza a transmitir ({}×{})", enlace.ancho, enlace.alto));
        self.enlace = Some(enlace);
        self.letrero_hasta = ahora + 5.0;
        self.dedos.clear();
        self.ignorados.clear();
        self.puesta = 0;
        self.avisada = i64::MIN;
        Ok(())
    }

    /// Deja de mostrar la pantalla del computador y se lo avisa.
    pub fn salir(&mut self, motivo: &str) {
        if let Some(e) = self.enlace.take() {
            e.decir(T_FIN, &[]);
            e.terminar(motivo);
            registrar(&format!("segunda pantalla: terminó ({}) · {}", e.motivo(), cuentas(&e)));
            self.quitar = true;
            self.a_la_vista = None;
            self.para_el_dibujante = None;
            self.dedos.clear();
            self.ignorados.clear();
        }
    }

    /// La imagen que está a la vista y dónde, para quien la muestra en una capa del equipo.
    pub fn fuente(&self) -> Option<(Rect, Arc<Cuadro>)> {
        self.a_la_vista.zip(self.enlace.as_ref().and_then(|e| e.cuadro()))
    }

    /// Lo que el dibujante de Óxido OS tiene que hacer con la imagen tras este fotograma.
    pub fn para_el_dibujante(&mut self) -> ParaElDibujante {
        if std::mem::take(&mut self.quitar) && self.enlace.is_none() {
            return ParaElDibujante::Quitar;
        }
        match self.para_el_dibujante.take() {
            Some(c) => ParaElDibujante::Poner(c),
            None => ParaElDibujante::Nada,
        }
    }

    /// Quien muestra la imagen avisa que esa ya está en la pantalla: se le cuenta al computador,
    /// que así mide el atraso.
    pub fn se_mostro(&mut self, marca: i64) {
        if let Some(e) = self.enlace.as_ref().filter(|_| marca != self.avisada) {
            self.avisada = marca;
            e.cuenta.mostradas.fetch_add(1, Ordering::Relaxed);
            e.decir(T_MOSTRADA, &marca.to_le_bytes());
        }
    }

    /// Cómo va, en una línea (para el puerto de diagnóstico).
    pub fn en_una_linea(&self) -> Option<String> {
        self.enlace.as_ref().map(|e| format!("{}×{} · {}", e.ancho, e.alto, cuentas(e)))
    }

    /// Un dedo sobre la pantalla. `donde` es el rectángulo de la imagen.
    fn dedo(&mut self, id: u64, fase: TouchPhase, pos: Pos2, donde: Rect, ahora: f64) {
        let Some(enlace) = self.enlace.clone() else { return };
        let lugar = |pos: Pos2| -> (u16, u16) {
            let x = ((pos.x - donde.left()) / donde.width().max(1.0)).clamp(0.0, 1.0);
            let y = ((pos.y - donde.top()) / donde.height().max(1.0)).clamp(0.0, 1.0);
            ((x * 65535.0).round() as u16, (y * 65535.0).round() as u16)
        };
        let decir = |numero: u8, fase: u8, (x, y): (u16, u16)| {
            let (x, y) = (x.to_le_bytes(), y.to_le_bytes());
            enlace.decir(T_DEDO, &[numero, fase, x[0], x[1], y[0], y[1]]);
        };
        match fase {
            TouchPhase::Start => {
                if self.ignorados.contains(&id) || self.dedos.iter().any(|d| d.0 == id) {
                    return;
                }
                // Con el letrero a la vista, los toques son para él (o para quitarlo).
                if ahora < self.letrero_hasta {
                    self.ignorados.push(id);
                    if !letrero(donde).contains(pos) {
                        self.letrero_hasta = 0.0;
                    }
                    return;
                }
                if self.dedos.len() >= 2 {
                    // Tres dedos: no es para el computador. Se levantan allá los otros dos y
                    // aparece el letrero con el botón de salir.
                    for (otro, numero, ultimo) in std::mem::take(&mut self.dedos) {
                        decir(numero, 2, ultimo);
                        self.ignorados.push(otro);
                    }
                    self.ignorados.push(id);
                    self.letrero_hasta = ahora + 6.0;
                    return;
                }
                let numero = (0..=u8::MAX).find(|n| !self.dedos.iter().any(|d| d.1 == *n)).unwrap_or(0);
                let p = lugar(pos);
                self.dedos.push((id, numero, p));
                decir(numero, 0, p);
            }
            TouchPhase::Move => {
                if let Some(d) = self.dedos.iter_mut().find(|d| d.0 == id) {
                    let p = lugar(pos);
                    if p != d.2 {
                        d.2 = p;
                        decir(d.1, 1, p);
                    }
                }
            }
            TouchPhase::End | TouchPhase::Cancel => {
                self.ignorados.retain(|i| *i != id);
                if let Some(i) = self.dedos.iter().position(|d| d.0 == id) {
                    let (_, numero, _) = self.dedos.remove(i);
                    decir(numero, 2, lugar(pos));
                }
            }
        }
    }
}

fn cuentas(e: &Enlace) -> String {
    let c = &e.cuenta;
    let n = |a: &AtomicU64| a.load(Ordering::Relaxed);
    let atraso = match n(&c.atraso_ms) {
        0 => String::new(),
        ms => format!(" · atraso {ms} ms"),
    };
    let espera = n(&c.espera_us) as f64 / 1000.0 / n(&c.recibidas).max(1) as f64;
    format!(
        "{} imágenes recibidas ({:.1} MB), {} decodificadas, {} mostradas · el decodificador tarda {espera:.1} ms por imagen ({} veces no la entregó a tiempo){atraso}",
        n(&c.recibidas),
        n(&c.bytes) as f64 / 1e6,
        n(&c.decodificadas),
        n(&c.mostradas),
        n(&c.sin_salir)
    )
}

/// Dónde va el letrero con el botón de salir: arriba, al centro de la imagen.
fn letrero(donde: Rect) -> Rect {
    let ancho = 520.0f32.min(donde.width() - 16.0);
    Rect::from_min_size(pos2(donde.center().x - ancho / 2.0, donde.top() + 14.0), vec2(ancho, 56.0))
}

impl OsApp {
    /// Lo de la segunda pantalla en cada fotograma: mostrarla si hay una transmisión, y
    /// cerrarla si terminó o si el equipo se bloqueó.
    pub(crate) fn segunda_al_dia(&mut self, ctx: &egui::Context, todo: Rect, ahora: f64) {
        self.segunda.a_la_vista = None;
        let Some(enlace) = self.segunda.enlace.clone() else { return };
        if enlace.terminado() {
            let motivo = enlace.motivo();
            self.segunda.salir(&motivo);
            self.avisar_a(format!("Segunda pantalla: {motivo}"), ahora);
            return;
        }
        if !self.en_el_escritorio() {
            self.segunda.salir("la tablet se bloqueó");
            return;
        }
        let mut salir = false;
        egui::Area::new(Id::unique("segunda_pantalla")).order(Order::Foreground).fixed_pos(todo.min).show(ctx, |ui| {
            // Toda la pantalla es del computador: lo que hay debajo no recibe los toques.
            labeled(ui, todo, Id::unique("segunda_fondo"), Sense::click_and_drag(), "Segunda pantalla");
            let p = ui.painter().clone();
            p.rect_filled(todo, 0.0, Color32::BLACK);
            // La imagen, entera y sin deformarla, lo más grande que quepa.
            let (ancho, alto) = (enlace.ancho as f32, enlace.alto as f32);
            let escala = (todo.width() / ancho).min(todo.height() / alto);
            let donde = Rect::from_center_size(todo.center(), vec2(ancho * escala, alto * escala));
            match enlace.cuadro() {
                Some(cuadro) => {
                    p.image(TEXTURA, donde, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    self.segunda.a_la_vista = Some(donde);
                    if cuadro.serie != self.segunda.puesta {
                        self.segunda.puesta = cuadro.serie;
                        self.segunda.para_el_dibujante = Some(cuadro);
                    }
                }
                None => {
                    p.text(todo.center(), Align2::CENTER_CENTER, "Esperando la imagen del computador…", FontId::proportional(20.0), Color32::from_gray(170));
                }
            }
            // Los toques: van al computador, salvo los del letrero.
            let toques: Vec<(u64, TouchPhase, Pos2)> = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Touch { id, phase, pos, .. } = e { Some((id.0, *phase, *pos)) } else { None }).collect());
            for (id, fase, pos) in toques {
                self.segunda.dedo(id, fase, pos, donde, ahora);
            }
            if ahora < self.segunda.letrero_hasta {
                let r = letrero(donde);
                p.rect_filled(r, 28.0, Color32::from_rgba_unmultiplied(20, 22, 30, 235));
                p.text(pos2(r.left() + 22.0, r.center().y - 9.0), Align2::LEFT_CENTER, "Segunda pantalla", FontId::proportional(16.0), Color32::WHITE);
                p.text(pos2(r.left() + 22.0, r.center().y + 10.0), Align2::LEFT_CENTER, "Para volver aquí, toca con tres dedos", FontId::proportional(12.5), Color32::from_gray(190));
                let boton = Rect::from_min_size(pos2(r.right() - 112.0, r.top() + 10.0), vec2(100.0, 36.0));
                let toque = labeled(ui, boton, Id::unique("segunda_salir"), Sense::click(), "Salir de la segunda pantalla");
                p.rect_filled(boton, 18.0, if toque.is_pointer_button_down_on() { Color32::from_rgb(200, 60, 60) } else { Color32::from_rgb(230, 80, 80) });
                p.text(boton.center(), Align2::CENTER_CENTER, "Salir", FontId::proportional(15.0), Color32::WHITE);
                salir = toque.clicked();
                ctx.request_repaint_after(Duration::from_secs_f64((self.segunda.letrero_hasta - ahora).max(0.05)));
            }
        });
        if salir {
            self.segunda.salir("se cerró en la tablet");
        }
    }
}
