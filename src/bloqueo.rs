//! El PIN de la pantalla de bloqueo. Es opcional: sin él, la tablet se abre deslizando.
//!
//! Qué cuida: que quien tome la tablet encendida o la encienda no entre, ni por la pantalla ni
//! por el cable USB (el puerto de diagnóstico, mientras está bloqueada, no deja hacer más que
//! lo que puede hacer con el dedo quien la tiene en la mano; ver `directo/puerto/ordenes.rs`).
//!
//! Qué no cuida: los datos no van cifrados. Quien arranque el equipo en su recuperación puede
//! leerlos y puede borrar el PIN, que es también la salida para quien lo olvida
//! (`scripts/sistema.sh pin quitar`).
//!
//! Cómo se guarda: nunca el PIN, sino el resultado de una cuenta lenta a propósito (Argon2id) con
//! una sal al azar, en `bloqueo.json`. Un PIN de cuatro números tiene solo diez mil
//! posibilidades, así que lo que de verdad lo defiende en la pantalla es la espera entre
//! intentos. Cada intento se anota en disco antes de comprobarlo: apagar la tablet no lo borra.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const LARGO_MINIMO: usize = 4;
pub const LARGO_MAXIMO: usize = 12;

/// Cuántos intentos se pueden errar antes de que haya que esperar.
const SIN_ESPERA: u32 = 5;

/// El nombre del archivo dentro de la carpeta de datos.
pub const ARCHIVO: &str = "bloqueo.json";

/// Lo que cuesta cada cuenta: memoria (KiB), vueltas e hilos. Es lo que recomienda OWASP para
/// Argon2id. Va guardado con el PIN, para poder subirlo sin invalidar los que ya existen.
const COSTO: (u32, u32, u32) = (19 * 1024, 2, 1);

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Guardado {
    version: u32,
    memoria_kib: u32,
    vueltas: u32,
    hilos: u32,
    sal: Vec<u8>,
    resumen: Vec<u8>,
    /// Intentos errados seguidos.
    fallos: u32,
}

/// Qué pasó con un intento.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intento {
    Bien,
    Mal,
    /// Hay que esperar estos segundos antes de volver a intentar. El PIN no se comprobó.
    Espera(f64),
}

enum Estado {
    SinPin,
    ConPin(Guardado),
    /// Hay un archivo pero no se entiende. No se abre: sería abrir por un error de disco.
    Ilegible,
}

pub struct Bloqueo {
    ruta: PathBuf,
    estado: Estado,
    /// Desde cuándo corre la espera en curso (la hora del sistema de dibujo). `None` = todavía
    /// no se mira: al encender, una espera que quedó pendiente parte de nuevo.
    desde: Option<f64>,
}

/// ¿Sirve como PIN? Solo números, ni muy corto ni muy largo.
pub fn es_valido(pin: &str) -> bool {
    (LARGO_MINIMO..=LARGO_MAXIMO).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Cuánto hay que esperar después de tantos errores seguidos, en segundos.
pub fn espera_tras(fallos: u32) -> f64 {
    match fallos {
        0..SIN_ESPERA => 0.0,
        5 => 30.0,
        6 => 60.0,
        7 => 5.0 * 60.0,
        8 => 15.0 * 60.0,
        _ => 60.0 * 60.0,
    }
}

/// La espera, dicha en palabras.
pub fn en_palabras(segundos: f64) -> String {
    let s = segundos.ceil().max(1.0) as u64;
    match s {
        1 => "1 segundo".to_string(),
        2..=90 => format!("{s} segundos"),
        _ => format!("{} minutos", s.div_ceil(60)),
    }
}

fn resumir(pin: &str, sal: &[u8], (memoria, vueltas, hilos): (u32, u32, u32)) -> Result<Vec<u8>, String> {
    let parametros = argon2::Params::new(memoria, vueltas, hilos, Some(32)).map_err(|e| e.to_string())?;
    let mut resumen = vec![0u8; 32];
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, parametros)
        .hash_password_into(pin.as_bytes(), sal, &mut resumen)
        .map_err(|e| e.to_string())?;
    Ok(resumen)
}

/// Compara sin detenerse en la primera diferencia: lo que tarda no dice cuánto calza.
fn iguales(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |junto, (x, y)| junto | (x ^ y)) == 0
}

impl Bloqueo {
    /// Lee si hay un PIN puesto en esa carpeta de datos.
    pub fn leer(datos: &Path) -> Bloqueo {
        let ruta = datos.join(ARCHIVO);
        let estado = match std::fs::read(&ruta) {
            Ok(bytes) => match serde_json::from_slice::<Guardado>(&bytes) {
                Ok(g) if g.version == 1 => Estado::ConPin(g),
                _ => Estado::Ilegible,
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Estado::SinPin,
            // La carpeta de datos puede no ser una carpeta (en las pruebas): ahí no hay PIN.
            Err(e) if e.kind() == std::io::ErrorKind::NotADirectory => Estado::SinPin,
            Err(_) => Estado::Ilegible,
        };
        if matches!(estado, Estado::Ilegible) {
            crate::plataforma::registrar("bloqueo: el archivo del PIN no se entiende; la tablet queda bloqueada (se quita desde la recuperación)");
        }
        Bloqueo { ruta, estado, desde: None }
    }

    pub fn hay_pin(&self) -> bool {
        !matches!(self.estado, Estado::SinPin)
    }

    /// Hay un PIN guardado que no se puede leer: ninguno va a servir.
    pub fn ilegible(&self) -> bool {
        matches!(self.estado, Estado::Ilegible)
    }

    /// Cuántos segundos faltan para poder intentar de nuevo (0 = ya se puede).
    pub fn falta(&mut self, ahora: f64) -> f64 {
        let Estado::ConPin(g) = &self.estado else { return 0.0 };
        let espera = espera_tras(g.fallos);
        if espera == 0.0 {
            return 0.0;
        }
        (espera - (ahora - *self.desde.get_or_insert(ahora))).max(0.0)
    }

    /// Prueba un PIN.
    pub fn probar(&mut self, pin: &str, ahora: f64) -> Intento {
        let falta = self.falta(ahora);
        if falta > 0.0 {
            return Intento::Espera(falta);
        }
        let mut g = match &self.estado {
            Estado::SinPin => return Intento::Bien,
            Estado::Ilegible => return Intento::Mal,
            Estado::ConPin(g) => g.clone(),
        };
        // Lo que ni siquiera puede ser un PIN no gasta un intento.
        if !es_valido(pin) {
            return Intento::Mal;
        }
        // Primero se anota como errado y recién después se comprueba. Al revés, bastaría cortar
        // la energía a tiempo para tener intentos gratis.
        g.fallos = g.fallos.saturating_add(1);
        self.desde = Some(ahora);
        self.guardar(g.clone());
        let calza = resumir(pin, &g.sal, (g.memoria_kib, g.vueltas, g.hilos)).is_ok_and(|r| iguales(&r, &g.resumen));
        if !calza {
            return Intento::Mal;
        }
        g.fallos = 0;
        self.desde = None;
        self.guardar(g);
        Intento::Bien
    }

    /// Pone un PIN, o cambia el que había. Quien llama ya comprobó el anterior.
    pub fn poner(&mut self, pin: &str) -> Result<(), String> {
        if !es_valido(pin) {
            return Err(format!("El PIN lleva entre {LARGO_MINIMO} y {LARGO_MAXIMO} números"));
        }
        let mut sal = vec![0u8; 16];
        getrandom::fill(&mut sal).map_err(|e| format!("no hay de dónde sacar números al azar ({e})"))?;
        let resumen = resumir(pin, &sal, COSTO)?;
        let g = Guardado { version: 1, memoria_kib: COSTO.0, vueltas: COSTO.1, hilos: COSTO.2, sal, resumen, fallos: 0 };
        // Si no quedó en el disco no se da por puesto: la persona creería que está protegida.
        self.escribir(&g).map_err(|e| format!("no se pudo guardar ({e})"))?;
        self.estado = Estado::ConPin(g);
        self.desde = None;
        Ok(())
    }

    /// Saca el PIN: la tablet vuelve a abrirse deslizando.
    pub fn quitar(&mut self) -> Result<(), String> {
        match std::fs::remove_file(&self.ruta) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("no se pudo quitar ({e})")),
            _ => {
                self.estado = Estado::SinPin;
                self.desde = None;
                Ok(())
            }
        }
    }

    /// Anota el estado. Si el disco falla, la cuenta de intentos sigue valiendo en memoria.
    fn guardar(&mut self, g: Guardado) {
        if let Err(e) = self.escribir(&g) {
            crate::plataforma::registrar(&format!("bloqueo: no se pudo anotar el intento: {e}"));
        }
        self.estado = Estado::ConPin(g);
    }

    fn escribir(&self, g: &Guardado) -> std::io::Result<()> {
        if let Some(carpeta) = self.ruta.parent() {
            std::fs::create_dir_all(carpeta)?;
        }
        let texto = serde_json::to_vec(g).map_err(std::io::Error::other)?;
        crate::memoria::escribir_seguro(&self.ruta.with_extension("json.nuevo"), &self.ruta, &texto)
    }
}
