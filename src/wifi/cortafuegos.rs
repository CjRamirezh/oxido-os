//! El cortafuegos: decirle al kernel que descarte todo lo que llegue por la red sin que el equipo
//! lo haya pedido.
//!
//! Ningún programa de Óxido OS escucha en la red, así que nada de lo que llega sin pedirlo tiene
//! a quién ir. Aun así, sin esto el kernel se da el trabajo de mirarlo y de contestar «aquí no
//! hay nadie», y cada cosa que el kernel mira es un lugar donde podría tener un error. Con esto,
//! lo que nadie pidió se bota apenas entra, sin contestar: desde afuera, el equipo no dice nada.
//!
//! Las reglas son las de siempre para un equipo que solo sale (la tabla `filter` de iptables):
//!
//! - lo que entra: se acepta lo del propio equipo (la interfaz `lo`) y lo que es respuesta a algo
//!   que el equipo mandó (el kernel lleva la cuenta de sus conversaciones); lo demás se descarta;
//! - lo que pasa de largo hacia otros: se descarta (el equipo no reenvía);
//! - lo que sale: se deja.
//!
//! No hay programa `iptables` aquí: la tabla se arma en memoria, con el formato que el kernel
//! espera, y se le entrega por un enchufe. Armarla no lee ni escribe nada, y se prueba aparte.
//!
//! Pedir dirección (DHCP) y acordar las claves no pasan por estas reglas: van por enchufes de
//! paquetes, que el kernel atiende antes.

const ENTRADA: usize = 112;
const ACEPTAR: i32 = -2; // −NF_ACCEPT − 1
const DESCARTAR: i32 = -1; // −NF_DROP − 1
/// «Es respuesta a algo que salió de aquí», o está ligado a eso (un aviso de error, por ejemplo).
const ESTABLECIDA_O_LIGADA: u32 = 0x2 | 0x4;

fn alinear(v: &mut Vec<u8>) {
    v.resize(v.len().next_multiple_of(8), 0);
}

/// Una regla: de qué interfaz viene (o de cualquiera), una condición extra (nombre de la
/// extensión del kernel y sus datos) y qué se hace con el paquete.
fn regla(viene_por: Option<&str>, condicion: Option<(&str, &[u8])>, veredicto: i32) -> Vec<u8> {
    let mut r = vec![0u8; ENTRADA];
    if let Some(interfaz) = viene_por {
        // El nombre y, al lado, qué bytes suyos se comparan (todos, con el cero final).
        r[16..16 + interfaz.len()].copy_from_slice(interfaz.as_bytes());
        r[48..48 + interfaz.len() + 1].fill(0xff);
    }
    if let Some((nombre, datos)) = condicion {
        let inicio = r.len();
        r.resize(inicio + 32, 0);
        r[inicio + 2..inicio + 2 + nombre.len()].copy_from_slice(nombre.as_bytes());
        r.extend_from_slice(datos);
        alinear(&mut r);
        let largo = (r.len() - inicio) as u16;
        r[inicio..inicio + 2].copy_from_slice(&largo.to_ne_bytes());
    }
    let destino = r.len();
    // El destino corriente (sin nombre): aceptar o descartar.
    r.resize(destino + 32, 0);
    r[destino..destino + 2].copy_from_slice(&40u16.to_ne_bytes());
    r.extend_from_slice(&veredicto.to_ne_bytes());
    alinear(&mut r);
    let total = r.len() as u16;
    r[88..90].copy_from_slice(&(destino as u16).to_ne_bytes());
    r[90..92].copy_from_slice(&total.to_ne_bytes());
    r
}

/// La marca con que termina toda tabla.
fn final_de_tabla() -> Vec<u8> {
    let mut r = vec![0u8; ENTRADA + 64];
    r[ENTRADA..ENTRADA + 2].copy_from_slice(&64u16.to_ne_bytes());
    r[ENTRADA + 2..ENTRADA + 7].copy_from_slice(b"ERROR");
    r[ENTRADA + 32..ENTRADA + 37].copy_from_slice(b"ERROR");
    r[88..90].copy_from_slice(&(ENTRADA as u16).to_ne_bytes());
    r[90..92].copy_from_slice(&((ENTRADA + 64) as u16).to_ne_bytes());
    r
}

/// La tabla entera, lista para entregársela al kernel. `anteriores`: cuántas reglas tiene la
/// tabla que hay ahora (el kernel devuelve sus contadores, y hay que decirle cuántos son);
/// `contadores`: dónde dejarlos.
pub fn tabla(anteriores: u32, contadores: u64) -> Vec<u8> {
    let reglas = [
        // Lo que entra.
        regla(Some("lo"), None, ACEPTAR),
        regla(None, Some(("state", &ESTABLECIDA_O_LIGADA.to_ne_bytes())), ACEPTAR),
        regla(None, None, DESCARTAR),
        // Lo que pasa de largo.
        regla(None, None, DESCARTAR),
        // Lo que sale.
        regla(None, None, ACEPTAR),
        final_de_tabla(),
    ];
    let donde: Vec<u32> = reglas.iter().scan(0u32, |suma, r| Some(std::mem::replace(suma, *suma + r.len() as u32))).collect();
    let cuerpo = reglas.concat();
    let mut t = vec![0u8; 96];
    t[..6].copy_from_slice(b"filter");
    let mut poner = |en: usize, valor: u32| t[en..en + 4].copy_from_slice(&valor.to_ne_bytes());
    poner(32, 0b1110); // las tres cadenas: lo que entra, lo que pasa y lo que sale
    poner(36, reglas.len() as u32);
    poner(40, cuerpo.len() as u32);
    // Dónde empieza cada cadena y cuál es su regla final (la que decide si nada más calzó).
    for (cadena, primera, ultima) in [(1usize, donde[0], donde[2]), (2, donde[3], donde[3]), (3, donde[4], donde[4])] {
        poner(44 + cadena * 4, primera);
        poner(64 + cadena * 4, ultima);
    }
    poner(84, anteriores);
    t[88..96].copy_from_slice(&contadores.to_ne_bytes());
    t.extend_from_slice(&cuerpo);
    t
}

/// Cuántas reglas tiene la tabla, según lo que contesta el kernel al preguntar por ella.
pub fn cuantas_reglas(informe: &[u8]) -> Option<u32> {
    Some(u32::from_ne_bytes(informe.get(76..80)?.try_into().ok()?))
}

/// Le entrega la tabla al kernel. Devuelve cuántas reglas había antes.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn poner() -> std::io::Result<u32> {
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    const IPT_SO_SET_REPLACE: libc::c_int = 64;
    const IPT_SO_GET_INFO: libc::c_int = 64;
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::IPPROTO_RAW) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // Cómo es la tabla que hay ahora.
    let mut informe = [0u8; 84];
    informe[..6].copy_from_slice(b"filter");
    let mut largo = informe.len() as libc::socklen_t;
    if unsafe { libc::getsockopt(fd.as_raw_fd(), libc::IPPROTO_IP, IPT_SO_GET_INFO, informe.as_mut_ptr() as *mut libc::c_void, &mut largo) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let anteriores = cuantas_reglas(&informe).unwrap_or(0);
    let mut contadores = vec![0u8; anteriores as usize * 16];
    let t = tabla(anteriores, contadores.as_mut_ptr() as u64);
    if unsafe { libc::setsockopt(fd.as_raw_fd(), libc::IPPROTO_IP, IPT_SO_SET_REPLACE, t.as_ptr() as *const libc::c_void, t.len() as libc::socklen_t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(anteriores)
}
