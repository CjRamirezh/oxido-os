//! La interfaz de red del kernel (`wlan0`): encenderla y apagarla, leer su dirección física y
//! ponerle dirección de internet. Son las órdenes clásicas de Linux sobre un enchufe cualquiera
//! (las mismas que usa `ifconfig`).

use std::ffi::CString;
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;

const SIOCADDRT: libc::c_ulong = 0x890b;
const SIOCGIFFLAGS: libc::c_ulong = 0x8913;
const SIOCSIFFLAGS: libc::c_ulong = 0x8914;
const SIOCSIFADDR: libc::c_ulong = 0x8916;
const SIOCSIFBRDADDR: libc::c_ulong = 0x891a;
const SIOCSIFNETMASK: libc::c_ulong = 0x891c;
const SIOCSIFHWADDR: libc::c_ulong = 0x8924;
const SIOCGIFHWADDR: libc::c_ulong = 0x8927;
const SIOCGIFINDEX: libc::c_ulong = 0x8933;

fn error(que: &str) -> io::Error {
    let e = io::Error::last_os_error();
    io::Error::new(e.kind(), format!("{que}: {e}"))
}

/// Un enchufe cualquiera sobre el que dar las órdenes.
fn enchufe() -> io::Result<OwnedFd> {
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 { Err(error("abrir un enchufe de red")) } else { Ok(unsafe { OwnedFd::from_raw_fd(fd) }) }
}

fn pedido(nombre: &str) -> io::Result<libc::ifreq> {
    let mut p: libc::ifreq = unsafe { std::mem::zeroed() };
    let bytes = nombre.as_bytes();
    if bytes.is_empty() || bytes.len() >= p.ifr_name.len() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("«{nombre}» no es un nombre de interfaz")));
    }
    for (d, o) in p.ifr_name.iter_mut().zip(bytes) {
        *d = *o as libc::c_char;
    }
    Ok(p)
}

/// El número con que el kernel conoce a la interfaz.
pub fn indice(nombre: &str) -> io::Result<u32> {
    let (s, mut p) = (enchufe()?, pedido(nombre)?);
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCGIFINDEX as _, &mut p) } != 0 {
        return Err(error(&format!("el kernel no tiene la interfaz «{nombre}»")));
    }
    Ok(unsafe { p.ifr_ifru.ifru_ifindex } as u32)
}

/// ¿Está encendida?
pub fn encendida(nombre: &str) -> io::Result<bool> {
    let (s, mut p) = (enchufe()?, pedido(nombre)?);
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCGIFFLAGS as _, &mut p) } != 0 {
        return Err(error("leer el estado de la interfaz"));
    }
    Ok(unsafe { p.ifr_ifru.ifru_flags } & libc::IFF_UP as libc::c_short != 0)
}

fn encender_aqui(s: &OwnedFd, nombre: &str, si: bool) -> io::Result<()> {
    let mut p = pedido(nombre)?;
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCGIFFLAGS as _, &mut p) } != 0 {
        return Err(error("leer el estado de la interfaz"));
    }
    let antes = unsafe { p.ifr_ifru.ifru_flags };
    let despues = if si { antes | libc::IFF_UP as libc::c_short } else { antes & !(libc::IFF_UP as libc::c_short) };
    if despues == antes {
        return Ok(());
    }
    p.ifr_ifru.ifru_flags = despues;
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCSIFFLAGS as _, &mut p) } != 0 {
        return Err(error(if si { "encender la interfaz" } else { "apagar la interfaz" }));
    }
    Ok(())
}

/// Enciende o apaga la interfaz.
///
/// `vendor`: al encenderla, hay controladores (el de Samsung) que cargan el firmware y los
/// ajustes del chip desde rutas fijas pensadas para Android (`/vendor/etc/wifi/…`), y las
/// resuelven para el programa que da la orden. Si se dice dónde está montada la partición del
/// fabricante, la orden se da desde un hilo que vive un instante en una raíz propia donde
/// `/vendor` es esa carpeta (lo mismo que hace el Bluetooth al abrir su chip).
pub fn encender(nombre: &str, si: bool, vendor: Option<&Path>) -> io::Result<()> {
    let s = enchufe()?;
    let Some(vendor) = vendor.filter(|_| si) else { return encender_aqui(&s, nombre, si) };
    let raiz = Path::new("/tmp/wifi-raiz");
    for c in ["system", "vendor"] {
        std::fs::create_dir_all(raiz.join(c))?;
    }
    let c = |p: &Path| CString::new(p.as_os_str().as_encoded_bytes()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e));
    let (origen, montaje, raiz_c) = (c(vendor)?, c(&raiz.join("vendor"))?, c(raiz)?);
    // Queda montada de una vez para otra: si ya lo está, no se monta encima.
    if !raiz.join("vendor/etc").exists() && unsafe { libc::mount(origen.as_ptr(), montaje.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()) } != 0 {
        return Err(error("mostrarle el firmware al controlador"));
    }
    let nombre = nombre.to_string();
    let hilo = std::thread::Builder::new().name("wifi-encender".into()).spawn(move || -> io::Result<()> {
        // La raíz se comparte entre todos los hilos: primero, una propia para este.
        if unsafe { libc::unshare(libc::CLONE_FS) != 0 || libc::chroot(raiz_c.as_ptr()) != 0 || libc::chdir(c"/".as_ptr()) != 0 } {
            return Err(error("preparar la raíz del firmware"));
        }
        encender_aqui(&s, &nombre, true)
    })?;
    hilo.join().map_err(|_| io::Error::other("el hilo que enciende la interfaz falló"))?
}

/// Le pide al kernel que se cuide en la red, antes de conectarse a ninguna. Son ajustes suyos
/// (`/proc/sys/net`); los que este kernel no tenga, se saltan.
///
/// Ningún programa de Óxido OS escucha en la red, así que desde afuera solo se le puede hablar
/// al kernel. Con esto contesta lo menos posible y no se deja redirigir:
/// - sin IPv6 (el kernel armaría solo direcciones con la dirección física adentro);
/// - no contesta «ping», ni a preguntas de direcciones (ARP) que no sean por la suya;
/// - no acepta que otro equipo le cambie por dónde salir (redirecciones) ni rutas impuestas;
/// - descarta lo que llega con un remitente que no podría venir por esa interfaz;
/// - no reenvía paquetes de otros, y no delata hace cuánto está encendido.
pub fn endurecer(nombre: &str) {
    let ajustes: [(&str, &str); 6] = [("net/ipv4/icmp_echo_ignore_all", "1"), ("net/ipv4/icmp_echo_ignore_broadcasts", "1"), ("net/ipv4/icmp_ignore_bogus_error_responses", "1"), ("net/ipv4/ip_forward", "0"), ("net/ipv4/tcp_timestamps", "0"), ("net/ipv4/tcp_syncookies", "1")];
    for (ajuste, valor) in ajustes {
        let _ = std::fs::write(format!("/proc/sys/{ajuste}"), valor);
    }
    for cual in ["all", "default", nombre] {
        for (ajuste, valor) in [("accept_redirects", "0"), ("secure_redirects", "0"), ("send_redirects", "0"), ("accept_source_route", "0"), ("rp_filter", "1"), ("arp_ignore", "1"), ("arp_announce", "2")] {
            let _ = std::fs::write(format!("/proc/sys/net/ipv4/conf/{cual}/{ajuste}"), valor);
        }
        let _ = std::fs::write(format!("/proc/sys/net/ipv6/conf/{cual}/disable_ipv6"), "1");
    }
}

/// La dirección física (MAC) de la interfaz.
pub fn direccion_fisica(nombre: &str) -> io::Result<[u8; 6]> {
    let (s, mut p) = (enchufe()?, pedido(nombre)?);
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCGIFHWADDR as _, &mut p) } != 0 {
        return Err(error("leer la dirección física"));
    }
    let datos = unsafe { p.ifr_ifru.ifru_hwaddr.sa_data };
    Ok(std::array::from_fn(|i| datos[i] as u8))
}

/// Le cambia a la interfaz su dirección física. Solo con la interfaz apagada.
pub fn poner_direccion_fisica(nombre: &str, fisica: &[u8; 6]) -> io::Result<()> {
    let (s, mut p) = (enchufe()?, pedido(nombre)?);
    let mut d: libc::sockaddr = unsafe { std::mem::zeroed() };
    d.sa_family = 1; // una dirección de tipo Ethernet
    for (destino, origen) in d.sa_data.iter_mut().zip(fisica) {
        *destino = *origen as libc::c_char;
    }
    p.ifr_ifru.ifru_hwaddr = d;
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCSIFHWADDR as _, &mut p) } != 0 {
        return Err(error("cambiar la dirección física"));
    }
    Ok(())
}

fn direccion(ip: Ipv4Addr) -> libc::sockaddr {
    let d = libc::sockaddr_in { sin_family: libc::AF_INET as libc::sa_family_t, sin_port: 0, sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(ip.octets()) }, sin_zero: [0; 8] };
    unsafe { std::mem::transmute::<libc::sockaddr_in, libc::sockaddr>(d) }
}

/// Le pone a la interfaz su dirección de internet y su máscara. Con `0.0.0.0` se la quita.
pub fn poner_direccion(nombre: &str, ip: Ipv4Addr, mascara: Ipv4Addr) -> io::Result<()> {
    let s = enchufe()?;
    let mut p = pedido(nombre)?;
    p.ifr_ifru.ifru_addr = direccion(ip);
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCSIFADDR as _, &mut p) } != 0 {
        return Err(error("poner la dirección"));
    }
    if ip.is_unspecified() {
        return Ok(());
    }
    let mut p = pedido(nombre)?;
    p.ifr_ifru.ifru_netmask = direccion(mascara);
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCSIFNETMASK as _, &mut p) } != 0 {
        return Err(error("poner la máscara"));
    }
    let difusion = Ipv4Addr::from(u32::from(ip) | !u32::from(mascara));
    let mut p = pedido(nombre)?;
    p.ifr_ifru.ifru_broadaddr = direccion(difusion);
    unsafe { libc::ioctl(s.as_raw_fd(), SIOCSIFBRDADDR as _, &mut p) };
    Ok(())
}

/// `struct rtentry` del kernel (la biblioteca de C de Android no la trae).
#[repr(C)]
struct Ruta {
    rt_pad1: libc::c_ulong,
    rt_dst: libc::sockaddr,
    rt_gateway: libc::sockaddr,
    rt_genmask: libc::sockaddr,
    rt_flags: libc::c_ushort,
    rt_pad2: libc::c_short,
    rt_pad3: libc::c_ulong,
    rt_pad4: *mut libc::c_void,
    rt_metric: libc::c_short,
    rt_dev: *mut libc::c_char,
    rt_mtu: libc::c_ulong,
    rt_window: libc::c_ulong,
    rt_irtt: libc::c_ushort,
}
const RTF_UP: libc::c_ushort = 1;
const RTF_GATEWAY: libc::c_ushort = 2;

/// Deja dicho por dónde se sale a internet: todo lo que no sea de la red local va a esa puerta.
pub fn poner_salida(nombre: &str, puerta: Ipv4Addr) -> io::Result<()> {
    let s = enchufe()?;
    let dispositivo = CString::new(nombre).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let mut ruta: Ruta = unsafe { std::mem::zeroed() };
    ruta.rt_dst = direccion(Ipv4Addr::UNSPECIFIED);
    ruta.rt_genmask = direccion(Ipv4Addr::UNSPECIFIED);
    ruta.rt_gateway = direccion(puerta);
    ruta.rt_flags = RTF_UP | RTF_GATEWAY;
    ruta.rt_dev = dispositivo.as_ptr() as *mut libc::c_char;
    if unsafe { libc::ioctl(s.as_raw_fd(), SIOCADDRT as _, &ruta) } != 0 {
        let e = io::Error::last_os_error();
        // «Ya existe»: quedó de antes.
        if e.raw_os_error() != Some(libc::EEXIST) {
            return Err(io::Error::new(e.kind(), format!("poner la salida a internet: {e}")));
        }
    }
    Ok(())
}
