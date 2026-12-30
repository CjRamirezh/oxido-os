//! La pantalla real, sin Android y sin servidor gráfico. Hay tres caminos para llegar al
//! panel, según lo que ofrezca el kernel del equipo:
//!
//! - **DRM/KMS** (`/dev/dri/card0`): el de los kernels actuales. Vive en `kms.rs`.
//! - **Framebuffer clásico** (`/dev/fb0`, o `/dev/graphics/fb0` en Android): una zona de
//!   memoria donde cada número es un píxel.
//! - **ION + DECON**: el de los Samsung Exynos, cuyo framebuffer no sirve (ver más abajo).
//!
//! Aquí se elige el camino y se copia lo dibujado, girándolo si hace falta.

use super::kms::Kms;
use crate::perfil::CaminoDePantalla;
use crate::raster::{Dano, Lienzo};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;

const FBIOGET_VSCREENINFO: libc::c_ulong = 0x4600;
const FBIOPUT_VSCREENINFO: libc::c_ulong = 0x4601;
const FBIOGET_FSCREENINFO: libc::c_ulong = 0x4602;
const FBIOPAN_DISPLAY: libc::c_ulong = 0x4606;
const FBIOBLANK: libc::c_ulong = 0x4611;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Campo {
    offset: u32,
    length: u32,
    msb_right: u32,
}

/// `struct fb_var_screeninfo` del kernel.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct VarInfo {
    xres: u32,
    yres: u32,
    xres_virtual: u32,
    yres_virtual: u32,
    xoffset: u32,
    yoffset: u32,
    bits_per_pixel: u32,
    grayscale: u32,
    red: Campo,
    green: Campo,
    blue: Campo,
    transp: Campo,
    nonstd: u32,
    activate: u32,
    height: u32,
    width: u32,
    accel_flags: u32,
    pixclock: u32,
    left_margin: u32,
    right_margin: u32,
    upper_margin: u32,
    lower_margin: u32,
    hsync_len: u32,
    vsync_len: u32,
    sync: u32,
    vmode: u32,
    rotate: u32,
    colorspace: u32,
    reserved: [u32; 4],
}

/// `struct fb_fix_screeninfo` del kernel.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct FixInfo {
    id: [u8; 16],
    smem_start: libc::c_ulong,
    smem_len: u32,
    tipo: u32,
    type_aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    line_length: u32,
    mmio_start: libc::c_ulong,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
}

// ---------- Pantalla de Samsung (Exynos «DECON») ----------
//
// En la SM-T510 el kernel libera la memoria del framebuffer apenas Android dibuja por
// primera vez, así que escribir en `fb0` no muestra nada. El camino que sí funciona es
// el mismo que usa Android: pedir memoria al asignador del kernel (ION), dibujar ahí y
// entregársela al controlador de pantalla con la orden S3CFB_WIN_CONFIG.
// Las estructuras siguen `drivers/video/fbdev/exynos/dpu_7885/decon.h` del kernel de la
// tablet (variante CONFIG_DPU_20, la del firmware T510XXU5).

/// `struct dpp_params`
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DppParams {
    addr: [u64; 3],
    flip: u32,
    eq_mode: u32,
    comp_src: u32,
    hdr_std: u32,
    min_luminance: u32,
    max_luminance: u32,
}

/// `struct decon_win_rect`
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WinRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

/// `struct decon_frame`
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Marco {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    f_w: u32,
    f_h: u32,
}

/// La parte «buffer» de `struct decon_win_config`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WinBuffer {
    fd_idma: [i32; 3],
    fence_fd: i32,
    rel_fence: i32,
    plane_alpha: i32,
    blending: u32,
    idma_type: u32,
    format: u32,
    dpp_parm: DppParams,
    block_area: WinRect,
    transparent_area: WinRect,
    opaque_area: WinRect,
    src: Marco,
}

/// `struct decon_win_config`
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WinConfig {
    state: u32,
    buf: WinBuffer,
    dst: Marco,
    protection: bool,
    compression: bool,
}

/// `struct decon_win_config_data` (4 ventanas + 1 de salida).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WinConfigData {
    fence: i32,
    fd_odma: i32,
    config: [WinConfig; 5],
    extra: [u32; 8],
}

// Si estas cuentas no dan, el kernel rechazaría la orden: mejor que no compile.
const _: () = assert!(std::mem::size_of::<WinConfig>() == 200);
const _: () = assert!(std::mem::size_of::<WinConfigData>() == 1040);

/// S3CFB_WIN_CONFIG = _IOW('F', 209, struct decon_win_config_data)
const S3CFB_WIN_CONFIG: libc::c_ulong = (1 << 30) | ((std::mem::size_of::<WinConfigData>() as libc::c_ulong) << 16) | ((b'F' as libc::c_ulong) << 8) | 209;
const DECON_WIN_STATE_BUFFER: u32 = 2;
/// Bytes en memoria: rojo, verde, azul, transparencia (lo mismo que usa el dibujante).
/// En esta orden el nombre sigue el convenio de Android (bytes en orden); el kernel lo
/// traduce a su nombre interno ABGR, que es el mismo formato con que TWRP pinta este panel.
const DECON_PIXEL_FORMAT_RGBA_8888: u32 = 2;
/// Canal de entrada IDMA_G0: en este chip va siempre en la ventana 3.
const IDMA_G0: u32 = 0;
const VENTANA: usize = 3;
/// La capa de video va por otro canal (IDMA_G1), en la ventana de más abajo: las ventanas se
/// apilan por su número, la 3 encima. Ese canal no cambia el tamaño de lo que muestra.
const IDMA_G1: u32 = 1;
const VENTANA_DE_VIDEO: usize = 2;
/// Cómo se mezcla una ventana con lo que tiene debajo: nada (la tapa), o según la transparencia
/// de cada píxel, con los colores ya multiplicados por ella (como los guarda el dibujante).
const MEZCLA_NINGUNA: u32 = 0;
const MEZCLA_POR_PIXEL: u32 = 1;
/// Cuatro bytes por píxel con el cuarto sin uso: rojo primero, o azul primero.
const DECON_PIXEL_FORMAT_RGBX_8888: u32 = 6;
const DECON_PIXEL_FORMAT_BGRX_8888: u32 = 7;

/// Una imagen de video lista para mostrarse en su propia capa, por debajo de la interfaz: ya en
/// colores, del tamaño justo y girada como va en el panel. Donde la interfaz es transparente
/// (el hueco que deja el dibujante) se ve esta capa; lo mezcla el controlador de pantalla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capa {
    /// La memoria compartida (ION) donde está la imagen.
    pub fd: i32,
    /// Cuántos píxeles tiene cada fila de esa memoria, y cuántas filas.
    pub ancho: u32,
    pub alto: u32,
    /// El azul va primero en cada píxel (si no, el rojo).
    pub azul_primero: bool,
    /// Dónde va en el panel, en sus píxeles. Su tamaño es el de la parte de la imagen que se muestra.
    pub zona: Zona,
}

/// `struct ion_allocation_data`
#[repr(C)]
struct IonAlloc {
    len: usize,
    align: usize,
    heap_id_mask: u32,
    flags: u32,
    handle: i32,
}

/// `struct ion_fd_data`
#[repr(C)]
struct IonFd {
    handle: i32,
    fd: i32,
}

const fn iowr(tipo: u8, nr: u8, tam: usize) -> libc::c_ulong {
    (3 << 30) | ((tam as libc::c_ulong) << 16) | ((tipo as libc::c_ulong) << 8) | nr as libc::c_ulong
}
const ION_IOC_ALLOC: libc::c_ulong = iowr(b'I', 0, std::mem::size_of::<IonAlloc>());
const ION_IOC_FREE: libc::c_ulong = iowr(b'I', 1, 4);
const ION_IOC_SHARE: libc::c_ulong = iowr(b'I', 4, std::mem::size_of::<IonFd>());

/// Un trozo de memoria del kernel que los chips pueden usar sin copiarla: el controlador de
/// pantalla la muestra, y el decodificador de video deja ahí sus imágenes.
pub(crate) struct BufferIon {
    pub(crate) fd: i32,
    pub(crate) mem: *mut u8,
    pub(crate) len: usize,
}

impl BufferIon {
    pub(crate) fn pedir(ion: i32, len: usize) -> io::Result<BufferIon> {
        // Montón «system» (máscara 1): memoria corriente; el chip la ve a través de su IOMMU.
        let mut a = IonAlloc { len, align: 4096, heap_id_mask: 1, flags: 0, handle: 0 };
        if unsafe { libc::ioctl(ion, ION_IOC_ALLOC as _, &mut a) } != 0 {
            return Err(etapa("pedir memoria de pantalla (ION)"));
        }
        let mut f = IonFd { handle: a.handle, fd: -1 };
        let compartir = unsafe { libc::ioctl(ion, ION_IOC_SHARE as _, &mut f) };
        let error = etapa("compartir la memoria de pantalla");
        let mut h = a.handle;
        unsafe { libc::ioctl(ion, ION_IOC_FREE as _, &mut h) };
        if compartir != 0 || f.fd < 0 {
            return Err(error);
        }
        let mem = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, f.fd, 0) };
        if mem == libc::MAP_FAILED {
            let e = etapa("acceder a la memoria de pantalla (ION)");
            unsafe { libc::close(f.fd) };
            return Err(e);
        }
        Ok(BufferIon { fd: f.fd, mem: mem as *mut u8, len })
    }
}

impl Drop for BufferIon {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.mem as *mut libc::c_void, self.len);
            libc::close(self.fd);
        }
    }
}

/// La cuenta de dos imágenes que se alternan: una está en pantalla y en la otra se dibuja
/// el fotograma siguiente. La de atrás siempre tiene dos fotogramas de atraso, así que hay
/// que copiarle lo que cambió ahora y también lo que cambió en el fotograma anterior.
/// Un rectángulo del panel, en sus píxeles: de `x0` a `x1` y de `y0` a `y1`, sin incluir los finales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zona {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Zona {
    pub fn todo(w: usize, h: usize) -> Zona {
        Zona { x0: 0, y0: 0, x1: w, y1: h }
    }

    /// El rectángulo más chico que contiene a los dos.
    pub fn unir(self, o: Zona) -> Zona {
        Zona { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }

    /// Recortada al panel.
    pub fn dentro_de(self, w: usize, h: usize) -> Zona {
        Zona { x0: self.x0.min(w), y0: self.y0.min(h), x1: self.x1.min(w), y1: self.y1.min(h) }
    }

    pub fn pixeles(self) -> usize {
        self.x1.saturating_sub(self.x0) * self.y1.saturating_sub(self.y0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DosImagenes {
    /// Cuál se está dibujando ahora.
    pub atras: usize,
    /// Lo que cambió en el fotograma anterior (hay que repetirlo en la otra imagen).
    danio_previo: Option<Zona>,
    /// Fotogramas enteros que faltan por copiar (los dos primeros, y tras un giro).
    completos: u8,
}

impl DosImagenes {
    /// `atras` es la imagen donde se dibuja primero.
    pub fn nuevo(atras: usize) -> Self {
        DosImagenes { atras, danio_previo: None, completos: 2 }
    }

    /// Dadas las filas del panel que cambiaron en este fotograma (`None` = todas), dice
    /// cuáles hay que copiar a la imagen de atrás (`None` = todas).
    pub fn filas_por_copiar(&mut self, ahora: Option<(usize, usize)>) -> Option<(usize, usize)> {
        self.zona_por_copiar(ahora.map(|(y0, y1)| Zona { x0: 0, y0, x1: usize::MAX, y1 })).map(|z| (z.y0, z.y1))
    }

    /// Lo mismo con el rectángulo entero: dada la zona del panel que cambió en este fotograma
    /// (`None` = todo), dice cuál hay que copiar a la imagen de atrás (`None` = todo). Es la
    /// de ahora más la del fotograma anterior, que la imagen de atrás todavía no tiene.
    pub fn zona_por_copiar(&mut self, ahora: Option<Zona>) -> Option<Zona> {
        let copiar = if self.completos > 0 {
            self.completos -= 1;
            None
        } else {
            match (ahora, self.danio_previo) {
                (Some(a), Some(p)) => Some(a.unir(p)),
                _ => None,
            }
        };
        self.danio_previo = ahora;
        copiar
    }

    /// La imagen de atrás pasó a pantalla: ahora se dibuja en la otra.
    pub fn alternar(&mut self) {
        self.atras = 1 - self.atras;
    }

    /// Tras un giro (o al despertar) hay que volver a copiar las dos imágenes enteras.
    pub fn repintar_todo(&mut self) {
        self.completos = 2;
        self.danio_previo = None;
    }
}

/// Las dos imágenes del camino de Samsung.
struct Decon {
    buffers: [BufferIon; 2],
    dos: DosImagenes,
    /// La capa de video que se muestra debajo de la interfaz, si hay una.
    capa: Option<Capa>,
    /// Ya se entregó alguna imagen: la otra (la que no es «de atrás») está en pantalla.
    presentada: bool,
    /// El aviso («valla») de que la última entrega ya está en pantalla, si todavía no se esperó.
    valla: i32,
}

impl Decon {
    /// Espera a que la última entrega esté en pantalla. Hasta entonces sigue a la vista la
    /// imagen anterior, y no se puede escribir en ella. Se espera recién cuando hace falta
    /// (antes de escribir de nuevo o de entregar otra) y no apenas se entrega: así, entre un
    /// cuadro de video y el siguiente, el sistema no se queda parado esperando el refresco.
    fn esperar_valla(&mut self) {
        if self.valla >= 0 {
            let mut p = libc::pollfd { fd: self.valla, events: libc::POLLIN, revents: 0 };
            unsafe {
                libc::poll(&mut p, 1, 100);
                libc::close(self.valla);
            }
            self.valla = -1;
        }
    }
}

impl Drop for Decon {
    fn drop(&mut self) {
        if self.valla >= 0 {
            unsafe { libc::close(self.valla) };
        }
    }
}

/// El último error del sistema, diciendo en qué paso ocurrió.
fn etapa(paso: &str) -> io::Error {
    let e = io::Error::last_os_error();
    io::Error::new(e.kind(), format!("al {paso}: {e}"))
}

/// Hacia dónde queda «arriba» respecto del panel (que es vertical: 1200×1920).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Giro {
    /// Vertical, como viene el panel.
    Normal,
    /// Horizontal: lo dibujado gira 90° a la derecha.
    Derecha,
    /// Vertical, cabeza abajo.
    Invertido,
    /// Horizontal hacia el otro lado.
    Izquierda,
}

impl Giro {
    pub fn desde(texto: &str) -> Option<Giro> {
        Some(match texto {
            "0" | "normal" | "vertical" => Giro::Normal,
            "90" | "derecha" | "horizontal" => Giro::Derecha,
            "180" | "invertido" => Giro::Invertido,
            "270" | "izquierda" => Giro::Izquierda,
            _ => return None,
        })
    }

    /// El giro con que lo dibujado queda derecho cuando ese borde del panel apunta al cielo.
    pub fn con_arriba(lado: crate::movimiento::Lado) -> Giro {
        use crate::movimiento::Lado;
        match lado {
            Lado::Arriba => Giro::Normal,
            Lado::Derecha => Giro::Derecha,
            Lado::Abajo => Giro::Invertido,
            Lado::Izquierda => Giro::Izquierda,
        }
    }

    pub fn siguiente(self) -> Giro {
        match self {
            Giro::Normal => Giro::Derecha,
            Giro::Derecha => Giro::Invertido,
            Giro::Invertido => Giro::Izquierda,
            Giro::Izquierda => Giro::Normal,
        }
    }

    /// Tamaño de lo que se dibuja para un panel de `ancho`×`alto`.
    pub fn logico(self, ancho: usize, alto: usize) -> (usize, usize) {
        match self {
            Giro::Normal | Giro::Invertido => (ancho, alto),
            Giro::Derecha | Giro::Izquierda => (alto, ancho),
        }
    }

    /// Una zona de lo dibujado, llevada a píxeles del panel (de `w`×`h`).
    pub fn zona_del_panel(self, d: Dano, w: usize, h: usize) -> Zona {
        let z = match self {
            Giro::Normal => Zona { x0: d.x0, y0: d.y0, x1: d.x1, y1: d.y1 },
            Giro::Invertido => Zona { x0: w.saturating_sub(d.x1), y0: h.saturating_sub(d.y1), x1: w.saturating_sub(d.x0), y1: h.saturating_sub(d.y0) },
            // Panel (x, y) ← dibujo (y, w-1-x).
            Giro::Derecha => Zona { x0: w.saturating_sub(d.y1), y0: d.x0, x1: w.saturating_sub(d.y0), y1: d.x1 },
            // Panel (x, y) ← dibujo (h-1-y, x).
            Giro::Izquierda => Zona { x0: d.y0, y0: h.saturating_sub(d.x1), x1: d.y1, y1: h.saturating_sub(d.x0) },
        };
        z.dentro_de(w, h)
    }

    /// Un punto del panel (donde tocó el dedo) llevado a lo que se dibuja.
    pub fn panel_a_logico(self, x: f32, y: f32, ancho: f32, alto: f32) -> (f32, f32) {
        match self {
            Giro::Normal => (x, y),
            Giro::Derecha => (y, ancho - x),
            Giro::Invertido => (ancho - x, alto - y),
            Giro::Izquierda => (alto - y, x),
        }
    }
}

/// El framebuffer del kernel, abierto: lo usan el camino clásico y el de Samsung.
struct Fb {
    archivo: File,
    /// Memoria del framebuffer clásico (nula si se usa el camino de Samsung o el kernel no la entrega).
    mem: *mut u8,
    mem_len: usize,
    var: VarInfo,
    paso: usize,
    /// Posición (en bits) de rojo, verde y azul dentro de cada píxel de 32 bits.
    rojo: u32,
    verde: u32,
    azul: u32,
    opaco: u32,
}

impl Fb {
    /// Enciende (o apaga) el panel.
    fn encender(&self, si: bool) -> io::Result<()> {
        // FB_BLANK_UNBLANK = 0, FB_BLANK_POWERDOWN = 4.
        let modo: libc::c_ulong = if si { 0 } else { 4 };
        if unsafe { libc::ioctl(self.archivo.as_raw_fd(), FBIOBLANK as _, modo) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Deja la pantalla en negro.
    fn negro(&self, alto: usize) {
        if self.mem.is_null() || self.paso * alto > self.mem_len {
            return;
        }
        let px = unsafe { std::slice::from_raw_parts_mut(self.mem as *mut u32, self.paso * alto / 4) };
        px.fill(self.opaco);
        let _ = self.presentar();
    }

    /// Le dice al kernel que muestre la memoria (hay controladores que no la refrescan solos).
    fn presentar(&self) -> io::Result<()> {
        let mut v = self.var;
        v.xoffset = 0;
        v.yoffset = 0;
        v.activate = 0; // FB_ACTIVATE_NOW
        let fd = self.archivo.as_raw_fd();
        if unsafe { libc::ioctl(fd, FBIOPAN_DISPLAY as _, &v) } != 0 {
            let e = io::Error::last_os_error();
            // Algunos controladores no tienen «pan» pero aceptan volver a poner el modo.
            if unsafe { libc::ioctl(fd, FBIOPUT_VSCREENINFO as _, &v) } != 0 {
                return Err(e);
            }
        }
        Ok(())
    }
}

impl Drop for Fb {
    fn drop(&mut self) {
        if !self.mem.is_null() {
            unsafe {
                libc::munmap(self.mem as *mut libc::c_void, self.mem_len);
            }
        }
    }
}

/// Por cuál de los tres caminos se llega al panel.
enum Salida {
    Clasico(Fb),
    Decon(Fb, Decon),
    Kms(Kms),
}

/// Qué pantalla abrir y cómo.
#[derive(Clone, Copy, Debug)]
pub struct Pedido<'a> {
    /// Ruta dada a mano (`/dev/fb0`, `/dev/dri/card0`). `None` = buscarla.
    pub ruta: Option<&'a str>,
    /// El camino que pide el perfil del equipo (`Auto` = decidir según lo que ofrezca el kernel).
    pub camino: CaminoDePantalla,
    /// Con DRM/KMS: el formato de píxel a probar primero (`None` = el orden de siempre).
    pub formato: Option<&'a str>,
    /// Solo averiguar qué pantalla hay, sin cambiar nada en el equipo.
    pub solo_mirar: bool,
}

pub struct Pantalla {
    salida: Salida,
    pub ancho: usize,
    pub alto: usize,
    pub nombre: String,
}

impl Pantalla {
    /// Abre la pantalla del kernel por el camino que corresponda.
    pub fn abrir(p: &Pedido) -> io::Result<Pantalla> {
        // Una ruta dada a mano dice sola de qué camino es.
        let camino = match p.ruta {
            Some(r) if r.starts_with("/dev/dri/") => CaminoDePantalla::Kms,
            Some(_) if p.camino == CaminoDePantalla::Kms => CaminoDePantalla::Auto,
            _ => p.camino,
        };
        match camino {
            CaminoDePantalla::Kms => Kms::abrir(p.ruta, p.formato, p.solo_mirar).map(Self::con_kms),
            CaminoDePantalla::Decon | CaminoDePantalla::Framebuffer => Self::abrir_fb(p.ruta, camino),
            CaminoDePantalla::Auto => {
                // Si hay una ruta de framebuffer dada a mano, o la pantalla la maneja el
                // controlador de Samsung, va por el framebuffer (que elige el camino de Samsung).
                if p.ruta.is_some() || RUTAS_FB.iter().any(|r| Self::controlador_es_decon(r)) {
                    return Self::abrir_fb(p.ruta, camino);
                }
                // Si no, primero DRM/KMS, que es lo que traen los kernels actuales, y el
                // framebuffer clásico queda de respaldo.
                match Kms::abrir(None, p.formato, p.solo_mirar) {
                    Ok(k) => Ok(Self::con_kms(k)),
                    Err(kms) => match Self::abrir_fb(None, camino) {
                        Ok(pantalla) => {
                            if !super::kms::tarjetas().is_empty() {
                                crate::plataforma::registrar(&format!("pantalla: DRM/KMS no sirvió ({kms}): se usa el framebuffer clásico"));
                            }
                            Ok(pantalla)
                        }
                        Err(fb) => Err(io::Error::new(fb.kind(), format!("{fb}; y por DRM/KMS tampoco: {kms}"))),
                    },
                }
            }
        }
    }

    fn con_kms(k: Kms) -> Pantalla {
        Pantalla { ancho: k.ancho, alto: k.alto, nombre: k.nombre.clone(), salida: Salida::Kms(k) }
    }

    /// Abre el framebuffer del kernel. Prueba la ruta de Android y la de Linux corriente.
    fn abrir_fb(ruta: Option<&str>, camino: CaminoDePantalla) -> io::Result<Pantalla> {
        let rutas: Vec<&str> = match ruta {
            Some(r) => vec![r],
            None => RUTAS_FB.to_vec(),
        };
        let mut ultimo = io::Error::new(io::ErrorKind::NotFound, "no hay pantalla del kernel (framebuffer)");
        for r in rutas {
            match OpenOptions::new().read(true).write(true).open(r) {
                Ok(f) => return Self::con_archivo(f, r, camino),
                Err(e) => ultimo = io::Error::new(e.kind(), format!("{r}: {e}")),
            }
        }
        Err(ultimo)
    }

    /// ¿Maneja esta pantalla el controlador DECON de Samsung? (Lo dice el propio kernel.)
    fn controlador_es_decon(ruta: &str) -> bool {
        let nombre = Path::new(ruta).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        std::fs::read_link(format!("/sys/class/graphics/{nombre}/device/driver"))
            .ok()
            .and_then(|d| d.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            .is_some_and(|n| n.contains("decon"))
    }

    fn con_archivo(archivo: File, ruta: &str, camino: CaminoDePantalla) -> io::Result<Pantalla> {
        let fd = archivo.as_raw_fd();
        let mut var = VarInfo::default();
        let mut fix: FixInfo = unsafe { std::mem::zeroed() };
        unsafe {
            if libc::ioctl(fd, FBIOGET_VSCREENINFO as _, &mut var) != 0 {
                return Err(etapa("leer el modo de pantalla"));
            }
            if libc::ioctl(fd, FBIOGET_FSCREENINFO as _, &mut fix) != 0 {
                return Err(etapa("leer los datos fijos de la pantalla"));
            }
        }
        if var.bits_per_pixel != 32 {
            return Err(io::Error::other(format!("pantalla de {} bits por píxel: solo se admite 32", var.bits_per_pixel)));
        }
        let paso = if fix.line_length > 0 { fix.line_length as usize } else { var.xres as usize * 4 };
        let mem_len = if fix.smem_len > 0 { fix.smem_len as usize } else { paso * var.yres_virtual.max(var.yres) as usize };
        crate::plataforma::registrar(&format!(
            "framebuffer {ruta}: {}x{} virtual {}x{} · {} bpp · línea {} · memoria del kernel {} bytes · R@{} G@{} B@{} A@{}/{}",
            var.xres, var.yres, var.xres_virtual, var.yres_virtual, var.bits_per_pixel, fix.line_length, fix.smem_len,
            var.red.offset, var.green.offset, var.blue.offset, var.transp.offset, var.transp.length
        ));
        // En la SM-T510 se usa siempre el camino de Samsung (memoria ION entregada al controlador
        // DECON), el mismo de Android: es el que está comprobado y no depende de si el kernel
        // conserva o no la memoria del framebuffer. (Además, en ese equipo el framebuffer clásico
        // informa mal el orden de los colores: TWRP tiene que corregirlo a mano.) Lo pide el
        // perfil del equipo; si el perfil no dice (un equipo sin perfil), se mira qué controlador
        // maneja la pantalla.
        let quiere_decon = match camino {
            CaminoDePantalla::Decon => true,
            CaminoDePantalla::Auto => Self::controlador_es_decon(ruta),
            CaminoDePantalla::Framebuffer | CaminoDePantalla::Kms => false,
        };
        let mut decon = None;
        let mut error_decon = None;
        if quiere_decon && Path::new("/dev/ion").exists() && std::env::var_os("OXIDO_FB_CLASICO").is_none() {
            // Con margen: si el chip leyera un poco más allá de la imagen, que no se salga de la memoria.
            match Self::abrir_decon((var.xres as usize * var.yres as usize * 4 + 256 * 1024).next_multiple_of(4096)) {
                Ok(d) => {
                    crate::plataforma::registrar("pantalla: usando ION + DECON (Samsung)");
                    decon = Some(d);
                }
                Err(e) => error_decon = Some(e),
            }
        }
        let mut mem = std::ptr::null_mut();
        if decon.is_none() {
            mem = unsafe { libc::mmap(std::ptr::null_mut(), mem_len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0) };
            if mem == libc::MAP_FAILED {
                let clasico = etapa(&format!("acceder a la memoria de la pantalla ({mem_len} bytes)"));
                return Err(match error_decon {
                    Some(e) => io::Error::new(e.kind(), format!("{clasico}; y el camino de Samsung tampoco: {e}")),
                    None => clasico,
                });
            }
        }
        let nombre = String::from_utf8_lossy(&fix.id).trim_end_matches('\0').to_string();
        let opaco = if var.transp.length > 0 { ((1u32 << var.transp.length) - 1) << var.transp.offset } else { 0xFF00_0000 };
        let fb = Fb { archivo, mem: mem as *mut u8, mem_len, paso, rojo: var.red.offset, verde: var.green.offset, azul: var.blue.offset, opaco, var };
        Ok(Pantalla {
            ancho: var.xres as usize,
            alto: var.yres as usize,
            nombre: if nombre.is_empty() { ruta.to_string() } else { nombre },
            salida: match decon {
                Some(d) => Salida::Decon(fb, d),
                None => Salida::Clasico(fb),
            },
        })
    }

    fn abrir_decon(len: usize) -> io::Result<Decon> {
        let ion = OpenOptions::new().read(true).open("/dev/ion").map_err(|e| io::Error::new(e.kind(), format!("/dev/ion: {e}")))?;
        let fd = ion.as_raw_fd();
        let a = BufferIon::pedir(fd, len)?;
        let b = BufferIon::pedir(fd, len)?;
        Ok(Decon { buffers: [a, b], dos: DosImagenes::nuevo(0), capa: None, presentada: false, valla: -1 })
    }

    /// Qué camino se usa para llegar al panel.
    pub fn camino(&self) -> &'static str {
        match &self.salida {
            Salida::Decon(..) => "ION + DECON (Samsung)",
            Salida::Clasico(_) => "framebuffer",
            Salida::Kms(_) => "DRM/KMS",
        }
    }

    pub fn descripcion(&self) -> String {
        let fb = match &self.salida {
            Salida::Kms(k) => return k.descripcion(),
            Salida::Clasico(fb) | Salida::Decon(fb, _) => fb,
        };
        format!(
            "{} · {}×{} (virtual {}×{}) · {} bpp · línea de {} bytes · memoria {} KiB · R@{} G@{} B@{} A@{}/{}",
            self.nombre,
            self.ancho,
            self.alto,
            fb.var.xres_virtual,
            fb.var.yres_virtual,
            fb.var.bits_per_pixel,
            fb.paso,
            fb.mem_len / 1024,
            fb.rojo,
            fb.verde,
            fb.azul,
            fb.var.transp.offset,
            fb.var.transp.length,
        )
    }

    /// Enciende (o apaga) el panel.
    pub fn encender(&mut self, si: bool) -> io::Result<()> {
        let alto = self.alto;
        match &mut self.salida {
            Salida::Kms(k) => k.encender(si),
            Salida::Clasico(fb) => {
                if !si {
                    // Hay controladores que no saben apagar el panel: que al menos no quede
                    // a la vista lo último que se mostró con el equipo ya bloqueado.
                    fb.negro(alto);
                }
                fb.encender(si)
            }
            Salida::Decon(fb, _) => fb.encender(si),
        }
    }

    /// Copia lo dibujado a la pantalla, girándolo si hace falta, y le pide al kernel mostrarlo.
    /// `dano` es la zona de lo dibujado que cambió (`None` = copiar todo).
    pub fn mostrar(&mut self, lienzo: &Lienzo, giro: Giro, dano: Option<Dano>) -> io::Result<()> {
        let (lw, lh) = giro.logico(self.ancho, self.alto);
        if lienzo.ancho != lw || lienzo.alto != lh {
            return Err(io::Error::other("lo dibujado no tiene el tamaño de la pantalla"));
        }
        let (w, h) = (self.ancho, self.alto);
        // La zona que cambió, llevada a píxeles del panel según el giro.
        let zona = dano.map(|d| giro.zona_del_panel(d, w, h));
        // Destino: dónde se escribe, cuánto mide cada fila, dónde va cada color dentro del
        // píxel (rojo, verde, azul y los bits de «opaco») y qué zona hay que copiar.
        let (mem, paso, formato, zona) = match &mut self.salida {
            // Con dos imágenes alternadas (Samsung y DRM/KMS) se dibuja en la de atrás.
            Salida::Decon(_, d) => {
                // La imagen de atrás puede estar todavía en pantalla, si la entrega anterior no se ha mostrado.
                d.esperar_valla();
                let copiar = d.dos.zona_por_copiar(zona);
                // Con una capa de video debajo, la transparencia de cada píxel se respeta (el
                // hueco del video va transparente); sin ella, todo se marca opaco.
                let opaco = if d.capa.is_some() { 0 } else { 0xFF00_0000u32 };
                (d.buffers[d.dos.atras].mem, w * 4, (0, 8, 16, opaco), copiar)
            }
            Salida::Kms(k) => {
                let (mem, paso) = k.destino()?;
                let f = k.formato;
                (mem, paso, (f.rojo, f.verde, f.azul, f.opaco), k.dos.zona_por_copiar(zona))
            }
            // El framebuffer clásico es una sola imagen: la que está en pantalla.
            Salida::Clasico(fb) => {
                if fb.paso * h > fb.mem_len {
                    return Err(io::Error::other("la memoria de la pantalla es más chica que la imagen"));
                }
                (fb.mem, fb.paso, (fb.rojo, fb.verde, fb.azul, fb.opaco), zona)
            }
        };
        let zona = zona.unwrap_or(Zona::todo(w, h)).dentro_de(w, h);
        if zona.pixeles() > 0 {
            // (La memoria de la pantalla mide al menos `paso` × `h` bytes: se pidió así.)
            unsafe { copiar_zona(lienzo, giro, w, h, zona, mem, paso, formato) };
        }
        self.presentar()
    }

    /// Le pide al kernel que muestre lo recién copiado.
    pub fn presentar(&mut self) -> io::Result<()> {
        let (w, h) = (self.ancho as u32, self.alto as u32);
        match &mut self.salida {
            Salida::Decon(fb, d) => presentar_decon(fb.archivo.as_raw_fd(), d, w, h, true),
            Salida::Kms(k) => k.presentar(),
            Salida::Clasico(fb) => fb.presentar(),
        }
    }

    /// ¿Sabe esta pantalla mostrar una capa de video por debajo de la interfaz?
    pub fn admite_capa(&self) -> bool {
        matches!(self.salida, Salida::Decon(..))
    }

    /// Pone, cambia o quita la capa de video. Vale desde la próxima vez que se muestre algo
    /// (`mostrar`, o `mostrar_la_capa` si la interfaz no cambió). Devuelve si la pantalla la aceptó:
    /// una capa que no cabe en el panel, o demasiado chica para el controlador, no se pone.
    pub fn poner_capa(&mut self, capa: Option<Capa>) -> bool {
        let (w, h) = (self.ancho, self.alto);
        let Salida::Decon(_, d) = &mut self.salida else { return false };
        let cabe = |c: &Capa| {
            let (cw, ch) = (c.zona.x1.saturating_sub(c.zona.x0), c.zona.y1.saturating_sub(c.zona.y0));
            c.fd >= 0 && cw >= 16 && ch >= 16 && c.zona.x1 <= w && c.zona.y1 <= h && cw <= c.ancho as usize && ch <= c.alto as usize
        };
        let nueva = capa.filter(cabe);
        // Al aparecer o desaparecer la capa cambia cómo se marcan los píxeles de la interfaz
        // (opacos todos, o cada uno con su transparencia): las dos imágenes se copian de nuevo.
        if nueva.is_some() != d.capa.is_some() {
            d.dos.repintar_todo();
        }
        d.capa = nueva;
        nueva.is_some() == capa.is_some()
    }

    /// Muestra la capa de video que se haya puesto, con la interfaz tal como está en pantalla
    /// (para cuando cambió la imagen del video y la interfaz no).
    pub fn mostrar_la_capa(&mut self) -> io::Result<()> {
        let (w, h) = (self.ancho as u32, self.alto as u32);
        match &mut self.salida {
            Salida::Decon(fb, d) if d.presentada => presentar_decon(fb.archivo.as_raw_fd(), d, w, h, false),
            _ => Ok(()),
        }
    }

    /// Tras un giro (o al despertar) hay que volver a copiar las dos imágenes enteras.
    pub fn repintar_todo(&mut self) {
        match &mut self.salida {
            Salida::Decon(_, d) => d.dos.repintar_todo(),
            Salida::Kms(k) => k.dos.repintar_todo(),
            Salida::Clasico(_) => {}
        }
    }
}

/// Dónde buscar el framebuffer: la ruta de Android y la de Linux corriente.
const RUTAS_FB: [&str; 2] = ["/dev/graphics/fb0", "/dev/fb0"];

/// Un píxel de lo dibujado (rojo en los 8 bits de abajo, luego verde y azul) llevado al
/// formato de la pantalla: cada color a su posición, más los bits de «opaco».
#[inline]
pub fn pixel_de_pantalla(p: u32, rojo: u32, verde: u32, azul: u32, opaco: u32) -> u32 {
    if rojo == 0 && verde == 8 && azul == 16 {
        p | opaco
    } else {
        ((p & 255) << rojo) | (((p >> 8) & 255) << verde) | (((p >> 16) & 255) << azul) | opaco
    }
}

/// Entrega la imagen de atrás al controlador de Samsung y pasa a dibujar en la otra. Con
/// `nueva` en falso entrega de nuevo la que ya está en pantalla (cambió solo la capa de video).
/// Cada entrega describe la pantalla entera: la interfaz y, si hay, la capa de video debajo.
fn presentar_decon(fd: i32, d: &mut Decon, w: u32, h: u32, nueva: bool) -> io::Result<()> {
    // De a una: la entrega anterior tiene que estar ya en pantalla.
    d.esperar_valla();
    let marco = Marco { x: 0, y: 0, w, h, f_w: w, f_h: h };
    let mut datos = WinConfigData { fence: -1, fd_odma: -1, ..Default::default() };
    for c in datos.config.iter_mut() {
        c.buf.fd_idma = [-1; 3];
        c.buf.fence_fd = -1;
        c.buf.rel_fence = -1;
    }
    let c = &mut datos.config[VENTANA];
    c.state = DECON_WIN_STATE_BUFFER;
    c.buf.fd_idma[0] = d.buffers[if nueva { d.dos.atras } else { 1 - d.dos.atras }].fd;
    c.buf.plane_alpha = 255;
    // Sin capa de video debajo la imagen es opaca y no se mezcla con nada.
    c.buf.blending = if d.capa.is_some() { MEZCLA_POR_PIXEL } else { MEZCLA_NINGUNA };
    c.buf.idma_type = IDMA_G0;
    c.buf.format = DECON_PIXEL_FORMAT_RGBA_8888;
    c.buf.src = marco;
    c.dst = marco;
    if let Some(capa) = d.capa {
        // (Ya se revisó en `poner_capa` que cabe: un pedido que el controlador rechaza deja mal
        // sus avisos de sincronía de ahí en adelante.)
        let (cw, ch) = ((capa.zona.x1 - capa.zona.x0) as u32, (capa.zona.y1 - capa.zona.y0) as u32);
        let c = &mut datos.config[VENTANA_DE_VIDEO];
        c.state = DECON_WIN_STATE_BUFFER;
        c.buf.fd_idma[0] = capa.fd;
        c.buf.plane_alpha = 255;
        c.buf.blending = MEZCLA_NINGUNA;
        c.buf.idma_type = IDMA_G1;
        c.buf.format = if capa.azul_primero { DECON_PIXEL_FORMAT_BGRX_8888 } else { DECON_PIXEL_FORMAT_RGBX_8888 };
        c.buf.src = Marco { x: 0, y: 0, w: cw, h: ch, f_w: capa.ancho, f_h: capa.alto };
        c.dst = Marco { x: capa.zona.x0 as i32, y: capa.zona.y0 as i32, w: cw, h: ch, f_w: w, f_h: h };
    }
    if unsafe { libc::ioctl(fd, S3CFB_WIN_CONFIG as _, &mut datos) } != 0 {
        return Err(etapa("entregar la imagen al controlador de pantalla (S3CFB_WIN_CONFIG)"));
    }
    // El kernel devuelve «vallas» (avisos de sincronía) como descriptores: la general
    // avisa cuando la imagen ya está en pantalla. Se guarda para esperarla cuando haga falta.
    d.valla = datos.fence;
    for c in datos.config.iter() {
        if c.buf.rel_fence >= 0 {
            unsafe { libc::close(c.buf.rel_fence) };
        }
    }
    if nueva {
        d.dos.alternar();
        d.presentada = true;
    }
    Ok(())
}

/// De a cuántos píxeles por lado se copia una imagen girada (ver `copiar_zona`).
const BALDOSA: usize = 32;
/// Con menos píxeles que esto, repartir la copia entre hilos cuesta más de lo que ahorra.
const POCOS_PIXELES: usize = 96 * 1024;

/// Copia una zona del panel (de `w`×`h` píxeles) desde lo dibujado a la memoria de la
/// pantalla, girándola si hace falta y pasando cada píxel a su formato.
///
/// Girada un cuarto de vuelta, cada fila del panel sale de una *columna* de lo dibujado, y
/// leer una columna de punta a punta es saltar por toda la memoria: cada píxel queda lejos del
/// anterior y el procesador no alcanza a tenerlo a mano. Por eso se copia de a baldosas chicas:
/// dentro de una, lo que se lee y lo que se escribe cabe en la memoria más rápida del
/// procesador. En la SM-T510, la pantalla entera girada pasó de 23 ms a unos pocos.
///
/// Las zonas grandes se reparten entre los núcleos, por franjas de filas del panel.
///
/// # Seguridad
/// `mem` tiene que apuntar a por lo menos `paso` × `h` bytes escribibles, con `paso` ≥ `w` × 4,
/// y `zona` tiene que caber en el panel.
pub unsafe fn copiar_zona(lienzo: &Lienzo, giro: Giro, w: usize, h: usize, zona: Zona, mem: *mut u8, paso: usize, formato: (u32, u32, u32, u32)) {
    let (rojo, verde, azul, opaco) = formato;
    let hilos = if zona.pixeles() < POCOS_PIXELES { 1 } else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8) };
    let filas = zona.y1 - zona.y0;
    // Franjas de un múltiplo de la baldosa, para que cada hilo trabaje con baldosas enteras.
    let por_hilo = filas.div_ceil(hilos).next_multiple_of(BALDOSA);
    let mem_dir = mem as usize;
    let franja = |y0: usize, y1: usize| {
        let z = Zona { y0, y1, ..zona };
        // El formato corriente (rojo en el byte bajo) no pide más que marcar el píxel como
        // opaco: se trata aparte para que el compilador lo haga de a varios píxeles.
        if (rojo, verde, azul) == (0, 8, 16) {
            unsafe { copiar_franja(lienzo, giro, w, h, z, mem_dir as *mut u8, paso, |p| p | opaco) }
        } else {
            unsafe { copiar_franja(lienzo, giro, w, h, z, mem_dir as *mut u8, paso, |p| pixel_de_pantalla(p, rojo, verde, azul, opaco)) }
        }
    };
    if hilos == 1 || filas <= por_hilo {
        return franja(zona.y0, zona.y1);
    }
    std::thread::scope(|s| {
        let franja = &franja;
        let mut y = zona.y0;
        while y < zona.y1 {
            let fin = (y + por_hilo).min(zona.y1);
            // Cada hilo escribe filas distintas de la memoria de la pantalla.
            s.spawn(move || franja(y, fin));
            y = fin;
        }
    });
}

/// La copia de una franja, en un solo hilo. (Ver `copiar_zona`.)
#[inline(always)]
unsafe fn copiar_franja(lienzo: &Lienzo, giro: Giro, w: usize, h: usize, z: Zona, mem: *mut u8, paso: usize, conv: impl Fn(u32) -> u32) {
    let lw = lienzo.ancho;
    let px = &lienzo.px;
    let fila_de_destino = |y: usize| unsafe { std::slice::from_raw_parts_mut(mem.add(y * paso) as *mut u32, w) };
    match giro {
        Giro::Normal => {
            for y in z.y0..z.y1 {
                for (d, s) in fila_de_destino(y)[z.x0..z.x1].iter_mut().zip(&px[y * lw + z.x0..y * lw + z.x1]) {
                    *d = conv(*s);
                }
            }
        }
        Giro::Invertido => {
            // Panel (x, y) ← dibujo (w-1-x, h-1-y).
            for y in z.y0..z.y1 {
                let origen = &px[(h - 1 - y) * lw + (w - z.x1)..(h - 1 - y) * lw + (w - z.x0)];
                for (d, s) in fila_de_destino(y)[z.x0..z.x1].iter_mut().zip(origen.iter().rev()) {
                    *d = conv(*s);
                }
            }
        }
        Giro::Derecha | Giro::Izquierda => {
            let mut yb = z.y0;
            while yb < z.y1 {
                let yf = (yb + BALDOSA).min(z.y1);
                let mut xb = z.x0;
                while xb < z.x1 {
                    let xf = (xb + BALDOSA).min(z.x1);
                    for x in xb..xf {
                        // Una columna del panel sale de un trozo de una fila de lo dibujado, que
                        // se lee de corrido; lo que se escribe salta de fila en fila, pero
                        // dentro de la baldosa.
                        if giro == Giro::Derecha {
                            // Panel (x, y) ← dibujo (y, w-1-x).
                            let origen = &px[(w - 1 - x) * lw + yb..(w - 1 - x) * lw + yf];
                            for (i, s) in origen.iter().enumerate() {
                                unsafe { *(mem.add((yb + i) * paso) as *mut u32).add(x) = conv(*s) };
                            }
                        } else {
                            // Panel (x, y) ← dibujo (h-1-y, x).
                            let origen = &px[x * lw + (h - yf)..x * lw + (h - yb)];
                            for (i, s) in origen.iter().rev().enumerate() {
                                unsafe { *(mem.add((yb + i) * paso) as *mut u32).add(x) = conv(*s) };
                            }
                        }
                    }
                    xb = xf;
                }
                yb = yf;
            }
        }
    }
}

/// Mide cuánto tarda copiar a la pantalla un fotograma entero de `w`×`h` píxeles, con cada giro:
/// de la manera simple (fila por fila, que es como se hacía) y como se hace ahora. No toca la
/// pantalla: copia a una imagen en memoria. Devuelve, por giro, los milisegundos de cada manera.
pub fn medir_copia(w: usize, h: usize, veces: u32) -> Vec<(Giro, f64, f64)> {
    let veces = veces.max(1);
    let formato = (0, 8, 16, 0xFF00_0000u32);
    let mut destino = vec![0u32; w * h];
    let hilos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
    [Giro::Normal, Giro::Derecha, Giro::Invertido, Giro::Izquierda]
        .into_iter()
        .map(|giro| {
            let (lw, lh) = giro.logico(w, h);
            let mut lienzo = Lienzo::nuevo(lw, lh);
            for (i, p) in lienzo.px.iter_mut().enumerate() {
                *p = (i as u32).wrapping_mul(2_654_435_761);
            }
            let dir = destino.as_mut_ptr() as usize;
            // La manera simple: cada hilo arma sus filas del panel, píxel por píxel.
            let simple = std::time::Instant::now();
            for _ in 0..veces {
                let por_hilo = h.div_ceil(hilos);
                std::thread::scope(|s| {
                    for i in 0..hilos {
                        let (a, b, lienzo) = (i * por_hilo, ((i + 1) * por_hilo).min(h), &lienzo);
                        s.spawn(move || {
                            let conv: &dyn Fn(u32) -> u32 = &|p| pixel_de_pantalla(p, formato.0, formato.1, formato.2, formato.3);
                            for y in a..b {
                                let fila = unsafe { std::slice::from_raw_parts_mut((dir + y * w * 4) as *mut u32, w) };
                                fila_del_panel(lienzo, giro, w, h, y, fila, conv);
                            }
                        });
                    }
                });
            }
            let simple = simple.elapsed().as_secs_f64() * 1000.0 / veces as f64;
            let ahora = std::time::Instant::now();
            for _ in 0..veces {
                unsafe { copiar_zona(&lienzo, giro, w, h, Zona::todo(w, h), dir as *mut u8, w * 4, formato) };
            }
            (giro, simple, ahora.elapsed().as_secs_f64() * 1000.0 / veces as f64)
        })
        .collect()
}

/// Arma la fila `y` del panel (de `w`×`h` píxeles) a partir de lo dibujado, según el giro.
/// (La manera simple, fila por fila: hoy queda como referencia para probar `copiar_zona`.)
/// `conv` pasa cada píxel al formato de la pantalla.
pub fn fila_del_panel(lienzo: &Lienzo, giro: Giro, w: usize, h: usize, y: usize, dst: &mut [u32], conv: &dyn Fn(u32) -> u32) {
    let lw = lienzo.ancho;
    match giro {
        Giro::Normal => {
            for (d, s) in dst.iter_mut().zip(&lienzo.px[y * w..y * w + w]) {
                *d = conv(*s);
            }
        }
        Giro::Invertido => {
            let src = &lienzo.px[(h - 1 - y) * w..(h - 1 - y) * w + w];
            for (d, s) in dst.iter_mut().zip(src.iter().rev()) {
                *d = conv(*s);
            }
        }
        Giro::Derecha => {
            // Lo dibujado mide h×w (ancho lógico = h). Panel (x, y) ← dibujo (y, w-1-x).
            for (x, d) in dst.iter_mut().enumerate() {
                *d = conv(lienzo.px[(w - 1 - x) * lw + y]);
            }
        }
        Giro::Izquierda => {
            // Panel (x, y) ← dibujo (h-1-y, x).
            for (x, d) in dst.iter_mut().enumerate() {
                *d = conv(lienzo.px[x * lw + (h - 1 - y)]);
            }
        }
    }
}
