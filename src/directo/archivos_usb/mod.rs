//! Los archivos de la persona, por el cable USB: la tablet aparece en el administrador de
//! archivos del computador y se le pueden copiar y sacar documentos, como a un teléfono.
//!
//! Es otra puerta, distinta del puerto de diagnóstico, y también viene cerrada. Lo que deja
//! pasar es poco: el computador ve las carpetas de la persona que se le indiquen (Documentos
//! y Música) y nada del sistema. Y la abre la persona:
//!
//! - **Cerrado**: el equipo no ofrece sus archivos por el cable.
//! - **Preguntar**: cada vez que se conecta un computador, hay que aceptarlo en la pantalla.
//! - **Siempre**: cualquier computador que se enchufe los ve.
//!
//! En los dos últimos, además, el equipo tiene que estar desbloqueado en el momento en que el
//! computador entra: enchufar una tablet bloqueada no muestra nada. Una vez adentro, el
//! computador sigue viendo los archivos hasta que se desenchufa (aunque la pantalla se bloquee:
//! si no, una copia larga se cortaría a la mitad).
//!
//! Cómo está armado: el protocolo está en `mtp.rs` y no sabe de USB. Aquí están las tuberías
//! de verdad (`usb.rs` arma el dispositivo), un hilo que atiende al computador, otro que
//! escucha lo que el kernel cuenta del cable y otro que manda los avisos.
//!
//! **Cancelar una copia.** Cuando el computador cancela, manda un pedido de control con seis
//! bytes de datos. En el kernel 4.4 de la SM-T510 (el 4.4.177 y el 4.4.302), leer esos seis
//! bytes puede botar el equipo entero: deja de responder y lo reinicia el perro guardián, sin
//! un mensaje del kernel. El controlador USB del kernel (`dwc3`), al terminar un pedido de
//! control con pocos datos, «desmapea» una memoria que nunca mapeó; si por el control de esta
//! interfaz todavía no salió ningún dato hacia el computador, la dirección que usa es cero, y
//! ahí es cuando el equipo muere (comprobado en la tablet). El arreglo es un parche del kernel
//! (`kernel/sm-t510/parches/`, comprobado también). Los kernels compilados aquí con parches lo
//! dicen en su versión (`parches_del_kernel`): con uno de esos, el pedido se atiende como manda
//! el protocolo, leyendo sus seis bytes. Con cualquier otro, el pedido no se lee: se rechaza
//! (al computador le llega un error en lugar de un «cancelado») y se toma nota de que quiso
//! cancelar.
//!
//! Con los dos, no se interrumpe nada que esté en curso por el cable. Si la copia venía hacia
//! el equipo, se espera lo próximo que mande el computador (su orden siguiente) y ahí se
//! abandona el archivo a medio llegar. Si la copia salía del equipo, el computador ya no va a
//! leer lo que quedó a medio mandar: se le da un momento y, si sigue pendiente, se retira el
//! equipo del cable y se vuelve a anunciar (el computador lo ve desenchufarse y enchufarse).
//!
//! Para probar un kernel hay una lectura de un solo uso: ver `PRUEBA_DE_CANCELAR`.

pub mod mtp;

use crate::directo::puerto::canal::textos_de;
use crate::directo::usb::{self, Extremos, IdentidadUsb, Interfaz};
use crate::plataforma::{registrar, PermisoUsb};
use mtp::{Cambio, Tuberias, Vigia};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Una bitácora para cuando algo anda mal con el cable: cada línea se graba a disco antes de
/// seguir, de modo que si el equipo se cae queda escrito lo último que hizo. Se enciende
/// dejando un archivo `depurar-archivos-usb` en la carpeta de datos (y se apaga borrándolo);
/// lo anotado queda en `archivos-usb.log`, ahí mismo. Apagada no cuesta nada.
static BITACORA: std::sync::OnceLock<Option<Mutex<std::fs::File>>> = std::sync::OnceLock::new();

/// Para probar un kernel: si en la carpeta de datos hay un archivo `leer-cancelar`, el próximo
/// pedido de cancelar se atiende como manda el protocolo, leyendo sus seis bytes, que es lo que
/// bota el kernel 4.4 de la SM-T510 sin el parche (ver arriba). Vale una sola vez: el archivo se borra
/// antes de leer, para que un equipo que se caiga vuelva prudente. Conviene encender también la
/// bitácora.
static PRUEBA_DE_CANCELAR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// ¿Se pidió la prueba? Preguntarlo la gasta.
fn toca_leer_el_cancelar() -> bool {
    let Some(marca) = PRUEBA_DE_CANCELAR.get().filter(|m| m.exists()) else { return false };
    let borrada = std::fs::remove_file(marca).is_ok();
    // Que el borrado quede en el disco antes de arriesgar el equipo.
    if let Some(carpeta) = marca.parent().and_then(|c| std::fs::File::open(c).ok()) {
        let _ = carpeta.sync_all();
    }
    borrada
}

/// Cuántos parches de Óxido OS lleva un kernel, según su versión: los que se compilan con
/// `kernel/sm-t510/compilar.sh` la terminan en «-oxido» y la cuenta
/// («4.4.302-g669b9584-oxido1»). Cualquier otro kernel, cero.
pub(crate) fn parches_del_kernel(version: &str) -> u32 {
    version.trim().rsplit_once("-oxido").and_then(|(_, cuenta)| cuenta.parse().ok()).unwrap_or(0)
}

/// ¿El kernel que corre lleva el arreglo del pedido de cancelar? Es el primer parche
/// (`kernel/sm-t510/parches/0001…`), así que basta con que lleve alguno. Se mira una vez.
fn kernel_arreglado() -> bool {
    static ARREGLADO: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ARREGLADO.get_or_init(|| std::fs::read_to_string("/proc/sys/kernel/osrelease").map(|v| parches_del_kernel(&v) >= 1).unwrap_or(false))
}

fn abrir_bitacora(datos: &std::path::Path) {
    let _ = PRUEBA_DE_CANCELAR.set(datos.join("leer-cancelar"));
    BITACORA.get_or_init(|| {
        if !datos.join("depurar-archivos-usb").exists() {
            return None;
        }
        std::fs::OpenOptions::new().create(true).append(true).open(datos.join("archivos-usb.log")).ok().map(Mutex::new)
    });
}

fn bitacora(texto: impl FnOnce() -> String) {
    if let Some(Some(archivo)) = BITACORA.get() {
        if let Ok(mut a) = archivo.lock() {
            let _ = writeln!(a, "{}", texto());
            let _ = a.sync_data();
        }
    }
}

/// La descripción de la interfaz para el kernel: una interfaz de «imágenes fijas» (clase 6,
/// subclase 1, protocolo 1: la que usan las cámaras y los teléfonos para MTP) con tres
/// tuberías: datos de ida, datos de vuelta y avisos. Formato de `linux/usb/functionfs.h`, v2.
pub fn descriptores() -> Vec<u8> {
    let interfaz: [u8; 9] = [9, 4, 0, 0, 3, 6, 1, 1, 1];
    let tuberia = |direccion: u8, clase: u8, paquete: u16, intervalo: u8| -> [u8; 7] { [7, 5, direccion, clase, paquete as u8, (paquete >> 8) as u8, intervalo] };
    // Los avisos son cortos (28 bytes alcanzan) y el computador los pide cada tanto.
    let avisos = tuberia(0x83, 3, 28, 6);
    // Lo que USB 3 pide después de cada tubería.
    let acompanante: [u8; 6] = [6, 0x30, 0, 0, 0, 0];
    let acompanante_de_avisos: [u8; 6] = [6, 0x30, 0, 0, 28, 0];
    let lenta = [&interfaz[..], &tuberia(0x01, 2, 64, 0), &tuberia(0x82, 2, 64, 0), &avisos].concat();
    let rapida = [&interfaz[..], &tuberia(0x01, 2, 512, 0), &tuberia(0x82, 2, 512, 0), &avisos].concat();
    let super_rapida = [&interfaz[..], &tuberia(0x01, 2, 1024, 0), &acompanante, &tuberia(0x82, 2, 1024, 0), &acompanante, &avisos, &acompanante_de_avisos].concat();
    let cuerpo = [&4u32.to_le_bytes()[..], &4u32.to_le_bytes(), &7u32.to_le_bytes(), &lenta, &rapida, &super_rapida].concat();
    let mut d = Vec::new();
    d.extend_from_slice(&3u32.to_le_bytes()); // la marca de «descriptores, versión 2»
    d.extend_from_slice(&((12 + cuerpo.len()) as u32).to_le_bytes());
    d.extend_from_slice(&7u32.to_le_bytes()); // trae las tres velocidades
    d.extend_from_slice(&cuerpo);
    d
}

/// El nombre de la interfaz. Los computadores con Linux reconocen el protocolo por esta palabra.
pub fn textos() -> Vec<u8> {
    textos_de("MTP")
}

fn a_numero(p: PermisoUsb) -> u8 {
    match p {
        PermisoUsb::Cerrado => 0,
        PermisoUsb::Preguntar => 1,
        PermisoUsb::Siempre => 2,
    }
}

fn de_numero(n: u8) -> PermisoUsb {
    match n {
        1 => PermisoUsb::Preguntar,
        2 => PermisoUsb::Siempre,
        _ => PermisoUsb::Cerrado,
    }
}

/// Lo que comparten los hilos de esta puerta y el bucle del sistema.
#[derive(Default)]
pub struct Compartido {
    permiso: AtomicU8,
    desbloqueada: AtomicBool,
    /// Hay un computador con el cable puesto y la interfaz activa.
    enchufado: AtomicBool,
    /// El computador abrió su sesión: está mirando.
    sesion: AtomicBool,
    /// Se le dio paso (vale hasta que se desenchufe).
    concedido: AtomicBool,
    /// La persona dijo que no (vale hasta que se desenchufe).
    negado: AtomicBool,
    /// Hay una pregunta en pantalla esperando respuesta.
    pregunta: AtomicBool,
    /// El computador preguntó por los archivos y no se le mostró nada: si después se le da
    /// paso, hay que avisarle que aparecieron.
    vio_vacio: AtomicBool,
    /// El computador pidió cancelar lo que se está haciendo.
    cancelar: AtomicBool,
    /// El cable se soltó (o el computador reinició la conversación) desde la última orden.
    suelto: AtomicBool,
    /// La interfaz ya está preparada en el kernel.
    preparada: AtomicBool,
    /// El kernel no aceptó ofrecer la interfaz por el cable.
    falla: AtomicBool,
    /// El hilo que atiende está mandando algo por el cable (o a punto de hacerlo).
    escribiendo: AtomicBool,
    transaccion: AtomicU32,
    almacenes: Mutex<Vec<u32>>,
    avisos: Mutex<Option<Sender<Vec<u8>>>>,
    novedades: Mutex<Vec<Cambio>>,
    /// Para despertar al bucle del sistema.
    despertar: AtomicUsize,
}

impl Compartido {
    fn permiso(&self) -> PermisoUsb {
        de_numero(self.permiso.load(Ordering::Relaxed))
    }

    fn despertar_al_sistema(&self) {
        let fd = self.despertar.load(Ordering::Relaxed) as i32;
        if fd > 0 {
            let uno = 1u64.to_ne_bytes();
            unsafe { libc::write(fd, uno.as_ptr() as *const libc::c_void, 8) };
        }
    }

    /// La regla de quién pasa. Se revisa cada vez que algo cambia: el computador abre su
    /// sesión, la persona desbloquea el equipo, cambia el permiso.
    pub fn revisar(&self) {
        if self.concedido.load(Ordering::Relaxed) || !self.sesion.load(Ordering::Relaxed) || !self.desbloqueada.load(Ordering::Relaxed) {
            return;
        }
        match self.permiso() {
            PermisoUsb::Siempre => self.conceder(),
            PermisoUsb::Preguntar => {
                if !self.negado.load(Ordering::Relaxed) && !self.pregunta.swap(true, Ordering::Relaxed) {
                    self.despertar_al_sistema();
                }
            }
            PermisoUsb::Cerrado => {}
        }
    }

    fn conceder(&self) {
        if self.concedido.swap(true, Ordering::Relaxed) {
            return;
        }
        registrar("archivos por USB: un computador puede ver los archivos");
        // Si ya había mirado y no vio nada, se le avisa que ahora sí hay.
        if self.vio_vacio.swap(false, Ordering::Relaxed) {
            let transaccion = self.transaccion.load(Ordering::Relaxed);
            let ids = self.almacenes.lock().map(|a| a.clone()).unwrap_or_default();
            if let Ok(avisos) = self.avisos.lock() {
                if let Some(tx) = avisos.as_ref() {
                    for id in ids {
                        let _ = tx.send(mtp::aviso(mtp::AVISO_ALMACEN_NUEVO, transaccion, &[id]));
                    }
                }
            }
        }
        self.despertar_al_sistema();
    }

    /// Lo que eligió la persona y si el equipo está desbloqueado. Devuelve si la puerta estaba
    /// abierta antes y si queda abierta ahora.
    fn fijar(&self, permiso: PermisoUsb, desbloqueada: bool) -> (bool, bool) {
        let antes = self.permiso.swap(a_numero(permiso), Ordering::Relaxed);
        self.desbloqueada.store(desbloqueada, Ordering::Relaxed);
        if permiso != PermisoUsb::Preguntar {
            self.pregunta.store(false, Ordering::Relaxed);
        }
        self.revisar();
        (antes != 0, permiso != PermisoUsb::Cerrado)
    }

    /// Lo que la persona contestó a «¿mostrarle tus documentos a este computador?».
    fn contestar(&self, si: bool) {
        if !self.pregunta.swap(false, Ordering::Relaxed) {
            return;
        }
        if si {
            self.conceder();
        } else {
            self.negado.store(true, Ordering::Relaxed);
            registrar("archivos por USB: no se dejó pasar al computador");
        }
    }

    /// El cable se soltó: lo concedido y lo negado valían para esa conexión.
    fn soltar(&self) {
        self.enchufado.store(false, Ordering::Relaxed);
        self.sesion.store(false, Ordering::Relaxed);
        self.concedido.store(false, Ordering::Relaxed);
        self.negado.store(false, Ordering::Relaxed);
        self.pregunta.store(false, Ordering::Relaxed);
        self.vio_vacio.store(false, Ordering::Relaxed);
        self.suelto.store(true, Ordering::Relaxed);
        self.despertar_al_sistema();
    }

    /// El computador pidió cancelar lo que se está haciendo.
    fn pedir_cancelar(&self) {
        self.cancelar.store(true, Ordering::SeqCst);
        // Si se le estaba mandando algo, ya no lo va a leer. Se le da un momento (pudo haberlo
        // leído justo antes) y, si sigue pendiente, la única manera sana de soltarlo en este
        // kernel es retirar el equipo del cable y volver a anunciarlo.
        for _ in 0..30 {
            if !self.escribiendo.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !self.escribiendo.load(Ordering::SeqCst) {
            return;
        }
        registrar("archivos por USB: el computador canceló una copia que iba saliendo; se reinicia la conexión por el cable");
        bitacora(|| "control: se retira el equipo del cable y se vuelve a anunciar".to_string());
        let r = usb::reanunciar();
        bitacora(|| format!("control: anunciado de nuevo -> {r:?}"));
    }
}

/// Esta puerta, vista desde el bucle del sistema.
pub struct ArchivosUsb {
    compartido: Arc<Compartido>,
    /// Se puede esperar sobre este descriptor: tiene algo cuando hay una novedad.
    pub aviso: i32,
}

impl ArchivosUsb {
    /// Echa a andar el hilo que atiende. No falla: si el USB no sirve, lo anota y reintenta.
    /// `carpetas`: con qué nombre se muestra cada una y dónde está. `recibiendo`: una carpeta
    /// del mismo disco, fuera de las compartidas, para los archivos a medio llegar.
    pub fn abrir(identidad: IdentidadUsb, senas: mtp::Senas, carpetas: Vec<(String, PathBuf)>, recibiendo: PathBuf, permiso: PermisoUsb) -> ArchivosUsb {
        let aviso = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        let compartido = Arc::new(Compartido::default());
        compartido.permiso.store(a_numero(permiso), Ordering::Relaxed);
        compartido.despertar.store(aviso.max(0) as usize, Ordering::Relaxed);
        let hilo = Hilo { identidad, senas, carpetas, recibiendo, compartido: compartido.clone() };
        if let Err(e) = std::thread::Builder::new().name("archivos-usb".into()).spawn(move || hilo.correr()) {
            registrar(&format!("archivos por USB: no se pudo lanzar su hilo: {e}"));
        }
        ArchivosUsb { compartido, aviso }
    }

    /// Lo que eligió la persona y si el equipo está desbloqueado. Se llama en cada vuelta del
    /// sistema. Al cerrar, el equipo deja de ofrecer sus archivos de inmediato.
    pub fn fijar(&self, permiso: PermisoUsb, desbloqueada: bool) {
        let c = &self.compartido;
        let (estaba, queda) = c.fijar(permiso, desbloqueada);
        if estaba != queda && c.preparada.load(Ordering::Relaxed) {
            // El hilo puede estar esperando al computador: dejar de ofrecer la interfaz lo saca
            // de esa espera, y volver a ofrecerla lo deja seguir.
            let _ = usb::ofrecer(Interfaz::Archivos, queda);
            if !queda {
                c.soltar();
            }
        }
    }

    /// ¿Quedó la puerta sin abrir porque el kernel no aceptó ofrecerla?
    pub fn falla(&self) -> bool {
        self.compartido.falla.load(Ordering::Relaxed)
    }

    /// ¿Hay que preguntarle a la persona si deja pasar a un computador?
    pub fn pregunta(&self) -> bool {
        self.compartido.pregunta.load(Ordering::Relaxed)
    }

    /// Lo que la persona contestó.
    pub fn contestar(&self, si: bool) {
        self.compartido.contestar(si);
    }

    /// ¿Hay un computador viendo los archivos ahora?
    pub fn conectado(&self) -> bool {
        let c = &self.compartido;
        c.concedido.load(Ordering::Relaxed) && c.sesion.load(Ordering::Relaxed) && c.enchufado.load(Ordering::Relaxed)
    }

    /// Lo que el computador cambió desde la última vez que se preguntó.
    pub fn novedades(&self) -> Vec<Cambio> {
        self.compartido.novedades.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default()
    }

    /// Deja el aviso en cero (se llama después de despertar por él).
    pub fn vaciar_aviso(&self) {
        let mut cuenta = [0u8; 8];
        unsafe { libc::read(self.aviso, cuenta.as_mut_ptr() as *mut libc::c_void, 8) };
    }
}

/// Lo justo para probar la regla de quién pasa sin un cable de verdad.
#[cfg(test)]
pub mod para_pruebas {
    use super::*;

    pub fn fijar(c: &Compartido, permiso: PermisoUsb, desbloqueada: bool) {
        c.fijar(permiso, desbloqueada);
    }
    pub fn sesion(c: &Compartido, abierta: bool) {
        c.sesion.store(abierta, Ordering::Relaxed);
        c.revisar();
    }
    pub fn concedido(c: &Compartido) -> bool {
        c.concedido.load(Ordering::Relaxed)
    }
    pub fn pregunta(c: &Compartido) -> bool {
        c.pregunta.load(Ordering::Relaxed)
    }
    pub fn contestar(c: &Compartido, si: bool) {
        c.contestar(si);
    }
    pub fn soltar(c: &Compartido) {
        c.soltar();
    }
}

// ---------- Las tuberías de verdad ----------

struct TuberiasUsb {
    extremos: Arc<Extremos>,
    compartido: Arc<Compartido>,
}

/// Pedirle al kernel la descripción de una tubería tal como quedó con la velocidad del cable.
const PEDIR_DESCRIPCION: u32 = 0x8009_6782; // FUNCTIONFS_ENDPOINT_DESC

impl Tuberias for TuberiasUsb {
    fn leer(&mut self, destino: &mut [u8]) -> io::Result<usize> {
        if self.compartido.cancelar.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        // (Una lectura en curso no se interrumpe: si el computador cancela, termina cuando
        // llega lo próximo que mande, y ahí el protocolo ve que hubo un pedido de cancelar.)
        let r = (&self.extremos.del_pc).read(destino);
        // A la bitácora van las lecturas que no son un trozo lleno de una copia: las que cuentan.
        if !matches!(&r, Ok(n) if *n == destino.len() && *n >= 4096) {
            bitacora(|| format!("  leer({}) -> {r:?}{}", destino.len(), if self.compartido.cancelar.load(Ordering::SeqCst) { " [con pedido de cancelar]" } else { "" }));
        }
        r
    }

    fn escribir(&mut self, datos: &[u8]) -> io::Result<()> {
        // El orden importa: primero se avisa que se va a escribir y después se mira si hay un
        // pedido de cancelar. Quien cancela hace lo mismo al revés, y así uno de los dos se
        // entera siempre.
        self.compartido.escribiendo.store(true, Ordering::SeqCst);
        let r = if self.compartido.cancelar.load(Ordering::SeqCst) { Err(io::ErrorKind::Interrupted.into()) } else { usb::escribir_envio(&self.extremos.al_pc, datos) };
        self.compartido.escribiendo.store(false, Ordering::SeqCst);
        if r.is_err() || datos.len() < 4096 {
            bitacora(|| format!("  escribir({}) -> {r:?}", datos.len()));
        }
        r
    }

    fn paquete(&self) -> usize {
        let mut d = [0u8; 9];
        let r = unsafe { libc::ioctl(self.extremos.al_pc.as_raw_fd(), PEDIR_DESCRIPCION as _, d.as_mut_ptr()) };
        let paquete = u16::from_le_bytes([d[4], d[5]]) as usize & 0x7ff;
        if r == 0 && paquete > 0 {
            paquete
        } else {
            usb::paquete_segun_el_cable()
        }
    }

    fn cancelado(&mut self) -> bool {
        self.compartido.cancelar.swap(false, Ordering::SeqCst)
    }
}

/// Lo que el protocolo le pregunta y le cuenta al sistema.
struct Guardia {
    compartido: Arc<Compartido>,
}

impl Vigia for Guardia {
    fn acceso(&mut self) -> bool {
        self.compartido.revisar();
        let pasa = self.compartido.concedido.load(Ordering::Relaxed);
        if !pasa {
            self.compartido.vio_vacio.store(true, Ordering::Relaxed);
        }
        pasa
    }

    fn sesion(&mut self, abierta: bool) {
        self.compartido.sesion.store(abierta, Ordering::Relaxed);
        if abierta {
            self.compartido.revisar();
        }
        self.compartido.despertar_al_sistema();
    }

    fn cambio(&mut self, que: Cambio) {
        if let Ok(mut n) = self.compartido.novedades.lock() {
            // Sin acumular sin fin si nadie las recoge.
            if n.len() < 1000 {
                n.push(que);
            }
        }
        self.compartido.despertar_al_sistema();
    }
}

// ---------- Los hilos ----------

struct Hilo {
    identidad: IdentidadUsb,
    senas: mtp::Senas,
    carpetas: Vec<(String, PathBuf)>,
    recibiendo: PathBuf,
    compartido: Arc<Compartido>,
}

impl Hilo {
    fn correr(self) {
        let c = self.compartido.clone();
        if let Some(datos) = self.recibiendo.parent() {
            abrir_bitacora(datos);
        }
        bitacora(|| "--- arranca el hilo de archivos por USB".to_string());
        for (_, carpeta) in &self.carpetas {
            let _ = std::fs::create_dir_all(carpeta);
        }
        let mut servidor = mtp::Servidor::nuevo(self.senas.clone(), self.carpetas.clone(), self.recibiendo.clone());
        if let Ok(mut ids) = c.almacenes.lock() {
            *ids = servidor.almacenes().iter().map(|a| a.id).collect();
        }
        let mut guardia = Guardia { compartido: c.clone() };
        let mut extremos: Option<Arc<Extremos>> = None;
        let mut tuberias: Option<TuberiasUsb> = None;
        let mut ultimo_error = String::new();
        let mut anotar = |texto: String| {
            if texto != ultimo_error {
                registrar(&texto);
                ultimo_error = texto;
            }
        };
        loop {
            if c.permiso() == PermisoUsb::Cerrado {
                if usb::ofrecida(Interfaz::Archivos) {
                    let _ = usb::ofrecer(Interfaz::Archivos, false);
                    registrar("archivos por USB: cerrado");
                    c.soltar();
                }
                if c.suelto.swap(false, Ordering::Relaxed) {
                    servidor.cable_suelto(&mut guardia);
                }
                c.falla.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            let Some(e) = extremos.clone() else {
                match self.preparar() {
                    Ok(e) => extremos = Some(e),
                    Err(e) => {
                        anotar(format!("archivos por USB: no se pudo preparar: {e}"));
                        std::thread::sleep(Duration::from_secs(3));
                    }
                }
                continue;
            };
            if !usb::ofrecida(Interfaz::Archivos) {
                // Si el kernel ya dijo que no, no se insiste: cada intento retira el equipo del
                // cable y corta lo que esté haciendo el puerto de diagnóstico. Se vuelve a
                // probar cuando la persona cierre y abra de nuevo.
                if c.falla.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                match usb::ofrecer(Interfaz::Archivos, true) {
                    Ok(()) => registrar(&format!("archivos por USB: ofrecidos (permiso: {})", c.permiso().nombre())),
                    Err(e) => {
                        anotar(format!("archivos por USB: el kernel no aceptó ofrecerlos: {e}"));
                        c.falla.store(true, Ordering::Relaxed);
                        c.despertar_al_sistema();
                        continue;
                    }
                }
            }
            let tuberias = tuberias.get_or_insert_with(|| TuberiasUsb { extremos: e, compartido: c.clone() });
            // Lo que manda el computador no es de fiar. Si algo de aquí fallara de una manera
            // no prevista, no se cae el sistema ni se queda sin esta puerta: se anota, se
            // olvida la conversación y se sigue atendiendo.
            let atendida = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let orden = servidor.esperar_orden(tuberias);
                bitacora(|| match &orden {
                    Ok(o) => format!("orden {}", o.descripcion()),
                    Err(e) => format!("esperando orden: {e}"),
                });
                // Si mientras se esperaba se soltó el cable, lo que había de la conexión
                // anterior (la sesión, un archivo a medio anunciar) ya no vale.
                if c.suelto.swap(false, Ordering::Relaxed) {
                    servidor.cable_suelto(&mut guardia);
                }
                let r = orden.and_then(|o| servidor.cumplir(o, tuberias, &mut guardia));
                bitacora(|| format!("  atendida: {r:?}"));
                r
            }));
            c.transaccion.store(servidor.transaccion(), Ordering::Relaxed);
            match atendida {
                Ok(Ok(())) => {}
                // Se cortó: el cable se desenchufó o la interfaz dejó de ofrecerse.
                Ok(Err(_)) => {
                    servidor.cable_suelto(&mut guardia);
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(_) => {
                    registrar("archivos por USB: falló la atención de una orden; se empieza de nuevo");
                    servidor.cable_suelto(&mut guardia);
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    }

    /// Prepara la interfaz en el kernel y lanza los dos hilos que la acompañan. Pasa una vez.
    fn preparar(&self) -> io::Result<Arc<Extremos>> {
        let extremos = usb::preparar(&self.identidad, Interfaz::Archivos, &descriptores(), &textos())?;
        let (tx, rx) = channel::<Vec<u8>>();
        {
            let (e, c) = (extremos.clone(), self.compartido.clone());
            std::thread::Builder::new().name("archivos-usb-control".into()).spawn(move || escuchar_el_control(e, c))?;
        }
        {
            let e = extremos.clone();
            // Los avisos salen por su propia tubería, cuando el computador los pide: si no los
            // pide, este hilo se queda esperando y nada más.
            std::thread::Builder::new().name("archivos-usb-avisos".into()).spawn(move || {
                while let Ok(aviso) = rx.recv() {
                    if let Some(tuberia) = e.avisos.as_ref() {
                        let _ = usb::escribir_envio(tuberia, &aviso);
                    }
                }
            })?;
        }
        if let Ok(mut avisos) = self.compartido.avisos.lock() {
            *avisos = Some(tx);
        }
        self.compartido.preparada.store(true, Ordering::Relaxed);
        Ok(extremos)
    }
}

/// Lo que el kernel cuenta por el control de la interfaz: si el computador la activó o la
/// soltó, y los tres pedidos de control que el protocolo define (cancelar, reiniciar y «¿cómo
/// estás?»).
fn escuchar_el_control(extremos: Arc<Extremos>, c: Arc<Compartido>) {
    let mut control = &extremos.control;
    let mut aviso = [0u8; usb::LARGO_DEL_AVISO];
    while control.read_exact(&mut aviso).is_ok() {
        bitacora(|| format!("control: aviso {} · pedido {:02x?}", aviso[8], &aviso[..8]));
        match aviso[8] {
            usb::AVISO_ACTIVADA => c.enchufado.store(true, Ordering::Relaxed),
            // (Lo que estuviera esperando por el cable, el kernel ya lo dio por terminado.)
            usb::AVISO_SOLTADA | usb::AVISO_RETIRADA => c.soltar(),
            usb::AVISO_PEDIDO => {
                let (tipo, pedido, largo) = (aviso[0], aviso[1], u16::from_le_bytes([aviso[6], aviso[7]]) as usize);
                match (tipo, pedido) {
                    // Cancelar lo que se está haciendo. Con un kernel arreglado se atiende como
                    // manda el protocolo: se leen sus seis bytes (eso lo da por aceptado) y se
                    // cancela.
                    (0x21, 0x64) if kernel_arreglado() => {
                        let mut datos = [0u8; 6];
                        let leido = control.read(&mut datos[..largo.min(6)]);
                        bitacora(|| format!("control: cancelar, aceptado -> {leido:?} {datos:02x?}"));
                        c.pedir_cancelar();
                        bitacora(|| "control: cancelar anotado".to_string());
                    }
                    // Con cualquier otro kernel, esos seis bytes NO se leen (ver arriba: leerlos
                    // puede botar la SM-T510): el pedido se rechaza y se toma nota de que quiso
                    // cancelar. Salvo que se haya pedido la prueba de un solo uso.
                    (0x21, 0x64) if toca_leer_el_cancelar() => {
                        registrar("archivos por USB: prueba pedida: se leen los datos del pedido de cancelar");
                        bitacora(|| format!("control: cancelar, PRUEBA: leyendo sus {largo} bytes"));
                        let mut datos = [0u8; 6];
                        let leido = control.read(&mut datos[..largo.min(6)]);
                        bitacora(|| format!("control: cancelar leído -> {leido:?} {datos:02x?}"));
                        registrar(&format!("archivos por USB: prueba: datos del pedido de cancelar leídos ({leido:?}); el kernel sigue en pie"));
                        c.pedir_cancelar();
                    }
                    (0x21, 0x64) => {
                        let rechazo = control.write(&[]);
                        bitacora(|| format!("control: cancelar, rechazado -> {rechazo:?}"));
                        c.pedir_cancelar();
                        bitacora(|| "control: cancelar anotado".to_string());
                    }
                    // Empezar de cero. Tampoco se acepta por el control (misma prudencia), pero
                    // se hace lo que pide.
                    (0x21, 0x66) => {
                        let _ = control.write(&[]);
                        c.suelto.store(true, Ordering::Relaxed);
                        c.pedir_cancelar();
                    }
                    // «¿Cómo estás?»: bien. (Lista para la orden siguiente, que es lo que el
                    // computador quiere saber después de cancelar.)
                    (0xA1, 0x67) => {
                        let estado = [4u8, 0, 0x01, 0x20];
                        let _ = control.write(&estado[..largo.min(4)]);
                    }
                    // Cualquier otro pedido se rechaza. Al kernel se le dice haciendo lo
                    // contrario de lo que el pedido espera.
                    (tipo, _) if tipo & 0x80 != 0 => {
                        let _ = control.read(&mut []);
                    }
                    _ => {
                        let _ = control.write(&[]);
                    }
                }
            }
            _ => {}
        }
    }
}
