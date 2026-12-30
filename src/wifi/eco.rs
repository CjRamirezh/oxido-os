//! El «ping»: preguntarle a otro equipo de la red si está ahí, y medir cuánto tarda en
//! contestar. Sirve para comprobar que una conexión recién hecha de verdad lleva y trae
//! paquetes. Es un mensaje ICMP de eco: se manda con un número, y el otro lo devuelve igual.

use std::net::Ipv4Addr;

/// La suma de comprobación de internet (RFC 1071).
fn suma(datos: &[u8]) -> u16 {
    let mut total = 0u32;
    for par in datos.chunks(2) {
        total += u16::from_be_bytes([par[0], *par.get(1).unwrap_or(&0)]) as u32;
    }
    while total > 0xffff {
        total = (total & 0xffff) + (total >> 16);
    }
    !(total as u16)
}

/// Arma un pedido de eco con ese identificador y ese número de orden.
pub fn pedido(identificador: u16, numero: u16) -> Vec<u8> {
    let mut m = vec![8, 0, 0, 0];
    m.extend_from_slice(&identificador.to_be_bytes());
    m.extend_from_slice(&numero.to_be_bytes());
    m.extend_from_slice(b"Oxido OS: eco de prueba del wifi");
    let s = suma(&m);
    m[2..4].copy_from_slice(&s.to_be_bytes());
    m
}

/// ¿Es este paquete de IP la respuesta a ese pedido? Devuelve quién contestó.
pub fn es_respuesta(paquete: &[u8], identificador: u16, numero: u16) -> Option<Ipv4Addr> {
    let cabecera = (*paquete.first()? & 0x0f) as usize * 4;
    if paquete[0] >> 4 != 4 || cabecera < 20 || paquete.len() < cabecera + 8 || paquete[9] != 1 {
        return None;
    }
    let m = &paquete[cabecera..];
    // Tipo 0 = respuesta de eco.
    if m[0] != 0 || m[4..6] != identificador.to_be_bytes() || m[6..8] != numero.to_be_bytes() || suma(m) != 0 {
        return None;
    }
    Some(Ipv4Addr::new(paquete[12], paquete[13], paquete[14], paquete[15]))
}

/// Manda un eco a `destino` por esa interfaz y espera la respuesta hasta `espera`. Devuelve
/// cuánto tardó. (Necesita ser el sistema: usa un enchufe crudo.)
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn probar(interfaz: &str, destino: Ipv4Addr, espera: std::time::Duration) -> std::io::Result<std::time::Duration> {
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::IPPROTO_ICMP) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // Solo por el Wi-Fi.
    let nombre = std::ffi::CString::new(interfaz).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    if unsafe { libc::setsockopt(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_BINDTODEVICE, nombre.as_ptr() as *const libc::c_void, nombre.as_bytes_with_nul().len() as libc::socklen_t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let (identificador, numero) = (std::process::id() as u16 ^ 0x4f58, 1u16);
    let m = pedido(identificador, numero);
    let d = libc::sockaddr_in { sin_family: libc::AF_INET as libc::sa_family_t, sin_port: 0, sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(destino.octets()) }, sin_zero: [0; 8] };
    let inicio = std::time::Instant::now();
    if unsafe { libc::sendto(fd.as_raw_fd(), m.as_ptr() as *const libc::c_void, m.len(), 0, &d as *const _ as *const libc::sockaddr, std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t) } < 0 {
        return Err(io::Error::last_os_error());
    }
    loop {
        let falta = espera.saturating_sub(inicio.elapsed());
        if falta.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "nadie contestó"));
        }
        let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, falta.as_millis() as i32) } <= 0 {
            continue;
        }
        let mut buf = [0u8; 1500];
        let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr() as *mut libc::c_void, buf.len(), libc::MSG_DONTWAIT) };
        if n > 0 && es_respuesta(&buf[..n as usize], identificador, numero) == Some(destino) {
            return Ok(inicio.elapsed());
        }
    }
}
