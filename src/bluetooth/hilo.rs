//! El hilo que habla con el chip: le entrega a la pila lo que llega, manda lo que ella deja
//! listo y lleva recados entre ella y la pantalla.
//!
//! **Abrir el chip.** Al abrir su dispositivo, el controlador del kernel de Samsung le carga el
//! firmware y lo pone a andar; al cerrarlo, lo apaga. El firmware lo lee él mismo, de rutas
//! fijas pensadas para Android (`/vendor/etc/wifi/…`), y exige que exista `/system`. Aquí no hay
//! ni lo uno ni lo otro, y la raíz es de solo lectura. Las rutas las resuelve para el programa
//! que abre: así que abre un hilo que vive un instante en una raíz propia (`chroot`), donde
//! `/vendor` es la partición del fabricante, montada solo para leer. No se escribe nada en ella.
//!
//! **Si algo sale muy mal.** Un controlador que falla puede reiniciar el equipo. Antes de abrir
//! el chip se deja una marca en el disco, y se borra cuando el chip contesta. Si al partir la
//! marca sigue ahí, la última vez no se llegó a eso: el Bluetooth no se enciende solo, y espera a
//! que la persona lo pida.

use super::hci::Separador;
use super::pila::Pila;
use super::{Boton, Encendido, Pedido, Tubo, Vista};
use crate::plataforma::registrar;
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Dónde está el chip.
#[derive(Clone, Debug, PartialEq)]
pub enum Donde {
    /// Un dispositivo del kernel que habla HCI sobre H4.
    Chip {
        dispositivo: String,
        /// La carpeta que el controlador debe ver como `/vendor`, y una que tiene que existir
        /// adentro antes de abrirlo (la partición puede tardar en montarse).
        vendor: Option<(PathBuf, String)>,
    },
    /// Un chip simulado, por un puerto serie (el emulador).
    Serie(String),
    /// Un chip simulado, por la red de esta misma máquina (las pruebas).
    Red(String),
}

impl Donde {
    /// De lo que se escribe a mano: `tcp:127.0.0.1:9000`, `/dev/ttyS2` o un dispositivo.
    pub fn desde(texto: &str) -> Donde {
        match texto.strip_prefix("tcp:") {
            Some(d) => Donde::Red(d.to_string()),
            None if texto.starts_with("/dev/tty") => Donde::Serie(texto.to_string()),
            None => Donde::Chip { dispositivo: texto.to_string(), vendor: None },
        }
    }
}

/// La raíz de mentira donde se abre el chip.
const RAIZ: &str = "/tmp/bluetooth-raiz";
const MARCA: &str = "bluetooth-probando";

fn error(que: &str, e: io::Error) -> String {
    format!("{que}: {e}")
}

/// Abre el dispositivo desde un hilo que ve `vendor` como `/vendor`.
fn abrir_encerrado(dispositivo: &str, vendor: &Path) -> Result<File, String> {
    let ruta = Path::new(dispositivo);
    let (Some(carpeta), Some(nombre)) = (ruta.parent(), ruta.file_name()) else { return Err(format!("«{dispositivo}» no es un dispositivo")) };
    let raiz = Path::new(RAIZ);
    for c in ["system", "vendor"] {
        std::fs::create_dir_all(raiz.join(c)).map_err(|e| error("preparar la carpeta del firmware", e))?;
    }
    let c = |p: &Path| CString::new(p.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string());
    let (origen, montaje, raiz_c, nombre) = (c(vendor)?, c(&raiz.join("vendor"))?, c(raiz)?, c(Path::new(nombre))?);
    // (Queda montada de una vez para otra: si ya lo está, no se monta encima.)
    if !raiz.join("vendor/etc").exists() && unsafe { libc::mount(origen.as_ptr(), montaje.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()) } != 0 {
        return Err(error("mostrarle el firmware al controlador", io::Error::last_os_error()));
    }
    let dev = File::open(carpeta).map_err(|e| error("abrir /dev", e))?;
    let abrir = move || -> io::Result<File> {
        unsafe {
            // La raíz se comparte entre todos los hilos: primero, una propia para este.
            if libc::unshare(libc::CLONE_FS) != 0 || libc::chroot(raiz_c.as_ptr()) != 0 || libc::chdir(c"/".as_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            let d = libc::openat(dev.as_raw_fd(), nombre.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC | libc::O_NONBLOCK);
            if d < 0 { Err(io::Error::last_os_error()) } else { Ok(File::from(OwnedFd::from_raw_fd(d))) }
        }
    };
    let hilo = std::thread::Builder::new().name("bluetooth-abrir".into()).spawn(abrir).map_err(|e| e.to_string())?;
    hilo.join().map_err(|_| "el hilo que abre el chip falló".to_string())?.map_err(|e| match e.raw_os_error() {
        Some(libc::ENOENT | libc::ENODEV | libc::ENXIO) => "el kernel no ofrece el chip de Bluetooth".to_string(),
        Some(libc::EBUSY) => "otro programa está usando el chip de Bluetooth".to_string(),
        _ => error("el chip no partió", e),
    })
}

fn abrir(donde: &Donde) -> Result<File, String> {
    match donde {
        Donde::Chip { dispositivo, vendor: Some((vendor, dentro)) } => {
            let hasta = Instant::now() + Duration::from_secs(10);
            while !vendor.join(dentro).exists() {
                if Instant::now() > hasta {
                    return Err("no se encontró el firmware del chip en este equipo".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            abrir_encerrado(dispositivo, vendor)
        }
        Donde::Chip { dispositivo, vendor: None } => {
            use std::os::unix::fs::OpenOptionsExt;
            OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(dispositivo).map_err(|e| error("abrir el chip", e))
        }
        Donde::Serie(ruta) => crate::directo::puerto::canal::abrir_serie(ruta).map_err(|e| error("abrir el puerto serie", e)),
        Donde::Red(d) => {
            let c = std::net::TcpStream::connect(d.as_str()).map_err(|e| error("conectar con el chip simulado", e))?;
            let _ = c.set_nodelay(true);
            Ok(File::from(OwnedFd::from(c)))
        }
    }
}

/// Le manda un paquete al chip, entero. Si dice que ahora no puede recibir, se espera un rato: puede
/// estar partiendo todavía, o tener su cola llena.
pub(crate) fn mandar(chip: &mut impl Write, paquete: &[u8], paciencia: Duration) -> io::Result<()> {
    let hasta = Instant::now() + paciencia;
    let mut falta = paquete;
    while !falta.is_empty() {
        match chip.write(falta) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => falta = &falta[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < hasta => std::thread::sleep(Duration::from_millis(2)),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

// ---------- Los recados entre el hilo y el sistema ----------

/// Un timbre: un hilo lo toca y el otro, que espera sobre él, despierta.
struct Timbre(OwnedFd);

impl Timbre {
    fn nuevo() -> io::Result<Timbre> {
        let d = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if d < 0 { Err(io::Error::last_os_error()) } else { Ok(Timbre(unsafe { OwnedFd::from_raw_fd(d) })) }
    }
    fn tocar(&self) {
        let uno = 1u64;
        unsafe { libc::write(self.0.as_raw_fd(), &uno as *const u64 as *const libc::c_void, 8) };
    }
    fn callar(&self) {
        let mut n = 0u64;
        unsafe { libc::read(self.0.as_raw_fd(), &mut n as *mut u64 as *mut libc::c_void, 8) };
    }
}

#[derive(Default)]
struct Recados {
    pedidos: Vec<Pedido>,
    vista: Vista,
    botones: Vec<Boton>,
    termino: bool,
}

struct Mesa {
    recados: Mutex<Recados>,
    /// Hay pedidos para el hilo.
    al_hilo: Timbre,
    /// Hay novedades para el sistema.
    al_sistema: Timbre,
}

impl Mesa {
    fn mirar(&self) -> std::sync::MutexGuard<'_, Recados> {
        self.recados.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn mostrar(&self, vista: Vista, botones: &mut Vec<Boton>) {
        let mut r = self.mirar();
        if r.vista != vista || !botones.is_empty() {
            r.vista = vista;
            r.botones.append(botones);
            drop(r);
            self.al_sistema.tocar();
        }
    }
}

/// Quien enciende y apaga el Bluetooth según lo que quiera la persona. Vive en el bucle del sistema.
pub struct Encargado {
    donde: Donde,
    datos: PathBuf,
    tubo: Arc<Tubo>,
    en_marcha: Option<Arc<Mesa>>,
    /// Lo último que se le contó sobre si hay música sonando.
    sonando: bool,
    /// Se apagó por una falla: no se vuelve a intentar hasta que la persona lo pida.
    fallo: Option<String>,
    /// Lo que la persona quería la última vez que se miró. `None` = recién partió el sistema.
    queria: Option<bool>,
}

impl Encargado {
    pub fn nuevo(donde: Donde, datos: PathBuf, tubo: Arc<Tubo>) -> Encargado {
        Encargado { donde, datos, tubo, en_marcha: None, sonando: false, fallo: None, queria: None }
    }

    /// Un descriptor sobre el que esperar: tiene algo cuando hay una novedad.
    pub fn aviso(&self) -> Option<i32> {
        self.en_marcha.as_ref().map(|m| m.al_sistema.0.as_raw_fd())
    }

    /// Una vuelta: enciende o apaga según `quiere`, lleva los pedidos y si hay música sonando, y
    /// trae cómo está todo y los botones que se hayan apretado.
    pub fn atender(&mut self, quiere: bool, sonando: bool, mut pedidos: Vec<Pedido>) -> (Vista, Vec<Boton>) {
        let antes = self.queria.replace(quiere);
        if !quiere {
            self.fallo = None;
        } else if antes.is_none() && self.datos.join(MARCA).exists() {
            registrar("bluetooth: la última vez el equipo no llegó a encenderlo; no se enciende solo");
            self.fallo = Some("la última vez el equipo se apagó o se reinició al encenderlo".into());
        }
        if pedidos.contains(&Pedido::Encender) {
            self.fallo = None;
        }
        if quiere && self.en_marcha.is_none() && self.fallo.is_none() {
            match self.partir() {
                Ok(m) => (self.en_marcha, self.sonando) = (Some(m), false),
                Err(e) => self.fallo = Some(e),
            }
        }
        let Some(m) = &self.en_marcha else {
            return (Vista { encendido: self.fallo.clone().map(Encendido::Falla).unwrap_or_default(), ..Default::default() }, Vec::new());
        };
        if self.sonando != sonando {
            self.sonando = sonando;
            pedidos.push(Pedido::Sonando(sonando));
        }
        m.al_sistema.callar();
        let mut r = m.mirar();
        if !quiere {
            r.pedidos = vec![Pedido::Apagar];
        } else {
            r.pedidos.extend(pedidos);
        }
        let hay = !r.pedidos.is_empty();
        let (vista, botones, termino) = (r.vista.clone(), std::mem::take(&mut r.botones), r.termino);
        drop(r);
        if hay {
            m.al_hilo.tocar();
        }
        if termino {
            if let Encendido::Falla(e) = &vista.encendido {
                self.fallo = Some(e.clone());
            }
            self.en_marcha = None;
        }
        (vista, botones)
    }

    /// Antes de apagar el equipo: que los aparatos se enteren. Espera un momento como mucho.
    pub fn cerrar(&mut self) {
        let hasta = Instant::now() + Duration::from_millis(1500);
        while self.en_marcha.is_some() && Instant::now() < hasta {
            self.atender(false, false, Vec::new());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn partir(&self) -> Result<Arc<Mesa>, String> {
        let mesa = Arc::new(Mesa { recados: Mutex::default(), al_hilo: Timbre::nuevo().map_err(|e| e.to_string())?, al_sistema: Timbre::nuevo().map_err(|e| e.to_string())? });
        mesa.mirar().vista.encendido = Encendido::Encendiendo;
        let (m, donde, datos, tubo) = (mesa.clone(), self.donde.clone(), self.datos.clone(), self.tubo.clone());
        std::thread::Builder::new()
            .name("bluetooth".into())
            .spawn(move || {
                let fin = correr(&m, &donde, &datos, &tubo);
                tubo.fijar(None);
                if let Err(e) = &fin {
                    registrar(&format!("bluetooth: {e}"));
                } else {
                    registrar("bluetooth: apagado");
                }
                let mut r = m.mirar();
                r.vista = Vista { encendido: fin.err().map(Encendido::Falla).unwrap_or_default(), ..Default::default() };
                r.termino = true;
                drop(r);
                m.al_sistema.tocar();
            })
            .map_err(|e| e.to_string())?;
        Ok(mesa)
    }
}

// ---------- El hilo ----------

fn correr(mesa: &Mesa, donde: &Donde, datos: &Path, tubo: &Arc<Tubo>) -> Result<(), String> {
    // La música no puede atrasarse porque la pantalla esté ocupada: este hilo pasa adelante.
    unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, -10) };
    let marca = datos.join(MARCA);
    let desmarcar = || {
        let _ = std::fs::remove_file(&marca);
    };
    if let Ok(mut f) = File::create(&marca) {
        let _ = f.write_all(b"encendiendo el chip\n");
        let _ = f.sync_all();
    }
    let inicio = Instant::now();
    let mut chip = abrir(donde).inspect_err(|_| desmarcar())?;
    registrar(&format!("bluetooth: chip abierto en {:.1} s", inicio.elapsed().as_secs_f64()));
    let ahora = || inicio.elapsed().as_secs_f64();
    let mut pila = Pila::nueva(super::leer_guardados(datos), tubo.clone(), ahora());
    let mut separador = Separador::default();
    let mut botones = Vec::new();
    let mut por_confirmar = true;
    let mut apagar_a: Option<f64> = None;
    let mut trozo = vec![0u8; 4096];
    loop {
        for p in pila.tomar() {
            mandar(&mut chip, &p, Duration::from_secs(3)).map_err(|e| error("el chip dejó de recibir", e)).inspect_err(|_| desmarcar())?;
        }
        for linea in pila.anotar.drain(..) {
            registrar(&format!("bluetooth: {linea}"));
        }
        if std::mem::take(&mut pila.guardar) {
            if let Err(e) = super::escribir_guardados(datos, &pila.guardados) {
                registrar(&format!("bluetooth: no se pudo guardar la lista de emparejados: {e}"));
            }
        }
        if let Some(e) = pila.falla() {
            desmarcar();
            return Err(e.to_string());
        }
        let vista = pila.vista();
        if por_confirmar && vista.encendido == Encendido::Listo {
            por_confirmar = false;
            desmarcar();
        }
        let sueltos = vista.aparatos.iter().all(|a| a.enlace == super::Enlace::Suelto);
        if let Some(t) = apagar_a {
            if sueltos && pila.quieta() || ahora() > t {
                desmarcar();
                return Ok(());
            }
        }
        botones.append(&mut pila.botones);
        mesa.mostrar(vista, &mut botones);

        let espera = if apagar_a.is_some() { 20 } else { (pila.paciencia(ahora()) * 1000.0).ceil() as i32 };
        let mut esperas = [libc::pollfd { fd: chip.as_raw_fd(), events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: mesa.al_hilo.0.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        unsafe { libc::poll(esperas.as_mut_ptr(), 2, espera) };
        if esperas[0].revents != 0 {
            match chip.read(&mut trozo) {
                Ok(0) => {
                    desmarcar();
                    return Err("el chip se desconectó".into());
                }
                Ok(n) => {
                    separador.agregar(&trozo[..n]);
                    while let Some(p) = separador.siguiente().inspect_err(|_| desmarcar())? {
                        pila.recibir(&p, ahora());
                    }
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                Err(e) => {
                    desmarcar();
                    return Err(error("el chip dejó de contestar", e));
                }
            }
        }
        if esperas[1].revents != 0 {
            mesa.al_hilo.callar();
            let pedidos = std::mem::take(&mut mesa.mirar().pedidos);
            for p in pedidos {
                if p == Pedido::Apagar && apagar_a.is_none() {
                    apagar_a = Some(ahora() + 1.0);
                    pila.soltar_todo(ahora());
                }
                pila.pedir(p, ahora());
            }
        }
        pila.pulso(ahora());
    }
}
