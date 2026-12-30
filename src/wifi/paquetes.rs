//! Un enchufe de paquetes: mandar y recibir, por una interfaz, los paquetes de un solo tipo
//! (los del acuerdo de claves, o los de internet mientras se pide dirección), sin pasar por la
//! red del kernel. El kernel pone y saca la cabecera de Ethernet.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

pub struct Paquetes {
    fd: OwnedFd,
    indice: u32,
    tipo: u16,
    /// Cuántos paquetes llegaron dirigidos a una dirección física que no es la de la interfaz.
    pub para_otro: std::cell::Cell<u32>,
}

impl Paquetes {
    /// `tipo`: el de los paquetes que interesan (EtherType), por ejemplo 0x0800 para IP.
    pub fn abrir(indice: u32, tipo: u16) -> io::Result<Paquetes> {
        let fd = unsafe { libc::socket(libc::AF_PACKET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, tipo.to_be() as libc::c_int) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let p = Paquetes { fd: unsafe { OwnedFd::from_raw_fd(fd) }, indice, tipo, para_otro: std::cell::Cell::new(0) };
        let d = p.direccion(&[0; 6]);
        if unsafe { libc::bind(p.fd(), &d as *const _ as *const libc::sockaddr, std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(p)
    }

    pub fn fd(&self) -> i32 {
        self.fd.as_raw_fd()
    }

    fn direccion(&self, fisica: &[u8; 6]) -> libc::sockaddr_ll {
        let mut d: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
        d.sll_family = libc::AF_PACKET as u16;
        d.sll_protocol = self.tipo.to_be();
        d.sll_ifindex = self.indice as i32;
        d.sll_halen = 6;
        d.sll_addr[..6].copy_from_slice(fisica);
        d
    }

    /// Manda un paquete a esa dirección física (`ff:ff:ff:ff:ff:ff` = a todos).
    pub fn mandar(&self, destino: &[u8; 6], datos: &[u8]) -> io::Result<()> {
        let d = self.direccion(destino);
        let r = unsafe { libc::sendto(self.fd(), datos.as_ptr() as *const libc::c_void, datos.len(), 0, &d as *const _ as *const libc::sockaddr, std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t) };
        if r < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// El próximo paquete que haya llegado: quién lo mandó y qué trae. `None` si no hay.
    pub fn recibir(&self) -> Option<([u8; 6], Vec<u8>)> {
        loop {
            let mut buf = vec![0u8; 2048];
            let mut d: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
            let mut largo = std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t;
            let n = unsafe { libc::recvfrom(self.fd(), buf.as_mut_ptr() as *mut libc::c_void, buf.len(), libc::MSG_DONTWAIT, &mut d as *mut _ as *mut libc::sockaddr, &mut largo) };
            if n < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return None;
            }
            // Lo que mandó este mismo equipo también pasa por aquí: no interesa.
            // (PACKET_OUTGOING = 4; la biblioteca de C de Android no trae el nombre.)
            if d.sll_pkttype == 4 {
                continue;
            }
            // (PACKET_OTHERHOST = 3.)
            if d.sll_pkttype == 3 {
                self.para_otro.set(self.para_otro.get() + 1);
            }
            buf.truncate(n as usize);
            let mut origen = [0u8; 6];
            origen.copy_from_slice(&d.sll_addr[..6]);
            return Some((origen, buf));
        }
    }
}
