//! La ficha de servicios (SDP): lo que este equipo contesta cuando un aparato pregunta qué
//! ofrece. Son tres cosas: que de aquí sale música, que aquí se obedece a un control remoto, y que
//! desde aquí se maneja el volumen del otro (muchos solo lo permiten si está esta ficha).

const PEDIR_FICHAS: u8 = 2;
const PEDIR_DATOS: u8 = 4;
const PEDIR_TODO: u8 = 6;

/// La base de los identificadores de Bluetooth: los cortos son un pedazo del largo.
const BASE: [u8; 12] = [0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB];

fn u16_(v: u16) -> Vec<u8> {
    let b = v.to_be_bytes();
    vec![0x09, b[0], b[1]]
}
fn u32_(v: u32) -> Vec<u8> {
    [&[0x0A][..], &v.to_be_bytes()].concat()
}
fn uuid(v: u16) -> Vec<u8> {
    let b = v.to_be_bytes();
    vec![0x19, b[0], b[1]]
}
fn texto(t: &str) -> Vec<u8> {
    [&[0x25, t.len() as u8][..], t.as_bytes()].concat()
}
fn lista(partes: &[Vec<u8>]) -> Vec<u8> {
    let d = partes.concat();
    // (Con dos bytes de largo siempre: vale para cualquier tamaño.)
    [&[0x36, (d.len() >> 8) as u8, d.len() as u8][..], &d].concat()
}

/// Una ficha: su número y sus datos, en orden.
struct Ficha {
    numero: u32,
    datos: Vec<(u16, Vec<u8>)>,
    /// Todos los identificadores que nombra: por ellos se la busca.
    nombra: Vec<u16>,
}

fn fichas() -> Vec<Ficha> {
    let una = |numero: u32, clase: u16, puerta: u16, protocolo: u16, version: u16, perfil: u16, version_perfil: u16, nombre: &str, funciones: u16| Ficha {
        numero,
        nombra: vec![clase, 0x0100, protocolo, 0x1002, perfil],
        datos: vec![
            (0x0000, u32_(numero)),
            (0x0001, lista(&[uuid(clase)])),
            (0x0004, lista(&[lista(&[uuid(0x0100), u16_(puerta)]), lista(&[uuid(protocolo), u16_(version)])])),
            // Se puede ver desde la raíz de la guía de servicios.
            (0x0005, lista(&[uuid(0x1002)])),
            (0x0009, lista(&[lista(&[uuid(perfil), u16_(version_perfil)])])),
            (0x0100, texto(nombre)),
            (0x0311, u16_(funciones)),
        ],
    };
    vec![
        // De aquí sale música (A2DP 1.3 sobre AVDTP 1.3); es un reproductor.
        una(0x10001, 0x110A, 0x0019, 0x0019, 0x0103, 0x110D, 0x0103, "Musica", 1),
        // Aquí se obedece a un control remoto (AVRCP 1.3 sobre AVCTP 1.3).
        una(0x10002, 0x110C, 0x0017, 0x0017, 0x0103, 0x110E, 0x0103, "Control", 1),
        // Y desde aquí se maneja el volumen del otro (AVRCP 1.4, categoría 2: amplificador).
        una(0x10003, 0x110E, 0x0017, 0x0017, 0x0103, 0x110E, 0x0104, "Volumen", 2),
    ]
}

/// Un elemento: (tipo, contenido, lo que sigue).
fn elemento(d: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&cabeza, r) = d.split_first()?;
    let (saltar, largo) = match cabeza & 7 {
        0 if cabeza >> 3 == 0 => (0, 0),
        n @ 0..=4 => (0, 1usize << n),
        5 => (1, *r.first()? as usize),
        6 => (2, u16::from_be_bytes([*r.first()?, *r.get(1)?]) as usize),
        _ => (4, u32::from_be_bytes(r.get(..4)?.try_into().ok()?) as usize),
    };
    let r = &r[saltar..];
    (r.len() >= largo).then(|| (cabeza >> 3, &r[..largo], &r[largo..]))
}

/// Los identificadores que se buscan. Uno que no sea de los cortos queda como 0: no calza.
fn buscados(lista: &[u8]) -> Vec<u16> {
    let mut r = lista;
    let mut v = Vec::new();
    while let Some((3, c, sigue)) = elemento(r) {
        v.push(match c.len() {
            2 => u16::from_be_bytes([c[0], c[1]]),
            4 if c[..2] == [0, 0] => u16::from_be_bytes([c[2], c[3]]),
            16 if c[4..] == BASE && c[..2] == [0, 0] => u16::from_be_bytes([c[2], c[3]]),
            _ => 0,
        });
        r = sigue;
    }
    v
}

/// Qué datos se piden: sueltos (dos bytes) o de tal a tal (cuatro).
fn rangos(lista: &[u8]) -> Vec<(u16, u16)> {
    let mut r = lista;
    let mut v = Vec::new();
    while let Some((1, c, sigue)) = elemento(r) {
        match c.len() {
            2 => v.push((u16::from_be_bytes([c[0], c[1]]), u16::from_be_bytes([c[0], c[1]]))),
            4 => v.push((u16::from_be_bytes([c[0], c[1]]), u16::from_be_bytes([c[2], c[3]]))),
            _ => {}
        }
        r = sigue;
    }
    v
}

fn datos_de(ficha: &Ficha, rangos: &[(u16, u16)]) -> Vec<u8> {
    let partes: Vec<Vec<u8>> = ficha.datos.iter().filter(|(n, _)| rangos.iter().any(|(a, b)| a <= n && n <= b)).flat_map(|(n, d)| [u16_(*n), d.clone()]).collect();
    lista(&partes)
}

/// Contesta una pregunta. `cabe`: cuánto puede medir la respuesta por ese canal; lo que no
/// quepa se entrega cuando lo pidan (con la marca que se les da para seguir).
pub fn contestar(m: &[u8], cabe: usize) -> Option<Vec<u8>> {
    let [que, t1, t2, _, _, d @ ..] = m else { return None };
    let responder = |que: u8, cuerpo: Vec<u8>| Some([&[que, *t1, *t2, (cuerpo.len() >> 8) as u8, cuerpo.len() as u8][..], &cuerpo].concat());
    let error = |codigo: u8| responder(1, vec![0, codigo]);
    const MAL_ESCRITA: u8 = 3;
    let todas = fichas();
    // Desde dónde seguir, si es la continuación de una respuesta larga.
    let desde = |marca: &[u8]| match marca {
        [0, ..] => Some(0usize),
        [2, a, b, ..] => Some(u16::from_be_bytes([*a, *b]) as usize),
        _ => None,
    };
    let (completo, tope, marca) = match *que {
        PEDIR_FICHAS => {
            let Some((6, uuids, [_, _, ..])) = elemento(d) else { return error(MAL_ESCRITA) };
            let u = buscados(uuids);
            let numeros: Vec<u32> = todas.iter().filter(|f| u.iter().all(|x| f.nombra.contains(x))).map(|f| f.numero).collect();
            let n = numeros.len() as u16;
            let mut c = [n.to_be_bytes(), n.to_be_bytes()].concat();
            c.extend(numeros.iter().flat_map(|n| n.to_be_bytes()));
            c.push(0);
            return responder(3, c);
        }
        PEDIR_DATOS => {
            let [a, b, c, e, m1, m2, r @ ..] = d else { return error(MAL_ESCRITA) };
            let numero = u32::from_be_bytes([*a, *b, *c, *e]);
            let Some(ficha) = todas.iter().find(|f| f.numero == numero) else { return error(2) };
            let Some((6, pedidos, marca)) = elemento(r) else { return error(MAL_ESCRITA) };
            (datos_de(ficha, &rangos(pedidos)), u16::from_be_bytes([*m1, *m2]), marca)
        }
        PEDIR_TODO => {
            let Some((6, uuids, [m1, m2, r @ ..])) = elemento(d) else { return error(MAL_ESCRITA) };
            let Some((6, pedidos, marca)) = elemento(r) else { return error(MAL_ESCRITA) };
            let (u, p) = (buscados(uuids), rangos(pedidos));
            let partes: Vec<Vec<u8>> = todas.iter().filter(|f| u.iter().all(|x| f.nombra.contains(x))).map(|f| datos_de(f, &p)).collect();
            (lista(&partes), u16::from_be_bytes([*m1, *m2]), marca)
        }
        _ => return error(MAL_ESCRITA),
    };
    let Some(desde) = desde(marca).filter(|d| *d <= completo.len()) else { return error(5) };
    let hasta = completo.len().min(desde + (tope as usize).max(7).min(cabe.saturating_sub(12).max(7)));
    let trozo = &completo[desde..hasta];
    let mut c = (trozo.len() as u16).to_be_bytes().to_vec();
    c.extend_from_slice(trozo);
    if hasta < completo.len() {
        c.push(2);
        c.extend_from_slice(&(hasta as u16).to_be_bytes());
    } else {
        c.push(0);
    }
    responder(que + 1, c)
}
