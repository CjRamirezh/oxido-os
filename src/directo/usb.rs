//! El equipo como dispositivo USB ante un computador.
//!
//! Óxido OS puede ofrecer dos cosas por el cable, cada una como una «interfaz» del mismo
//! dispositivo: el puerto de diagnóstico (`puerto/`) y los archivos de la persona
//! (`archivos_usb/`). Aquí está lo que comparten: armar el dispositivo en el kernel (su parte
//! «gadget», con FunctionFS: el mismo camino que usan Android y TWRP, sin ninguno de los dos)
//! y anunciarlo con las interfaces que estén abiertas en cada momento.
//!
//! Dos reglas del kernel mandan cómo está hecho:
//!
//! - Para cambiar qué interfaces se ofrecen hay que retirar el equipo del cable y volver a
//!   anunciarlo. El computador lo ve desenchufarse y enchufarse.
//! - Cerrar el control de una interfaz retira el equipo entero, con la otra interfaz incluida.
//!   Por eso una interfaz, una vez preparada, se queda abierta mientras viva el programa:
//!   cerrarla es dejar de ofrecerla, no soltar sus archivos.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Cómo se presenta el equipo por el cable.
#[derive(Clone, Debug)]
pub struct IdentidadUsb {
    pub fabricante: String,
    pub producto: String,
    /// El nombre del equipo para el computador (lo que muestra `adb devices`).
    pub serie: String,
    /// Los números de fabricante y de producto (los que mira el computador para dar permiso),
    /// según lo que se ofrezca: solo el puerto de diagnóstico, solo los archivos, o ambos.
    pub solo_puerto: (u16, u16),
    pub solo_archivos: (u16, u16),
    pub ambos: (u16, u16),
}

/// Lo que se puede ofrecer por el cable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interfaz {
    /// Los archivos de la persona (protocolo MTP).
    Archivos,
    /// El puerto de diagnóstico (protocolo de adb).
    Diagnostico,
}

impl Interfaz {
    /// En este orden van en el dispositivo: los archivos primero, como en Android. Hay
    /// computadores que dan por hecho que la interfaz de archivos es la número cero.
    const TODAS: [Interfaz; 2] = [Interfaz::Archivos, Interfaz::Diagnostico];

    /// El nombre con que el kernel y los demás sistemas conocen a cada una.
    pub fn nombre(self) -> &'static str {
        match self {
            Interfaz::Archivos => "mtp",
            Interfaz::Diagnostico => "adb",
        }
    }
}

/// Los archivos de una interfaz ya preparada.
pub struct Extremos {
    /// El control: por aquí el kernel cuenta lo que pasa con el cable.
    pub control: File,
    /// La tubería por la que llega lo que manda el computador.
    pub del_pc: File,
    /// La tubería por la que sale lo que se le manda.
    pub al_pc: File,
    /// La tubería de avisos (solo la tiene la interfaz de archivos).
    pub avisos: Option<File>,
}

const CONFIGFS: &str = "/sys/kernel/config";
/// El dispositivo se arma con los mismos nombres que usan Android y TWRP.
const GADGET: &str = "/sys/kernel/config/usb_gadget/g1";
const FFS: &str = "/dev/usb-ffs";
/// En los Samsung, además, el controlador «android_usb» quiere saber qué interfaces van.
const ANDROID_USB: &str = "/sys/class/android_usb/android0";

#[derive(Default)]
struct Dispositivo {
    identidad: Option<IdentidadUsb>,
    preparadas: Vec<(Interfaz, Arc<Extremos>)>,
    /// Las que el computador ve ahora.
    ofrecidas: Vec<Interfaz>,
}

static DISPOSITIVO: Mutex<Option<Dispositivo>> = Mutex::new(None);

fn en(paso: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("al {paso}: {e}"))
}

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

/// A qué velocidad está conectado el cable ahora, según el kernel: de ahí sale el tamaño de
/// paquete (64, 512 o 1024 bytes). Sin dato, el de USB 2.
pub fn paquete_segun_el_cable() -> usize {
    let velocidad = controlador().and_then(|c| std::fs::read_to_string(format!("/sys/class/udc/{c}/current_speed")).ok()).unwrap_or_default();
    match velocidad.trim() {
        "full-speed" | "low-speed" => 64,
        v if v.starts_with("super-speed") => 1024,
        _ => 512,
    }
}

/// Los números con que se presenta el equipo según lo que ofrece.
pub fn numeros(identidad: &IdentidadUsb, ofrecidas: &[Interfaz]) -> (u16, u16) {
    match (ofrecidas.contains(&Interfaz::Archivos), ofrecidas.contains(&Interfaz::Diagnostico)) {
        (true, true) => identidad.ambos,
        (true, false) => identidad.solo_archivos,
        _ => identidad.solo_puerto,
    }
}

/// La lista de interfaces como la escriben Android y TWRP: «mtp,adb».
pub fn lista(ofrecidas: &[Interfaz]) -> String {
    Interfaz::TODAS.iter().filter(|i| ofrecidas.contains(i)).map(|i| i.nombre()).collect::<Vec<_>>().join(",")
}

/// Deja lista una interfaz: le pide al kernel su sistema de archivos de control, la describe
/// y abre sus tuberías. No la ofrece todavía (eso es `ofrecer`). Pedirla dos veces devuelve
/// la misma.
pub fn preparar(identidad: &IdentidadUsb, interfaz: Interfaz, descriptores: &[u8], textos: &[u8]) -> io::Result<Arc<Extremos>> {
    let mut guardado = DISPOSITIVO.lock().map_err(|_| io::Error::other("el dispositivo USB quedó a medio cambiar"))?;
    let d = guardado.get_or_insert_with(Dispositivo::default);
    if let Some((_, extremos)) = d.preparadas.iter().find(|(i, _)| *i == interfaz) {
        return Ok(extremos.clone());
    }
    if controlador().is_none() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "el kernel no ofrece un controlador USB de dispositivo (/sys/class/udc está vacío)"));
    }
    if d.identidad.is_none() {
        montar("none", CONFIGFS, "configfs").map_err(|e| en("montar configfs", e))?;
        crear_carpeta(GADGET)?;
        // Si quedó anunciado de una corrida anterior, se retira para poder cambiarlo.
        let _ = std::fs::write(format!("{GADGET}/UDC"), "\n");
        for i in Interfaz::TODAS {
            let _ = std::fs::remove_file(format!("{GADGET}/configs/c.1/ffs.{}", i.nombre()));
        }
        crear_carpeta(&format!("{GADGET}/strings/0x409"))?;
        poner(&format!("{GADGET}/strings/0x409/manufacturer"), &identidad.fabricante)?;
        poner(&format!("{GADGET}/strings/0x409/product"), &identidad.producto)?;
        poner(&format!("{GADGET}/strings/0x409/serialnumber"), &identidad.serie)?;
        crear_carpeta(&format!("{GADGET}/configs/c.1"))?;
        crear_carpeta(&format!("{GADGET}/configs/c.1/strings/0x409"))?;
        poner(&format!("{GADGET}/configs/c.1/strings/0x409/configuration"), "Oxido OS")?;
        d.identidad = Some(identidad.clone());
    }
    let nombre = interfaz.nombre();
    crear_carpeta(&format!("{GADGET}/functions/ffs.{nombre}"))?;
    let carpeta = format!("{FFS}/{nombre}");
    std::fs::create_dir_all(&carpeta)?;
    montar(nombre, &carpeta, "functionfs").map_err(|e| en("montar functionfs", e))?;

    // Se describe la interfaz: recién entonces el kernel crea sus tuberías.
    let mut control = OpenOptions::new().read(true).write(true).open(format!("{carpeta}/ep0")).map_err(|e| en("abrir el control de la interfaz (ep0)", e))?;
    control.write_all(descriptores).map_err(|e| en("describir la interfaz", e))?;
    control.write_all(textos).map_err(|e| en("nombrar la interfaz", e))?;
    let del_pc = OpenOptions::new().read(true).open(format!("{carpeta}/ep1")).map_err(|e| en("abrir la tubería de entrada (ep1)", e))?;
    let al_pc = OpenOptions::new().write(true).open(format!("{carpeta}/ep2")).map_err(|e| en("abrir la tubería de salida (ep2)", e))?;
    let avisos = match interfaz {
        Interfaz::Archivos => Some(OpenOptions::new().write(true).open(format!("{carpeta}/ep3")).map_err(|e| en("abrir la tubería de avisos (ep3)", e))?),
        Interfaz::Diagnostico => None,
    };
    let extremos = Arc::new(Extremos { control, del_pc, al_pc, avisos });
    d.preparadas.push((interfaz, extremos.clone()));
    Ok(extremos)
}

/// Ofrece una interfaz ya preparada, o deja de ofrecerla. El equipo se vuelve a anunciar con
/// las que queden; sin ninguna, se retira del cable. Si con la interfaz nueva el kernel no
/// acepta el dispositivo, se vuelve a lo que había y se devuelve el error.
pub fn ofrecer(interfaz: Interfaz, si: bool) -> io::Result<()> {
    let mut guardado = DISPOSITIVO.lock().map_err(|_| io::Error::other("el dispositivo USB quedó a medio cambiar"))?;
    let Some(d) = guardado.as_mut() else {
        return if si { Err(io::Error::other("la interfaz no está preparada")) } else { Ok(()) };
    };
    let antes = d.ofrecidas.clone();
    let mut nuevas: Vec<Interfaz> = antes.iter().copied().filter(|i| *i != interfaz).collect();
    if si {
        if !d.preparadas.iter().any(|(i, _)| *i == interfaz) {
            return Err(io::Error::other("la interfaz no está preparada"));
        }
        nuevas.push(interfaz);
    }
    if nuevas.len() == antes.len() && nuevas.iter().all(|i| antes.contains(i)) {
        return Ok(());
    }
    let Some(identidad) = d.identidad.clone() else { return Ok(()) };
    match anunciar(&identidad, &nuevas) {
        Ok(()) => {
            d.ofrecidas = nuevas;
            Ok(())
        }
        Err(e) => {
            // Se vuelve a lo que funcionaba, para no dejar al equipo fuera del cable.
            d.ofrecidas = if anunciar(&identidad, &antes).is_ok() { antes } else { Vec::new() };
            Err(e)
        }
    }
}

/// Retira el equipo del cable y lo vuelve a anunciar con lo mismo que ofrecía. Lo que estuviera
/// pendiente por sus tuberías termina con error. Es la manera de soltar un envío que el
/// computador ya no va a leer sin interrumpir nada por la fuerza (ver `archivos_usb`).
pub fn reanunciar() -> io::Result<()> {
    let guardado = DISPOSITIVO.lock().map_err(|_| io::Error::other("el dispositivo USB quedó a medio cambiar"))?;
    match guardado.as_ref() {
        Some(Dispositivo { identidad: Some(identidad), ofrecidas, .. }) if !ofrecidas.is_empty() => anunciar(identidad, ofrecidas),
        _ => Ok(()),
    }
}

/// ¿Se está ofreciendo esta interfaz ahora?
pub fn ofrecida(interfaz: Interfaz) -> bool {
    DISPOSITIVO.lock().ok().and_then(|g| g.as_ref().map(|d| d.ofrecidas.contains(&interfaz))).unwrap_or(false)
}

/// Retira el equipo del cable y lo vuelve a anunciar con estas interfaces.
fn anunciar(identidad: &IdentidadUsb, ofrecidas: &[Interfaz]) -> io::Result<()> {
    let udc = format!("{GADGET}/UDC");
    let _ = std::fs::write(&udc, "\n");
    for i in Interfaz::TODAS {
        let _ = std::fs::remove_file(format!("{GADGET}/configs/c.1/ffs.{}", i.nombre()));
    }
    if ofrecidas.is_empty() {
        return Ok(());
    }
    let Some(controlador) = controlador() else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "el kernel no ofrece un controlador USB de dispositivo"));
    };
    for i in Interfaz::TODAS.iter().filter(|i| ofrecidas.contains(i)) {
        let nombre = i.nombre();
        std::os::unix::fs::symlink(format!("{GADGET}/functions/ffs.{nombre}"), format!("{GADGET}/configs/c.1/ffs.{nombre}")).map_err(|e| en("enlazar la interfaz a la configuración", e))?;
    }
    let (vendedor, modelo) = numeros(identidad, ofrecidas);
    poner(&format!("{GADGET}/idVendor"), &format!("0x{vendedor:04x}"))?;
    poner(&format!("{GADGET}/idProduct"), &format!("0x{modelo:04x}"))?;
    // En los Samsung, el orden y estos tres archivos son los de TWRP.
    let samsung = Path::new(ANDROID_USB).exists();
    if samsung {
        let _ = std::fs::write(format!("{ANDROID_USB}/enable"), "0");
        let _ = std::fs::write(format!("{ANDROID_USB}/functions"), lista(ofrecidas));
    }
    poner(&udc, &controlador).map_err(|e| en(&format!("anunciar el equipo por {controlador}"), e))?;
    if samsung {
        let _ = std::fs::write(format!("{ANDROID_USB}/enable"), "1");
    }
    Ok(())
}

/// Lo que el kernel cuenta por el control de una interfaz: 8 bytes de pedido, 1 de tipo y 3
/// de relleno.
pub const LARGO_DEL_AVISO: usize = 12;
/// El computador activó la interfaz.
pub const AVISO_ACTIVADA: u8 = 2;
/// La soltó, o se desenchufó el cable.
pub const AVISO_SOLTADA: u8 = 3;
/// El dispositivo se retiró del cable.
pub const AVISO_RETIRADA: u8 = 1;
/// Un pedido de control dirigido a la interfaz.
pub const AVISO_PEDIDO: u8 = 4;

/// Escribe un envío por una tubería, entero. Un envío de cero bytes también viaja: es la
/// marca de «aquí termina» cuando lo anterior calzó justo en paquetes completos.
pub fn escribir_envio(tuberia: &File, datos: &[u8]) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let mut escrito = 0;
    loop {
        let n = unsafe { libc::write(tuberia.as_raw_fd(), datos[escrito..].as_ptr() as *const libc::c_void, datos.len() - escrito) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        escrito += n as usize;
        if escrito >= datos.len() {
            return Ok(());
        }
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "la tubería no aceptó nada"));
        }
    }
}
