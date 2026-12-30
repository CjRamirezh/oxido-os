//! El Wi-Fi: los mensajes para el kernel y lo que se entiende de sus respuestas. Todo con datos
//! armados aquí; lo comprobado con un chip y una red de verdad está anotado en el README.

use crate::wifi::netlink::{self, a_texto, a_u32, armar, atributo, atributos, separar, Atributos};
use crate::wifi::nl80211::{self as nl, Aviso, Red, Seguridad};

#[test]
fn los_atributos_se_arman_alineados_y_se_leen_de_vuelta() {
    let a = Atributos::nuevo().u32(3, 7).texto(4, "wlan0").bandera(70).bytes(52, b"casa").anidado(45, Atributos::nuevo().bytes(1, &[]));
    // Cada atributo ocupa un múltiplo de cuatro bytes.
    assert_eq!(a.0.len() % 4, 0);
    assert_eq!(&a.0[..8], &[8, 0, 3, 0, 7, 0, 0, 0]);
    let leidos: Vec<(u16, Vec<u8>)> = atributos(&a.0).map(|(t, v)| (t, v.to_vec())).collect();
    assert_eq!(leidos.len(), 5);
    assert_eq!(a_u32(&leidos[0].1), Some(7));
    assert_eq!(a_texto(&leidos[1].1), "wlan0");
    assert!(leidos[2].1.is_empty());
    assert_eq!(leidos[3].1, b"casa");
    // El anidado trae adentro una lista con un atributo vacío.
    assert_eq!(atributos(&leidos[4].1).map(|(t, v)| (t, v.len())).collect::<Vec<_>>(), vec![(1, 0)]);
    assert_eq!(atributo(&a.0, 52), Some(&b"casa"[..]));
    assert_eq!(atributo(&a.0, 99), None);
    // Un atributo cortado no hace leer más allá.
    assert_eq!(atributos(&[12, 0, 1, 0, 1, 2]).count(), 0);
    // Las marcas de «anidado» en el tipo no cambian el número.
    assert_eq!(atributos(&[4, 0, 47, 0x80]).next().map(|(t, _)| t), Some(47));
}

#[test]
fn los_mensajes_se_arman_y_se_separan() {
    let m = armar(28, netlink::NLM_F_REQUEST | netlink::NLM_F_ACK, 5, nl::CMD_TRIGGER_SCAN, &Atributos::nuevo().u32(nl::ATTR_IFINDEX, 3));
    assert_eq!(m.len(), 16 + 4 + 8);
    assert_eq!(u32::from_ne_bytes(m[0..4].try_into().unwrap()) as usize, m.len());
    // Dos mensajes pegados, como llegan en una lectura: el segundo es un «listo» sin error.
    let mut juntos = m.clone();
    let mut listo = Vec::new();
    listo.extend_from_slice(&36u32.to_ne_bytes());
    listo.extend_from_slice(&netlink::NLMSG_ERROR.to_ne_bytes());
    listo.extend_from_slice(&0u16.to_ne_bytes());
    listo.extend_from_slice(&5u32.to_ne_bytes());
    listo.extend_from_slice(&0u32.to_ne_bytes());
    listo.extend_from_slice(&0i32.to_ne_bytes());
    listo.extend_from_slice(&[0u8; 16]);
    juntos.extend_from_slice(&listo);
    let separados = separar(&juntos);
    assert_eq!(separados.len(), 2);
    assert_eq!(separados[0].generico().map(|(o, a)| (o, a.len())), Some((nl::CMD_TRIGGER_SCAN, 8)));
    assert_eq!(separados[0].error(), None);
    assert_eq!(separados[1].error(), Some(0));
    assert_eq!(separados[1].secuencia, 5);
    // Un rechazo trae el número de error en negativo.
    listo[16..20].copy_from_slice(&(-16i32).to_ne_bytes());
    assert_eq!(separar(&listo)[0].error(), Some(-16));
    assert_eq!(netlink::rechazo(-16).raw_os_error(), Some(16));
    // Un mensaje cortado se descarta.
    assert!(separar(&m[..m.len() - 2]).is_empty());
}

#[test]
fn la_respuesta_sobre_una_familia_da_su_numero_y_sus_grupos() {
    let grupo = |nombre: &str, n: u32| Atributos::nuevo().texto(1, nombre).u32(2, n);
    let grupos = Atributos::nuevo().anidado(1, grupo("config", 5)).anidado(2, grupo("scan", 6)).anidado(3, grupo("mlme", 8));
    let a = Atributos::nuevo().texto(2, "nl80211").u16(1, 28).anidado(7, grupos);
    let (id, grupos) = netlink::leer_familia(&a.0).unwrap();
    assert_eq!(id, 28);
    assert_eq!(grupos, vec![("config".to_string(), 5), ("scan".to_string(), 6), ("mlme".to_string(), 8)]);
}

/// Un elemento de información: número, largo y contenido.
fn elemento(id: u8, contenido: &[u8]) -> Vec<u8> {
    let mut e = vec![id, contenido.len() as u8];
    e.extend_from_slice(contenido);
    e
}

/// Un elemento RSN con esos cifrados, esos acuerdos y esas capacidades.
fn rsn(grupo: u32, pares: &[u32], acuerdos: &[u32], capacidades: u16) -> Vec<u8> {
    let mut c = vec![1, 0];
    c.extend_from_slice(&grupo.to_be_bytes());
    c.extend_from_slice(&(pares.len() as u16).to_le_bytes());
    pares.iter().for_each(|p| c.extend_from_slice(&p.to_be_bytes()));
    c.extend_from_slice(&(acuerdos.len() as u16).to_le_bytes());
    acuerdos.iter().for_each(|p| c.extend_from_slice(&p.to_be_bytes()));
    c.extend_from_slice(&capacidades.to_le_bytes());
    elemento(48, &c)
}

/// La respuesta del kernel por una red, como la manda al pedir la lista.
fn respuesta_de_red(bssid: [u8; 6], nombre: &[u8], frecuencia: u32, mbm: i32, capacidad: u16, extras: &[u8], conectada: bool) -> Vec<u8> {
    let mut ies = elemento(0, nombre);
    ies.extend_from_slice(extras);
    let mut bss = Atributos::nuevo().bytes(1, &bssid).u32(2, frecuencia).u16(5, capacidad).bytes(6, &ies).u32(7, mbm as u32).u32(10, 1200);
    if conectada {
        bss = bss.u32(9, 1);
    }
    Atributos::nuevo().u32(nl::ATTR_IFINDEX, 3).anidado(nl::ATTR_BSS, bss).0
}

#[test]
fn una_red_se_lee_con_su_nombre_senal_y_seguridad() {
    let casa = respuesta_de_red([2, 0, 0, 0, 0, 1], b"casa", 2437, -5300, 0x0411, &rsn(nl::CIFRADO_CCMP, &[nl::CIFRADO_CCMP], &[nl::ACUERDO_PSK], 0), true);
    let r = nl::leer_red(&casa).unwrap();
    assert_eq!(r.nombre_legible(), "casa");
    assert_eq!((r.bssid, r.frecuencia, r.senal, r.barras()), ([2, 0, 0, 0, 0, 1], 2437, -53, 4));
    assert_eq!(r.seguridad, Seguridad::Wpa2);
    assert!(r.conectada);
    assert_eq!(r.vista_hace_ms, 1200);
    assert_eq!(r.rsn.as_ref().unwrap().grupo, nl::CIFRADO_CCMP);

    let cafe = nl::leer_red(&respuesta_de_red([2, 0, 0, 0, 0, 2], b"cafe", 5180, -8100, 0x0401, &[], false)).unwrap();
    assert_eq!((cafe.seguridad, cafe.barras(), cafe.conectada), (Seguridad::Abierta, 1, false));
    // Una red oculta manda su nombre en ceros: queda sin nombre.
    let oculta = nl::leer_red(&respuesta_de_red([2, 0, 0, 0, 0, 3], &[0, 0, 0, 0], 2412, -6000, 0x0411, &[], false)).unwrap();
    assert!(oculta.nombre.is_empty());
    // Sin la parte de la red, no hay red.
    assert!(nl::leer_red(&Atributos::nuevo().u32(nl::ATTR_IFINDEX, 3).0).is_none());
}

#[test]
fn la_seguridad_se_clasifica_por_lo_que_la_red_anuncia() {
    let de = |extras: &[u8], cifrada: bool| nl::seguridad_de(extras, cifrada).0;
    let (ccmp, tkip) = (nl::CIFRADO_CCMP, nl::CIFRADO_TKIP);
    assert_eq!(de(&[], false), Seguridad::Abierta);
    // Pide cifrado sin decir cuál: WEP.
    assert_eq!(de(&[], true), Seguridad::Antigua);
    // La primera WPA, en su elemento del fabricante.
    assert_eq!(de(&elemento(221, &[0x00, 0x50, 0xf2, 0x01, 1, 0]), true), Seguridad::Antigua);
    assert_eq!(de(&rsn(ccmp, &[ccmp], &[nl::ACUERDO_PSK], 0), true), Seguridad::Wpa2);
    // Mixta WPA/WPA2: grupo TKIP, pares TKIP y CCMP. Sirve: se usa CCMP para lo propio.
    assert_eq!(de(&rsn(tkip, &[tkip, ccmp], &[nl::ACUERDO_PSK], 0), true), Seguridad::Wpa2);
    // WPA2 que solo ofrece TKIP: no.
    assert_eq!(de(&rsn(tkip, &[tkip], &[nl::ACUERDO_PSK], 0), true), Seguridad::Antigua);
    // Mixta WPA2/WPA3 (protección de gestión posible, no exigida): se entra como WPA2.
    assert_eq!(de(&rsn(ccmp, &[ccmp], &[nl::ACUERDO_PSK, nl::ACUERDO_SAE], 0x0080), true), Seguridad::Wpa2);
    // Solo WPA3, o WPA2 que exige la protección de gestión.
    assert_eq!(de(&rsn(ccmp, &[ccmp], &[nl::ACUERDO_SAE], 0x00c0), true), Seguridad::Wpa3);
    assert_eq!(de(&rsn(ccmp, &[ccmp], &[nl::ACUERDO_PSK], 0x00c0), true), Seguridad::Wpa3);
    assert_eq!(de(&rsn(ccmp, &[ccmp], &[nl::ACUERDO_8021X], 0), true), Seguridad::Empresa);
    // Un elemento RSN cortado tras el grupo toma lo que la norma da por defecto.
    let corto = nl::leer_rsn(&[1, 0, 0x00, 0x0f, 0xac, 4, 0, 0]).unwrap();
    assert_eq!((corto.pares.len(), corto.acuerdos), (0, vec![nl::ACUERDO_8021X]));
    assert!(nl::leer_rsn(&[2, 0, 0, 0, 0, 0, 0, 0]).is_none(), "otra versión no se entiende");
}

fn red(nombre: &str, ultimo: u8, senal: i32, seguridad: Seguridad, conectada: bool) -> Red {
    Red { bssid: [2, 0, 0, 0, 0, ultimo], nombre: nombre.as_bytes().to_vec(), frecuencia: 2412, senal, seguridad, rsn: None, anuncio: None, conectada, vista_hace_ms: 0 }
}

#[test]
fn los_puntos_de_una_misma_red_se_juntan() {
    let lista = nl::agrupar(vec![
        red("casa", 1, -70, Seguridad::Wpa2, false),
        red("casa", 2, -50, Seguridad::Wpa2, false),
        red("", 3, -30, Seguridad::Wpa2, false),
        red("cafe", 4, -60, Seguridad::Abierta, true),
        red("casa", 5, -40, Seguridad::Abierta, false),
    ]);
    // Primero la conectada; después, por señal. La oculta no aparece. «casa» abierta es otra red.
    let vista: Vec<(String, u8)> = lista.iter().map(|r| (r.nombre_legible(), r.bssid[5])).collect();
    assert_eq!(vista, vec![("cafe".to_string(), 4), ("casa".to_string(), 5), ("casa".to_string(), 2)]);
}

#[test]
fn los_avisos_del_kernel_se_entienden() {
    let de = |orden: u8, a: Atributos| nl::leer_aviso(orden, &a.0, 3);
    let base = || Atributos::nuevo().u32(nl::ATTR_IFINDEX, 3);
    assert_eq!(de(nl::CMD_NEW_SCAN_RESULTS, base()), Some(Aviso::BusquedaLista));
    assert_eq!(de(nl::CMD_SCAN_ABORTED, base()), Some(Aviso::BusquedaAbortada));
    assert_eq!(de(nl::CMD_CONNECT, base().bytes(nl::ATTR_MAC, &[2, 0, 0, 0, 0, 1]).u16(nl::ATTR_STATUS_CODE, 0)), Some(Aviso::Conexion { bssid: Some([2, 0, 0, 0, 0, 1]), estado: 0, sin_respuesta: false, presentacion: None }));
    assert_eq!(de(nl::CMD_CONNECT, base().u16(nl::ATTR_STATUS_CODE, 15).bandera(nl::ATTR_TIMED_OUT)), Some(Aviso::Conexion { bssid: None, estado: 15, sin_respuesta: true, presentacion: None }));
    // Si el kernel cuenta con qué datos se presentó el chip, se saca de ahí su elemento RSN.
    let enviados = [elemento(0, b"casa"), nl::RSN_PROPIO.to_vec(), elemento(45, &[1, 2, 3])].concat();
    assert_eq!(
        de(nl::CMD_CONNECT, base().u16(nl::ATTR_STATUS_CODE, 0).bytes(nl::ATTR_REQ_IE, &enviados)),
        Some(Aviso::Conexion { bssid: None, estado: 0, sin_respuesta: false, presentacion: Some(nl::RSN_PROPIO.to_vec()) })
    );
    assert_eq!(de(nl::CMD_DISCONNECT, base().u16(nl::ATTR_REASON_CODE, 2).bandera(nl::ATTR_DISCONNECTED_BY_AP)), Some(Aviso::Desconexion { razon: 2, por_la_red: true }));
    // Los de otra interfaz, y las órdenes que no interesan, se dejan pasar.
    assert_eq!(nl::leer_aviso(nl::CMD_NEW_SCAN_RESULTS, &Atributos::nuevo().u32(nl::ATTR_IFINDEX, 9).0, 3), None);
    assert_eq!(de(nl::CMD_GET_INTERFACE, base()), None);
}

#[test]
fn el_pedido_de_conexion_lleva_lo_que_la_red_pide() {
    let mut casa = red("casa", 1, -50, Seguridad::Wpa2, false);
    casa.rsn = Some(nl::Rsn { grupo: nl::CIFRADO_TKIP, pares: vec![nl::CIFRADO_TKIP, nl::CIFRADO_CCMP], acuerdos: vec![nl::ACUERDO_PSK], exige_proteccion: false });
    let a = nl::pedido_de_conexion(3, &casa, true).0;
    assert_eq!(atributo(&a, nl::ATTR_SSID), Some(&b"casa"[..]));
    assert_eq!(atributo(&a, nl::ATTR_MAC), Some(&[2, 0, 0, 0, 0, 1][..]));
    assert_eq!(atributo(&a, nl::ATTR_CIPHER_SUITES_PAIRWISE).and_then(a_u32), Some(nl::CIFRADO_CCMP));
    // En una red mixta, el cifrado de grupo es el que la red anuncia.
    assert_eq!(atributo(&a, nl::ATTR_CIPHER_SUITE_GROUP).and_then(a_u32), Some(nl::CIFRADO_TKIP));
    assert_eq!(atributo(&a, nl::ATTR_AKM_SUITES).and_then(a_u32), Some(nl::ACUERDO_PSK));
    assert!(atributo(&a, nl::ATTR_PRIVACY).is_some() && atributo(&a, nl::ATTR_CONTROL_PORT).is_some());
    // El elemento RSN propio va entero y es el mismo que se repite al acordar las claves.
    let propio = atributo(&a, nl::ATTR_IE).unwrap();
    assert_eq!(propio, &nl::rsn_para(&casa)[..]);
    assert_eq!(nl::leer_rsn(&propio[2..]).unwrap(), nl::Rsn { grupo: nl::CIFRADO_TKIP, pares: vec![nl::CIFRADO_CCMP], acuerdos: vec![nl::ACUERDO_PSK], exige_proteccion: false });
    // A una red abierta no se le manda nada de claves.
    let abierta = nl::pedido_de_conexion(3, &red("cafe", 4, -60, Seguridad::Abierta, false), false).0;
    assert!(atributo(&abierta, nl::ATTR_IE).is_none() && atributo(&abierta, nl::ATTR_PRIVACY).is_none());
}

#[test]
fn las_claves_se_entregan_con_su_tipo() {
    let par = nl::pedido_de_clave(3, &[2, 0, 0, 0, 0, 1], true, 0, nl::CIFRADO_CCMP, &[7; 16], &[]).0;
    let k = atributo(&par, nl::ATTR_KEY).unwrap();
    assert_eq!(atributo(k, nl::KEY_DATA), Some(&[7u8; 16][..]));
    assert_eq!(atributo(k, nl::KEY_TYPE).and_then(a_u32), Some(nl::KEYTYPE_PAIRWISE));
    assert!(atributo(k, nl::KEY_SEQ).is_none());
    assert_eq!(atributo(&par, nl::ATTR_MAC), Some(&[2, 0, 0, 0, 0, 1][..]));
    // La del grupo no lleva dirección, y sí el contador con que la red va.
    let grupo = nl::pedido_de_clave(3, &[2, 0, 0, 0, 0, 1], false, 2, nl::CIFRADO_CCMP, &[9; 16], &[1, 0, 0, 0, 0, 0]).0;
    let k = atributo(&grupo, nl::ATTR_KEY).unwrap();
    assert_eq!(atributo(k, nl::KEY_IDX), Some(&[2u8][..]));
    assert_eq!(atributo(k, nl::KEY_TYPE).and_then(a_u32), Some(nl::KEYTYPE_GROUP));
    assert_eq!(atributo(k, nl::KEY_SEQ), Some(&[1u8, 0, 0, 0, 0, 0][..]));
    assert!(atributo(&grupo, nl::ATTR_MAC).is_none());
}

/// Contra el Wi-Fi de este mismo computador, si tiene: preguntar por nl80211 y leer las redes
/// que el kernel ya tiene anotadas (no pide permisos ni cambia nada). No muestra sus nombres.
///   OXIDO_WIFI=wlan0 cargo test --lib el_wifi_de_este_computador -- --ignored --nocapture
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[ignore = "necesita un computador con Wi-Fi"]
fn el_wifi_de_este_computador() {
    let interfaz = std::env::var("OXIDO_WIFI").expect("OXIDO_WIFI=<interfaz>");
    let mut radio = crate::wifi::radio::Radio::abrir(&interfaz).expect("abrir nl80211");
    let redes = radio.redes().expect("leer las redes");
    println!("interfaz {} (número {}): {} puntos de acceso anotados", interfaz, radio.indice, redes.len());
    for r in nl::agrupar(redes) {
        println!("  {} letras · {} MHz · {} dBm · {}{}", r.nombre.len(), r.frecuencia, r.senal, r.seguridad.nombre(), if r.conectada { " · conectada" } else { "" });
    }
    println!("dirección física: {} bytes leídos", crate::wifi::interfaz::direccion_fisica(&interfaz).map(|d| d.len()).unwrap_or(0));
    assert!(crate::wifi::interfaz::encendida(&interfaz).is_ok());
}

// ---------- El acuerdo de claves WPA2 ----------

use crate::wifi::wpa::{self, Acuerdo, Clave, Falla};

fn hex(texto: &str) -> Vec<u8> {
    let limpio: Vec<u8> = texto.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    limpio.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect()
}

#[test]
fn la_clave_maestra_sale_como_dice_la_norma() {
    // El ejemplo de la norma IEEE 802.11i: clave «password», red «IEEE».
    assert_eq!(wpa::clave_maestra("password", b"IEEE").to_vec(), hex("f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e"));
    assert!(wpa::clave_valida("12345678") && wpa::clave_valida(&"a".repeat(63)));
    assert!(!wpa::clave_valida("1234567") && !wpa::clave_valida(&"a".repeat(64)) && !wpa::clave_valida("contraseña"));
}

#[test]
fn las_claves_de_conexion_coinciden_con_otro_calculo() {
    // Los mismos datos pasados por otra implementación (HMAC-SHA1 de Python), anotados aquí.
    let maestra: [u8; 32] = hex("0dc0d6eb90555ed6419756b9a15ec3e3209b63df707dd508d14581f8982721af").try_into().unwrap();
    let de_la_red: [u8; 32] = hex("e0e1e2e3e4e5e6e7e8e9f0f1f2f3f4f5f6f7f8f9000102030405060708090a0b").try_into().unwrap();
    let del_equipo: [u8; 32] = hex("c0c1c2c3c4c5c6c7c8c9d0d1d2d3d4d5d6d7d8d9e0e1e2e3e4e5e6e7e8e9f0f1").try_into().unwrap();
    let k = wpa::claves_de_conexion(&maestra, &[0xa0, 0xa1, 0xa1, 0xa3, 0xa4, 0xa5], &[0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5], &de_la_red, &del_equipo);
    assert_eq!(k.firma.to_vec(), hex("ee7f0df0fb0d3157654a300b4a2111e7"));
    assert_eq!(k.sobre.to_vec(), hex("67f1d106ad15129036b33b8376c2f7db"));
    assert_eq!(k.trafico.to_vec(), hex("0904064193102ad3992077ca0dbe2c33"));
}

#[test]
fn el_sobre_de_claves_se_abre_como_en_su_norma() {
    // RFC 3394, ejemplo 4.1.
    let clave: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
    let sobre = hex("1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5");
    assert_eq!(wpa::abrir_sobre(&clave, &sobre), Some(hex("00112233445566778899aabbccddeeff")));
    // Con otra clave, o con un byte cambiado, no se abre.
    assert_eq!(wpa::abrir_sobre(&[9; 16], &sobre), None);
    let mut danado = sobre.clone();
    danado[20] ^= 1;
    assert_eq!(wpa::abrir_sobre(&clave, &danado), None);
    assert_eq!(wpa::abrir_sobre(&clave, &sobre[..20]), None);
    // Y lo que cierra la red de mentira de estas pruebas se abre igual.
    assert_eq!(cerrar_sobre(&clave, &hex("00112233445566778899aabbccddeeff")), sobre);
}

/// Cierra un sobre de claves AES (RFC 3394): lo que hace la red con la clave del grupo.
fn cerrar_sobre(clave: &[u8; 16], contenido: &[u8]) -> Vec<u8> {
    use aes::cipher::{BlockEncrypt, KeyInit};
    let cifra = aes::Aes128::new(clave.into());
    let n = contenido.len() / 8;
    let mut a = [0xa6u8; 8];
    let mut r: Vec<[u8; 8]> = contenido.chunks_exact(8).map(|c| c.try_into().unwrap()).collect();
    for j in 0..6 {
        for i in 0..n {
            let mut bloque = [0u8; 16];
            bloque[..8].copy_from_slice(&a);
            bloque[8..].copy_from_slice(&r[i]);
            cifra.encrypt_block((&mut bloque).into());
            a = (u64::from_be_bytes(bloque[..8].try_into().unwrap()) ^ (n * j + i + 1) as u64).to_be_bytes();
            r[i].copy_from_slice(&bloque[8..]);
        }
    }
    [&a[..], &r.concat()].concat()
}

const EQUIPO: [u8; 6] = [2, 0, 0, 0, 0, 0x10];
const PUNTO: [u8; 6] = [2, 0, 0, 0, 0, 0x01];

/// Una red de mentira: el otro lado del acuerdo, escrito aparte del código que se prueba.
struct RedDePrueba {
    maestra: [u8; 32],
    numero: [u8; 32],
    contador: u64,
    claves: Option<wpa::ClavesDeConexion>,
    anuncio: Vec<u8>,
    grupo: (u8, Vec<u8>),
}

impl RedDePrueba {
    fn nueva(clave: &str) -> RedDePrueba {
        RedDePrueba { maestra: wpa::clave_maestra(clave, b"casa"), numero: [0x5a; 32], contador: 0, claves: None, anuncio: rsn(nl::CIFRADO_CCMP, &[nl::CIFRADO_CCMP], &[nl::ACUERDO_PSK], 0), grupo: (1, vec![0x77; 16]) }
    }

    fn primero(&mut self) -> Vec<u8> {
        self.contador += 1;
        wpa::armar(2 | 0x0008 | 0x0080, self.contador, &self.numero, &[], None)
    }

    /// Recibe el segundo mensaje: deriva las claves y dice si la firma del equipo es buena.
    fn recibir_segundo(&mut self, trama: &[u8]) -> bool {
        let m = wpa::Mensaje::leer(trama).unwrap();
        let claves = wpa::claves_de_conexion(&self.maestra, &PUNTO, &EQUIPO, &self.numero, &m.numero);
        let buena = wpa::firma_valida(trama, &claves.firma) && m.contador == self.contador;
        self.claves = buena.then_some(claves);
        buena
    }

    /// Los datos con la clave del grupo (y, si se pide, lo que la red anuncia), ya en su sobre.
    fn sobre(&self, con_anuncio: bool) -> Vec<u8> {
        let mut datos = if con_anuncio { self.anuncio.clone() } else { Vec::new() };
        let mut kde = vec![0x00, 0x0f, 0xac, 0x01, self.grupo.0, 0];
        kde.extend_from_slice(&self.grupo.1);
        datos.extend_from_slice(&elemento(0xdd, &kde));
        // Relleno hasta un múltiplo de ocho: un 0xdd y ceros.
        if datos.len() % 8 != 0 {
            datos.push(0xdd);
            while datos.len() % 8 != 0 {
                datos.push(0);
            }
        }
        cerrar_sobre(&self.claves.as_ref().unwrap().sobre, &datos)
    }

    fn firmado(&mut self, info: u16, datos: &[u8]) -> Vec<u8> {
        self.contador += 1;
        let mut t = wpa::armar(info, self.contador, &self.numero, datos, None);
        t[65..71].copy_from_slice(&[9, 0, 0, 0, 0, 0]);
        wpa::firmar(&mut t, &self.claves.as_ref().unwrap().firma);
        t
    }

    fn tercero(&mut self) -> Vec<u8> {
        let sobre = self.sobre(true);
        self.firmado(2 | 0x0008 | 0x0040 | 0x0080 | 0x0100 | 0x0200 | 0x1000, &sobre)
    }

    fn cambio_de_grupo(&mut self, numero: u8, clave: Vec<u8>) -> Vec<u8> {
        self.grupo = (numero, clave);
        let sobre = self.sobre(false);
        self.firmado(2 | 0x0080 | 0x0100 | 0x0200 | 0x1000, &sobre)
    }

    /// ¿Es un mensaje bien firmado por el equipo, con el contador del último que se le mandó?
    fn acepta(&self, trama: &[u8]) -> bool {
        wpa::firma_valida(trama, &self.claves.as_ref().unwrap().firma) && wpa::Mensaje::leer(trama).unwrap().contador == self.contador
    }
}

fn acuerdo(clave: &str, red: &RedDePrueba) -> Acuerdo {
    Acuerdo::nuevo(wpa::clave_maestra(clave, b"casa"), EQUIPO, PUNTO, &nl::RSN_PROPIO, Some(red.anuncio.clone()), [0x11; 32])
}

#[test]
fn el_acuerdo_completo_entrega_las_dos_claves() {
    let mut red = RedDePrueba::nueva("clave de la casa");
    let mut a = acuerdo("clave de la casa", &red);
    // 1 → 2: el equipo contesta con su número, firmado, y repite cómo se presentó.
    let paso = a.recibir(&red.primero()).unwrap();
    let segundo = paso.responder.unwrap();
    assert!(paso.claves.is_empty() && !paso.listo);
    assert_eq!(wpa::Mensaje::leer(&segundo).unwrap().datos, nl::RSN_PROPIO);
    assert!(red.recibir_segundo(&segundo), "la red acepta la firma del equipo");
    // 3 → 4: llegan las claves y el equipo confirma.
    let paso = a.recibir(&red.tercero()).unwrap();
    assert!(paso.listo && a.listo());
    assert!(red.acepta(paso.responder.as_ref().unwrap()));
    assert_eq!(paso.claves, vec![Clave::Par(red.claves.as_ref().unwrap().trafico), Clave::Grupo { numero: 1, clave: vec![0x77; 16], contador: [9, 0, 0, 0, 0, 0] }]);
    // Las claves no aparecen al mostrarlas (un registro, una prueba que falla).
    assert_eq!(format!("{:?}", paso.claves), "[Par(…), Grupo(número 1, 16 bytes)]");
}

#[test]
fn con_la_clave_equivocada_la_red_no_acepta_y_se_nota() {
    let mut red = RedDePrueba::nueva("clave de la casa");
    let mut a = acuerdo("otra clave más", &red);
    for vez in 1..=3 {
        let segundo = a.recibir(&red.primero()).unwrap().responder.unwrap();
        assert!(!red.recibir_segundo(&segundo), "la firma no le calza a la red");
        // La red insiste con su primer mensaje: el equipo lleva la cuenta.
        assert_eq!(a.primeros, vez);
    }
    assert!(!a.listo());
}

#[test]
fn un_tercer_mensaje_repetido_no_vuelve_a_entregar_las_claves() {
    let mut red = RedDePrueba::nueva("clave de la casa");
    let mut a = acuerdo("clave de la casa", &red);
    let segundo = a.recibir(&red.primero()).unwrap().responder.unwrap();
    red.recibir_segundo(&segundo);
    let tercero = red.tercero();
    assert_eq!(a.recibir(&tercero).unwrap().claves.len(), 2);
    // El mismo mensaje otra vez, tal cual (alguien lo grabó y lo repite): se rechaza.
    assert_eq!(a.recibir(&tercero), Err(Falla::Repetido));
    // La red lo manda de nuevo porque no le llegó la respuesta (contador nuevo): se contesta,
    // pero no hay claves que volver a poner.
    let paso = a.recibir(&red.tercero()).unwrap();
    assert!(red.acepta(paso.responder.as_ref().unwrap()));
    assert!(paso.claves.is_empty() && paso.listo);
}

#[test]
fn los_mensajes_falsos_se_rechazan() {
    let mut red = RedDePrueba::nueva("clave de la casa");
    let mut a = acuerdo("clave de la casa", &red);
    // Un tercero antes de tiempo.
    red.claves = Some(wpa::claves_de_conexion(&red.maestra, &PUNTO, &EQUIPO, &red.numero, &[0; 32]));
    assert_eq!(a.recibir(&red.tercero()), Err(Falla::FueraDeOrden));
    let segundo = a.recibir(&red.primero()).unwrap().responder.unwrap();
    red.recibir_segundo(&segundo);
    // Un tercero con un byte cambiado: la firma no calza.
    let mut tercero = red.tercero();
    let ultimo = tercero.len() - 1;
    tercero[ultimo] ^= 1;
    assert_eq!(a.recibir(&tercero), Err(Falla::FirmaMala));
    // Uno firmado por quien no conoce la clave.
    let buenas = red.claves.clone();
    red.claves = Some(wpa::ClavesDeConexion { firma: [1; 16], sobre: [2; 16], trafico: [3; 16] });
    assert_eq!(a.recibir(&red.tercero()), Err(Falla::FirmaMala));
    red.claves = buenas;
    // La red anuncia ahora otra seguridad que cuando se la encontró: no se sigue.
    red.anuncio = rsn(nl::CIFRADO_TKIP, &[nl::CIFRADO_TKIP], &[nl::ACUERDO_PSK], 0);
    assert_eq!(a.recibir(&red.tercero()), Err(Falla::AnuncioDistinto));
    assert!(!a.listo());
    // Lo que no es un acuerdo de claves se deja pasar sin hacer nada.
    assert_eq!(a.recibir(&[1, 0, 0, 5, 1, 2, 3, 4, 5]).unwrap(), wpa::Paso::default());
    // La variante de la primera WPA (firma MD5, cifrado RC4) se rechaza diciendo cuál era.
    let mut viejo = red.primero();
    viejo[4] = 254;
    viejo[6] = (viejo[6] & !7) | 1;
    assert_eq!(a.recibir(&viejo), Err(Falla::VarianteSinSoporte { tipo: 254, version: 1 }));
}

#[test]
fn la_red_cambia_la_clave_del_grupo() {
    let mut red = RedDePrueba::nueva("clave de la casa");
    let mut a = acuerdo("clave de la casa", &red);
    // Antes de terminar el acuerdo, un cambio de grupo no corresponde.
    let segundo = a.recibir(&red.primero()).unwrap().responder.unwrap();
    red.recibir_segundo(&segundo);
    let temprano = red.cambio_de_grupo(2, vec![0x88; 16]);
    assert_eq!(a.recibir(&temprano), Err(Falla::FueraDeOrden));
    red.grupo = (1, vec![0x77; 16]);
    a.recibir(&red.tercero()).unwrap();
    // Ahora sí: llega la clave nueva, con su número, y el equipo confirma.
    let paso = a.recibir(&red.cambio_de_grupo(2, vec![0x88; 16])).unwrap();
    assert!(red.acepta(paso.responder.as_ref().unwrap()));
    assert_eq!(paso.claves, vec![Clave::Grupo { numero: 2, clave: vec![0x88; 16], contador: [9, 0, 0, 0, 0, 0] }]);
    // Un primer mensaje falso a mitad de conexión (no va firmado: cualquiera puede mandarlo) no
    // bota las claves vigentes: el siguiente cambio de grupo de la red verdadera sigue valiendo.
    let falso = wpa::armar(2 | 0x0008 | 0x0080, 1000, &[0x66; 32], &[], None);
    assert!(a.recibir(&falso).unwrap().responder.is_some());
    red.contador = 1000;
    let paso = a.recibir(&red.cambio_de_grupo(3, vec![0x99; 16])).unwrap();
    assert_eq!(paso.claves.len(), 1);
}

// ---------- Pedir dirección (DHCP) ----------

use crate::wifi::dhcp::{self, Concesion, Respuesta};
use std::net::Ipv4Addr;

/// Lo que contesta un servidor: tipo, la dirección que entrega y sus opciones.
fn respuesta_dhcp(tipo: u8, sesion: u32, fisica: &[u8; 6], ip: [u8; 4], opciones: &[u8]) -> Vec<u8> {
    let mut p = vec![0u8; 236];
    p[0] = 2;
    p[1] = 1;
    p[2] = 6;
    p[4..8].copy_from_slice(&sesion.to_be_bytes());
    p[16..20].copy_from_slice(&ip);
    p[28..34].copy_from_slice(fisica);
    p.extend_from_slice(&[99, 130, 83, 99, 53, 1, tipo]);
    p.extend_from_slice(opciones);
    p.push(255);
    p
}

#[test]
fn el_pedido_de_direccion_dice_lo_minimo() {
    let p = dhcp::descubrir(0x1234_5678, &EQUIPO);
    assert_eq!(p.len(), 300);
    assert_eq!((p[0], p[1], p[2]), (1, 1, 6));
    assert_eq!(&p[4..8], &[0x12, 0x34, 0x56, 0x78]);
    assert_eq!(&p[28..34], &EQUIPO);
    // Tras la marca van solo: el tipo, qué se quiere saber y el fin. Ni nombre del equipo (12),
    // ni identificador (61), ni marca del sistema (60).
    assert_eq!(&p[236..250], &[99, 130, 83, 99, 53, 1, 1, 55, 4, 1, 3, 6, 51, 255]);
    assert!(p[250..].iter().all(|b| *b == 0));
    // Al pedir la ofrecida, se nombra la dirección y quién la ofreció.
    let oferta = Concesion { ip: Ipv4Addr::new(192, 168, 1, 23), mascara: Ipv4Addr::new(255, 255, 255, 0), puerta: None, dns: vec![], servidor: Ipv4Addr::new(192, 168, 1, 1), duracion: 3600 };
    let p = dhcp::pedir(7, &EQUIPO, &oferta);
    assert_eq!(&p[240..255], &[53, 1, 3, 50, 4, 192, 168, 1, 23, 54, 4, 192, 168, 1, 1]);
    // Al renovar, la dirección va en el campo de «la que tengo» y no se nombra servidor.
    let p = dhcp::renovar(7, &EQUIPO, Ipv4Addr::new(192, 168, 1, 23));
    assert_eq!(&p[12..16], &[192, 168, 1, 23]);
    assert_eq!(&p[240..244], &[53, 1, 3, 55]);
}

#[test]
fn la_respuesta_de_la_red_se_lee_entera() {
    let opciones = [1, 4, 255, 255, 255, 0, 3, 4, 192, 168, 1, 1, 6, 8, 192, 168, 1, 1, 9, 9, 9, 9, 51, 4, 0, 0, 14, 16, 54, 4, 192, 168, 1, 1, 0, 0, 15, 3, b'l', b'a', b'n'];
    let esperada = Concesion {
        ip: Ipv4Addr::new(192, 168, 1, 23),
        mascara: Ipv4Addr::new(255, 255, 255, 0),
        puerta: Some(Ipv4Addr::new(192, 168, 1, 1)),
        dns: vec![Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(9, 9, 9, 9)],
        servidor: Ipv4Addr::new(192, 168, 1, 1),
        duracion: 3600,
    };
    assert_eq!(dhcp::leer(&respuesta_dhcp(2, 7, &EQUIPO, [192, 168, 1, 23], &opciones), 7, &EQUIPO), Some(Respuesta::Oferta(esperada.clone())));
    assert_eq!(dhcp::leer(&respuesta_dhcp(5, 7, &EQUIPO, [192, 168, 1, 23], &opciones), 7, &EQUIPO), Some(Respuesta::Aceptada(esperada)));
    assert_eq!(dhcp::leer(&respuesta_dhcp(6, 7, &EQUIPO, [0, 0, 0, 0], &[]), 7, &EQUIPO), Some(Respuesta::Rechazada));
    // De otra sesión, para otro equipo, o cortada: no es para nosotros.
    let buena = respuesta_dhcp(5, 7, &EQUIPO, [192, 168, 1, 23], &opciones);
    assert_eq!(dhcp::leer(&buena, 8, &EQUIPO), None);
    assert_eq!(dhcp::leer(&buena, 7, &PUNTO), None);
    assert_eq!(dhcp::leer(&buena[..200], 7, &EQUIPO), None);
    // Una opción que dice ser más larga que el paquete no hace leer más allá.
    assert_eq!(dhcp::leer(&respuesta_dhcp(5, 7, &EQUIPO, [192, 168, 1, 23], &[6, 200, 1, 2]), 7, &EQUIPO), None);
    // Sin máscara se toma la de la clase; una puerta fuera de la red local se descarta; y una
    // dirección que no puede ser de un equipo no se acepta.
    let Some(Respuesta::Aceptada(c)) = dhcp::leer(&respuesta_dhcp(5, 7, &EQUIPO, [10, 0, 0, 9], &[3, 4, 172, 16, 0, 1]), 7, &EQUIPO) else { panic!() };
    assert_eq!((c.mascara, c.puerta), (Ipv4Addr::new(255, 0, 0, 0), None));
    assert_eq!(dhcp::leer(&respuesta_dhcp(5, 7, &EQUIPO, [255, 255, 255, 255], &[]), 7, &EQUIPO), None);
}

#[test]
fn los_paquetes_van_con_sus_cabeceras_y_sumas() {
    let pedido = dhcp::descubrir(7, &EQUIPO);
    let paquete = dhcp::envolver(&pedido);
    assert_eq!(paquete.len(), 20 + 8 + 300);
    assert_eq!(&paquete[12..20], &[0, 0, 0, 0, 255, 255, 255, 255]);
    assert_eq!((&paquete[20..22], &paquete[22..24]), (&[0, 68][..], &[0, 67][..]));
    // La suma de una cabecera bien armada, sumada con ella misma, da cero.
    let sumar = |b: &[u8]| -> u16 {
        let mut t = 0u32;
        for par in b.chunks(2) {
            t += u16::from_be_bytes([par[0], *par.get(1).unwrap_or(&0)]) as u32;
        }
        while t > 0xffff {
            t = (t & 0xffff) + (t >> 16);
        }
        !(t as u16)
    };
    assert_eq!(sumar(&paquete[..20]), 0);
    let falsa = [&paquete[12..20], &[0, 17, 1, 0x34][..], &paquete[20..]].concat();
    assert_eq!(sumar(&falsa), 0);

    // De vuelta: un paquete del servidor (puerto 67 al 68) entrega lo que trae.
    let mut respuesta = paquete.clone();
    respuesta[20..24].copy_from_slice(&[0, 67, 0, 68]);
    assert_eq!(dhcp::desenvolver(&respuesta), Some(&pedido[..]));
    // Uno que va al revés, otro protocolo, un trozo de un paquete partido o uno cortado: no.
    assert_eq!(dhcp::desenvolver(&paquete), None);
    let mut otro = respuesta.clone();
    otro[9] = 6;
    assert_eq!(dhcp::desenvolver(&otro), None);
    let mut trozo = respuesta.clone();
    trozo[7] = 8;
    assert_eq!(dhcp::desenvolver(&trozo), None);
    assert_eq!(dhcp::desenvolver(&respuesta[..24]), None);
    assert_eq!(dhcp::desenvolver(&[]), None);
}

// ---------- Las redes guardadas ----------

#[test]
fn las_redes_guardadas_se_recuerdan_sin_la_clave_que_se_escribio() {
    use crate::wifi::{escribir_guardadas, leer_guardadas, recordar, Guardada, ARCHIVO};
    let dir = std::env::temp_dir().join(format!("oxido-wifi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(leer_guardadas(&dir).is_empty());
    let maestra = wpa::clave_maestra("la clave de casa", b"casa");
    let mut lista = Vec::new();
    recordar(&mut lista, Guardada::con_clave("casa", &maestra));
    recordar(&mut lista, Guardada::abierta("cafe"));
    // La recién usada va primero; volver a usar una la sube sin repetirla.
    recordar(&mut lista, Guardada::con_clave("casa", &maestra));
    assert_eq!(lista.iter().map(|g| g.nombre.as_str()).collect::<Vec<_>>(), ["casa", "cafe"]);
    escribir_guardadas(&dir, &lista).unwrap();
    let leidas = leer_guardadas(&dir);
    assert_eq!(leidas, lista);
    assert_eq!(leidas[0].clave_maestra(), Some(maestra));
    assert_eq!(leidas[1].clave_maestra(), None);
    // En el disco queda la clave maestra, no lo que escribió la persona; y solo para el dueño.
    let texto = std::fs::read_to_string(dir.join(ARCHIVO)).unwrap();
    assert!(!texto.contains("la clave de casa") && texto.contains(leidas[0].maestra.as_ref().unwrap()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dir.join(ARCHIVO)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // Ni la clave ni la maestra aparecen al mostrar las cosas (un registro, una prueba que falla).
    assert_eq!(format!("{:?}", leidas[0]), "Guardada(\"casa\", con clave)");
    let pedido = crate::wifi::Pedido::Conectar { nombre: "casa".into(), clave: Some("la clave de casa".into()) };
    assert_eq!(format!("{pedido:?}"), "Conectar(\"casa\", con clave)");
    // Un archivo dañado no bota el sistema: se parte de cero. Y una maestra mal escrita no sirve.
    std::fs::write(dir.join(ARCHIVO), b"{no es json").unwrap();
    assert!(leer_guardadas(&dir).is_empty());
    assert_eq!(Guardada { nombre: "x".into(), maestra: Some("zz".into()) }.clave_maestra(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn el_wifi_en_una_palabra() {
    use crate::wifi::{Conexion, Encendido, Enlace, Etapa, RedVista, Wifi};
    let mut w = Wifi::default();
    assert_eq!(w.en_una_palabra(false), "Desactivado");
    assert_eq!(w.en_una_palabra(true), "Encendiendo…");
    w.vista.encendido = Encendido::Listo;
    assert_eq!(w.en_una_palabra(true), "Sin conexión");
    assert_eq!(w.en_una_palabra(false), "Apagando…");
    w.vista.redes = vec![RedVista { nombre: "casa".into(), barras: 3, seguridad: Seguridad::Wpa2, guardada: true, enlace: Enlace::Conectando(Etapa::Claves), aviso: None }];
    assert_eq!(w.en_una_palabra(true), "Conectando…");
    let conexion = |senal| Conexion { nombre: "casa".into(), ip: Ipv4Addr::new(10, 0, 0, 2), mascara: Ipv4Addr::new(255, 0, 0, 0), puerta: None, dns: vec![], senal, velocidad: None, frecuencia: 2437 };
    w.vista.conexion = Some(conexion(Some(-60)));
    assert_eq!(w.en_una_palabra(true), "casa");
    assert_eq!((conexion(Some(-50)).barras(), conexion(Some(-70)).barras(), conexion(Some(-95)).barras(), conexion(None).barras()), (4, 2, 0, 3));
    assert_eq!((conexion(None).banda(), Conexion { frecuencia: 5540, ..conexion(None) }.banda()), ("2,4 GHz", "5 GHz"));
    w.vista.encendido = Encendido::Falla("no".into());
    assert_eq!(w.en_una_palabra(true), "No partió");
}

#[test]
fn la_direccion_fisica_propia_se_elige_una_vez() {
    use crate::wifi::{direccion_privada, ARCHIVO_DE_DIRECCION};
    let dir = std::env::temp_dir().join(format!("oxido-wifi-mac-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // De seis bytes al azar sale una dirección «de uso local» y de un solo equipo…
    let d = direccion_privada(&dir, [0xff, 0x11, 0x22, 0x33, 0x44, 0x55]);
    assert_eq!(d, [0xfe, 0x11, 0x22, 0x33, 0x44, 0x55]);
    assert_eq!(std::fs::read_to_string(dir.join(ARCHIVO_DE_DIRECCION)).unwrap(), "fe:11:22:33:44:55");
    // …que queda guardada: la próxima vez es la misma, venga el azar que venga.
    assert_eq!(direccion_privada(&dir, [1, 2, 3, 4, 5, 6]), d);
    // Si el archivo no trae una dirección que sirva (dañado, o una de fábrica), se elige otra.
    for malo in ["", "no es una dirección", "00:11:22:33:44:55", "03:11:22:33:44:55", "02:00:00:00:00:00"] {
        std::fs::write(dir.join(ARCHIVO_DE_DIRECCION), malo).unwrap();
        assert_eq!(direccion_privada(&dir, [0x10, 2, 3, 4, 5, 6]), [0x12, 2, 3, 4, 5, 6], "{malo:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn el_eco_se_arma_y_se_reconoce_su_respuesta() {
    use crate::wifi::eco;
    let pedido = eco::pedido(0x1234, 7);
    assert_eq!((pedido[0], pedido[1], &pedido[4..8]), (8, 0, &[0x12, 0x34, 0, 7][..]));
    // La respuesta es el mismo mensaje con tipo 0, dentro de un paquete de IP que viene del otro equipo.
    let mut respuesta = pedido.clone();
    respuesta[0] = 0;
    respuesta[2..4].copy_from_slice(&[0, 0]);
    let s = {
        let mut t = 0u32;
        for par in respuesta.chunks(2) {
            t += u16::from_be_bytes([par[0], *par.get(1).unwrap_or(&0)]) as u32;
        }
        while t > 0xffff {
            t = (t & 0xffff) + (t >> 16);
        }
        !(t as u16)
    };
    respuesta[2..4].copy_from_slice(&s.to_be_bytes());
    let mut paquete = vec![0x45, 0, 0, 0, 0, 0, 0, 0, 64, 1, 0, 0, 192, 168, 1, 1, 192, 168, 1, 23];
    paquete.extend_from_slice(&respuesta);
    assert_eq!(eco::es_respuesta(&paquete, 0x1234, 7), Some(Ipv4Addr::new(192, 168, 1, 1)));
    // De otro pedido, con un byte dañado, un pedido en vez de una respuesta, u otro protocolo: no.
    assert_eq!(eco::es_respuesta(&paquete, 0x1234, 8), None);
    assert_eq!(eco::es_respuesta(&paquete, 0x4321, 7), None);
    let mut danado = paquete.clone();
    *danado.last_mut().unwrap() ^= 1;
    assert_eq!(eco::es_respuesta(&danado, 0x1234, 7), None);
    let mut eco_ajeno = vec![0x45, 0, 0, 0, 0, 0, 0, 0, 64, 1, 0, 0, 192, 168, 1, 1, 192, 168, 1, 23];
    eco_ajeno.extend_from_slice(&pedido);
    assert_eq!(eco::es_respuesta(&eco_ajeno, 0x1234, 7), None);
    let mut otro = paquete.clone();
    otro[9] = 17;
    assert_eq!(eco::es_respuesta(&otro, 0x1234, 7), None);
    assert_eq!(eco::es_respuesta(&paquete[..22], 0x1234, 7), None);
}

#[test]
fn la_tabla_del_cortafuegos_tiene_la_forma_que_espera_el_kernel() {
    use crate::wifi::cortafuegos::{cuantas_reglas, tabla};
    let n = |t: &[u8], en: usize| u32::from_ne_bytes(t[en..en + 4].try_into().unwrap());
    let corto = |t: &[u8], en: usize| u16::from_ne_bytes(t[en..en + 2].try_into().unwrap()) as usize;
    let t = tabla(4, 0x1122_3344_5566_7788);
    assert_eq!(&t[..7], b"filter\0");
    // Las tres cadenas de la tabla (entra, pasa, sale), seis reglas, y el cuerpo después de la cabecera.
    assert_eq!((n(&t, 32), n(&t, 36), n(&t, 40) as usize), (0b1110, 6, t.len() - 96));
    assert_eq!((n(&t, 84), u64::from_ne_bytes(t[88..96].try_into().unwrap())), (4, 0x1122_3344_5566_7788));
    let cuerpo = &t[96..];
    // Las reglas se encadenan por su largo, cada una múltiplo de ocho, y llenan justo el cuerpo.
    let mut inicios = Vec::new();
    let mut p = 0;
    while p < cuerpo.len() {
        inicios.push(p);
        let (destino, total) = (corto(cuerpo, p + 88), corto(cuerpo, p + 90));
        assert!(destino >= 112 && total > destino && total % 8 == 0, "regla en {p}");
        p += total;
    }
    assert_eq!((p, inicios.len()), (cuerpo.len(), 6));
    // Qué hace cada una: su veredicto está tras la cabecera de su destino.
    let veredicto = |i: usize| i32::from_ne_bytes(cuerpo[inicios[i] + corto(cuerpo, inicios[i] + 88) + 32..][..4].try_into().unwrap());
    assert_eq!([veredicto(0), veredicto(1), veredicto(2), veredicto(3), veredicto(4)], [-2, -2, -1, -1, -2], "aceptar es −2 y descartar es −1");
    // 1: lo del propio equipo, por «lo» (se compara el nombre entero, con su cero final).
    assert_eq!((&cuerpo[16..19], &cuerpo[48..52]), (&b"lo\0"[..], &[0xff, 0xff, 0xff, 0][..]));
    // 2: lo que es respuesta a algo que salió («state», con los bits de establecida y ligada).
    let r = &cuerpo[inicios[1]..];
    assert_eq!((corto(r, 112), &r[114..120], n(r, 144)), (40, &b"state\0"[..], 0x6));
    assert_eq!(corto(r, 88), 152);
    // Cada cadena empieza donde le toca y termina en su regla sin condiciones.
    let i = |k: usize| inicios[k] as u32;
    assert_eq!([n(&t, 48), n(&t, 68)], [i(0), i(2)], "lo que entra");
    assert_eq!([n(&t, 52), n(&t, 72)], [i(3), i(3)], "lo que pasa de largo");
    assert_eq!([n(&t, 56), n(&t, 76)], [i(4), i(4)], "lo que sale");
    for k in [2, 3, 4] {
        assert!(cuerpo[inicios[k]..inicios[k] + 84].iter().all(|b| *b == 0), "la regla final de una cadena no pone condiciones");
    }
    // La marca del final.
    let f = &cuerpo[inicios[5]..];
    assert_eq!((corto(f, 112), &f[114..119], &f[144..149], f.len()), (64, &b"ERROR"[..], &b"ERROR"[..], 176));
    // Y de lo que contesta el kernel se saca cuántas reglas había.
    let mut informe = [0u8; 84];
    informe[76..80].copy_from_slice(&9u32.to_ne_bytes());
    assert_eq!(cuantas_reglas(&informe), Some(9));
    assert_eq!(cuantas_reglas(&informe[..70]), None);
}

// ---------- La hora por la red ----------

/// La respuesta de un servidor de nombres a una pregunta: repite la pregunta y agrega un alias
/// (que no es una dirección) y las direcciones dadas, con el nombre escrito «por referencia».
fn respuesta_con_direcciones(pregunta: &[u8], direcciones: &[[u8; 4]], error: u8) -> Vec<u8> {
    let mut r = pregunta.to_vec();
    r[2] = 0x81;
    r[3] = 0x80 | error;
    r[6..8].copy_from_slice(&(direcciones.len() as u16 + 1).to_be_bytes());
    // Un alias: nombre por referencia, tipo 5, y un nombre de cuatro letras.
    r.extend([0xC0, 0x0C, 0, 5, 0, 1, 0, 0, 0, 60, 0, 6, 4, b'o', b't', b'r', b'o', 0]);
    for d in direcciones {
        r.extend([0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
        r.extend(d);
    }
    r
}

/// La respuesta de un servidor de hora a una pregunta, diciendo que son las `unix` (segundos desde 1970).
fn respuesta_con_hora(pregunta: &[u8], unix: f64, pasos: u8) -> [u8; 48] {
    let mut r = [0u8; 48];
    r[0] = 0x24; // sin aviso, versión 4, «soy un servidor»
    r[1] = pasos;
    r[24..32].copy_from_slice(&pregunta[40..48]);
    let segundos = (unix.floor() as u64 + 2_208_988_800) as u32;
    let fraccion = ((unix - unix.floor()) * 4_294_967_296.0) as u32;
    for en in [32, 40] {
        r[en..en + 4].copy_from_slice(&segundos.to_be_bytes());
        r[en + 4..en + 8].copy_from_slice(&fraccion.to_be_bytes());
    }
    r
}

#[test]
fn las_preguntas_de_nombre_y_de_hora_y_sus_respuestas() {
    use crate::wifi::hora;
    use std::net::Ipv4Addr;
    // La pregunta por un nombre, byte por byte.
    let p = hora::pregunta_de_nombre(0x1234, "pool.ntp.org").unwrap();
    assert_eq!(p, [0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 4, b'p', b'o', b'o', b'l', 3, b'n', b't', b'p', 3, b'o', b'r', b'g', 0, 0, 1, 0, 1]);
    assert!(hora::pregunta_de_nombre(1, "con espacio.org").is_none() && hora::pregunta_de_nombre(1, "a..b").is_none());
    // La respuesta: las direcciones, saltándose lo que no lo es.
    let r = respuesta_con_direcciones(&p, &[[10, 1, 2, 3], [192, 0, 2, 7]], 0);
    assert_eq!(hora::respuesta_de_nombre(0x1234, &r), Some(vec![Ipv4Addr::new(10, 1, 2, 3), Ipv4Addr::new(192, 0, 2, 7)]));
    // La de otra pregunta, una con error, una pregunta que vuelve tal cual, o una cortada: no valen.
    assert_eq!(hora::respuesta_de_nombre(0x4321, &r), None);
    assert_eq!(hora::respuesta_de_nombre(0x1234, &respuesta_con_direcciones(&p, &[[10, 1, 2, 3]], 3)), None);
    assert_eq!(hora::respuesta_de_nombre(0x1234, &p), None);
    for corte in 0..r.len() {
        let _ = hora::respuesta_de_nombre(0x1234, &r[..corte]);
    }
    assert_eq!(hora::respuesta_de_nombre(0x1234, &r[..r.len() - 2]), None);

    // La pregunta por la hora no lleva la hora del equipo: lleva la marca, y nada más.
    let marca = 0x0123_4567_89AB_CDEF;
    let p = hora::pregunta_de_hora(marca);
    assert_eq!((p[0], &p[1..40], &p[40..]), (0x23, &[0u8; 39][..], &marca.to_be_bytes()[..]));
    // La respuesta trae la hora del servidor, con su fracción.
    let (recibida, contestada) = hora::respuesta_de_hora(marca, &respuesta_con_hora(&p, 1_800_000_000.25, 2)).unwrap();
    assert!((recibida - 1_800_000_000.25).abs() < 1e-6 && (contestada - 1_800_000_000.25).abs() < 1e-6);
    // No valen: la de otra pregunta, la de un servidor que dice no tener la hora, una pregunta
    // que vuelve tal cual, una con aviso de «sin sincronizar», una corta.
    assert!(hora::respuesta_de_hora(marca + 1, &respuesta_con_hora(&p, 1.8e9, 2)).is_none());
    assert!(hora::respuesta_de_hora(marca, &respuesta_con_hora(&p, 1.8e9, 0)).is_none());
    assert!(hora::respuesta_de_hora(marca, &p).is_none());
    let mut sin_hora = respuesta_con_hora(&p, 1.8e9, 2);
    sin_hora[0] |= 0xC0;
    assert!(hora::respuesta_de_hora(marca, &sin_hora).is_none());
    assert!(hora::respuesta_de_hora(marca, &respuesta_con_hora(&p, 1.8e9, 2)[..47]).is_none());
    // Después de 2036 el contador del protocolo da la vuelta: se entiende igual.
    let (_, en_2040) = hora::respuesta_de_hora(marca, &respuesta_con_hora(&p, 2_208_988_800.0, 2)).unwrap();
    assert!((en_2040 - 2_208_988_800.0).abs() < 1e-6);
}

/// De punta a punta, contra un servidor de nombres y uno de hora de mentira en este mismo
/// computador: se busca el servidor, se le pregunta, y el reloj se corrige solo si hace falta.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn la_hora_se_pide_por_la_red_y_se_corrige_solo_si_hace_falta() {
    use crate::wifi::hora;
    use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
    use std::sync::{Arc, Mutex};
    // Qué hora dice el servidor: una fija, o `None` = la de este computador. Y cuántos pasos lo separan de un reloj de verdad.
    let dicho: Arc<Mutex<(Option<f64>, u8)>> = Arc::new(Mutex::new((Some(1_800_000_000.0), 2)));
    let de_nombres = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let de_hora = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let (nombres, puerto) = (de_nombres.local_addr().unwrap(), de_hora.local_addr().unwrap().port());
    std::thread::spawn(move || {
        let mut b = [0u8; 512];
        while let Ok((n, de)) = de_nombres.recv_from(&mut b) {
            let _ = de_nombres.send_to(&respuesta_con_direcciones(&b[..n], &[[127, 0, 0, 1]], 0), de);
        }
    });
    let para_el_servidor = dicho.clone();
    std::thread::spawn(move || {
        let mut b = [0u8; 512];
        while let Ok((n, de)) = de_hora.recv_from(&mut b) {
            let (hora, pasos) = *para_el_servidor.lock().unwrap();
            let hora = hora.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64());
            if n == 48 {
                let _ = de_hora.send_to(&respuesta_con_hora(&b[..n], hora, pasos), de);
            }
        }
    });
    let puesta: Arc<Mutex<Option<f64>>> = Arc::new(Mutex::new(None));
    let poner = |p: Arc<Mutex<Option<f64>>>| move |t: f64| -> std::io::Result<()> {
        *p.lock().unwrap() = Some(t);
        Ok(())
    };
    // El servidor dice que es el año 2027: el reloj de este computador va muy corrido, y se corrige.
    let a = hora::poner_al_dia(None, &[nombres], "pool.ntp.org", puerto, poner(puesta.clone())).unwrap();
    assert!(a.cambiado && a.servidor == Ipv4Addr::LOCALHOST);
    let t = puesta.lock().unwrap().take().expect("se puso el reloj");
    assert!((t - 1_800_000_000.0).abs() < 1.0, "se puso en {t}");
    assert!((a.correccion - (1_800_000_000.0 - std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64())).abs() < 2.0);
    // El servidor dice la misma hora que tiene el computador: no se toca.
    dicho.lock().unwrap().0 = None;
    let a = hora::poner_al_dia(None, &[nombres], "pool.ntp.org", puerto, poner(puesta.clone())).unwrap();
    assert!(!a.cambiado && a.correccion.abs() < 0.3, "{a:?}");
    assert_eq!(*puesta.lock().unwrap(), None);
    // Una hora que no puede ser (el año 2001) no se acepta, ni la de un servidor que dice no tenerla.
    for raro in [(Some(1_000_000_000.0), 2), (Some(1_800_000_000.0), 0)] {
        *dicho.lock().unwrap() = raro;
        assert!(hora::poner_al_dia(None, &[nombres], "pool.ntp.org", puerto, poner(puesta.clone())).is_err());
        assert_eq!(*puesta.lock().unwrap(), None);
    }
    // Sin servidor de nombres, o si nadie contesta, lo dice.
    assert!(hora::poner_al_dia(None, &[], "pool.ntp.org", puerto, poner(puesta.clone())).unwrap_err().contains("nombres"));
    let mudo = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let e = hora::poner_al_dia(None, &[SocketAddr::from(mudo.local_addr().unwrap())], "pool.ntp.org", puerto, poner(puesta.clone())).unwrap_err();
    assert!(e.contains("pool.ntp.org"), "{e}");
}

#[test]
fn lo_que_paso_con_la_hora_se_dice_en_palabras() {
    use crate::wifi::hora::{en_palabras, Ajuste};
    let servidor = std::net::Ipv4Addr::new(192, 0, 2, 1);
    let ajuste = |correccion: f64, cambiado: bool| Some((1_800_000_000, Ajuste { correccion, cambiado, servidor }));
    assert_eq!(en_palabras(&None, &None, false), "Se pregunta al conectarse a una red, y después una vez al día.");
    assert_eq!(en_palabras(&None, &None, true), "Preguntando la hora…");
    assert!(en_palabras(&ajuste(0.1, false), &None, true).ends_with("el reloj estaba en hora."));
    assert!(en_palabras(&ajuste(2.34, true), &None, true).ends_with("el reloj iba 2,3 s atrasado y se corrigió."));
    assert!(en_palabras(&ajuste(-600.0, true), &None, true).ends_with("el reloj iba 10 min adelantado y se corrigió."));
    assert!(en_palabras(&ajuste(86400.0 * 400.0, true), &None, true).ends_with("el reloj iba 400 días atrasado y se corrigió."));
    assert_eq!(en_palabras(&None, &Some("ningún servidor de hora contestó".into()), true), "Todavía no se ha podido: ningún servidor de hora contestó.");
    assert!(en_palabras(&ajuste(0.0, false), &Some("x".into()), true).ends_with("Después no se pudo: x."));
}
