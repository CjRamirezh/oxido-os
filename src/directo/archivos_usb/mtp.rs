//! El protocolo MTP, del lado del equipo: lo que hace que la tablet aparezca en el
//! administrador de archivos de un computador y se le puedan copiar documentos.
//!
//! Por qué MTP y no presentarse como un pendrive: un pendrive le entrega el disco entero al
//! computador (que ve todo lo que hay en él, y mientras lo usa el equipo no puede). Con MTP el
//! equipo sigue siendo el dueño: el computador pide «muéstrame esta carpeta», «toma este
//! archivo», y el equipo decide qué muestra. Aquí muestra las carpetas que se le indiquen y
//! nada más.
//!
//! El protocolo es simple. Todo viaja en «contenedores»: 12 bytes de cabecera (largo, tipo,
//! código y número de transacción) y después su contenido. Cada operación es una orden del
//! computador, a veces datos (en un sentido o en el otro) y una respuesta del equipo. Los
//! archivos y carpetas se nombran con números («manijas») que el equipo reparte.
//!
//! Lo que se cuida:
//!
//! - **Nada sale de las carpetas compartidas.** Los nombres que manda el computador se aceptan
//!   solo si son un nombre suelto (sin `/`, sin `..`), y nunca se sigue un enlace simbólico.
//! - **Los archivos no pasan por la memoria.** Se copian por trozos, del cable al disco.
//! - **Un archivo a medio llegar no aparece.** Se recibe en una carpeta aparte y se pone en su
//!   lugar cuando llegó entero.
//!
//! Aquí no hay nada de USB: esto conversa por cualquier cosa que cumpla `Tuberias`. Las
//! respuestas siguen, a propósito, las de Android: es contra lo que están probados los
//! computadores.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

// ---------- Códigos del protocolo ----------

const TIPO_ORDEN: u16 = 1;
const TIPO_DATOS: u16 = 2;
const TIPO_RESPUESTA: u16 = 3;
const TIPO_AVISO: u16 = 4;

pub const OP_DATOS_DEL_EQUIPO: u16 = 0x1001;
pub const OP_ABRIR_SESION: u16 = 0x1002;
pub const OP_CERRAR_SESION: u16 = 0x1003;
pub const OP_ALMACENES: u16 = 0x1004;
pub const OP_DATOS_DEL_ALMACEN: u16 = 0x1005;
pub const OP_CUANTOS_OBJETOS: u16 = 0x1006;
pub const OP_MANIJAS: u16 = 0x1007;
pub const OP_DATOS_DEL_OBJETO: u16 = 0x1008;
pub const OP_TRAER_OBJETO: u16 = 0x1009;
pub const OP_BORRAR_OBJETO: u16 = 0x100B;
pub const OP_ANUNCIAR_OBJETO: u16 = 0x100C;
pub const OP_MANDAR_OBJETO: u16 = 0x100D;
pub const OP_MOVER_OBJETO: u16 = 0x1019;
pub const OP_TRAER_PARTE: u16 = 0x101B;
pub const OP_PROPIEDADES_QUE_HAY: u16 = 0x9801;
pub const OP_DESCRIPCION_DE_PROPIEDAD: u16 = 0x9802;
pub const OP_VALOR_DE_PROPIEDAD: u16 = 0x9803;
pub const OP_FIJAR_PROPIEDAD: u16 = 0x9804;
pub const OP_LISTA_DE_PROPIEDADES: u16 = 0x9805;
// Las de Android para cambiar un archivo en su lugar, sin mandarlo entero de nuevo.
pub const OP_TRAER_PARTE_64: u16 = 0x95C1;
pub const OP_MANDAR_PARTE: u16 = 0x95C2;
pub const OP_CORTAR_OBJETO: u16 = 0x95C3;
pub const OP_EMPEZAR_EDICION: u16 = 0x95C4;
pub const OP_TERMINAR_EDICION: u16 = 0x95C5;

const OPERACIONES: [u16; 24] = [
    OP_DATOS_DEL_EQUIPO,
    OP_ABRIR_SESION,
    OP_CERRAR_SESION,
    OP_ALMACENES,
    OP_DATOS_DEL_ALMACEN,
    OP_CUANTOS_OBJETOS,
    OP_MANIJAS,
    OP_DATOS_DEL_OBJETO,
    OP_TRAER_OBJETO,
    OP_BORRAR_OBJETO,
    OP_ANUNCIAR_OBJETO,
    OP_MANDAR_OBJETO,
    OP_MOVER_OBJETO,
    OP_TRAER_PARTE,
    OP_PROPIEDADES_QUE_HAY,
    OP_DESCRIPCION_DE_PROPIEDAD,
    OP_VALOR_DE_PROPIEDAD,
    OP_FIJAR_PROPIEDAD,
    OP_LISTA_DE_PROPIEDADES,
    OP_TRAER_PARTE_64,
    OP_MANDAR_PARTE,
    OP_CORTAR_OBJETO,
    OP_EMPEZAR_EDICION,
    OP_TERMINAR_EDICION,
];

pub const BIEN: u16 = 0x2001;
pub const ERROR_GENERAL: u16 = 0x2002;
pub const SIN_SESION: u16 = 0x2003;
pub const OPERACION_NO_DISPONIBLE: u16 = 0x2005;
pub const PARAMETRO_NO_DISPONIBLE: u16 = 0x2006;
pub const ENVIO_INCOMPLETO: u16 = 0x2007;
pub const ALMACEN_INVALIDO: u16 = 0x2008;
pub const MANIJA_INVALIDA: u16 = 0x2009;
pub const ALMACEN_LLENO: u16 = 0x200C;
pub const ACCESO_NEGADO: u16 = 0x200F;
pub const ALMACEN_NO_DISPONIBLE: u16 = 0x2013;
pub const SIN_ANUNCIO_VALIDO: u16 = 0x2015;
pub const PADRE_INVALIDO: u16 = 0x201A;
pub const PARAMETRO_INVALIDO: u16 = 0x201D;
pub const SESION_YA_ABIERTA: u16 = 0x201E;
pub const PROPIEDAD_INVALIDA: u16 = 0xA801;
pub const VALOR_DE_PROPIEDAD_INVALIDO: u16 = 0xA803;
pub const POR_GRUPO_NO_DISPONIBLE: u16 = 0xA807;
pub const POR_PROFUNDIDAD_NO_DISPONIBLE: u16 = 0xA808;
pub const PROPIEDAD_NO_DISPONIBLE: u16 = 0xA80A;

/// Avisos que el equipo le manda al computador sin que pregunte.
pub const AVISO_ALMACEN_NUEVO: u16 = 0x4004;
pub const AVISO_ALMACEN_RETIRADO: u16 = 0x4005;

const FORMATO_CUALQUIERA: u16 = 0x3000;
const FORMATO_CARPETA: u16 = 0x3001;

const P_ALMACEN: u16 = 0xDC01;
const P_FORMATO: u16 = 0xDC02;
const P_PROTECCION: u16 = 0xDC03;
const P_TAMANO: u16 = 0xDC04;
const P_NOMBRE_DE_ARCHIVO: u16 = 0xDC07;
const P_MODIFICADO: u16 = 0xDC09;
const P_PADRE: u16 = 0xDC0B;
const P_IDENTIDAD: u16 = 0xDC41;
const P_NOMBRE: u16 = 0xDC44;
const P_NOMBRE_VISIBLE: u16 = 0xDCE0;
const PROPIEDADES: [u16; 10] = [P_ALMACEN, P_FORMATO, P_PROTECCION, P_TAMANO, P_NOMBRE_DE_ARCHIVO, P_MODIFICADO, P_PADRE, P_IDENTIDAD, P_NOMBRE, P_NOMBRE_VISIBLE];

const T_U16: u16 = 0x0004;
const T_U32: u16 = 0x0006;
const T_U64: u16 = 0x0008;
const T_U128: u16 = 0x000A;
const T_TEXTO: u16 = 0xFFFF;

/// «Todos» o «ninguno en particular», según dónde aparezca.
const TODOS: u32 = 0xFFFF_FFFF;

/// De a cuánto se lee y se escribe por las tuberías. Es múltiplo de todos los tamaños de
/// paquete de USB (64, 512 y 1024): así un trozo lleno nunca cierra un envío por accidente.
pub const TROZO: usize = 64 * 1024;
/// Espacio que se le deja siempre al sistema: el computador no puede llenar el disco. En un
/// disco chico es la octava parte; en uno grande, esto.
pub const RESERVA: u64 = 64 * 1024 * 1024;
/// Cuántos archivos y carpetas se alcanzan a nombrar. Pasado esto, los demás no se muestran.
const MAX_OBJETOS: usize = 200_000;
/// Cuántas carpetas hacia adentro se sigue.
const PROFUNDIDAD_MAX: usize = 32;
/// El conjunto de datos más grande que se acepta en memoria (el anuncio de un archivo, un nombre).
const MAX_EN_MEMORIA: usize = 64 * 1024;
/// Cuántos archivos puede tener el computador abiertos para cambiarlos a la vez.
const MAX_EN_EDICION: usize = 16;

// ---------- Por dónde se conversa ----------

/// El camino al computador. En USB, un «envío» es una tanda de paquetes que termina con uno
/// que no viene lleno (o vacío); eso es lo que imitan estas tres operaciones.
pub trait Tuberias {
    /// Lee un envío del computador, o un tramo de uno largo: hasta llenar `destino` o hasta que
    /// el envío termine. Devuelve cuántos bytes llegaron (cero es un envío vacío). `destino`
    /// debe medir un múltiplo del paquete. Si hay un pedido de cancelar del computador, puede
    /// devolver un error de tipo `Interrupted` en vez de leer.
    fn leer(&mut self, destino: &mut [u8]) -> io::Result<usize>;
    /// Manda `datos`. Si miden un múltiplo exacto del paquete, el envío queda abierto y lo que
    /// se mande después se le suma; si no, queda cerrado. Mandar cero bytes cierra el envío.
    fn escribir(&mut self, datos: &[u8]) -> io::Result<()>;
    /// El tamaño de paquete de la conexión (512 en USB 2).
    fn paquete(&self) -> usize;
    /// ¿Pidió el computador cancelar lo que se está haciendo? Preguntarlo lo deja en «no».
    fn cancelado(&mut self) -> bool {
        false
    }
}

impl Orden {
    /// La orden en una línea, para la bitácora.
    pub fn descripcion(&self) -> String {
        format!("{:#06x} {:x?}", self.codigo, self.parametros)
    }
}

/// Lo que el protocolo le pregunta y le cuenta al resto del sistema.
pub trait Vigia {
    /// ¿Puede el computador ver los archivos ahora? (La persona lo permitió y el equipo
    /// estaba desbloqueado.)
    fn acceso(&mut self) -> bool;
    /// El computador abrió o cerró su sesión.
    fn sesion(&mut self, abierta: bool);
    /// Algo cambió en las carpetas compartidas por obra del computador.
    fn cambio(&mut self, que: Cambio);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cambio {
    /// Llegó un archivo completo.
    Llego { carpeta: String, nombre: String },
    /// Se creó una carpeta, o se borró, movió o renombró algo.
    Otro,
}

/// Cómo se presenta el equipo.
#[derive(Clone, Debug, Default)]
pub struct Senas {
    pub fabricante: String,
    pub modelo: String,
    pub version: String,
    pub serie: String,
}

/// Una carpeta compartida. El computador la ve como un «almacenamiento» con su nombre.
#[derive(Clone, Debug)]
pub struct Almacen {
    pub id: u32,
    pub nombre: String,
    pub raiz: PathBuf,
}

// ---------- Armar y leer conjuntos de datos ----------

#[derive(Default)]
struct Paquete(Vec<u8>);

impl Paquete {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u128(&mut self, v: u128) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    /// Un texto: un byte con cuántas letras trae (contando el cero final) y las letras en
    /// UTF-16. Vacío es un solo byte en cero. No caben más de 254 letras.
    fn texto(&mut self, t: &str) {
        let letras: Vec<u16> = t.encode_utf16().take(254).collect();
        if letras.is_empty() {
            self.u8(0);
            return;
        }
        self.u8(letras.len() as u8 + 1);
        for l in letras {
            self.u16(l);
        }
        self.u16(0);
    }
    fn lista_u16(&mut self, v: &[u16]) {
        self.u32(v.len() as u32);
        v.iter().for_each(|x| self.u16(*x));
    }
    fn lista_u32(&mut self, v: &[u32]) {
        self.u32(v.len() as u32);
        v.iter().for_each(|x| self.u32(*x));
    }
}

struct Lectura<'a> {
    datos: &'a [u8],
    en: usize,
}

impl<'a> Lectura<'a> {
    fn nueva(datos: &'a [u8]) -> Self {
        Lectura { datos, en: 0 }
    }
    fn tomar(&mut self, n: usize) -> Option<&'a [u8]> {
        let trozo = self.datos.get(self.en..self.en.checked_add(n)?)?;
        self.en += n;
        Some(trozo)
    }
    fn u8(&mut self) -> Option<u8> {
        self.tomar(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.tomar(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.tomar(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn texto(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        let mut letras = Vec::with_capacity(n);
        for _ in 0..n {
            letras.push(self.u16()?);
        }
        while letras.last() == Some(&0) {
            letras.pop();
        }
        String::from_utf16(&letras).ok()
    }
}

fn u16_en(d: &[u8], en: usize) -> u16 {
    u16::from_le_bytes([d[en], d[en + 1]])
}

fn u32_en(d: &[u8], en: usize) -> u32 {
    u32::from_le_bytes([d[en], d[en + 1], d[en + 2], d[en + 3]])
}

fn cabecera(largo: u64, tipo: u16, codigo: u16, transaccion: u32) -> [u8; 12] {
    let mut c = [0u8; 12];
    // Un contenedor de 4 GiB o más no puede decir su largo: dice «no sé» y termina cuando termina.
    let largo = if largo > 0xFFFF_FFFE { TODOS } else { largo as u32 };
    c[0..4].copy_from_slice(&largo.to_le_bytes());
    c[4..6].copy_from_slice(&tipo.to_le_bytes());
    c[6..8].copy_from_slice(&codigo.to_le_bytes());
    c[8..12].copy_from_slice(&transaccion.to_le_bytes());
    c
}

/// Un aviso listo para mandar por la tubería de avisos.
pub fn aviso(codigo: u16, transaccion: u32, parametros: &[u32]) -> Vec<u8> {
    let mut a = cabecera(12 + 4 * parametros.len() as u64, TIPO_AVISO, codigo, transaccion).to_vec();
    parametros.iter().for_each(|p| a.extend_from_slice(&p.to_le_bytes()));
    a
}

/// ¿Sirve este nombre para un archivo o carpeta? Un nombre suelto: sin barras, sin ser `.` ni
/// `..`, y de un largo que el disco y el protocolo aguanten.
pub fn nombre_valido(nombre: &str) -> bool {
    !nombre.is_empty() && nombre != "." && nombre != ".." && nombre.len() <= 255 && nombre.encode_utf16().count() <= 254 && !nombre.contains(['/', '\0'])
}

/// La fecha como la escribe el protocolo, en la hora local del equipo: `20261226T153000`.
pub fn fecha_a_texto(segundos: i64) -> String {
    match chrono::DateTime::from_timestamp(segundos, 0) {
        Some(instante) => crate::hora_local_de(instante).format("%Y%m%dT%H%M%S").to_string(),
        None => String::new(),
    }
}

/// Lee una fecha del protocolo. Sin zona (lo corriente) es hora local; con `Z`, hora universal.
pub fn texto_a_fecha(texto: &str) -> Option<i64> {
    let base = texto.get(..15)?;
    let fecha = chrono::NaiveDateTime::parse_from_str(base, "%Y%m%dT%H%M%S").ok()?;
    if texto.ends_with('Z') {
        Some(fecha.and_utc().timestamp())
    } else {
        crate::instante_de_hora_local(fecha).map(|i| i.timestamp())
    }
}

/// ¿Son estos bytes una orden completa? (De 12 a 32 bytes, de tipo orden y con su largo bien dicho.)
fn es_orden(d: &[u8]) -> bool {
    (12..=32).contains(&d.len()) && u16_en(d, 4) == TIPO_ORDEN && u32_en(d, 0) as usize == d.len()
}

/// Cuando el computador cancela una copia que venía hacia el equipo, lo que estaba a medio
/// leer termina con su orden siguiente: un paquete corto detrás de los paquetes llenos de
/// datos que alcanzaron a salir. Si lo último que llegó es eso, aquí está la orden.
fn orden_al_final(d: &[u8], paquete: usize) -> Option<Vec<u8>> {
    let cola = &d[d.len() - d.len() % paquete.max(1)..];
    es_orden(cola).then(|| cola.to_vec())
}

fn redondear(n: u64, paquete: usize) -> u64 {
    let p = paquete.max(1) as u64;
    n.div_ceil(p) * p
}

/// Cuánto espacio le queda al computador para escribir (lo libre menos la reserva) y cuánto
/// mide el disco.
pub fn espacio(carpeta: &Path) -> (u64, u64) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(ruta) = std::ffi::CString::new(carpeta.as_os_str().as_bytes()) else { return (0, 0) };
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(ruta.as_ptr(), &mut s) } != 0 {
        return (0, 0);
    }
    let bloque = s.f_frsize as u64;
    let total = s.f_blocks as u64 * bloque;
    ((s.f_bavail as u64 * bloque).saturating_sub(RESERVA.min(total / 8)), total)
}

/// Cambia un nombre por otro sin pisar nada: si el destino ya existe, falla.
fn mover_sin_pisar(de: &Path, a: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let (c_de, c_a) = (std::ffi::CString::new(de.as_os_str().as_bytes())?, std::ffi::CString::new(a.as_os_str().as_bytes())?);
    const SIN_PISAR: libc::c_uint = 1; // RENAME_NOREPLACE
    let r = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, c_de.as_ptr(), libc::AT_FDCWD, c_a.as_ptr(), SIN_PISAR) };
    if r == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        // Un kernel o un sistema de archivos que no sabe hacerlo de una vez: se revisa y se mueve.
        Some(libc::ENOSYS) | Some(libc::EINVAL) if std::fs::symlink_metadata(a).is_err() && std::fs::symlink_metadata(de).is_ok() => std::fs::rename(de, a),
        _ => Err(e),
    }
}

// ---------- Los objetos ----------

struct Nodo {
    almacen: usize,
    /// La manija de la carpeta que lo contiene; 0 = está en la raíz del almacén.
    padre: u32,
    nombre: String,
}

/// Qué número («manija») tiene cada archivo y carpeta que el computador ha visto. Una manija
/// vale mientras viva el programa y sigue a su objeto si se lo renombra o se lo mueve.
#[derive(Default)]
struct Tabla {
    nodos: Vec<Option<Nodo>>,
    por_nombre: HashMap<(usize, u32, String), u32>,
}

impl Tabla {
    fn nodo(&self, manija: u32) -> Option<&Nodo> {
        self.nodos.get((manija as usize).checked_sub(1)?)?.as_ref()
    }

    /// La manija de ese nombre en esa carpeta; si no tenía, se le da una.
    fn alta(&mut self, almacen: usize, padre: u32, nombre: &str) -> Option<u32> {
        let clave = (almacen, padre, nombre.to_string());
        if let Some(m) = self.por_nombre.get(&clave) {
            return Some(*m);
        }
        if self.nodos.len() >= MAX_OBJETOS {
            return None;
        }
        self.nodos.push(Some(Nodo { almacen, padre, nombre: nombre.to_string() }));
        let manija = self.nodos.len() as u32;
        self.por_nombre.insert(clave, manija);
        Some(manija)
    }

    fn baja(&mut self, manija: u32) {
        let Some(lugar) = (manija as usize).checked_sub(1).and_then(|i| self.nodos.get_mut(i)) else { return };
        if let Some(n) = lugar.take() {
            self.por_nombre.remove(&(n.almacen, n.padre, n.nombre));
        }
    }

    /// El objeto cambió de carpeta o de nombre: su manija lo sigue.
    fn cambiar(&mut self, manija: u32, padre: u32, nombre: &str) {
        let Some(Some(n)) = (manija as usize).checked_sub(1).and_then(|i| self.nodos.get_mut(i)) else { return };
        self.por_nombre.remove(&(n.almacen, n.padre, std::mem::take(&mut n.nombre)));
        n.padre = padre;
        n.nombre = nombre.to_string();
        // Si quedaba una manija vieja con ese nombre (de algo que ya no existe), se olvida.
        if let Some(vieja) = self.por_nombre.insert((n.almacen, padre, nombre.to_string()), manija) {
            if vieja != manija {
                if let Some(lugar) = self.nodos.get_mut(vieja as usize - 1) {
                    *lugar = None;
                }
            }
        }
    }
}

/// Lo que se sabe de un objeto al mirarlo en el disco.
struct Dato {
    manija: u32,
    almacen: usize,
    padre: u32,
    nombre: String,
    carpeta: bool,
    tamano: u64,
    modificado: i64,
    ruta: PathBuf,
}

/// Lo que dejó dicho el computador al anunciar un archivo, para cuando lo mande.
struct PorRecibir {
    manija: u32,
    almacen: usize,
    nombre: String,
    destino: PathBuf,
    modificado: Option<i64>,
    /// Ya se creó vacío en su lugar (se anunció con cero bytes).
    ya_esta: bool,
}

enum Fallo {
    /// Se le contesta al computador con este código (y estos números).
    Codigo(u16, Vec<u32>),
    /// El computador canceló: no se contesta nada y se espera su próxima orden.
    Cancelado,
    /// Se cortó la conversación.
    Tuberia(io::Error),
}

fn codigo(c: u16) -> Fallo {
    Fallo::Codigo(c, Vec::new())
}

/// Un error del disco, dicho en un código del protocolo.
fn de_disco(e: io::Error) -> Fallo {
    codigo(match e.raw_os_error() {
        Some(libc::ENOSPC) | Some(libc::EDQUOT) => ALMACEN_LLENO,
        Some(libc::EACCES) | Some(libc::EPERM) | Some(libc::EROFS) => ACCESO_NEGADO,
        Some(libc::ENOENT) => MANIJA_INVALIDA,
        _ => ERROR_GENERAL,
    })
}

/// Un error de las tuberías: o el computador canceló, o se cortó.
fn de_tuberia(e: io::Error) -> Fallo {
    if e.kind() == io::ErrorKind::Interrupted {
        Fallo::Cancelado
    } else {
        Fallo::Tuberia(e)
    }
}

type Resultado<T> = Result<T, Fallo>;

/// Una orden del computador, ya leída.
pub struct Orden {
    codigo: u16,
    parametros: [u32; 5],
}

// ---------- El servidor ----------

pub struct Servidor {
    senas: Senas,
    almacenes: Vec<Almacen>,
    tabla: Tabla,
    /// La carpeta, fuera de las compartidas, donde se reciben los archivos mientras llegan.
    recibiendo: PathBuf,
    sesion: Option<u32>,
    /// El número de la transacción en curso: las respuestas lo repiten.
    transaccion: u32,
    por_recibir: Option<PorRecibir>,
    en_edicion: HashMap<u32, File>,
    buf: Vec<u8>,
    /// Bytes ya leídos que resultaron ser de la orden siguiente.
    pendiente: Option<Vec<u8>>,
}

impl Servidor {
    /// `carpetas`: nombre con que se muestra cada una y dónde está. `recibiendo`: una carpeta
    /// del mismo disco, fuera de las compartidas, para los archivos a medio llegar.
    pub fn nuevo(senas: Senas, carpetas: Vec<(String, PathBuf)>, recibiendo: PathBuf) -> Servidor {
        let almacenes = carpetas.into_iter().enumerate().map(|(i, (nombre, raiz))| Almacen { id: ((i as u32 + 1) << 16) | 1, nombre, raiz }).collect();
        // Lo que haya quedado de una corrida anterior a medio llegar se bota.
        let _ = std::fs::remove_dir_all(&recibiendo);
        let _ = std::fs::create_dir_all(&recibiendo);
        Servidor {
            senas,
            almacenes,
            tabla: Tabla::default(),
            recibiendo,
            sesion: None,
            transaccion: 0,
            por_recibir: None,
            en_edicion: HashMap::new(),
            buf: vec![0u8; TROZO],
            pendiente: None,
        }
    }

    pub fn almacenes(&self) -> &[Almacen] {
        &self.almacenes
    }

    /// El número de la última transacción (los avisos lo llevan).
    pub fn transaccion(&self) -> u32 {
        self.transaccion
    }

    /// Se soltó el cable o el computador reinició la conversación: se olvida la sesión y lo
    /// que estuviera a medias.
    pub fn cable_suelto(&mut self, v: &mut dyn Vigia) {
        if self.sesion.take().is_some() {
            v.sesion(false);
        }
        self.soltar_lo_pendiente();
        self.pendiente = None;
    }

    fn soltar_lo_pendiente(&mut self) {
        if let Some(p) = self.por_recibir.take() {
            if !p.ya_esta {
                self.tabla.baja(p.manija);
            }
        }
        self.en_edicion.clear();
    }

    /// Atiende una orden del computador, de principio a fin. Espera lo que haga falta a que llegue.
    pub fn atender(&mut self, t: &mut dyn Tuberias, v: &mut dyn Vigia) -> io::Result<()> {
        let orden = self.esperar_orden(t)?;
        self.cumplir(orden, t, v)
    }

    /// Hace lo que la orden pide y le contesta al computador.
    pub fn cumplir(&mut self, orden: Orden, t: &mut dyn Tuberias, v: &mut dyn Vigia) -> io::Result<()> {
        let respondido = match self.despachar(&orden, t, v) {
            Ok(numeros) => self.responder(t, BIEN, &numeros),
            Err(Fallo::Codigo(c, numeros)) => self.responder(t, c, &numeros),
            Err(Fallo::Cancelado) => Ok(()),
            Err(Fallo::Tuberia(e)) => Err(e),
        };
        match respondido {
            // El computador canceló justo al final: no espera respuesta.
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(()),
            otro => otro,
        }
    }

    fn responder(&mut self, t: &mut dyn Tuberias, codigo: u16, numeros: &[u32]) -> io::Result<()> {
        let mut r = cabecera(12 + 4 * numeros.len() as u64, TIPO_RESPUESTA, codigo, self.transaccion).to_vec();
        numeros.iter().for_each(|n| r.extend_from_slice(&n.to_le_bytes()));
        t.escribir(&r)
    }

    // ----- leer -----

    /// Espera la próxima orden. Lo que no sea una orden (envíos vacíos, datos sueltos) se salta.
    pub fn esperar_orden(&mut self, t: &mut dyn Tuberias) -> io::Result<Orden> {
        loop {
            let n = match self.pendiente.take() {
                Some(p) => {
                    self.buf[..p.len()].copy_from_slice(&p);
                    p.len()
                }
                None => match t.leer(&mut self.buf) {
                    Ok(n) => n,
                    // Un pedido de cancelar sin nada en curso: no hay qué cancelar.
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                        t.cancelado();
                        continue;
                    }
                    Err(e) => return Err(e),
                },
            };
            t.cancelado();
            if n < 12 {
                continue;
            }
            // Datos de una copia cancelada con la orden siguiente pegada al final: se toma la orden.
            if !es_orden(&self.buf[..n]) {
                if let Some(orden) = orden_al_final(&self.buf[..n], t.paquete()).filter(|o| o.len() < n) {
                    self.pendiente = Some(orden);
                    continue;
                }
            }
            let (largo, tipo) = (u32_en(&self.buf, 0), u16_en(&self.buf, 4));
            match tipo {
                TIPO_ORDEN => {
                    let mut parametros = [0u32; 5];
                    for (i, p) in parametros.iter_mut().enumerate().take((n - 12) / 4) {
                        *p = u32_en(&self.buf, 12 + 4 * i);
                    }
                    self.transaccion = u32_en(&self.buf, 8);
                    return Ok(Orden { codigo: u16_en(&self.buf, 6), parametros });
                }
                // Datos que nadie esperaba: se leen hasta el final para no confundirlos con órdenes.
                TIPO_DATOS => {
                    let paquete = t.paquete();
                    if largo == TODOS {
                        let mut ultimo = n;
                        while ultimo == self.buf.len() {
                            ultimo = t.leer(&mut self.buf)?;
                        }
                    } else {
                        let mut falta = (largo as u64).saturating_sub(n as u64);
                        while falta > 0 {
                            let pedir = redondear(falta, paquete).min(self.buf.len() as u64) as usize;
                            let m = t.leer(&mut self.buf[..pedir])?;
                            if m == 0 {
                                break;
                            }
                            falta = falta.saturating_sub(m as u64);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Lee los datos que el computador manda con la orden en curso y se los va pasando a
    /// `destino`. Si `destino` falla, igual se lee hasta el final (el computador no deja de
    /// mandar) y se devuelve ese fallo. Devuelve cuántos bytes llegaron.
    fn recibir(&mut self, t: &mut dyn Tuberias, mut destino: impl FnMut(&[u8]) -> io::Result<()>) -> Resultado<u64> {
        let mut buf = std::mem::take(&mut self.buf);
        let r = self.recibir_con(t, &mut buf, &mut destino);
        self.buf = buf;
        r
    }

    fn recibir_con(&mut self, t: &mut dyn Tuberias, buf: &mut [u8], destino: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> Resultado<u64> {
        // El primer tramo trae la cabecera, que dice cuánto viene. Se pide un solo paquete.
        let paquete = t.paquete().clamp(1, buf.len());
        let n = loop {
            let n = match self.pendiente.take() {
                Some(p) => {
                    buf[..p.len()].copy_from_slice(&p);
                    p.len()
                }
                None => t.leer(&mut buf[..paquete]).map_err(de_tuberia)?,
            };
            if t.cancelado() {
                self.pendiente = orden_al_final(&buf[..n], paquete);
                return Err(Fallo::Cancelado);
            }
            if n >= 12 {
                break n;
            }
        };
        if u16_en(buf, 4) != TIPO_DATOS {
            // No mandó datos sino otra cosa (seguramente su orden siguiente): se guarda.
            self.pendiente = Some(buf[..n].to_vec());
            return Err(codigo(ENVIO_INCOMPLETO));
        }
        // El largo que anuncia la cabecera sirve para pedir bien el último tramo, pero no manda:
        // lo que manda es dónde termina el envío. Con un archivo de 4 GB o más, el largo no
        // cabe en sus 32 bits y hay computadores que, en vez de decir «no sé», lo mandan
        // recortado (4,5 GB se anuncian como 205 MB). Creerle sería quedarse con el comienzo
        // del archivo y botar el resto. Android tampoco le cree.
        let largo = u32_en(buf, 0);
        let anunciado = (largo != TODOS).then(|| (largo as u64).saturating_sub(12));
        let mut fallo: Option<io::Error> = None;
        let mut recibido = 0u64;
        let mut entregar = |trozo: &[u8], recibido: &mut u64| {
            if fallo.is_none() && !trozo.is_empty() {
                if let Err(e) = destino(trozo) {
                    fallo = Some(e);
                }
            }
            *recibido += trozo.len() as u64;
        };
        entregar(&buf[12..n], &mut recibido);
        // Los datos terminan como termina todo envío por USB: con un paquete que no viene
        // lleno, o con uno vacío si lo anterior calzó justo. Hay que leer hasta verlo, también
        // cuando ya llegaron todos los bytes anunciados: el computador no escucha la respuesta
        // mientras no le reciban ese paquete vacío, y los dos se quedarían esperando.
        //
        // Una cabecera sola (12 bytes) no cuenta como final: hay computadores que la mandan
        // aparte y los datos después, en otro envío.
        let solo_cabecera = n == 12 && anunciado != Some(0);
        let mut corto = n < paquete && !solo_cabecera;
        while !corto {
            // Se pide siempre un poco más de lo que falta según lo anunciado, para que la
            // lectura termine con el paquete corto (o vacío) y no antes.
            let pedir = match anunciado.map(|a| a.saturating_sub(recibido)) {
                Some(falta) if falta > 0 => redondear(falta + 1, paquete).min(buf.len() as u64) as usize,
                _ => buf.len(),
            };
            let n = t.leer(&mut buf[..pedir]).map_err(de_tuberia)?;
            if t.cancelado() {
                self.pendiente = orden_al_final(&buf[..n], paquete);
                return Err(Fallo::Cancelado);
            }
            entregar(&buf[..n], &mut recibido);
            corto = n < pedir;
        }
        if anunciado.is_some_and(|a| recibido < a) {
            return Err(codigo(ENVIO_INCOMPLETO));
        }
        match fallo {
            Some(e) => Err(de_disco(e)),
            None => Ok(recibido),
        }
    }

    /// Los datos de una orden, cuando son pocos y caben en memoria (un anuncio, un nombre).
    fn recibir_en_memoria(&mut self, t: &mut dyn Tuberias) -> Resultado<Vec<u8>> {
        let mut datos = Vec::new();
        let mut de_mas = false;
        self.recibir(t, |trozo| {
            if datos.len() + trozo.len() > MAX_EN_MEMORIA {
                de_mas = true;
            } else {
                datos.extend_from_slice(trozo);
            }
            Ok(())
        })?;
        if de_mas {
            return Err(codigo(PARAMETRO_INVALIDO));
        }
        Ok(datos)
    }

    // ----- escribir -----

    /// Manda un conjunto de datos que está en memoria.
    fn enviar(&mut self, t: &mut dyn Tuberias, orden: &Orden, datos: &[u8]) -> Resultado<()> {
        let mut todo = cabecera(12 + datos.len() as u64, TIPO_DATOS, orden.codigo, self.transaccion).to_vec();
        todo.extend_from_slice(datos);
        for trozo in todo.chunks(TROZO) {
            t.escribir(trozo).map_err(de_tuberia)?;
        }
        if todo.len() % t.paquete().max(1) == 0 {
            t.escribir(&[]).map_err(de_tuberia)?;
        }
        Ok(())
    }

    /// Manda un tramo de un archivo, del disco al cable, sin pasarlo entero por la memoria.
    fn enviar_archivo(&mut self, t: &mut dyn Tuberias, orden: &Orden, archivo: &File, desde: u64, cuanto: u64) -> Resultado<()> {
        let mut buf = std::mem::take(&mut self.buf);
        let r = (|| -> Resultado<()> {
            buf[..12].copy_from_slice(&cabecera(12 + cuanto, TIPO_DATOS, orden.codigo, self.transaccion));
            let paquete = t.paquete().max(1);
            let (mut lleno, mut leido, mut mandado) = (12usize, 0u64, 0u64);
            let mut corto = false;
            loop {
                // Se llena el trozo desde el disco.
                while lleno < buf.len() && leido < cuanto && !corto {
                    let tope = (buf.len() - lleno).min((cuanto - leido) as usize);
                    match archivo.read_at(&mut buf[lleno..lleno + tope], desde + leido) {
                        // El archivo se acortó mientras se mandaba.
                        Ok(0) => corto = true,
                        Ok(n) => {
                            lleno += n;
                            leido += n as u64;
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => corto = true,
                    }
                }
                let ultimo = leido >= cuanto || corto;
                if lleno > 0 {
                    t.escribir(&buf[..lleno]).map_err(de_tuberia)?;
                    if t.cancelado() {
                        return Err(Fallo::Cancelado);
                    }
                    mandado += lleno as u64;
                }
                if ultimo {
                    // Si todo calzó justo en paquetes llenos, falta decir que terminó.
                    if mandado % paquete as u64 == 0 {
                        t.escribir(&[]).map_err(de_tuberia)?;
                    }
                    break;
                }
                lleno = 0;
            }
            if corto {
                return Err(codigo(ENVIO_INCOMPLETO));
            }
            Ok(())
        })();
        self.buf = buf;
        r
    }

    // ----- los objetos -----

    fn almacen_de(&self, id: u32) -> Option<usize> {
        self.almacenes.iter().position(|a| a.id == id)
    }

    /// Dónde está en el disco un objeto y qué es, mirándolo ahora. `None` si ya no existe tal
    /// como se lo conocía. El camino se revisa paso a paso: nunca cruza un enlace simbólico.
    fn dato(&self, manija: u32) -> Option<Dato> {
        let nodo = self.tabla.nodo(manija)?;
        let mut nombres = vec![nodo.nombre.as_str()];
        let mut padre = nodo.padre;
        while padre != 0 {
            if nombres.len() > PROFUNDIDAD_MAX {
                return None;
            }
            let n = self.tabla.nodo(padre)?;
            if n.almacen != nodo.almacen {
                return None;
            }
            nombres.push(n.nombre.as_str());
            padre = n.padre;
        }
        let mut ruta = self.almacenes.get(nodo.almacen)?.raiz.clone();
        let mut meta = None;
        for (i, nombre) in nombres.iter().rev().enumerate() {
            ruta.push(nombre);
            let m = std::fs::symlink_metadata(&ruta).ok()?;
            let ultimo = i + 1 == nombres.len();
            if !(m.is_dir() || (ultimo && m.is_file())) {
                return None;
            }
            meta = Some(m);
        }
        let meta = meta?;
        use std::os::unix::fs::MetadataExt;
        Some(Dato {
            manija,
            almacen: nodo.almacen,
            padre: nodo.padre,
            nombre: nodo.nombre.clone(),
            carpeta: meta.is_dir(),
            tamano: if meta.is_dir() { 0 } else { meta.len() },
            modificado: meta.mtime(),
            ruta,
        })
    }

    fn exigir(&self, manija: u32) -> Resultado<Dato> {
        self.dato(manija).ok_or_else(|| codigo(MANIJA_INVALIDA))
    }

    /// La carpeta en disco que corresponde a «dentro de esta manija» (0 = la raíz del almacén).
    fn carpeta_de(&self, almacen: usize, padre: u32) -> Resultado<PathBuf> {
        if padre == 0 {
            return Ok(self.almacenes[almacen].raiz.clone());
        }
        match self.dato(padre) {
            Some(d) if d.carpeta && d.almacen == almacen => Ok(d.ruta),
            _ => Err(codigo(PADRE_INVALIDO)),
        }
    }

    /// Lo que hay directamente dentro de una carpeta. Solo archivos y carpetas de verdad: los
    /// enlaces y demás cosas raras no se muestran.
    fn hijos(&mut self, almacen: usize, padre: u32) -> Resultado<Vec<u32>> {
        let carpeta = self.carpeta_de(almacen, padre)?;
        let mut lista = Vec::new();
        for entrada in std::fs::read_dir(&carpeta).map_err(de_disco)?.flatten() {
            let Ok(tipo) = entrada.file_type() else { continue };
            if !(tipo.is_file() || tipo.is_dir()) {
                continue;
            }
            let nombre = entrada.file_name();
            let Some(nombre) = nombre.to_str().filter(|n| nombre_valido(n)) else { continue };
            if let Some(m) = self.tabla.alta(almacen, padre, nombre) {
                lista.push(m);
            }
        }
        lista.sort_unstable();
        Ok(lista)
    }

    /// Todo lo que hay en un almacén, carpetas adentro incluidas.
    fn todo_lo_de(&mut self, almacen: usize) -> Resultado<Vec<u32>> {
        let mut lista = Vec::new();
        let mut por_mirar = vec![(0u32, 0usize)];
        while let Some((padre, hondo)) = por_mirar.pop() {
            for m in self.hijos(almacen, padre)? {
                lista.push(m);
                if hondo < PROFUNDIDAD_MAX && self.dato(m).is_some_and(|d| d.carpeta) {
                    por_mirar.push((m, hondo + 1));
                }
            }
        }
        lista.sort_unstable();
        Ok(lista)
    }

    /// Los objetos que pide una orden de listar: de qué almacén (o de todos), de qué formato y
    /// dentro de qué carpeta (`TODOS` = solo la raíz; 0 = todo, carpetas adentro incluidas).
    fn listar(&mut self, almacen: u32, formato: u32, padre: u32) -> Resultado<Vec<u32>> {
        let almacenes: Vec<usize> = if almacen == TODOS {
            (0..self.almacenes.len()).collect()
        } else {
            vec![self.almacen_de(almacen).ok_or_else(|| codigo(ALMACEN_INVALIDO))?]
        };
        let mut lista = Vec::new();
        if padre != TODOS && padre != 0 {
            let d = self.dato(padre).filter(|d| d.carpeta && almacenes.contains(&d.almacen)).ok_or_else(|| codigo(PADRE_INVALIDO))?;
            lista = self.hijos(d.almacen, padre)?;
        } else {
            for a in almacenes {
                lista.extend(if padre == 0 { self.todo_lo_de(a)? } else { self.hijos(a, 0)? });
            }
        }
        if formato != 0 && formato != TODOS {
            lista.retain(|m| self.dato(*m).is_some_and(|d| formato_de(&d) as u32 == formato));
        }
        Ok(lista)
    }

    // ----- las operaciones -----

    fn despachar(&mut self, orden: &Orden, t: &mut dyn Tuberias, v: &mut dyn Vigia) -> Resultado<Vec<u32>> {
        let p = orden.parametros;
        match orden.codigo {
            OP_DATOS_DEL_EQUIPO => {
                let datos = self.datos_del_equipo();
                self.enviar(t, orden, &datos)?;
                return Ok(vec![]);
            }
            OP_ABRIR_SESION => {
                if let Some(abierta) = self.sesion {
                    return Err(Fallo::Codigo(SESION_YA_ABIERTA, vec![abierta]));
                }
                if p[0] == 0 {
                    return Err(codigo(PARAMETRO_INVALIDO));
                }
                self.sesion = Some(p[0]);
                v.sesion(true);
                return Ok(vec![]);
            }
            _ => {}
        }
        if self.sesion.is_none() {
            // Una orden que trae datos los manda igual: hay que leerlos antes de contestar.
            if matches!(orden.codigo, OP_ANUNCIAR_OBJETO | OP_MANDAR_OBJETO | OP_FIJAR_PROPIEDAD | OP_MANDAR_PARTE) {
                let _ = self.recibir(t, |_| Ok(()));
            }
            return Err(codigo(SIN_SESION));
        }
        match orden.codigo {
            OP_CERRAR_SESION => {
                self.sesion = None;
                self.soltar_lo_pendiente();
                v.sesion(false);
                Ok(vec![])
            }
            OP_ALMACENES => {
                let ids: Vec<u32> = if v.acceso() { self.almacenes.iter().map(|a| a.id).collect() } else { Vec::new() };
                let mut d = Paquete::default();
                d.lista_u32(&ids);
                self.enviar(t, orden, &d.0)?;
                Ok(vec![])
            }
            OP_PROPIEDADES_QUE_HAY => {
                let mut d = Paquete::default();
                d.lista_u16(&PROPIEDADES);
                self.enviar(t, orden, &d.0)?;
                Ok(vec![])
            }
            OP_DESCRIPCION_DE_PROPIEDAD => {
                let d = descripcion_de_propiedad(p[0] as u16).ok_or_else(|| codigo(PROPIEDAD_INVALIDA))?;
                self.enviar(t, orden, &d)?;
                Ok(vec![])
            }
            // De aquí en adelante todo toca los archivos: hace falta el permiso.
            _ if !v.acceso() => {
                if matches!(orden.codigo, OP_ANUNCIAR_OBJETO | OP_MANDAR_OBJETO | OP_FIJAR_PROPIEDAD | OP_MANDAR_PARTE) {
                    let _ = self.recibir(t, |_| Ok(()));
                }
                Err(codigo(if orden.codigo == OP_DATOS_DEL_ALMACEN { ALMACEN_NO_DISPONIBLE } else { ACCESO_NEGADO }))
            }
            OP_DATOS_DEL_ALMACEN => {
                let a = self.almacen_de(p[0]).ok_or_else(|| codigo(ALMACEN_INVALIDO))?;
                let (libre, total) = espacio(&self.almacenes[a].raiz);
                let mut d = Paquete::default();
                d.u16(0x0003); // memoria fija
                d.u16(0x0002); // con carpetas
                d.u16(0x0000); // se puede leer y escribir
                d.u64(total);
                d.u64(libre);
                d.u32(TODOS); // cuántos objetos más caben: no se cuenta así
                d.texto(&self.almacenes[a].nombre);
                d.texto(&self.almacenes[a].nombre);
                self.enviar(t, orden, &d.0)?;
                Ok(vec![])
            }
            OP_CUANTOS_OBJETOS => Ok(vec![self.listar(p[0], p[1], p[2])?.len() as u32]),
            OP_MANIJAS => {
                let lista = self.listar(p[0], p[1], p[2])?;
                let mut d = Paquete::default();
                d.lista_u32(&lista);
                self.enviar(t, orden, &d.0)?;
                Ok(vec![])
            }
            OP_DATOS_DEL_OBJETO => {
                let dato = self.exigir(p[0])?;
                let d = self.datos_del_objeto(&dato);
                self.enviar(t, orden, &d)?;
                Ok(vec![])
            }
            OP_TRAER_OBJETO => {
                let (archivo, tamano) = self.abrir_para_leer(p[0])?;
                self.enviar_archivo(t, orden, &archivo, 0, tamano)?;
                Ok(vec![])
            }
            OP_TRAER_PARTE | OP_TRAER_PARTE_64 => {
                let (desde, cuanto) = if orden.codigo == OP_TRAER_PARTE { (p[1] as u64, p[2] as u64) } else { (p[1] as u64 | (p[2] as u64) << 32, p[3] as u64) };
                // Si está abierto para cambiarlo, se lee de ahí: así se ve lo recién escrito.
                let (archivo, tamano) = match self.en_edicion.get(&p[0]).and_then(|a| a.try_clone().ok()) {
                    Some(a) => {
                        let tamano = a.metadata().map_err(de_disco)?.len();
                        (a, tamano)
                    }
                    None => self.abrir_para_leer(p[0])?,
                };
                let cuanto = cuanto.min(tamano.saturating_sub(desde));
                self.enviar_archivo(t, orden, &archivo, desde, cuanto)?;
                Ok(vec![cuanto as u32])
            }
            OP_BORRAR_OBJETO => {
                let dato = self.exigir(p[0])?;
                let borrado = if dato.carpeta { std::fs::remove_dir_all(&dato.ruta) } else { std::fs::remove_file(&dato.ruta) };
                borrado.map_err(de_disco)?;
                self.tabla.baja(p[0]);
                self.en_edicion.remove(&p[0]);
                v.cambio(Cambio::Otro);
                Ok(vec![])
            }
            OP_ANUNCIAR_OBJETO => self.anunciar_objeto(p[0], p[1], t, v),
            OP_MANDAR_OBJETO => self.mandar_objeto(t, v),
            OP_MOVER_OBJETO => {
                let dato = self.exigir(p[0])?;
                let a = self.almacen_de(p[1]).ok_or_else(|| codigo(ALMACEN_INVALIDO))?;
                if a != dato.almacen {
                    // De una carpeta compartida a otra: que el computador copie y borre.
                    return Err(codigo(OPERACION_NO_DISPONIBLE));
                }
                let padre = if p[2] == TODOS { 0 } else { p[2] };
                let destino = self.carpeta_de(a, padre)?.join(&dato.nombre);
                mover_sin_pisar(&dato.ruta, &destino).map_err(|_| codigo(ERROR_GENERAL))?;
                self.tabla.cambiar(p[0], padre, &dato.nombre);
                v.cambio(Cambio::Otro);
                Ok(vec![])
            }
            OP_VALOR_DE_PROPIEDAD => {
                let dato = self.exigir(p[0])?;
                let mut d = Paquete::default();
                self.valor_de_propiedad(&dato, p[1] as u16, &mut d).ok_or_else(|| codigo(PROPIEDAD_NO_DISPONIBLE))?;
                self.enviar(t, orden, &d.0)?;
                Ok(vec![])
            }
            OP_FIJAR_PROPIEDAD => {
                let datos = self.recibir_en_memoria(t)?;
                let dato = self.exigir(p[0])?;
                if p[1] as u16 != P_NOMBRE_DE_ARCHIVO {
                    return Err(codigo(if PROPIEDADES.contains(&(p[1] as u16)) { ACCESO_NEGADO } else { PROPIEDAD_NO_DISPONIBLE }));
                }
                // Cambiarle el nombre, en la misma carpeta.
                let nombre = Lectura::nueva(&datos).texto().filter(|n| nombre_valido(n)).ok_or_else(|| codigo(VALOR_DE_PROPIEDAD_INVALIDO))?;
                if nombre != dato.nombre {
                    mover_sin_pisar(&dato.ruta, &dato.ruta.with_file_name(&nombre)).map_err(|_| codigo(ERROR_GENERAL))?;
                    self.tabla.cambiar(p[0], dato.padre, &nombre);
                    v.cambio(Cambio::Otro);
                }
                Ok(vec![])
            }
            OP_LISTA_DE_PROPIEDADES => {
                let d = self.lista_de_propiedades(p[0], p[1], p[2], p[3], p[4])?;
                self.enviar(t, orden, &d)?;
                Ok(vec![])
            }
            OP_EMPEZAR_EDICION => {
                let dato = self.exigir(p[0])?;
                if dato.carpeta || (self.en_edicion.len() >= MAX_EN_EDICION && !self.en_edicion.contains_key(&p[0])) {
                    return Err(codigo(ERROR_GENERAL));
                }
                let archivo = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(&dato.ruta).map_err(de_disco)?;
                self.en_edicion.insert(p[0], archivo);
                Ok(vec![])
            }
            OP_MANDAR_PARTE => {
                let desde = p[1] as u64 | (p[2] as u64) << 32;
                // (Un desplazamiento disparatado se rechaza: más allá no hay archivo posible.)
                let Some(archivo) = self.en_edicion.get(&p[0]).and_then(|a| a.try_clone().ok()).filter(|_| desde < 1 << 60) else {
                    let _ = self.recibir(t, |_| Ok(()));
                    return Err(codigo(ERROR_GENERAL));
                };
                // Sin pasar de lo que queda libre: lo que ya ocupa el archivo no se cuenta de nuevo.
                let ocupa = archivo.metadata().map(|m| m.len()).unwrap_or(0);
                let libre = self.almacen_de_manija(p[0]).map(|a| espacio(&self.almacenes[a].raiz).0).unwrap_or(0);
                let mut escrito = 0u64;
                let total = self.recibir(t, |trozo| {
                    let fin = desde + escrito + trozo.len() as u64;
                    if fin > ocupa && fin - ocupa > libre {
                        return Err(io::Error::from_raw_os_error(libc::ENOSPC));
                    }
                    archivo.write_all_at(trozo, desde + escrito)?;
                    escrito += trozo.len() as u64;
                    Ok(())
                })?;
                Ok(vec![total as u32])
            }
            OP_CORTAR_OBJETO => {
                let archivo = self.en_edicion.get(&p[0]).ok_or_else(|| codigo(ERROR_GENERAL))?;
                let largo = p[1] as u64 | (p[2] as u64) << 32;
                let ocupa = archivo.metadata().map(|m| m.len()).unwrap_or(0);
                let libre = self.almacen_de_manija(p[0]).map(|a| espacio(&self.almacenes[a].raiz).0).unwrap_or(0);
                if largo > ocupa && largo - ocupa > libre {
                    return Err(codigo(ALMACEN_LLENO));
                }
                archivo.set_len(largo).map_err(de_disco)?;
                Ok(vec![])
            }
            OP_TERMINAR_EDICION => {
                let archivo = self.en_edicion.remove(&p[0]).ok_or_else(|| codigo(ERROR_GENERAL))?;
                let _ = archivo.sync_data();
                if let Some(d) = self.dato(p[0]) {
                    v.cambio(Cambio::Llego { carpeta: self.almacenes[d.almacen].nombre.clone(), nombre: d.nombre });
                }
                Ok(vec![])
            }
            _ => Err(codigo(OPERACION_NO_DISPONIBLE)),
        }
    }

    fn almacen_de_manija(&self, manija: u32) -> Option<usize> {
        self.tabla.nodo(manija).map(|n| n.almacen)
    }

    fn abrir_para_leer(&self, manija: u32) -> Resultado<(File, u64)> {
        let dato = self.exigir(manija)?;
        if dato.carpeta {
            return Err(codigo(MANIJA_INVALIDA));
        }
        let archivo = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(&dato.ruta).map_err(de_disco)?;
        let tamano = archivo.metadata().map_err(de_disco)?.len();
        Ok((archivo, tamano))
    }

    fn datos_del_equipo(&self) -> Vec<u8> {
        let mut d = Paquete::default();
        d.u16(100); // versión del estándar: 1.00
        d.u32(6); // extensión: la de MTP
        d.u16(100);
        d.texto("microsoft.com: 1.0; android.com: 1.0;");
        d.u16(0); // modo de funcionamiento: el normal
        d.lista_u16(&OPERACIONES);
        d.lista_u16(&[AVISO_ALMACEN_NUEVO, AVISO_ALMACEN_RETIRADO]);
        d.lista_u16(&[]); // propiedades del equipo
        d.lista_u16(&[]); // formatos que captura
        d.lista_u16(&[FORMATO_CUALQUIERA, FORMATO_CARPETA]);
        d.texto(&self.senas.fabricante);
        d.texto(&self.senas.modelo);
        d.texto(&self.senas.version);
        d.texto(&self.senas.serie);
        d.0
    }

    fn datos_del_objeto(&self, o: &Dato) -> Vec<u8> {
        let fecha = fecha_a_texto(o.modificado);
        let mut d = Paquete::default();
        d.u32(self.almacenes[o.almacen].id);
        d.u16(formato_de(o));
        d.u16(0); // sin protección
        d.u32(o.tamano.min(TODOS as u64) as u32);
        d.u16(0); // miniatura: no hay
        d.u32(0);
        d.u32(0);
        d.u32(0);
        d.u32(0); // ancho, alto y profundidad de imagen: no se miran
        d.u32(0);
        d.u32(0);
        d.u32(o.padre);
        d.u16(if o.carpeta { 1 } else { 0 });
        d.u32(0);
        d.u32(0);
        d.texto(&o.nombre);
        d.texto(&fecha);
        d.texto(&fecha);
        d.texto("");
        d.0
    }

    /// Escribe el valor de una propiedad de un objeto y devuelve de qué tipo es.
    fn valor_de_propiedad(&self, o: &Dato, propiedad: u16, d: &mut Paquete) -> Option<u16> {
        Some(match propiedad {
            P_ALMACEN => {
                d.u32(self.almacenes[o.almacen].id);
                T_U32
            }
            P_FORMATO => {
                d.u16(formato_de(o));
                T_U16
            }
            P_PROTECCION => {
                d.u16(0);
                T_U16
            }
            P_TAMANO => {
                d.u64(o.tamano);
                T_U64
            }
            P_NOMBRE_DE_ARCHIVO | P_NOMBRE | P_NOMBRE_VISIBLE => {
                d.texto(&o.nombre);
                T_TEXTO
            }
            P_MODIFICADO => {
                d.texto(&fecha_a_texto(o.modificado));
                T_TEXTO
            }
            P_PADRE => {
                d.u32(o.padre);
                T_U32
            }
            P_IDENTIDAD => {
                // Un número que identifica al objeto y no cambia entre conexiones: sale de dónde está.
                let relativa = o.ruta.strip_prefix(&self.almacenes[o.almacen].raiz).unwrap_or(&o.ruta);
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                for b in relativa.to_string_lossy().bytes() {
                    h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
                }
                d.u128((self.almacenes[o.almacen].id as u128) << 64 | h as u128);
                T_U128
            }
            _ => return None,
        })
    }

    /// Las propiedades de uno o de varios objetos, de una sola vez.
    fn lista_de_propiedades(&mut self, manija: u32, formato: u32, propiedad: u32, grupo: u32, profundidad: u32) -> Resultado<Vec<u8>> {
        if propiedad == 0 {
            return Err(codigo(if grupo != 0 { POR_GRUPO_NO_DISPONIBLE } else { PARAMETRO_NO_DISPONIBLE }));
        }
        let propiedades: Vec<u16> = if propiedad == TODOS {
            PROPIEDADES.to_vec()
        } else if PROPIEDADES.contains(&(propiedad as u16)) {
            vec![propiedad as u16]
        } else {
            return Err(codigo(PROPIEDAD_NO_DISPONIBLE));
        };
        // Qué objetos: uno, los de una carpeta, o todos.
        let (manija, profundidad) = if profundidad == TODOS && (manija == 0 || manija == TODOS) { (TODOS, 0) } else { (manija, profundidad) };
        let mut objetos = match (manija, profundidad) {
            (TODOS, 0) => self.listar(TODOS, 0, 0)?,
            (0, 1) => self.listar(TODOS, 0, TODOS)?,
            (m, 1) => {
                let d = self.exigir(m)?;
                if d.carpeta {
                    self.hijos(d.almacen, m)?
                } else {
                    Vec::new()
                }
            }
            (m, 0) => {
                self.exigir(m)?;
                vec![m]
            }
            _ => return Err(codigo(POR_PROFUNDIDAD_NO_DISPONIBLE)),
        };
        if formato != 0 {
            objetos.retain(|m| self.dato(*m).is_some_and(|d| formato_de(&d) as u32 == formato));
        }
        let mut d = Paquete::default();
        let mut cuantos = 0u32;
        d.u32(0);
        for m in objetos {
            let Some(o) = self.dato(m) else { continue };
            for p in &propiedades {
                let mut valor = Paquete::default();
                let Some(tipo) = self.valor_de_propiedad(&o, *p, &mut valor) else { continue };
                d.u32(o.manija);
                d.u16(*p);
                d.u16(tipo);
                d.0.extend_from_slice(&valor.0);
                cuantos += 1;
            }
        }
        d.0[0..4].copy_from_slice(&cuantos.to_le_bytes());
        Ok(d.0)
    }

    /// El computador anuncia un archivo o una carpeta que quiere crear. La carpeta se crea ya;
    /// el archivo, cuando lleguen sus datos con la orden siguiente.
    fn anunciar_objeto(&mut self, almacen: u32, padre: u32, t: &mut dyn Tuberias, v: &mut dyn Vigia) -> Resultado<Vec<u32>> {
        let datos = self.recibir_en_memoria(t)?;
        // Un anuncio nuevo deja sin efecto el anterior.
        if let Some(p) = self.por_recibir.take() {
            if !p.ya_esta {
                self.tabla.baja(p.manija);
            }
        }
        if self.almacenes.is_empty() {
            return Err(codigo(ALMACEN_INVALIDO));
        }
        // Sin decir en cuál almacén, va al primero.
        let a = if almacen == 0 { 0 } else { self.almacen_de(almacen).ok_or_else(|| codigo(ALMACEN_INVALIDO))? };
        let padre = if padre == TODOS { 0 } else { padre };
        let carpeta = self.carpeta_de(a, padre)?;
        // El anuncio: lo que importa es el formato, el tamaño, el nombre y la fecha.
        let mut l = Lectura::nueva(&datos);
        let leido = (|| {
            l.tomar(4)?;
            let formato = l.u16()?;
            l.tomar(2)?;
            let tamano = l.u32()?;
            l.tomar(40)?;
            let nombre = l.texto()?;
            let _creado = l.texto();
            let modificado = l.texto().and_then(|f| texto_a_fecha(&f));
            Some((formato, tamano, nombre, modificado))
        })();
        let Some((formato, tamano, nombre, modificado)) = leido else { return Err(codigo(PARAMETRO_INVALIDO)) };
        if !nombre_valido(&nombre) {
            return Err(codigo(PARAMETRO_INVALIDO));
        }
        let destino = carpeta.join(&nombre);
        // Ya hay algo con ese nombre: no se pisa. (El computador borra primero si quiere reemplazar.)
        if std::fs::symlink_metadata(&destino).is_ok() {
            return Err(codigo(ERROR_GENERAL));
        }
        let id = self.almacenes[a].id;
        if formato == FORMATO_CARPETA {
            std::fs::create_dir(&destino).map_err(de_disco)?;
            let manija = self.tabla.alta(a, padre, &nombre).ok_or_else(|| codigo(ALMACEN_LLENO))?;
            v.cambio(Cambio::Otro);
            return Ok(vec![id, padre, manija]);
        }
        if tamano != TODOS && tamano as u64 > espacio(&self.almacenes[a].raiz).0 {
            return Err(codigo(ALMACEN_LLENO));
        }
        let manija = self.tabla.alta(a, padre, &nombre).ok_or_else(|| codigo(ALMACEN_LLENO))?;
        // Un archivo vacío queda creado desde ya: hay computadores que no mandan nada después.
        let ya_esta = tamano == 0 && std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&destino).is_ok();
        if ya_esta {
            v.cambio(Cambio::Llego { carpeta: self.almacenes[a].nombre.clone(), nombre: nombre.clone() });
        }
        self.por_recibir = Some(PorRecibir { manija, almacen: a, nombre, destino, modificado, ya_esta });
        Ok(vec![id, padre, manija])
    }

    /// Llegan los datos del archivo anunciado: se reciben aparte y, enteros, se ponen en su lugar.
    fn mandar_objeto(&mut self, t: &mut dyn Tuberias, v: &mut dyn Vigia) -> Resultado<Vec<u32>> {
        let Some(p) = self.por_recibir.take() else {
            let _ = self.recibir(t, |_| Ok(()));
            return Err(codigo(SIN_ANUNCIO_VALIDO));
        };
        let temporal = self.recibiendo.join(format!("en-camino-{}", p.manija));
        let olvidar = |yo: &mut Servidor| {
            let _ = std::fs::remove_file(&temporal);
            if !p.ya_esta {
                yo.tabla.baja(p.manija);
            }
        };
        let mut archivo = match std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o644).custom_flags(libc::O_NOFOLLOW).open(&temporal) {
            Ok(a) => a,
            Err(e) => {
                let _ = self.recibir(t, |_| Ok(()));
                olvidar(self);
                return Err(de_disco(e));
            }
        };
        let raiz = self.almacenes[p.almacen].raiz.clone();
        // El espacio se vuelve a mirar cada tanto: el anuncio pudo no decir el tamaño.
        let (mut libre, mut desde_que_se_miro) = (espacio(&raiz).0, 0u64);
        let recibido = self.recibir(t, |trozo| {
            desde_que_se_miro += trozo.len() as u64;
            if desde_que_se_miro > libre / 2 || desde_que_se_miro > 16 * 1024 * 1024 {
                libre = espacio(&raiz).0;
                desde_que_se_miro = 0;
            }
            if trozo.len() as u64 > libre {
                return Err(io::Error::from_raw_os_error(libc::ENOSPC));
            }
            archivo.write_all(trozo)
        });
        if let Err(fallo) = recibido {
            drop(archivo);
            olvidar(self);
            return Err(fallo);
        }
        let _ = archivo.sync_data();
        // (Una fecha anterior a 1980 es un computador que no la sabía y mandó ceros.)
        if let Some(segundos) = p.modificado.filter(|s| *s > 315_532_800) {
            let _ = archivo.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(segundos as u64));
        }
        drop(archivo);
        let puesto = if p.ya_esta { std::fs::rename(&temporal, &p.destino) } else { mover_sin_pisar(&temporal, &p.destino) };
        if puesto.is_err() {
            olvidar(self);
            return Err(codigo(ERROR_GENERAL));
        }
        // (De un archivo anunciado vacío ya se avisó cuando se creó.)
        if !p.ya_esta {
            v.cambio(Cambio::Llego { carpeta: self.almacenes[p.almacen].nombre.clone(), nombre: p.nombre.clone() });
        }
        Ok(vec![])
    }
}

/// Para el computador, todo archivo es «de cualquier tipo» (se guía por el nombre) y toda
/// carpeta es una carpeta.
fn formato_de(o: &Dato) -> u16 {
    if o.carpeta {
        FORMATO_CARPETA
    } else {
        FORMATO_CUALQUIERA
    }
}

/// Cómo es una propiedad: de qué tipo, si se puede cambiar y cuánto vale si no se dice.
fn descripcion_de_propiedad(propiedad: u16) -> Option<Vec<u8>> {
    let tipo = match propiedad {
        P_ALMACEN | P_PADRE => T_U32,
        P_FORMATO | P_PROTECCION => T_U16,
        P_TAMANO => T_U64,
        P_IDENTIDAD => T_U128,
        P_NOMBRE_DE_ARCHIVO | P_NOMBRE | P_NOMBRE_VISIBLE | P_MODIFICADO => T_TEXTO,
        _ => return None,
    };
    let mut d = Paquete::default();
    d.u16(propiedad);
    d.u16(tipo);
    // Solo el nombre del archivo se puede cambiar.
    d.u8(if propiedad == P_NOMBRE_DE_ARCHIVO { 1 } else { 0 });
    match tipo {
        T_U16 => d.u16(0),
        T_U32 => d.u32(0),
        T_U64 => d.u64(0),
        T_U128 => d.u128(0),
        _ => d.u8(0),
    }
    d.u32(0); // grupo: ninguno
    d.u8(if propiedad == P_MODIFICADO { 3 } else { 0 }); // forma: una fecha, o ninguna
    Some(d.0)
}
