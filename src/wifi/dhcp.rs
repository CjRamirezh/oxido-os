//! DHCP: pedirle a la red una dirección de internet. Es una conversación corta —«¿hay alguien?»,
//! «te ofrezco esta», «la quiero», «es tuya»— que el equipo tiene que sostener antes de tener
//! dirección, así que arma él mismo los paquetes completos (cabeceras de IP y UDP incluidas).
//!
//! Aquí solo se arman y se leen paquetes; quien los manda y recibe es `hilo.rs`.
//!
//! De sí mismo el equipo dice lo mínimo: su dirección física y nada más. No manda su nombre ni
//! qué sistema es (lo que recomienda el RFC 7844 para no dejar rastro).

use std::net::Ipv4Addr;

const DESCUBRIR: u8 = 1;
const OFERTA: u8 = 2;
const PEDIR: u8 = 3;
const ACEPTADA: u8 = 5;
const RECHAZADA: u8 = 6;
const GALLETA: [u8; 4] = [99, 130, 83, 99];

/// Lo que la red entrega junto con la dirección.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Concesion {
    pub ip: Ipv4Addr,
    pub mascara: Ipv4Addr,
    /// Por dónde se sale a internet.
    pub puerta: Option<Ipv4Addr>,
    /// A quién preguntarle por los nombres.
    pub dns: Vec<Ipv4Addr>,
    /// Quién la entregó.
    pub servidor: Ipv4Addr,
    /// Por cuántos segundos vale.
    pub duracion: u32,
}

/// Lo que contestó la red.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Respuesta {
    Oferta(Concesion),
    Aceptada(Concesion),
    Rechazada,
}

fn base(tipo: u8, sesion: u32, fisica: &[u8; 6], propia: Ipv4Addr) -> Vec<u8> {
    let mut p = vec![0u8; 236];
    p[0] = 1; // pedido
    p[1] = 1; // red de tipo Ethernet
    p[2] = 6; // largo de la dirección física
    p[4..8].copy_from_slice(&sesion.to_be_bytes());
    p[12..16].copy_from_slice(&propia.octets());
    p[28..34].copy_from_slice(fisica);
    p.extend_from_slice(&GALLETA);
    p.extend_from_slice(&[53, 1, tipo]);
    p
}

fn cerrar(mut p: Vec<u8>) -> Vec<u8> {
    // Qué se pide saber: máscara, puerta, servidores de nombres, duración.
    p.extend_from_slice(&[55, 4, 1, 3, 6, 51]);
    p.push(255);
    // Hay redes que botan los pedidos más cortos que los del protocolo antiguo (300 bytes).
    if p.len() < 300 {
        p.resize(300, 0);
    }
    p
}

/// «¿Hay alguien que reparta direcciones?»
pub fn descubrir(sesion: u32, fisica: &[u8; 6]) -> Vec<u8> {
    cerrar(base(DESCUBRIR, sesion, fisica, Ipv4Addr::UNSPECIFIED))
}

/// «Quiero la que me ofreciste.»
pub fn pedir(sesion: u32, fisica: &[u8; 6], oferta: &Concesion) -> Vec<u8> {
    let mut p = base(PEDIR, sesion, fisica, Ipv4Addr::UNSPECIFIED);
    p.extend_from_slice(&[50, 4]);
    p.extend_from_slice(&oferta.ip.octets());
    p.extend_from_slice(&[54, 4]);
    p.extend_from_slice(&oferta.servidor.octets());
    cerrar(p)
}

/// «Quiero seguir con la que tengo» (antes de que venza).
pub fn renovar(sesion: u32, fisica: &[u8; 6], actual: Ipv4Addr) -> Vec<u8> {
    cerrar(base(PEDIR, sesion, fisica, actual))
}

/// Lee lo que contestó la red. `None` si no es una respuesta para esta sesión y este equipo.
pub fn leer(p: &[u8], sesion: u32, fisica: &[u8; 6]) -> Option<Respuesta> {
    if p.len() < 240 || p[0] != 2 || p[4..8] != sesion.to_be_bytes() || p[28..34] != *fisica || p[236..240] != GALLETA {
        return None;
    }
    let ip4 = |b: &[u8]| Ipv4Addr::new(b[0], b[1], b[2], b[3]);
    let mut tipo = 0;
    let mut c = Concesion { ip: ip4(&p[16..20]), mascara: Ipv4Addr::UNSPECIFIED, puerta: None, dns: Vec::new(), servidor: Ipv4Addr::UNSPECIFIED, duracion: 0 };
    let mut resto = &p[240..];
    while let Some((&codigo, cola)) = resto.split_first() {
        match codigo {
            0 => {
                resto = cola;
                continue;
            }
            255 => break,
            _ => {}
        }
        let largo = *cola.first()? as usize;
        let valor = cola.get(1..1 + largo)?;
        resto = &cola[1 + largo..];
        match (codigo, largo) {
            (53, 1) => tipo = valor[0],
            (1, 4) => c.mascara = ip4(valor),
            (3, n) if n >= 4 => c.puerta = Some(ip4(valor)),
            (6, n) if n >= 4 => c.dns = valor.chunks_exact(4).map(ip4).collect(),
            (51, 4) => c.duracion = u32::from_be_bytes(valor.try_into().ok()?),
            (54, 4) => c.servidor = ip4(valor),
            _ => {}
        }
    }
    if tipo == RECHAZADA {
        return Some(Respuesta::Rechazada);
    }
    if c.ip.is_unspecified() || c.ip.is_broadcast() || c.ip.is_loopback() || c.ip.is_multicast() {
        return None;
    }
    if c.mascara.is_unspecified() {
        // Sin máscara: la que corresponde a la clase de la dirección (casi siempre /24).
        c.mascara = match c.ip.octets()[0] {
            0..=127 => Ipv4Addr::new(255, 0, 0, 0),
            128..=191 => Ipv4Addr::new(255, 255, 0, 0),
            _ => Ipv4Addr::new(255, 255, 255, 0),
        };
    }
    // Una puerta fuera de la red local no sirve para nada.
    c.puerta = c.puerta.filter(|g| u32::from(*g) & u32::from(c.mascara) == u32::from(c.ip) & u32::from(c.mascara) && *g != c.ip);
    match tipo {
        OFERTA => Some(Respuesta::Oferta(c)),
        ACEPTADA => Some(Respuesta::Aceptada(c)),
        _ => None,
    }
}

/// La suma de comprobación de internet (RFC 1071).
fn suma(partes: &[&[u8]]) -> u16 {
    let mut total = 0u32;
    for parte in partes {
        let mut pares = parte.chunks_exact(2);
        for par in &mut pares {
            total += u16::from_be_bytes([par[0], par[1]]) as u32;
        }
        if let [ultimo] = pares.remainder() {
            total += (*ultimo as u32) << 8;
        }
    }
    while total > 0xffff {
        total = (total & 0xffff) + (total >> 16);
    }
    !(total as u16)
}

/// Envuelve un pedido en sus cabeceras de IP y UDP: de «nadie» (0.0.0.0, puerto 68) a «todos»
/// (255.255.255.255, puerto 67), que es como habla quien todavía no tiene dirección.
pub fn envolver(pedido: &[u8]) -> Vec<u8> {
    let largo_udp = (8 + pedido.len()) as u16;
    let mut ip = [0u8; 20];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&(20 + largo_udp).to_be_bytes());
    ip[6] = 0x40; // no fragmentar
    ip[8] = 64; // saltos
    ip[9] = 17; // UDP
    ip[16..20].copy_from_slice(&[255; 4]);
    let s = suma(&[&ip]);
    ip[10..12].copy_from_slice(&s.to_be_bytes());
    let mut udp = [0u8; 8];
    udp[0..2].copy_from_slice(&68u16.to_be_bytes());
    udp[2..4].copy_from_slice(&67u16.to_be_bytes());
    udp[4..6].copy_from_slice(&largo_udp.to_be_bytes());
    // La suma de UDP cubre además las direcciones, el protocolo y el largo.
    let falsa = [&ip[12..20], &[0, 17][..], &largo_udp.to_be_bytes()[..]].concat();
    let s = match suma(&[&falsa, &udp, pedido]) {
        0 => 0xffff,
        s => s,
    };
    udp[6..8].copy_from_slice(&s.to_be_bytes());
    [&ip[..], &udp[..], pedido].concat()
}

/// De un paquete de IP recibido, lo que trae si es una respuesta de DHCP (UDP al puerto 68).
pub fn desenvolver(paquete: &[u8]) -> Option<&[u8]> {
    let cabecera = (*paquete.first()? & 0x0f) as usize * 4;
    if paquete[0] >> 4 != 4 || cabecera < 20 || paquete.len() < cabecera + 8 || paquete[9] != 17 {
        return None;
    }
    // Un trozo de un paquete partido no sirve.
    if u16::from_be_bytes([paquete[6], paquete[7]]) & 0x3fff != 0 {
        return None;
    }
    let total = (u16::from_be_bytes([paquete[2], paquete[3]]) as usize).min(paquete.len());
    let udp = paquete.get(cabecera..total)?;
    if u16::from_be_bytes([udp[0], udp[1]]) != 67 || u16::from_be_bytes([udp[2], udp[3]]) != 68 {
        return None;
    }
    let largo = (u16::from_be_bytes([udp[4], udp[5]]) as usize).min(udp.len());
    udp.get(8..largo)
}
