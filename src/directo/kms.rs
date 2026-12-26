//! La pantalla a través de DRM/KMS: el camino actual del kernel Linux (`/dev/dri/card0`).
//!
//! Es el que traen los kernels de hoy —un PC, una Raspberry Pi, los teléfonos y tablets con
//! kernel reciente— en lugar del framebuffer clásico. Aquí se usa su parte más simple y más
//! extendida: se le piden al kernel dos imágenes en memoria corriente («dumb buffers»), se
//! dibuja en la que no está en pantalla y se le pide mostrarla en el siguiente refresco.
//! No hace falta el chip gráfico ni ninguna biblioteca: son órdenes directas al kernel.
//!
//! Las estructuras siguen `include/uapi/drm/drm.h` y `drm_mode.h` del kernel. Cada número de
//! orden se compara, al compilar, con el que dan esas cabeceras: si una estructura quedara mal
//! armada, el programa no compila.

use super::pantalla::DosImagenes;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};

// ---------- Las estructuras del kernel ----------

/// `struct drm_version`
#[repr(C)]
struct Version {
    mayor: libc::c_int,
    menor: libc::c_int,
    parche: libc::c_int,
    name_len: libc::size_t,
    name: *mut libc::c_char,
    date_len: libc::size_t,
    date: *mut libc::c_char,
    desc_len: libc::size_t,
    desc: *mut libc::c_char,
}

/// `struct drm_get_cap`
#[repr(C)]
#[derive(Default)]
struct Capacidad {
    capability: u64,
    value: u64,
}

/// `struct drm_mode_card_res`
#[repr(C)]
#[derive(Default)]
struct Recursos {
    fb_id_ptr: u64,
    crtc_id_ptr: u64,
    connector_id_ptr: u64,
    encoder_id_ptr: u64,
    count_fbs: u32,
    count_crtcs: u32,
    count_connectors: u32,
    count_encoders: u32,
    min_width: u32,
    max_width: u32,
    min_height: u32,
    max_height: u32,
}

/// `struct drm_mode_modeinfo`: una resolución con sus tiempos.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Modo {
    pub clock: u32,
    pub hdisplay: u16,
    pub hsync_start: u16,
    pub hsync_end: u16,
    pub htotal: u16,
    pub hskew: u16,
    pub vdisplay: u16,
    pub vsync_start: u16,
    pub vsync_end: u16,
    pub vtotal: u16,
    pub vscan: u16,
    pub vrefresh: u32,
    pub flags: u32,
    pub tipo: u32,
    pub name: [u8; 32],
}

/// `struct drm_mode_crtc`
#[repr(C)]
#[derive(Default)]
struct Crtc {
    set_connectors_ptr: u64,
    count_connectors: u32,
    crtc_id: u32,
    fb_id: u32,
    x: u32,
    y: u32,
    gamma_size: u32,
    mode_valid: u32,
    mode: Modo,
}

/// `struct drm_mode_get_encoder`
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Codificador {
    pub encoder_id: u32,
    pub encoder_type: u32,
    pub crtc_id: u32,
    pub possible_crtcs: u32,
    pub possible_clones: u32,
}

/// `struct drm_mode_get_connector`
#[repr(C)]
#[derive(Default)]
struct Conector {
    encoders_ptr: u64,
    modes_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    count_modes: u32,
    count_props: u32,
    count_encoders: u32,
    encoder_id: u32,
    connector_id: u32,
    connector_type: u32,
    connector_type_id: u32,
    connection: u32,
    mm_width: u32,
    mm_height: u32,
    subpixel: u32,
    pad: u32,
}

/// `struct drm_mode_get_property`
#[repr(C)]
#[derive(Default)]
struct Propiedad {
    values_ptr: u64,
    enum_blob_ptr: u64,
    prop_id: u32,
    flags: u32,
    name: [u8; 32],
    count_values: u32,
    count_enum_blobs: u32,
}

/// `struct drm_mode_connector_set_property`
#[repr(C)]
#[derive(Default)]
struct PonerPropiedad {
    value: u64,
    prop_id: u32,
    connector_id: u32,
}

/// `struct drm_mode_fb_cmd2`
#[repr(C)]
#[derive(Default)]
struct Marco {
    fb_id: u32,
    width: u32,
    height: u32,
    pixel_format: u32,
    flags: u32,
    handles: [u32; 4],
    pitches: [u32; 4],
    offsets: [u32; 4],
    modifier: [u64; 4],
}

/// `struct drm_mode_create_dumb`
#[repr(C)]
#[derive(Default)]
struct CrearImagen {
    height: u32,
    width: u32,
    bpp: u32,
    flags: u32,
    handle: u32,
    pitch: u32,
    size: u64,
}

/// `struct drm_mode_map_dumb`
#[repr(C)]
#[derive(Default)]
struct MapearImagen {
    handle: u32,
    pad: u32,
    offset: u64,
}

/// `struct drm_mode_destroy_dumb`
#[repr(C)]
struct DestruirImagen {
    handle: u32,
}

/// `struct drm_mode_crtc_page_flip`
#[repr(C)]
#[derive(Default)]
struct Volteo {
    crtc_id: u32,
    fb_id: u32,
    flags: u32,
    reserved: u32,
    user_data: u64,
}

// ---------- Los números de las órdenes ----------

const fn orden(direccion: u64, nr: u64, tam: usize) -> libc::c_ulong {
    ((direccion << 30) | ((tam as u64) << 16) | ((b'd' as u64) << 8) | nr) as libc::c_ulong
}
/// Orden que lleva datos de ida y vuelta (`_IOWR`).
const fn ida_y_vuelta<T>(nr: u64) -> libc::c_ulong {
    orden(3, nr, std::mem::size_of::<T>())
}

const DRM_IOCTL_VERSION: libc::c_ulong = ida_y_vuelta::<Version>(0x00);
const DRM_IOCTL_GET_CAP: libc::c_ulong = ida_y_vuelta::<Capacidad>(0x0c);
const DRM_IOCTL_SET_MASTER: libc::c_ulong = orden(0, 0x1e, 0);
const DRM_IOCTL_MODE_GETRESOURCES: libc::c_ulong = ida_y_vuelta::<Recursos>(0xA0);
const DRM_IOCTL_MODE_SETCRTC: libc::c_ulong = ida_y_vuelta::<Crtc>(0xA2);
const DRM_IOCTL_MODE_GETENCODER: libc::c_ulong = ida_y_vuelta::<Codificador>(0xA6);
const DRM_IOCTL_MODE_GETCONNECTOR: libc::c_ulong = ida_y_vuelta::<Conector>(0xA7);
const DRM_IOCTL_MODE_GETPROPERTY: libc::c_ulong = ida_y_vuelta::<Propiedad>(0xAA);
const DRM_IOCTL_MODE_SETPROPERTY: libc::c_ulong = ida_y_vuelta::<PonerPropiedad>(0xAB);
const DRM_IOCTL_MODE_RMFB: libc::c_ulong = ida_y_vuelta::<u32>(0xAF);
const DRM_IOCTL_MODE_PAGE_FLIP: libc::c_ulong = ida_y_vuelta::<Volteo>(0xB0);
const DRM_IOCTL_MODE_CREATE_DUMB: libc::c_ulong = ida_y_vuelta::<CrearImagen>(0xB2);
const DRM_IOCTL_MODE_MAP_DUMB: libc::c_ulong = ida_y_vuelta::<MapearImagen>(0xB3);
const DRM_IOCTL_MODE_DESTROY_DUMB: libc::c_ulong = ida_y_vuelta::<DestruirImagen>(0xB4);
const DRM_IOCTL_MODE_ADDFB2: libc::c_ulong = ida_y_vuelta::<Marco>(0xB8);

// Los mismos números, como los dan las cabeceras del kernel (sacados con un programa en C).
#[cfg(target_pointer_width = "64")]
const _: () = assert!(DRM_IOCTL_VERSION as u64 == 0xC040_6400);
const _: () = assert!(DRM_IOCTL_GET_CAP as u64 == 0xC010_640C);
const _: () = assert!(DRM_IOCTL_SET_MASTER as u64 == 0x0000_641E);
const _: () = assert!(DRM_IOCTL_MODE_GETRESOURCES as u64 == 0xC040_64A0);
const _: () = assert!(DRM_IOCTL_MODE_SETCRTC as u64 == 0xC068_64A2);
const _: () = assert!(DRM_IOCTL_MODE_GETENCODER as u64 == 0xC014_64A6);
const _: () = assert!(DRM_IOCTL_MODE_GETCONNECTOR as u64 == 0xC050_64A7);
const _: () = assert!(DRM_IOCTL_MODE_GETPROPERTY as u64 == 0xC040_64AA);
const _: () = assert!(DRM_IOCTL_MODE_SETPROPERTY as u64 == 0xC010_64AB);
const _: () = assert!(DRM_IOCTL_MODE_RMFB as u64 == 0xC004_64AF);
const _: () = assert!(DRM_IOCTL_MODE_PAGE_FLIP as u64 == 0xC018_64B0);
const _: () = assert!(DRM_IOCTL_MODE_CREATE_DUMB as u64 == 0xC020_64B2);
const _: () = assert!(DRM_IOCTL_MODE_MAP_DUMB as u64 == 0xC010_64B3);
const _: () = assert!(DRM_IOCTL_MODE_DESTROY_DUMB as u64 == 0xC004_64B4);
const _: () = assert!(DRM_IOCTL_MODE_ADDFB2 as u64 == 0xC068_64B8);
// Y dos posiciones dentro de las estructuras más enredadas.
const _: () = assert!(std::mem::offset_of!(Crtc, mode) == 36);
const _: () = assert!(std::mem::offset_of!(Marco, modifier) == 72);

const DRM_CAP_DUMB_BUFFER: u64 = 1;
const DRM_MODE_PAGE_FLIP_EVENT: u32 = 1;
const DRM_EVENT_FLIP_COMPLETE: u32 = 2;
const DRM_MODE_TYPE_PREFERRED: u32 = 1 << 3;
const DRM_MODE_DPMS_ON: u64 = 0;
const DRM_MODE_DPMS_OFF: u64 = 3;
/// Estados de un conector (`enum drm_connector_status`).
pub const CONECTADO: u32 = 1;
pub const SIN_SABER: u32 = 3;
/// La salida «de escritura» no es una pantalla: guarda la imagen en memoria.
const CONECTOR_DE_ESCRITURA: u32 = 18;

/// Una orden al kernel, repitiéndola si la interrumpe una señal (como hace libdrm).
fn pedir<T>(fd: i32, orden: libc::c_ulong, datos: &mut T) -> io::Result<()> {
    loop {
        if unsafe { libc::ioctl(fd, orden as _, datos as *mut T) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if !matches!(e.raw_os_error(), Some(libc::EINTR) | Some(libc::EAGAIN)) {
            return Err(e);
        }
    }
}

fn en(paso: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("al {paso}: {e}"))
}

fn texto(bytes: &[u8]) -> String {
    let fin = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..fin]).into_owned()
}

// ---------- Formatos de píxel ----------

/// Cómo guarda cada píxel una imagen: dónde van el rojo, el verde y el azul dentro de sus 32 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Formato {
    /// El código de cuatro letras del kernel («fourcc»).
    pub codigo: u32,
    pub nombre: &'static str,
    pub rojo: u32,
    pub verde: u32,
    pub azul: u32,
    /// Los bits que hay que dejar encendidos para que el píxel sea opaco.
    pub opaco: u32,
}

const fn cuatro_letras(c: &[u8; 4]) -> u32 {
    c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16 | (c[3] as u32) << 24
}

/// Los formatos que se prueban, en orden. El primero es el que todo controlador de pantalla
/// ofrece; los demás son para los que no (algunos kernels de Android solo aceptan el orden
/// rojo-verde-azul en memoria).
pub const FORMATOS: [Formato; 4] = [
    Formato { codigo: cuatro_letras(b"XR24"), nombre: "XRGB8888", rojo: 16, verde: 8, azul: 0, opaco: 0xFF00_0000 },
    Formato { codigo: cuatro_letras(b"XB24"), nombre: "XBGR8888", rojo: 0, verde: 8, azul: 16, opaco: 0xFF00_0000 },
    Formato { codigo: cuatro_letras(b"AR24"), nombre: "ARGB8888", rojo: 16, verde: 8, azul: 0, opaco: 0xFF00_0000 },
    Formato { codigo: cuatro_letras(b"AB24"), nombre: "ABGR8888", rojo: 0, verde: 8, azul: 16, opaco: 0xFF00_0000 },
];
const _: () = assert!(FORMATOS[0].codigo == 0x3432_5258 && FORMATOS[1].codigo == 0x3432_4258);
const _: () = assert!(FORMATOS[2].codigo == 0x3432_5241 && FORMATOS[3].codigo == 0x3432_4241);

/// El orden en que probar los formatos: primero el pedido a mano (si existe), luego los demás.
pub fn formatos_en_orden(pedido: Option<&str>) -> Result<Vec<Formato>, String> {
    let mut lista = FORMATOS.to_vec();
    if let Some(nombre) = pedido {
        let Some(i) = lista.iter().position(|f| f.nombre.eq_ignore_ascii_case(nombre)) else {
            let hay: Vec<&str> = FORMATOS.iter().map(|f| f.nombre).collect();
            return Err(format!("formato de pantalla desconocido: {nombre} (hay: {})", hay.join(", ")));
        };
        let primero = lista.remove(i);
        lista.insert(0, primero);
    }
    Ok(lista)
}

// ---------- Elegir salida, resolución y controlador ----------

/// Nombre de una salida como lo escribe el kernel: «eDP-1», «HDMI-A-1», «DSI-1».
pub fn nombre_de_conector(tipo: u32, numero: u32) -> String {
    const TIPOS: [&str; 21] = [
        "Unknown", "VGA", "DVI-I", "DVI-D", "DVI-A", "Composite", "SVIDEO", "LVDS", "Component", "DIN", "DP", "HDMI-A", "HDMI-B", "TV", "eDP",
        "Virtual", "DSI", "DPI", "Writeback", "SPI", "USB",
    ];
    format!("{}-{numero}", TIPOS.get(tipo as usize).copied().unwrap_or("Unknown"))
}

/// ¿Es la pantalla propia del equipo (y no una enchufada por cable)? LVDS, eDP, DSI, DPI y SPI.
pub fn es_panel_propio(tipo: u32) -> bool {
    matches!(tipo, 7 | 14 | 16 | 17 | 19)
}

/// Elige la salida a usar entre las que hay: (tipo, estado, cantidad de resoluciones).
/// Primero una conectada, prefiriendo la pantalla propia del equipo; si ninguna dice estar
/// conectada, una que no sepa decirlo (hay paneles que no avisan).
pub fn elegir_conector(salidas: &[(u32, u32, usize)]) -> Option<usize> {
    for estado in [CONECTADO, SIN_SABER] {
        let sirve = |s: &(u32, u32, usize)| s.1 == estado && s.2 > 0 && s.0 != CONECTOR_DE_ESCRITURA;
        if let Some(i) = salidas.iter().position(|s| sirve(s) && es_panel_propio(s.0)) {
            return Some(i);
        }
        if let Some(i) = salidas.iter().position(sirve) {
            return Some(i);
        }
    }
    None
}

/// Elige la resolución: la que el panel marca como propia; si no marca ninguna, la primera
/// (el kernel las entrega ordenadas de mejor a peor).
pub fn elegir_modo(modos: &[Modo]) -> Option<Modo> {
    modos.iter().find(|m| m.tipo & DRM_MODE_TYPE_PREFERRED != 0).or(modos.first()).copied()
}

/// Elige el controlador de salida (CRTC): el que la salida ya está usando; si no usa ninguno,
/// el primero que pueda alimentarla. `actual` es el codificador que tiene puesto la salida y
/// `posibles` son todos los que puede usar.
pub fn elegir_crtc(crtcs: &[u32], actual: Option<&Codificador>, posibles: &[Codificador]) -> Option<u32> {
    if let Some(c) = actual.filter(|c| c.crtc_id != 0 && crtcs.contains(&c.crtc_id)) {
        return Some(c.crtc_id);
    }
    posibles.iter().find_map(|c| crtcs.iter().enumerate().find(|(i, _)| *i < 32 && c.possible_crtcs & (1 << i) != 0).map(|(_, id)| *id))
}

/// Las tarjetas de pantalla que ofrece el kernel, en orden: `/dev/dri/card0`, `card1`…
/// (No siempre empiezan en 0: si un controlador reemplazó a otro, la numeración sigue.)
pub fn tarjetas() -> Vec<PathBuf> {
    let mut hay: Vec<(u32, PathBuf)> = std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let nombre = e.file_name().to_string_lossy().into_owned();
            Some((nombre.strip_prefix("card")?.parse().ok()?, e.path()))
        })
        .collect();
    hay.sort();
    hay.into_iter().map(|(_, ruta)| ruta).collect()
}

/// Lo que se averiguó de una tarjeta: por dónde sale la imagen y cómo.
struct Hallado {
    conector: u32,
    nombre_conector: String,
    modo: Modo,
    crtc: u32,
    /// Tamaño físico del panel en milímetros, si lo informa.
    mm: (u32, u32),
    /// La propiedad con que se apaga y enciende el panel (si la hay).
    dpms: Option<u32>,
}

fn controlador(fd: i32) -> String {
    let mut nombre = [0u8; 64];
    let mut v: Version = unsafe { std::mem::zeroed() };
    v.name = nombre.as_mut_ptr() as *mut libc::c_char;
    v.name_len = nombre.len() - 1;
    match pedir(fd, DRM_IOCTL_VERSION, &mut v) {
        Ok(()) => texto(&nombre),
        Err(_) => String::new(),
    }
}

/// Los controladores de salida y las salidas de una tarjeta.
fn recursos(fd: i32) -> io::Result<(Vec<u32>, Vec<u32>)> {
    // Se pregunta dos veces: una para saber cuántos hay y otra para recibirlos. Si entre
    // medio aparece una pantalla nueva, se repite.
    for _ in 0..4 {
        let mut r = Recursos::default();
        pedir(fd, DRM_IOCTL_MODE_GETRESOURCES, &mut r).map_err(|e| en("preguntar qué salidas de pantalla hay", e))?;
        let mut crtcs = vec![0u32; r.count_crtcs as usize];
        let mut conectores = vec![0u32; r.count_connectors as usize];
        let mut r2 = Recursos {
            crtc_id_ptr: crtcs.as_mut_ptr() as u64,
            connector_id_ptr: conectores.as_mut_ptr() as u64,
            count_crtcs: r.count_crtcs,
            count_connectors: r.count_connectors,
            ..Default::default()
        };
        pedir(fd, DRM_IOCTL_MODE_GETRESOURCES, &mut r2).map_err(|e| en("leer las salidas de pantalla", e))?;
        if r2.count_crtcs <= r.count_crtcs && r2.count_connectors <= r.count_connectors {
            crtcs.truncate(r2.count_crtcs as usize);
            conectores.truncate(r2.count_connectors as usize);
            return Ok((crtcs, conectores));
        }
    }
    Err(io::Error::other("la lista de salidas de pantalla cambia sin parar"))
}

/// Todo lo que el kernel dice de una salida.
struct DatosDeConector {
    c: Conector,
    modos: Vec<Modo>,
    codificadores: Vec<u32>,
    propiedades: Vec<u32>,
}

fn conector(fd: i32, id: u32) -> io::Result<DatosDeConector> {
    // La primera pregunta, sin sitio para las resoluciones, hace que el kernel revise la
    // salida (lea qué pantalla hay enchufada). La segunda trae las listas.
    let mut c = Conector { connector_id: id, ..Default::default() };
    pedir(fd, DRM_IOCTL_MODE_GETCONNECTOR, &mut c)?;
    for _ in 0..4 {
        // Con al menos un sitio para resoluciones, el kernel no vuelve a revisar la salida.
        let mut modos = vec![Modo::default(); c.count_modes.max(1) as usize];
        let mut codificadores = vec![0u32; c.count_encoders as usize];
        let mut propiedades = vec![0u32; c.count_props as usize];
        let mut valores = vec![0u64; c.count_props as usize];
        let mut c2 = Conector {
            connector_id: id,
            modes_ptr: modos.as_mut_ptr() as u64,
            count_modes: modos.len() as u32,
            encoders_ptr: codificadores.as_mut_ptr() as u64,
            count_encoders: codificadores.len() as u32,
            props_ptr: propiedades.as_mut_ptr() as u64,
            prop_values_ptr: valores.as_mut_ptr() as u64,
            count_props: propiedades.len() as u32,
            ..Default::default()
        };
        pedir(fd, DRM_IOCTL_MODE_GETCONNECTOR, &mut c2)?;
        if c2.count_modes as usize <= modos.len() && c2.count_encoders as usize <= codificadores.len() && c2.count_props as usize <= propiedades.len() {
            modos.truncate(c2.count_modes as usize);
            codificadores.truncate(c2.count_encoders as usize);
            propiedades.truncate(c2.count_props as usize);
            return Ok(DatosDeConector { c: c2, modos, codificadores, propiedades });
        }
        c = c2;
    }
    Err(io::Error::other("la salida de pantalla cambia sin parar"))
}

fn codificador(fd: i32, id: u32) -> Option<Codificador> {
    let mut c = Codificador { encoder_id: id, ..Default::default() };
    pedir(fd, DRM_IOCTL_MODE_GETENCODER, &mut c).ok().map(|()| c)
}

/// Busca entre las propiedades de una salida la que se llama `nombre`.
fn propiedad(fd: i32, propiedades: &[u32], nombre: &str) -> Option<u32> {
    propiedades.iter().copied().find(|id| {
        let mut p = Propiedad { prop_id: *id, ..Default::default() };
        pedir(fd, DRM_IOCTL_MODE_GETPROPERTY, &mut p).is_ok() && texto(&p.name) == nombre
    })
}

/// Mira una tarjeta y decide por dónde sacar la imagen. `notas` recibe lo que se fue viendo.
fn explorar(fd: i32, notas: &mut Vec<String>) -> io::Result<Hallado> {
    let mut cap = Capacidad { capability: DRM_CAP_DUMB_BUFFER, value: 0 };
    if pedir(fd, DRM_IOCTL_GET_CAP, &mut cap).is_err() || cap.value == 0 {
        return Err(io::Error::other("su controlador no entrega imágenes en memoria corriente (dumb buffers)"));
    }
    let (crtcs, ids) = recursos(fd)?;
    if crtcs.is_empty() || ids.is_empty() {
        return Err(io::Error::other("no maneja ninguna pantalla (es solo un chip gráfico)"));
    }
    let mut salidas = Vec::new();
    for id in ids {
        match conector(fd, id) {
            Ok(d) => salidas.push(d),
            Err(e) => notas.push(format!("salida {id}: no se pudo leer ({e})")),
        }
    }
    for d in &salidas {
        let estado = match d.c.connection {
            CONECTADO => "conectada",
            SIN_SABER => "sin saber si está conectada",
            _ => "desconectada",
        };
        let propio = elegir_modo(&d.modos).map(|m| format!(" · {}×{}", m.hdisplay, m.vdisplay)).unwrap_or_default();
        notas.push(format!("salida {}: {estado} · {} resoluciones{propio}", nombre_de_conector(d.c.connector_type, d.c.connector_type_id), d.modos.len()));
    }
    let resumen: Vec<(u32, u32, usize)> = salidas.iter().map(|d| (d.c.connector_type, d.c.connection, d.modos.len())).collect();
    let Some(d) = elegir_conector(&resumen).map(|i| &salidas[i]) else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "ninguna de sus salidas tiene una pantalla conectada"));
    };
    let nombre_conector = nombre_de_conector(d.c.connector_type, d.c.connector_type_id);
    let Some(modo) = elegir_modo(&d.modos) else {
        return Err(io::Error::other(format!("la salida {nombre_conector} no ofrece ninguna resolución")));
    };
    let actual = (d.c.encoder_id != 0).then(|| codificador(fd, d.c.encoder_id)).flatten();
    let posibles: Vec<Codificador> = d.codificadores.iter().filter_map(|id| codificador(fd, *id)).collect();
    let Some(crtc) = elegir_crtc(&crtcs, actual.as_ref(), &posibles) else {
        return Err(io::Error::other(format!("ningún controlador de salida puede alimentar {nombre_conector}")));
    };
    Ok(Hallado {
        conector: d.c.connector_id,
        nombre_conector,
        modo,
        crtc,
        mm: (d.c.mm_width, d.c.mm_height),
        dpms: propiedad(fd, &d.propiedades, "DPMS"),
    })
}

// ---------- Las imágenes ----------

/// Una imagen en memoria del kernel, registrada para poder mostrarla.
struct Imagen {
    fd: i32,
    /// La memoria, como la nombra el kernel para este programa.
    manija: u32,
    /// La imagen ya registrada como «marco» que se puede poner en pantalla (0 = aún no).
    marco: u32,
    mem: *mut u8,
    len: usize,
    /// Bytes de una fila a la siguiente.
    paso: usize,
}

impl Imagen {
    fn pedir(fd: i32, ancho: u32, alto: u32, formato: Formato) -> io::Result<Imagen> {
        let mut crear = CrearImagen { width: ancho, height: alto, bpp: 32, ..Default::default() };
        pedir(fd, DRM_IOCTL_MODE_CREATE_DUMB, &mut crear).map_err(|e| en("pedir memoria de pantalla", e))?;
        // Desde aquí, si algo falla, lo ya pedido se devuelve solo (ver `Drop`).
        let mut im = Imagen { fd, manija: crear.handle, marco: 0, mem: std::ptr::null_mut(), len: crear.size as usize, paso: crear.pitch as usize };
        if im.paso < ancho as usize * 4 || im.paso % 4 != 0 || im.len < im.paso * alto as usize {
            return Err(io::Error::other(format!("el kernel entregó una imagen rara: filas de {} bytes, {} bytes en total", im.paso, im.len)));
        }
        let mut marco = Marco { width: ancho, height: alto, pixel_format: formato.codigo, ..Default::default() };
        marco.handles[0] = crear.handle;
        marco.pitches[0] = crear.pitch;
        pedir(fd, DRM_IOCTL_MODE_ADDFB2, &mut marco).map_err(|e| en(&format!("registrar la imagen en formato {}", formato.nombre), e))?;
        im.marco = marco.fb_id;
        let mut mapa = MapearImagen { handle: crear.handle, ..Default::default() };
        pedir(fd, DRM_IOCTL_MODE_MAP_DUMB, &mut mapa).map_err(|e| en("preparar el acceso a la memoria de pantalla", e))?;
        let mem = unsafe { libc::mmap64(std::ptr::null_mut(), im.len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, mapa.offset as libc::off64_t) };
        if mem == libc::MAP_FAILED {
            return Err(en("acceder a la memoria de pantalla", io::Error::last_os_error()));
        }
        im.mem = mem as *mut u8;
        // Negro opaco (el kernel la entrega en ceros, que en los formatos con transparencia es «invisible»).
        let px = unsafe { std::slice::from_raw_parts_mut(im.mem as *mut u32, im.len / 4) };
        px.fill(formato.opaco);
        Ok(im)
    }
}

impl Drop for Imagen {
    fn drop(&mut self) {
        unsafe {
            if !self.mem.is_null() {
                libc::munmap(self.mem as *mut libc::c_void, self.len);
            }
        }
        if self.marco != 0 {
            let mut id = self.marco;
            let _ = pedir(self.fd, DRM_IOCTL_MODE_RMFB, &mut id);
        }
        let mut d = DestruirImagen { handle: self.manija };
        let _ = pedir(self.fd, DRM_IOCTL_MODE_DESTROY_DUMB, &mut d);
    }
}

// ---------- La pantalla ----------

pub struct Kms {
    // Las imágenes van antes que el archivo: al cerrar, se devuelven mientras sigue abierto.
    imagenes: Option<[Imagen; 2]>,
    archivo: File,
    crtc: u32,
    conector: u32,
    modo: Modo,
    dpms: Option<u32>,
    pub formato: Formato,
    /// Cuál imagen se dibuja y qué falta copiarle.
    pub dos: DosImagenes,
    /// ¿Sirve pedir el cambio de imagen en el refresco («page flip»)? Si no, se pone el modo de nuevo.
    volteo: bool,
    fallos_de_volteo: u8,
    pub ancho: usize,
    pub alto: usize,
    /// Tamaño físico del panel en milímetros (0 = no lo informa).
    pub mm: (u32, u32),
    pub nombre: String,
    ruta: String,
}

impl Kms {
    /// Abre la pantalla por DRM/KMS: la tarjeta dada o, si no se da, la primera que tenga una
    /// pantalla conectada. Con `solo_mirar` no se cambia nada en el equipo: se averigua qué hay.
    /// `formato` pone primero ese formato de píxel (ver `FORMATOS`).
    pub fn abrir(ruta: Option<&str>, formato: Option<&str>, solo_mirar: bool) -> io::Result<Kms> {
        let formatos = formatos_en_orden(formato).map_err(io::Error::other)?;
        let rutas: Vec<PathBuf> = match ruta {
            Some(r) => vec![PathBuf::from(r)],
            None => tarjetas(),
        };
        if rutas.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "el kernel no ofrece pantallas por DRM/KMS (no hay /dev/dri/card*)"));
        }
        let mut errores = Vec::new();
        for r in rutas {
            let r = r.to_string_lossy().into_owned();
            let mut notas = Vec::new();
            match Self::abrir_tarjeta(&r, &formatos, solo_mirar, &mut notas) {
                Ok(k) => {
                    for n in notas {
                        crate::plataforma::registrar(&format!("DRM {r} ({}): {n}", k.nombre));
                    }
                    return Ok(k);
                }
                Err(e) => {
                    let visto = if notas.is_empty() { String::new() } else { format!(" [{}]", notas.join("; ")) };
                    errores.push(format!("{r}: {e}{visto}"));
                }
            }
        }
        Err(io::Error::other(errores.join(" · ")))
    }

    fn abrir_tarjeta(ruta: &str, formatos: &[Formato], solo_mirar: bool, notas: &mut Vec<String>) -> io::Result<Kms> {
        let archivo = OpenOptions::new().read(true).write(true).open(ruta)?;
        let fd = archivo.as_raw_fd();
        let nombre = controlador(fd);
        if !solo_mirar {
            // Quien abre primero la tarjeta ya manda en ella. Si la abrió antes otro programa
            // que ya soltó el mando, hay que pedirlo; si otro lo tiene, esto no cambia nada.
            unsafe { libc::ioctl(fd, DRM_IOCTL_SET_MASTER as _, 0) };
        }
        let h = explorar(fd, notas)?;
        let mut k = Kms {
            imagenes: None,
            archivo,
            crtc: h.crtc,
            conector: h.conector,
            modo: h.modo,
            dpms: h.dpms,
            formato: formatos[0],
            dos: DosImagenes::nuevo(1),
            // (La variable es para probar el reemplazo en un controlador que sí sabe voltear.)
            volteo: std::env::var_os("OXIDO_KMS_SIN_VOLTEO").is_none(),
            fallos_de_volteo: 0,
            ancho: h.modo.hdisplay as usize,
            alto: h.modo.vdisplay as usize,
            mm: h.mm,
            nombre: if nombre.is_empty() { "drm".into() } else { nombre },
            ruta: format!("{ruta} · {}", h.nombre_conector),
        };
        if !solo_mirar {
            k.preparar(formatos, notas)?;
        }
        Ok(k)
    }

    /// Pide las dos imágenes y pone la primera en pantalla, en negro. Prueba los formatos en
    /// orden hasta que el controlador acepte uno.
    fn preparar(&mut self, formatos: &[Formato], notas: &mut Vec<String>) -> io::Result<()> {
        let fd = self.archivo.as_raw_fd();
        let (ancho, alto) = (self.ancho as u32, self.alto as u32);
        let mut primer_error = None;
        for formato in formatos {
            let intento = (|| -> io::Result<[Imagen; 2]> {
                let imagenes = [Imagen::pedir(fd, ancho, alto, *formato)?, Imagen::pedir(fd, ancho, alto, *formato)?];
                self.poner_modo(imagenes[0].marco)?;
                Ok(imagenes)
            })();
            match intento {
                Ok(imagenes) => {
                    self.imagenes = Some(imagenes);
                    self.formato = *formato;
                    self.dos = DosImagenes::nuevo(1);
                    return Ok(());
                }
                Err(e) => {
                    // Sin el mando de la pantalla no sirve seguir probando formatos.
                    if e.kind() == io::ErrorKind::PermissionDenied {
                        return Err(io::Error::new(e.kind(), format!("otro programa tiene el mando de la pantalla ({e})")));
                    }
                    notas.push(format!("formato {} rechazado ({e})", formato.nombre));
                    primer_error.get_or_insert(e);
                }
            }
        }
        Err(primer_error.unwrap_or_else(|| io::Error::other("no hay formatos de píxel que probar")))
    }

    /// Pone la resolución elegida mostrando el marco dado (la orden completa: sirve para
    /// empezar, para despertar y como reemplazo cuando no hay cambio en el refresco).
    fn poner_modo(&self, marco: u32) -> io::Result<()> {
        let mut conectores = [self.conector];
        let mut c = Crtc {
            set_connectors_ptr: conectores.as_mut_ptr() as u64,
            count_connectors: 1,
            crtc_id: self.crtc,
            fb_id: marco,
            mode_valid: 1,
            mode: self.modo,
            ..Default::default()
        };
        pedir(self.archivo.as_raw_fd(), DRM_IOCTL_MODE_SETCRTC, &mut c).map_err(|e| en("poner la imagen en pantalla (SETCRTC)", e))
    }

    /// Apaga del todo el controlador de salida (para dormir cuando el panel no tiene su propio interruptor).
    fn quitar_modo(&self) -> io::Result<()> {
        let mut c = Crtc { crtc_id: self.crtc, ..Default::default() };
        pedir(self.archivo.as_raw_fd(), DRM_IOCTL_MODE_SETCRTC, &mut c)
    }

    /// Dónde dibujar el próximo fotograma: la memoria de la imagen de atrás y el largo de sus filas.
    pub fn destino(&self) -> io::Result<(*mut u8, usize)> {
        match &self.imagenes {
            Some(im) => Ok((im[self.dos.atras].mem, im[self.dos.atras].paso)),
            None => Err(io::Error::other("la pantalla se abrió solo para mirar")),
        }
    }

    /// Muestra la imagen de atrás y pasa a dibujar en la otra.
    pub fn presentar(&mut self) -> io::Result<()> {
        let Some(im) = &self.imagenes else {
            return Err(io::Error::other("la pantalla se abrió solo para mirar"));
        };
        let marco = im[self.dos.atras].marco;
        let mut mostrado = false;
        if self.volteo {
            match self.voltear(marco) {
                Ok(()) => {
                    mostrado = true;
                    self.fallos_de_volteo = 0;
                }
                Err(e) => {
                    self.fallos_de_volteo += 1;
                    if self.fallos_de_volteo >= 3 {
                        self.volteo = false;
                        crate::plataforma::registrar(&format!("pantalla: el controlador no cambia de imagen en el refresco ({e}): se pone la imagen directamente"));
                    }
                }
            }
        }
        if !mostrado {
            self.poner_modo(marco)?;
        }
        self.dos.alternar();
        Ok(())
    }

    /// Pide mostrar el marco en el próximo refresco y espera a que ocurra: hasta entonces la
    /// imagen anterior sigue en pantalla y no se puede dibujar encima.
    fn voltear(&self, marco: u32) -> io::Result<()> {
        let fd = self.archivo.as_raw_fd();
        let mut v = Volteo { crtc_id: self.crtc, fb_id: marco, flags: DRM_MODE_PAGE_FLIP_EVENT, ..Default::default() };
        if let Err(e) = pedir(fd, DRM_IOCTL_MODE_PAGE_FLIP, &mut v) {
            if e.raw_os_error() != Some(libc::EBUSY) {
                return Err(e);
            }
            // Todavía no termina el cambio anterior: se espera y se prueba una vez más.
            self.esperar_volteo(Duration::from_millis(100));
            pedir(fd, DRM_IOCTL_MODE_PAGE_FLIP, &mut v)?;
        }
        self.esperar_volteo(Duration::from_millis(100));
        Ok(())
    }

    /// Espera el aviso del kernel de que la imagen nueva ya está en pantalla. `false` si no llegó a tiempo.
    fn esperar_volteo(&self, tope: Duration) -> bool {
        let fd = self.archivo.as_raw_fd();
        let fin = Instant::now() + tope;
        loop {
            let falta = fin.saturating_duration_since(Instant::now()).as_millis() as i32;
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut p, 1, falta) } <= 0 {
                return false;
            }
            // Los avisos vienen uno tras otro: tipo (4 bytes), largo (4 bytes) y sus datos.
            let mut avisos = [0u8; 1024];
            let n = unsafe { libc::read(fd, avisos.as_mut_ptr() as *mut libc::c_void, avisos.len()) };
            if n <= 0 {
                return false;
            }
            if hay_aviso_de_volteo(&avisos[..n as usize]) {
                return true;
            }
            if Instant::now() >= fin {
                return false;
            }
        }
    }

    /// Deja la pantalla en negro (y las dos imágenes pendientes de repintar enteras).
    fn negro(&mut self) -> io::Result<()> {
        let (mem, _) = self.destino()?;
        let Some(im) = &self.imagenes else { return Ok(()) };
        let px = unsafe { std::slice::from_raw_parts_mut(mem as *mut u32, im[self.dos.atras].len / 4) };
        px.fill(self.formato.opaco);
        self.presentar()?;
        self.dos.repintar_todo();
        Ok(())
    }

    /// Enciende o apaga el panel. Al encender queda en negro hasta el próximo fotograma.
    pub fn encender(&mut self, si: bool) -> io::Result<()> {
        if self.imagenes.is_none() {
            return Ok(());
        }
        if !si {
            // Antes de apagar se pinta negro: hay controladores que aceptan la orden de apagar
            // pero no apagan nada (la pantalla que deja el arranque, por ejemplo), y dejarían
            // a la vista lo último que se mostró con el equipo ya bloqueado.
            let _ = self.negro();
        }
        let Some(im) = &self.imagenes else { return Ok(()) };
        if let Some(prop) = self.dpms {
            let mut p = PonerPropiedad { value: if si { DRM_MODE_DPMS_ON } else { DRM_MODE_DPMS_OFF }, prop_id: prop, connector_id: self.conector };
            if pedir(self.archivo.as_raw_fd(), DRM_IOCTL_MODE_SETPROPERTY, &mut p).is_ok() {
                return Ok(());
            }
        }
        // Sin interruptor propio: se quita o se vuelve a poner la resolución completa.
        if si {
            self.poner_modo(im[1 - self.dos.atras].marco)
        } else {
            self.quitar_modo()
        }
    }

    pub fn descripcion(&self) -> String {
        let nombre_modo = texto(&self.modo.name);
        let hz = if self.modo.vrefresh > 0 { format!(" a {} Hz", self.modo.vrefresh) } else { String::new() };
        let mm = if self.mm.0 > 0 && self.mm.1 > 0 { format!(" · panel de {}×{} mm", self.mm.0, self.mm.1) } else { String::new() };
        let imagenes = match &self.imagenes {
            Some(im) => format!(" · {} · filas de {} bytes · 2 imágenes de {} KiB", self.formato.nombre, im[0].paso, im[0].len / 1024),
            None => String::new(),
        };
        let sin_volteo = if self.volteo { "" } else { " · sin cambio de imagen en el refresco" };
        format!("{} · {} · {}×{}{hz} (modo «{nombre_modo}»){mm}{imagenes}{sin_volteo}", self.nombre, self.ruta, self.ancho, self.alto)
    }
}

/// ¿Viene entre estos avisos del kernel el de «la imagen nueva ya está en pantalla»?
pub fn hay_aviso_de_volteo(avisos: &[u8]) -> bool {
    let mut i = 0;
    while i + 8 <= avisos.len() {
        let tipo = u32::from_ne_bytes(avisos[i..i + 4].try_into().unwrap());
        let largo = u32::from_ne_bytes(avisos[i + 4..i + 8].try_into().unwrap()) as usize;
        if tipo == DRM_EVENT_FLIP_COMPLETE {
            return true;
        }
        if largo < 8 {
            break;
        }
        i += largo;
    }
    false
}
