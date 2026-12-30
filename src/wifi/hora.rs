//! La hora por la red: poner el reloj del equipo con la de un servidor de hora.
//!
//! Sin Android, nadie más pone el reloj: el equipo arranca con la hora que guarda su reloj de
//! respaldo, que se va corriendo con los días (y parte de cero si se quedó sin batería). Con
//! el Wi-Fi conectado, el sistema le pregunta la hora a un servidor público y corrige el reloj.
//!
//! Son dos preguntas cortas, las dos por UDP y hechas aquí:
//!
//! 1. **A qué dirección está el servidor** (DNS): se le pregunta al servidor de nombres que
//!    entregó la red. El sistema no tiene todavía un servicio de nombres: esta es la primera vez
//!    que busca uno.
//! 2. **Qué hora es** (SNTP): el servidor contesta con su hora, y se le suma la mitad de lo que
//!    tardó la respuesta en ir y volver.
//!
//! Tres cuidados:
//! - En la pregunta no va la hora del equipo (el protocolo deja un campo para eso): va un número
//!   al azar, que sirve igual para reconocer la respuesta y no cuenta nada.
//! - La respuesta no viene firmada: cualquiera en la red podría contestar otra hora. Se
//!   descarta una que no puede ser (anterior a cuando se escribió este programa, o de un siglo
//!   más), y nada del sistema depende todavía de la hora para decidir en qué confiar.
//! - Si el reloj ya está a menos de medio segundo, no se toca.
//!
//! Este archivo no sabe del Wi-Fi: recibe los servidores de nombres y hace las dos preguntas.
//! Quien decide cuándo es el hilo del Wi-Fi (`hilo.rs`), al conectarse y después una vez al día.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// El servidor al que se le pregunta: un nombre que reparte las preguntas entre miles de
/// servidores de hora públicos, mantenidos por voluntarios.
pub const SERVIDOR: &str = "pool.ntp.org";
const PUERTO_DE_HORA: u16 = 123;
/// Segundos entre el año 1900, desde donde cuenta el protocolo de la hora, y 1970, desde donde cuenta el sistema.
const DE_1900_A_1970: u64 = 2_208_988_800;
/// La hora más antigua que se acepta (1 de enero de 2026) y la más lejana (1 de enero de 2100).
const DESDE: f64 = 1_767_225_600.0;
const HASTA: f64 = 4_102_444_800.0;
/// Si el reloj ya está a menos de esto, no se toca.
const TOLERANCIA: f64 = 0.5;

/// Si la persona quiere que el sistema ponga la hora por la red (Ajustes). Lo fija el sistema; lo lee el hilo del Wi-Fi.
static QUERIDA: AtomicBool = AtomicBool::new(true);

pub fn querer(si: bool) {
    QUERIDA.store(si, Ordering::Relaxed);
}

pub fn querida() -> bool {
    QUERIDA.load(Ordering::Relaxed)
}

/// La pregunta «¿en qué direcciones está este nombre?», con un número para reconocer la respuesta.
pub fn pregunta_de_nombre(numero: u16, nombre: &str) -> Option<Vec<u8>> {
    let mut p = Vec::with_capacity(32 + nombre.len());
    p.extend(numero.to_be_bytes());
    // Una pregunta corriente, pidiendo que el servidor busque por uno; una sola pregunta.
    p.extend([0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for parte in nombre.trim_end_matches('.').split('.') {
        if parte.is_empty() || parte.len() > 63 || !parte.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return None;
        }
        p.push(parte.len() as u8);
        p.extend(parte.bytes());
    }
    // Fin del nombre; se piden direcciones de internet de las de siempre (IPv4).
    p.extend([0, 0, 1, 0, 1]);
    Some(p)
}

/// Salta un nombre dentro de una respuesta. Devuelve dónde sigue.
fn saltar_nombre(d: &[u8], mut p: usize) -> Option<usize> {
    loop {
        let largo = *d.get(p)? as usize;
        if largo == 0 {
            return Some(p + 1);
        }
        // Dos bits en uno: en vez del nombre viene dónde está escrito (ocupa dos bytes y termina ahí).
        if largo & 0xC0 == 0xC0 {
            d.get(p + 1)?;
            return Some(p + 2);
        }
        if largo > 63 {
            return None;
        }
        p += 1 + largo;
    }
}

/// Las direcciones que trae la respuesta a una pregunta de nombre. `None` si no es la respuesta a
/// esa pregunta, viene con error o no se entiende.
pub fn respuesta_de_nombre(numero: u16, d: &[u8]) -> Option<Vec<Ipv4Addr>> {
    if d.len() < 12 || u16::from_be_bytes([d[0], d[1]]) != numero {
        return None;
    }
    // Tiene que ser una respuesta, y sin error.
    if d[2] & 0x80 == 0 || d[3] & 0x0F != 0 {
        return None;
    }
    let (preguntas, respuestas) = (u16::from_be_bytes([d[4], d[5]]), u16::from_be_bytes([d[6], d[7]]));
    let mut p = 12;
    for _ in 0..preguntas {
        p = saltar_nombre(d, p)? + 4;
    }
    let mut direcciones = Vec::new();
    for _ in 0..respuestas.min(32) {
        p = saltar_nombre(d, p)?;
        let cabeza = d.get(p..p + 10)?;
        let (tipo, clase, largo) = (u16::from_be_bytes([cabeza[0], cabeza[1]]), u16::from_be_bytes([cabeza[2], cabeza[3]]), u16::from_be_bytes([cabeza[8], cabeza[9]]) as usize);
        let datos = d.get(p + 10..p + 10 + largo)?;
        if (tipo, clase, largo) == (1, 1, 4) {
            direcciones.push(Ipv4Addr::new(datos[0], datos[1], datos[2], datos[3]));
        }
        p += 10 + largo;
    }
    Some(direcciones)
}

/// La pregunta «¿qué hora es?». En el campo donde iría la hora propia va `marca`, un número al azar.
pub fn pregunta_de_hora(marca: u64) -> [u8; 48] {
    let mut p = [0u8; 48];
    // Sin aviso de segundo intercalar, versión 4, y «soy un cliente».
    p[0] = 0x23;
    p[40..48].copy_from_slice(&marca.to_be_bytes());
    p
}

/// De la respuesta de un servidor de hora: cuándo la recibió y cuándo la contestó, en segundos
/// desde 1970. `None` si no es la respuesta a esa pregunta o el servidor dice que no sabe la hora.
pub fn respuesta_de_hora(marca: u64, d: &[u8]) -> Option<(f64, f64)> {
    if d.len() < 48 {
        return None;
    }
    // Tiene que venir de un servidor (modo 4), que tenga la hora (no «sin sincronizar») y que la
    // saque de alguna parte (de 1 a 15 pasos de un reloj de verdad).
    let (aviso, modo, pasos) = (d[0] >> 6, d[0] & 7, d[1]);
    if modo != 4 || aviso == 3 || !(1..=15).contains(&pasos) {
        return None;
    }
    // Y repetir el número de la pregunta: así no vale una respuesta guardada, ni la de otro.
    if d[24..32] != marca.to_be_bytes() {
        return None;
    }
    let momento = |en: usize| -> f64 {
        let segundos = u32::from_be_bytes(d[en..en + 4].try_into().unwrap()) as u64;
        let fraccion = u32::from_be_bytes(d[en + 4..en + 8].try_into().unwrap()) as f64 / 4_294_967_296.0;
        // El contador da la vuelta en 2036: un número chico es de después de la vuelta.
        let segundos = if segundos < DE_1900_A_1970 { segundos + (1u64 << 32) } else { segundos };
        (segundos - DE_1900_A_1970) as f64 + fraccion
    };
    let (recibida, contestada) = (momento(32), momento(40));
    (contestada > 0.0).then_some((recibida, contestada))
}

fn al_azar() -> u64 {
    let mut b = [0u8; 8];
    if getrandom::fill(&mut b).is_err() {
        // Sin fuente de azar queda la hora misma, revuelta: peor, pero la respuesta se reconoce igual.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        return t.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    u64::from_ne_bytes(b)
}

/// Un enchufe para hacer las preguntas, por esa interfaz y nada más (si se dice cuál).
pub fn enchufe(interfaz: Option<&str>) -> Result<UdpSocket, String> {
    let e = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| format!("no se pudo abrir un enchufe: {e}"))?;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if let Some(nombre) = interfaz {
        use std::os::fd::AsRawFd;
        let nombre = std::ffi::CString::new(nombre).map_err(|e| e.to_string())?;
        if unsafe { libc::setsockopt(e.as_raw_fd(), libc::SOL_SOCKET, libc::SO_BINDTODEVICE, nombre.as_ptr() as *const libc::c_void, nombre.as_bytes_with_nul().len() as libc::socklen_t) } != 0 {
            return Err(format!("no se pudo amarrar el enchufe a la interfaz: {}", std::io::Error::last_os_error()));
        }
    }
    let _ = interfaz;
    Ok(e)
}

/// Manda una pregunta a `a` y espera una respuesta que `sirve` acepte, hasta `espera`.
fn preguntar<T>(e: &UdpSocket, a: SocketAddr, pregunta: &[u8], espera: Duration, sirve: impl Fn(&[u8]) -> Option<T>) -> Option<(T, Instant, Instant)> {
    let salio = Instant::now();
    e.send_to(pregunta, a).ok()?;
    let mut buf = [0u8; 1500];
    loop {
        let falta = espera.checked_sub(salio.elapsed()).filter(|f| !f.is_zero())?;
        e.set_read_timeout(Some(falta)).ok()?;
        let (n, de) = e.recv_from(&mut buf).ok()?;
        let llego = Instant::now();
        // Solo vale lo que contesta aquel a quien se le preguntó.
        if de == a {
            if let Some(t) = sirve(&buf[..n]) {
                return Some((t, salio, llego));
            }
        }
    }
}

/// Busca las direcciones de `nombre` preguntándole a los servidores de nombres, uno tras otro.
pub fn resolver(e: &UdpSocket, servidores: &[SocketAddr], nombre: &str) -> Result<Vec<Ipv4Addr>, String> {
    if servidores.is_empty() {
        return Err("la red no dijo a quién preguntarle los nombres".into());
    }
    for servidor in servidores.iter().take(3) {
        let numero = al_azar() as u16;
        let pregunta = pregunta_de_nombre(numero, nombre).ok_or("ese nombre de servidor no se puede preguntar")?;
        if let Some((direcciones, ..)) = preguntar(e, *servidor, &pregunta, Duration::from_secs(2), |d| respuesta_de_nombre(numero, d)) {
            if !direcciones.is_empty() {
                return Ok(direcciones);
            }
        }
    }
    Err(format!("nadie supo decir dónde está «{nombre}»"))
}

/// Lo que resultó de preguntar la hora.
#[derive(Clone, Debug, PartialEq)]
pub struct Ajuste {
    /// Cuánto estaba corrido el reloj del equipo, en segundos (positivo = iba atrasado).
    pub correccion: f64,
    /// Si se cambió el reloj (no, si la diferencia era de menos de medio segundo).
    pub cambiado: bool,
    pub servidor: Ipv4Addr,
}

/// Le pregunta la hora a un servidor. Devuelve qué hora es ahora, en segundos desde 1970.
pub fn preguntar_la_hora(e: &UdpSocket, a: SocketAddr) -> Option<f64> {
    let marca = al_azar();
    let ((recibida, contestada), salio, llego) = preguntar(e, a, &pregunta_de_hora(marca), Duration::from_secs(2), |d| respuesta_de_hora(marca, d))?;
    // Lo que tardó el viaje, sin contar lo que el servidor se demoró en contestar: la mitad es la vuelta.
    let viaje = (llego.duration_since(salio).as_secs_f64() - (contestada - recibida).clamp(0.0, 1.0)).max(0.0);
    let ahora = contestada + viaje / 2.0 + llego.elapsed().as_secs_f64();
    (DESDE..HASTA).contains(&ahora).then_some(ahora)
}

/// Pone el reloj al día: busca el servidor, le pregunta la hora y, si el reloj está corrido,
/// lo corrige con `poner` (que recibe la hora en segundos desde 1970).
pub fn poner_al_dia(interfaz: Option<&str>, nombres: &[SocketAddr], servidor: &str, puerto: u16, poner: impl Fn(f64) -> std::io::Result<()>) -> Result<Ajuste, String> {
    let e = enchufe(interfaz)?;
    let direcciones = resolver(&e, nombres, servidor)?;
    for direccion in direcciones.iter().take(3) {
        let Some(hora) = preguntar_la_hora(&e, SocketAddr::from((*direccion, puerto))) else { continue };
        let del_equipo = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let correccion = hora - del_equipo;
        let cambiado = correccion.abs() >= TOLERANCIA;
        if cambiado {
            poner(hora).map_err(|e| format!("el sistema no dejó cambiar el reloj: {e}"))?;
        }
        return Ok(Ajuste { correccion, cambiado, servidor: *direccion });
    }
    Err("ningún servidor de hora contestó".into())
}

/// La manera corriente: por el Wi-Fi, al servidor de siempre, y cambiando el reloj del equipo.
pub fn poner_al_dia_el_equipo(interfaz: &str, nombres: &[Ipv4Addr]) -> Result<Ajuste, String> {
    let nombres: Vec<SocketAddr> = nombres.iter().map(|n| SocketAddr::from((*n, 53))).collect();
    poner_al_dia(Some(interfaz), &nombres, SERVIDOR, PUERTO_DE_HORA, poner_el_reloj)
}

/// Cambia el reloj del sistema, y deja la misma hora en el reloj de respaldo del equipo (el que
/// sigue andando apagado), para que el próximo arranque parta bien.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn poner_el_reloj(unix: f64) -> std::io::Result<()> {
    let ts = libc::timespec { tv_sec: unix.floor() as libc::time_t, tv_nsec: ((unix - unix.floor()) * 1e9) as _ };
    if unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &ts) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // El reloj de respaldo: si no se puede (no hay, o no deja), el del sistema ya quedó bien.
    if let Some(utc) = chrono::DateTime::from_timestamp(unix.round() as i64, 0) {
        use chrono::{Datelike, Timelike};
        use std::os::fd::AsRawFd;
        // `struct rtc_time`: segundo, minuto, hora, día, mes (desde 0), año (desde 1900) y tres que no se usan.
        let hora: [libc::c_int; 9] = [utc.second() as _, utc.minute() as _, utc.hour() as _, utc.day() as _, utc.month0() as _, utc.year() - 1900, 0, 0, 0];
        const PONER_LA_HORA: libc::c_ulong = 0x4024_700a;
        if let Ok(reloj) = std::fs::OpenOptions::new().write(true).open("/dev/rtc0") {
            if unsafe { libc::ioctl(reloj.as_raw_fd(), PONER_LA_HORA as _, &hora) } != 0 {
                crate::plataforma::registrar(&format!("hora: no se pudo dejar la hora en el reloj de respaldo: {}", std::io::Error::last_os_error()));
            }
        }
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn poner_el_reloj(_unix: f64) -> std::io::Result<()> {
    Err(std::io::Error::other("en este sistema no se cambia el reloj"))
}

/// Lo último que pasó con la hora por la red, en palabras (para Ajustes y para el puerto de diagnóstico).
pub fn en_palabras(ultimo: &Option<(i64, Ajuste)>, falla: &Option<String>, conectado: bool) -> String {
    let de_antes = match ultimo {
        Some((cuando, a)) => {
            let local = chrono::DateTime::from_timestamp(*cuando, 0).map(crate::hora_local_de).map(|l| l.format("%H:%M").to_string()).unwrap_or_default();
            let como = if !a.cambiado {
                "el reloj estaba en hora".to_string()
            } else {
                // Lo corrido se dice en la unidad que se entienda: segundos, minutos, horas o días.
                let s = a.correccion.abs();
                let cuanto = if s < 90.0 {
                    format!("{:.1} s", s).replace('.', ",")
                } else if s < 5400.0 {
                    format!("{:.0} min", s / 60.0)
                } else if s < 172_800.0 {
                    format!("{:.1} h", s / 3600.0).replace('.', ",")
                } else {
                    format!("{:.0} días", s / 86400.0)
                };
                format!("el reloj iba {cuanto} {} y se corrigió", if a.correccion >= 0.0 { "atrasado" } else { "adelantado" })
            };
            Some(format!("Última vez, a las {local}: {como}."))
        }
        None => None,
    };
    match (de_antes, falla) {
        (Some(t), None) => t,
        (Some(t), Some(f)) => format!("{t} Después no se pudo: {f}."),
        (None, Some(f)) => format!("Todavía no se ha podido: {f}."),
        (None, None) if conectado => "Preguntando la hora…".to_string(),
        (None, None) => "Se pregunta al conectarse a una red, y después una vez al día.".to_string(),
    }
}

/// La cuenta de cuándo toca preguntar la hora, y lo que resultó la última vez.
#[derive(Default)]
pub struct Seguimiento {
    en_curso: Option<std::sync::mpsc::Receiver<Result<Ajuste, String>>>,
    proxima: Option<Instant>,
    seguidas_sin_respuesta: u32,
    /// Cuándo se preguntó con resultado por última vez (segundos desde 1970) y qué resultó.
    pub ultimo: Option<(i64, Ajuste)>,
    pub falla: Option<String>,
}

impl Seguimiento {
    /// Se cortó la conexión: al volver, se pregunta de nuevo.
    pub fn sin_red(&mut self) {
        self.proxima = None;
    }

    /// Con la red conectada: recoge el resultado si había una pregunta en curso, y lanza otra si
    /// ya toca (al conectarse, y después una vez al día; si falla, insiste de a poco). Devuelve
    /// si cambió algo que mostrar.
    pub fn atender(&mut self, interfaz: &str, nombres: &[Ipv4Addr]) -> bool {
        if let Some(llegada) = &self.en_curso {
            let resultado = match llegada.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                Err(_) => Err("la consulta de la hora se cayó".into()),
            };
            self.en_curso = None;
            match resultado {
                Ok(a) => {
                    crate::plataforma::registrar(&format!(
                        "hora: {} dice que el reloj iba {:.3} s {}: {}",
                        a.servidor,
                        a.correccion.abs(),
                        if a.correccion >= 0.0 { "atrasado" } else { "adelantado" },
                        if a.cambiado { "corregido" } else { "no hizo falta tocarlo" }
                    ));
                    let cuando = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                    (self.ultimo, self.falla, self.seguidas_sin_respuesta) = (Some((cuando, a)), None, 0);
                    self.proxima = Some(Instant::now() + Duration::from_secs(24 * 3600));
                }
                Err(e) => {
                    crate::plataforma::registrar(&format!("hora: no se pudo preguntar la hora: {e}"));
                    self.seguidas_sin_respuesta += 1;
                    // Un minuto, cinco, y de ahí cada media hora.
                    let espera = [60, 300, 1800][(self.seguidas_sin_respuesta as usize - 1).min(2)];
                    (self.falla, self.proxima) = (Some(e), Some(Instant::now() + Duration::from_secs(espera)));
                }
            }
            return true;
        }
        if !querida() || self.proxima.is_some_and(|t| Instant::now() < t) {
            return false;
        }
        let (envio, llegada) = std::sync::mpsc::channel();
        let (interfaz, nombres) = (interfaz.to_string(), nombres.to_vec());
        // En un hilo aparte: son hasta unos segundos de espera, y el del Wi-Fi tiene que seguir atendiendo la red.
        if std::thread::Builder::new().name("hora".into()).spawn(move || drop(envio.send(poner_al_dia_el_equipo(&interfaz, &nombres)))).is_ok() {
            self.en_curso = Some(llegada);
        }
        // (Si la respuesta no llega nunca, no se lanza otra antes de un minuto.)
        self.proxima = Some(Instant::now() + Duration::from_secs(60));
        false
    }
}
