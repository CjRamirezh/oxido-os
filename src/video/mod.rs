//! El reproductor de video: de un archivo a imágenes listas para mostrar, cada una a su hora.
//!
//! Son cuatro piezas, cada una reemplazable:
//!
//! 1. **Leer el archivo** (`contenedor.rs`; `mp4.rs` y `mkv.rs` según la clase de archivo): saca
//!    las imágenes comprimidas, con su momento.
//! 2. **Decodificarlas** (`Decodificador`): de comprimidas a imágenes de verdad. En la tablet lo
//!    hace el chip de video (`directo/video.rs`), sin gastar procesador; en el simulador del PC,
//!    el programa `ffmpeg`, si está instalado (`programa.rs`). En las pruebas, uno de mentira.
//! 3. **Tenerlas a mano** (`Reproductor`): un hilo aparte lee y decodifica por adelantado, y deja
//!    las imágenes en una cola corta. Quien dibuja saca de ahí la que toca según el reloj.
//! 4. **El reloj**: lo pone el sonido. La imagen sigue a lo que se oye, y no al revés: un cuadro
//!    que llega tarde se salta sin que nadie lo note, pero un corte en el sonido se oye siempre.
//!    (El sonido de un video lo toca el mismo motor de la app Música, que ya entiende MP4.)
//!
//! Las imágenes van en el formato en que las entrega el decodificador (NV12: una hoja con el
//! brillo de cada punto y otra, de la mitad del tamaño, con el color). Pasarlas a los colores de
//! la pantalla se hace al dibujar, de una vez con el cambio de tamaño (`raster.rs`).

pub mod contenedor;
pub mod mkv;
pub mod mp4;
pub mod subtitulos;
#[cfg(not(target_os = "android"))]
pub mod programa;

use crate::plataforma::registrar;
use contenedor::Contenedor;
use mp4::Codec;
use std::collections::{BTreeSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// Una imagen decodificada, en NV12.
#[derive(Clone, Default)]
pub struct Cuadro {
    /// Lo que se ve, en píxeles.
    pub ancho: usize,
    pub alto: usize,
    /// Cuántos bytes ocupa cada fila en las dos hojas (puede ser más que el ancho).
    pub paso: usize,
    /// El brillo de cada punto: `paso` × `alto` bytes.
    pub brillo: Vec<u8>,
    /// El color, un par de bytes (U, V) por cada cuadrado de 2×2 puntos: `paso` × la mitad del alto.
    pub color: Vec<u8>,
    /// Cuándo se muestra, en millonésimas de segundo.
    pub pts: i64,
    /// Un número distinto para cada imagen que pasa por el sistema: así el dibujante sabe que cambió.
    pub serie: u64,
}

static SERIES: AtomicU64 = AtomicU64::new(1);

impl Cuadro {
    /// Deja la imagen con esas medidas y lugar para sus dos hojas.
    pub fn preparar(&mut self, ancho: usize, alto: usize, paso: usize) {
        self.ancho = ancho;
        self.alto = alto;
        // (La hoja del color lleva dos bytes por cada par de puntos: con un ancho impar, uno más.)
        self.paso = paso.max(ancho.next_multiple_of(2));
        self.brillo.resize(self.paso * alto, 16);
        self.color.resize(self.paso * alto.div_ceil(2), 128);
        self.serie = SERIES.fetch_add(1, Ordering::Relaxed);
    }

    /// ¿Tienen las hojas el tamaño que dicen las medidas? (Lo revisa quien dibuja antes de leerlas.)
    pub fn completo(&self) -> bool {
        self.ancho > 0 && self.alto > 0 && self.ancho <= 16384 && self.alto <= 16384 && self.paso >= self.ancho.next_multiple_of(2) && self.brillo.len() >= self.paso * self.alto && self.color.len() >= self.paso * self.alto.div_ceil(2)
    }

    /// Con qué cuenta se pasa a colores (ver `Colores`).
    pub fn colores(&self) -> Colores {
        Colores::para(self.ancho, self.alto)
    }

    /// El color del punto (x, y), ya como lo guarda el dibujante (rojo en el byte de abajo).
    #[inline(always)]
    pub fn punto(&self, x: usize, y: usize, c: &Colores) -> u32 {
        let de_color = (y / 2) * self.paso + (x & !1);
        c.pixel(self.brillo[y * self.paso + x] as i32, self.color[de_color] as i32, self.color[de_color + 1] as i32)
    }

    /// La imagen entera en colores corrientes (para el simulador, que dibuja con el chip gráfico
    /// del PC, y para guardar una imagen suelta).
    pub fn a_colores(&self) -> Vec<u32> {
        if !self.completo() {
            return vec![0xFF00_0000; self.ancho * self.alto];
        }
        let c = self.colores();
        let mut px = Vec::with_capacity(self.ancho * self.alto);
        for y in 0..self.alto {
            for x in 0..self.ancho {
                px.push(self.punto(x, y, &c));
            }
        }
        px
    }
}

/// Los números para pasar de brillo y color (como viaja el video) a rojo, verde y azul. Hay dos
/// juegos en uso: el de la televisión de siempre (BT.601) y el de la alta definición (BT.709).
/// Un archivo puede decir cuál usa; aquí se hace lo que hacen los reproductores cuando no lo
/// miran: alta definición de 720 líneas para arriba, y el de siempre para lo más chico.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colores {
    rojo_v: i32,
    verde_u: i32,
    verde_v: i32,
    azul_u: i32,
}

impl Colores {
    pub const DE_SIEMPRE: Colores = Colores { rojo_v: 409, verde_u: -100, verde_v: -208, azul_u: 516 };
    pub const ALTA_DEFINICION: Colores = Colores { rojo_v: 459, verde_u: -55, verde_v: -136, azul_u: 541 };

    pub fn para(ancho: usize, alto: usize) -> Colores {
        if ancho >= 1280 || alto > 576 { Colores::ALTA_DEFINICION } else { Colores::DE_SIEMPRE }
    }

    #[inline(always)]
    pub fn pixel(&self, brillo: i32, u: i32, v: i32) -> u32 {
        let c = 298 * (brillo - 16) + 128;
        let (u, v) = (u - 128, v - 128);
        let r = ((c + self.rojo_v * v) >> 8).clamp(0, 255) as u32;
        let g = ((c + self.verde_u * u + self.verde_v * v) >> 8).clamp(0, 255) as u32;
        let b = ((c + self.azul_u * u) >> 8).clamp(0, 255) as u32;
        0xFF00_0000 | (b << 16) | (g << 8) | r
    }
}

/// Lo que salió al pedirle una imagen al decodificador.
#[derive(Debug, PartialEq, Eq)]
pub enum Recogida {
    /// Dejó una imagen. Si el decodificador conserva el momento de cada una, lo dice.
    Imagen(Option<i64>),
    /// Todavía no tiene ninguna lista.
    Nada,
    /// Ya entregó todas.
    Fin,
}

/// Algo que convierte imágenes comprimidas en imágenes. Las recibe en el orden del archivo y las
/// entrega en el orden en que se muestran.
pub trait Decodificador: Send {
    /// Le pasa una imagen comprimida, con el momento en que se muestra. `Ok(false)` = ahora no
    /// tiene dónde ponerla: hay que recoger imágenes y volver a intentar con la misma.
    fn entregar(&mut self, datos: &[u8], pts: i64) -> Result<bool, String>;
    /// Avisa que no vienen más, para que suelte las que retiene esperando las siguientes.
    fn terminar(&mut self) -> Result<(), String>;
    /// Deja en `destino` la próxima imagen lista, esperándola a lo más `espera`.
    fn recoger(&mut self, destino: &mut Cuadro, espera: Duration) -> Result<Recogida, String>;
}

/// Quien sabe armar un decodificador para un video. (Después de un salto se arma uno nuevo.)
pub type Fabrica = Box<dyn Fn(&Datos) -> Result<Box<dyn Decodificador>, String> + Send>;

/// El decodificador de este equipo: el chip de video si el perfil dice cuál es y el kernel lo
/// ofrece; si no, en un computador, el programa `ffmpeg`.
pub fn decodificador_del_equipo(pista: &Datos) -> Result<Box<dyn Decodificador>, String> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let nombre = &crate::perfil::actual().sin_android.decodificador_de_video;
        if let Some(dispositivo) = (!nombre.is_empty()).then(|| crate::directo::video::buscar(nombre)).flatten() {
            return crate::directo::video::Chip::abrir(&dispositivo, pista.codec, pista.ancho, pista.alto).map(|c| Box::new(c) as Box<dyn Decodificador>);
        }
    }
    #[cfg(not(target_os = "android"))]
    if programa::disponible() {
        return programa::Programa::abrir(pista.codec, pista.ancho, pista.alto).map(|p| Box::new(p) as Box<dyn Decodificador>);
    }
    let _ = pista;
    Err("este equipo no tiene con qué decodificar video".into())
}

/// Lo mismo, para video en vivo sin imágenes fuera de orden (la segunda pantalla): al chip se
/// le pide que entregue cada imagen apenas la decodifica, sin retener ninguna.
pub fn decodificador_al_instante(pista: &Datos) -> Result<Box<dyn Decodificador>, String> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let nombre = &crate::perfil::actual().sin_android.decodificador_de_video;
        if let Some(dispositivo) = (!nombre.is_empty()).then(|| crate::directo::video::buscar(nombre)).flatten() {
            let mut chip = crate::directo::video::Chip::abrir(&dispositivo, pista.codec, pista.ancho, pista.alto)?;
            if let Err(e) = chip.sin_retener() {
                crate::plataforma::registrar(&format!("video: el chip no aceptó entregar las imágenes al instante ({e})"));
            }
            return Ok(Box::new(chip));
        }
    }
    decodificador_del_equipo(pista)
}

/// ¿Hay en este equipo con qué decodificar video?
pub fn hay_decodificador() -> bool {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let nombre = &crate::perfil::actual().sin_android.decodificador_de_video;
        if !nombre.is_empty() && crate::directo::video::buscar(nombre).is_some() {
            return true;
        }
    }
    #[cfg(not(target_os = "android"))]
    if programa::disponible() {
        return true;
    }
    false
}

/// Lo que se sabe de un video abierto.
#[derive(Clone, Debug)]
pub struct Datos {
    pub ancho: usize,
    pub alto: usize,
    /// Grados que hay que girarlo al mostrarlo.
    pub giro: u16,
    pub duracion: f64,
    pub con_sonido: bool,
    pub codec: Codec,
    pub cuadros_por_segundo: f64,
}

/// Lee de un archivo solo sus datos, sin abrir ningún decodificador (para la lista de videos).
pub fn datos_de(ruta: &Path) -> Result<Datos, String> {
    Ok(contenedor::abrir(ruta)?.datos().clone())
}

/// Lo que resultó de decodificar un video entero a todo lo que da el decodificador.
#[derive(Debug)]
pub struct Medida {
    pub datos: Datos,
    /// Cuántas imágenes traía el archivo y cuántas salieron.
    pub comprimidas: usize,
    pub imagenes: usize,
    pub segundos: f64,
    /// Si las imágenes salieron en el orden de sus momentos, sin repetir ni inventar ninguno.
    pub en_orden: bool,
}

/// Decodifica un video entero sin mostrarlo, lo más rápido que se pueda, y cuenta. Sirve para
/// saber cuánto da el decodificador de un equipo y si entrega todas las imágenes.
pub fn medir(ruta: &Path) -> Result<Medida, String> {
    let mut archivo = contenedor::abrir(ruta)?;
    let datos = archivo.datos().clone();
    let mut d = decodificador_del_equipo(&datos)?;
    let mut cuadro = Cuadro::default();
    let (mut comprimidas, mut imagenes, mut avisado, mut en_orden) = (0usize, 0usize, false, true);
    let mut entregados: BTreeSet<i64> = BTreeSet::new();
    let mut anterior = i64::MIN;
    let mut una = Vec::new();
    // La imagen ya leída que espera lugar en el decodificador, y si el archivo se acabó.
    let (mut leida, mut fin): (Option<i64>, bool) = (None, false);
    let partida = std::time::Instant::now();
    let mut ultima = partida;
    loop {
        while !fin {
            let pts = match leida.take() {
                Some(pts) => pts,
                None => match archivo.leer(&mut una)? {
                    Some(pts) => pts,
                    None => {
                        fin = true;
                        break;
                    }
                },
            };
            if !d.entregar(&una, pts)? {
                leida = Some(pts);
                break;
            }
            entregados.insert(pts);
            comprimidas += 1;
        }
        if fin && !avisado {
            avisado = true;
            d.terminar()?;
        }
        match d.recoger(&mut cuadro, Duration::from_millis(20))? {
            Recogida::Imagen(suyo) => {
                imagenes += 1;
                ultima = std::time::Instant::now();
                // Si el decodificador conserva los momentos, tienen que ser de los entregados y venir en orden.
                if let Some(pts) = suyo {
                    en_orden &= entregados.remove(&pts) && pts > anterior;
                    anterior = pts;
                }
            }
            Recogida::Nada => {}
            Recogida::Fin => break,
        }
        if partida.elapsed() > Duration::from_secs(600) {
            return Err(format!("demasiado tiempo: {imagenes} imágenes de {comprimidas} comprimidas"));
        }
    }
    Ok(Medida { datos, comprimidas, imagenes, segundos: (ultima - partida).as_secs_f64(), en_orden })
}

/// Una imagen chica de un video, para mostrarlo en una lista: de `ancho`×`alto` píxeles, en
/// colores corrientes (cuatro bytes por píxel: rojo, verde, azul y opaco).
pub struct Miniatura {
    pub ancho: usize,
    pub alto: usize,
    pub rgba: Vec<u8>,
}

/// Saca una imagen de un video y la achica hasta llenar un rectángulo de `ancho`×`alto` (lo que
/// sobre por los lados se recorta), ya derecha si el video viene girado. La imagen es de un poco
/// más allá del comienzo, que suele ser negro. Con `fabrica`, decodifica con eso; si no, con lo
/// que tenga el equipo.
pub fn miniatura(ruta: &Path, fabrica: Option<&Fabrica>, ancho: usize, alto: usize) -> Result<Miniatura, String> {
    let mut archivo = contenedor::abrir(ruta)?;
    let datos = archivo.datos().clone();
    let mut d = match fabrica {
        Some(f) => f(&datos)?,
        None => decodificador_del_equipo(&datos)?,
    };
    // Se busca la imagen de la décima parte del video (a lo más, de los diez segundos): se parte
    // de la imagen clave anterior y se avanza hasta ese momento, sin pasar de unas decenas de
    // imágenes (si la clave queda lejos, sirve la que se alcance).
    let objetivo = ((datos.duracion * 0.1).min(10.0) * 1e6) as i64;
    archivo.saltar(objetivo)?;
    let mut cuadro = Cuadro::default();
    let mut comprimida = Vec::new();
    // Cuántas imágenes de antes del momento buscado se entregaron (salen primero, y se dejan pasar),
    // cuántas de después, y cuántas han salido.
    let (mut antes, mut despues, mut salieron) = (0usize, 0usize, 0usize);
    let (mut leida, mut fin, mut avisado): (Option<i64>, bool, bool) = (None, false, false);
    let partida = std::time::Instant::now();
    loop {
        while !fin && despues < 24 && antes < 90 {
            let pts = match leida.take() {
                Some(pts) => pts,
                None => match archivo.leer(&mut comprimida)? {
                    Some(pts) => pts,
                    None => {
                        fin = true;
                        break;
                    }
                },
            };
            if !d.entregar(&comprimida, pts)? {
                leida = Some(pts);
                break;
            }
            if pts < objetivo {
                antes += 1;
            } else {
                despues += 1;
            }
        }
        if (fin || despues >= 24 || antes >= 90) && leida.is_none() && !avisado {
            avisado = true;
            d.terminar()?;
        }
        match d.recoger(&mut cuadro, Duration::from_millis(20))? {
            Recogida::Imagen(_) => {
                salieron += 1;
                if salieron > antes.min(90) && cuadro.completo() {
                    break;
                }
            }
            Recogida::Nada => {}
            // Se acabó antes de llegar: sirve la última que salió, si salió alguna.
            Recogida::Fin if salieron > 0 && cuadro.completo() => break,
            Recogida::Fin => return Err("el decodificador no entregó ninguna imagen".into()),
        }
        if partida.elapsed() > Duration::from_secs(4) {
            return Err("el decodificador tardó demasiado".into());
        }
    }
    Ok(achicar(&cuadro, datos.giro, ancho.max(1), alto.max(1)))
}

/// Achica una imagen hasta llenar `ancho`×`alto`, girándola `giro` grados a la derecha.
pub fn achicar(cuadro: &Cuadro, giro: u16, ancho: usize, alto: usize) -> Miniatura {
    let colores = cuadro.colores();
    // Las medidas con que se ve, ya girada.
    let (a_la_vista, alto_a_la_vista) = if giro == 90 || giro == 270 { (cuadro.alto, cuadro.ancho) } else { (cuadro.ancho, cuadro.alto) };
    // Cuántos puntos de la imagen caben en un píxel de la miniatura.
    let paso = (a_la_vista as f32 / ancho as f32).min(alto_a_la_vista as f32 / alto as f32);
    let mut rgba = Vec::with_capacity(ancho * alto * 4);
    let punto = |x: f32, y: f32| -> [u32; 3] {
        // De la imagen girada a la original.
        let (gx, gy) = (x.clamp(0.0, a_la_vista as f32 - 1.0) as usize, y.clamp(0.0, alto_a_la_vista as f32 - 1.0) as usize);
        let (ox, oy) = match giro {
            90 => (gy, cuadro.alto - 1 - gx),
            180 => (cuadro.ancho - 1 - gx, cuadro.alto - 1 - gy),
            270 => (cuadro.ancho - 1 - gy, gx),
            _ => (gx, gy),
        };
        let [r, g, b, _] = cuadro.punto(ox.min(cuadro.ancho - 1), oy.min(cuadro.alto - 1), &colores).to_le_bytes();
        [r as u32, g as u32, b as u32]
    };
    for y in 0..alto {
        for x in 0..ancho {
            // El centro del píxel, llevado a la imagen; se promedian cuatro puntos a su alrededor
            // para que al achicar mucho no queden dientes.
            let cx = a_la_vista as f32 / 2.0 + (x as f32 + 0.5 - ancho as f32 / 2.0) * paso;
            let cy = alto_a_la_vista as f32 / 2.0 + (y as f32 + 0.5 - alto as f32 / 2.0) * paso;
            let mut suma = [0u32; 3];
            for (dx, dy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                let p = punto(cx + dx * paso, cy + dy * paso);
                for (s, v) in suma.iter_mut().zip(p) {
                    *s += v;
                }
            }
            rgba.extend([(suma[0] / 4) as u8, (suma[1] / 4) as u8, (suma[2] / 4) as u8, 255]);
        }
    }
    Miniatura { ancho, alto, rgba }
}

/// Cuántas imágenes se tienen decodificadas por adelantado. Pocas: cada una pesa (1,4 MB en 720p,
/// 3 MB en 1080p), y si son muchas un salto tarda en notarse.
const ADELANTADAS: usize = 4;

enum Orden {
    /// Seguir desde ese momento (millonésimas de segundo). El número es la época nueva.
    Saltar(i64, u64),
    Cerrar,
}

#[derive(Default)]
struct Cola {
    listas: VecDeque<Cuadro>,
    /// Imágenes ya mostradas, para usar su memoria de nuevo.
    libres: Vec<Cuadro>,
    /// Sube con cada salto: lo decodificado para la época anterior ya no sirve.
    epoca: u64,
    /// El hilo ya entregó la última imagen del video.
    fin: bool,
    falla: Option<String>,
    cerrar: bool,
    /// Para medir: cuántas imágenes salieron del decodificador y cuántas llegaron a mostrarse.
    decodificadas: u64,
    saltadas: u64,
}

struct Compartido {
    cola: Mutex<Cola>,
    cambio: Condvar,
}

impl Compartido {
    fn cola(&self) -> MutexGuard<'_, Cola> {
        self.cola.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Un video abierto: un hilo que decodifica por adelantado, y la cola de donde se sacan las imágenes.
pub struct Reproductor {
    pub datos: Datos,
    compartido: Arc<Compartido>,
    ordenes: Sender<Orden>,
    hilo: Option<std::thread::JoinHandle<()>>,
}

/// Lo que hay para mostrar en un momento dado.
#[derive(Default)]
pub struct Turno {
    /// La imagen que toca ahora, si llegó una nueva (si no, sigue la que estaba).
    pub cuadro: Option<Cuadro>,
    /// Cuánto falta para la siguiente, en segundos, si ya está decodificada.
    pub falta: Option<f64>,
}

impl Reproductor {
    /// Abre un video con el decodificador del equipo.
    pub fn abrir(ruta: &Path) -> Result<Reproductor, String> {
        Reproductor::abrir_con(ruta, Box::new(decodificador_del_equipo))
    }

    /// Abre un video con el decodificador que arme `fabrica`.
    pub fn abrir_con(ruta: &Path, fabrica: Fabrica) -> Result<Reproductor, String> {
        let archivo = contenedor::abrir(ruta)?;
        let datos = archivo.datos().clone();
        let compartido = Arc::new(Compartido { cola: Mutex::new(Cola::default()), cambio: Condvar::new() });
        let (ordenes, cola_de_ordenes) = channel();
        let para_el_hilo = compartido.clone();
        let hilo = std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                // Una falla interna aquí (un archivo raro, un decodificador que no contesta lo que
                // se espera) no puede botar el sistema: queda como un video que no se pudo seguir.
                let compartido = para_el_hilo.clone();
                let trabajo = std::panic::AssertUnwindSafe(move || decodificar(archivo, fabrica, cola_de_ordenes, para_el_hilo));
                if std::panic::catch_unwind(trabajo).is_err() {
                    registrar("video: falla interna en el hilo que decodifica");
                    let mut cola = compartido.cola();
                    cola.falla = Some("hubo una falla interna al decodificar el video".into());
                    cola.fin = true;
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Reproductor { datos, compartido, ordenes, hilo: Some(hilo) })
    }

    /// Sigue desde otro momento (en segundos). Lo decodificado hasta ahora se bota.
    pub fn saltar(&self, segundos: f64) {
        let mut cola = self.compartido.cola();
        cola.epoca += 1;
        cola.fin = false;
        let viejas: Vec<Cuadro> = cola.listas.drain(..).collect();
        cola.libres.extend(viejas);
        let _ = self.ordenes.send(Orden::Saltar((segundos.max(0.0) * 1e6) as i64, cola.epoca));
        drop(cola);
        self.compartido.cambio.notify_all();
    }

    /// La imagen que toca mostrar cuando el reloj marca `segundos`: la última cuyo momento ya
    /// llegó. Las anteriores que no alcanzaron a mostrarse se saltan.
    pub fn turno(&self, segundos: f64) -> Turno {
        let ahora = (segundos * 1e6) as i64;
        let mut cola = self.compartido.cola();
        let mut turno = Turno::default();
        while cola.listas.front().is_some_and(|c| c.pts <= ahora) {
            let cuadro = cola.listas.pop_front().expect("hay una al frente");
            if let Some(anterior) = turno.cuadro.replace(cuadro) {
                cola.saltadas += 1;
                cola.libres.push(anterior);
            }
        }
        turno.falta = cola.listas.front().map(|c| (c.pts - ahora) as f64 / 1e6);
        drop(cola);
        if turno.cuadro.is_some() {
            self.compartido.cambio.notify_all();
        }
        turno
    }

    /// La primera imagen que haya lista, sea cual sea su momento (para tener algo que mostrar al
    /// abrir un video o después de un salto, aunque esté en pausa).
    pub fn primera(&self) -> Option<Cuadro> {
        let cuadro = self.compartido.cola().listas.pop_front();
        if cuadro.is_some() {
            self.compartido.cambio.notify_all();
        }
        cuadro
    }

    /// Devuelve una imagen que ya no se muestra, para usar su memoria de nuevo.
    pub fn devolver(&self, cuadro: Cuadro) {
        let mut cola = self.compartido.cola();
        if cola.libres.len() < ADELANTADAS + 2 {
            cola.libres.push(cuadro);
        }
    }

    /// ¿Se mostró ya la última imagen del video?
    pub fn termino(&self) -> bool {
        let cola = self.compartido.cola();
        cola.fin && cola.listas.is_empty()
    }

    /// Lo que salió mal, si algo salió mal. Preguntarlo lo borra.
    pub fn falla(&self) -> Option<String> {
        self.compartido.cola().falla.take()
    }

    /// Cuántas imágenes se decodificaron y cuántas de ellas se saltaron por llegar tarde.
    pub fn cuenta(&self) -> (u64, u64) {
        let cola = self.compartido.cola();
        (cola.decodificadas, cola.saltadas)
    }
}

impl Drop for Reproductor {
    fn drop(&mut self) {
        self.compartido.cola().cerrar = true;
        let _ = self.ordenes.send(Orden::Cerrar);
        self.compartido.cambio.notify_all();
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

/// El hilo que decodifica: lee imágenes comprimidas del archivo, se las pasa al decodificador y
/// deja en la cola las que salen, sin adelantarse más que unas pocas.
fn decodificar(mut archivo: Box<dyn Contenedor>, fabrica: Fabrica, ordenes: Receiver<Orden>, compartido: Arc<Compartido>) {
    let pista = archivo.datos().clone();
    let mut decodificador: Option<Box<dyn Decodificador>> = None;
    // La imagen ya leída del archivo que espera lugar en el decodificador (con su momento), y si
    // el archivo ya se acabó.
    let mut leida: Option<(Vec<u8>, i64)> = None;
    let mut fin_del_archivo = false;
    let mut reserva = Vec::new();
    let mut avisado_el_final = false;
    let mut epoca = 0u64;
    // Después de un salto se decodifica desde la imagen clave anterior, pero lo que queda antes
    // del momento pedido no se muestra.
    let mut mostrar_desde = i64::MIN;
    // Los momentos de las imágenes entregadas que todavía no salen.
    let mut pendientes: BTreeSet<i64> = BTreeSet::new();
    let mut terminado = false;
    let medio_cuadro = if pista.cuadros_por_segundo > 0.0 { (5e5 / pista.cuadros_por_segundo) as i64 } else { 16_000 };
    let fallar = |texto: String| {
        registrar(&format!("video: {texto}"));
        let mut cola = compartido.cola();
        cola.falla = Some(texto);
        cola.fin = true;
    };
    loop {
        // Órdenes. Sin nada que hacer (el video terminó, o falló), se espera la próxima.
        let orden = if terminado {
            match ordenes.recv_timeout(Duration::from_millis(200)) {
                Ok(o) => Some(o),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        } else {
            match ordenes.try_recv() {
                Ok(o) => Some(o),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        };
        match orden {
            Some(Orden::Cerrar) => return,
            Some(Orden::Saltar(momento, nueva)) => {
                // El decodificador se arma de nuevo: es la manera segura de que olvide lo anterior.
                decodificador = None;
                (leida, avisado_el_final, terminado, fin_del_archivo) = (None, false, false, false);
                if let Err(e) = archivo.saltar(momento) {
                    fallar(e);
                    terminado = true;
                }
                (epoca, mostrar_desde) = (nueva, momento);
                pendientes.clear();
                continue;
            }
            None => {}
        }
        if terminado {
            continue;
        }
        // Con la cola llena no se decodifica más: se espera a que se muestre alguna.
        let mut cola = compartido.cola();
        if cola.cerrar {
            return;
        }
        if cola.epoca == epoca && cola.listas.len() >= ADELANTADAS {
            let _ = compartido.cambio.wait_timeout(cola, Duration::from_millis(50));
            continue;
        }
        let mut cuadro = cola.libres.pop().unwrap_or_default();
        drop(cola);

        let d = match &mut decodificador {
            Some(d) => d,
            None => match fabrica(&pista) {
                Ok(d) => decodificador.insert(d),
                Err(e) => {
                    fallar(e);
                    terminado = true;
                    continue;
                }
            },
        };
        // Entregar lo que se pueda.
        let mut entregadas = 0;
        while !fin_del_archivo && entregadas < 4 {
            let (datos, pts) = match leida.take() {
                Some(l) => l,
                None => {
                    let mut datos = std::mem::take(&mut reserva);
                    match archivo.leer(&mut datos) {
                        Ok(Some(pts)) => (datos, pts),
                        Ok(None) => {
                            (fin_del_archivo, reserva) = (true, datos);
                            break;
                        }
                        // El archivo no se puede seguir leyendo: el video termina con lo que hubo.
                        Err(e) => {
                            registrar(&format!("video: {e}"));
                            (fin_del_archivo, reserva) = (true, datos);
                            break;
                        }
                    }
                }
            };
            match d.entregar(&datos, pts) {
                Ok(true) => {
                    pendientes.insert(pts);
                    entregadas += 1;
                    reserva = datos;
                }
                Ok(false) => {
                    leida = Some((datos, pts));
                    break;
                }
                Err(e) => {
                    fallar(e);
                    terminado = true;
                    break;
                }
            }
        }
        if terminado {
            continue;
        }
        if fin_del_archivo && leida.is_none() && !avisado_el_final {
            avisado_el_final = true;
            if let Err(e) = d.terminar() {
                registrar(&format!("video: al avisar el final: {e}"));
            }
        }
        // Recoger una imagen.
        match d.recoger(&mut cuadro, Duration::from_millis(40)) {
            Ok(Recogida::Imagen(suyo)) => {
                // El momento de la imagen: el que conservó el decodificador, si es uno de los
                // entregados; si no, el más antiguo de los que faltan (salen en orden).
                let pts = match suyo.filter(|p| pendientes.contains(p)) {
                    Some(p) => p,
                    None => pendientes.first().copied().unwrap_or(0),
                };
                pendientes.remove(&pts);
                cuadro.pts = pts;
                let mut cola = compartido.cola();
                cola.decodificadas += 1;
                if cola.epoca != epoca || pts < mostrar_desde.saturating_sub(medio_cuadro) || !cuadro.completo() {
                    cola.libres.push(cuadro);
                } else {
                    cola.listas.push_back(cuadro);
                }
            }
            Ok(Recogida::Nada) => compartido.cola().libres.push(cuadro),
            Ok(Recogida::Fin) => {
                let mut cola = compartido.cola();
                cola.libres.push(cuadro);
                if cola.epoca == epoca {
                    cola.fin = true;
                }
                terminado = true;
                decodificador = None;
            }
            Err(e) => {
                compartido.cola().libres.push(cuadro);
                fallar(e);
                terminado = true;
                decodificador = None;
            }
        }
    }
}

/// El reloj de un video cuando lo lleva el sonido. El sonido dice por dónde va de a saltitos (cada
/// vez que entrega un tramo a la salida); entre uno y otro se sigue con el reloj corriente. Lo
/// que se guarda es la diferencia entre los dos, alisada: así un aviso que llega un poco antes o
/// un poco después no hace temblar la imagen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reloj {
    /// Posición del sonido menos hora corriente, en segundos.
    diferencia: Option<f64>,
}

impl Reloj {
    /// Empieza de nuevo (al saltar, al pausar, al cambiar de salida).
    pub fn olvidar(&mut self) {
        self.diferencia = None;
    }

    /// Con la posición que informa el sonido y la hora corriente, por dónde va el video.
    pub fn leer(&mut self, del_sonido: f64, ahora: f64) -> f64 {
        let medida = del_sonido - ahora;
        let d = match self.diferencia {
            // Una diferencia grande no es un temblor: el sonido saltó, o se detuvo.
            Some(d) if (medida - d).abs() < 0.12 => d + (medida - d) * 0.08,
            _ => medida,
        };
        self.diferencia = Some(d);
        ahora + d
    }
}
