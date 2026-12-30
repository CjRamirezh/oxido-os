//! Netlink: el canal por el que un programa le habla al kernel de Linux sobre la red. Los
//! mensajes llevan una cabecera, un número de orden y una lista de atributos «tipo, largo,
//! valor», cada cosa alineada a cuatro bytes.
//!
//! Aquí está lo que arma y desarma esos mensajes (sin leer ni escribir nada, para poder
//! probarlo) y, en Linux, el enchufe por el que viajan. El Wi-Fi usa la variante «genérica»:
//! cada parte del kernel registra una familia con nombre (`nl80211`) y hay que preguntar su
//! número antes de hablarle.

use std::io;

pub const NLMSG_ERROR: u16 = 2;
pub const NLMSG_DONE: u16 = 3;
pub const NLM_F_REQUEST: u16 = 1;
pub const NLM_F_ACK: u16 = 4;
pub const NLM_F_DUMP: u16 = 0x300;
/// La familia que conoce a las demás.
pub const GENL_ID_CTRL: u16 = 16;
const CTRL_CMD_GETFAMILY: u8 = 3;
const CTRL_ATTR_FAMILY_ID: u16 = 1;
const CTRL_ATTR_FAMILY_NAME: u16 = 2;
const CTRL_ATTR_MCAST_GROUPS: u16 = 7;
const CTRL_ATTR_MCAST_GRP_NAME: u16 = 1;
const CTRL_ATTR_MCAST_GRP_ID: u16 = 2;

/// Lo que sobra hasta el múltiplo de cuatro.
fn relleno(largo: usize) -> usize {
    (4 - largo % 4) % 4
}

/// Una lista de atributos en armado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Atributos(pub Vec<u8>);

impl Atributos {
    pub fn nuevo() -> Atributos {
        Atributos(Vec::new())
    }

    pub fn bytes(mut self, tipo: u16, valor: &[u8]) -> Atributos {
        self.0.extend_from_slice(&((valor.len() + 4) as u16).to_ne_bytes());
        self.0.extend_from_slice(&tipo.to_ne_bytes());
        self.0.extend_from_slice(valor);
        self.0.resize(self.0.len() + relleno(valor.len()), 0);
        self
    }

    pub fn u8(self, tipo: u16, valor: u8) -> Atributos {
        self.bytes(tipo, &[valor])
    }

    pub fn u16(self, tipo: u16, valor: u16) -> Atributos {
        self.bytes(tipo, &valor.to_ne_bytes())
    }

    pub fn u32(self, tipo: u16, valor: u32) -> Atributos {
        self.bytes(tipo, &valor.to_ne_bytes())
    }

    /// Un texto, con el cero final que espera el kernel.
    pub fn texto(self, tipo: u16, valor: &str) -> Atributos {
        let mut v = valor.as_bytes().to_vec();
        v.push(0);
        self.bytes(tipo, &v)
    }

    /// Un atributo sin valor: que esté ya dice algo.
    pub fn bandera(self, tipo: u16) -> Atributos {
        self.bytes(tipo, &[])
    }

    /// Un atributo cuyo valor es otra lista de atributos.
    pub fn anidado(self, tipo: u16, adentro: Atributos) -> Atributos {
        self.bytes(tipo, &adentro.0)
    }
}

/// Recorre una lista de atributos: tipo y valor de cada uno. Se detiene ante uno mal formado.
pub fn atributos(datos: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    let mut resto = datos;
    std::iter::from_fn(move || {
        if resto.len() < 4 {
            return None;
        }
        let largo = u16::from_ne_bytes([resto[0], resto[1]]) as usize;
        // Los dos bits altos del tipo son marcas (anidado, orden de bytes), no parte del número.
        let tipo = u16::from_ne_bytes([resto[2], resto[3]]) & 0x3fff;
        if largo < 4 || largo > resto.len() {
            return None;
        }
        let valor = &resto[4..largo];
        let paso = (largo + relleno(largo)).min(resto.len());
        resto = &resto[paso..];
        Some((tipo, valor))
    })
}

/// El valor del primer atributo de ese tipo.
pub fn atributo(datos: &[u8], tipo: u16) -> Option<&[u8]> {
    atributos(datos).find(|(t, _)| *t == tipo).map(|(_, v)| v)
}

pub fn a_u32(valor: &[u8]) -> Option<u32> {
    Some(u32::from_ne_bytes(valor.get(..4)?.try_into().ok()?))
}

pub fn a_u16(valor: &[u8]) -> Option<u16> {
    Some(u16::from_ne_bytes(valor.get(..2)?.try_into().ok()?))
}

/// Un texto que viene con su cero final.
pub fn a_texto(valor: &[u8]) -> String {
    String::from_utf8_lossy(valor.split(|b| *b == 0).next().unwrap_or(&[])).into_owned()
}

/// Arma un mensaje de una familia genérica: cabecera de netlink, cabecera genérica (orden y
/// versión) y atributos.
pub fn armar(familia: u16, banderas: u16, secuencia: u32, orden: u8, atributos: &Atributos) -> Vec<u8> {
    let largo = 16 + 4 + atributos.0.len();
    let mut m = Vec::with_capacity(largo);
    m.extend_from_slice(&(largo as u32).to_ne_bytes());
    m.extend_from_slice(&familia.to_ne_bytes());
    m.extend_from_slice(&banderas.to_ne_bytes());
    m.extend_from_slice(&secuencia.to_ne_bytes());
    m.extend_from_slice(&0u32.to_ne_bytes()); // quién manda: el kernel lo llena
    m.extend_from_slice(&[orden, 1, 0, 0]);
    m.extend_from_slice(&atributos.0);
    m
}

/// Un mensaje recibido, ya separado de los que venían con él.
#[derive(Clone, Debug, PartialEq)]
pub struct Recibido<'a> {
    pub tipo: u16,
    pub secuencia: u32,
    /// Lo que sigue a la cabecera de netlink.
    pub cuerpo: &'a [u8],
}

impl Recibido<'_> {
    /// Si es la respuesta «listo» o «error»: el número de error (0 = sin error).
    pub fn error(&self) -> Option<i32> {
        (self.tipo == NLMSG_ERROR).then(|| self.cuerpo.get(..4).map(|b| i32::from_ne_bytes(b.try_into().unwrap())).unwrap_or(-libc::EIO))
    }

    /// De un mensaje de una familia genérica: su orden y sus atributos.
    pub fn generico(&self) -> Option<(u8, &[u8])> {
        (self.tipo >= GENL_ID_CTRL && self.cuerpo.len() >= 4).then(|| (self.cuerpo[0], &self.cuerpo[4..]))
    }
}

/// Separa los mensajes que llegaron juntos en una lectura.
pub fn separar(datos: &[u8]) -> Vec<Recibido<'_>> {
    let mut lista = Vec::new();
    let mut resto = datos;
    while resto.len() >= 16 {
        let largo = u32::from_ne_bytes(resto[0..4].try_into().unwrap()) as usize;
        if largo < 16 || largo > resto.len() {
            break;
        }
        lista.push(Recibido { tipo: u16::from_ne_bytes([resto[4], resto[5]]), secuencia: u32::from_ne_bytes(resto[8..12].try_into().unwrap()), cuerpo: &resto[16..largo] });
        resto = &resto[(largo + relleno(largo)).min(resto.len())..];
    }
    lista
}

/// Lo que contesta el kernel al preguntar por una familia: su número y sus grupos de avisos.
pub fn leer_familia(atributos_de_la_respuesta: &[u8]) -> Option<(u16, Vec<(String, u32)>)> {
    let id = a_u16(atributo(atributos_de_la_respuesta, CTRL_ATTR_FAMILY_ID)?)?;
    let mut grupos = Vec::new();
    if let Some(lista) = atributo(atributos_de_la_respuesta, CTRL_ATTR_MCAST_GROUPS) {
        for (_, grupo) in atributos(lista) {
            if let (Some(nombre), Some(numero)) = (atributo(grupo, CTRL_ATTR_MCAST_GRP_NAME), atributo(grupo, CTRL_ATTR_MCAST_GRP_ID).and_then(a_u32)) {
                grupos.push((a_texto(nombre), numero));
            }
        }
    }
    Some((id, grupos))
}

/// El error de un pedido que el kernel rechazó.
pub fn rechazo(numero: i32) -> io::Error {
    io::Error::from_raw_os_error(-numero)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub use enchufe::Enchufe;

#[cfg(any(target_os = "linux", target_os = "android"))]
mod enchufe {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::time::{Duration, Instant};

    /// Un enchufe de netlink genérico.
    pub struct Enchufe {
        fd: OwnedFd,
        secuencia: u32,
    }

    impl Enchufe {
        pub fn abrir() -> io::Result<Enchufe> {
            let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_GENERIC) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            let mut direccion: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
            direccion.nl_family = libc::AF_NETLINK as u16;
            if unsafe { libc::bind(fd.as_raw_fd(), &direccion as *const _ as *const libc::sockaddr, std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t) } != 0 {
                return Err(io::Error::last_os_error());
            }
            // Las listas de redes son grandes: que no se pierdan por falta de espacio.
            let tamano: libc::c_int = 512 * 1024;
            unsafe { libc::setsockopt(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_RCVBUF, &tamano as *const _ as *const libc::c_void, 4) };
            Ok(Enchufe { fd, secuencia: 1 })
        }

        pub fn fd(&self) -> i32 {
            self.fd.as_raw_fd()
        }

        /// Empieza a recibir los avisos de un grupo.
        pub fn suscribir(&self, grupo: u32) -> io::Result<()> {
            let r = unsafe { libc::setsockopt(self.fd.as_raw_fd(), libc::SOL_NETLINK, libc::NETLINK_ADD_MEMBERSHIP, &grupo as *const _ as *const libc::c_void, 4) };
            if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }

        fn mandar(&self, mensaje: &[u8]) -> io::Result<()> {
            let r = unsafe { libc::send(self.fd.as_raw_fd(), mensaje.as_ptr() as *const libc::c_void, mensaje.len(), 0) };
            if r < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }

        /// Lee lo que haya llegado, esperando hasta `espera`. Vacío si no llegó nada.
        pub fn recibir(&self, espera: Duration) -> io::Result<Vec<u8>> {
            let mut p = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let r = unsafe { libc::poll(&mut p, 1, espera.as_millis().min(i32::MAX as u128) as i32) };
            if r < 0 {
                let e = io::Error::last_os_error();
                return if e.kind() == io::ErrorKind::Interrupted { Ok(Vec::new()) } else { Err(e) };
            }
            if r == 0 {
                return Ok(Vec::new());
            }
            let mut buf = vec![0u8; 64 * 1024];
            let n = unsafe { libc::recv(self.fd.as_raw_fd(), buf.as_mut_ptr() as *mut libc::c_void, buf.len(), libc::MSG_DONTWAIT) };
            if n < 0 {
                let e = io::Error::last_os_error();
                // «Sin espacio»: se perdieron avisos. No es un error del pedido en curso.
                return if matches!(e.raw_os_error(), Some(libc::EAGAIN | libc::ENOBUFS)) { Ok(Vec::new()) } else { Err(e) };
            }
            buf.truncate(n as usize);
            Ok(buf)
        }

        /// Hace un pedido y junta lo que el kernel conteste: orden y atributos de cada mensaje.
        /// `lista`: el pedido es de los que contestan con muchos mensajes (una lista).
        pub fn pedir(&mut self, familia: u16, orden: u8, atributos: &Atributos, lista: bool) -> io::Result<Vec<(u8, Vec<u8>)>> {
            self.secuencia = self.secuencia.wrapping_add(1).max(1);
            let secuencia = self.secuencia;
            let banderas = NLM_F_REQUEST | if lista { NLM_F_DUMP } else { NLM_F_ACK };
            self.mandar(&armar(familia, banderas, secuencia, orden, atributos))?;
            let mut respuestas = Vec::new();
            let hasta = Instant::now() + Duration::from_secs(5);
            loop {
                let ahora = Instant::now();
                if ahora >= hasta {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "el kernel no contestó"));
                }
                let datos = self.recibir(hasta - ahora)?;
                for m in separar(&datos) {
                    if m.secuencia != secuencia {
                        continue;
                    }
                    match (m.error(), m.tipo) {
                        (Some(0), _) => return Ok(respuestas),
                        (Some(e), _) => return Err(rechazo(e)),
                        (None, NLMSG_DONE) => return Ok(respuestas),
                        _ => {
                            if let Some((o, a)) = m.generico() {
                                respuestas.push((o, a.to_vec()));
                            }
                        }
                    }
                }
            }
        }

        /// Pregunta por una familia: su número y sus grupos de avisos.
        pub fn familia(&mut self, nombre: &str) -> io::Result<(u16, Vec<(String, u32)>)> {
            let respuestas = self.pedir(GENL_ID_CTRL, CTRL_CMD_GETFAMILY, &Atributos::nuevo().texto(CTRL_ATTR_FAMILY_NAME, nombre), false)?;
            respuestas.iter().find_map(|(_, a)| leer_familia(a)).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("el kernel no tiene «{nombre}»")))
        }
    }
}
