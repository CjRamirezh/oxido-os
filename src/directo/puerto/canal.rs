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
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn en(paso: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("al {paso}: {e}"))
}

// ---------- Puerto serie ----------

pub struct CanalSerie {
    archivo: File,
}

impl CanalSerie {
    pub fn abrir(ruta: &str) -> io::Result<CanalSerie> {
        let archivo = OpenOptions::new().read(true).write(true).open(ruta).map_err(|e| io::Error::new(e.kind(), format!("{ruta}: {e}")))?;
        // «Crudo»: que el kernel entregue cada byte tal cual, sin eco ni traducciones.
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
        Ok(CanalSerie { archivo })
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

/// Cómo se presenta el equipo por el cable.
#[derive(Clone, Debug)]
pub struct IdentidadUsb {
    pub fabricante: String,
    pub producto: String,
    /// Lo que `adb devices` muestra como nombre del equipo.
    pub serie: String,
    /// Los números de fabricante y de producto (los que mira el PC para dar permiso).
    pub vendedor: u16,
    pub modelo: u16,
}

const CONFIGFS: &str = "/sys/kernel/config";
/// El dispositivo USB se arma con los mismos nombres que usan Android y TWRP.
const GADGET: &str = "/sys/kernel/config/usb_gadget/g1";
const FFS: &str = "/dev/usb-ffs/adb";
/// En los Samsung, además, el controlador «android_usb» quiere saber qué función va.
const ANDROID_USB: &str = "/sys/class/android_usb/android0";

fn montar(origen: &str, destino: &str, tipo: &str) -> io::Result<()> {
    use std::ffi::CString;
    let (o, d, t) = (CString::new(origen)?, CString::new(destino)?, CString::new(tipo)?);
    if unsafe { libc::mount(o.as_ptr(), d.as_ptr(), t.as_ptr(), 0, std::ptr::null()) } != 0 {
        let e = io::Error::last_os_error();
        // EBUSY = ya estaba montado.
        if e.raw_os_error() != Some(libc::EBUSY) {
            return Err(e);
        }
    }
    Ok(())
}

fn crear_carpeta(ruta: &str) -> io::Result<()> {
    match std::fs::create_dir(ruta) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(io::Error::new(e.kind(), format!("{ruta}: {e}"))),
        _ => Ok(()),
    }
}

fn poner(ruta: &str, valor: &str) -> io::Result<()> {
    std::fs::write(ruta, valor).map_err(|e| io::Error::new(e.kind(), format!("{ruta}: {e}")))
}

/// El controlador USB del equipo que puede actuar como dispositivo («13600000.dwc3» en la SM-T510).
pub fn controlador() -> Option<String> {
    let mut nombres: Vec<String> = std::fs::read_dir("/sys/class/udc").ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    nombres.sort();
    nombres.into_iter().next()
}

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

/// Los textos de la interfaz (uno, en inglés de EE. UU., como espera USB).
pub fn textos() -> Vec<u8> {
    let nombre = b"ADB Interface\0";
    let mut t = Vec::new();
    t.extend_from_slice(&2u32.to_le_bytes()); // la marca de «textos»
    t.extend_from_slice(&((16 + 2 + nombre.len()) as u32).to_le_bytes());
    t.extend_from_slice(&1u32.to_le_bytes()); // un texto
    t.extend_from_slice(&1u32.to_le_bytes()); // en un idioma
    t.extend_from_slice(&0x0409u16.to_le_bytes());
    t.extend_from_slice(nombre);
    t
}

pub struct CanalUsb {
    /// El control de la interfaz: mientras esté abierto, el equipo existe para el PC.
    _control: Arc<File>,
    del_pc: File,
    al_pc: File,
    /// El archivo donde se nombra el controlador: escribirle vacío desenchufa el equipo.
    udc: PathBuf,
    /// ¿Hay un PC al otro lado del cable?
    pub enchufado: Arc<AtomicBool>,
}

impl CanalUsb {
    /// Prepara el USB del equipo y lo anuncia. No espera a que haya un PC.
    pub fn abrir(id: &IdentidadUsb) -> io::Result<CanalUsb> {
        let Some(controlador) = controlador() else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "el kernel no ofrece un controlador USB de dispositivo (/sys/class/udc está vacío)"));
        };
        montar("none", CONFIGFS, "configfs").map_err(|e| en("montar configfs", e))?;
        crear_carpeta(GADGET)?;
        let udc = Path::new(GADGET).join("UDC");
        // Si quedó anunciado de antes, se retira para poder cambiarlo.
        let _ = std::fs::write(&udc, "\n");
        poner(&format!("{GADGET}/idVendor"), &format!("0x{:04x}", id.vendedor))?;
        poner(&format!("{GADGET}/idProduct"), &format!("0x{:04x}", id.modelo))?;
        crear_carpeta(&format!("{GADGET}/strings/0x409"))?;
        poner(&format!("{GADGET}/strings/0x409/manufacturer"), &id.fabricante)?;
        poner(&format!("{GADGET}/strings/0x409/product"), &id.producto)?;
        poner(&format!("{GADGET}/strings/0x409/serialnumber"), &id.serie)?;
        crear_carpeta(&format!("{GADGET}/configs/c.1"))?;
        crear_carpeta(&format!("{GADGET}/configs/c.1/strings/0x409"))?;
        poner(&format!("{GADGET}/configs/c.1/strings/0x409/configuration"), "Diagnostico")?;
        crear_carpeta(&format!("{GADGET}/functions/ffs.adb"))?;
        match std::os::unix::fs::symlink(format!("{GADGET}/functions/ffs.adb"), format!("{GADGET}/configs/c.1/ffs.adb")) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(en("enlazar la interfaz a la configuración", e)),
            _ => {}
        }
        std::fs::create_dir_all(FFS)?;
        montar("adb", FFS, "functionfs").map_err(|e| en("montar functionfs", e))?;

        // Se describe la interfaz: recién entonces el kernel crea las dos tuberías.
        let mut control = OpenOptions::new().read(true).write(true).open(format!("{FFS}/ep0")).map_err(|e| en("abrir el control de la interfaz (ep0)", e))?;
        control.write_all(&descriptores()).map_err(|e| en("describir la interfaz", e))?;
        control.write_all(&textos()).map_err(|e| en("nombrar la interfaz", e))?;
        let del_pc = OpenOptions::new().read(true).open(format!("{FFS}/ep1")).map_err(|e| en("abrir la tubería de entrada (ep1)", e))?;
        let al_pc = OpenOptions::new().write(true).open(format!("{FFS}/ep2")).map_err(|e| en("abrir la tubería de salida (ep2)", e))?;

        // Y se anuncia. En los Samsung, el orden y estos tres archivos son los de TWRP.
        let samsung = Path::new(ANDROID_USB).exists();
        if samsung {
            let _ = std::fs::write(format!("{ANDROID_USB}/enable"), "0");
            let _ = std::fs::write(format!("{ANDROID_USB}/functions"), "adb");
        }
        poner(&udc.to_string_lossy(), &controlador).map_err(|e| en(&format!("anunciar el equipo por {controlador}"), e))?;
        if samsung {
            let _ = std::fs::write(format!("{ANDROID_USB}/enable"), "1");
        }

        // El kernel va contando por el control lo que pasa con el cable: hay que leerlo.
        let control = Arc::new(control);
        let enchufado = Arc::new(AtomicBool::new(false));
        {
            let (control, enchufado) = (control.clone(), enchufado.clone());
            std::thread::Builder::new().name("usb-control".into()).spawn(move || {
                // Cada aviso: 8 bytes de pedido, 1 de tipo y 3 de relleno. Tipos: 2 = el PC
                // activó la interfaz, 3 = la soltó (o se desenchufó el cable).
                let mut aviso = [0u8; 12];
                while (&*control).read_exact(&mut aviso).is_ok() {
                    match aviso[8] {
                        2 => enchufado.store(true, Ordering::Relaxed),
                        1 | 3 => enchufado.store(false, Ordering::Relaxed),
                        _ => {}
                    }
                }
            })?;
        }
        Ok(CanalUsb { _control: control, del_pc, al_pc, udc, enchufado })
    }

    /// El archivo que, al escribirle vacío, retira el equipo del cable (para cerrar la puerta ya).
    pub fn archivo_del_controlador(&self) -> PathBuf {
        self.udc.clone()
    }
}

impl Drop for CanalUsb {
    fn drop(&mut self) {
        // Puerta cerrada: el equipo deja de anunciarse.
        let _ = std::fs::write(&self.udc, "\n");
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
            match self.del_pc.read(&mut destino[leido..hasta]) {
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
            self.al_pc.write_all(trozo)?;
        }
        Ok(())
    }
}
