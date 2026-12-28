//! WPA2 con clave compartida: acordar con la red las claves con que se cifra todo.
//!
//! El chip sabe cifrar, pero no acordar las claves: eso lo hace un programa del sistema (en
//! otros Linux, `wpa_supplicant`). Aquí está hecho, para el caso de las casas: una clave que
//! conocen la red y el equipo.
//!
//! De la clave y el nombre de la red sale una clave maestra, que nunca viaja. Al conectarse, la
//! red y el equipo intercambian cuatro mensajes (EAPOL-Key): cada uno aporta un número al azar,
//! de los dos números y la clave maestra sale la clave de esta conexión, y cada lado le
//! demuestra al otro que la conoce firmando sus mensajes. En el tercero la red entrega, cifrada,
//! la clave del grupo (con la que manda a todos a la vez), que cambia cada tanto con dos
//! mensajes más.
//!
//! Este archivo no lee ni escribe nada: recibe mensajes y devuelve qué contestar y qué claves
//! entregarle al kernel. Entiende la variante que usan las redes WPA2 corrientes (firma
//! HMAC-SHA1 y clave del grupo envuelta con AES); las demás las rechaza diciendo cuál era.

use aes::cipher::{BlockDecrypt, KeyInit};
use hmac::{Hmac, Mac};
use sha1::Sha1;

type HmacSha1 = Hmac<Sha1>;

/// El tipo de los mensajes de acuerdo de claves entre los que viajan por la red (EtherType).
pub const ETH_P_PAE: u16 = 0x888e;

const INFO_VERSION: u16 = 0x0007;
const INFO_PAR: u16 = 0x0008;
const INFO_PIDE_RESPUESTA: u16 = 0x0080;
const INFO_FIRMADO: u16 = 0x0100;
const INFO_SEGURO: u16 = 0x0200;
const INFO_CIFRADO: u16 = 0x1000;

/// Largo de un mensaje sin datos: 4 de cabecera y 95 de cuerpo.
const SIN_DATOS: usize = 99;
const EN_FIRMA: std::ops::Range<usize> = 81..97;

fn hmac_sha1(clave: &[u8], partes: &[&[u8]]) -> [u8; 20] {
    let mut m = <HmacSha1 as Mac>::new_from_slice(clave).expect("HMAC acepta claves de cualquier largo");
    for p in partes {
        m.update(p);
    }
    m.finalize().into_bytes().into()
}

/// La clave maestra de una red: sale de su clave y de su nombre (PBKDF2 con 4096 vueltas de
/// HMAC-SHA1). Calcularla toma un momento a propósito.
pub fn clave_maestra(clave: &str, nombre_de_la_red: &[u8]) -> [u8; 32] {
    let mut salida = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha1>(clave.as_bytes(), nombre_de_la_red, 4096, &mut salida);
    salida
}

/// ¿Sirve como clave de una red WPA2? De 8 a 63 letras y signos corrientes.
pub fn clave_valida(clave: &str) -> bool {
    (8..=63).contains(&clave.len()) && clave.bytes().all(|b| (32..=126).contains(&b))
}

/// La función con que la norma estira una clave: `largo` bytes a partir de una clave, una
/// etiqueta y unos datos.
pub fn estirar(clave: &[u8], etiqueta: &str, datos: &[u8], largo: usize) -> Vec<u8> {
    let mut salida = Vec::with_capacity(largo + 20);
    let mut i = 0u8;
    while salida.len() < largo {
        salida.extend_from_slice(&hmac_sha1(clave, &[etiqueta.as_bytes(), &[0], datos, &[i]]));
        i += 1;
    }
    salida.truncate(largo);
    salida
}

/// Las claves de una conexión.
#[derive(Clone, PartialEq, Eq)]
pub struct ClavesDeConexion {
    /// Para firmar los mensajes del acuerdo.
    pub firma: [u8; 16],
    /// Para abrir la clave del grupo.
    pub sobre: [u8; 16],
    /// La que cifra el tráfico entre este equipo y la red.
    pub trafico: [u8; 16],
}

/// Deriva las claves de la conexión: de la clave maestra, las dos direcciones y los dos números al azar.
pub fn claves_de_conexion(maestra: &[u8; 32], red: &[u8; 6], equipo: &[u8; 6], de_la_red: &[u8; 32], del_equipo: &[u8; 32]) -> ClavesDeConexion {
    let mut datos = Vec::with_capacity(76);
    datos.extend_from_slice(red.min(equipo));
    datos.extend_from_slice(red.max(equipo));
    datos.extend_from_slice(de_la_red.min(del_equipo));
    datos.extend_from_slice(de_la_red.max(del_equipo));
    let k = estirar(maestra, "Pairwise key expansion", &datos, 48);
    ClavesDeConexion { firma: k[0..16].try_into().unwrap(), sobre: k[16..32].try_into().unwrap(), trafico: k[32..48].try_into().unwrap() }
}

/// Abre un sobre de claves AES (RFC 3394). `None` si no era para esta clave o llegó dañado.
pub fn abrir_sobre(clave: &[u8; 16], sobre: &[u8]) -> Option<Vec<u8>> {
    if sobre.len() < 24 || sobre.len() % 8 != 0 {
        return None;
    }
    let cifra = aes::Aes128::new(clave.into());
    let n = sobre.len() / 8 - 1;
    let mut a: [u8; 8] = sobre[..8].try_into().unwrap();
    let mut r: Vec<[u8; 8]> = sobre[8..].chunks_exact(8).map(|c| c.try_into().unwrap()).collect();
    for j in (0..6).rev() {
        for i in (0..n).rev() {
            let t = (n * j + i + 1) as u64;
            let mut bloque = [0u8; 16];
            bloque[..8].copy_from_slice(&(u64::from_be_bytes(a) ^ t).to_be_bytes());
            bloque[8..].copy_from_slice(&r[i]);
            cifra.decrypt_block((&mut bloque).into());
            a.copy_from_slice(&bloque[..8]);
            r[i].copy_from_slice(&bloque[8..]);
        }
    }
    // La marca fija dice que se abrió con la clave correcta.
    (a == [0xa6; 8]).then(|| r.concat())
}

/// Compara dos firmas sin delatar, por el tiempo que tarda, en qué byte difieren.
fn iguales(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Un mensaje de acuerdo de claves, ya separado en sus campos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mensaje {
    pub info: u16,
    pub contador: u64,
    pub numero: [u8; 32],
    /// El contador con que la red va usando la clave del grupo.
    pub contador_del_grupo: [u8; 6],
    pub firma: [u8; 16],
    pub datos: Vec<u8>,
}

impl Mensaje {
    /// Lee un mensaje EAPOL-Key (desde su cabecera EAPOL). `Err` dice por qué no se entiende.
    pub fn leer(trama: &[u8]) -> Result<Mensaje, Falla> {
        if trama.len() < SIN_DATOS || trama[1] != 3 {
            return Err(Falla::NoEsUnAcuerdo);
        }
        let largo = u16::from_be_bytes([trama[2], trama[3]]) as usize;
        let datos = u16::from_be_bytes([trama[97], trama[98]]) as usize;
        if largo < 95 || 4 + largo > trama.len() || 95 + datos > largo {
            return Err(Falla::NoEsUnAcuerdo);
        }
        let info = u16::from_be_bytes([trama[5], trama[6]]);
        // Tipo 2 = la norma actual (RSN); 254 = la primera WPA. Versión 2 = HMAC-SHA1 y AES.
        if trama[4] != 2 || info & INFO_VERSION != 2 {
            return Err(Falla::VarianteSinSoporte { tipo: trama[4], version: (info & INFO_VERSION) as u8 });
        }
        Ok(Mensaje {
            info,
            contador: u64::from_be_bytes(trama[9..17].try_into().unwrap()),
            numero: trama[17..49].try_into().unwrap(),
            contador_del_grupo: trama[65..71].try_into().unwrap(),
            firma: trama[EN_FIRMA].try_into().unwrap(),
            datos: trama[SIN_DATOS..SIN_DATOS + datos].to_vec(),
        })
    }
}

/// Arma un mensaje EAPOL-Key y lo firma si se da con qué.
pub fn armar(info: u16, contador: u64, numero: &[u8; 32], datos: &[u8], firma: Option<&[u8; 16]>) -> Vec<u8> {
    let mut t = vec![0u8; SIN_DATOS];
    t[0] = 1; // versión de EAPOL: la primera, que todas las redes aceptan
    t[1] = 3; // EAPOL-Key
    t[2..4].copy_from_slice(&((95 + datos.len()) as u16).to_be_bytes());
    t[4] = 2;
    t[5..7].copy_from_slice(&info.to_be_bytes());
    t[9..17].copy_from_slice(&contador.to_be_bytes());
    t[17..49].copy_from_slice(numero);
    t[97..99].copy_from_slice(&(datos.len() as u16).to_be_bytes());
    t.extend_from_slice(datos);
    if let Some(clave) = firma {
        firmar(&mut t, clave);
    }
    t
}

/// Firma una trama ya armada (la firma se calcula con su propio campo en cero).
pub fn firmar(trama: &mut [u8], clave: &[u8; 16]) {
    trama[EN_FIRMA].fill(0);
    let f = hmac_sha1(clave, &[trama]);
    trama[EN_FIRMA].copy_from_slice(&f[..16]);
}

/// ¿Está bien firmada la trama con esa clave?
pub fn firma_valida(trama: &[u8], clave: &[u8; 16]) -> bool {
    if trama.len() < SIN_DATOS {
        return false;
    }
    let largo = (4 + u16::from_be_bytes([trama[2], trama[3]]) as usize).min(trama.len());
    let mut copia = trama[..largo].to_vec();
    copia[EN_FIRMA].fill(0);
    iguales(&hmac_sha1(clave, &[&copia])[..16], &trama[EN_FIRMA])
}

/// Por qué no se pudo seguir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Falla {
    NoEsUnAcuerdo,
    /// La red usa otra variante del acuerdo (la primera WPA, o la que exige WPA3).
    VarianteSinSoporte { tipo: u8, version: u8 },
    /// La firma no calza: la red no conoce la clave, o el mensaje no es suyo.
    FirmaMala,
    /// Un mensaje viejo, repetido por alguien.
    Repetido,
    /// Llegó un mensaje que no corresponde a este momento del acuerdo.
    FueraDeOrden,
    /// La clave del grupo no se pudo abrir o no venía.
    SinClaveDeGrupo,
    /// Lo que la red dice de sí misma al acordar no es lo que anunciaba: alguien puede estar
    /// tratando de rebajar la seguridad.
    AnuncioDistinto,
}

/// Una clave lista para entregarle al kernel.
#[derive(Clone, PartialEq, Eq)]
pub enum Clave {
    /// La de esta conexión.
    Par([u8; 16]),
    /// La del grupo: su número (1 a 3), la clave y el contador con que la red la va usando.
    Grupo { numero: u8, clave: Vec<u8>, contador: [u8; 6] },
}

impl std::fmt::Debug for Clave {
    // Las claves no se muestran ni en los registros ni en las pruebas que fallan.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Clave::Par(_) => write!(f, "Par(…)"),
            Clave::Grupo { numero, clave, .. } => write!(f, "Grupo(número {numero}, {} bytes)", clave.len()),
        }
    }
}

/// Lo que hay que hacer tras un mensaje de la red.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paso {
    /// Lo que hay que contestarle a la red.
    pub responder: Option<Vec<u8>>,
    /// Las claves que hay que entregarle al kernel (después de mandar la respuesta).
    pub claves: Vec<Clave>,
    /// El acuerdo terminó bien: ya se puede usar la red.
    pub listo: bool,
}

/// Busca en los datos de un mensaje la clave del grupo: su número y la clave.
fn clave_de_grupo(datos: &[u8]) -> Option<(u8, Vec<u8>)> {
    super::nl80211::elementos(datos)
        // Elemento del fabricante con la marca de la norma (00-0F-AC) y tipo 1: la clave del grupo.
        .find(|(id, v)| *id == 0xdd && v.len() >= 6 + 5 && v[..4] == [0x00, 0x0f, 0xac, 0x01])
        .map(|(_, v)| (v[4] & 0x03, v[6..].to_vec()))
}

/// El elemento RSN que viene en los datos de un mensaje, entero (con su tipo y su largo).
fn rsn_en(datos: &[u8]) -> Option<Vec<u8>> {
    super::nl80211::elementos(datos).find(|(id, _)| *id == 48).map(|(_, v)| [&[48, v.len() as u8][..], v].concat())
}

/// El acuerdo de claves con una red, del lado del equipo.
pub struct Acuerdo {
    maestra: [u8; 32],
    equipo: [u8; 6],
    red: [u8; 6],
    /// El elemento RSN con que el equipo se presentó al pedir la conexión.
    rsn_propio: Vec<u8>,
    /// El que la red anunciaba cuando se la encontró.
    rsn_de_la_red: Option<Vec<u8>>,
    semilla: [u8; 32],
    vueltas: u32,
    numero_de_la_red: Option<[u8; 32]>,
    numero_propio: [u8; 32],
    /// Las claves que saldrían del acuerdo en curso. No valen hasta que la red demuestre, en su
    /// tercer mensaje, que conoce la clave maestra: el primero no viene firmado y cualquiera
    /// puede mandarlo.
    candidatas: Option<ClavesDeConexion>,
    /// Las del último acuerdo terminado.
    claves: Option<ClavesDeConexion>,
    /// El contador del último mensaje bien firmado.
    contador: Option<u64>,
    /// La clave de la conexión ya se entregó: no se entrega dos veces (ver «KRACK»).
    entregada: bool,
    grupo: Option<(u8, Vec<u8>)>,
    listo: bool,
    /// Cuántas veces la red repitió su primer mensaje sin aceptar la respuesta.
    pub primeros: u32,
}

impl Acuerdo {
    /// `semilla`: 32 bytes al azar, de donde salen los números de este lado.
    pub fn nuevo(maestra: [u8; 32], equipo: [u8; 6], red: [u8; 6], rsn_propio: &[u8], rsn_de_la_red: Option<Vec<u8>>, semilla: [u8; 32]) -> Acuerdo {
        Acuerdo {
            maestra,
            equipo,
            red,
            rsn_propio: rsn_propio.to_vec(),
            rsn_de_la_red,
            semilla,
            vueltas: 0,
            numero_de_la_red: None,
            numero_propio: [0; 32],
            candidatas: None,
            claves: None,
            contador: None,
            entregada: false,
            grupo: None,
            listo: false,
            primeros: 0,
        }
    }

    pub fn listo(&self) -> bool {
        self.listo
    }

    /// Un mensaje de la red (desde la cabecera EAPOL). Lo que no es un acuerdo de claves se
    /// ignora con `Ok` y sin nada que hacer.
    pub fn recibir(&mut self, trama: &[u8]) -> Result<Paso, Falla> {
        let m = match Mensaje::leer(trama) {
            Ok(m) => m,
            Err(Falla::NoEsUnAcuerdo) => return Ok(Paso::default()),
            Err(e) => return Err(e),
        };
        let de = |bits: u16| m.info & bits == bits;
        if !de(INFO_PIDE_RESPUESTA) {
            // Los mensajes de la red siempre piden respuesta: esto es otra cosa (o un eco).
            return Ok(Paso::default());
        }
        if de(INFO_PAR) && !de(INFO_FIRMADO) {
            self.primero(&m)
        } else if de(INFO_PAR | INFO_FIRMADO) {
            self.tercero(trama, &m)
        } else if de(INFO_FIRMADO | INFO_SEGURO) {
            self.cambio_de_grupo(trama, &m)
        } else {
            Err(Falla::FueraDeOrden)
        }
    }

    /// Primer mensaje: la red manda su número al azar. Se contesta con el propio, firmado.
    fn primero(&mut self, m: &Mensaje) -> Result<Paso, Falla> {
        if self.contador.is_some_and(|c| m.contador <= c) {
            return Err(Falla::Repetido);
        }
        if self.numero_de_la_red != Some(m.numero) {
            // Un acuerdo nuevo: número propio nuevo.
            self.vueltas += 1;
            let n = estirar(&self.semilla, "Init Counter", &[&self.equipo[..], &self.vueltas.to_be_bytes(), &m.numero].concat(), 32);
            self.numero_propio.copy_from_slice(&n);
            self.numero_de_la_red = Some(m.numero);
            self.candidatas = Some(claves_de_conexion(&self.maestra, &self.red, &self.equipo, &m.numero, &self.numero_propio));
        }
        self.primeros += 1;
        let Some(claves) = self.candidatas.as_ref() else { return Err(Falla::FueraDeOrden) };
        let respuesta = armar(2 | INFO_PAR | INFO_FIRMADO, m.contador, &self.numero_propio, &self.rsn_propio, Some(&claves.firma));
        Ok(Paso { responder: Some(respuesta), ..Default::default() })
    }

    /// Comprueba la firma (con esas claves) y que el mensaje no sea viejo; devuelve los datos ya abiertos.
    fn comprobar(&mut self, trama: &[u8], m: &Mensaje, claves: &ClavesDeConexion) -> Result<Vec<u8>, Falla> {
        if !firma_valida(trama, &claves.firma) {
            return Err(Falla::FirmaMala);
        }
        if self.contador.is_some_and(|c| m.contador <= c) {
            return Err(Falla::Repetido);
        }
        self.contador = Some(m.contador);
        if m.info & INFO_CIFRADO == 0 {
            return Err(Falla::SinClaveDeGrupo);
        }
        abrir_sobre(&claves.sobre, &m.datos).ok_or(Falla::SinClaveDeGrupo)
    }

    /// Tercer mensaje: la red demuestra que conoce la clave y entrega la del grupo. Se contesta
    /// con el cuarto y se entregan las claves al kernel.
    fn tercero(&mut self, trama: &[u8], m: &Mensaje) -> Result<Paso, Falla> {
        if self.numero_de_la_red != Some(m.numero) {
            return Err(Falla::FueraDeOrden);
        }
        // Con las del acuerdo en curso; si ya terminó y la red repite el mensaje, con las vigentes.
        let claves = self.candidatas.clone().or_else(|| self.claves.clone()).ok_or(Falla::FueraDeOrden)?;
        let datos = self.comprobar(trama, m, &claves)?;
        // La red repite aquí lo que anuncia: si no es lo mismo que cuando se la encontró, no se sigue.
        if let (Some(anunciado), Some(ahora)) = (&self.rsn_de_la_red, rsn_en(&datos)) {
            if *anunciado != ahora {
                return Err(Falla::AnuncioDistinto);
            }
        }
        let (numero, grupo) = clave_de_grupo(&datos).ok_or(Falla::SinClaveDeGrupo)?;
        // La red demostró que conoce la clave maestra: las del acuerdo en curso pasan a valer.
        if self.candidatas.take().is_some() {
            self.entregada = self.claves.as_ref().is_some_and(|antes| antes.trafico == claves.trafico);
            self.claves = Some(claves.clone());
        }
        let mut paso = Paso { responder: Some(armar(2 | INFO_PAR | INFO_FIRMADO | INFO_SEGURO, m.contador, &[0; 32], &[], Some(&claves.firma))), listo: true, ..Default::default() };
        // Si la red repite el tercer mensaje (no le llegó el cuarto), se le contesta de nuevo,
        // pero las claves que ya se entregaron no se entregan otra vez: volver a ponerlas
        // reiniciaría sus contadores, y de eso se aprovecha el ataque KRACK.
        if !self.entregada {
            self.entregada = true;
            paso.claves.push(Clave::Par(claves.trafico));
        }
        if self.grupo.as_ref() != Some(&(numero, grupo.clone())) {
            paso.claves.push(Clave::Grupo { numero, clave: grupo.clone(), contador: m.contador_del_grupo });
            self.grupo = Some((numero, grupo));
        }
        self.listo = true;
        Ok(paso)
    }

    /// La red cambia la clave del grupo (lo hace cada tanto, o cuando alguien se va).
    fn cambio_de_grupo(&mut self, trama: &[u8], m: &Mensaje) -> Result<Paso, Falla> {
        if !self.listo {
            return Err(Falla::FueraDeOrden);
        }
        let claves = self.claves.clone().ok_or(Falla::FueraDeOrden)?;
        let datos = self.comprobar(trama, m, &claves)?;
        let (numero, grupo) = clave_de_grupo(&datos).ok_or(Falla::SinClaveDeGrupo)?;
        let mut paso = Paso { responder: Some(armar(2 | INFO_FIRMADO | INFO_SEGURO, m.contador, &[0; 32], &[], Some(&claves.firma))), listo: true, ..Default::default() };
        if self.grupo.as_ref() != Some(&(numero, grupo.clone())) {
            paso.claves.push(Clave::Grupo { numero, clave: grupo.clone(), contador: m.contador_del_grupo });
            self.grupo = Some((numero, grupo));
        }
        Ok(paso)
    }
}
