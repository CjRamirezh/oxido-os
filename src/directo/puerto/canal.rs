//! Los dos caminos por los que puede viajar el puerto de diagnóstico:
//!
//! - **USB**, en un equipo real: Óxido OS le pide al kernel presentarse ante el PC como un
//!   dispositivo con una interfaz «ADB» (la que busca la herramienta `adb`) y conversa por sus
//!   dos tuberías. Es la parte «gadget» del kernel con FunctionFS: el mismo camino que usan
//!   Android y TWRP, sin ninguno de los dos.
//! - **Un puerto serie**, en el emulador (o en un equipo con uno): los mismos mensajes, por un
//!   dispositivo como `/dev/ttyS1`.

use super::adb::{Canal, Mensaje, A_CNXN, MAX_DATOS};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ---------- Puerto serie ----------

pub struct CanalSerie {
    archivo: File,
}

/// Abre un puerto serie en «crudo»: que el kernel entregue cada byte tal cual, sin eco ni
/// traducciones.
pub fn abrir_serie(ruta: &str) -> io::Result<File> {
    let archivo = OpenOptions::new().read(true).write(true).open(ruta).map_err(|e| io::Error::new(e.kind(), format!("{ruta}: {e}")))?;
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(archivo.as_raw_fd(), &mut t) == 0 {
            libc::cfmakeraw(&mut t);
            libc::cfsetspeed(&mut t, libc::B115200);
            t.c_cc[libc::VMIN] = 1;
            t.c_cc[libc::VTIME] = 0;
            libc::tcsetattr(archivo.as_raw_fd(), libc::TCSANOW, &t);
        }
    }
    Ok(archivo)
}

impl CanalSerie {
    pub fn abrir(ruta: &str) -> io::Result<CanalSerie> {
        Ok(CanalSerie { archivo: abrir_serie(ruta)? })
    }
}

impl Canal for CanalSerie {
    fn leer(&mut self, destino: &mut [u8]) -> io::Result<()> {
        self.archivo.read_exact(destino)
    }

    fn escribir(&mut self, datos: &[u8]) -> io::Result<()> {
        self.archivo.write_all(datos)
    }
}

/// En un canal sin principio ni fin (un puerto serie) se puede caer en medio de un mensaje:
/// si el PC se fue y volvió, hay basura antes de su saludo. Esto descarta bytes hasta
/// encontrar un saludo (`CNXN`) bien formado y lo devuelve.
pub fn buscar_saludo(canal: &mut dyn Canal) -> io::Result<Mensaje> {
    let mut c = [0u8; 24];
    canal.leer(&mut c)?;
    loop {
        let n = |i: usize| u32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap());
        if n(0) == A_CNXN && n(5) == A_CNXN ^ 0xFFFF_FFFF && (n(3) as usize) <= MAX_DATOS {
            let mut datos = vec![0u8; n(3) as usize];
            canal.leer(&mut datos)?;
            return Ok(Mensaje { orden: A_CNXN, arg0: n(1), arg1: n(2), datos });
        }
        // Se corre un byte y se prueba de nuevo.
        c.copy_within(1.., 0);
        canal.leer(&mut c[23..])?;
    }
}

// ---------- USB ----------

pub use crate::directo::usb::IdentidadUsb;
use crate::directo::usb::{self, Extremos, Interfaz};

/// La descripción de la interfaz que se le entrega al kernel: una interfaz «ADB» (clase 0xFF,
/// subclase 0x42, protocolo 1) con dos tuberías de datos, una de ida y una de vuelta, descrita
/// para las tres velocidades de USB. El formato es el de `linux/usb/functionfs.h`, versión 2.
pub fn descriptores() -> Vec<u8> {
    let interfaz: [u8; 9] = [9, 4, 0, 0, 2, 0xFF, 0x42, 0x01, 1];
    // Tubería: largo, tipo, dirección (1 = del PC al equipo; 0x82 = del equipo al PC), «bulk», tamaño de paquete.
    let tuberia = |direccion: u8, paquete: u16| -> [u8; 7] { [7, 5, direccion, 2, paquete as u8, (paquete >> 8) as u8, 0] };
    // Lo que USB 3 pide después de cada tubería.
    let acompanante: [u8; 6] = [6, 0x30, 0, 0, 0, 0];
    let lenta = [&interfaz[..], &tuberia(0x01, 64), &tuberia(0x82, 64)].concat();
    let rapida = [&interfaz[..], &tuberia(0x01, 512), &tuberia(0x82, 512)].concat();
    let super_rapida = [&interfaz[..], &tuberia(0x01, 1024), &acompanante, &tuberia(0x82, 1024), &acompanante].concat();
    let mut d = Vec::new();
    let cuerpo = [&3u32.to_le_bytes()[..], &3u32.to_le_bytes(), &5u32.to_le_bytes(), &lenta, &rapida, &super_rapida].concat();
    d.extend_from_slice(&3u32.to_le_bytes()); // la marca de «descriptores, versión 2»
    d.extend_from_slice(&((12 + cuerpo.len()) as u32).to_le_bytes());
    d.extend_from_slice(&7u32.to_le_bytes()); // trae las tres velocidades
    d.extend_from_slice(&cuerpo);
    d
}

/// Los textos de una interfaz (uno, en inglés de EE. UU., como espera USB).
pub fn textos_de(nombre: &str) -> Vec<u8> {
    let nombre = [nombre.as_bytes(), &[0]].concat();
    let mut t = Vec::new();
    t.extend_from_slice(&2u32.to_le_bytes()); // la marca de «textos»
    t.extend_from_slice(&((16 + 2 + nombre.len()) as u32).to_le_bytes());
    t.extend_from_slice(&1u32.to_le_bytes()); // un texto
    t.extend_from_slice(&1u32.to_le_bytes()); // en un idioma
    t.extend_from_slice(&0x0409u16.to_le_bytes());
    t.extend_from_slice(&nombre);
    t
}

pub fn textos() -> Vec<u8> {
    textos_de("ADB Interface")
}

pub struct CanalUsb {
    extremos: Arc<Extremos>,
    /// ¿Hay un PC al otro lado del cable?
    pub enchufado: Arc<AtomicBool>,
}

/// El hilo que escucha el control de la interfaz se lanza una sola vez: la interfaz, una vez
/// preparada, vive lo que viva el programa (ver `usb.rs`).
static ENCHUFADO: std::sync::Mutex<Option<Arc<AtomicBool>>> = std::sync::Mutex::new(None);

impl CanalUsb {
    /// Prepara el USB del equipo y lo anuncia con el puerto de diagnóstico. No espera a que
    /// haya un PC.
    pub fn abrir(id: &IdentidadUsb) -> io::Result<CanalUsb> {
        let extremos = usb::preparar(id, Interfaz::Diagnostico, &descriptores(), &textos())?;
        let enchufado = {
            let mut guardado = ENCHUFADO.lock().map_err(|_| io::Error::other("el control del USB quedó a medio abrir"))?;
            match guardado.as_ref() {
                Some(e) => e.clone(),
                None => {
                    // El kernel va contando por el control lo que pasa con el cable: hay que leerlo.
                    let enchufado = Arc::new(AtomicBool::new(false));
                    let (control, aviso) = (extremos.clone(), enchufado.clone());
                    std::thread::Builder::new().name("usb-control".into()).spawn(move || {
                        let mut leido = [0u8; usb::LARGO_DEL_AVISO];
                        while (&control.control).read_exact(&mut leido).is_ok() {
                            match leido[8] {
                                usb::AVISO_ACTIVADA => aviso.store(true, Ordering::Relaxed),
                                usb::AVISO_RETIRADA | usb::AVISO_SOLTADA => aviso.store(false, Ordering::Relaxed),
                                _ => {}
                            }
                        }
                    })?;
                    *guardado = Some(enchufado.clone());
                    enchufado
                }
            }
        };
        usb::ofrecer(Interfaz::Diagnostico, true)?;
        Ok(CanalUsb { extremos, enchufado })
    }
}

impl Drop for CanalUsb {
    fn drop(&mut self) {
        // Puerta cerrada: el equipo deja de ofrecer el puerto. (Sus archivos quedan abiertos.)
        let _ = usb::ofrecer(Interfaz::Diagnostico, false);
    }
}

/// De a cuánto se lee y se escribe en las tuberías (un múltiplo del paquete más grande).
const TROZO: usize = 16 * 1024;

impl Canal for CanalUsb {
    fn leer(&mut self, destino: &mut [u8]) -> io::Result<()> {
        // Cada envío del PC se lee con el largo exacto que anunció: en este kernel, pedir
        // menos que lo que viene lo bota. Los envíos largos se leen por trozos.
        let mut leido = 0;
        let mut vacios = 0;
        while leido < destino.len() {
            let hasta = (leido + TROZO).min(destino.len());
            match (&self.extremos.del_pc).read(&mut destino[leido..hasta]) {
                // Un envío vacío no es un corte: `adb` manda uno detrás de cada envío cuyo
                // largo es múltiplo exacto del paquete (512 bytes), para marcar su fin. No trae
                // nada: se sigue leyendo. (Si no para de llegar vacío, algo anda mal.)
                Ok(0) => {
                    vacios += 1;
                    if vacios > 1000 {
                        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "el PC solo manda envíos vacíos"));
                    }
                }
                Ok(n) => {
                    leido += n;
                    vacios = 0;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn escribir(&mut self, datos: &[u8]) -> io::Result<()> {
        for trozo in datos.chunks(TROZO) {
            (&self.extremos.al_pc).write_all(trozo)?;
        }
        Ok(())
    }
}
