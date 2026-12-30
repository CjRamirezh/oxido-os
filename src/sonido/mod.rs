//! El sonido de Óxido OS cuando corre directo sobre el kernel, sin Android.
//!
//! Android pone entre una app y el parlante varios programas (un servicio de sonido, la capa
//! del fabricante, sus archivos de rutas). Aquí no hay nada de eso: el sistema le habla al
//! kernel directamente (`alsa.rs`) y hace él las tres cosas que hacen falta:
//!
//! 1. **Armar el camino.** Dentro del equipo el sonido puede ir a muchos lados (parlantes,
//!    audífonos, una llamada). Se elige fijando controles del mezclador. Cuáles y con qué
//!    valor es propio de cada equipo y va en su perfil (`equipos/<id>.json`, sección `sonido`).
//! 2. **Decodificar.** De un archivo (WAV, MP3, FLAC, Ogg…) a muestras, con Symphonia. Si
//!    la canción viene a una frecuencia que la salida no acepta, se convierte (`remuestreo.rs`).
//! 3. **Escribir las muestras** a la salida, al ritmo en que suenan.
//!
//! Un hilo aparte hace lo segundo y lo tercero, para que la música no dependa de lo que esté
//! haciendo la pantalla. Recibe órdenes (sonar, pausar, saltar) por una cola.
//!
//! Con un audífono Bluetooth no hay camino que armar: las muestras van a un tubo del que las saca
//! el hilo de `bluetooth/`, que las comprime y las manda por radio.
//!
//! El firmware que algunos chips de sonido necesitan lo entrega `directo/firmware.rs`.

pub mod alsa;
pub mod remuestreo;

use crate::bluetooth::Tubo;
use crate::perfil::Sonido;
use crate::plataforma::registrar;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// Fija una lista de controles del mezclador. Devuelve los que no se pudieron fijar, con su motivo.
pub fn aplicar(mezclador: &alsa::Mezclador, ajustes: &[(String, String)]) -> Vec<String> {
    ajustes.iter().filter_map(|(nombre, valor)| mezclador.fijar(nombre, valor).err().map(|e| e.to_string())).collect()
}

pub use crate::plataforma::Destino;

impl Destino {
    /// Los controles que arman su camino, según el perfil del equipo.
    pub fn ruta(self, config: &Sonido) -> &[(String, String)] {
        match self {
            Destino::Parlante => &config.parlante,
            Destino::Audifonos => &config.audifonos,
            // No pasa por la tarjeta de sonido: el parlante y los audífonos quedan en silencio.
            Destino::Bluetooth => &[],
        }
    }
}

/// Qué camino está armado en el mezclador y cuál se quiere. Hay uno solo para todo el sistema,
/// porque el mezclador es uno solo.
struct Camino {
    /// `None` = en este arranque todavía no se arma ninguno.
    armado: Option<Destino>,
    pedido: Destino,
}

static CAMINO: Mutex<Camino> = Mutex::new(Camino { armado: None, pedido: Destino::Parlante });

fn camino() -> std::sync::MutexGuard<'static, Camino> {
    CAMINO.lock().unwrap_or_else(|e| e.into_inner())
}

/// ¿Ya se armó el camino del sonido en este arranque?
pub fn camino_armado() -> bool {
    camino().armado.is_some()
}

/// Por dónde debe salir el sonido de aquí en adelante.
pub fn destino() -> Destino {
    camino().pedido
}

/// Anota por dónde debe salir el sonido. No toca el mezclador: eso lo hace `preparar`, cuando
/// nadie esté escribiendo a la salida.
pub fn elegir_destino(destino: Destino) {
    camino().pedido = destino;
}

/// Los controles que hay que fijar, en orden, para que el sonido salga por `hacia`.
///
/// Los ajustes iniciales van una vez por arranque: ponerlos de nuevo desharía lo que se haya
/// armado después (el micrófono, por ejemplo). Para cambiar de camino, primero se deshace el
/// anterior (cada control que tocó vuelve a su valor inicial) y después se arma el nuevo: así
/// el parlante se calla cuando el sonido pasa a los audífonos.
pub fn pasos(config: &Sonido, desde: Option<Destino>, hacia: Destino) -> Vec<(String, String)> {
    let mut pasos = Vec::new();
    match desde {
        None => pasos.extend(config.inicial.iter().cloned()),
        Some(d) if d != hacia => {
            let anterior = d.ruta(config);
            pasos.extend(config.inicial.iter().filter(|(nombre, _)| anterior.iter().any(|(n, _)| n == nombre)).cloned());
        }
        Some(_) => {}
    }
    pasos.extend(hacia.ruta(config).iter().cloned());
    pasos
}

/// Deja el mezclador listo para sonar por el destino elegido. Con `de_nuevo` parte de cero, con
/// los ajustes iniciales. Devuelve lo que no se pudo fijar.
pub fn preparar(config: &Sonido, de_nuevo: bool) -> std::io::Result<Vec<String>> {
    let mut camino = camino();
    let mezclador = alsa::Mezclador::abrir(config.tarjeta)?;
    let desde = camino.armado.filter(|_| !de_nuevo);
    let fallas = aplicar(&mezclador, &pasos(config, desde, camino.pedido));
    camino.armado = Some(camino.pedido);
    Ok(fallas)
}

/// Una canción abierta, lista para ir entregando muestras.
pub struct Fuente {
    formato: Box<dyn FormatReader>,
    decodificador: Box<dyn Decoder>,
    pista: u32,
    pub frecuencia: u32,
    muestras: Option<SampleBuffer<i16>>,
}

/// Abre un archivo de sonido y reconoce su formato.
pub fn abrir_fuente(ruta: &Path) -> Result<Fuente, String> {
    let archivo = std::fs::File::open(ruta).map_err(|e| e.to_string())?;
    let flujo = MediaSourceStream::new(Box::new(archivo), Default::default());
    let mut pista = Hint::new();
    if let Some(ext) = ruta.extension().and_then(|e| e.to_str()) {
        pista.with_extension(ext);
    }
    let reconocido = symphonia::default::get_probe().format(&pista, flujo, &FormatOptions::default(), &MetadataOptions::default()).map_err(|e| format!("no se reconoce el formato ({e})"))?;
    let formato = reconocido.format;
    let elegida = formato.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("el archivo no trae sonido")?;
    let frecuencia = elegida.codec_params.sample_rate.ok_or("el archivo no dice su frecuencia")?;
    let decodificador = symphonia::default::get_codecs().make(&elegida.codec_params, &DecoderOptions::default()).map_err(|e| format!("no hay cómo decodificarlo ({e})"))?;
    let pista = elegida.id;
    Ok(Fuente { formato, decodificador, pista, frecuencia, muestras: None })
}

impl Fuente {
    /// Decodifica el tramo siguiente y lo deja en `salida` como muestras de 16 bits, izquierda
    /// y derecha intercaladas. `Ok(false)` = se acabó la canción.
    pub fn siguiente(&mut self, salida: &mut Vec<i16>) -> Result<bool, String> {
        salida.clear();
        loop {
            let paquete = match self.formato.next_packet() {
                Ok(p) => p,
                // Así avisa Symphonia que se acabó el archivo.
                Err(symphonia::core::errors::Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
                Err(symphonia::core::errors::Error::ResetRequired) => return Ok(false),
                Err(e) => return Err(e.to_string()),
            };
            if paquete.track_id() != self.pista {
                continue;
            }
            let decodificado = match self.decodificador.decode(&paquete) {
                Ok(d) => d,
                // Un tramo dañado se salta; la canción sigue.
                Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
                Err(e) => return Err(e.to_string()),
            };
            let forma = *decodificado.spec();
            let canales = forma.channels.count().max(1);
            let muestras = self.muestras.get_or_insert_with(|| SampleBuffer::<i16>::new(decodificado.capacity() as u64, forma));
            if muestras.capacity() < decodificado.capacity() * canales {
                *muestras = SampleBuffer::<i16>::new(decodificado.capacity() as u64, forma);
            }
            muestras.copy_interleaved_ref(decodificado);
            let datos = muestras.samples();
            if datos.is_empty() {
                continue;
            }
            // Siempre salen dos canales: uno solo se repite, y de más de dos van los dos primeros.
            match canales {
                1 => salida.extend(datos.iter().flat_map(|m| [*m, *m])),
                2 => salida.extend_from_slice(datos),
                n => salida.extend(datos.chunks_exact(n).flat_map(|c| [c[0], c[1]])),
            }
            return Ok(true);
        }
    }

    /// Salta a un momento de la canción. Devuelve dónde quedó de verdad, en segundos.
    pub fn saltar(&mut self, segundos: f64) -> Option<f64> {
        let a = self.formato.seek(SeekMode::Coarse, SeekTo::Time { time: Time::from(segundos.max(0.0)), track_id: Some(self.pista) }).ok()?;
        self.decodificador.reset();
        let base = self.formato.tracks().iter().find(|t| t.id == self.pista)?.codec_params.time_base?;
        let t = base.calc_time(a.actual_ts);
        Some(t.seconds as f64 + t.frac)
    }
}

/// Baja el volumen de unas muestras. `volumen` va de 0 a 1 y se aplica al cuadrado: así el
/// control se siente parejo al oído.
pub fn con_volumen(muestras: &mut [i16], volumen: f32) {
    let ganancia = (volumen.clamp(0.0, 1.0) * volumen.clamp(0.0, 1.0) * 32768.0) as i32;
    if ganancia >= 32768 {
        return;
    }
    for m in muestras.iter_mut() {
        *m = ((*m as i32 * ganancia) >> 15) as i16;
    }
}

enum Orden {
    Sonar(Box<Fuente>, f32),
    Pausar,
    Seguir,
    Saltar(f64),
    Volumen(f32),
    /// Cambió por dónde debe salir el sonido (se enchufaron los audífonos, o se sacaron).
    Destino,
    Limpiar,
}

#[derive(Default)]
struct Estado {
    /// Milésimas de segundo de la canción que ya salieron.
    posicion_ms: AtomicU64,
    /// Lo mismo, con la hora en que se midió, mientras el sonido corre (ver `Estado::anotar`).
    /// Cero = no está corriendo.
    medida: AtomicU64,
    /// No hay nada sonando ni por sonar.
    vacia: AtomicBool,
    /// El audífono Bluetooth se fue o dejó de recibir: la canción espera donde iba.
    perdida: AtomicBool,
    falla: Mutex<Option<String>>,
}

/// Las milésimas de segundo que lleva andando el programa (un reloj que nunca retrocede).
fn hora_ms() -> u64 {
    static PARTIDA: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    PARTIDA.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

impl Estado {
    /// Anota por dónde va el sonido y a qué hora se midió, las dos cosas en un solo número (32
    /// bits cada una, más uno que dice «corre»): así quien lo lee nunca ve una posición nueva
    /// con la hora de la anterior.
    fn anotar(&self, posicion_ms: u64, corre: bool) {
        self.posicion_ms.store(posicion_ms, Ordering::Relaxed);
        let medida = if corre { (1 << 63) | ((posicion_ms & 0x7FFF_FFFF) << 32) | (hora_ms() & 0xFFFF_FFFF) } else { 0 };
        self.medida.store(medida, Ordering::Relaxed);
    }

    /// Por dónde va el sonido ahora mismo, en segundos. La salida recibe el sonido de a tramos,
    /// y la posición se mide al entregar cada uno; entre una medida y la siguiente, el sonido
    /// siguió corriendo, y se cuenta con el reloj. (Con tope: si la salida se atascó, no corre.)
    fn posicion_fina(&self) -> f64 {
        let medida = self.medida.load(Ordering::Relaxed);
        if medida == 0 {
            return self.posicion_ms.load(Ordering::Relaxed) as f64 / 1000.0;
        }
        let (posicion, hora) = ((medida >> 32) & 0x7FFF_FFFF, medida & 0xFFFF_FFFF);
        let pasaron = (hora_ms() & 0xFFFF_FFFF).wrapping_sub(hora) & 0xFFFF_FFFF;
        (posicion + pasaron.min(150)) as f64 / 1000.0
    }
}

/// El hilo de sonido, visto desde la app que pone la música.
pub struct Motor {
    ordenes: Sender<Orden>,
    estado: Arc<Estado>,
}

impl Motor {
    /// Arma el camino al destino elegido y echa a andar el hilo de sonido. Sin configuración de la
    /// tarjeta de sonido, solo sirve para un audífono Bluetooth.
    pub fn abrir(config: Option<&Sonido>) -> Result<Motor, String> {
        // Con el sonido saliendo por Bluetooth, lo que falle de la tarjeta no importa todavía.
        let por_bluetooth = destino() == Destino::Bluetooth;
        match config.map(Motor::revisar) {
            None if !por_bluetooth => return Err("este equipo no tiene configurada una salida de sonido".into()),
            Some(Err(e)) if !por_bluetooth => return Err(e),
            Some(Err(e)) => registrar(&format!("sonido: {e}")),
            _ => {}
        }
        let (ordenes, cola) = channel();
        let estado = Arc::new(Estado::default());
        estado.vacia.store(true, Ordering::Relaxed);
        let (compartido, config) = (estado.clone(), config.cloned());
        std::thread::Builder::new().name("sonido".into()).spawn(move || tocar(cola, compartido, config)).map_err(|e| e.to_string())?;
        Ok(Motor { ordenes, estado })
    }

    fn revisar(config: &Sonido) -> Result<(), String> {
        let fallas = preparar(config, false).map_err(|e| format!("no se pudo abrir el mezclador: {e}"))?;
        for f in &fallas {
            registrar(&format!("sonido: {f}"));
        }
        if !Path::new(&format!("/dev/snd/pcmC{}D{}p", config.tarjeta, config.salida)).exists() {
            return Err(format!("no existe la salida {} de la tarjeta {}", config.salida, config.tarjeta));
        }
        registrar(&format!("sonido: listo (tarjeta {}, salida {}{})", config.tarjeta, config.salida, if fallas.is_empty() { String::new() } else { format!("; {} ajustes del mezclador no se pudieron fijar", fallas.len()) }));
        Ok(())
    }

    /// Deja de sonar lo anterior y empieza esta canción.
    pub fn sonar(&self, fuente: Fuente, volumen: f32) {
        self.estado.perdida.store(false, Ordering::Relaxed);
        self.estado.vacia.store(false, Ordering::Relaxed);
        self.estado.anotar(0, false);
        let _ = self.ordenes.send(Orden::Sonar(Box::new(fuente), volumen));
    }
    pub fn pausar(&self) {
        let _ = self.ordenes.send(Orden::Pausar);
    }
    pub fn seguir(&self) {
        self.estado.perdida.store(false, Ordering::Relaxed);
        let _ = self.ordenes.send(Orden::Seguir);
    }
    pub fn saltar(&self, segundos: f64) {
        self.estado.anotar((segundos.max(0.0) * 1000.0) as u64, false);
        let _ = self.ordenes.send(Orden::Saltar(segundos));
    }
    pub fn volumen(&self, volumen: f32) {
        let _ = self.ordenes.send(Orden::Volumen(volumen));
    }
    /// Lleva el sonido al destino elegido (`elegir_destino`). Lo hace el hilo de sonido, que es
    /// quien sabe cuándo la salida está cerrada: la canción sigue donde iba.
    pub fn cambiar_de_destino(&self) {
        let _ = self.ordenes.send(Orden::Destino);
    }
    pub fn limpiar(&self) {
        self.estado.vacia.store(true, Ordering::Relaxed);
        let _ = self.ordenes.send(Orden::Limpiar);
    }
    /// ¿Terminó la canción (o no hay ninguna)?
    pub fn vacia(&self) -> bool {
        self.estado.vacia.load(Ordering::Relaxed)
    }
    /// ¿Se perdió el audífono Bluetooth a mitad de canción? Preguntarlo lo borra.
    pub fn perdida(&self) -> bool {
        self.estado.perdida.swap(false, Ordering::Relaxed)
    }
    /// Segundos de la canción que ya sonaron.
    pub fn posicion(&self) -> f64 {
        self.estado.posicion_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }
    /// Lo mismo, contando lo que corrió desde la última medida: para quien necesita seguir al
    /// sonido de cerca (la imagen de un video).
    pub fn posicion_fina(&self) -> f64 {
        self.estado.posicion_fina()
    }
    /// Lo último que salió mal, si algo salió mal. Preguntarlo lo borra.
    pub fn falla(&self) -> Option<String> {
        self.estado.falla.lock().ok().and_then(|mut f| f.take())
    }
}

/// A qué frecuencia se toca una canción grabada a `de_la_cancion`: a la suya si la salida la
/// acepta; si no, a la preferida de la salida (y entonces hay que convertirla).
pub fn frecuencia_de_salida(de_la_cancion: u32, aceptadas: &[u32]) -> u32 {
    if aceptadas.contains(&de_la_cancion) {
        de_la_cancion
    } else {
        aceptadas.first().copied().unwrap_or(48000)
    }
}

/// La salida abierta: la de la tarjeta de sonido o el tubo hacia un audífono Bluetooth.
enum Salida {
    Tarjeta(alsa::Salida),
    Bluetooth(Arc<Tubo>, u32),
}

impl Salida {
    /// Abre la del destino elegido, para una canción grabada a `frecuencia`.
    fn abrir(config: Option<&Sonido>, frecuencia: u32) -> Result<Salida, String> {
        if destino() == Destino::Bluetooth {
            let tubo = crate::bluetooth::tubo().clone();
            let a = tubo.frecuencia().ok_or("el audífono Bluetooth se desconectó")?;
            return Ok(Salida::Bluetooth(tubo, a));
        }
        let c = config.ok_or("este equipo no tiene configurada una salida de sonido")?;
        alsa::Salida::abrir(c.tarjeta, c.salida, frecuencia_de_salida(frecuencia, &c.frecuencias), 2).map(Salida::Tarjeta).map_err(|e| format!("no se pudo abrir la salida: {e}"))
    }
    /// ¿Sirve también, sin abrirla de nuevo, para una canción grabada a `frecuencia`?
    fn sirve(&self, config: Option<&Sonido>, frecuencia: u32) -> bool {
        match (self, config) {
            (Salida::Tarjeta(p), Some(c)) => p.frecuencia == frecuencia_de_salida(frecuencia, &c.frecuencias),
            (Salida::Tarjeta(_), None) => false,
            (Salida::Bluetooth(t, a), _) => t.frecuencia() == Some(*a),
        }
    }
    fn frecuencia(&self) -> u32 {
        match self {
            Salida::Tarjeta(p) => p.frecuencia,
            Salida::Bluetooth(_, a) => *a,
        }
    }
    fn escribir(&mut self, muestras: &[i16]) -> Result<(), String> {
        match self {
            Salida::Tarjeta(p) => p.escribir(muestras).map_err(|e| e.to_string()),
            Salida::Bluetooth(t, _) => t.escribir(muestras),
        }
    }
    /// Cuadros entregados que todavía no suenan.
    fn atraso(&self) -> u64 {
        match self {
            Salida::Tarjeta(p) => p.atraso() as u64,
            Salida::Bluetooth(t, _) => t.quedan() as u64,
        }
    }
    fn botar(&mut self) {
        match self {
            Salida::Tarjeta(p) => p.botar(),
            Salida::Bluetooth(t, _) => t.botar(),
        }
    }
    fn vaciar(&mut self) {
        match self {
            Salida::Tarjeta(p) => p.vaciar(),
            Salida::Bluetooth(t, _) => t.vaciar(),
        }
    }
}

/// El hilo de sonido: decodifica la canción en curso y la va escribiendo a la salida.
fn tocar(cola: Receiver<Orden>, estado: Arc<Estado>, config: Option<Sonido>) {
    // La música no debe entrecortarse porque la pantalla esté ocupada dibujando: este hilo
    // pasa adelante de los demás. (Si el sistema no lo permite, sigue como uno más.)
    unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, -10) };
    let mut fuente: Option<Box<Fuente>> = None;
    let mut pcm: Option<Salida> = None;
    // El conversor de frecuencia, cuando la canción viene a una que la salida no acepta. Se decide
    // con la salida ya abierta; `None` = hay que decidirlo de nuevo.
    let mut conversor: Option<Option<remuestreo::Remuestreador>> = None;
    // `perdida`: no hay por dónde seguir hasta que cambie la salida o la persona insista.
    let (mut pausado, mut perdida, mut volumen) = (false, false, 1.0f32);
    // Cuadros (una muestra por canal) de la canción ya entregados desde el último punto conocido.
    let (mut base_ms, mut cuadros) = (0u64, 0u64);
    let (mut muestras, mut convertidas): (Vec<i16>, Vec<i16>) = (Vec::new(), Vec::new());
    let fallar = |estado: &Estado, texto: String| {
        registrar(&format!("sonido: {texto}"));
        if let Ok(mut f) = estado.falla.lock() {
            *f = Some(texto);
        }
        estado.vacia.store(true, Ordering::Relaxed);
    };
    let perder = |estado: &Estado, texto: String| {
        registrar(&format!("sonido: {texto}"));
        estado.anotar(estado.posicion_ms.load(Ordering::Relaxed), false);
        estado.perdida.store(true, Ordering::Relaxed);
    };
    loop {
        // Con una canción sonando, las órdenes se miran entre tramo y tramo; sin nada que
        // tocar, se espera la próxima.
        let orden = if fuente.is_some() && !pausado && !perdida {
            cola.try_recv().ok()
        } else {
            match cola.recv() {
                Ok(o) => Some(o),
                Err(_) => return,
            }
        };
        match orden {
            Some(Orden::Sonar(nueva, v)) => {
                if let Some(p) = pcm.as_mut() {
                    p.botar();
                }
                // Si la canción nueva se toca a otra frecuencia, la salida se abre de nuevo.
                pcm = pcm.filter(|p| p.sirve(config.as_ref(), nueva.frecuencia));
                conversor = None;
                fuente = Some(nueva);
                (pausado, perdida, volumen, base_ms, cuadros) = (false, false, v, 0, 0);
                continue;
            }
            Some(Orden::Pausar) => {
                pausado = true;
                if let Some(p) = pcm.as_mut() {
                    p.botar();
                }
                estado.anotar(estado.posicion_ms.load(Ordering::Relaxed), false);
                continue;
            }
            Some(Orden::Seguir) => {
                (pausado, perdida) = (false, false);
                continue;
            }
            Some(Orden::Saltar(segundos)) => {
                if let Some(f) = fuente.as_mut() {
                    let quedo = f.saltar(segundos).unwrap_or(segundos);
                    (base_ms, cuadros) = ((quedo * 1000.0) as u64, 0);
                    estado.anotar(base_ms, false);
                    if let Some(p) = pcm.as_mut() {
                        p.botar();
                    }
                    // El conversor parte de cero: lo que tenía a medias era de otro momento.
                    conversor = None;
                }
                continue;
            }
            Some(Orden::Volumen(v)) => {
                volumen = v;
                continue;
            }
            Some(Orden::Destino) => {
                // Primero se suelta la salida y recién entonces se cambia el camino: así el
                // amplificador que se deja y el que se toma parten y terminan en silencio. La
                // salida se abre de nuevo sola con el tramo siguiente.
                if let Some(mut p) = pcm.take() {
                    p.botar();
                }
                perdida = false;
                match config.as_ref().map(|c| preparar(c, false)) {
                    Some(Ok(fallas)) => fallas.iter().for_each(|f| registrar(&format!("sonido: {f}"))),
                    Some(Err(e)) => registrar(&format!("sonido: no se pudo cambiar el camino: {e}")),
                    None => {}
                }
                continue;
            }
            Some(Orden::Limpiar) => {
                fuente = None;
                // Sin nada que tocar se suelta la salida: el amplificador descansa.
                if let Some(mut p) = pcm.take() {
                    p.botar();
                }
                continue;
            }
            None => {}
        }
        let Some(f) = fuente.as_mut() else { continue };
        match f.siguiente(&mut muestras) {
            Ok(true) => {
                if pcm.is_none() {
                    match Salida::abrir(config.as_ref(), f.frecuencia) {
                        Ok(p) => (pcm, conversor) = (Some(p), None),
                        // Un audífono Bluetooth se va y vuelve: la canción lo espera.
                        Err(e) if destino() == Destino::Bluetooth => {
                            perder(&estado, e);
                            perdida = true;
                            continue;
                        }
                        Err(e) => {
                            fallar(&estado, e);
                            fuente = None;
                            continue;
                        }
                    }
                }
                let p = pcm.as_mut().expect("salida abierta");
                let conversor = conversor.get_or_insert_with(|| (p.frecuencia() != f.frecuencia).then(|| remuestreo::Remuestreador::nuevo(f.frecuencia, p.frecuencia())));
                cuadros += (muestras.len() / 2) as u64;
                let para_la_salida = match conversor.as_mut() {
                    Some(c) => {
                        convertidas.clear();
                        c.convertir(&muestras, &mut convertidas);
                        &mut convertidas
                    }
                    None => &mut muestras,
                };
                con_volumen(para_la_salida, volumen);
                if let Err(e) = p.escribir(para_la_salida) {
                    if matches!(p, Salida::Bluetooth(..)) {
                        p.botar();
                        perder(&estado, e);
                        perdida = true;
                    } else {
                        fallar(&estado, format!("la salida dejó de recibir sonido: {e}"));
                        fuente = None;
                    }
                    pcm = None;
                    continue;
                }
                // Lo que ya sonó: lo entregado menos lo que la salida todavía tiene en cola.
                let entregado_ms = cuadros * 1000 / f.frecuencia.max(1) as u64;
                let en_cola_ms = p.atraso() * 1000 / p.frecuencia().max(1) as u64;
                estado.anotar(base_ms + entregado_ms.saturating_sub(en_cola_ms), true);
            }
            Ok(false) => {
                // Se acabó la canción: se deja sonar lo que queda en cola y se suelta la salida.
                if let Some(mut p) = pcm.take() {
                    p.vaciar();
                }
                fuente = None;
                estado.anotar(estado.posicion_ms.load(Ordering::Relaxed), false);
                estado.vacia.store(true, Ordering::Relaxed);
            }
            Err(e) => {
                fallar(&estado, format!("no se pudo seguir leyendo la canción: {e}"));
                fuente = None;
                pcm = None;
            }
        }
    }
}
