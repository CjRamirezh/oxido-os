//! El Bluetooth de Óxido OS cuando corre directo sobre el kernel.
//!
//! El chip solo sabe de radio: busca, llama y pasa paquetes. Todo lo demás —emparejar, abrir
//! canales, acordar cómo va la música y mandarla a su ritmo— lo hace un programa del sistema.
//! En Linux suele ser BlueZ, con ayuda del kernel; en Android, el suyo. El kernel de la tablet no
//! trae la parte que BlueZ necesita, así que aquí está hecho todo, en estas capas:
//!
//! - `hci.rs`: el idioma del chip (órdenes, avisos y datos).
//! - `pila.rs`: las conexiones, el emparejamiento y los canales (L2CAP). No toca el chip ni mira
//!   el reloj: recibe paquetes y la hora, y deja paquetes por mandar. Así se prueba sin chip.
//! - `avdtp.rs` y `sbc.rs`: la música. `mando.rs`: los botones del audífono. `sdp.rs`: la ficha con
//!   lo que ofrece este equipo.
//! - `hilo.rs`: abre el chip y le da cuerda a lo anterior en su propio hilo.
//!
//! **A quién se le abre la puerta.** El equipo no se anuncia a nadie (no aparece cuando otros
//! buscan). Solo empareja cuando la persona toca un aparato de la lista; un pedido que venga de
//! afuera se rechaza. Solo contesta llamadas de aparatos ya emparejados. Y no abre ningún canal,
//! salvo la ficha de servicios, hasta que la conexión está cifrada con una clave de largo sano.

pub mod avdtp;
pub mod hci;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod hilo;
pub mod mando;
pub mod pila;
pub mod sbc;
pub mod sdp;

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// La dirección de un aparato: seis números, en el orden en que viajan (al revés de como se leen).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Direccion(pub [u8; 6]);

impl std::fmt::Display for Direccion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let d = self.0;
        write!(f, "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}", d[5], d[4], d[3], d[2], d[1], d[0])
    }
}

impl std::fmt::Debug for Direccion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

impl std::str::FromStr for Direccion {
    type Err = String;
    fn from_str(texto: &str) -> Result<Self, String> {
        let partes: Vec<u8> = texto.trim().split(':').filter(|p| p.len() == 2).filter_map(|p| u8::from_str_radix(p, 16).ok()).collect();
        let mut d: [u8; 6] = partes.try_into().map_err(|_| format!("«{texto}» no es una dirección (son seis pares, como 12:34:56:78:9A:BC)"))?;
        d.reverse();
        Ok(Direccion(d))
    }
}

impl TryFrom<String> for Direccion {
    type Error = String;
    fn try_from(t: String) -> Result<Self, String> {
        t.parse()
    }
}

impl From<Direccion> for String {
    fn from(d: Direccion) -> String {
        d.to_string()
    }
}

impl Direccion {
    /// Para el registro: lo justo para distinguirlo, sin dejar escrita la dirección entera.
    pub fn corta(&self) -> String {
        format!("…{:02X}:{:02X}", self.0[1], self.0[0])
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Encendido {
    #[default]
    Apagado,
    Encendiendo,
    Listo,
    /// No se pudo, y por qué.
    Falla(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enlace {
    Suelto,
    Conectando,
    /// Conectado, pero sin un canal para la música.
    Conectado,
    /// Conectado y listo para recibir la música.
    Sonido,
}

/// Un aparato, como se le muestra a la persona.
#[derive(Clone, Debug, PartialEq)]
pub struct Aparato {
    pub direccion: Direccion,
    pub nombre: String,
    pub clase: u32,
    /// Ya está emparejado: se puede volver a conectar sin preguntar.
    pub guardado: bool,
    pub enlace: Enlace,
    /// Por qué no se pudo la última vez.
    pub aviso: Option<String>,
}

/// Algo que solo la persona puede contestar mientras se empareja.
#[derive(Clone, Debug, PartialEq)]
pub struct Pregunta {
    pub direccion: Direccion,
    pub nombre: String,
    /// El número que muestran (o deberían mostrar) los dos.
    pub codigo: u32,
    /// `true`: hay que escribir ese número en el otro aparato. `false`: hay que decir si es el mismo.
    pub escribirlo: bool,
}

/// Cómo está todo ahora, para la pantalla.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Vista {
    pub encendido: Encendido,
    pub buscando: bool,
    pub aparatos: Vec<Aparato>,
    pub pregunta: Option<Pregunta>,
    /// El volumen del aparato por donde sale la música, de 0 a 127, si se deja manejar desde aquí.
    pub volumen: Option<u8>,
}

impl Vista {
    /// El aparato por donde puede salir la música.
    pub fn con_sonido(&self) -> Option<&Aparato> {
        self.aparatos.iter().find(|a| a.enlace == Enlace::Sonido)
    }
}

/// Mantiene iguales el volumen de la tablet y el del aparato, cambie el que cambie.
#[derive(Default)]
pub struct VolumenComun {
    /// Lo último que dijo el aparato.
    suyo: Option<u8>,
    /// Lo último en que estuvieron de acuerdo.
    acordado: Option<u8>,
    /// Cuándo se le mandó un volumen por última vez.
    mandado: f64,
}

/// Qué hay que hacer para que queden iguales.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cuadre {
    Nada,
    /// Mandárselo al aparato.
    Mandar(u8),
    /// Tomar el del aparato. `avisar`: lo cambió alguien, con sus botones.
    Tomar { volumen: f32, avisar: bool },
}

impl VolumenComun {
    /// `suyo`: el del aparato, si se deja manejar. `mio`: el que muestra la tablet, de 0 a 1.
    pub fn cuadrar(&mut self, suyo: Option<u8>, mio: f32, ahora: f64) -> Cuadre {
        let antes = std::mem::replace(&mut self.suyo, suyo);
        let Some(v) = suyo else {
            self.acordado = None;
            return Cuadre::Nada;
        };
        // Al conectarse manda el aparato: así nada suena de golpe más fuerte de como estaba.
        // Después, el último que cambió. (Recién mandado uno, lo que cuente el aparato puede ser de
        // antes, o el mismo redondeado a sus pasos: no se le hace caso, o el control saltaría.)
        let nuevo = antes.is_none() || antes != suyo && self.acordado != suyo && ahora - self.mandado > 0.5;
        if nuevo {
            self.acordado = suyo;
            return Cuadre::Tomar { volumen: v as f32 / 127.0, avisar: antes.is_some() };
        }
        let mio = (mio * 127.0).round() as u8;
        if self.acordado != Some(mio) {
            (self.acordado, self.mandado) = (Some(mio), ahora);
            return Cuadre::Mandar(mio);
        }
        Cuadre::Nada
    }
}

/// Lo que se le puede pedir.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pedido {
    /// Volver a intentarlo, si falló.
    Encender,
    /// (Lo manda el encargado cuando la persona lo desactiva.)
    Apagar,
    Buscar,
    DejarDeBuscar,
    /// Emparejar si hace falta, y conectar.
    Conectar(Direccion),
    Desconectar(Direccion),
    Olvidar(Direccion),
    /// La respuesta a la pregunta en pantalla.
    Contestar(bool),
    /// Si hay música sonando, para que el audífono lo sepa: sus botones dependen de eso. (Lo
    /// manda el encargado; la pantalla no lo necesita.)
    Sonando(bool),
    /// Fijarle el volumen al aparato, de 0 a 127.
    Volumen(u8),
}

/// Un botón del audífono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boton {
    Tocar,
    Pausar,
    Alternar,
    Siguiente,
    Anterior,
    Subir,
    Bajar,
}

/// El Bluetooth visto desde la pantalla: lo que hay y lo que la persona pide. El que lo cumple
/// es el sistema de abajo (`directo/mod.rs`).
#[derive(Default)]
pub struct Bluetooth {
    /// Este equipo lo puede manejar Óxido OS.
    pub disponible: bool,
    pub vista: Vista,
    pub pedidos: Vec<Pedido>,
}

impl Bluetooth {
    pub fn pedir(&mut self, pedido: Pedido) {
        self.pedidos.push(pedido);
    }

    /// Cómo está, para el panel rápido. `quiere`: la persona lo tiene activado.
    pub fn en_una_palabra(&self, quiere: bool) -> &'static str {
        match &self.vista.encendido {
            Encendido::Falla(_) if quiere => "No partió",
            Encendido::Apagado if !quiere => "Desactivado",
            Encendido::Listo if quiere && self.vista.con_sonido().is_some() => "Conectado",
            Encendido::Listo if quiere => "Activado",
            _ if quiere => "Encendiendo…",
            _ => "Apagando…",
        }
    }
}

// ---------- Los aparatos emparejados ----------

/// El archivo donde quedan, en la carpeta de datos. Las claves que guarda abren la conexión: el
/// puerto de diagnóstico no lo entrega.
pub const ARCHIVO: &str = "bluetooth.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guardado {
    pub direccion: Direccion,
    pub nombre: String,
    pub clase: u32,
    pub clave: [u8; 16],
    pub tipo_de_clave: u8,
}

/// Los emparejados, el usado más recientemente primero.
pub fn leer_guardados(datos: &Path) -> Vec<Guardado> {
    let Ok(texto) = std::fs::read(datos.join(ARCHIVO)) else { return Vec::new() };
    serde_json::from_slice(&texto).unwrap_or_else(|e| {
        crate::plataforma::registrar(&format!("bluetooth: la lista de emparejados no se entiende ({e}); se parte de cero"));
        Vec::new()
    })
}

pub fn escribir_guardados(datos: &Path, guardados: &[Guardado]) -> std::io::Result<()> {
    let ruta: PathBuf = datos.join(ARCHIVO);
    let texto = serde_json::to_vec(guardados).map_err(std::io::Error::other)?;
    let nuevo = ruta.with_extension("json.nuevo");
    #[cfg(unix)]
    {
        // Las claves, solo para el dueño (el archivo se crea ya así; escribirlo no lo cambia).
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&nuevo)?;
    }
    crate::memoria::escribir_seguro(&nuevo, &ruta, &texto)
}

// ---------- El tubo por donde pasa la música ----------

/// Entre el hilo de sonido, que decodifica la canción, y el de Bluetooth, que la comprime y la
/// manda. Guarda poco (un par de décimas de segundo): lleno, quien escribe espera, y así la
/// canción avanza al ritmo en que de verdad se manda.
#[derive(Default)]
pub struct Tubo {
    dentro: Mutex<Dentro>,
    cambio: Condvar,
}

#[derive(Default)]
struct Dentro {
    /// Hay un audífono al otro lado, y a esta frecuencia. `None` = no hay por dónde mandar.
    frecuencia: Option<u32>,
    muestras: VecDeque<i16>,
}

/// Cuánto guarda, en cuadros (una muestra por canal).
const CABEN: usize = 8192;

impl Tubo {
    fn mirar(&self) -> std::sync::MutexGuard<'_, Dentro> {
        self.dentro.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A qué frecuencia espera la música, si hay a quién mandársela.
    pub fn frecuencia(&self) -> Option<u32> {
        self.mirar().frecuencia
    }

    /// Lo abre o lo cierra. Al cambiar, lo que tuviera adentro se bota.
    pub fn fijar(&self, frecuencia: Option<u32>) {
        let mut d = self.mirar();
        if d.frecuencia != frecuencia {
            d.frecuencia = frecuencia;
            d.muestras.clear();
            self.cambio.notify_all();
        }
    }

    /// Mete muestras (intercaladas, dos canales), esperando mientras no quepan. Falla si el
    /// audífono se fue o dejó de recibir.
    pub fn escribir(&self, muestras: &[i16]) -> Result<(), String> {
        const PACIENCIA: Duration = Duration::from_secs(4);
        let mut d = self.mirar();
        for trozo in muestras.chunks(1024) {
            let limite = Instant::now() + PACIENCIA;
            while d.frecuencia.is_some() && d.muestras.len() + trozo.len() > CABEN * 2 {
                let falta = limite.saturating_duration_since(Instant::now());
                if falta.is_zero() {
                    return Err("el audífono Bluetooth dejó de recibir".into());
                }
                d = self.cambio.wait_timeout(d, falta).unwrap_or_else(|e| e.into_inner()).0;
            }
            if d.frecuencia.is_none() {
                return Err("el audífono Bluetooth se desconectó".into());
            }
            d.muestras.extend(trozo);
        }
        Ok(())
    }

    /// Saca `destino.len()` muestras. `false` si todavía no hay tantas (y no saca ninguna).
    pub fn sacar(&self, destino: &mut [i16]) -> bool {
        let mut d = self.mirar();
        if d.muestras.len() < destino.len() {
            return false;
        }
        let n = destino.len();
        for (a, b) in destino.iter_mut().zip(d.muestras.drain(..n)) {
            *a = b;
        }
        self.cambio.notify_all();
        true
    }

    /// Cuántos cuadros esperan adentro.
    pub fn quedan(&self) -> usize {
        self.mirar().muestras.len() / 2
    }

    /// Bota lo que haya: la canción se pausó o cambió.
    pub fn botar(&self) {
        self.mirar().muestras.clear();
        self.cambio.notify_all();
    }

    /// Espera a que salga lo que queda (el final de una canción), un momento como mucho.
    pub fn vaciar(&self) {
        let limite = Instant::now() + Duration::from_millis(600);
        let mut d = self.mirar();
        while !d.muestras.is_empty() && d.frecuencia.is_some() {
            let falta = limite.saturating_duration_since(Instant::now());
            if falta.is_zero() {
                return;
            }
            d = self.cambio.wait_timeout(d, falta).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

/// El tubo del sistema: hay uno solo, como hay un solo mezclador.
pub fn tubo() -> &'static Arc<Tubo> {
    static TUBO: OnceLock<Arc<Tubo>> = OnceLock::new();
    TUBO.get_or_init(Default::default)
}
