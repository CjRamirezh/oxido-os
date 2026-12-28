//! nl80211: la parte del kernel que maneja el Wi-Fi. Se le habla por netlink: buscar redes,
//! leer las que encontró, conectarse, entregarle las claves.
//!
//! Los números de órdenes y atributos son los de `linux/nl80211.h` (no cambian entre versiones
//! del kernel: los nuevos se agregan al final).

use super::netlink::{a_u16, a_u32, atributo, Atributos};

pub const CMD_NEW_KEY: u8 = 11;
pub const CMD_GET_INTERFACE: u8 = 5;
pub const CMD_GET_STATION: u8 = 17;
pub const CMD_SET_STATION: u8 = 18;
pub const CMD_GET_SCAN: u8 = 32;
pub const CMD_TRIGGER_SCAN: u8 = 33;
pub const CMD_NEW_SCAN_RESULTS: u8 = 34;
pub const CMD_SCAN_ABORTED: u8 = 35;
pub const CMD_CONNECT: u8 = 46;
pub const CMD_ROAM: u8 = 47;
pub const CMD_DISCONNECT: u8 = 48;

pub const ATTR_IFINDEX: u16 = 3;
pub const ATTR_IFNAME: u16 = 4;
pub const ATTR_MAC: u16 = 6;
pub const ATTR_STA_INFO: u16 = 21;
pub const ATTR_WIPHY_FREQ: u16 = 38;
pub const ATTR_IE: u16 = 42;
pub const ATTR_SCAN_SSIDS: u16 = 45;
pub const ATTR_BSS: u16 = 47;
pub const ATTR_SSID: u16 = 52;
pub const ATTR_AUTH_TYPE: u16 = 53;
pub const ATTR_REASON_CODE: u16 = 54;
pub const ATTR_STA_FLAGS2: u16 = 67;
pub const ATTR_CONTROL_PORT: u16 = 68;
pub const ATTR_PRIVACY: u16 = 70;
pub const ATTR_DISCONNECTED_BY_AP: u16 = 71;
pub const ATTR_STATUS_CODE: u16 = 72;
pub const ATTR_CIPHER_SUITES_PAIRWISE: u16 = 73;
pub const ATTR_CIPHER_SUITE_GROUP: u16 = 74;
pub const ATTR_WPA_VERSIONS: u16 = 75;
pub const ATTR_AKM_SUITES: u16 = 76;
pub const ATTR_REQ_IE: u16 = 77;
pub const ATTR_KEY: u16 = 80;
pub const ATTR_TIMED_OUT: u16 = 65;

const BSS_BSSID: u16 = 1;
const BSS_FREQUENCY: u16 = 2;
const BSS_CAPABILITY: u16 = 5;
const BSS_INFORMATION_ELEMENTS: u16 = 6;
const BSS_SIGNAL_MBM: u16 = 7;
const BSS_SIGNAL_UNSPEC: u16 = 8;
const BSS_STATUS: u16 = 9;
const BSS_SEEN_MS_AGO: u16 = 10;
const BSS_BEACON_IES: u16 = 11;

pub const KEY_DATA: u16 = 1;
pub const KEY_IDX: u16 = 2;
pub const KEY_CIPHER: u16 = 3;
pub const KEY_SEQ: u16 = 4;
pub const KEY_TYPE: u16 = 7;
pub const KEYTYPE_GROUP: u32 = 0;
pub const KEYTYPE_PAIRWISE: u32 = 1;

pub const STA_INFO_SIGNAL: u16 = 7;
pub const STA_INFO_TX_BITRATE: u16 = 8;
pub const RATE_INFO_BITRATE: u16 = 1;
pub const STA_FLAG_AUTHORIZED: u32 = 1;
pub const WPA_VERSION_2: u32 = 2;

/// Los cifrados y las maneras de acordar la clave, como los numera la norma (00-0F-AC:n).
pub const CIFRADO_TKIP: u32 = 0x000f_ac02;
pub const CIFRADO_CCMP: u32 = 0x000f_ac04;
pub const ACUERDO_8021X: u32 = 0x000f_ac01;
pub const ACUERDO_PSK: u32 = 0x000f_ac02;
pub const ACUERDO_PSK_SHA256: u32 = 0x000f_ac06;
pub const ACUERDO_SAE: u32 = 0x000f_ac08;

/// Qué pide una red para dejar entrar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seguridad {
    /// Sin clave: todo viaja sin cifrar.
    Abierta,
    /// WPA2 con una clave compartida (la de las casas): la que Óxido OS sabe hablar.
    Wpa2,
    /// WPA3 solamente (acuerdo SAE).
    Wpa3,
    /// La primera WPA (cifrado TKIP) o WEP: viejas y rotas.
    Antigua,
    /// Con usuario y clave por persona (la de empresas y universidades).
    Empresa,
}

impl Seguridad {
    pub fn nombre(self) -> &'static str {
        match self {
            Seguridad::Abierta => "abierta",
            Seguridad::Wpa2 => "WPA2",
            Seguridad::Wpa3 => "WPA3",
            Seguridad::Antigua => "WPA/WEP antigua",
            Seguridad::Empresa => "de empresa",
        }
    }

    pub fn nombre_en(self) -> &'static str {
        match self {
            Seguridad::Abierta => "open",
            Seguridad::Wpa2 => "WPA2",
            Seguridad::Wpa3 => "WPA3",
            Seguridad::Antigua => "legacy WPA/WEP",
            Seguridad::Empresa => "enterprise",
        }
    }
}

/// Lo que una red anuncia sobre su seguridad moderna (el elemento RSN de sus avisos).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rsn {
    pub grupo: u32,
    pub pares: Vec<u32>,
    pub acuerdos: Vec<u32>,
    /// La red exige proteger también los mensajes de gestión (y Óxido OS todavía no lo hace).
    pub exige_proteccion: bool,
}

fn selector(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Lee un elemento RSN (sin su tipo ni su largo).
pub fn leer_rsn(e: &[u8]) -> Option<Rsn> {
    // versión (2) · grupo (4) · n (2) · pares (4n) · m (2) · acuerdos (4m) · capacidades (2)
    if e.len() < 8 || u16::from_le_bytes([e[0], e[1]]) != 1 {
        return None;
    }
    let mut rsn = Rsn { grupo: selector(&e[2..6]), ..Default::default() };
    let mut p = 6;
    let lista = |p: &mut usize| -> Option<Vec<u32>> {
        let n = u16::from_le_bytes([*e.get(*p)?, *e.get(*p + 1)?]) as usize;
        *p += 2;
        let trozo = e.get(*p..*p + 4 * n)?;
        *p += 4 * n;
        Some(trozo.chunks_exact(4).map(selector).collect())
    };
    // Lo que falte toma el valor que da la norma por defecto.
    rsn.pares = lista(&mut p).unwrap_or_else(|| vec![CIFRADO_CCMP]);
    rsn.acuerdos = lista(&mut p).unwrap_or_else(|| vec![ACUERDO_8021X]);
    if let Some(c) = e.get(p..p + 2) {
        rsn.exige_proteccion = u16::from_le_bytes([c[0], c[1]]) & 0x0040 != 0;
    }
    Some(rsn)
}

/// Recorre los elementos de información de un aviso de red: número y contenido de cada uno.
pub fn elementos(datos: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut resto = datos;
    std::iter::from_fn(move || {
        let (&id, &largo) = (resto.first()?, resto.get(1)?);
        let valor = resto.get(2..2 + largo as usize)?;
        resto = &resto[2 + largo as usize..];
        Some((id, valor))
    })
}

/// Una red encontrada (un punto de acceso, en rigor: la misma red puede tener varios).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Red {
    /// La dirección del punto de acceso.
    pub bssid: [u8; 6],
    /// El nombre, tal como viene (casi siempre texto, pero no tiene por qué). Vacío = oculta.
    pub nombre: Vec<u8>,
    /// En MHz: 2412 a 2484 es la banda de 2,4 GHz; sobre 5000, la de 5 GHz.
    pub frecuencia: u32,
    /// La fuerza con que llega, en dBm (−40 muy fuerte, −90 apenas).
    pub senal: i32,
    pub seguridad: Seguridad,
    pub rsn: Option<Rsn>,
    /// El elemento RSN tal como la red lo anuncia (con su tipo y su largo): al acordar las
    /// claves la red lo repite, y tiene que ser el mismo.
    pub anuncio: Option<Vec<u8>>,
    /// Es la red a la que el equipo está conectado.
    pub conectada: bool,
    /// Hace cuánto se la vio por última vez, en milisegundos.
    pub vista_hace_ms: u32,
}

impl Red {
    pub fn nombre_legible(&self) -> String {
        String::from_utf8_lossy(&self.nombre).into_owned()
    }

    /// De 0 a 4, como las barras de señal.
    pub fn barras(&self) -> u8 {
        match self.senal {
            s if s >= -55 => 4,
            s if s >= -67 => 3,
            s if s >= -78 => 2,
            s if s >= -88 => 1,
            _ => 0,
        }
    }
}

/// Clasifica la seguridad de una red a partir de sus elementos y de si pide cifrado.
pub fn seguridad_de(ies: &[u8], pide_cifrado: bool) -> (Seguridad, Option<Rsn>) {
    let rsn = elementos(ies).find(|(id, _)| *id == 48).and_then(|(_, v)| leer_rsn(v));
    // La primera WPA va en un elemento del fabricante (Microsoft, 00:50:F2, tipo 1).
    let wpa1 = elementos(ies).any(|(id, v)| id == 221 && v.starts_with(&[0x00, 0x50, 0xf2, 0x01]));
    let seguridad = match &rsn {
        Some(r) if r.acuerdos.contains(&ACUERDO_PSK) && r.pares.contains(&CIFRADO_CCMP) && !r.exige_proteccion => Seguridad::Wpa2,
        Some(r) if r.acuerdos.contains(&ACUERDO_SAE) || r.acuerdos.contains(&ACUERDO_PSK_SHA256) || (r.acuerdos.contains(&ACUERDO_PSK) && r.exige_proteccion) => Seguridad::Wpa3,
        Some(r) if r.acuerdos.contains(&ACUERDO_PSK) => Seguridad::Antigua,
        Some(_) => Seguridad::Empresa,
        None if wpa1 || pide_cifrado => Seguridad::Antigua,
        None => Seguridad::Abierta,
    };
    (seguridad, rsn)
}

/// Lee una red de la respuesta del kernel a «dame las redes encontradas».
pub fn leer_red(atributos_del_mensaje: &[u8]) -> Option<Red> {
    let bss = atributo(atributos_del_mensaje, ATTR_BSS)?;
    let bssid: [u8; 6] = atributo(bss, BSS_BSSID)?.get(..6)?.try_into().ok()?;
    // Lo que contestó a la búsqueda trae más que el aviso periódico: se prefiere.
    let ies = atributo(bss, BSS_INFORMATION_ELEMENTS).or_else(|| atributo(bss, BSS_BEACON_IES)).unwrap_or(&[]);
    let capacidad = atributo(bss, BSS_CAPABILITY).and_then(a_u16).unwrap_or(0);
    let (seguridad, rsn) = seguridad_de(ies, capacidad & 0x0010 != 0);
    let senal = match (atributo(bss, BSS_SIGNAL_MBM).and_then(a_u32), atributo(bss, BSS_SIGNAL_UNSPEC)) {
        (Some(mbm), _) => mbm as i32 / 100,
        // Sin unidad (0 a 100): se lleva a algo parecido a dBm.
        (None, Some(v)) if !v.is_empty() => -100 + v[0] as i32 / 2,
        _ => -100,
    };
    Some(Red {
        bssid,
        nombre: elementos(ies).find(|(id, _)| *id == 0).map(|(_, v)| v.to_vec()).filter(|n| n.iter().any(|b| *b != 0)).unwrap_or_default(),
        frecuencia: atributo(bss, BSS_FREQUENCY).and_then(a_u32).unwrap_or(0),
        senal,
        seguridad,
        rsn,
        anuncio: elementos(ies).find(|(id, _)| *id == 48).map(|(_, v)| [&[48, v.len() as u8][..], v].concat()),
        conectada: atributo(bss, BSS_STATUS).and_then(a_u32) == Some(1),
        vista_hace_ms: atributo(bss, BSS_SEEN_MS_AGO).and_then(a_u32).unwrap_or(0),
    })
}

/// Junta los puntos de acceso de una misma red (mismo nombre y seguridad) y deja el que llega
/// más fuerte; las ocultas no se muestran. Ordenadas de la más fuerte a la más débil, con la
/// conectada primero.
pub fn agrupar(mut redes: Vec<Red>) -> Vec<Red> {
    redes.retain(|r| !r.nombre.is_empty());
    redes.sort_by(|a, b| b.conectada.cmp(&a.conectada).then(b.senal.cmp(&a.senal)));
    let mut vistas: Vec<Red> = Vec::new();
    for r in redes {
        if !vistas.iter().any(|v| v.nombre == r.nombre && v.seguridad == r.seguridad) {
            vistas.push(r);
        }
    }
    vistas
}

/// Lo que el kernel avisa sin que se le pregunte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aviso {
    /// Terminó una búsqueda: hay redes nuevas que leer.
    BusquedaLista,
    BusquedaAbortada,
    /// Resultado de un intento de conexión. `estado` 0 = aceptado (falta acordar las claves).
    /// `presentacion`: el elemento RSN con que el chip dice haberse presentado a la red, que
    /// puede no ser letra por letra el que se le pidió (hay chips que le agregan lo suyo).
    Conexion { bssid: Option<[u8; 6]>, estado: u16, sin_respuesta: bool, presentacion: Option<Vec<u8>> },
    /// El equipo cambió de punto de acceso dentro de la misma red. `presentacion`: como en `Conexion`.
    Cambio { bssid: Option<[u8; 6]>, presentacion: Option<Vec<u8>> },
    Desconexion { razon: u16, por_la_red: bool },
}

/// Entiende un aviso de nl80211 para la interfaz `indice` (los de otras se ignoran).
pub fn leer_aviso(orden: u8, a: &[u8], indice: u32) -> Option<Aviso> {
    if atributo(a, ATTR_IFINDEX).and_then(a_u32).is_some_and(|i| i != indice) {
        return None;
    }
    let bssid = || atributo(a, ATTR_MAC).and_then(|m| m.get(..6)).and_then(|m| <[u8; 6]>::try_from(m).ok());
    // De los datos con que el chip se presentó, su elemento RSN entero.
    let presentacion = || atributo(a, ATTR_REQ_IE).and_then(|ies| elementos(ies).find(|(id, _)| *id == 48).map(|(_, v)| [&[48, v.len() as u8][..], v].concat()));
    Some(match orden {
        CMD_NEW_SCAN_RESULTS => Aviso::BusquedaLista,
        CMD_SCAN_ABORTED => Aviso::BusquedaAbortada,
        CMD_CONNECT => Aviso::Conexion {
            bssid: bssid(),
            estado: atributo(a, ATTR_STATUS_CODE).and_then(a_u16).unwrap_or(1),
            sin_respuesta: atributo(a, ATTR_TIMED_OUT).is_some(),
            presentacion: presentacion(),
        },
        CMD_ROAM => Aviso::Cambio { bssid: bssid(), presentacion: presentacion() },
        CMD_DISCONNECT => Aviso::Desconexion { razon: atributo(a, ATTR_REASON_CODE).and_then(a_u16).unwrap_or(0), por_la_red: atributo(a, ATTR_DISCONNECTED_BY_AP).is_some() },
        _ => return None,
    })
}

/// El elemento RSN con que el equipo se presenta al conectarse a una red WPA2 de clave
/// compartida: cifrado CCMP para todo y sin extras.
pub const RSN_PROPIO: [u8; 22] = [48, 20, 1, 0, 0x00, 0x0f, 0xac, 4, 1, 0, 0x00, 0x0f, 0xac, 4, 1, 0, 0x00, 0x0f, 0xac, 2, 0, 0];

/// Los atributos para pedir una conexión a una red. `clave`: la red es WPA2 (si no, abierta).
pub fn pedido_de_conexion(indice: u32, red: &Red, con_clave: bool) -> Atributos {
    let mut a = Atributos::nuevo().u32(ATTR_IFINDEX, indice).bytes(ATTR_SSID, &red.nombre).bytes(ATTR_MAC, &red.bssid).u32(ATTR_WIPHY_FREQ, red.frecuencia).u32(ATTR_AUTH_TYPE, 0);
    if con_clave {
        let grupo = red.rsn.as_ref().map(|r| r.grupo).unwrap_or(CIFRADO_CCMP);
        // El elemento propio repite el cifrado de grupo que anuncia la red (CCMP, o TKIP en las mixtas).
        let mut rsn = RSN_PROPIO;
        rsn[4..8].copy_from_slice(&grupo.to_be_bytes());
        a = a
            .bytes(ATTR_IE, &rsn)
            .bandera(ATTR_PRIVACY)
            .u32(ATTR_WPA_VERSIONS, WPA_VERSION_2)
            .u32(ATTR_CIPHER_SUITES_PAIRWISE, CIFRADO_CCMP)
            .u32(ATTR_CIPHER_SUITE_GROUP, grupo)
            .u32(ATTR_AKM_SUITES, ACUERDO_PSK)
            // Los mensajes para acordar las claves pasan aunque todavía no haya cifrado.
            .bandera(ATTR_CONTROL_PORT);
    }
    a
}

/// El elemento RSN propio para esa red (lo mismo que va en el pedido de conexión): hay que
/// repetirlo, idéntico, al acordar las claves.
pub fn rsn_para(red: &Red) -> [u8; 22] {
    let mut rsn = RSN_PROPIO;
    rsn[4..8].copy_from_slice(&red.rsn.as_ref().map(|r| r.grupo).unwrap_or(CIFRADO_CCMP).to_be_bytes());
    rsn
}

/// Los atributos para entregarle al kernel una clave ya acordada. `par`: la clave propia de
/// esta conexión (si no, la del grupo, con la que la red manda a todos a la vez).
pub fn pedido_de_clave(indice: u32, bssid: &[u8; 6], par: bool, numero: u8, cifrado: u32, clave: &[u8], contador: &[u8]) -> Atributos {
    let mut k = Atributos::nuevo().bytes(KEY_DATA, clave).u8(KEY_IDX, numero).u32(KEY_CIPHER, cifrado).u32(KEY_TYPE, if par { KEYTYPE_PAIRWISE } else { KEYTYPE_GROUP });
    if !contador.is_empty() {
        k = k.bytes(KEY_SEQ, contador);
    }
    let a = Atributos::nuevo().u32(ATTR_IFINDEX, indice).anidado(ATTR_KEY, k);
    if par { a.bytes(ATTR_MAC, bssid) } else { a }
}

/// Lo que dice el kernel de la conexión en curso: señal (dBm) y velocidad (Mb/s).
pub fn leer_estacion(a: &[u8]) -> (Option<i32>, Option<f32>) {
    let Some(info) = atributo(a, ATTR_STA_INFO) else { return (None, None) };
    let senal = atributo(info, STA_INFO_SIGNAL).and_then(|v| v.first()).map(|b| *b as i8 as i32);
    let velocidad = atributo(info, STA_INFO_TX_BITRATE).and_then(|r| atributo(r, RATE_INFO_BITRATE)).and_then(a_u16).map(|v| v as f32 / 10.0);
    (senal, velocidad)
}
