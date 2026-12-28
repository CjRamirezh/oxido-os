//! Pruebas de los documentos por USB: el protocolo MTP del lado del equipo, conversando con un
//! «computador» de mentira que manda lo mismo que uno real y por un cable que imita cómo
//! viajan los paquetes USB (envíos que terminan con un paquete que no viene lleno).

use crate::directo::archivos_usb::mtp::{self, Cambio, Servidor, Tuberias, Vigia};
use crate::directo::archivos_usb::Compartido;
use crate::plataforma::PermisoUsb;
use crate::shell::Vfs;
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};

const PAQUETE: usize = 512;

/// El cable: paquetes en camino en cada sentido.
#[derive(Default)]
struct Cable {
    del_pc: VecDeque<Vec<u8>>,
    al_pc: VecDeque<Vec<u8>>,
    /// El computador pidió cancelar después de que el equipo leyó tantos paquetes.
    cancelar_tras: Option<usize>,
    cancelado: bool,
    /// El computador pide cancelar mientras el equipo espera en esta lectura (contadas desde
    /// uno): la lectura termina igual, con lo próximo que el computador mande.
    cancelar_durante_lectura: Option<usize>,
    lecturas: usize,
    /// Cuando se acaba lo que hay en camino es porque se desenchufó el cable (y no porque el
    /// equipo esté pidiendo de más, que es lo que estas pruebas vigilan).
    se_corta: bool,
}

impl Cable {
    /// El computador manda un envío: paquetes llenos y, al final, el que sobra. Si calzó justo,
    /// manda además un paquete vacío para decir que terminó, como manda USB.
    fn manda(&mut self, datos: &[u8]) {
        self.manda_sin_cerrar(datos);
        if datos.len() % PAQUETE == 0 {
            self.del_pc.push_back(Vec::new());
        }
    }

    /// Paquetes llenos de un envío que todavía no termina.
    fn manda_sin_cerrar(&mut self, datos: &[u8]) {
        for trozo in datos.chunks(PAQUETE) {
            self.del_pc.push_back(trozo.to_vec());
        }
    }

    /// Lo que el equipo mandó hasta cerrar un envío.
    fn recibe(&mut self) -> Vec<u8> {
        let mut envio = Vec::new();
        loop {
            let paquete = self.al_pc.pop_front().expect("el equipo no terminó de mandar un envío");
            let ultimo = paquete.len() < PAQUETE;
            envio.extend(paquete);
            if ultimo {
                return envio;
            }
        }
    }
}

impl Tuberias for Cable {
    fn leer(&mut self, destino: &mut [u8]) -> io::Result<usize> {
        assert!(destino.len() % PAQUETE == 0, "se pidió leer {} bytes: no es múltiplo del paquete, y el kernel botaría lo que sobra", destino.len());
        let mut n = 0;
        loop {
            if self.cancelar_tras == Some(0) {
                self.cancelar_tras = None;
                self.cancelado = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            let Some(paquete) = self.del_pc.pop_front() else {
                if self.se_corta {
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "se desenchufó el cable"));
                }
                if n > 0 {
                    panic!("el equipo se quedaría esperando: pidió {} bytes, llegaron {n} y el envío no terminó", destino.len());
                }
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "el computador no manda nada más"));
            };
            if let Some(quedan) = self.cancelar_tras.as_mut() {
                *quedan -= 1;
            }
            destino[n..n + paquete.len()].copy_from_slice(&paquete);
            n += paquete.len();
            if paquete.len() < PAQUETE || n == destino.len() {
                self.lecturas += 1;
                if self.cancelar_durante_lectura == Some(self.lecturas) {
                    self.cancelado = true;
                }
                return Ok(n);
            }
        }
    }

    fn escribir(&mut self, datos: &[u8]) -> io::Result<()> {
        // Un computador de verdad no escucha mientras no le hayan recibido todo lo que mandó
        // (incluido el paquete vacío con que cierra un envío que calzó justo). Si el equipo le
        // habla antes, los dos se quedan esperando: pasó en la tablet con la primera versión.
        assert!(self.del_pc.is_empty(), "el equipo contesta sin haber leído todo lo que el computador mandó ({} paquetes en camino)", self.del_pc.len());
        for trozo in datos.chunks(PAQUETE) {
            self.al_pc.push_back(trozo.to_vec());
        }
        if datos.is_empty() {
            self.al_pc.push_back(Vec::new());
        }
        Ok(())
    }

    fn paquete(&self) -> usize {
        PAQUETE
    }

    fn cancelado(&mut self) -> bool {
        std::mem::take(&mut self.cancelado)
    }
}

/// El resto del sistema, de mentira: deja pasar o no, y anota lo que le cuentan.
struct Sistema {
    pasa: bool,
    sesiones: Vec<bool>,
    cambios: Vec<Cambio>,
}

impl Vigia for Sistema {
    fn acceso(&mut self) -> bool {
        self.pasa
    }
    fn sesion(&mut self, abierta: bool) {
        self.sesiones.push(abierta);
    }
    fn cambio(&mut self, que: Cambio) {
        self.cambios.push(que);
    }
}

/// Un equipo con su carpeta de documentos y un computador conectado.
struct Mesa {
    carpeta: PathBuf,
    raiz: PathBuf,
    servidor: Servidor,
    cable: Cable,
    sistema: Sistema,
    transaccion: u32,
}

struct Respuesta {
    codigo: u16,
    numeros: Vec<u32>,
    datos: Vec<u8>,
}

fn u16_en(d: &[u8], en: usize) -> u16 {
    u16::from_le_bytes([d[en], d[en + 1]])
}

fn u32_en(d: &[u8], en: usize) -> u32 {
    u32::from_le_bytes([d[en], d[en + 1], d[en + 2], d[en + 3]])
}

fn contenedor(tipo: u16, codigo: u16, transaccion: u32, contenido: &[u8]) -> Vec<u8> {
    let mut c = Vec::new();
    c.extend(((12 + contenido.len()) as u32).to_le_bytes());
    c.extend(tipo.to_le_bytes());
    c.extend(codigo.to_le_bytes());
    c.extend(transaccion.to_le_bytes());
    c.extend(contenido);
    c
}

fn texto_mtp(t: &str) -> Vec<u8> {
    if t.is_empty() {
        return vec![0];
    }
    let letras: Vec<u16> = t.encode_utf16().collect();
    let mut d = vec![letras.len() as u8 + 1];
    for l in letras {
        d.extend(l.to_le_bytes());
    }
    d.extend([0, 0]);
    d
}

fn leer_texto(d: &[u8], en: &mut usize) -> String {
    let n = d[*en] as usize;
    *en += 1;
    let letras: Vec<u16> = (0..n).map(|i| u16_en(d, *en + 2 * i)).filter(|l| *l != 0).collect();
    *en += 2 * n;
    String::from_utf16(&letras).unwrap()
}

/// El anuncio de un archivo o carpeta, como lo arma un computador.
fn anuncio(nombre: &str, tamano: u32, carpeta: bool, fecha: &str) -> Vec<u8> {
    let mut d = Vec::new();
    d.extend(0u32.to_le_bytes());
    d.extend((if carpeta { 0x3001u16 } else { 0x3000 }).to_le_bytes());
    d.extend(0u16.to_le_bytes());
    d.extend(tamano.to_le_bytes());
    d.extend([0u8; 40]);
    d.extend(texto_mtp(nombre));
    d.extend(texto_mtp(""));
    d.extend(texto_mtp(fecha));
    d.extend(texto_mtp(""));
    d
}

impl Mesa {
    fn nueva(nombre: &str) -> Mesa {
        let carpeta = std::env::temp_dir().join(format!("oxido-mtp-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        let raiz = carpeta.join("Documentos");
        std::fs::create_dir_all(&raiz).unwrap();
        let senas = mtp::Senas { fabricante: "Óxido OS".into(), modelo: "SM-T510".into(), version: "0.2".into(), serie: "oxido-prueba".into() };
        let servidor = Servidor::nuevo(senas, vec![("Documentos".into(), raiz.clone())], carpeta.join("recibiendo"));
        Mesa { carpeta, raiz, servidor, cable: Cable::default(), sistema: Sistema { pasa: true, sesiones: Vec::new(), cambios: Vec::new() }, transaccion: 0 }
    }

    fn con_sesion(nombre: &str) -> Mesa {
        let mut m = Mesa::nueva(nombre);
        assert_eq!(m.pide(mtp::OP_ABRIR_SESION, &[1]).codigo, mtp::BIEN);
        m
    }

    fn almacen(&self) -> u32 {
        self.servidor.almacenes()[0].id
    }

    fn orden(&mut self, codigo: u16, numeros: &[u32]) {
        self.transaccion += 1;
        let contenido: Vec<u8> = numeros.iter().flat_map(|n| n.to_le_bytes()).collect();
        let c = contenedor(1, codigo, self.transaccion, &contenido);
        self.cable.manda(&c);
    }

    /// Lo que el equipo contestó a la última orden: datos (si mandó) y la respuesta.
    fn contestado(&mut self) -> Respuesta {
        let mut datos = Vec::new();
        loop {
            let envio = self.cable.recibe();
            assert!(envio.len() >= 12, "el equipo mandó un envío demasiado corto: {} bytes", envio.len());
            assert_eq!(u32_en(&envio, 8), self.transaccion, "la respuesta no repite el número de transacción");
            match u16_en(&envio, 4) {
                2 => {
                    let largo = u32_en(&envio, 0);
                    assert!(largo == u32::MAX || largo as usize == envio.len(), "los datos dicen medir {largo} y miden {}", envio.len());
                    datos = envio[12..].to_vec();
                }
                3 => {
                    assert_eq!(u32_en(&envio, 0) as usize, envio.len());
                    let numeros = envio[12..].chunks(4).map(|c| u32_en(c, 0)).collect();
                    return Respuesta { codigo: u16_en(&envio, 6), numeros, datos };
                }
                otro => panic!("el equipo mandó un contenedor de tipo {otro}"),
            }
        }
    }

    fn atender(&mut self) {
        self.servidor.atender(&mut self.cable, &mut self.sistema).expect("se cortó la conversación");
    }

    /// Una orden sin datos de ida.
    fn pide(&mut self, codigo: u16, numeros: &[u32]) -> Respuesta {
        self.orden(codigo, numeros);
        self.atender();
        self.contestado()
    }

    /// Una orden con datos de ida, mandados como lo hace Linux: la cabecera pegada a los datos.
    fn pide_con(&mut self, codigo: u16, numeros: &[u32], datos: &[u8]) -> Respuesta {
        self.orden(codigo, numeros);
        let c = contenedor(2, codigo, self.transaccion, datos);
        self.cable.manda(&c);
        self.atender();
        self.contestado()
    }

    /// Manda un archivo completo: lo anuncia y después lo manda.
    fn sube(&mut self, nombre: &str, contenido: &[u8], padre: u32) -> u32 {
        let r = self.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[self.almacen(), padre], &anuncio(nombre, contenido.len() as u32, false, ""));
        assert_eq!(r.codigo, mtp::BIEN, "no aceptó el anuncio de {nombre}");
        let manija = r.numeros[2];
        assert_eq!(self.pide_con(mtp::OP_MANDAR_OBJETO, &[], contenido).codigo, mtp::BIEN, "no aceptó los datos de {nombre}");
        manija
    }

    fn manijas(&mut self, padre: u32) -> Vec<u32> {
        let almacen = self.almacen();
        let r = self.pide(mtp::OP_MANIJAS, &[almacen, 0, padre]);
        assert_eq!(r.codigo, mtp::BIEN);
        let n = u32_en(&r.datos, 0) as usize;
        (0..n).map(|i| u32_en(&r.datos, 4 + 4 * i)).collect()
    }

    /// El nombre y el tamaño que el equipo informa de un objeto.
    fn nombre_de(&mut self, manija: u32) -> (String, u32, bool) {
        let r = self.pide(mtp::OP_DATOS_DEL_OBJETO, &[manija]);
        assert_eq!(r.codigo, mtp::BIEN);
        let mut en = 52;
        (leer_texto(&r.datos, &mut en), u32_en(&r.datos, 8), u16_en(&r.datos, 4) == 0x3001)
    }

    fn nombres(&mut self, padre: u32) -> Vec<String> {
        let mut lista: Vec<String> = self.manijas(padre).into_iter().map(|m| self.nombre_de(m).0).collect();
        lista.sort();
        lista
    }
}

impl Drop for Mesa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.carpeta);
    }
}

fn bytes_de_prueba(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + i / 251) as u8).collect()
}

const RAIZ: u32 = 0xFFFF_FFFF;

// ---------- Presentarse ----------

#[test]
fn se_presenta_y_dice_lo_que_sabe_hacer() {
    let mut m = Mesa::nueva("presentarse");
    // Los datos del equipo se pueden pedir sin sesión.
    let r = m.pide(mtp::OP_DATOS_DEL_EQUIPO, &[]);
    assert_eq!(r.codigo, mtp::BIEN);
    assert_eq!(u16_en(&r.datos, 0), 100);
    assert_eq!(u32_en(&r.datos, 2), 6, "se declara como equipo MTP");
    let mut en = 8;
    assert_eq!(leer_texto(&r.datos, &mut en), "microsoft.com: 1.0; android.com: 1.0;");
    en += 2;
    let cuantas = u32_en(&r.datos, en) as usize;
    let operaciones: Vec<u16> = (0..cuantas).map(|i| u16_en(&r.datos, en + 4 + 2 * i)).collect();
    for necesaria in [mtp::OP_MANIJAS, mtp::OP_TRAER_OBJETO, mtp::OP_ANUNCIAR_OBJETO, mtp::OP_MANDAR_OBJETO, mtp::OP_BORRAR_OBJETO, mtp::OP_FIJAR_PROPIEDAD] {
        assert!(operaciones.contains(&necesaria), "falta declarar la operación {necesaria:#06x}");
    }
    // Todo lo demás pide sesión.
    assert_eq!(m.pide(mtp::OP_ALMACENES, &[]).codigo, mtp::SIN_SESION);
    assert_eq!(m.pide(mtp::OP_ABRIR_SESION, &[7]).codigo, mtp::BIEN);
    let otra = m.pide(mtp::OP_ABRIR_SESION, &[9]);
    assert_eq!((otra.codigo, otra.numeros), (mtp::SESION_YA_ABIERTA, vec![7]));
    assert_eq!(m.pide(mtp::OP_CERRAR_SESION, &[]).codigo, mtp::BIEN);
    assert_eq!(m.sistema.sesiones, vec![true, false]);
    // Una operación que no existe se rechaza sin romper nada.
    assert_eq!(m.pide(mtp::OP_ABRIR_SESION, &[1]).codigo, mtp::BIEN);
    assert_eq!(m.pide(0x1010, &[]).codigo, mtp::OPERACION_NO_DISPONIBLE);
}

#[test]
fn muestra_un_almacen_con_el_nombre_de_la_carpeta() {
    let mut m = Mesa::con_sesion("almacen");
    let r = m.pide(mtp::OP_ALMACENES, &[]);
    assert_eq!((u32_en(&r.datos, 0), u32_en(&r.datos, 4)), (1, m.almacen()));
    let almacen = m.almacen();
    let r = m.pide(mtp::OP_DATOS_DEL_ALMACEN, &[almacen]);
    assert_eq!(r.codigo, mtp::BIEN);
    assert_eq!(u16_en(&r.datos, 4), 0, "se puede leer y escribir");
    let (total, libre) = (u64::from_le_bytes(r.datos[6..14].try_into().unwrap()), u64::from_le_bytes(r.datos[14..22].try_into().unwrap()));
    assert!(total > 0 && libre <= total);
    let mut en = 26;
    assert_eq!(leer_texto(&r.datos, &mut en), "Documentos");
    assert_eq!(m.pide(mtp::OP_DATOS_DEL_ALMACEN, &[0x0099_0001]).codigo, mtp::ALMACEN_INVALIDO);
}

// ---------- Mirar ----------

#[test]
fn lista_lo_que_hay_y_lo_entrega() {
    let mut m = Mesa::con_sesion("listar");
    std::fs::write(m.raiz.join("carta.txt"), "hola").unwrap();
    std::fs::create_dir_all(m.raiz.join("Viajes/2026")).unwrap();
    std::fs::write(m.raiz.join("Viajes/mapa.pdf"), bytes_de_prueba(3000)).unwrap();
    assert_eq!(m.nombres(RAIZ), ["Viajes", "carta.txt"]);
    let viajes = m.manijas(RAIZ).into_iter().find(|h| m.nombre_de(*h).2).unwrap();
    assert_eq!(m.nombres(viajes), ["2026", "mapa.pdf"]);
    // Con «0» en vez de una carpeta, todo lo que hay, carpetas adentro incluidas.
    assert_eq!(m.manijas(0).len(), 4);
    let almacen = m.almacen();
    assert_eq!(m.pide(mtp::OP_CUANTOS_OBJETOS, &[almacen, 0, RAIZ]).numeros, [2]);
    assert_eq!(m.pide(mtp::OP_CUANTOS_OBJETOS, &[almacen, 0x3001, 0]).numeros, [2], "solo las carpetas");
    // El archivo llega igual a como está en el disco.
    let mapa = m.manijas(viajes).into_iter().find(|h| m.nombre_de(*h).0 == "mapa.pdf").unwrap();
    assert_eq!(m.nombre_de(mapa), ("mapa.pdf".to_string(), 3000, false));
    let r = m.pide(mtp::OP_TRAER_OBJETO, &[mapa]);
    assert_eq!((r.codigo, r.datos), (mtp::BIEN, bytes_de_prueba(3000)));
    // Y un trozo, desde donde se pida.
    let r = m.pide(mtp::OP_TRAER_PARTE, &[mapa, 1000, 500]);
    assert_eq!((r.numeros, r.datos), (vec![500], bytes_de_prueba(3000)[1000..1500].to_vec()));
    let r = m.pide(mtp::OP_TRAER_PARTE_64, &[mapa, 2900, 0, 500]);
    assert_eq!((r.numeros, r.datos.len()), (vec![100], 100), "pasado el final entrega lo que queda");
    // Una carpeta no se puede traer como archivo, ni una manija inventada.
    assert_eq!(m.pide(mtp::OP_TRAER_OBJETO, &[viajes]).codigo, mtp::MANIJA_INVALIDA);
    assert_eq!(m.pide(mtp::OP_TRAER_OBJETO, &[9999]).codigo, mtp::MANIJA_INVALIDA);
}

#[test]
fn los_envios_que_calzan_justo_en_paquetes_se_cierran_con_uno_vacio() {
    let mut m = Mesa::con_sesion("justo");
    // 500 bytes de archivo más 12 de cabecera: un paquete lleno justo. 1012: dos. Y uno vacío.
    for tamano in [500usize, 1012, 0, 65524, 65536, 200_000] {
        let nombre = format!("justo-{tamano}.bin");
        std::fs::write(m.raiz.join(&nombre), bytes_de_prueba(tamano)).unwrap();
        let manija = m.manijas(RAIZ).into_iter().find(|h| m.nombre_de(*h).0 == nombre).unwrap();
        let r = m.pide(mtp::OP_TRAER_OBJETO, &[manija]);
        assert_eq!((r.codigo, r.datos.len()), (mtp::BIEN, tamano));
        assert_eq!(r.datos, bytes_de_prueba(tamano));
        assert!(m.cable.al_pc.is_empty(), "quedó algo sin leer después de traer {tamano} bytes");
    }
}

#[test]
fn las_propiedades_dicen_el_tamano_completo_y_el_nombre() {
    let mut m = Mesa::con_sesion("propiedades");
    std::fs::write(m.raiz.join("informe final.pdf"), bytes_de_prueba(70_000)).unwrap();
    let manija = m.manijas(RAIZ)[0];
    let r = m.pide(mtp::OP_PROPIEDADES_QUE_HAY, &[0x3000]);
    let cuantas = u32_en(&r.datos, 0) as usize;
    let propiedades: Vec<u16> = (0..cuantas).map(|i| u16_en(&r.datos, 4 + 2 * i)).collect();
    assert!(propiedades.contains(&0xDC04) && propiedades.contains(&0xDC07) && propiedades.contains(&0xDC41));
    // El tamaño se describe como un número de 64 bits: así caben archivos de más de 4 GB.
    let r = m.pide(mtp::OP_DESCRIPCION_DE_PROPIEDAD, &[0xDC04, 0x3000]);
    assert_eq!((u16_en(&r.datos, 0), u16_en(&r.datos, 2), r.datos[4]), (0xDC04, 0x0008, 0));
    let r = m.pide(mtp::OP_DESCRIPCION_DE_PROPIEDAD, &[0xDC07, 0x3000]);
    assert_eq!((u16_en(&r.datos, 2), r.datos[4]), (0xFFFF, 1), "el nombre es un texto y se puede cambiar");
    assert_eq!(m.pide(mtp::OP_DESCRIPCION_DE_PROPIEDAD, &[0xDC99, 0x3000]).codigo, mtp::PROPIEDAD_INVALIDA);
    let r = m.pide(mtp::OP_VALOR_DE_PROPIEDAD, &[manija, 0xDC04]);
    assert_eq!(u64::from_le_bytes(r.datos[..8].try_into().unwrap()), 70_000);
    let r = m.pide(mtp::OP_VALOR_DE_PROPIEDAD, &[manija, 0xDC07]);
    assert_eq!(leer_texto(&r.datos, &mut 0), "informe final.pdf");
    assert_eq!(m.pide(mtp::OP_VALOR_DE_PROPIEDAD, &[manija, 0xDC99]).codigo, mtp::PROPIEDAD_NO_DISPONIBLE);
    // Todas de una vez, para un objeto y para los de una carpeta.
    let r = m.pide(mtp::OP_LISTA_DE_PROPIEDADES, &[manija, 0, 0xFFFF_FFFF, 0, 0]);
    assert_eq!((r.codigo, u32_en(&r.datos, 0) as usize), (mtp::BIEN, cuantas));
    assert_eq!(u32_en(&r.datos, 4), manija);
    std::fs::write(m.raiz.join("otro.txt"), "x").unwrap();
    let r = m.pide(mtp::OP_LISTA_DE_PROPIEDADES, &[0, 0, 0xDC07, 0, 1]);
    assert_eq!(u32_en(&r.datos, 0), 2, "el nombre de los dos archivos de la raíz");
    assert_eq!(m.pide(mtp::OP_LISTA_DE_PROPIEDADES, &[manija, 0, 0xFFFF_FFFF, 0, 5]).codigo, mtp::POR_PROFUNDIDAD_NO_DISPONIBLE);
    assert_eq!(m.pide(mtp::OP_LISTA_DE_PROPIEDADES, &[manija, 0, 0, 3, 0]).codigo, mtp::POR_GRUPO_NO_DISPONIBLE);
}

// ---------- Recibir ----------

#[test]
fn recibe_un_archivo_y_lo_deja_en_su_lugar() {
    let mut m = Mesa::con_sesion("recibir");
    let contenido = bytes_de_prueba(150_000);
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("Contrato firmado.pdf", 150_000, false, "20250314T092653"));
    assert_eq!(r.codigo, mtp::BIEN);
    assert_eq!((r.numeros[0], r.numeros[1]), (m.almacen(), 0));
    // Anunciado pero sin llegar: todavía no está en la carpeta.
    assert!(!m.raiz.join("Contrato firmado.pdf").exists());
    assert_eq!(m.pide_con(mtp::OP_MANDAR_OBJETO, &[], &contenido).codigo, mtp::BIEN);
    assert_eq!(std::fs::read(m.raiz.join("Contrato firmado.pdf")).unwrap(), contenido);
    assert_eq!(m.sistema.cambios, [Cambio::Llego { carpeta: "Documentos".into(), nombre: "Contrato firmado.pdf".into() }]);
    // Conserva la fecha que traía (se manda en hora local y así se devuelve).
    let manija = r.numeros[2];
    let v = m.pide(mtp::OP_VALOR_DE_PROPIEDAD, &[manija, 0xDC09]);
    assert_eq!(leer_texto(&v.datos, &mut 0), "20250314T092653");
    // No queda nada en la carpeta de paso.
    assert_eq!(std::fs::read_dir(m.carpeta.join("recibiendo")).unwrap().count(), 0);
    assert_eq!(m.nombres(RAIZ), ["Contrato firmado.pdf"]);
}

#[test]
fn recibe_igual_venga_como_venga_partido_el_envio() {
    let mut m = Mesa::con_sesion("partido");
    // Tamaños que calzan justo en paquetes, que no, y que pasan del trozo con que se lee.
    for (i, tamano) in [0usize, 1, 500, 501, 512, 1012, 1024, 65524, 65525, 65536, 131_060, 300_000, 1_048_564, 1_048_576].into_iter().enumerate() {
        let contenido = bytes_de_prueba(tamano);
        for (modo, cabecera_aparte) in [("junto", false), ("cabecera aparte", true)] {
            let nombre = format!("a{i}-{modo}.bin");
            let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio(&nombre, tamano as u32, false, ""));
            assert_eq!(r.codigo, mtp::BIEN);
            m.orden(mtp::OP_MANDAR_OBJETO, &[]);
            let c = contenedor(2, mtp::OP_MANDAR_OBJETO, m.transaccion, &contenido);
            if cabecera_aparte {
                // Como lo hace Windows: los 12 bytes de cabecera solos y después los datos.
                m.cable.manda(&c[..12]);
                if tamano > 0 {
                    m.cable.manda(&c[12..]);
                }
            } else {
                m.cable.manda(&c);
            }
            m.atender();
            assert_eq!(m.contestado().codigo, mtp::BIEN, "{nombre} ({tamano} bytes)");
            assert_eq!(std::fs::read(m.raiz.join(&nombre)).unwrap(), contenido, "{nombre} ({tamano} bytes)");
            // Lo que venga después se sigue entendiendo: no quedó nada a medio leer.
            assert_eq!(m.pide(mtp::OP_CUANTOS_OBJETOS, &[RAIZ, 0, RAIZ]).codigo, mtp::BIEN, "después de {nombre}");
        }
    }
}

#[test]
fn recibe_un_archivo_sin_que_le_digan_cuanto_mide() {
    let mut m = Mesa::con_sesion("sin-largo");
    let contenido = bytes_de_prueba(70_000);
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("grande.bin", u32::MAX, false, ""));
    assert_eq!(r.codigo, mtp::BIEN);
    m.orden(mtp::OP_MANDAR_OBJETO, &[]);
    // El largo «no sé» (así van los archivos de 4 GB o más): termina cuando termina el envío.
    let mut c = contenedor(2, mtp::OP_MANDAR_OBJETO, m.transaccion, &contenido);
    c[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
    m.cable.manda(&c);
    m.atender();
    assert_eq!(m.contestado().codigo, mtp::BIEN);
    assert_eq!(std::fs::read(m.raiz.join("grande.bin")).unwrap(), contenido);
}

#[test]
fn recibe_entero_un_archivo_cuyo_largo_viene_recortado() {
    // Lo que hace un computador con Linux cuando el archivo mide 4 GB o más: lo anuncia como
    // «no sé cuánto mide» y, en la cabecera de los datos, pone el largo recortado a 32 bits.
    // Pasó en la tablet con un archivo de 4,5 GB: se anunciaba como de 205 MB. Aquí, lo mismo
    // en chico: 300 000 bytes que dicen ser 100.
    let mut m = Mesa::con_sesion("recortado");
    for (i, real) in [300_000usize, 65_524, 131_072 - 12, 1_000].into_iter().enumerate() {
        let contenido = bytes_de_prueba(real);
        let nombre = format!("pelicula-{i}.mkv");
        let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio(&nombre, u32::MAX, false, ""));
        assert_eq!(r.codigo, mtp::BIEN);
        m.orden(mtp::OP_MANDAR_OBJETO, &[]);
        let mut c = contenedor(2, mtp::OP_MANDAR_OBJETO, m.transaccion, &contenido);
        c[0..4].copy_from_slice(&(12u32 + 100).to_le_bytes());
        m.cable.manda(&c);
        m.atender();
        assert_eq!(m.contestado().codigo, mtp::BIEN);
        assert_eq!(std::fs::read(m.raiz.join(&nombre)).unwrap(), contenido, "{real} bytes que decían ser 100");
        assert_eq!(m.pide(mtp::OP_CUANTOS_OBJETOS, &[RAIZ, 0, RAIZ]).numeros, [i as u32 + 1]);
    }
}

#[test]
fn crea_carpetas_y_recibe_adentro() {
    let mut m = Mesa::con_sesion("carpetas");
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("Facturas", 0, true, ""));
    assert_eq!(r.codigo, mtp::BIEN);
    let facturas = r.numeros[2];
    assert!(m.raiz.join("Facturas").is_dir());
    let adentro = m.sube("marzo.pdf", b"%PDF-1.4 marzo", facturas);
    assert_eq!(std::fs::read(m.raiz.join("Facturas/marzo.pdf")).unwrap(), b"%PDF-1.4 marzo");
    assert_eq!(m.nombres(facturas), ["marzo.pdf"]);
    assert_eq!(m.nombre_de(adentro).0, "marzo.pdf");
    // Dentro de un archivo no se puede crear nada.
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), adentro], &anuncio("x.txt", 1, false, ""));
    assert_eq!(r.codigo, mtp::PADRE_INVALIDO);
}

#[test]
fn no_pisa_lo_que_ya_existe() {
    let mut m = Mesa::con_sesion("pisar");
    std::fs::write(m.raiz.join("notas.txt"), "lo de antes").unwrap();
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("notas.txt", 5, false, ""));
    assert_eq!(r.codigo, mtp::ERROR_GENERAL, "el computador tiene que borrar primero si quiere reemplazar");
    assert_eq!(std::fs::read_to_string(m.raiz.join("notas.txt")).unwrap(), "lo de antes");
    // Mandar datos sin haber anunciado nada: se leen y se rechazan.
    assert_eq!(m.pide_con(mtp::OP_MANDAR_OBJETO, &[], b"datos sueltos").codigo, mtp::SIN_ANUNCIO_VALIDO);
    assert_eq!(m.pide(mtp::OP_CUANTOS_OBJETOS, &[RAIZ, 0, RAIZ]).numeros, [1]);
}

#[test]
fn un_archivo_vacio_queda_creado_aunque_no_manden_sus_datos() {
    let mut m = Mesa::con_sesion("vacio");
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("vacío.txt", 0, false, ""));
    assert_eq!(r.codigo, mtp::BIEN);
    assert_eq!(std::fs::metadata(m.raiz.join("vacío.txt")).unwrap().len(), 0);
    // Y si después sí los mandan (aunque sean cero bytes), también está bien.
    assert_eq!(m.pide_con(mtp::OP_MANDAR_OBJETO, &[], b"").codigo, mtp::BIEN);
    assert_eq!(std::fs::metadata(m.raiz.join("vacío.txt")).unwrap().len(), 0);
    assert_eq!(m.sistema.cambios.len(), 1, "se avisa una sola vez");
}

#[test]
fn si_el_computador_cancela_no_queda_el_archivo_a_medias() {
    let mut m = Mesa::con_sesion("cancelar");
    let contenido = bytes_de_prueba(400_000);
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("película.mp4", 400_000, false, ""));
    assert_eq!(r.codigo, mtp::BIEN);
    // Manda una parte y cancela: lo que sigue por el cable ya es su orden siguiente.
    m.orden(mtp::OP_MANDAR_OBJETO, &[]);
    let c = contenedor(2, mtp::OP_MANDAR_OBJETO, m.transaccion, &contenido);
    m.cable.manda_sin_cerrar(&c[..200 * PAQUETE]);
    m.cable.cancelar_tras = Some(1 + 200);
    m.atender();
    assert!(m.cable.al_pc.is_empty(), "a una operación cancelada no se le contesta");
    assert!(!m.raiz.join("película.mp4").exists());
    assert_eq!(std::fs::read_dir(m.carpeta.join("recibiendo")).unwrap().count(), 0);
    assert!(m.sistema.cambios.is_empty());
    // La conversación sigue como si nada.
    assert_eq!(m.pide(mtp::OP_CUANTOS_OBJETOS, &[RAIZ, 0, RAIZ]).numeros, [0]);
    assert_eq!(m.sube("corto.txt", b"ahora si", RAIZ) > 0, true);
    assert_eq!(std::fs::read(m.raiz.join("corto.txt")).unwrap(), b"ahora si");
}

#[test]
fn si_cancela_mientras_el_equipo_espera_lo_que_llega_despues_es_su_orden_siguiente() {
    // Así pasa de verdad: el equipo está esperando más datos, el computador cancela, y lo
    // próximo que manda (su orden siguiente) es lo que termina esa espera, pegado detrás de
    // los datos que alcanzaron a salir. No se interrumpe nada: se entiende al llegar.
    let mut m = Mesa::con_sesion("cancelar-tarde");
    let contenido = bytes_de_prueba(400_000);
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("a medias.mp4", 400_000, false, ""));
    assert_eq!(r.codigo, mtp::BIEN);
    m.orden(mtp::OP_MANDAR_OBJETO, &[]);
    let transaccion_cancelada = m.transaccion;
    let c = contenedor(2, mtp::OP_MANDAR_OBJETO, m.transaccion, &contenido);
    // Un paquete (la cabecera), un trozo completo y 50 paquetes más; ahí cancela.
    m.cable.manda_sin_cerrar(&c[..(1 + 128 + 50) * PAQUETE]);
    m.orden(mtp::OP_CUANTOS_OBJETOS, &[RAIZ, 0, RAIZ]);
    // Lecturas: la orden, el primer paquete, el trozo completo, y la que queda esperando.
    m.cable.lecturas = 0;
    m.cable.cancelar_durante_lectura = Some(4);
    m.atender();
    assert!(m.cable.al_pc.is_empty(), "a la copia cancelada no se le contesta");
    assert!(!m.raiz.join("a medias.mp4").exists());
    assert_eq!(std::fs::read_dir(m.carpeta.join("recibiendo")).unwrap().count(), 0);
    assert!(m.transaccion > transaccion_cancelada);
    // La orden que venía pegada se atiende como cualquiera.
    m.atender();
    let r = m.contestado();
    assert_eq!((r.codigo, r.numeros), (mtp::BIEN, vec![0]));
    assert_eq!(m.sube("otro.txt", b"sigue andando", RAIZ) > 0, true);
}

#[test]
fn si_se_corta_el_cable_a_mitad_no_queda_el_archivo_a_medias() {
    let mut m = Mesa::con_sesion("corte");
    let contenido = bytes_de_prueba(100_000);
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("a medias.zip", 100_000, false, ""));
    assert_eq!(r.codigo, mtp::BIEN);
    m.orden(mtp::OP_MANDAR_OBJETO, &[]);
    let c = contenedor(2, mtp::OP_MANDAR_OBJETO, m.transaccion, &contenido);
    m.cable.manda_sin_cerrar(&c[..128 * PAQUETE]);
    m.cable.se_corta = true;
    assert!(m.servidor.atender(&mut m.cable, &mut m.sistema).is_err());
    m.cable.se_corta = false;
    m.servidor.cable_suelto(&mut m.sistema);
    assert!(!m.raiz.join("a medias.zip").exists());
    assert_eq!(std::fs::read_dir(m.carpeta.join("recibiendo")).unwrap().count(), 0);
    assert_eq!(m.sistema.sesiones, [true, false], "la sesión se da por cerrada");
    // Otro computador (o el mismo, de nuevo) empieza de cero.
    assert_eq!(m.pide(mtp::OP_ABRIR_SESION, &[1]).codigo, mtp::BIEN);
    assert_eq!(m.nombres(RAIZ), Vec::<String>::new());
}

// ---------- Cambiar ----------

#[test]
fn borra_renombra_y_mueve() {
    let mut m = Mesa::con_sesion("cambiar");
    let viejo = m.sube("borrador.txt", b"uno", RAIZ);
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("Archivo", 0, true, ""));
    let carpeta = r.numeros[2];
    // Cambiarle el nombre.
    assert_eq!(m.pide_con(mtp::OP_FIJAR_PROPIEDAD, &[viejo, 0xDC07], &texto_mtp("final.txt")).codigo, mtp::BIEN);
    assert!(m.raiz.join("final.txt").exists() && !m.raiz.join("borrador.txt").exists());
    assert_eq!(m.nombre_de(viejo).0, "final.txt", "la manija sigue al archivo");
    // Sin pisar a otro.
    m.sube("otro.txt", b"dos", RAIZ);
    assert_eq!(m.pide_con(mtp::OP_FIJAR_PROPIEDAD, &[viejo, 0xDC07], &texto_mtp("otro.txt")).codigo, mtp::ERROR_GENERAL);
    assert_eq!(std::fs::read(m.raiz.join("otro.txt")).unwrap(), b"dos");
    // Las demás propiedades no se cambian.
    assert_eq!(m.pide_con(mtp::OP_FIJAR_PROPIEDAD, &[viejo, 0xDC04], &[0u8; 8]).codigo, mtp::ACCESO_NEGADO);
    // Moverlo a la carpeta, y la carpeta con todo a otro nombre.
    let almacen = m.almacen();
    assert_eq!(m.pide(mtp::OP_MOVER_OBJETO, &[viejo, almacen, carpeta]).codigo, mtp::BIEN);
    assert!(m.raiz.join("Archivo/final.txt").exists());
    assert_eq!(m.pide_con(mtp::OP_FIJAR_PROPIEDAD, &[carpeta, 0xDC07], &texto_mtp("Guardado")).codigo, mtp::BIEN);
    let r = m.pide(mtp::OP_TRAER_OBJETO, &[viejo]);
    assert_eq!(r.datos, b"uno", "lo de adentro sigue encontrándose después de renombrar la carpeta");
    // Borrar una carpeta se lleva lo de adentro.
    assert_eq!(m.pide(mtp::OP_BORRAR_OBJETO, &[carpeta]).codigo, mtp::BIEN);
    assert!(!m.raiz.join("Guardado").exists());
    assert_eq!(m.pide(mtp::OP_TRAER_OBJETO, &[viejo]).codigo, mtp::MANIJA_INVALIDA);
    assert_eq!(m.nombres(RAIZ), ["otro.txt"]);
}

#[test]
fn deja_cambiar_un_archivo_en_su_lugar() {
    let mut m = Mesa::con_sesion("editar");
    let manija = m.sube("lista.txt", b"pan\nleche\n", RAIZ);
    // Sin abrirlo para edición no se le puede escribir un trozo.
    assert_eq!(m.pide_con(mtp::OP_MANDAR_PARTE, &[manija, 0, 0, 3], b"xxx").codigo, mtp::ERROR_GENERAL);
    assert_eq!(m.pide(mtp::OP_EMPEZAR_EDICION, &[manija]).codigo, mtp::BIEN);
    let r = m.pide_con(mtp::OP_MANDAR_PARTE, &[manija, 10, 0, 7], b"huevos\n");
    assert_eq!((r.codigo, r.numeros), (mtp::BIEN, vec![7]));
    assert_eq!(m.pide_con(mtp::OP_MANDAR_PARTE, &[manija, 0, 0, 3], b"PAN").codigo, mtp::BIEN);
    // Lo recién escrito se puede leer antes de cerrar.
    assert_eq!(m.pide(mtp::OP_TRAER_PARTE_64, &[manija, 0, 0, 100]).datos, b"PAN\nleche\nhuevos\n");
    assert_eq!(m.pide(mtp::OP_CORTAR_OBJETO, &[manija, 4, 0]).codigo, mtp::BIEN);
    assert_eq!(m.pide(mtp::OP_TERMINAR_EDICION, &[manija]).codigo, mtp::BIEN);
    assert_eq!(std::fs::read(m.raiz.join("lista.txt")).unwrap(), b"PAN\n");
    assert_eq!(m.pide(mtp::OP_TERMINAR_EDICION, &[manija]).codigo, mtp::ERROR_GENERAL);
}

// ---------- Dos carpetas: Documentos y Música ----------

/// Una mesa con dos carpetas compartidas, como la tablet.
fn mesa_con_musica(nombre: &str) -> (Mesa, PathBuf) {
    let mut m = Mesa::nueva(nombre);
    let musica = m.carpeta.join("Música");
    std::fs::create_dir_all(&musica).unwrap();
    let senas = mtp::Senas { fabricante: "Óxido OS".into(), modelo: "SM-T510".into(), version: "0.2".into(), serie: "oxido-prueba".into() };
    m.servidor = Servidor::nuevo(senas, vec![("Documentos".into(), m.raiz.clone()), ("Música".into(), musica.clone())], m.carpeta.join("recibiendo"));
    assert_eq!(m.pide(mtp::OP_ABRIR_SESION, &[1]).codigo, mtp::BIEN);
    (m, musica)
}

#[test]
fn cada_carpeta_compartida_es_un_almacenamiento_aparte() {
    let (mut m, musica) = mesa_con_musica("dos-carpetas");
    std::fs::write(m.raiz.join("carta.txt"), "hola").unwrap();
    std::fs::write(musica.join("canción.wav"), bytes_de_prueba(2000)).unwrap();
    // El computador ve dos almacenamientos, cada uno con su nombre.
    let r = m.pide(mtp::OP_ALMACENES, &[]);
    let ids: Vec<u32> = (0..u32_en(&r.datos, 0) as usize).map(|i| u32_en(&r.datos, 4 + 4 * i)).collect();
    assert_eq!(ids.len(), 2);
    let nombre_de_almacen = |m: &mut Mesa, id: u32| {
        let r = m.pide(mtp::OP_DATOS_DEL_ALMACEN, &[id]);
        leer_texto(&r.datos, &mut 26)
    };
    assert_eq!((nombre_de_almacen(&mut m, ids[0]), nombre_de_almacen(&mut m, ids[1])), ("Documentos".to_string(), "Música".to_string()));
    // Lo de cada uno, por separado; y pidiendo «todos», lo de los dos.
    let listar = |m: &mut Mesa, almacen: u32| {
        let r = m.pide(mtp::OP_MANIJAS, &[almacen, 0, RAIZ]);
        (0..u32_en(&r.datos, 0) as usize).map(|i| u32_en(&r.datos, 4 + 4 * i)).collect::<Vec<u32>>()
    };
    let (en_documentos, en_musica) = (listar(&mut m, ids[0]), listar(&mut m, ids[1]));
    assert_eq!((en_documentos.len(), en_musica.len()), (1, 1));
    assert_eq!((m.nombre_de(en_documentos[0]).0, m.nombre_de(en_musica[0]).0), ("carta.txt".to_string(), "canción.wav".to_string()));
    assert_eq!(listar(&mut m, RAIZ).len(), 2);
    // Una canción que llega va a la carpeta de música, y así se avisa.
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[ids[1], RAIZ], &anuncio("nueva.mp3", 5, false, ""));
    assert_eq!((r.codigo, r.numeros[0]), (mtp::BIEN, ids[1]));
    assert_eq!(m.pide_con(mtp::OP_MANDAR_OBJETO, &[], b"ID3..").codigo, mtp::BIEN);
    assert_eq!(std::fs::read(musica.join("nueva.mp3")).unwrap(), b"ID3..");
    assert!(!m.raiz.join("nueva.mp3").exists());
    assert_eq!(m.sistema.cambios, [Cambio::Llego { carpeta: "Música".into(), nombre: "nueva.mp3".into() }]);
    // Pasar algo de una carpeta compartida a la otra no se hace moviendo: el computador copia
    // y borra. Y una carpeta de un almacenamiento no sirve de destino en el otro.
    assert_eq!(m.pide(mtp::OP_MOVER_OBJETO, &[en_documentos[0], ids[1], 0]).codigo, mtp::OPERACION_NO_DISPONIBLE);
    assert!(m.raiz.join("carta.txt").exists());
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[ids[0], RAIZ], &anuncio("Cartas", 0, true, ""));
    let cartas = r.numeros[2];
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[ids[1], cartas], &anuncio("x.mp3", 1, false, ""));
    assert_eq!(r.codigo, mtp::PADRE_INVALIDO);
}

#[test]
fn el_aviso_de_llegada_dice_cuantos_y_adonde() {
    use crate::directo::aviso_de_llegada;
    let par = |c: &str, n: &str| (c.to_string(), n.to_string());
    assert_eq!(aviso_de_llegada(&[par("Documentos", "contrato.pdf")]), "Llegó «contrato.pdf» a Documentos");
    assert_eq!(aviso_de_llegada(&[par("Música", "a.mp3"), par("Música", "b.mp3"), par("Música", "c.mp3")]), "Llegaron 3 archivos a Música");
    assert_eq!(aviso_de_llegada(&[par("Música", "a.mp3"), par("Documentos", "b.pdf")]), "Llegaron 2 archivos");
}

// ---------- Lo que se cuida ----------

#[test]
fn nada_sale_de_la_carpeta_compartida() {
    let mut m = Mesa::con_sesion("encierro");
    std::fs::write(m.carpeta.join("secreto.txt"), "no es para el computador").unwrap();
    // Nombres con que un computador podría querer salirse: ninguno pasa.
    for nombre in ["../secreto.txt", "..", ".", "a/b.txt", "/etc/passwd", "", "con\0cero"] {
        let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio(nombre, 4, false, ""));
        assert_eq!(r.codigo, mtp::PARAMETRO_INVALIDO, "aceptó crear «{nombre:?}»");
        let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio(nombre, 0, true, ""));
        assert_eq!(r.codigo, mtp::PARAMETRO_INVALIDO, "aceptó crear la carpeta «{nombre:?}»");
    }
    let manija = m.sube("mio.txt", b"algo", RAIZ);
    for nombre in ["../secreto.txt", "..", "sub/mio.txt", ""] {
        assert_eq!(m.pide_con(mtp::OP_FIJAR_PROPIEDAD, &[manija, 0xDC07], &texto_mtp(nombre)).codigo, mtp::VALOR_DE_PROPIEDAD_INVALIDO, "aceptó renombrar a «{nombre}»");
    }
    assert_eq!(std::fs::read_to_string(m.carpeta.join("secreto.txt")).unwrap(), "no es para el computador");
    assert_eq!(std::fs::read_dir(&m.carpeta).unwrap().count(), 3, "solo Documentos, la carpeta de paso y el secreto");
    // Los archivos ocultos sí se aceptan y se muestran: son archivos como cualquiera.
    m.sube(".config", b"x", RAIZ);
    assert_eq!(m.nombres(RAIZ), [".config", "mio.txt"]);
}

#[test]
fn no_sigue_enlaces_simbolicos() {
    let mut m = Mesa::con_sesion("enlaces");
    std::fs::write(m.carpeta.join("secreto.txt"), "afuera").unwrap();
    std::fs::create_dir(m.carpeta.join("afuera")).unwrap();
    std::fs::write(m.carpeta.join("afuera/otro.txt"), "afuera también").unwrap();
    std::fs::write(m.raiz.join("normal.txt"), "adentro").unwrap();
    std::os::unix::fs::symlink(m.carpeta.join("secreto.txt"), m.raiz.join("enlace.txt")).unwrap();
    std::os::unix::fs::symlink(m.carpeta.join("afuera"), m.raiz.join("carpeta-enlazada")).unwrap();
    // Los enlaces ni se muestran.
    assert_eq!(m.nombres(RAIZ), ["normal.txt"]);
    // Y si una carpeta que el computador ya conocía se cambia por un enlace, deja de valer.
    std::fs::create_dir(m.raiz.join("Fotos")).unwrap();
    std::fs::write(m.raiz.join("Fotos/playa.jpg"), "foto").unwrap();
    let fotos = m.manijas(RAIZ).into_iter().find(|h| m.nombre_de(*h).2).unwrap();
    let playa = m.manijas(fotos)[0];
    std::fs::remove_dir_all(m.raiz.join("Fotos")).unwrap();
    std::os::unix::fs::symlink(m.carpeta.join("afuera"), m.raiz.join("Fotos")).unwrap();
    std::fs::write(m.carpeta.join("afuera/playa.jpg"), "no es la foto").unwrap();
    assert_eq!(m.pide(mtp::OP_TRAER_OBJETO, &[playa]).codigo, mtp::MANIJA_INVALIDA);
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), fotos], &anuncio("nuevo.txt", 1, false, ""));
    assert_eq!(r.codigo, mtp::PADRE_INVALIDO);
    assert!(!m.carpeta.join("afuera/nuevo.txt").exists());
}

#[test]
fn sin_permiso_no_se_ve_ni_se_toca_nada() {
    let mut m = Mesa::con_sesion("permiso");
    std::fs::write(m.raiz.join("privado.txt"), "todavía no").unwrap();
    m.sistema.pasa = false;
    // El equipo se presenta, pero sin almacenes: como un teléfono bloqueado.
    let r = m.pide(mtp::OP_ALMACENES, &[]);
    assert_eq!((r.codigo, u32_en(&r.datos, 0)), (mtp::BIEN, 0));
    let almacen = m.almacen();
    assert_eq!(m.pide(mtp::OP_DATOS_DEL_ALMACEN, &[almacen]).codigo, mtp::ALMACEN_NO_DISPONIBLE);
    assert_eq!(m.pide(mtp::OP_MANIJAS, &[RAIZ, 0, RAIZ]).codigo, mtp::ACCESO_NEGADO);
    assert_eq!(m.pide(mtp::OP_TRAER_OBJETO, &[1]).codigo, mtp::ACCESO_NEGADO);
    // Lo que mande se lee (para no perder el hilo de la conversación) y se rechaza.
    let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[almacen, RAIZ], &anuncio("intruso.txt", 3, false, ""));
    assert_eq!(r.codigo, mtp::ACCESO_NEGADO);
    assert_eq!(m.pide_con(mtp::OP_MANDAR_OBJETO, &[], b"abc").codigo, mtp::ACCESO_NEGADO);
    assert!(!m.raiz.join("intruso.txt").exists());
    // Cuando la persona lo permite, aparece todo.
    m.sistema.pasa = true;
    assert_eq!(u32_en(&m.pide(mtp::OP_ALMACENES, &[]).datos, 0), 1);
    assert_eq!(m.nombres(RAIZ), ["privado.txt"]);
}

#[test]
fn no_deja_llenar_el_disco() {
    let mut m = Mesa::con_sesion("lleno");
    let (libre, _) = mtp::espacio(&m.raiz);
    // Un archivo que no cabe (más de lo libre menos la reserva del sistema) se rechaza al anunciarlo.
    if libre < u32::MAX as u64 - 1 {
        let r = m.pide_con(mtp::OP_ANUNCIAR_OBJETO, &[m.almacen(), RAIZ], &anuncio("enorme.iso", (libre + 1) as u32, false, ""));
        assert_eq!(r.codigo, mtp::ALMACEN_LLENO);
        assert!(!m.raiz.join("enorme.iso").exists());
    }
    // Lo que el equipo informa como libre ya trae descontada la reserva.
    let almacen = m.almacen();
    let r = m.pide(mtp::OP_DATOS_DEL_ALMACEN, &[almacen]);
    let informado = u64::from_le_bytes(r.datos[14..22].try_into().unwrap());
    let total = u64::from_le_bytes(r.datos[6..14].try_into().unwrap());
    assert!(informado <= libre + 16 * 1024 * 1024 && informado + mtp::RESERVA.min(total / 8) <= total);
}

#[test]
fn los_nombres_validos_son_nombres_sueltos() {
    for bueno in ["a.txt", "Año nuevo 2027.pdf", ".oculto", "con espacios y ñ", "日本語.txt"] {
        assert!(mtp::nombre_valido(bueno), "{bueno}");
    }
    for malo in ["", ".", "..", "a/b", "/abs", "x\0y"] {
        assert!(!mtp::nombre_valido(malo), "{malo:?}");
    }
    assert!(!mtp::nombre_valido(&"x".repeat(256)));
    // Las fechas van y vuelven.
    let segundos = mtp::texto_a_fecha("20261226T153000").unwrap();
    assert_eq!(mtp::fecha_a_texto(segundos), "20261226T153000");
    assert_eq!(mtp::texto_a_fecha("20261226T153000Z"), Some(1798299000));
    assert_eq!(mtp::texto_a_fecha("ayer"), None);
}

// ---------- La regla de quién pasa ----------

#[test]
fn la_puerta_se_abre_solo_con_permiso_y_con_el_equipo_desbloqueado() {
    use crate::directo::archivos_usb::para_pruebas as p;
    // Siempre: pasa apenas el equipo está desbloqueado, no antes.
    let c = Compartido::default();
    p::fijar(&c, PermisoUsb::Siempre, false);
    p::sesion(&c, true);
    assert!(!p::concedido(&c), "bloqueada no muestra nada, aunque el permiso sea «siempre»");
    p::fijar(&c, PermisoUsb::Siempre, true);
    assert!(p::concedido(&c));
    // Una vez adentro, sigue aunque la pantalla se bloquee…
    p::fijar(&c, PermisoUsb::Siempre, false);
    assert!(p::concedido(&c));
    // …hasta que se desenchufa.
    p::soltar(&c);
    assert!(!p::concedido(&c));

    // Preguntar: se pregunta una vez, con el equipo desbloqueado, y vale la respuesta.
    let c = Compartido::default();
    p::fijar(&c, PermisoUsb::Preguntar, false);
    p::sesion(&c, true);
    assert!(!p::pregunta(&c), "bloqueada no se pregunta");
    p::fijar(&c, PermisoUsb::Preguntar, true);
    assert!(p::pregunta(&c) && !p::concedido(&c));
    p::contestar(&c, false);
    p::fijar(&c, PermisoUsb::Preguntar, true);
    assert!(!p::pregunta(&c) && !p::concedido(&c), "dijo que no: no se vuelve a preguntar en esta conexión");
    // Al enchufar de nuevo, se pregunta de nuevo.
    p::soltar(&c);
    p::sesion(&c, true);
    p::fijar(&c, PermisoUsb::Preguntar, true);
    assert!(p::pregunta(&c));
    p::contestar(&c, true);
    assert!(p::concedido(&c));

    // Cerrado: nunca.
    let c = Compartido::default();
    p::sesion(&c, true);
    p::fijar(&c, PermisoUsb::Cerrado, true);
    assert!(!p::concedido(&c) && !p::pregunta(&c));
}

#[test]
fn la_respuesta_de_la_persona_llega_a_la_puerta() {
    use crate::plataforma::PuertoUsb;
    let mut puerta = PuertoUsb::default();
    // Un computador pide pasar: la pregunta aparece una vez.
    assert_eq!(puerta.poner_al_dia_la_pregunta(true), (None, true));
    assert!(puerta.pregunta);
    assert_eq!(puerta.poner_al_dia_la_pregunta(true), (None, false));
    // La persona toca «Permitir»: la pantalla deja la respuesta y quita la pregunta. Para la
    // puerta la pregunta sigue pendiente hasta que se le entregue: no por eso vuelve a
    // aparecer ni se pierde la respuesta. (Así se perdía en la primera versión.)
    puerta.respuesta = Some(true);
    puerta.pregunta = false;
    assert_eq!(puerta.poner_al_dia_la_pregunta(true), (Some(true), false));
    assert!(!puerta.pregunta && puerta.respuesta.is_none());
    // Ya entregada, la puerta deja de preguntar.
    assert_eq!(puerta.poner_al_dia_la_pregunta(false), (None, false));
    assert!(!puerta.pregunta);
    // Si el computador se desenchufa antes de que contesten, la pregunta se retira sola.
    assert_eq!(puerta.poner_al_dia_la_pregunta(true), (None, true));
    assert_eq!(puerta.poner_al_dia_la_pregunta(false), (None, false));
    assert!(!puerta.pregunta);
}

// ---------- En la tablet: la carpeta Documentos de verdad ----------

fn datos_de_prueba(nombre: &str) -> PathBuf {
    let carpeta = std::env::temp_dir().join(format!("oxido-docs-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&carpeta);
    std::fs::create_dir_all(&carpeta).unwrap();
    carpeta
}

fn borrar(carpeta: &Path) {
    let _ = std::fs::remove_dir_all(carpeta);
}

#[test]
fn la_carpeta_documentos_de_archivos_es_la_del_disco() {
    let datos = datos_de_prueba("arbol");
    let mut fs = Vfs::new();
    fs.montar("/home/usuario/Documentos", datos.join("Documentos"));
    // Los textos de ejemplo, que antes vivían en memoria, quedaron como archivos de verdad.
    assert!(std::fs::read_to_string(datos.join("Documentos/ideas.txt")).unwrap().contains("Terminal propia"));
    assert!(!fs.nodes.contains_key("/home/usuario/Documentos/ideas.txt"));
    assert!(fs.read("/home/usuario/Documentos/ideas.txt").unwrap().contains("Terminal propia"));
    // Lo que llega por fuera (como lo deja un computador por USB) aparece al listar.
    std::fs::write(datos.join("Documentos/contrato.pdf"), [0x25, 0x50, 0x44, 0x46, 0xff, 0xfe, 0x00]).unwrap();
    std::fs::create_dir(datos.join("Documentos/Fotos")).unwrap();
    let nombres: Vec<String> = fs.children("/home/usuario/Documentos").into_iter().map(|(ruta, _)| Vfs::name(&ruta).to_string()).collect();
    assert_eq!(nombres, ["Fotos", "contrato.pdf", "ideas.txt", "tareas.txt"]);
    // Un archivo que no es texto no se abre como texto, pero se sabe cuánto mide.
    assert_eq!(fs.read("/home/usuario/Documentos/contrato.pdf"), None);
    assert_eq!(fs.size("/home/usuario/Documentos/contrato.pdf"), Some(7));
    // Escribir, crear y borrar ahí es hacerlo en el disco.
    fs.write("/home/usuario/Documentos/Fotos/nota.txt", "hola").unwrap();
    assert_eq!(std::fs::read_to_string(datos.join("Documentos/Fotos/nota.txt")).unwrap(), "hola");
    fs.mkdir("/home/usuario/Documentos/Nueva").unwrap();
    assert!(datos.join("Documentos/Nueva").is_dir());
    fs.remove("/home/usuario/Documentos/Fotos").unwrap();
    assert!(!datos.join("Documentos/Fotos").exists());
    // La carpeta misma no se puede borrar, ni salir de ella con «..».
    assert!(fs.remove("/home/usuario/Documentos").is_err());
    assert_eq!(fs.en_disco("/home/usuario/Documentos/../../etc"), None);
    assert_eq!(fs.en_disco("/home/usuario/LEEME.txt"), None);
    // Lo demás del árbol sigue en memoria.
    fs.write("/home/usuario/apunte.txt", "en memoria").unwrap();
    assert!(fs.nodes.contains_key("/home/usuario/apunte.txt"));
    // Puede haber más de una carpeta real: Música va al lado, con lo suyo.
    std::fs::create_dir_all(datos.join("Música")).unwrap();
    std::fs::write(datos.join("Música/tema.wav"), [1u8, 2, 3]).unwrap();
    fs.montar("/home/usuario/Música", datos.join("Música"));
    assert_eq!(fs.size("/home/usuario/Música/tema.wav"), Some(3));
    assert!(fs.children("/home/usuario").iter().any(|(ruta, es_carpeta)| ruta == "/home/usuario/Música" && *es_carpeta));
    assert!(fs.remove("/home/usuario/Música").is_err());
    assert!(fs.exists("/home/usuario/Documentos/ideas.txt"), "la otra carpeta real sigue en su lugar");
    // Volver a montar no pisa lo que la persona cambió.
    fs.write("/home/usuario/Documentos/ideas.txt", "cambiado").unwrap();
    let mut otra_vez = Vfs::new();
    otra_vez.montar("/home/usuario/Documentos", datos.join("Documentos"));
    assert_eq!(otra_vez.read("/home/usuario/Documentos/ideas.txt").as_deref(), Some("cambiado"));
    borrar(&datos);
}

#[test]
fn las_marcas_de_ejemplos_no_van_dentro_de_las_carpetas_de_la_persona() {
    let datos = datos_de_prueba("marcas");
    let carpeta = datos.join("Documentos");
    std::fs::create_dir_all(&carpeta).unwrap();
    // De una versión anterior quedó la marca adentro: se saca.
    std::fs::write(carpeta.join(".ejemplos"), "ya").unwrap();
    let marca = crate::marca_de_ejemplos(&carpeta);
    assert_eq!(marca, datos.join("Documentos.ejemplos"));
    assert!(marca.exists() && !carpeta.join(".ejemplos").exists());
    assert_eq!(std::fs::read_dir(&carpeta).unwrap().count(), 0);
    borrar(&datos);
}

// ---------- El kernel y el pedido de cancelar ----------

#[test]
fn los_parches_del_kernel_se_leen_de_su_version() {
    use crate::directo::archivos_usb::parches_del_kernel as parches;
    assert_eq!(parches("4.4.302-g669b9584-oxido1\n"), 1);
    assert_eq!(parches("4.4.302-g669b9584-oxido12"), 12);
    // El de fábrica, uno compilado aquí sin parches y el de un PC: ninguno.
    assert_eq!(parches("4.4.177-22494769"), 0);
    assert_eq!(parches("4.4.302-g669b9584"), 0);
    assert_eq!(parches("7.0.0-56-generic"), 0);
    // Lo que no es una cuenta no cuenta.
    assert_eq!(parches("4.4.302-oxido"), 0);
    assert_eq!(parches("4.4.302-oxido1-otro"), 0);
    assert_eq!(parches(""), 0);
}
