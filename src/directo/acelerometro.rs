//! El sensor de movimiento del equipo, leído directo del kernel, sin Android.
//!
//! El kernel lo ofrece como un dispositivo de entrada más (`/dev/input/event*`), pero apagado:
//! hay que encenderlo escribiendo un 1 en su archivo `enable` y decirle cada cuánto entregar
//! una lectura en `poll_delay` (en nanosegundos). Así lo hacen los kernel de Samsung; en la
//! SM-T510 el chip es un LIS2DS de STMicroelectronics. Un kernel que lo entregue siempre
//! encendido (sin esos archivos) también sirve: se lee y nada más.
//!
//! Un hilo aparte lee las lecturas y decide qué borde quedó arriba (`crate::movimiento`). Al
//! bucle del sistema solo lo despierta cuando esa decisión cambia: unas pocas veces por hora,
//! no diez por segundo. Con la pantalla apagada o el giro automático desactivado, el sensor
//! se apaga.

use crate::movimiento::{Armador, Ejes, Lado, Lectura, Orientador};
use crate::plataforma::registrar;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Cada cuánto se le pide una lectura al sensor, en nanosegundos (diez por segundo).
const CADA_NS: u64 = 100_000_000;
/// Cuántas lecturas se guardan para el diagnóstico.
const RECIENTES: usize = 64;

/// Lo que el sensor va sabiendo, para quien pregunte (el bucle del sistema y el diagnóstico).
#[derive(Clone, Debug, Default)]
pub struct Estado {
    /// El nombre con que el kernel lo presenta; vacío si todavía no aparece.
    pub nombre: String,
    /// Su archivo de avisos (`/dev/input/event2`).
    pub ruta: String,
    /// El kernel deja encenderlo y apagarlo (tiene el archivo `enable`).
    pub con_interruptor: bool,
    pub encendido: bool,
    /// Cuántas lecturas han llegado desde que partió el sistema.
    pub lecturas: u64,
    /// Las últimas, tal como las entrega el sensor, con el segundo en que llegaron.
    pub recientes: VecDeque<(f64, [i32; 3])>,
    pub lectura: Option<Lectura>,
    pub lado: Option<Lado>,
    /// Lo que salió mal, si algo salió mal.
    pub falla: Option<String>,
}

#[derive(Default)]
struct Querido {
    /// El sistema lo quiere encendido (giro automático activado y pantalla despierta).
    giro: bool,
    /// El diagnóstico lo pidió encendido hasta este momento.
    diagnostico: Option<Instant>,
}

#[derive(Default)]
struct Compartido {
    querido: Mutex<Querido>,
    cambio_de_querido: Condvar,
    estado: Mutex<Estado>,
    /// La decisión cambió y el bucle del sistema todavía no la recoge.
    novedad: AtomicBool,
}

static COMPARTIDO: OnceLock<Arc<Compartido>> = OnceLock::new();

/// El sensor, visto desde el bucle del sistema.
pub struct Sensor {
    /// Se puede esperar sobre este descriptor: tiene algo cuando cambia el lado decidido.
    pub aviso: i32,
    compartido: Arc<Compartido>,
}

impl Sensor {
    /// Echa a andar el hilo del sensor. `entrada` es el nombre con que el kernel lo presenta.
    /// No falla: si el sensor no está, lo anota y el giro queda a mano.
    pub fn abrir(entrada: &str, ejes: Ejes, por_g: f32) -> Sensor {
        let compartido = COMPARTIDO.get_or_init(Default::default).clone();
        let aviso = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        let hilo = Hilo { entrada: entrada.to_string(), orientador: Orientador::nuevo(ejes, por_g), aviso, compartido: compartido.clone(), inicio: Instant::now() };
        if let Err(e) = std::thread::Builder::new().name("movimiento".into()).spawn(move || hilo.correr()) {
            registrar(&format!("sensor de movimiento: no se pudo lanzar su hilo: {e}"));
        }
        Sensor { aviso, compartido }
    }

    /// Le dice al sensor si hace falta (giro automático activado y pantalla despierta).
    pub fn querer(&self, si: bool) {
        if let Ok(mut q) = self.compartido.querido.lock() {
            if q.giro != si {
                q.giro = si;
                self.compartido.cambio_de_querido.notify_all();
            }
        }
    }

    /// Deja el aviso en cero (se llama después de despertar por él).
    pub fn vaciar_aviso(&self) {
        let mut cuenta = [0u8; 8];
        unsafe { libc::read(self.aviso, cuenta.as_mut_ptr() as *mut libc::c_void, 8) };
    }

    /// El lado que quedó arriba, si la decisión cambió desde la última vez que se preguntó.
    pub fn cambio(&self) -> Option<Lado> {
        if !self.compartido.novedad.swap(false, Ordering::SeqCst) {
            return None;
        }
        self.compartido.estado.lock().ok()?.lado
    }
}

/// Lo que sabe el sensor ahora. `None` si este equipo no tiene uno anotado en su perfil.
pub fn estado() -> Option<Estado> {
    Some(COMPARTIDO.get()?.estado.lock().ok()?.clone())
}

/// Para el diagnóstico: deja el sensor encendido durante `segundos`, aunque el giro automático
/// esté desactivado, y espera ese tiempo. Devuelve el estado al terminar.
pub fn observar(segundos: f64) -> Option<Estado> {
    let compartido = COMPARTIDO.get()?;
    let espera = Duration::from_secs_f64(segundos.clamp(0.0, 4.0));
    if let Ok(mut q) = compartido.querido.lock() {
        // Un poco más que la espera, para que la última lectura alcance a llegar.
        q.diagnostico = Some(Instant::now() + espera + Duration::from_millis(300));
        compartido.cambio_de_querido.notify_all();
    }
    std::thread::sleep(espera);
    estado()
}

struct Hilo {
    entrada: String,
    orientador: Orientador,
    aviso: i32,
    compartido: Arc<Compartido>,
    inicio: Instant,
}

/// El sensor del kernel, ya encontrado.
struct Abierto {
    archivo: File,
    /// Su archivo de avisos (`/dev/input/event2`).
    ruta: PathBuf,
    /// La carpeta del kernel con sus archivos `enable` y `poll_delay`.
    carpeta: PathBuf,
    con_interruptor: bool,
    encendido: bool,
    armador: Armador,
    resto: Vec<u8>,
}

/// Busca entre los dispositivos de entrada el que se llama así. Devuelve su archivo de avisos
/// y su carpeta en `/sys`.
fn buscar(nombre: &str) -> Option<(PathBuf, PathBuf)> {
    let mut hallados: Vec<(PathBuf, PathBuf)> = std::fs::read_dir("/sys/class/input")
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .filter(|e| std::fs::read_to_string(e.path().join("device/name")).is_ok_and(|n| n.trim() == nombre))
        .map(|e| (Path::new("/dev/input").join(e.file_name()), e.path().join("device")))
        .collect();
    hallados.sort();
    hallados.into_iter().next()
}

impl Abierto {
    fn abrir(nombre: &str) -> Result<Abierto, String> {
        let (ruta, carpeta) = buscar(nombre).ok_or_else(|| format!("el kernel no ofrece ningún dispositivo de entrada llamado «{nombre}»"))?;
        let archivo = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(&ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
        let con_interruptor = carpeta.join("enable").exists();
        Ok(Abierto { archivo, ruta, carpeta, con_interruptor, encendido: !con_interruptor, armador: Armador::default(), resto: Vec::new() })
    }

    fn encender(&mut self, si: bool) -> Result<(), String> {
        if !self.con_interruptor || self.encendido == si {
            return Ok(());
        }
        if si {
            // El ritmo primero: el controlador lo toma al encender. Si no lo acepta, queda el suyo.
            let _ = std::fs::write(self.carpeta.join("poll_delay"), CADA_NS.to_string());
        }
        std::fs::write(self.carpeta.join("enable"), if si { "1" } else { "0" }).map_err(|e| format!("{}: {e}", self.carpeta.join("enable").display()))?;
        self.encendido = si;
        Ok(())
    }

    /// Espera hasta `ms` por lecturas y devuelve las que llegaron.
    fn leer(&mut self, ms: i32) -> Vec<[i32; 3]> {
        let mut fd = libc::pollfd { fd: self.archivo.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        unsafe { libc::poll(&mut fd, 1, ms) };
        let mut buf = [0u8; 2048];
        loop {
            match self.archivo.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => self.resto.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let tam = std::mem::size_of::<libc::input_event>();
        let completos = self.resto.len() / tam * tam;
        let datos: Vec<u8> = self.resto.drain(..completos).collect();
        let mut lecturas = Vec::new();
        for trozo in datos.chunks_exact(tam) {
            let ev: libc::input_event = unsafe { std::ptr::read_unaligned(trozo.as_ptr() as *const _) };
            if let Some(l) = self.armador.aviso(ev.type_, ev.code, ev.value) {
                lecturas.push(l);
            }
        }
        lecturas
    }
}

impl Hilo {
    fn anotar(&self, cambio: impl FnOnce(&mut Estado)) {
        if let Ok(mut e) = self.compartido.estado.lock() {
            cambio(&mut e);
        }
    }

    /// ¿Hace falta el sensor ahora? Sin que haga falta, espera (sin gastar nada) a que la haga.
    fn esperar_a_que_haga_falta(&self, encendido: bool) -> bool {
        let Ok(mut q) = self.compartido.querido.lock() else { return false };
        loop {
            if q.diagnostico.is_some_and(|hasta| Instant::now() >= hasta) {
                q.diagnostico = None;
            }
            let hace_falta = q.giro || q.diagnostico.is_some();
            // Encendido se vuelve altiro (hay lecturas que leer, o hay que apagarlo).
            if hace_falta || encendido {
                return hace_falta;
            }
            q = match self.compartido.cambio_de_querido.wait(q) {
                Ok(q) => q,
                Err(_) => return false,
            };
        }
    }

    fn correr(mut self) {
        // Al arrancar como primer programa, el sensor puede aparecer después que nosotros.
        let mut sensor = None;
        for intento in 0..15 {
            match Abierto::abrir(&self.entrada) {
                Ok(s) => {
                    sensor = Some(s);
                    break;
                }
                Err(e) if intento == 14 => {
                    registrar(&format!("sensor de movimiento: {e}: el giro queda a mano"));
                    self.anotar(|estado| estado.falla = Some(e));
                }
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
        }
        let Some(mut sensor) = sensor else { return };
        registrar(&format!(
            "sensor de movimiento: {} en {}{}",
            self.entrada,
            sensor.ruta.display(),
            if sensor.con_interruptor { "" } else { " (el kernel lo entrega siempre encendido)" }
        ));
        let (nombre, ruta, con_interruptor) = (self.entrada.clone(), sensor.ruta.display().to_string(), sensor.con_interruptor);
        self.anotar(|e| {
            e.nombre = nombre;
            e.ruta = ruta;
            e.con_interruptor = con_interruptor;
        });
        // Si algo lo dejó encendido (otro sistema antes que este), se parte de lo que diga el kernel.
        if sensor.con_interruptor {
            sensor.encendido = std::fs::read_to_string(sensor.carpeta.join("enable")).is_ok_and(|t| t.trim() == "1");
        }
        loop {
            let hace_falta = self.esperar_a_que_haga_falta(sensor.encendido && sensor.con_interruptor);
            if hace_falta != sensor.encendido && sensor.con_interruptor {
                if let Err(e) = sensor.encender(hace_falta) {
                    registrar(&format!("sensor de movimiento: no se pudo {}: {e}", if hace_falta { "encender" } else { "apagar" }));
                    self.anotar(|estado| estado.falla = Some(e));
                    return;
                }
                // Mientras estuvo apagado el equipo pudo girarse: se decide de nuevo.
                self.orientador.reiniciar();
                sensor.armador = Armador::default();
                let _ = sensor.leer(0);
                self.anotar(|e| {
                    e.encendido = hace_falta;
                    e.lectura = None;
                    e.lado = None;
                });
                if !hace_falta {
                    continue;
                }
            }
            if !hace_falta {
                // Un sensor sin interruptor sigue mandando: se bota lo que llegue, sin decidir nada.
                let _ = sensor.leer(1000);
                continue;
            }
            let lecturas = sensor.leer(250);
            if lecturas.is_empty() {
                continue;
            }
            let t = self.inicio.elapsed().as_secs_f64();
            let antes = self.orientador.lado();
            for l in &lecturas {
                self.orientador.muestra(*l, t);
            }
            let (lado, lectura) = (self.orientador.lado(), self.orientador.lectura());
            self.anotar(|e| {
                e.encendido = true;
                e.lecturas += lecturas.len() as u64;
                for l in &lecturas {
                    if e.recientes.len() == RECIENTES {
                        e.recientes.pop_front();
                    }
                    e.recientes.push_back((t, *l));
                }
                e.lectura = lectura;
                e.lado = lado;
            });
            if lado != antes && lado.is_some() {
                self.compartido.novedad.store(true, Ordering::SeqCst);
                let uno = 1u64.to_ne_bytes();
                unsafe { libc::write(self.aviso, uno.as_ptr() as *const libc::c_void, 8) };
            }
        }
    }
}
