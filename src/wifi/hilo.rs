//! El hilo del Wi-Fi: enciende la interfaz, busca redes, se conecta a la que la persona elija (o
//! a una guardada que esté al alcance), acuerda las claves, pide dirección y, si la conexión se
//! cae, vuelve a intentarlo.
//!
//! **Encender.** Al encender la interfaz, el controlador de Samsung le carga al chip su firmware
//! y sus ajustes desde rutas fijas pensadas para Android (ver `interfaz::encender`).
//!
//! **Si algo sale muy mal.** Un controlador que falla puede reiniciar el equipo. Antes de
//! encender se deja una marca en el disco, y se borra cuando la interfaz quedó arriba. Si al
//! partir la marca sigue ahí, la última vez no se llegó a eso: el Wi-Fi no se enciende solo, y
//! espera a que la persona lo pida.

use super::dhcp::{self, Concesion};
use super::nl80211::{self as nl, Aviso, Red, Seguridad};
use super::paquetes::Paquetes;
use super::radio::Radio;
use super::wpa::{self, Acuerdo, Clave, Falla};
use super::{interfaz, Conexion, Encendido, Enlace, Etapa, Guardada, Pedido, RedVista, Vista};
use crate::plataforma::registrar;
use std::collections::{HashMap, HashSet};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MARCA: &str = "wifi-probando";
const A_TODOS: [u8; 6] = [0xff; 6];
const ETH_P_IP: u16 = 0x0800;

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
    fn mostrar(&self, vista: Vista) {
        let mut r = self.mirar();
        if r.vista != vista {
            r.vista = vista;
            drop(r);
            self.al_sistema.tocar();
        }
    }
}

/// Dónde está el Wi-Fi del equipo y qué pide su controlador.
#[derive(Clone, Debug, Default)]
pub struct Donde {
    /// La interfaz de red (`wlan0`).
    pub interfaz: String,
    /// Dónde está montada la partición del fabricante, si el controlador la necesita, y una
    /// carpeta que tiene que existir adentro antes de encender (la partición puede tardar en montarse).
    pub vendor: Option<(PathBuf, String)>,
    /// El archivo del kernel donde el controlador recibe la dirección física que debe usar, si
    /// tiene uno. Sin él, se le cambia a la interfaz con la orden corriente.
    pub direccion_en: Option<PathBuf>,
}

/// Quien enciende y apaga el Wi-Fi según lo que quiera la persona. Vive en el bucle del sistema.
pub struct Encargado {
    donde: Donde,
    datos: PathBuf,
    en_marcha: Option<Arc<Mesa>>,
    /// Se apagó por una falla: no se vuelve a intentar hasta que la persona lo pida.
    fallo: Option<String>,
    /// Lo que la persona quería la última vez que se miró. `None` = recién partió el sistema.
    queria: Option<bool>,
}

impl Encargado {
    pub fn nuevo(donde: Donde, datos: PathBuf) -> Encargado {
        Encargado { donde, datos, en_marcha: None, fallo: None, queria: None }
    }

    /// Un descriptor sobre el que esperar: tiene algo cuando hay una novedad.
    pub fn aviso(&self) -> Option<i32> {
        self.en_marcha.as_ref().map(|m| m.al_sistema.0.as_raw_fd())
    }

    fn partir(&self) -> Result<Arc<Mesa>, String> {
        let timbres = Timbre::nuevo().and_then(|a| Ok((a, Timbre::nuevo()?))).map_err(|e| format!("preparar el hilo del Wi-Fi: {e}"))?;
        let mesa = Arc::new(Mesa { recados: Mutex::new(Recados { vista: Vista { encendido: Encendido::Encendiendo, ..Default::default() }, ..Default::default() }), al_hilo: timbres.0, al_sistema: timbres.1 });
        let (m, donde, datos) = (mesa.clone(), self.donde.clone(), self.datos.clone());
        std::thread::Builder::new().name("wifi".into()).spawn(move || correr(m, donde, datos)).map_err(|e| format!("lanzar el hilo del Wi-Fi: {e}"))?;
        Ok(mesa)
    }

    /// Una vuelta: enciende o apaga según `quiere`, lleva los pedidos y trae cómo está todo.
    pub fn atender(&mut self, quiere: bool, pedidos: Vec<Pedido>) -> Vista {
        let antes = self.queria.replace(quiere);
        if !quiere {
            self.fallo = None;
        } else if antes.is_none() && self.datos.join(MARCA).exists() {
            registrar("wifi: la última vez el equipo no llegó a encenderlo; no se enciende solo");
            self.fallo = Some("la última vez el equipo se apagó o se reinició al encenderlo".into());
        }
        if pedidos.contains(&Pedido::Encender) {
            self.fallo = None;
        }
        if quiere && self.en_marcha.is_none() && self.fallo.is_none() {
            match self.partir() {
                Ok(m) => self.en_marcha = Some(m),
                Err(e) => self.fallo = Some(e),
            }
        }
        let Some(m) = &self.en_marcha else {
            return Vista { encendido: self.fallo.clone().map(Encendido::Falla).unwrap_or_default(), ..Default::default() };
        };
        m.al_sistema.callar();
        let mut r = m.mirar();
        if !quiere {
            r.pedidos = vec![Pedido::Apagar];
        } else {
            r.pedidos.extend(pedidos.into_iter().filter(|p| *p != Pedido::Encender));
        }
        let hay = !r.pedidos.is_empty();
        let (vista, termino) = (r.vista.clone(), r.termino);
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
        vista
    }

    /// Apaga la interfaz antes de reiniciar o apagar el equipo (espera un momento a que el hilo termine).
    pub fn cerrar(&mut self) {
        if let Some(m) = self.en_marcha.take() {
            m.mirar().pedidos = vec![Pedido::Apagar];
            m.al_hilo.tocar();
            let hasta = Instant::now() + Duration::from_millis(1500);
            while !m.mirar().termino && Instant::now() < hasta {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

// ---------- El hilo ----------

/// El pedido de dirección en curso.
struct Dhcp {
    enchufe: Paquetes,
    sesion: u32,
    oferta: Option<Concesion>,
    proximo: Instant,
    envios: u32,
}

/// La conexión con una red: en camino, o ya hecha.
struct Intento {
    red: Red,
    nombre: String,
    maestra: Option<[u8; 32]>,
    /// Los datos de entrada no están guardados todavía: se guardan si resulta.
    nueva: bool,
    /// `None`: conectada.
    etapa: Option<Etapa>,
    desde: Instant,
    acuerdo: Option<Acuerdo>,
    /// Mensajes de acuerdo de claves que llegaron antes de saber que la red dejó entrar.
    en_espera: Vec<([u8; 6], Vec<u8>)>,
    /// El elemento RSN con que el chip dice haberse presentado a la red, si lo dijo.
    presentacion: Option<Vec<u8>>,
    dhcp: Option<Dhcp>,
    concesion: Option<Concesion>,
    renovar: Option<Instant>,
    vence: Option<Instant>,
    senal: Option<i32>,
    velocidad: Option<f32>,
    medida: Instant,
}

struct Hilo {
    mesa: Arc<Mesa>,
    interfaz: String,
    datos: PathBuf,
    radio: Radio,
    eapol: Paquetes,
    fisica: [u8; 6],
    guardadas: Vec<Guardada>,
    /// Los puntos de acceso de la última búsqueda.
    redes: Vec<Red>,
    buscando: Option<Instant>,
    proxima_busqueda: Instant,
    pausa_entre_busquedas: Duration,
    intento: Option<Intento>,
    /// Por qué no se pudo con cada red, la última vez.
    avisos: HashMap<String, String>,
    /// Redes a las que no se entra sola por ahora: la persona se desconectó, o falló.
    en_pausa: HashSet<String>,
    /// Desconexiones pedidas por este lado cuyo aviso todavía no llega.
    cortes_propios: u32,
    /// La hora por la red: cuándo toca preguntarla y qué resultó.
    hora: super::hora::Seguimiento,
}

fn al_azar<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    if getrandom::fill(&mut b).is_err() {
        // Sin fuente de azar del sistema (no debería pasar): el reloj, que es mejor que ceros.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        for (i, x) in b.iter_mut().enumerate() {
            *x = (t >> (8 * (i % 16))) as u8 ^ (i as u8).wrapping_mul(151);
        }
    }
    b
}

fn correr(mesa: Arc<Mesa>, donde: Donde, datos: PathBuf) {
    let Donde { interfaz: nombre, vendor, direccion_en } = donde;
    let terminar = |mesa: &Mesa, encendido: Encendido| {
        let mut r = mesa.mirar();
        r.vista = Vista { encendido, ..Default::default() };
        r.termino = true;
        drop(r);
        mesa.al_sistema.tocar();
    };
    // Recién arrancado el equipo, la partición del fabricante puede no estar montada todavía.
    if let Some((carpeta, dentro)) = &vendor {
        let hasta = Instant::now() + Duration::from_secs(10);
        while !carpeta.join(dentro).exists() {
            if Instant::now() > hasta {
                registrar("wifi: no se encontró el firmware del chip en este equipo");
                return terminar(&mesa, Encendido::Falla("no se encontró el firmware del chip en este equipo".into()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let vendor = vendor.map(|(carpeta, _)| carpeta);
    let marca = datos.join(MARCA);
    let _ = std::fs::write(&marca, "");
    let inicio = Instant::now();
    let abierto = (|| -> io::Result<(Radio, Paquetes, [u8; 6])> {
        // Antes que nada: que el kernel conteste lo menos posible en la red, y sin IPv6; y que
        // descarte lo que llegue sin que el equipo lo haya pedido.
        interfaz::endurecer(&nombre);
        match super::cortafuegos::poner() {
            Ok(_) => registrar("wifi: cortafuegos puesto: se descarta lo que llegue sin haberlo pedido"),
            Err(e) => registrar(&format!("wifi: el kernel no aceptó el cortafuegos ({e}): queda sin él")),
        }
        // Antes de encender: la dirección física propia en vez de la de fábrica. Si el
        // controlador no deja cambiarla, se sigue con la que tenga.
        if !interfaz::encendida(&nombre).unwrap_or(false) {
            let propia = super::direccion_privada(&datos, al_azar());
            let puesta = match &direccion_en {
                // El controlador la lee de su archivo al encender.
                Some(archivo) => std::fs::write(archivo, propia.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")),
                None => interfaz::poner_direccion_fisica(&nombre, &propia),
            };
            if let Err(e) = puesta {
                registrar(&format!("wifi: no se pudo poner la dirección física propia ({e}); queda la del controlador"));
            }
        }
        interfaz::encender(&nombre, true, vendor.as_deref())?;
        let radio = Radio::abrir(&nombre)?;
        let eapol = Paquetes::abrir(radio.indice, wpa::ETH_P_PAE)?;
        let fisica = interfaz::direccion_fisica(&nombre)?;
        Ok((radio, eapol, fisica))
    })();
    let _ = std::fs::remove_file(&marca);
    let (radio, eapol, fisica) = match abierto {
        Ok(t) => t,
        Err(e) => {
            registrar(&format!("wifi: no partió: {e}"));
            let _ = interfaz::encender(&nombre, false, None);
            return terminar(&mesa, Encendido::Falla(e.to_string()));
        }
    };
    registrar(&format!("wifi: encendido en {:.1} s", inicio.elapsed().as_secs_f64()));
    let mut hilo = Hilo {
        mesa: mesa.clone(),
        interfaz: nombre,
        guardadas: super::leer_guardadas(&datos),
        datos,
        radio,
        eapol,
        fisica,
        redes: Vec::new(),
        buscando: None,
        proxima_busqueda: Instant::now(),
        pausa_entre_busquedas: Duration::from_secs(10),
        intento: None,
        avisos: HashMap::new(),
        en_pausa: HashSet::new(),
        cortes_propios: 0,
        hora: Default::default(),
    };
    // Por si quedó algo de una vez anterior (el sistema se reinició sin apagar el Wi-Fi).
    let _ = interfaz::poner_direccion(&hilo.interfaz, std::net::Ipv4Addr::UNSPECIFIED, std::net::Ipv4Addr::UNSPECIFIED);
    hilo.dar_vueltas();
    hilo.soltar();
    let _ = interfaz::encender(&hilo.interfaz, false, None);
    registrar("wifi: apagado");
    terminar(&mesa, Encendido::Apagado);
}

impl Hilo {
    fn dar_vueltas(&mut self) {
        loop {
            self.publicar();
            // Esperar: pedidos, avisos del kernel, mensajes de la red, o el próximo plazo.
            let espera = match &self.intento {
                Some(i) if i.etapa.is_some() || i.dhcp.is_some() => 200,
                Some(_) => 5000,
                None => 1000,
            };
            let mut fds = vec![self.mesa.al_hilo.0.as_raw_fd(), self.radio.fd_de_avisos(), self.eapol.fd()];
            if let Some(d) = self.intento.as_ref().and_then(|i| i.dhcp.as_ref()) {
                fds.push(d.enchufe.fd());
            }
            let mut fds: Vec<libc::pollfd> = fds.into_iter().map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
            unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, espera) };

            self.mesa.al_hilo.callar();
            let pedidos = std::mem::take(&mut self.mesa.mirar().pedidos);
            for p in pedidos {
                if p == Pedido::Apagar {
                    return;
                }
                self.pedido(p);
            }
            for a in self.radio.avisos(Duration::ZERO) {
                self.aviso(a);
            }
            while let Some((origen, trama)) = self.eapol.recibir() {
                // Si la red le habla a otra dirección física que la de la interfaz, el chip se
                // presentó con otra: las claves no van a calzar nunca. Que quede dicho.
                if self.eapol.para_otro.replace(0) > 0 {
                    registrar("wifi: la red contesta a una dirección física que no es la de la interfaz: el chip está usando otra");
                }
                self.trama(origen, trama);
            }
            self.direccion();
            self.plazos();
            // Con la red conectada (y su dirección puesta), la hora.
            match self.intento.as_ref().filter(|i| i.etapa.is_none()).and_then(|i| i.concesion.as_ref()) {
                Some(c) => {
                    let nombres = c.dns.clone();
                    self.hora.atender(&self.interfaz, &nombres);
                }
                None => self.hora.sin_red(),
            }
        }
    }

    // ----- Lo que se muestra -----

    fn vista(&self) -> Vista {
        let mut redes: Vec<RedVista> = nl::agrupar(self.redes.clone())
            .into_iter()
            .map(|r| {
                let nombre = r.nombre_legible();
                RedVista { barras: r.barras(), seguridad: r.seguridad, guardada: self.guardadas.iter().any(|g| g.nombre == nombre), enlace: Enlace::Suelta, aviso: self.avisos.get(&nombre).cloned(), nombre }
            })
            .collect();
        let mut conexion = None;
        if let Some(i) = &self.intento {
            let enlace = i.etapa.map(Enlace::Conectando).unwrap_or(Enlace::Conectada);
            // La red en uso va primero, aunque la última búsqueda no la haya visto.
            let suya = redes.iter().position(|r| r.nombre == i.nombre).map(|p| redes.remove(p)).unwrap_or_else(|| RedVista { nombre: i.nombre.clone(), barras: i.red.barras(), seguridad: i.red.seguridad, guardada: !i.nueva, enlace, aviso: None });
            redes.insert(0, RedVista { enlace, aviso: None, ..suya });
            if let (None, Some(c)) = (i.etapa, &i.concesion) {
                conexion = Some(Conexion { nombre: i.nombre.clone(), ip: c.ip, mascara: c.mascara, puerta: c.puerta, dns: c.dns.clone(), senal: i.senal, velocidad: i.velocidad, frecuencia: i.red.frecuencia });
            }
        }
        Vista { encendido: Encendido::Listo, buscando: self.buscando.is_some(), redes, conexion, fisica: Some(self.fisica), hora: self.hora.ultimo.clone(), hora_falla: self.hora.falla.clone() }
    }

    fn publicar(&self) {
        self.mesa.mostrar(self.vista());
    }

    // ----- Lo que pide la persona -----

    fn pedido(&mut self, p: Pedido) {
        match p {
            Pedido::Encender | Pedido::Apagar => {}
            Pedido::Buscar => self.buscar(),
            Pedido::Conectar { nombre, clave } => {
                self.en_pausa.remove(&nombre);
                self.avisos.remove(&nombre);
                self.conectar(&nombre, clave.as_deref());
            }
            Pedido::Desconectar => {
                if let Some(i) = &self.intento {
                    registrar("wifi: desconectado a pedido");
                    self.en_pausa.insert(i.nombre.clone());
                }
                self.soltar();
            }
            Pedido::Olvidar(nombre) => {
                self.guardadas.retain(|g| g.nombre != nombre);
                self.guardar();
                self.avisos.remove(&nombre);
                if self.intento.as_ref().is_some_and(|i| i.nombre == nombre) {
                    self.soltar();
                }
            }
        }
    }

    fn guardar(&self) {
        if let Err(e) = super::escribir_guardadas(&self.datos, &self.guardadas) {
            registrar(&format!("wifi: no se pudo guardar la lista de redes: {e}"));
        }
    }

    // ----- Buscar -----

    fn buscar(&mut self) {
        if self.buscando.is_some() {
            return;
        }
        match self.radio.buscar() {
            Ok(()) => self.buscando = Some(Instant::now()),
            // Ya había una búsqueda en curso (del propio chip): su resultado sirve igual.
            Err(e) if e.raw_os_error() == Some(libc::EBUSY) => self.buscando = Some(Instant::now()),
            Err(e) => registrar(&format!("wifi: no se pudo buscar redes: {e}")),
        }
    }

    fn leer_redes(&mut self) {
        match self.radio.redes() {
            Ok(redes) => self.redes = redes,
            Err(e) => registrar(&format!("wifi: no se pudieron leer las redes: {e}")),
        }
        if self.intento.is_some() {
            return;
        }
        // Sin conexión: se entra sola a la primera guardada que esté al alcance. Las abiertas
        // no: cualquiera puede levantar una red abierta con el mismo nombre.
        let candidata = self
            .guardadas
            .iter()
            .filter(|g| g.maestra.is_some() && !self.en_pausa.contains(&g.nombre))
            .find(|g| self.redes.iter().any(|r| r.nombre_legible() == g.nombre && r.seguridad == Seguridad::Wpa2))
            .map(|g| g.nombre.clone());
        if let Some(nombre) = candidata {
            self.conectar(&nombre, None);
        }
    }

    // ----- Conectarse -----

    fn conectar(&mut self, nombre: &str, clave: Option<&str>) {
        self.soltar();
        // De los puntos de acceso de esa red, el que llega más fuerte.
        let Some(red) = self.redes.iter().filter(|r| r.nombre_legible() == nombre && matches!(r.seguridad, Seguridad::Wpa2 | Seguridad::Abierta)).max_by_key(|r| r.senal).cloned() else {
            self.avisos.insert(nombre.to_string(), "No está al alcance".into());
            return;
        };
        let guardada = self.guardadas.iter().find(|g| g.nombre == nombre);
        let (maestra, nueva) = match (red.seguridad, clave) {
            (Seguridad::Wpa2, Some(c)) if wpa::clave_valida(c) => (Some(wpa::clave_maestra(c, &red.nombre)), true),
            (Seguridad::Wpa2, Some(_)) => {
                self.avisos.insert(nombre.to_string(), "La clave tiene que tener entre 8 y 63 letras o números".into());
                return;
            }
            (Seguridad::Wpa2, None) => match guardada.and_then(|g| g.clave_maestra()) {
                Some(m) => (Some(m), false),
                None => {
                    self.avisos.insert(nombre.to_string(), "Falta la clave".into());
                    return;
                }
            },
            _ => (None, guardada.is_none()),
        };
        registrar(&format!("wifi: conectando a «{nombre}» ({} MHz, {} dBm, {})", red.frecuencia, red.senal, red.seguridad.nombre()));
        if let Err(e) = self.radio.conectar(&red, maestra.is_some()) {
            registrar(&format!("wifi: el kernel no aceptó el pedido de conexión: {e}"));
            self.avisos.insert(nombre.to_string(), format!("No se pudo empezar a conectar ({e})"));
            return;
        }
        let ahora = Instant::now();
        self.intento = Some(Intento {
            red,
            nombre: nombre.to_string(),
            maestra,
            nueva,
            etapa: Some(Etapa::Entrando),
            desde: ahora,
            acuerdo: None,
            en_espera: Vec::new(),
            presentacion: None,
            dhcp: None,
            concesion: None,
            renovar: None,
            vence: None,
            senal: None,
            velocidad: None,
            medida: ahora,
        });
    }

    /// Deja la conexión (o el intento) en curso, si hay.
    fn soltar(&mut self) {
        if self.intento.take().is_none() {
            return;
        }
        // La dirección se quita siempre (aunque no se haya alcanzado a anotar): con ella se van sus rutas.
        let _ = interfaz::poner_direccion(&self.interfaz, std::net::Ipv4Addr::UNSPECIFIED, std::net::Ipv4Addr::UNSPECIFIED);
        if self.radio.desconectar().is_ok() {
            self.cortes_propios += 1;
        }
        // Se vuelve a mirar pronto qué hay alrededor.
        self.pausa_entre_busquedas = Duration::from_secs(10);
        self.proxima_busqueda = Instant::now() + Duration::from_secs(2);
    }

    /// El intento no resultó: se anota por qué y no se insiste sola con esa red.
    fn fallar(&mut self, motivo: &str) {
        if let Some(i) = &self.intento {
            registrar(&format!("wifi: no se pudo con «{}»: {motivo}", i.nombre));
            self.avisos.insert(i.nombre.clone(), motivo.to_string());
            self.en_pausa.insert(i.nombre.clone());
        }
        self.soltar();
    }

    // ----- Lo que avisa el kernel -----

    fn aviso(&mut self, a: Aviso) {
        match a {
            Aviso::BusquedaLista | Aviso::BusquedaAbortada => {
                self.buscando = None;
                self.leer_redes();
            }
            Aviso::Conexion { bssid, estado, sin_respuesta, presentacion } => {
                let Some(i) = self.intento.as_mut().filter(|i| i.etapa == Some(Etapa::Entrando)) else { return };
                if estado != 0 {
                    let motivo = if sin_respuesta { "La red no contestó".to_string() } else { format!("La red no dejó entrar (código {estado})") };
                    return self.fallar(&motivo);
                }
                // El kernel pudo elegir otro punto de acceso de la misma red.
                if let Some(b) = bssid.filter(|b| *b != i.red.bssid) {
                    if let Some(otra) = self.redes.iter().find(|r| r.bssid == b) {
                        i.red = otra.clone();
                    } else {
                        i.red.bssid = b;
                        i.red.anuncio = None;
                    }
                }
                i.desde = Instant::now();
                // Al acordar las claves hay que repetir, letra por letra, cómo se presentó el equipo:
                // si el chip le cambió algo a lo pedido, vale lo que el chip mandó.
                if let Some(p) = presentacion.filter(|p| p[..] != nl::rsn_para(&i.red)[..]) {
                    registrar("wifi: el chip se presentó a la red con su propia versión de los datos de seguridad: se usa esa");
                    i.presentacion = Some(p);
                }
                self.entro();
            }
            Aviso::Cambio { bssid, presentacion } => {
                // El chip se pasó solo a otro punto de acceso de la misma red: con él hay que
                // acordar claves de nuevo (la dirección de internet se conserva).
                let Some(i) = self.intento.as_mut() else { return };
                if let Some(b) = bssid {
                    let anuncio = self.redes.iter().find(|r| r.bssid == b).and_then(|r| r.anuncio.clone());
                    i.red.bssid = b;
                    i.red.anuncio = anuncio;
                    if presentacion.is_some() {
                        i.presentacion = presentacion;
                    }
                    if let Some(m) = i.maestra {
                        let propio = i.presentacion.clone().unwrap_or_else(|| nl::rsn_para(&i.red).to_vec());
                        i.acuerdo = Some(Acuerdo::nuevo(m, self.fisica, b, &propio, i.red.anuncio.clone(), al_azar()));
                    }
                }
            }
            Aviso::Desconexion { razon, por_la_red } => {
                if !por_la_red && self.cortes_propios > 0 {
                    self.cortes_propios -= 1;
                    return;
                }
                let Some(i) = &self.intento else { return };
                match i.etapa {
                    Some(Etapa::Claves) if i.acuerdo.as_ref().is_some_and(|a| a.primeros > 0) => self.fallar("La clave no es correcta"),
                    Some(_) => self.fallar(&format!("La red cortó la conexión (código {razon})")),
                    None => {
                        registrar(&format!("wifi: se cayó la conexión con «{}» (código {razon}); se vuelve a intentar", i.nombre));
                        self.soltar();
                        self.proxima_busqueda = Instant::now();
                    }
                }
            }
        }
    }

    /// La red dejó entrar: sigue acordar las claves o, si es abierta, pedir dirección.
    fn entro(&mut self) {
        let Some(i) = self.intento.as_mut() else { return };
        match i.maestra {
            Some(m) => {
                i.etapa = Some(Etapa::Claves);
                let propio = i.presentacion.clone().unwrap_or_else(|| nl::rsn_para(&i.red).to_vec());
                i.acuerdo = Some(Acuerdo::nuevo(m, self.fisica, i.red.bssid, &propio, i.red.anuncio.clone(), al_azar()));
                for (origen, trama) in std::mem::take(&mut i.en_espera) {
                    self.trama(origen, trama);
                }
            }
            None => self.pedir_direccion(),
        }
    }

    // ----- Acordar las claves -----

    fn trama(&mut self, origen: [u8; 6], trama: Vec<u8>) {
        let Some(i) = self.intento.as_mut() else { return };
        if i.etapa == Some(Etapa::Entrando) {
            if i.en_espera.len() < 8 {
                i.en_espera.push((origen, trama));
            }
            return;
        }
        if origen != i.red.bssid {
            return;
        }
        let Some(acuerdo) = i.acuerdo.as_mut() else { return };
        let paso = match acuerdo.recibir(&trama) {
            Ok(p) => p,
            // Mensajes viejos, ajenos o mal firmados: se botan, y la conexión sigue.
            Err(e @ (Falla::FirmaMala | Falla::Repetido | Falla::FueraDeOrden | Falla::NoEsUnAcuerdo)) => {
                registrar(&format!("wifi: mensaje de claves descartado ({e:?})"));
                return;
            }
            Err(Falla::VarianteSinSoporte { tipo, version }) => return self.fallar(&format!("La red acuerda las claves de una manera que Óxido OS no sabe (tipo {tipo}, versión {version})")),
            Err(Falla::AnuncioDistinto) => return self.fallar("La red cambió su seguridad a mitad de camino: no se sigue"),
            Err(Falla::SinClaveDeGrupo) => return self.fallar("La red no entregó sus claves"),
        };
        let (bssid, grupo) = (i.red.bssid, i.red.rsn.as_ref().map(|r| r.grupo).unwrap_or(nl::CIFRADO_CCMP));
        let en_claves = i.etapa == Some(Etapa::Claves);
        if let Some(respuesta) = &paso.responder {
            if let Err(e) = self.eapol.mandar(&bssid, respuesta) {
                registrar(&format!("wifi: no se pudo contestar el acuerdo de claves: {e}"));
            }
        }
        for clave in &paso.claves {
            let puesta = match clave {
                Clave::Par(k) => self.radio.poner_clave(&bssid, true, 0, nl::CIFRADO_CCMP, k, &[]),
                Clave::Grupo { numero, clave, contador } => {
                    let mut k = clave.clone();
                    // En el cifrado antiguo (TKIP) la clave trae dos mitades de firma que el
                    // kernel espera en el orden contrario al de la red.
                    if grupo == nl::CIFRADO_TKIP && k.len() == 32 {
                        let (a, b) = k[16..].split_at_mut(8);
                        a.swap_with_slice(b);
                    }
                    self.radio.poner_clave(&bssid, false, *numero, grupo, &k, contador)
                }
            };
            if let Err(e) = puesta {
                return self.fallar(&format!("El kernel no aceptó las claves ({e})"));
            }
        }
        if paso.listo && en_claves {
            if let Err(e) = self.radio.autorizar(&bssid) {
                return self.fallar(&format!("El kernel no abrió el paso tras las claves ({e})"));
            }
            self.pedir_direccion();
        }
    }

    // ----- Pedir dirección -----

    fn pedir_direccion(&mut self) {
        let Some(i) = self.intento.as_mut() else { return };
        i.etapa = Some(Etapa::Direccion);
        i.desde = Instant::now();
        match Paquetes::abrir(self.radio.indice, ETH_P_IP) {
            Ok(enchufe) => i.dhcp = Some(Dhcp { enchufe, sesion: u32::from_ne_bytes(al_azar()), oferta: None, proximo: Instant::now(), envios: 0 }),
            Err(e) => self.fallar(&format!("No se pudo pedir dirección ({e})")),
        }
    }

    /// Atiende lo que haya llegado del servidor de direcciones.
    fn direccion(&mut self) {
        loop {
            let Some(i) = self.intento.as_mut() else { return };
            let Some(d) = i.dhcp.as_mut() else { return };
            let Some((_, paquete)) = d.enchufe.recibir() else { return };
            let Some(respuesta) = dhcp::desenvolver(&paquete).and_then(|p| dhcp::leer(p, d.sesion, &self.fisica)) else { continue };
            match respuesta {
                dhcp::Respuesta::Oferta(c) if d.oferta.is_none() && i.concesion.is_none() => {
                    let _ = d.enchufe.mandar(&A_TODOS, &dhcp::envolver(&dhcp::pedir(d.sesion, &self.fisica, &c)));
                    d.oferta = Some(c);
                    d.proximo = Instant::now() + Duration::from_secs(2);
                }
                dhcp::Respuesta::Oferta(_) => {}
                dhcp::Respuesta::Aceptada(c) => {
                    if let Err(e) = interfaz::poner_direccion(&self.interfaz, c.ip, c.mascara) {
                        return self.fallar(&format!("No se pudo usar la dirección que entregó la red ({e})"));
                    }
                    // Sin salida a internet, la red local sirve igual: se anota y se sigue.
                    if let Some(Err(e)) = c.puerta.map(|p| interfaz::poner_salida(&self.interfaz, p)) {
                        registrar(&format!("wifi: no se pudo dejar la salida a internet por {}: {e}", c.puerta.map(|p| p.to_string()).unwrap_or_default()));
                    }
                    let ahora = Instant::now();
                    // Se renueva a mitad del plazo. Sin plazo dicho, se supone un día.
                    let plazo = Duration::from_secs(if c.duracion == 0 { 86400 } else { c.duracion.max(60) } as u64);
                    i.renovar = Some(ahora + plazo / 2);
                    i.vence = Some(ahora + plazo);
                    let primera = i.etapa.is_some();
                    i.etapa = None;
                    i.dhcp = None;
                    if primera {
                        registrar(&format!("wifi: conectado a «{}»: dirección {} (por {} s), salida por {}", i.nombre, c.ip, plazo.as_secs(), c.puerta.map(|p| p.to_string()).unwrap_or_else(|| "ninguna".into())));
                        let red = match i.maestra {
                            Some(m) => Guardada::con_clave(&i.nombre, &m),
                            None => Guardada::abierta(&i.nombre),
                        };
                        i.nueva = false;
                        i.concesion = Some(c);
                        super::recordar(&mut self.guardadas, red);
                        self.guardar();
                        self.medir();
                    } else {
                        registrar(&format!("wifi: dirección renovada por {} s", plazo.as_secs()));
                        i.concesion = Some(c);
                    }
                    return;
                }
                dhcp::Respuesta::Rechazada => {
                    if i.concesion.take().is_some() {
                        let _ = interfaz::poner_direccion(&self.interfaz, std::net::Ipv4Addr::UNSPECIFIED, std::net::Ipv4Addr::UNSPECIFIED);
                    }
                    // A empezar de nuevo.
                    return self.pedir_direccion();
                }
            }
        }
    }

    /// Señal y velocidad de la conexión, para mostrarlas.
    fn medir(&mut self) {
        if let Some(i) = self.intento.as_mut() {
            (i.senal, i.velocidad) = self.radio.estacion(&i.red.bssid);
            i.medida = Instant::now();
        }
    }

    // ----- Los plazos -----

    fn plazos(&mut self) {
        let ahora = Instant::now();
        if self.buscando.is_some_and(|d| ahora.duration_since(d) > Duration::from_secs(12)) {
            // El aviso de fin de búsqueda no llegó: se lee lo que haya.
            self.buscando = None;
            self.leer_redes();
        }
        let Some(i) = self.intento.as_mut() else {
            if self.buscando.is_none() && ahora >= self.proxima_busqueda {
                self.buscar();
                // Sin nada a qué conectarse, cada vez se busca menos seguido.
                self.proxima_busqueda = ahora + self.pausa_entre_busquedas;
                self.pausa_entre_busquedas = (self.pausa_entre_busquedas * 2).min(Duration::from_secs(120));
            }
            return;
        };
        let lleva = ahora.duration_since(i.desde);
        match i.etapa {
            Some(Etapa::Entrando) if lleva > Duration::from_secs(12) => return self.fallar("La red no contestó"),
            Some(Etapa::Claves) if lleva > Duration::from_secs(8) => {
                // La red no acepta lo que el equipo firma con esa clave: no es la suya.
                let motivo = if i.acuerdo.as_ref().is_some_and(|a| a.primeros > 0) { "La clave no es correcta" } else { "La red no empezó a acordar las claves" };
                return self.fallar(motivo);
            }
            Some(Etapa::Direccion) if lleva > Duration::from_secs(20) => return self.fallar("La red no entregó una dirección"),
            _ => {}
        }
        // Renovar la dirección antes de que venza; si venció, la conexión ya no sirve.
        if i.etapa.is_none() {
            if i.vence.is_some_and(|v| ahora >= v) {
                registrar("wifi: venció la dirección y la red no la renovó; se vuelve a conectar");
                self.soltar();
                self.proxima_busqueda = ahora;
                return;
            }
            if i.dhcp.is_none() && i.renovar.is_some_and(|r| ahora >= r) {
                i.renovar = Some(ahora + Duration::from_secs(60));
                if let Ok(enchufe) = Paquetes::abrir(self.radio.indice, ETH_P_IP) {
                    i.dhcp = Some(Dhcp { enchufe, sesion: u32::from_ne_bytes(al_azar()), oferta: None, proximo: ahora, envios: 0 });
                }
            }
        }
        if let Some(d) = i.dhcp.as_mut() {
            if ahora >= d.proximo {
                let pedido = match (&i.concesion, &d.oferta) {
                    (Some(c), _) => dhcp::renovar(d.sesion, &self.fisica, c.ip),
                    (None, Some(o)) => dhcp::pedir(d.sesion, &self.fisica, o),
                    (None, None) => dhcp::descubrir(d.sesion, &self.fisica),
                };
                let _ = d.enchufe.mandar(&A_TODOS, &dhcp::envolver(&pedido));
                d.envios += 1;
                d.proximo = ahora + Duration::from_secs((1u64 << d.envios.min(2)).min(4));
                // Una renovación sin respuesta se deja para más tarde (el plazo sigue corriendo).
                if i.concesion.is_some() && d.envios > 4 {
                    i.dhcp = None;
                }
            }
        }
        if i.etapa.is_none() && ahora.duration_since(i.medida) > Duration::from_secs(10) {
            self.medir();
        }
    }
}
