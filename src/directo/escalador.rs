//! El escalador: un chip del equipo que toma una imagen de video tal como sale del decodificador
//! (brillo y color aparte) y la entrega en colores, del tamaño que se le pida y girada, sin
//! gastar procesador. Es lo que usa Android para llevar un video a la pantalla.
//!
//! Hacer eso mismo con el procesador le toma a la tablet unos 40 ms por imagen (pintarla y
//! llevarla a la pantalla girada), y un video de 30 imágenes por segundo da 33 ms para cada
//! una. Con el escalador, la imagen queda lista en una memoria que la pantalla muestra en una
//! capa propia, por debajo de la interfaz (`pantalla.rs`, `Capa`): nadie la copia.
//!
//! El kernel lo ofrece como un dispositivo de video corriente de Linux, de los que convierten
//! «de memoria a memoria» (`exynos5-scaler:m2m`): por una cola entra la imagen original y por la
//! otra sale la convertida. Tiene las mismas costumbres del decodificador (`video.rs`): la
//! variante de Samsung de las órdenes de formato, y memoria compartida (ION) que hay que traerle.
//!
//! Lo que no es evidente de este controlador (leído en su código):
//! - el cambio de tamaño lo calcula una sola vez, al pedirle lugar para las colas: el tamaño de
//!   entrada, el de salida, el recorte y el giro tienen que estar dichos antes;
//! - el tamaño de salida es el final, ya girado;
//! - la cuenta de colores viene puesta en la de la televisión de siempre: para alta definición
//!   hay que pedirle la otra.

use super::pantalla::BufferIon;
use super::video::{orden, pedir, reservar, Formato, Hoja, Trozo, DQBUF, IMAGENES, MEMORIA_COMPARTIDA, NV12, QBUF, SALIDA_COMPRIMIDA, STREAMOFF, STREAMON};
use crate::plataforma::registrar;
use crate::video::{Colores, Cuadro};
use std::fs::OpenOptions;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// En esta interfaz la imagen original entra por la cola «de salida» y la convertida sale por
/// la «de captura» (los nombres son del punto de vista del programa).
const ORIGINAL: u32 = SALIDA_COMPRIMIDA;
const CONVERTIDA: u32 = IMAGENES;
/// Cuatro bytes por píxel: rojo, verde, azul y uno sin uso. Si el chip es de una versión que no
/// lo ofrece, queda el otro orden (azul primero).
const ROJO_PRIMERO: u32 = u32::from_le_bytes(*b"RGB4");
const AZUL_PRIMERO: u32 = u32::from_le_bytes(*b"BGR4");
const FIJAR_RECORTE: libc::c_ulong = orden(1, 60, 20);
const FIJAR_CONTROL: libc::c_ulong = orden(3, 28, 8);
const GIRO: u32 = 0x0098_0922;
/// Controles propios de Samsung: con qué cuenta se pasa a colores (3 = alta definición; otro
/// valor, la de siempre) y con qué rango (0 = el del video).
const CUENTA_DE_COLORES: u32 = 0x0098_2065;
const RANGO_DE_COLORES: u32 = 0x0098_2066;
const CON_FALLA: u32 = 0x40;
/// Cuántas memorias de salida se van turnando: una está en pantalla, otra puede estar por
/// salir de ella, y en la tercera se escribe.
const TURNOS: usize = 3;

/// Lo que define un trabajo del escalador. Mientras no cambie, cada imagen es solo «entra una,
/// sale una»; si cambia, hay que armar las colas de nuevo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Forma {
    paso: usize,
    ancho: usize,
    alto: usize,
    a_ancho: usize,
    a_alto: usize,
    giro: u16,
    alta_definicion: bool,
}

pub struct Escalador {
    d: std::fs::File,
    ion: std::fs::File,
    hojas_max: usize,
    azul_primero: bool,
    forma: Option<Forma>,
    /// La memoria donde se le deja la imagen original: brillo y color.
    original: Option<[BufferIon; 2]>,
    convertidas: Vec<BufferIon>,
    turno: usize,
}

/// Una imagen convertida: en qué memoria quedó y cuánto mide.
#[derive(Clone, Copy, Debug)]
pub struct Convertida {
    pub fd: i32,
    pub ancho: usize,
    pub alto: usize,
    pub azul_primero: bool,
}

/// Interruptor de diagnóstico: con `false`, el video lo pinta el procesador aunque haya
/// escalador (para comparar los dos caminos en el mismo equipo).
static PERMITIDO: AtomicBool = AtomicBool::new(true);

pub fn permitido() -> bool {
    PERMITIDO.load(Ordering::Relaxed)
}

pub fn permitir(si: bool) {
    PERMITIDO.store(si, Ordering::Relaxed);
}

/// Pedido de diagnóstico: guardar la próxima imagen convertida como `capa.png` (ver `foto`).
static FOTO: AtomicBool = AtomicBool::new(false);

/// Pide que la próxima imagen que convierta el escalador quede guardada como `capa.png` en la
/// carpeta de datos: la pantalla la muestra en una capa que las capturas no ven.
pub fn pedir_foto() {
    FOTO.store(true, Ordering::Relaxed);
}

impl Escalador {
    /// Abre el escalador, si el kernel ofrece uno con ese nombre.
    pub fn abrir(nombre: &str) -> Result<Escalador, String> {
        let dispositivo = super::video::buscar(nombre).ok_or("el kernel no ofrece un escalador")?;
        let d = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(&dispositivo).map_err(|e| format!("{}: {e}", dispositivo.display()))?;
        let ion = OpenOptions::new().read(true).open("/dev/ion").map_err(|e| format!("/dev/ion: {e}"))?;
        Ok(Escalador { d, ion, hojas_max: 17, azul_primero: false, forma: None, original: None, convertidas: Vec::new(), turno: 0 })
    }

    fn control(&self, cual: u32, valor: i32, que: &str) -> Result<(), String> {
        let mut c = [cual, valor as u32];
        pedir(self.d.as_raw_fd(), FIJAR_CONTROL, &mut c, que)
    }

    /// Apaga las colas (para armarlas de otra manera, o al terminar).
    fn apagar(&mut self) {
        if self.forma.take().is_some() {
            for tipo in [ORIGINAL, CONVERTIDA] {
                let mut t = tipo;
                let _ = pedir(self.d.as_raw_fd(), STREAMOFF, &mut t, "apagar una cola del escalador");
            }
        }
    }

    /// Deja las colas armadas para ese trabajo.
    fn armar(&mut self, f: Forma) -> Result<(), String> {
        self.apagar();
        let fd = self.d.as_raw_fd();
        // Qué entra: el brillo y el color en dos hojas, con filas de `paso` bytes.
        loop {
            let mut entra = Formato::nuevo(ORIGINAL, self.hojas_max);
            entra.poner(0, f.paso as u32);
            entra.poner(4, f.alto as u32);
            entra.poner(8, NV12);
            entra.poner_hojas(2);
            match entra.fijar(fd, "decirle al escalador qué imagen entra") {
                Ok(()) => break,
                Err(e) if self.hojas_max == 17 && e.contains("os error 25") => self.hojas_max = 8,
                Err(e) => return Err(e),
            }
        }
        // Qué sale: cuatro bytes por píxel, del tamaño final (ya girado).
        let mut formato_de_salida = if self.azul_primero { AZUL_PRIMERO } else { ROJO_PRIMERO };
        loop {
            let mut sale = Formato::nuevo(CONVERTIDA, self.hojas_max);
            sale.poner(0, f.a_ancho as u32);
            sale.poner(4, f.a_alto as u32);
            sale.poner(8, formato_de_salida);
            sale.poner_hojas(1);
            match sale.fijar(fd, "decirle al escalador qué imagen sale") {
                Ok(()) if (sale.ancho(), sale.alto()) == (f.a_ancho, f.a_alto) => break,
                Ok(()) => return Err(format!("el escalador no acepta una salida de {}×{} (ofrece {}×{})", f.a_ancho, f.a_alto, sale.ancho(), sale.alto())),
                // Una versión del chip que no sabe poner el rojo primero: se le pide el otro orden.
                Err(_) if formato_de_salida == ROJO_PRIMERO => formato_de_salida = AZUL_PRIMERO,
                Err(e) => return Err(e),
            }
        }
        self.azul_primero = formato_de_salida == AZUL_PRIMERO;
        // De la imagen que entra se usa solo lo que se ve (las filas pueden traer relleno).
        let mut recorte = [ORIGINAL, 0, 0, f.ancho as u32, f.alto as u32];
        pedir(fd, FIJAR_RECORTE, &mut recorte, "decirle al escalador qué parte de la imagen usar")?;
        self.control(GIRO, f.giro as i32, "pedirle el giro al escalador")?;
        self.control(CUENTA_DE_COLORES, if f.alta_definicion { 3 } else { 1 }, "decirle al escalador con qué cuenta pasar a colores")?;
        self.control(RANGO_DE_COLORES, 0, "decirle al escalador el rango de los colores")?;
        // Recién ahora el lugar para las colas: aquí calcula el cambio de tamaño.
        reservar(fd, ORIGINAL, 1, MEMORIA_COMPARTIDA, "la imagen que entra al escalador")?;
        let turnos = reservar(fd, CONVERTIDA, TURNOS as u32, MEMORIA_COMPARTIDA, "las imágenes que salen del escalador")? as usize;
        if turnos == 0 {
            return Err("el escalador no dio lugar para las imágenes que salen".into());
        }
        // La memoria: la de entrada, del tamaño de la imagen original; las de salida, del final.
        let paginas = |n: usize| n.max(1).next_multiple_of(4096);
        let pedir_memoria = |n: usize| BufferIon::pedir(self.ion.as_raw_fd(), paginas(n)).map_err(|e| format!("pedir memoria para el escalador: {e}"));
        let de_entrada = self.original.as_ref().is_some_and(|o| o[0].len >= f.paso * f.alto && o[1].len >= f.paso * f.alto / 2);
        if !de_entrada {
            self.original = Some([pedir_memoria(f.paso * f.alto)?, pedir_memoria(f.paso * f.alto / 2)?]);
        }
        let de_salida = f.a_ancho * f.a_alto * 4;
        if self.convertidas.len() != turnos.min(TURNOS) || self.convertidas.iter().any(|c| c.len < de_salida || c.len > 2 * paginas(de_salida)) {
            self.convertidas.clear();
            for _ in 0..turnos.min(TURNOS) {
                self.convertidas.push(pedir_memoria(de_salida)?);
            }
        }
        for tipo in [ORIGINAL, CONVERTIDA] {
            let mut t = tipo;
            pedir(fd, STREAMON, &mut t, "encender una cola del escalador")?;
        }
        self.forma = Some(f);
        self.turno = 0;
        registrar(&format!("escalador: {}×{} → {}×{}, giro {}°, {}", f.ancho, f.alto, f.a_ancho, f.a_alto, f.giro, if self.azul_primero { "azul primero" } else { "rojo primero" }));
        Ok(())
    }

    /// Convierte una imagen de video: la deja en colores, de `ancho`×`alto` píxeles y girada
    /// `giro` grados a la derecha (0, 90, 180 o 270; el tamaño es el final, ya girada).
    pub fn convertir(&mut self, cuadro: &Cuadro, ancho: usize, alto: usize, giro: u16, datos: &Path) -> Result<Convertida, String> {
        if !cuadro.completo() {
            return Err("la imagen no trae la memoria que dicen sus medidas".into());
        }
        // El chip pide medidas pares en la imagen que entra.
        let forma = Forma { paso: cuadro.paso & !1, ancho: cuadro.ancho & !1, alto: cuadro.alto & !1, a_ancho: ancho, a_alto: alto, giro: giro % 360, alta_definicion: cuadro.colores() == Colores::ALTA_DEFINICION };
        if forma.ancho < 16 || forma.alto < 16 || ancho < 16 || alto < 16 || ancho > 8192 || alto > 8192 || forma.paso < forma.ancho {
            return Err(format!("el escalador no sirve para pasar de {}×{} a {ancho}×{alto}", forma.ancho, forma.alto));
        }
        if self.forma != Some(forma) {
            if let Err(e) = self.armar(forma) {
                self.apagar();
                return Err(e);
            }
        }
        let fd = self.d.as_raw_fd();
        let original = self.original.as_ref().expect("memoria de entrada");
        // La imagen original, a la memoria que ve el chip.
        let (de_brillo, de_color) = (forma.paso * forma.alto, forma.paso * forma.alto / 2);
        if cuadro.paso == forma.paso {
            unsafe {
                std::ptr::copy_nonoverlapping(cuadro.brillo.as_ptr(), original[0].mem, de_brillo);
                std::ptr::copy_nonoverlapping(cuadro.color.as_ptr(), original[1].mem, de_color);
            }
        } else {
            for y in 0..forma.alto {
                unsafe { std::ptr::copy_nonoverlapping(cuadro.brillo.as_ptr().add(y * cuadro.paso), original[0].mem.add(y * forma.paso), forma.paso) };
            }
            for y in 0..forma.alto / 2 {
                unsafe { std::ptr::copy_nonoverlapping(cuadro.color.as_ptr().add(y * cuadro.paso), original[1].mem.add(y * forma.paso), forma.paso) };
            }
        }
        // Entra una…
        let mut h = [Hoja { usados: de_brillo as u32, largo: original[0].len as u32, donde: original[0].fd as u32 as u64, ..Default::default() }, Hoja { usados: de_color as u32, largo: original[1].len as u32, donde: original[1].fd as u32 as u64, ..Default::default() }];
        let mut t = Trozo { indice: 0, tipo: ORIGINAL, memoria: MEMORIA_COMPARTIDA, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 2, ..Default::default() };
        pedir(fd, QBUF, &mut t, "entregarle una imagen al escalador")?;
        // …y sale una, en la memoria que toca.
        let turno = self.turno % self.convertidas.len();
        let destino = &self.convertidas[turno];
        let mut h = [Hoja { largo: destino.len as u32, donde: destino.fd as u32 as u64, ..Default::default() }];
        let mut t = Trozo { indice: turno as u32, tipo: CONVERTIDA, memoria: MEMORIA_COMPARTIDA, hojas: h.as_mut_ptr() as u64, cuantas_hojas: 1, ..Default::default() };
        if let Err(e) = pedir(fd, QBUF, &mut t, "entregarle al escalador dónde dejar la imagen") {
            self.apagar();
            return Err(e);
        }
        // El chip avisa cuando termina. Si no avisa en un rato, algo anda mal: se apaga todo.
        let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let listo = unsafe { libc::poll(&mut p, 1, 300) };
        let mut falla = listo <= 0 || p.revents & libc::POLLIN == 0;
        for (tipo, hojas) in [(CONVERTIDA, 1u32), (ORIGINAL, 2)] {
            let mut h = [Hoja::default(); 2];
            let mut t = Trozo { tipo, memoria: MEMORIA_COMPARTIDA, hojas: h.as_mut_ptr() as u64, cuantas_hojas: hojas, ..Default::default() };
            if falla || pedir(fd, DQBUF, &mut t, "recoger la imagen del escalador").is_err() || t.marcas & CON_FALLA != 0 {
                falla = true;
            }
        }
        if falla {
            self.apagar();
            return Err("el escalador no entregó la imagen".into());
        }
        self.turno = turno + 1;
        let destino = &self.convertidas[turno];
        if FOTO.swap(false, Ordering::Relaxed) {
            // Para mirarla desde el PC: la memoria, tal cual, como PNG.
            let bytes = unsafe { std::slice::from_raw_parts(destino.mem, ancho * alto * 4) };
            let mut l = crate::raster::Lienzo::nuevo(ancho, alto);
            for (p, b) in l.px.iter_mut().zip(bytes.chunks_exact(4)) {
                let (r, g, a) = if self.azul_primero { (b[2], b[1], b[0]) } else { (b[0], b[1], b[2]) };
                *p = u32::from_le_bytes([r, g, a, 255]);
            }
            let cuarto = bytes.chunks_exact(4).take(64).map(|b| b[3]).max().unwrap_or(0);
            match super::guardar_png(&l, &datos.join("capa.png")) {
                Ok(()) => registrar(&format!("escalador: imagen de {ancho}×{alto} guardada en capa.png (el cuarto byte de cada píxel viene en {cuarto})")),
                Err(e) => registrar(&format!("escalador: no se pudo guardar capa.png: {e}")),
            }
        }
        Ok(Convertida { fd: destino.fd, ancho, alto, azul_primero: self.azul_primero })
    }
}

impl Drop for Escalador {
    fn drop(&mut self) {
        self.apagar();
    }
}
