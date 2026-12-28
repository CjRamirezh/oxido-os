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

/// Una imagen en memoria del kernel que el controlador de pantalla puede mostrar.
struct BufferIon {
    fd: i32,
    mem: *mut u8,
    len: usize,
}

impl BufferIon {
    fn pedir(ion: i32, len: usize) -> io::Result<BufferIon> {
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
#[derive(Clone, Copy, Debug)]
pub struct DosImagenes {
    /// Cuál se está dibujando ahora.
    pub atras: usize,
    /// Filas que cambiaron en el fotograma anterior (hay que repetirlas en la otra imagen).
    danio_previo: Option<(usize, usize)>,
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
        let copiar = if self.completos > 0 {
            self.completos -= 1;
            None
        } else {
            match (ahora, self.danio_previo) {
                (Some((a0, a1)), Some((p0, p1))) => Some((a0.min(p0), a1.max(p1))),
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
        Ok(Decon { buffers: [a, b], dos: DosImagenes::nuevo(0) })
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
        // La zona que cambió, llevada a filas del panel según el giro.
        let filas = dano.map(|d| match giro {
            Giro::Normal => (d.y0, d.y1),
            Giro::Invertido => (h.saturating_sub(d.y1), h.saturating_sub(d.y0)),
            Giro::Derecha => (d.x0, d.x1),
            Giro::Izquierda => (h.saturating_sub(d.x1), h.saturating_sub(d.x0)),
        });
        // Destino: dónde se escribe, cuánto mide cada fila, dónde va cada color dentro del
        // píxel (rojo, verde, azul y los bits de «opaco») y qué filas hay que copiar.
        let (mem, paso, (sr, sg, sb, op), filas) = match &mut self.salida {
            // Con dos imágenes alternadas (Samsung y DRM/KMS) se dibuja en la de atrás.
            Salida::Decon(_, d) => {
                let copiar = d.dos.filas_por_copiar(filas);
                (d.buffers[d.dos.atras].mem, w * 4, (0, 8, 16, 0xFF00_0000u32), copiar)
            }
            Salida::Kms(k) => {
                let (mem, paso) = k.destino()?;
                let f = k.formato;
                (mem, paso, (f.rojo, f.verde, f.azul, f.opaco), k.dos.filas_por_copiar(filas))
            }
            // El framebuffer clásico es una sola imagen: la que está en pantalla.
            Salida::Clasico(fb) => {
                if fb.paso * h > fb.mem_len {
                    return Err(io::Error::other("la memoria de la pantalla es más chica que la imagen"));
                }
                (fb.mem, fb.paso, (fb.rojo, fb.verde, fb.azul, fb.opaco), filas)
            }
        };
        let conv = move |p: u32| pixel_de_pantalla(p, sr, sg, sb, op);
        // Cada fila del panel se arma leyendo lo dibujado en la dirección que toca según el giro.
        let fila = |y: usize, dst: &mut [u32]| fila_del_panel(lienzo, giro, w, h, y, dst, &conv);
        let (y0, y1) = match filas {
            Some((a, b)) => (a.min(h), b.min(h)),
            None => (0, h),
        };
        let hilos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
        let total = y1.saturating_sub(y0);
        if total == 0 {
            return Ok(());
        }
        let por_hilo = total.div_ceil(hilos);
        let mem_dir = mem as usize;
        std::thread::scope(|s| {
            for i in 0..hilos {
                let a = y0 + i * por_hilo;
                let b = (a + por_hilo).min(y1);
                if a >= b {
                    break;
                }
                let fila = &fila;
                s.spawn(move || {
                    for y in a..b {
                        // Cada hilo escribe filas distintas de la memoria de la pantalla.
                        let dst = unsafe { std::slice::from_raw_parts_mut((mem_dir + y * paso) as *mut u32, w) };
                        fila(y, dst);
                    }
                });
            }
        });
        self.presentar()
    }

    /// Le pide al kernel que muestre lo recién copiado.
    pub fn presentar(&mut self) -> io::Result<()> {
        let (w, h) = (self.ancho as u32, self.alto as u32);
        match &mut self.salida {
            Salida::Decon(fb, d) => presentar_decon(fb.archivo.as_raw_fd(), d, w, h),
            Salida::Kms(k) => k.presentar(),
            Salida::Clasico(fb) => fb.presentar(),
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

/// Entrega la imagen de atrás al controlador de Samsung y pasa a dibujar en la otra.
fn presentar_decon(fd: i32, d: &mut Decon, w: u32, h: u32) -> io::Result<()> {
    let marco = Marco { x: 0, y: 0, w, h, f_w: w, f_h: h };
    let mut datos = WinConfigData { fence: -1, fd_odma: -1, ..Default::default() };
    for c in datos.config.iter_mut() {
        c.buf.fd_idma = [-1; 3];
        c.buf.fence_fd = -1;
        c.buf.rel_fence = -1;
    }
    let c = &mut datos.config[VENTANA];
    c.state = DECON_WIN_STATE_BUFFER;
    c.buf.fd_idma[0] = d.buffers[d.dos.atras].fd;
    c.buf.plane_alpha = 255;
    c.buf.blending = 0; // sin mezcla: la imagen es opaca
    c.buf.idma_type = IDMA_G0;
    c.buf.format = DECON_PIXEL_FORMAT_RGBA_8888;
    c.buf.src = marco;
    c.dst = marco;
    if unsafe { libc::ioctl(fd, S3CFB_WIN_CONFIG as _, &mut datos) } != 0 {
        return Err(etapa("entregar la imagen al controlador de pantalla (S3CFB_WIN_CONFIG)"));
    }
    // El kernel devuelve «vallas» (avisos de sincronía) como descriptores: la general
    // avisa cuando la imagen ya está en pantalla. Se espera un momento y se cierran.
    if datos.fence >= 0 {
        let mut p = libc::pollfd { fd: datos.fence, events: libc::POLLIN, revents: 0 };
        unsafe {
            libc::poll(&mut p, 1, 100);
            libc::close(datos.fence);
        }
    }
    for c in datos.config.iter() {
        if c.buf.rel_fence >= 0 {
            unsafe { libc::close(c.buf.rel_fence) };
        }
    }
    d.dos.alternar();
    Ok(())
}

/// Arma la fila `y` del panel (de `w`×`h` píxeles) a partir de lo dibujado, según el giro.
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
