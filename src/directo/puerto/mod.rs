//! El puerto de diagnóstico: una puerta para ver y manejar Óxido OS desde un PC, por el
//! cable USB, con la herramienta `adb` de siempre.
//!
//! Sin Android, un equipo corriendo Óxido OS se ve desde el PC igual que uno apagado. Con el
//! puerto abierto se le puede preguntar cómo está (`adb shell estado`), leer lo que anotó
//! (`adb shell registro`), ver su pantalla (`adb exec-out captura > foto.png`), tocarla
//! (`adb shell tocar 600 960`) o reiniciarlo en su recuperación (`adb reboot recovery`).
//!
//! No es un intérprete de Unix: las órdenes son las de `ordenes.rs` y nada más.
//!
//! Es una puerta, así que viene cerrada. La abre la persona en Ajustes, y puede pedir que cada
//! PC que se conecte tenga que ser aceptado en la pantalla del equipo. Cerrada, el equipo ni
//! siquiera se anuncia por el cable.
//!
//! Cómo está armado: un hilo aparte conversa con el PC (`adb.rs`, por alguno de los caminos de
//! `canal.rs`). Lo que puede contestar solo, lo contesta; lo que necesita la pantalla o el
//! sistema se lo pide al bucle principal por una cola y espera su respuesta.

pub mod adb;
pub mod canal;
pub mod ordenes;

use crate::plataforma::{registrar, PermisoUsb};
use adb::{Atencion, Canal, Respuesta, Sesion};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Por dónde se atiende el puerto.
#[derive(Clone, Debug)]
pub enum Via {
    /// El USB del equipo.
    Usb(canal::IdentidadUsb),
    /// Un puerto serie (`/dev/ttyS1` en el emulador).
    Serie(String),
}

/// Algo que el puerto le pide al sistema.
pub struct Pedido {
    /// La orden, tal como llegó (`tocar 600 960`), o `permiso` cuando un PC pide pasar.
    pub texto: String,
    /// Lo que el PC mandó con la orden (para `permiso`, su llave pública).
    pub entrada: Vec<u8>,
    /// En qué idioma se pidió: en ese se contesta.
    pub idioma: ordenes::Idioma,
    /// Dónde dejar la respuesta. `None` = nadie la espera.
    pub respuesta: Option<Sender<Respuesta>>,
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

/// Lo que comparten el hilo del puerto y el bucle del sistema.
#[derive(Default)]
struct Compartido {
    permiso: AtomicU8,
    /// El equipo está bloqueado con PIN: solo pasan las órdenes de `permitida_con_pin`.
    con_pin: AtomicBool,
    /// Llegó una orden desde la última vez que el sistema preguntó: alguien lo está usando.
    uso: AtomicBool,
    /// Un PC saludó y fue aceptado.
    saludado: AtomicBool,
    /// Por USB: si hay un cable con un PC al otro lado (lo va diciendo el kernel).
    cable: std::sync::Mutex<Option<Arc<AtomicBool>>>,
    /// El camino es el USB del equipo y su interfaz ya está preparada.
    por_usb: AtomicBool,
}

/// El puerto, visto desde el bucle del sistema.
pub struct Puerto {
    /// Lo que el puerto pide: se atiende entre un fotograma y otro.
    pub pedidos: Receiver<Pedido>,
    /// Se puede esperar sobre este descriptor: tiene algo cuando llega un pedido.
    pub aviso: i32,
    compartido: Arc<Compartido>,
}

impl Puerto {
    /// Echa a andar el hilo del puerto. No falla: si el camino no sirve, lo anota y reintenta.
    /// `con_pin`: el equipo parte bloqueado con PIN.
    pub fn abrir(via: Via, datos: PathBuf, permiso: PermisoUsb, con_pin: bool) -> Puerto {
        let (tx, pedidos) = channel();
        let aviso = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        let compartido = Arc::new(Compartido::default());
        compartido.permiso.store(a_numero(permiso), Ordering::Relaxed);
        compartido.con_pin.store(con_pin, Ordering::SeqCst);
        let hilo = Hilo { via, datos, tx, aviso, compartido: compartido.clone() };
        let lanzado = std::thread::Builder::new().name("puerto".into()).spawn(move || hilo.correr());
        if let Err(e) = lanzado {
            registrar(&format!("puerto de diagnóstico: no se pudo lanzar su hilo: {e}"));
        }
        Puerto { pedidos, aviso, compartido }
    }

    /// El permiso que eligió la persona. Al cerrar, el equipo deja de ofrecer el puerto de
    /// inmediato; al abrir, lo vuelve a ofrecer.
    pub fn fijar_permiso(&self, permiso: PermisoUsb) {
        let antes = self.compartido.permiso.swap(a_numero(permiso), Ordering::Relaxed);
        let (estaba, queda) = (antes != 0, permiso != PermisoUsb::Cerrado);
        if estaba != queda && self.compartido.por_usb.load(Ordering::Relaxed) {
            // El hilo del puerto puede estar esperando al PC: dejar de ofrecer la interfaz lo
            // saca de esa espera, y volver a ofrecerla lo deja seguir.
            let _ = crate::directo::usb::ofrecer(crate::directo::usb::Interfaz::Diagnostico, queda);
        }
    }

    /// Le dice al hilo del puerto si el equipo está bloqueado con PIN.
    pub fn fijar_bloqueo(&self, con_pin: bool) {
        self.compartido.con_pin.store(con_pin, Ordering::SeqCst);
    }

    /// ¿Llegó alguna orden desde la última vez que se preguntó? Preguntar el estado no cuenta:
    /// un programa que lo vigile no debe dejar la pantalla encendida para siempre.
    pub fn hubo_uso(&self) -> bool {
        self.compartido.uso.swap(false, Ordering::Relaxed)
    }

    /// ¿Hay un PC conectado y aceptado?
    pub fn conectado(&self) -> bool {
        let con_cable = self.compartido.cable.lock().ok().and_then(|c| c.as_ref().map(|e| e.load(Ordering::Relaxed))).unwrap_or(true);
        self.compartido.saludado.load(Ordering::Relaxed) && con_cable
    }

    /// Deja el aviso en cero (se llama después de despertar por él).
    pub fn vaciar_aviso(&self) {
        let mut cuenta = [0u8; 8];
        unsafe { libc::read(self.aviso, cuenta.as_mut_ptr() as *mut libc::c_void, 8) };
    }
}

struct Hilo {
    via: Via,
    datos: PathBuf,
    tx: Sender<Pedido>,
    aviso: i32,
    compartido: Arc<Compartido>,
}

impl Hilo {
    fn permiso(&self) -> PermisoUsb {
        de_numero(self.compartido.permiso.load(Ordering::Relaxed))
    }

    fn correr(self) {
        let mut ultimo_error = String::new();
        let mut abierto: Option<Box<dyn Canal>> = None;
        let mut primero = None;
        loop {
            if self.permiso() == PermisoUsb::Cerrado {
                // Puerta cerrada: se suelta el camino (por USB, el equipo deja de anunciarse).
                if abierto.take().is_some() {
                    registrar("puerto de diagnóstico: cerrado");
                }
                self.compartido.saludado.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            if abierto.is_none() {
                match self.abrir_canal() {
                    Ok(c) => {
                        abierto = Some(c);
                        ultimo_error.clear();
                    }
                    Err(e) => {
                        let texto = e.to_string();
                        if texto != ultimo_error {
                            registrar(&format!("puerto de diagnóstico: no se pudo abrir: {texto}"));
                            ultimo_error = texto;
                        }
                        std::thread::sleep(Duration::from_secs(3));
                        continue;
                    }
                }
            }
            let Some(canal) = abierto.as_mut() else { continue };
            let mut portero = Portero { hilo: &self };
            let mut sesion = Sesion::nueva(canal.as_mut(), &mut portero);
            if let Some(saludo) = primero.take() {
                sesion.empezar_con(saludo);
            }
            let fin = sesion.atender();
            self.compartido.saludado.store(false, Ordering::Relaxed);
            if self.permiso() == PermisoUsb::Cerrado {
                continue;
            }
            match (&self.via, fin.kind()) {
                // Por un puerto serie, un mensaje mal formado es haber caído a mitad de
                // camino (el PC se fue y volvió): se busca su próximo saludo.
                (Via::Serie(_), std::io::ErrorKind::InvalidData) => match canal::buscar_saludo(canal.as_mut()) {
                    Ok(saludo) => primero = Some(saludo),
                    Err(_) => abierto = None,
                },
                // Por USB, el cable se desenchufó o el PC reinició la conversación: se
                // sigue escuchando por las mismas tuberías.
                (Via::Usb(_), _) => std::thread::sleep(Duration::from_millis(300)),
                _ => {
                    abierto = None;
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    }

    fn abrir_canal(&self) -> std::io::Result<Box<dyn Canal>> {
        match &self.via {
            Via::Serie(ruta) => {
                let c = canal::CanalSerie::abrir(ruta)?;
                registrar(&format!("puerto de diagnóstico: abierto en {ruta} (permiso: {})", self.permiso().nombre()));
                Ok(Box::new(c))
            }
            Via::Usb(id) => {
                let c = canal::CanalUsb::abrir(id)?;
                self.compartido.por_usb.store(true, Ordering::Relaxed);
                if let Ok(mut cable) = self.compartido.cable.lock() {
                    *cable = Some(c.enchufado.clone());
                }
                registrar(&format!(
                    "puerto de diagnóstico: abierto por USB como «{}» (permiso: {})",
                    id.serie,
                    self.permiso().nombre()
                ));
                Ok(Box::new(c))
            }
        }
    }

    /// Le pide algo al sistema y espera su respuesta.
    fn al_sistema(&self, texto: &str, entrada: Vec<u8>, idioma: ordenes::Idioma, espera: Duration) -> Respuesta {
        let (tx, rx) = channel();
        if self.tx.send(Pedido { texto: texto.to_string(), entrada, idioma, respuesta: Some(tx) }).is_err() {
            return Respuesta::mal(idioma.t("el sistema ya no atiende", "the system is no longer answering"));
        }
        self.avisar();
        rx.recv_timeout(espera).unwrap_or_else(|_| Respuesta::mal(idioma.t("el sistema no contestó a tiempo", "the system did not answer in time")))
    }

    fn avisar(&self) {
        let uno = 1u64.to_ne_bytes();
        unsafe { libc::write(self.aviso, uno.as_ptr() as *const libc::c_void, 8) };
    }
}

/// Quien atiende al PC en nombre del sistema.
struct Portero<'a> {
    hilo: &'a Hilo,
}

impl Atencion for Portero<'_> {
    fn senas(&self) -> (String, String, String) {
        let equipo = crate::perfil::actual();
        let limpio = |t: &str| t.replace([';', '=', ' '], "_");
        ("oxido".to_string(), limpio(&equipo.modelo), limpio(&equipo.nombre_clave))
    }

    fn permitir(&mut self, llave: Option<&[u8]>) -> bool {
        let pasa = match self.hilo.permiso() {
            PermisoUsb::Cerrado => false,
            PermisoUsb::Siempre => true,
            // Se le pregunta a la persona, pero recién cuando el PC se identifica.
            PermisoUsb::Preguntar => match llave {
                None => false,
                Some(llave) => self.hilo.al_sistema("permiso", llave.to_vec(), ordenes::Idioma::Es, Duration::from_secs(60)).codigo == 0,
            },
        };
        if pasa {
            self.hilo.compartido.saludado.store(true, Ordering::Relaxed);
            registrar("puerto de diagnóstico: un PC se conectó");
        }
        pasa
    }

    fn lee_entrada(&self, orden: &str) -> bool {
        ordenes::lee_entrada(&ordenes::interpretar(orden).0)
    }

    fn ejecutar(&mut self, orden: &str, entrada: Vec<u8>) -> Respuesta {
        // La orden puede venir en español o en inglés: por dentro se trabaja en español y
        // se contesta en el idioma en que se pidió.
        let (orden, idioma) = ordenes::interpretar(orden);
        if self.hilo.compartido.con_pin.load(Ordering::SeqCst) && !ordenes::permitida_con_pin(&orden) {
            return ordenes::bloqueada_con_pin(idioma);
        }
        if ordenes::verbo(&orden) != "estado" {
            self.hilo.compartido.uso.store(true, Ordering::Relaxed);
        }
        if ordenes::es_del_sistema(&orden) {
            self.hilo.al_sistema(&orden, entrada, idioma, Duration::from_secs(10))
        } else {
            ordenes::sin_el_sistema(&orden, entrada, &self.hilo.datos, idioma)
        }
    }

    fn reiniciar(&mut self, destino: &str) -> Respuesta {
        // `adb reboot` es una orden de adb, en inglés.
        ordenes::sin_el_sistema(&format!("reiniciar {destino}"), Vec::new(), &self.hilo.datos, ordenes::Idioma::En)
    }

    fn despues(&mut self, que: &str) {
        // Reiniciar o apagar lo hace el bucle del sistema, que primero guarda todo.
        let _ = self.hilo.tx.send(Pedido { texto: que.to_string(), entrada: Vec::new(), idioma: ordenes::Idioma::Es, respuesta: None });
        self.hilo.avisar();
    }

    fn abrir_corriente(&mut self, nombre: &str) -> Option<Box<dyn adb::Corriente>> {
        // La segunda pantalla: el PC manda la imagen de una pantalla suya y recibe los toques.
        // Con el equipo bloqueado con PIN no se abre: mostraría algo sin que nadie haya entrado.
        // Antes de eso, el programa del computador puede quedarse esperando a que en la tablet
        // abran la app «Segunda pantalla»: por ese canal solo viaja el pedido.
        if nombre == crate::segunda::SERVICIO_DE_ESPERA {
            return Some(Box::new(DeEspera(crate::segunda::Espera::nueva())));
        }
        let (ancho, alto) = crate::segunda::medidas_del_servicio(nombre)?;
        if self.hilo.compartido.con_pin.load(Ordering::SeqCst) {
            return None;
        }
        self.hilo.compartido.uso.store(true, Ordering::Relaxed);
        let enlace = crate::segunda::Enlace::nuevo(ancho, alto);
        crate::segunda::ofrecer(enlace.clone());
        // El sistema la toma (despierta la pantalla, lanza el decodificador) o dice por qué no.
        let r = self.hilo.al_sistema("pantalla llega", Vec::new(), ordenes::Idioma::Es, Duration::from_secs(10));
        if r.codigo != 0 {
            crate::segunda::tomar_ofrecido();
            registrar(&format!("segunda pantalla: no se abrió: {}", String::from_utf8_lossy(&r.errores).trim()));
            return None;
        }
        Some(Box::new(DePantalla(crate::segunda::Receptor::nuevo(enlace))))
    }
}

/// El canal por el que un computador espera el pedido de la tablet.
struct DeEspera(crate::segunda::Espera);

impl adb::Corriente for DeEspera {
    fn recibir(&mut self, datos: &[u8]) -> bool {
        self.0.recibir(datos)
    }

    fn por_enviar(&mut self, _max: usize) -> Option<Vec<u8>> {
        self.0.por_enviar()
    }
}

/// El canal de la segunda pantalla, visto desde el protocolo del puerto.
struct DePantalla(crate::segunda::Receptor);

impl adb::Corriente for DePantalla {
    fn recibir(&mut self, datos: &[u8]) -> bool {
        self.0.recibir(datos)
    }

    fn por_enviar(&mut self, max: usize) -> Option<Vec<u8>> {
        self.0.por_enviar(max)
    }
}
