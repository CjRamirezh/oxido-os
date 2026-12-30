//! El Wi-Fi de Óxido OS cuando corre directo sobre el kernel.
//!
//! El kernel trae el controlador del chip y sabe cifrar; todo lo demás lo hace un programa del
//! sistema. En otros Linux son `wpa_supplicant` y un cliente de DHCP; en Android, los suyos.
//! Aquí está hecho en estas capas:
//!
//! - `netlink.rs` y `nl80211.rs`: el idioma con que se le habla al Wi-Fi del kernel (buscar
//!   redes, conectarse, entregarle claves). `interfaz.rs`: encender la interfaz y ponerle
//!   dirección. `radio.rs` y `paquetes.rs`: los enchufes por donde va todo eso.
//! - `wpa.rs`: acordar las claves con una red WPA2 de clave compartida.
//! - `dhcp.rs`: pedirle a la red una dirección de internet.
//! - `hilo.rs`: el hilo que lo une: enciende, busca, se conecta y vuelve a conectarse.
//!
//! Las tres del medio no leen ni escriben nada (reciben mensajes y devuelven mensajes), así
//! que se prueban enteras sin chip ni red.
//!
//! **Qué redes.** Las de clave compartida WPA2 (las de las casas, también las mixtas con WPA3 o
//! con la primera WPA) y las abiertas. No las que solo aceptan WPA3, ni las de empresa (usuario
//! y clave por persona), ni WEP ni la primera WPA sola, que ya no protegen nada.
//!
//! **Lo que se cuida.** El equipo no se presenta con su dirección física de fábrica, sino con
//! una al azar que elige la primera vez (`direccion_privada`). A una red abierta no se entra sola, aunque ya se haya usado: cualquiera
//! puede levantar una con el mismo nombre. De una red no se guarda su clave sino la clave
//! maestra que sale de ella (sirve para esa red y ninguna otra), en un archivo que el puerto de
//! diagnóstico no entrega. Al pedir dirección el equipo no dice su nombre ni qué sistema es.

pub mod cortafuegos;
pub mod dhcp;
pub mod eco;
pub mod hora;
pub mod netlink;
pub mod nl80211;
pub mod wpa;

#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod hilo;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod interfaz;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod paquetes;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod radio;

pub use nl80211::Seguridad;
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Encendido {
    #[default]
    Apagado,
    Encendiendo,
    Listo,
    /// No se pudo, y por qué.
    Falla(String),
}

/// En qué va el intento de conectarse a una red.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etapa {
    /// Pidiéndole a la red que deje entrar.
    Entrando,
    /// Acordando las claves (aquí se nota una clave equivocada).
    Claves,
    /// Pidiendo una dirección de internet.
    Direccion,
}

impl Etapa {
    pub fn texto(self) -> &'static str {
        match self {
            Etapa::Entrando => "Conectando…",
            Etapa::Claves => "Comprobando la clave…",
            Etapa::Direccion => "Pidiendo dirección…",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Enlace {
    #[default]
    Suelta,
    Conectando(Etapa),
    Conectada,
}

/// Una red, como se le muestra a la persona.
#[derive(Clone, Debug, PartialEq)]
pub struct RedVista {
    pub nombre: String,
    /// De 0 a 4.
    pub barras: u8,
    pub seguridad: Seguridad,
    /// Ya se usó: se puede volver a conectar sin escribir la clave.
    pub guardada: bool,
    pub enlace: Enlace,
    /// Por qué no se pudo la última vez.
    pub aviso: Option<String>,
}

impl RedVista {
    /// ¿Sabe Óxido OS entrar a una red así?
    pub fn se_puede(&self) -> bool {
        matches!(self.seguridad, Seguridad::Abierta | Seguridad::Wpa2)
    }
}

/// La conexión en uso.
#[derive(Clone, Debug, PartialEq)]
pub struct Conexion {
    pub nombre: String,
    pub ip: Ipv4Addr,
    pub mascara: Ipv4Addr,
    pub puerta: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    /// La fuerza con que llega la red, en dBm.
    pub senal: Option<i32>,
    /// Megabits por segundo, hacia la red.
    pub velocidad: Option<f32>,
    /// En MHz.
    pub frecuencia: u32,
}

impl Conexion {
    pub fn barras(&self) -> u8 {
        match self.senal {
            Some(s) if s >= -55 => 4,
            Some(s) if s >= -67 => 3,
            Some(s) if s >= -78 => 2,
            Some(s) if s >= -88 => 1,
            Some(_) => 0,
            None => 3,
        }
    }

    pub fn banda(&self) -> &'static str {
        if self.frecuencia >= 5000 { "5 GHz" } else { "2,4 GHz" }
    }
}

/// Cómo está todo ahora, para la pantalla.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Vista {
    pub encendido: Encendido,
    pub buscando: bool,
    /// Las redes al alcance, la conectada primero y después de la más fuerte a la más débil.
    pub redes: Vec<RedVista>,
    pub conexion: Option<Conexion>,
    /// La dirección física con que el equipo se está presentando.
    pub fisica: Option<[u8; 6]>,
    /// La hora por la red: cuándo se preguntó por última vez (segundos desde 1970) y qué resultó;
    /// o por qué no se pudo la última vez.
    pub hora: Option<(i64, hora::Ajuste)>,
    pub hora_falla: Option<String>,
}

/// Lo que se le puede pedir.
#[derive(Clone, PartialEq)]
pub enum Pedido {
    /// Volver a intentarlo, si falló.
    Encender,
    /// (Lo manda el encargado cuando la persona lo desactiva.)
    Apagar,
    Buscar,
    /// Conectarse a esa red. Con clave si es la primera vez (o si cambió); sin ella, con la guardada.
    Conectar { nombre: String, clave: Option<String> },
    Desconectar,
    /// Olvidar una red guardada (y desconectarse, si es la que está en uso).
    Olvidar(String),
}

impl std::fmt::Debug for Pedido {
    // La clave no se muestra ni en los registros ni en las pruebas que fallan.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Pedido::Encender => write!(f, "Encender"),
            Pedido::Apagar => write!(f, "Apagar"),
            Pedido::Buscar => write!(f, "Buscar"),
            Pedido::Conectar { nombre, clave } => write!(f, "Conectar({nombre:?}, {})", if clave.is_some() { "con clave" } else { "sin clave" }),
            Pedido::Desconectar => write!(f, "Desconectar"),
            Pedido::Olvidar(n) => write!(f, "Olvidar({n:?})"),
        }
    }
}

/// El Wi-Fi visto desde la pantalla: lo que hay y lo que la persona pide. El que lo cumple es el
/// sistema de abajo (`directo/mod.rs`).
#[derive(Default)]
pub struct Wifi {
    /// Este equipo lo puede manejar Óxido OS.
    pub disponible: bool,
    /// La interfaz de red por la que va (`wlan0`).
    pub interfaz: Option<String>,
    pub vista: Vista,
    pub pedidos: Vec<Pedido>,
    /// La red para la que se está escribiendo la clave en Ajustes, y lo escrito.
    pub pidiendo_clave: Option<(String, String)>,
    /// Mostrar la clave mientras se escribe.
    pub ver_clave: bool,
    /// El campo de la clave acaba de abrirse: hay que ponerle el cursor (y con él, el teclado).
    pub enfocar_clave: bool,
    /// Cuándo pidió la pantalla de Ajustes la última búsqueda (segundos del sistema).
    pub ultima_busqueda: f64,
}

impl Wifi {
    pub fn pedir(&mut self, pedido: Pedido) {
        self.pedidos.push(pedido);
    }

    /// Cómo está, para el panel rápido. `quiere`: la persona lo tiene activado.
    pub fn en_una_palabra(&self, quiere: bool) -> String {
        match (&self.vista.encendido, &self.vista.conexion) {
            (Encendido::Falla(_), _) if quiere => "No partió".into(),
            (Encendido::Apagado, _) if !quiere => "Desactivado".into(),
            (Encendido::Listo, Some(c)) if quiere => c.nombre.clone(),
            (Encendido::Listo, None) if quiere => match self.vista.redes.iter().find(|r| matches!(r.enlace, Enlace::Conectando(_))) {
                Some(_) => "Conectando…".into(),
                None => "Sin conexión".into(),
            },
            _ if quiere => "Encendiendo…".into(),
            _ => "Apagando…".into(),
        }
    }
}

// ---------- Las redes guardadas ----------

/// El archivo donde quedan, en la carpeta de datos. Lo que guarda abre las redes de la persona:
/// el puerto de diagnóstico no lo entrega.
pub const ARCHIVO: &str = "wifi.json";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Guardada {
    pub nombre: String,
    /// La clave maestra de la red (no la clave que escribió la persona), en hexadecimal. Sin
    /// ella, la red es abierta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maestra: Option<String>,
}

impl std::fmt::Debug for Guardada {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Guardada({:?}, {})", self.nombre, if self.maestra.is_some() { "con clave" } else { "abierta" })
    }
}

impl Guardada {
    pub fn con_clave(nombre: &str, maestra: &[u8; 32]) -> Guardada {
        Guardada { nombre: nombre.to_string(), maestra: Some(maestra.iter().map(|b| format!("{b:02x}")).collect()) }
    }

    pub fn abierta(nombre: &str) -> Guardada {
        Guardada { nombre: nombre.to_string(), maestra: None }
    }

    /// La clave maestra, si la red tiene una y está bien escrita.
    pub fn clave_maestra(&self) -> Option<[u8; 32]> {
        let texto = self.maestra.as_ref()?;
        if texto.len() != 64 {
            return None;
        }
        let mut k = [0u8; 32];
        for (i, par) in texto.as_bytes().chunks(2).enumerate() {
            k[i] = u8::from_str_radix(std::str::from_utf8(par).ok()?, 16).ok()?;
        }
        Some(k)
    }
}

/// Las guardadas, la usada más recientemente primero.
pub fn leer_guardadas(datos: &Path) -> Vec<Guardada> {
    let Ok(texto) = std::fs::read(datos.join(ARCHIVO)) else { return Vec::new() };
    serde_json::from_slice(&texto).unwrap_or_else(|e| {
        crate::plataforma::registrar(&format!("wifi: la lista de redes guardadas no se entiende ({e}); se parte de cero"));
        Vec::new()
    })
}

pub fn escribir_guardadas(datos: &Path, guardadas: &[Guardada]) -> std::io::Result<()> {
    let ruta = datos.join(ARCHIVO);
    let texto = serde_json::to_vec(guardadas).map_err(std::io::Error::other)?;
    let nuevo = ruta.with_extension("json.nuevo");
    #[cfg(unix)]
    {
        // Las claves, solo para el dueño (el archivo se crea ya así; escribirlo no lo cambia).
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&nuevo)?;
    }
    crate::memoria::escribir_seguro(&nuevo, &ruta, &texto)
}

/// El archivo con la dirección física con que el equipo se presenta a las redes.
pub const ARCHIVO_DE_DIRECCION: &str = "wifi-direccion";

/// La dirección física del equipo para el Wi-Fi: no la de fábrica, sino una al azar que se elige
/// la primera vez y se guarda. `azar`: seis bytes al azar, para cuando hay que elegirla.
///
/// La de fábrica identifica al aparato para siempre y sale por el aire en cada búsqueda de
/// redes. Esta es propia de la instalación: borrando el archivo, el equipo pasa a ser otro.
pub fn direccion_privada(datos: &Path, azar: [u8; 6]) -> [u8; 6] {
    let ruta = datos.join(ARCHIVO_DE_DIRECCION);
    let guardada = std::fs::read_to_string(&ruta).ok().and_then(|t| {
        let pares: Vec<u8> = t.trim().split(':').filter(|p| p.len() == 2).filter_map(|p| u8::from_str_radix(p, 16).ok()).collect();
        <[u8; 6]>::try_from(pares).ok()
    });
    // Una dirección «de uso local» (no asignada por un fabricante) y de un solo equipo.
    let valida = |d: &[u8; 6]| d[0] & 0x03 == 0x02 && d[1..] != [0; 5];
    if let Some(d) = guardada.filter(valida) {
        return d;
    }
    let mut d = azar;
    d[0] = (d[0] & 0xfc) | 0x02;
    if d[1..] == [0; 5] {
        d[5] = 1;
    }
    let texto: Vec<String> = d.iter().map(|b| format!("{b:02x}")).collect();
    if let Err(e) = std::fs::write(&ruta, texto.join(":")) {
        crate::plataforma::registrar(&format!("wifi: no se pudo guardar la dirección física propia: {e}"));
    }
    d
}

/// Deja una red al principio de la lista (recién usada), reemplazando la que hubiera con ese nombre.
pub fn recordar(guardadas: &mut Vec<Guardada>, red: Guardada) {
    guardadas.retain(|g| g.nombre != red.nombre);
    guardadas.insert(0, red);
}
