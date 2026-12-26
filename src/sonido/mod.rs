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
//! El firmware que algunos chips de sonido necesitan lo entrega `directo/firmware.rs`.

pub mod alsa;
pub mod remuestreo;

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

/// Los ajustes iniciales del equipo se ponen una vez por arranque: ponerlos de nuevo desharía
/// lo que se haya armado después (el micrófono, por ejemplo).
static INICIAL_PUESTO: AtomicBool = AtomicBool::new(false);

/// ¿Ya se armó el camino del sonido en este arranque?
pub fn camino_armado() -> bool {
    INICIAL_PUESTO.load(Ordering::Relaxed)
}

/// Deja el mezclador listo para sonar por el parlante: los ajustes iniciales del equipo (la
/// primera vez, o si se piden `de_nuevo`) y la ruta del parlante. Devuelve lo que no se pudo fijar.
pub fn preparar_parlante(config: &Sonido, de_nuevo: bool) -> std::io::Result<Vec<String>> {
    let mezclador = alsa::Mezclador::abrir(config.tarjeta)?;
    let mut fallas = Vec::new();
    if !INICIAL_PUESTO.swap(true, Ordering::Relaxed) || de_nuevo {
        fallas.extend(aplicar(&mezclador, &config.inicial));
    }
    fallas.extend(aplicar(&mezclador, &config.parlante));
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
    Limpiar,
}

#[derive(Default)]
struct Estado {
    /// Milésimas de segundo de la canción que ya salieron.
    posicion_ms: AtomicU64,
    /// No hay nada sonando ni por sonar.
    vacia: AtomicBool,
    falla: Mutex<Option<String>>,
}

/// El hilo de sonido, visto desde la app que pone la música.
pub struct Motor {
    ordenes: Sender<Orden>,
    estado: Arc<Estado>,
}

impl Motor {
    /// Arma el camino al parlante y echa a andar el hilo de sonido.
    pub fn abrir(config: &Sonido) -> Result<Motor, String> {
        let fallas = preparar_parlante(config, false).map_err(|e| format!("no se pudo abrir el mezclador: {e}"))?;
        for f in &fallas {
            registrar(&format!("sonido: {f}"));
        }
        if !Path::new(&format!("/dev/snd/pcmC{}D{}p", config.tarjeta, config.salida)).exists() {
            return Err(format!("no existe la salida {} de la tarjeta {}", config.salida, config.tarjeta));
        }
        let (ordenes, cola) = channel();
        let estado = Arc::new(Estado::default());
        estado.vacia.store(true, Ordering::Relaxed);
        let (tarjeta, salida, compartido) = (config.tarjeta, config.salida, estado.clone());
        let frecuencias = if config.frecuencias.is_empty() { vec![48000] } else { config.frecuencias.clone() };
        std::thread::Builder::new().name("sonido".into()).spawn(move || tocar(cola, compartido, tarjeta, salida, frecuencias)).map_err(|e| e.to_string())?;
        registrar(&format!("sonido: listo (tarjeta {tarjeta}, salida {salida}{})", if fallas.is_empty() { String::new() } else { format!("; {} ajustes del mezclador no se pudieron fijar", fallas.len()) }));
        Ok(Motor { ordenes, estado })
    }

    /// Deja de sonar lo anterior y empieza esta canción.
    pub fn sonar(&self, fuente: Fuente, volumen: f32) {
        self.estado.vacia.store(false, Ordering::Relaxed);
        self.estado.posicion_ms.store(0, Ordering::Relaxed);
        let _ = self.ordenes.send(Orden::Sonar(Box::new(fuente), volumen));
    }
    pub fn pausar(&self) {
        let _ = self.ordenes.send(Orden::Pausar);
    }
    pub fn seguir(&self) {
        let _ = self.ordenes.send(Orden::Seguir);
    }
    pub fn saltar(&self, segundos: f64) {
        self.estado.posicion_ms.store((segundos.max(0.0) * 1000.0) as u64, Ordering::Relaxed);
        let _ = self.ordenes.send(Orden::Saltar(segundos));
    }
    pub fn volumen(&self, volumen: f32) {
        let _ = self.ordenes.send(Orden::Volumen(volumen));
    }
    pub fn limpiar(&self) {
        self.estado.vacia.store(true, Ordering::Relaxed);
        let _ = self.ordenes.send(Orden::Limpiar);
    }
    /// ¿Terminó la canción (o no hay ninguna)?
    pub fn vacia(&self) -> bool {
        self.estado.vacia.load(Ordering::Relaxed)
    }
    /// Segundos de la canción que ya sonaron.
    pub fn posicion(&self) -> f64 {
        self.estado.posicion_ms.load(Ordering::Relaxed) as f64 / 1000.0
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

/// El hilo de sonido: decodifica la canción en curso y la va escribiendo a la salida.
fn tocar(cola: Receiver<Orden>, estado: Arc<Estado>, tarjeta: u32, salida: u32, frecuencias: Vec<u32>) {
    // La música no debe entrecortarse porque la pantalla esté ocupada dibujando: este hilo
    // pasa adelante de los demás. (Si el sistema no lo permite, sigue como uno más.)
    unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, -10) };
    let mut fuente: Option<Box<Fuente>> = None;
    let mut pcm: Option<alsa::Salida> = None;
    // El conversor de frecuencia, cuando la canción viene a una que la salida no acepta.
    let mut conversor: Option<remuestreo::Remuestreador> = None;
    let (mut pausado, mut volumen) = (false, 1.0f32);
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
    loop {
        // Con una canción sonando, las órdenes se miran entre tramo y tramo; sin nada que
        // tocar, se espera la próxima.
        let orden = if fuente.is_some() && !pausado {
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
                let a = frecuencia_de_salida(nueva.frecuencia, &frecuencias);
                if pcm.as_ref().is_some_and(|p| p.frecuencia != a) {
                    pcm = None;
                }
                conversor = (a != nueva.frecuencia).then(|| remuestreo::Remuestreador::nuevo(nueva.frecuencia, a));
                fuente = Some(nueva);
                (pausado, volumen, base_ms, cuadros) = (false, v, 0, 0);
                continue;
            }
            Some(Orden::Pausar) => {
                pausado = true;
                if let Some(p) = pcm.as_mut() {
                    p.botar();
                }
                continue;
            }
            Some(Orden::Seguir) => {
                pausado = false;
                continue;
            }
            Some(Orden::Saltar(segundos)) => {
                if let Some(f) = fuente.as_mut() {
                    let quedo = f.saltar(segundos).unwrap_or(segundos);
                    (base_ms, cuadros) = ((quedo * 1000.0) as u64, 0);
                    estado.posicion_ms.store(base_ms, Ordering::Relaxed);
                    if let Some(p) = pcm.as_mut() {
                        p.botar();
                    }
                    // El conversor parte de cero: lo que tenía a medias era de otro momento.
                    if conversor.is_some() {
                        conversor = Some(remuestreo::Remuestreador::nuevo(f.frecuencia, frecuencia_de_salida(f.frecuencia, &frecuencias)));
                    }
                }
                continue;
            }
            Some(Orden::Volumen(v)) => {
                volumen = v;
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
                    match alsa::Salida::abrir(tarjeta, salida, frecuencia_de_salida(f.frecuencia, &frecuencias), 2) {
                        Ok(p) => pcm = Some(p),
                        Err(e) => {
                            fallar(&estado, format!("no se pudo abrir la salida: {e}"));
                            fuente = None;
                            continue;
                        }
                    }
                }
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
                let p = pcm.as_mut().expect("salida abierta");
                if let Err(e) = p.escribir(para_la_salida) {
                    fallar(&estado, format!("la salida dejó de recibir sonido: {e}"));
                    fuente = None;
                    pcm = None;
                    continue;
                }
                // Lo que ya sonó: lo entregado menos lo que la salida todavía tiene en cola.
                let entregado_ms = cuadros * 1000 / f.frecuencia.max(1) as u64;
                let en_cola_ms = p.atraso() as u64 * 1000 / p.frecuencia.max(1) as u64;
                estado.posicion_ms.store(base_ms + entregado_ms.saturating_sub(en_cola_ms), Ordering::Relaxed);
            }
            Ok(false) => {
                // Se acabó la canción: se deja sonar lo que queda en cola y se suelta la salida.
                if let Some(mut p) = pcm.take() {
                    p.vaciar();
                }
                fuente = None;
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
