//! El decodificador de video por hardware, sin Android.
//!
//! El procesador de la tablet trae un chip que decodifica video (H.264 y otros) sin gastar
//! procesador: Samsung lo llama MFC. El kernel lo ofrece como un dispositivo de video corriente
//! de Linux (V4L2, de los que convierten «de memoria a memoria»): por una cola entran trozos del
//! video comprimido y por otra salen las imágenes, en el formato NV12 (una hoja con el brillo y
//! otra, de la mitad del tamaño, con el color).
//!
//! Aquí hay dos cosas: `Chip`, que es el decodificador que usa el reproductor de video
//! (`crate::video`), y `decodificar`, la prueba con que se averiguó cómo se le habla: decodifica
//! un archivo H.264 «crudo» (sin contenedor, con sus separadores de imagen) y dice cuántas
//! imágenes salieron y a qué ritmo.
//!
//! **Lo que no es corriente.** Los kernel de Samsung cambiaron una constante de V4L2: el máximo
//! de hojas por imagen, de 8 a 17. Con eso cambia el tamaño de la estructura con que se dice el
//! formato, y el número de la orden lleva ese tamaño adentro: las órdenes de formato del Linux
//! corriente ahí contestan «orden inapropiada». Aquí se prueban las dos variantes.
//!
//! El orden que pide el chip:
//! 1. decir qué viene (H.264) y pedir memoria para lo comprimido;
//! 2. entregar el comienzo del video, que trae sus medidas, y encender esa cola;
//! 3. preguntar las medidas y cuántas imágenes necesita tener a mano, y pedir esa memoria;
//! 4. de ahí en adelante, entregar trozos y recoger imágenes.

use crate::plataforma::registrar;
use crate::raster::Lienzo;
use std::fs::OpenOptions;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const SALIDA_COMPRIMIDA: u32 = 10; // V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE: lo que entra al chip
pub(super) const IMAGENES: u32 = 9; // V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE: lo que sale
const MEMORIA_DEL_KERNEL: u32 = 1; // V4L2_MEMORY_MMAP
pub(super) const MEMORIA_COMPARTIDA: u32 = 4; // V4L2_MEMORY_DMABUF
const H264: u32 = u32::from_le_bytes(*b"H264");
const HEVC: u32 = u32::from_le_bytes(*b"HEVC");
/// Cuánto lugar se pide para cada imagen comprimida.
const POR_TROZO: u32 = 2 * 1024 * 1024;
pub(super) const NV12: u32 = u32::from_le_bytes(*b"NM12");
const MINIMO_DE_IMAGENES: u32 = 0x0098_0927; // V4L2_CID_MIN_BUFFERS_FOR_CAPTURE
/// La marca con que este controlador reconoce el trozo que avisa el final (va en `reserved2`).
const ULTIMA_IMAGEN: u32 = 0x8000_0000;
/// Pregunta propia de este controlador (V4L2_CID_MPEG_MFC51_VIDEO_DISPLAY_STATUS).
const ESTADO_DE_LA_IMAGEN: u32 = 0x0099_200e;

pub(super) const fn orden(direccion: u64, numero: u64, tamano: u64) -> libc::c_ulong {
    ((direccion << 30) | (tamano << 16) | ((b'V' as u64) << 8) | numero) as libc::c_ulong
}
const REQBUFS: libc::c_ulong = orden(3, 8, 20);
const QUERYBUF: libc::c_ulong = orden(3, 9, 88);
pub(super) const QBUF: libc::c_ulong = orden(3, 15, 88);
pub(super) const DQBUF: libc::c_ulong = orden(3, 17, 88);
pub(super) const STREAMON: libc::c_ulong = orden(1, 18, 4);
pub(super) const STREAMOFF: libc::c_ulong = orden(1, 19, 4);
const G_CTRL: libc::c_ulong = orden(3, 27, 8);
const S_CTRL: libc::c_ulong = orden(3, 28, 8);
/// Cuántas imágenes retiene el chip antes de entregar una (V4L2_CID_MPEG_MFC51_VIDEO_DECODER_H264_DISPLAY_DELAY).
const IMAGENES_RETENIDAS: u32 = 0x0099_1100;

/// `struct v4l2_format`, con la parte de varias hojas adentro (va sin relleno entre campos).
/// Tiene lugar para la variante más grande; `hojas_max` dice cuál se habla (8 o 17).
#[repr(C)]
pub(super) struct Formato {
    tipo: u32,
    _relleno: u32,
    datos: [u8; 376],
    hojas_max: usize,
}

/// Cuánto mide la estructura de formato para el kernel, según su máximo de hojas.
const fn tamano_del_formato(hojas_max: usize) -> u64 {
    // El tipo y su relleno, y adentro: cinco números, las hojas (20 bytes cada una) y doce
    // bytes más, redondeado a ocho; nunca menos de los 200 que la estructura reserva.
    let varias_hojas = ((20 + 20 * hojas_max as u64 + 12 + 7) / 8) * 8;
    8 + if varias_hojas > 200 { varias_hojas } else { 200 }
}

impl Formato {
    pub(super) fn nuevo(tipo: u32, hojas_max: usize) -> Formato {
        Formato { tipo, _relleno: 0, datos: [0; 376], hojas_max }
    }
    /// Cuántas hojas tiene la imagen: va después de la lista de hojas.
    pub(super) fn poner_hojas(&mut self, cuantas: u8) {
        self.datos[20 + 20 * self.hojas_max] = cuantas;
    }
    pub(super) fn fijar(&mut self, fd: i32, que: &str) -> Result<(), String> {
        pedir(fd, orden(3, 5, tamano_del_formato(self.hojas_max)), self, que)
    }
    fn preguntar(&mut self, fd: i32, que: &str) -> Result<(), String> {
        pedir(fd, orden(3, 4, tamano_del_formato(self.hojas_max)), self, que)
    }
    pub(super) fn poner(&mut self, en: usize, valor: u32) {
        self.datos[en..en + 4].copy_from_slice(&valor.to_ne_bytes());
    }
    fn leer(&self, en: usize) -> u32 {
        u32::from_ne_bytes(self.datos[en..en + 4].try_into().unwrap())
    }
    pub(super) fn ancho(&self) -> usize {
        self.leer(0) as usize
    }
    pub(super) fn alto(&self) -> usize {
        self.leer(4) as usize
    }
    /// Cuántos bytes ocupa la hoja `i`, y cuántos cada fila suya.
    fn hoja(&self, i: usize) -> (usize, usize) {
        (self.leer(20 + 20 * i) as usize, self.leer(24 + 20 * i) as usize)
    }
}

#[repr(C)]
#[derive(Default)]
struct PedidoDeMemoria {
    cuantos: u32,
    tipo: u32,
    memoria: u32,
    reservado: [u32; 2],
}

/// `struct v4l2_plane`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Hoja {
    pub(super) usados: u32,
    pub(super) largo: u32,
    pub(super) donde: u64,
    pub(super) desde: u32,
    pub(super) reservado: [u32; 11],
}

/// `struct v4l2_buffer`.
#[repr(C)]
#[derive(Default)]
pub(super) struct Trozo {
    pub(super) indice: u32,
    pub(super) tipo: u32,
    pub(super) usados: u32,
    pub(super) marcas: u32,
    pub(super) campo: u32,
    pub(super) hora: [i64; 2],
    pub(super) codigo_de_tiempo: [u32; 4],
    pub(super) secuencia: u32,
    pub(super) memoria: u32,
    pub(super) hojas: u64,
    pub(super) cuantas_hojas: u32,
    pub(super) reservado2: u32,
    pub(super) reservado: u32,
}

pub(super) fn pedir<T>(fd: i32, cual: libc::c_ulong, dato: &mut T, que: &str) -> Result<(), String> {
    loop {
        if unsafe { libc::ioctl(fd, cual as _, dato as *mut T) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(format!("{que}: {e}"));
        }
    }
}

/// Un trozo de memoria del chip, visto desde aquí.
struct Vista {
    dir: *mut u8,
    largo: usize,
}

impl Drop for Vista {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.dir as *mut libc::c_void, self.largo) };
    }
}

/// Pide lugar para una cola, con memoria del kernel o compartida. Devuelve cuántos trozos aceptó.
pub(super) fn reservar(fd: i32, tipo: u32, cuantos: u32, memoria: u32, que: &str) -> Result<u32, String> {
    let mut p = PedidoDeMemoria { cuantos, tipo, memoria, ..Default::default() };
    pedir(fd, REQBUFS, &mut p, &format!("pedir memoria para {que}"))?;
    Ok(p.cuantos)
}

/// Deja a la vista la memoria ya pedida de una cola: por cada trozo, sus hojas.
fn ver(fd: i32, tipo: u32, cuantos: u32, hojas: usize, que: &str) -> Result<Vec<Vec<Vista>>, String> {
    let mut lista = Vec::new();
    for i in 0..cuantos {
        let mut h = [Hoja::default(); 8];
        let mut t = Trozo { indice: i, tipo, memoria: MEMORIA_DEL_KERNEL, hojas: h.as_mut_ptr() as u64, cuantas_hojas: hojas as u32, ..Default::default() };
        pedir(fd, QUERYBUF, &mut t, &format!("preguntar por la memoria de {que}"))?;
        let mut vistas = Vec::new();
        for hoja in &h[..hojas] {
            let dir = unsafe { libc::mmap(std::ptr::null_mut(), hoja.largo as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, hoja.donde as u32 as libc::off_t) };
            if dir == libc::MAP_FAILED {
                return Err(format!("ver la memoria de {que}: {}", io::Error::last_os_error()));
            }
            vistas.push(Vista { dir: dir as *mut u8, largo: hoja.largo as usize });
        }
        lista.push(vistas);
    }
    Ok(lista)
}

/// Parte un video H.264 crudo en sus imágenes: cada una empieza con su separador (el aviso de
/// tipo 9). Devuelve dónde empieza cada una. Sin separadores, no se puede partir aquí.
pub fn imagenes_de(datos: &[u8]) -> Vec<usize> {
    let mut inicios = Vec::new();
    let mut i = 0;
    while i + 3 < datos.len() {
        if datos[i] == 0 && datos[i + 1] == 0 && datos[i + 2] == 1 {
            if datos[i + 3] & 31 == 9 {
                // El separador puede venir con un cero más adelante: es parte de él.
                inicios.push(if i > 0 && datos[i - 1] == 0 { i - 1 } else { i });
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    inicios
}

/// Pasa una imagen NV12 (brillo, y color a mitad de tamaño) a colores corrientes.
pub fn de_nv12(brillo: &[u8], color: &[u8], paso: usize, ancho: usize, alto: usize) -> Lienzo {
    let mut l = Lienzo::nuevo(ancho, alto);
    for y in 0..alto {
        for x in 0..ancho {
            let c = brillo[y * paso + x] as i32 - 16;
            let u = color[(y / 2) * paso + (x & !1)] as i32 - 128;
            let v = color[(y / 2) * paso + (x | 1)] as i32 - 128;
            // La cuenta de la televisión de siempre (BT.601, rango de video).
            let r = (298 * c + 409 * v + 128) >> 8;
            let g = (298 * c - 100 * u - 208 * v + 128) >> 8;
            let b = (298 * c + 516 * u + 128) >> 8;
            l.px[y * ancho + x] = 0xFF00_0000 | (b.clamp(0, 255) as u32) << 16 | (g.clamp(0, 255) as u32) << 8 | r.clamp(0, 255) as u32;
        }
    }
    l
}

/// Lo que resultó de decodificar un archivo.
#[derive(Debug, Default)]
pub struct Informe {
    pub ancho: usize,
    pub alto: usize,
    pub entregadas: usize,
    pub imagenes: usize,
    pub segundos: f64,
}

/// Busca el decodificador entre los dispositivos de video del kernel, por su nombre.
pub fn buscar(nombre: &str) -> Option<PathBuf> {
    let mut hallados: Vec<PathBuf> = std::fs::read_dir("/sys/class/video4linux")
        .ok()?
        .flatten()
        .filter(|e| std::fs::read_to_string(e.path().join("name")).is_ok_and(|n| n.trim() == nombre))
        .map(|e| Path::new("/dev").join(e.file_name()))
        .collect();
    hallados.sort();
    hallados.into_iter().next()
}

/// Decodifica un archivo H.264 crudo con el chip. Si se pide, guarda una de las imágenes como
/// PNG (la número tanto, en el orden en que salen).
pub fn decodificar(dispositivo: &Path, archivo: &Path, guardar: Option<(usize, &Path)>) -> Result<Informe, String> {
    let datos = std::fs::read(archivo).map_err(|e| format!("{}: {e}", archivo.display()))?;
    let mut inicios = imagenes_de(&datos);
    if inicios.is_empty() {
        return Err("el archivo no trae separadores de imagen (hay que generarlo con ellos)".into());
    }
    inicios.push(datos.len());
    let d = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(dispositivo).map_err(|e| format!("{}: {e}", dispositivo.display()))?;
    let fd = d.as_raw_fd();

    // 1. Qué entra, y memoria para eso.
    let por_trozo = 2 * 1024 * 1024;
    // La variante de Samsung primero (este chip es suyo); si el kernel no la conoce, la corriente.
    let mut hojas_max = 17;
    loop {
        let mut f = Formato::nuevo(SALIDA_COMPRIMIDA, hojas_max);
        f.poner(8, H264);
        f.poner(20, por_trozo);
        f.poner_hojas(1);
        match f.fijar(fd, "decir que viene H.264") {
            Ok(()) => break,
            Err(e) if hojas_max == 17 && e.contains("os error 25") => {
                registrar(&format!("video: este kernel no habla la variante de 17 hojas ({e}): se prueba la corriente"));
                hojas_max = 8;
            }
            Err(e) => return Err(e),
        }
    }
    let cuantos = reservar(fd, SALIDA_COMPRIMIDA, 4, MEMORIA_DEL_KERNEL, "lo comprimido")?;
    let entrada = ver(fd, SALIDA_COMPRIMIDA, cuantos, 1, "lo comprimido")?;
    registrar(&format!("video: {} trozos de {} bytes para lo comprimido", entrada.len(), entrada.first().map(|v| v[0].largo).unwrap_or(0)));

    // Entrega la imagen número `n` del archivo en el trozo `indice`.
    let entregar = |indice: usize, n: usize| -> Result<(), String> {
        let trozo = &datos[inicios[n]..inicios[n + 1]];
        let vista = &entrada[indice][0];
        if trozo.len() > vista.largo {
            return Err(format!("una imagen comprimida pesa {} bytes y no cabe", trozo.len()));
        }
        unsafe { std::ptr::copy_nonoverlapping(trozo.as_ptr(), vista.dir, trozo.len()) };
        let mut h = [Hoja { usados: trozo.len() as u32, largo: vista.largo as u32, ..Default::default() }];
        let mut t = Trozo { indice: indice as u32, tipo: SALIDA_COMPRIMIDA, memoria: MEMORIA_DEL_KERNEL, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 1, ..Default::default() };
        pedir(fd, QBUF, &mut t, "entregar un trozo comprimido")
    };

    // 2. El comienzo del video (trae sus medidas), y encender esa cola.
    entregar(0, 0)?;
    let mut tipo = SALIDA_COMPRIMIDA;
    pedir(fd, STREAMON, &mut tipo, "encender la cola de lo comprimido")?;

    // 3. Las medidas, cuántas imágenes necesita a mano, y memoria para ellas.
    let mut f = Formato::nuevo(IMAGENES, hojas_max);
    let inicio = Instant::now();
    loop {
        match f.preguntar(fd, "preguntar las medidas del video") {
            Ok(()) => break,
            Err(e) if inicio.elapsed() > Duration::from_secs(3) => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    let (ancho, alto) = (f.ancho(), f.alto());
    let ((peso_brillo, paso), (peso_color, _)) = (f.hoja(0), f.hoja(1));
    let mut c = [MINIMO_DE_IMAGENES, 0u32];
    pedir(fd, G_CTRL, &mut c, "preguntar cuántas imágenes necesita")?;
    registrar(&format!("video: {ancho}×{alto}, filas de {paso} bytes, hojas de {peso_brillo} y {peso_color} bytes; necesita {} imágenes a mano", c[1]));
    let mut f2 = Formato::nuevo(IMAGENES, hojas_max);
    f2.poner(8, NV12);
    f2.poner_hojas(2);
    f2.fijar(fd, "pedir las imágenes en NV12")?;
    // Para las imágenes este controlador no acepta memoria suya: hay que traérsela, de la que
    // reparte el kernel para compartir entre chips (ION), una por hoja. Es como lo hacía Android.
    let cuantas = reservar(fd, IMAGENES, c[1] + 3, MEMORIA_COMPARTIDA, "las imágenes")?;
    let ion = OpenOptions::new().read(true).open("/dev/ion").map_err(|e| format!("/dev/ion: {e}"))?;
    let paginas = |n: usize| n.max(1).next_multiple_of(4096);
    let mut salida = Vec::new();
    for _ in 0..cuantas {
        let pedir_hoja = |n: usize| super::pantalla::BufferIon::pedir(ion.as_raw_fd(), paginas(n)).map_err(|e| format!("pedir memoria para una imagen: {e}"));
        salida.push([pedir_hoja(peso_brillo)?, pedir_hoja(peso_color)?]);
    }
    let devolver = |indice: u32| -> Result<(), String> {
        let mut h = [Hoja::default(); 2];
        for (hoja, trozo) in h.iter_mut().zip(&salida[indice as usize]) {
            hoja.donde = trozo.fd as u32 as u64;
            hoja.largo = trozo.len as u32;
        }
        let mut t = Trozo { indice, tipo: IMAGENES, memoria: MEMORIA_COMPARTIDA, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 2, ..Default::default() };
        pedir(fd, QBUF, &mut t, "entregar memoria para una imagen")
    };
    for i in 0..cuantas {
        devolver(i)?;
    }
    let mut tipo = IMAGENES;
    pedir(fd, STREAMON, &mut tipo, "encender la cola de las imágenes")?;

    // 4. Entregar trozos y recoger imágenes, hasta que no salga nada más.
    let mut informe = Informe { ancho, alto, entregadas: 1, ..Default::default() };
    let mut libres: Vec<usize> = (1..entrada.len()).collect();
    let mut siguiente = 1;
    let total = inicios.len() - 1;
    let partida = Instant::now();
    let mut ultima = Instant::now();
    let mut fallas_al_recoger = 0u32;
    let mut final_avisado = false;
    let paso = if paso == 0 { ancho } else { paso };
    loop {
        while siguiente < total {
            let Some(indice) = libres.pop() else { break };
            entregar(indice, siguiente)?;
            siguiente += 1;
            informe.entregadas += 1;
        }
        // Se acabó el archivo: se le avisa al chip, para que suelte las imágenes que retiene
        // mientras espera las siguientes. El aviso es un trozo vacío con una marca propia de
        // este controlador (la norma lo hace de otra manera).
        if siguiente >= total && !final_avisado {
            if let Some(indice) = libres.pop() {
                // El trozo no puede ir vacío (el controlador lo tomaría por lleno, y adentro quedan
                // restos de una imagen anterior que el chip decodificaría de nuevo): lleva la marca
                // de «fin del video» del propio formato H.264.
                const FIN_DEL_VIDEO: [u8; 5] = [0, 0, 0, 1, 11];
                unsafe { std::ptr::copy_nonoverlapping(FIN_DEL_VIDEO.as_ptr(), entrada[indice][0].dir, FIN_DEL_VIDEO.len()) };
                let mut h = [Hoja { usados: FIN_DEL_VIDEO.len() as u32, largo: entrada[indice][0].largo as u32, ..Default::default() }];
                let mut t = Trozo { indice: indice as u32, tipo: SALIDA_COMPRIMIDA, memoria: MEMORIA_DEL_KERNEL, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 1, reservado2: ULTIMA_IMAGEN, ..Default::default() };
                pedir(fd, QBUF, &mut t, "avisar el final del video")?;
                final_avisado = true;
            }
        }
        let mut p = libc::pollfd { fd, events: libc::POLLIN | libc::POLLOUT, revents: 0 };
        unsafe { libc::poll(&mut p, 1, 200) };
        // Trozos comprimidos ya usados: quedan libres.
        loop {
            let mut h = [Hoja::default(); 1];
            let mut t = Trozo { tipo: SALIDA_COMPRIMIDA, memoria: MEMORIA_DEL_KERNEL, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 1, ..Default::default() };
            if unsafe { libc::ioctl(fd, DQBUF as _, &mut t) } != 0 {
                break;
            }
            libres.push(t.indice as usize);
        }
        // Imágenes listas.
        loop {
            let mut h = [Hoja::default(); 2];
            let mut t = Trozo { tipo: IMAGENES, memoria: MEMORIA_COMPARTIDA, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 2, ..Default::default() };
            if unsafe { libc::ioctl(fd, DQBUF as _, &mut t) } != 0 {
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::WouldBlock && fallas_al_recoger < 3 {
                    fallas_al_recoger += 1;
                    registrar(&format!("video: recoger una imagen: {e}"));
                }
                break;
            }
            ultima = Instant::now();
            // ¿Trae una imagen para mostrar? Este controlador no lo dice de la manera corriente (los
            // bytes usados vienen en cero con memoria compartida): hay que preguntárselo aparte por
            // cada memoria recogida. 1 y 2 son imágenes; lo demás son devoluciones sin imagen (una
            // por el aviso de final, y las que sobran al vaciarse).
            let mut estado = [ESTADO_DE_LA_IMAGEN, u32::MAX];
            let con_imagen = match pedir(fd, G_CTRL, &mut estado, "preguntar si la memoria trae imagen") {
                Ok(()) => matches!(estado[1] & 7, 1 | 2),
                // Un controlador corriente no conoce la pregunta: ahí valen los bytes usados.
                Err(_) => h[0].usados > 0,
            };
            if con_imagen {
                if let Some((cual, ruta)) = guardar.filter(|(cual, _)| *cual == informe.imagenes) {
                    let hojas = &salida[t.indice as usize];
                    let brillo = unsafe { std::slice::from_raw_parts(hojas[0].mem, hojas[0].len) };
                    let color = unsafe { std::slice::from_raw_parts(hojas[1].mem, hojas[1].len) };
                    if brillo.len() >= paso * alto && color.len() >= paso * alto.div_ceil(2) {
                        match super::guardar_png(&de_nv12(brillo, color, paso, ancho, alto), ruta) {
                            Ok(()) => registrar(&format!("video: imagen {cual} guardada en {}", ruta.display())),
                            Err(e) => registrar(&format!("video: no se pudo guardar la imagen {cual}: {e}")),
                        }
                    }
                }
                informe.imagenes += 1;
                informe.segundos = partida.elapsed().as_secs_f64();
            }
            devolver(t.indice)?;
        }
        // Todo entregado, avisado el final, y hace rato que no sale nada: se acabó.
        if siguiente >= total && ultima.elapsed() > Duration::from_millis(700) {
            break;
        }
        if partida.elapsed() > Duration::from_secs(60) {
            return Err(format!("demasiado tiempo: {} imágenes de {} trozos", informe.imagenes, informe.entregadas));
        }
    }
    let mut tipo = SALIDA_COMPRIMIDA;
    let _ = pedir(fd, STREAMOFF, &mut tipo, "apagar");
    let mut tipo = IMAGENES;
    let _ = pedir(fd, STREAMOFF, &mut tipo, "apagar");
    Ok(informe)
}

/// El chip de video como decodificador de un reproductor: recibe imágenes comprimidas de a una
/// y va entregando las decodificadas, cada una con su momento. Hace con el chip lo mismo que
/// `decodificar`, por partes.
///
/// Las imágenes se copian al salir: la memoria donde el chip las deja es suya (las sigue
/// consultando para decodificar las que vienen), y se le devuelve de inmediato.
pub struct Chip {
    d: std::fs::File,
    codec: crate::video::mp4::Codec,
    hojas_max: usize,
    /// Los trozos de memoria para lo comprimido, y cuáles no están en uso.
    entrada: Vec<Vec<Vista>>,
    libres: Vec<usize>,
    /// Lo de las imágenes se arma cuando el chip ya leyó el comienzo del video.
    imagenes: Option<Imagenes>,
    final_pedido: bool,
    final_avisado: bool,
    ultima: Instant,
    /// Las medidas que dice el archivo: lo que se ve. El chip trabaja con imágenes de alto
    /// múltiplo de 16 (1088 para un video de 1080) y entrega esas filas de más, que no se muestran.
    a_la_vista: (usize, usize),
}

struct Imagenes {
    salida: Vec<[super::pantalla::BufferIon; 2]>,
    ancho: usize,
    alto: usize,
    paso: usize,
}

// La memoria del chip que se ve desde aquí es de este decodificador y de nadie más: la usa el
// hilo que lo tenga.
unsafe impl Send for Chip {}

/// El momento de cada imagen viaja en el campo de la hora, que el chip copia de lo comprimido a
/// lo decodificado. Se le suma esto para que nunca sea negativo.
const HORA_CERO: i64 = 3_600_000_000;

impl Chip {
    /// Abre el decodificador para un video de ese formato. `ancho` y `alto` son los que dice el
    /// archivo: sirven de tope si el chip dijera otra cosa.
    pub fn abrir(dispositivo: &Path, codec: crate::video::mp4::Codec, ancho: usize, alto: usize) -> Result<Chip, String> {
        let a_la_vista = (if ancho > 0 { ancho } else { usize::MAX }, if alto > 0 { alto } else { usize::MAX });
        let d = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(dispositivo).map_err(|e| format!("{}: {e}", dispositivo.display()))?;
        let fd = d.as_raw_fd();
        let formato = match codec {
            crate::video::mp4::Codec::H264 => H264,
            crate::video::mp4::Codec::Hevc => HEVC,
        };
        let mut hojas_max = 17;
        loop {
            let mut f = Formato::nuevo(SALIDA_COMPRIMIDA, hojas_max);
            f.poner(8, formato);
            f.poner(20, POR_TROZO);
            f.poner_hojas(1);
            match f.fijar(fd, "decirle al chip qué formato viene") {
                Ok(()) => break,
                Err(e) if hojas_max == 17 && e.contains("os error 25") => hojas_max = 8,
                Err(e) => return Err(e),
            }
        }
        let cuantos = reservar(fd, SALIDA_COMPRIMIDA, 6, MEMORIA_DEL_KERNEL, "lo comprimido")?;
        let entrada = ver(fd, SALIDA_COMPRIMIDA, cuantos, 1, "lo comprimido")?;
        if entrada.is_empty() {
            return Err("el chip de video no dio memoria para lo comprimido".into());
        }
        let libres = (0..entrada.len()).rev().collect();
        Ok(Chip { d, codec, hojas_max, entrada, libres, imagenes: None, final_pedido: false, final_avisado: false, ultima: Instant::now(), a_la_vista })
    }

    /// Le pide al chip que entregue cada imagen apenas la decodifica. Por omisión retiene las
    /// últimas, por si el video trae imágenes fuera de orden: con un video que no las trae (lo
    /// que transmite un computador en vivo) eso solo agrega atraso. Vale si se pide antes de
    /// entregar el comienzo del video.
    pub fn sin_retener(&mut self) -> Result<(), String> {
        let mut c = [IMAGENES_RETENIDAS, 0u32];
        pedir(self.d.as_raw_fd(), S_CTRL, &mut c, "pedirle al chip que no retenga imágenes")
    }

    /// Copia un trozo comprimido a la memoria número `indice` y se la entrega al chip.
    fn encolar(&mut self, indice: usize, datos: &[u8], pts: i64, marca: u32) -> Result<(), String> {
        let vista = &self.entrada[indice][0];
        unsafe { std::ptr::copy_nonoverlapping(datos.as_ptr(), vista.dir, datos.len().min(vista.largo)) };
        let hora = pts.saturating_add(HORA_CERO).max(0);
        let mut h = [Hoja { usados: datos.len().min(vista.largo) as u32, largo: vista.largo as u32, ..Default::default() }];
        let mut t = Trozo { indice: indice as u32, tipo: SALIDA_COMPRIMIDA, memoria: MEMORIA_DEL_KERNEL, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 1, hora: [hora / 1_000_000, hora % 1_000_000], reservado2: marca, ..Default::default() };
        pedir(self.d.as_raw_fd(), QBUF, &mut t, "entregar un trozo comprimido")
    }

    /// Los trozos comprimidos que el chip ya usó quedan libres.
    fn recuperar(&mut self) {
        loop {
            let mut h = [Hoja::default(); 1];
            let mut t = Trozo { tipo: SALIDA_COMPRIMIDA, memoria: MEMORIA_DEL_KERNEL, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 1, ..Default::default() };
            if unsafe { libc::ioctl(self.d.as_raw_fd(), DQBUF as _, &mut t) } != 0 {
                break;
            }
            if (t.indice as usize) < self.entrada.len() && !self.libres.contains(&(t.indice as usize)) {
                self.libres.push(t.indice as usize);
            }
        }
    }

    /// Con el comienzo del video ya entregado: pregunta las medidas, pide la memoria de las
    /// imágenes y enciende esa cola.
    fn armar_imagenes(&mut self) -> Result<(), String> {
        let fd = self.d.as_raw_fd();
        let mut tipo = SALIDA_COMPRIMIDA;
        pedir(fd, STREAMON, &mut tipo, "encender la cola de lo comprimido")?;
        let mut f = Formato::nuevo(IMAGENES, self.hojas_max);
        let inicio = Instant::now();
        loop {
            match f.preguntar(fd, "preguntar las medidas del video") {
                Ok(()) => break,
                Err(e) if inicio.elapsed() > Duration::from_secs(3) => return Err(format!("el chip de video no reconoció el comienzo del video ({e})")),
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        let (ancho, alto) = (f.ancho(), f.alto());
        let ((peso_brillo, paso), (peso_color, _)) = (f.hoja(0), f.hoja(1));
        let paso = if paso == 0 { ancho } else { paso };
        let mut c = [MINIMO_DE_IMAGENES, 0u32];
        pedir(fd, G_CTRL, &mut c, "preguntar cuántas imágenes necesita el chip")?;
        registrar(&format!("video: {ancho}×{alto}, filas de {paso} bytes; el chip necesita {} imágenes a mano", c[1]));
        if ancho == 0 || alto == 0 || paso < ancho || peso_brillo < paso * alto || peso_color < paso * alto.div_ceil(2) {
            return Err(format!("el chip de video dio medidas que no calzan ({ancho}×{alto}, filas de {paso}, hojas de {peso_brillo} y {peso_color})"));
        }
        let mut f2 = Formato::nuevo(IMAGENES, self.hojas_max);
        f2.poner(8, NV12);
        f2.poner_hojas(2);
        f2.fijar(fd, "pedir las imágenes en NV12")?;
        let cuantas = reservar(fd, IMAGENES, c[1].min(32) + 3, MEMORIA_COMPARTIDA, "las imágenes")?;
        let ion = OpenOptions::new().read(true).open("/dev/ion").map_err(|e| format!("/dev/ion: {e}"))?;
        let paginas = |n: usize| n.max(1).next_multiple_of(4096);
        let mut salida = Vec::new();
        for _ in 0..cuantas {
            let pedir_hoja = |n: usize| super::pantalla::BufferIon::pedir(ion.as_raw_fd(), paginas(n)).map_err(|e| format!("pedir memoria para una imagen: {e}"));
            salida.push([pedir_hoja(peso_brillo)?, pedir_hoja(peso_color)?]);
        }
        self.imagenes = Some(Imagenes { salida, ancho, alto, paso });
        for i in 0..cuantas {
            self.devolver(i)?;
        }
        let mut tipo = IMAGENES;
        pedir(fd, STREAMON, &mut tipo, "encender la cola de las imágenes")
    }

    /// Le devuelve al chip la memoria de la imagen número `indice`, para que la use de nuevo.
    fn devolver(&self, indice: u32) -> Result<(), String> {
        let Some(hojas) = self.imagenes.as_ref().and_then(|i| i.salida.get(indice as usize)) else { return Err("el chip devolvió una imagen que no existe".into()) };
        let mut h = [Hoja::default(); 2];
        for (hoja, trozo) in h.iter_mut().zip(hojas) {
            hoja.donde = trozo.fd as u32 as u64;
            hoja.largo = trozo.len as u32;
        }
        let mut t = Trozo { indice, tipo: IMAGENES, memoria: MEMORIA_COMPARTIDA, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 2, ..Default::default() };
        pedir(self.d.as_raw_fd(), QBUF, &mut t, "entregar memoria para una imagen")
    }
}

impl crate::video::Decodificador for Chip {
    fn entregar(&mut self, datos: &[u8], pts: i64) -> Result<bool, String> {
        if self.libres.is_empty() {
            self.recuperar();
        }
        let Some(&indice) = self.libres.last() else { return Ok(false) };
        if datos.len() > self.entrada[indice][0].largo {
            // No cabe: se salta. Lo que dependa de ella saldrá mal hasta la próxima imagen clave.
            registrar(&format!("video: una imagen comprimida de {} bytes no cabe y se salta", datos.len()));
            return Ok(true);
        }
        self.libres.pop();
        self.encolar(indice, datos, pts, 0)?;
        if self.imagenes.is_none() {
            // Era el comienzo del video: con él adentro, el chip ya puede decir sus medidas.
            self.armar_imagenes()?;
        }
        Ok(true)
    }

    fn terminar(&mut self) -> Result<(), String> {
        self.final_pedido = true;
        Ok(())
    }

    fn recoger(&mut self, destino: &mut crate::video::Cuadro, espera: Duration) -> Result<crate::video::Recogida, String> {
        use crate::video::Recogida;
        if self.imagenes.is_none() {
            // Sin el comienzo del video no hay nada que esperar. (Un video vacío termina aquí.)
            return Ok(if self.final_pedido { Recogida::Fin } else { Recogida::Nada });
        }
        let fd = self.d.as_raw_fd();
        let limite = Instant::now() + espera;
        loop {
            self.recuperar();
            // El aviso de final: un trozo con la marca de «fin del video» del propio formato y la
            // marca de «última» de este controlador (ver `decodificar`). Cada formato tiene la
            // suya: en H.264 es el trozo de tipo 11; en HEVC, el de tipo 36.
            if self.final_pedido && !self.final_avisado {
                if let Some(indice) = self.libres.pop() {
                    let fin_del_video: &[u8] = match self.codec {
                        crate::video::mp4::Codec::H264 => &[0, 0, 0, 1, 11],
                        crate::video::mp4::Codec::Hevc => &[0, 0, 0, 1, 0x48, 0x01],
                    };
                    self.encolar(indice, fin_del_video, 0, ULTIMA_IMAGEN)?;
                    self.final_avisado = true;
                    self.ultima = Instant::now();
                }
            }
            let mut h = [Hoja::default(); 2];
            let mut t = Trozo { tipo: IMAGENES, memoria: MEMORIA_COMPARTIDA, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 2, ..Default::default() };
            if unsafe { libc::ioctl(fd, DQBUF as _, &mut t) } == 0 {
                self.ultima = Instant::now();
                let mut estado = [ESTADO_DE_LA_IMAGEN, u32::MAX];
                let estado = match pedir(fd, G_CTRL, &mut estado, "preguntar si la memoria trae imagen") {
                    Ok(()) => estado[1] & 7,
                    Err(_) if h[0].usados > 0 => 1,
                    Err(_) => 0,
                };
                let con_imagen = matches!(estado, 1 | 2);
                if con_imagen {
                    let i = self.imagenes.as_ref().expect("armadas");
                    let Some(hojas) = i.salida.get(t.indice as usize) else { return Err("el chip devolvió una imagen que no existe".into()) };
                    destino.preparar(i.ancho.min(self.a_la_vista.0), i.alto.min(self.a_la_vista.1), i.paso);
                    let (brillo, color) = (destino.brillo.len().min(hojas[0].len), destino.color.len().min(hojas[1].len));
                    unsafe {
                        std::ptr::copy_nonoverlapping(hojas[0].mem, destino.brillo.as_mut_ptr(), brillo);
                        std::ptr::copy_nonoverlapping(hojas[1].mem, destino.color.as_mut_ptr(), color);
                    }
                }
                self.devolver(t.indice)?;
                if con_imagen {
                    let pts = t.hora[0].saturating_mul(1_000_000).saturating_add(t.hora[1]) - HORA_CERO;
                    return Ok(Recogida::Imagen(Some(pts)));
                }
                // Avisado el final, una devolución «vacía» dice que ya no le queda ninguna.
                if self.final_avisado && estado == 3 {
                    return Ok(Recogida::Fin);
                }
                continue;
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::WouldBlock {
                return Err(format!("recoger una imagen del chip de video: {e}"));
            }
            // Todo entregado, avisado el final, y hace rato que no sale nada: se acabó.
            if self.final_avisado && self.ultima.elapsed() > Duration::from_millis(700) {
                return Ok(Recogida::Fin);
            }
            let falta = limite.saturating_duration_since(Instant::now());
            if falta.is_zero() {
                return Ok(Recogida::Nada);
            }
            // Se espera a que haya una imagen lista. Este controlador no avisa eso: lo único que
            // avisa (leído en su código) es que terminó con un trozo comprimido, que es casi el
            // mismo momento. Se espera ese aviso, y de a poco, por si la imagen sale un instante después.
            let mut p = libc::pollfd { fd, events: libc::POLLIN | libc::POLLOUT, revents: 0 };
            unsafe { libc::poll(&mut p, 1, falta.as_millis().clamp(1, 4) as i32) };
        }
    }
}

impl Drop for Chip {
    fn drop(&mut self) {
        let fd = self.d.as_raw_fd();
        let mut tipo = SALIDA_COMPRIMIDA;
        let _ = pedir(fd, STREAMOFF, &mut tipo, "apagar");
        let mut tipo = IMAGENES;
        let _ = pedir(fd, STREAMOFF, &mut tipo, "apagar");
    }
}

// Las estructuras tienen que medir lo mismo que las del kernel, o las órdenes no se entienden.
const _: () = assert!(tamano_del_formato(8) == 208 && tamano_del_formato(17) == 384 && std::mem::size_of::<Formato>() >= 384 && std::mem::size_of::<PedidoDeMemoria>() == 20 && std::mem::size_of::<Hoja>() == 64 && std::mem::size_of::<Trozo>() == 88);
