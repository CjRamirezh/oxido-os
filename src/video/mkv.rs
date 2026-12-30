//! Lector de archivos Matroska (`.mkv`): la otra clase corriente de archivo de video.
//!
//! Un Matroska también es una caja de cajas, pero cada caja se anuncia con un número de largo
//! variable en vez de cuatro letras, y no trae tablas con el lugar de cada imagen. Adentro hay:
//!
//! - los datos de cada pista (qué formato, qué medidas);
//! - **tandas** (`Cluster`), una tras otra: en cada una vienen intercaladas las imágenes y el
//!   sonido de unos pocos segundos, cada trozo con su momento;
//! - un **índice** (`Cues`), casi siempre al final: en qué tanda empieza cada imagen clave.
//!   Sirve para saltar; si falta (un archivo grabado mientras se transmitía), se busca la tanda
//!   mirando el comienzo de cada una.
//!
//! Por eso este lector no arma una lista de imágenes al abrir: va leyendo las tandas a medida
//! que se le piden. Las imágenes de H.264 y HEVC vienen guardadas igual que en un MP4 (cada
//! trozo precedido por su largo), así que el paso al formato del decodificador es el mismo.
//!
//! El sonido de un `.mkv` lo lee Symphonia, como el de un MP4. Solo si viene en un formato que
//! conoce (AAC, MP3, Vorbis, FLAC): muchas películas en `.mkv` traen sonido AC-3 o DTS, y esas
//! se ven sin sonido.
//!
//! Como con cualquier archivo que viene de fuera, nada de lo que dice se cree sin revisarlo.

use super::contenedor::Contenedor;
use super::mp4::{cabecera_h264, cabecera_hevc, poner_marcas, Codec, TOPE_DE_UNA_IMAGEN};
use super::Datos;
use std::io::{BufRead, Seek, SeekFrom};

/// Los cuatro bytes con que empieza todo archivo Matroska.
pub const COMIENZO: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];

// Los números con que se anuncia cada caja (con sus bits de largo incluidos, como vienen).
const SEGMENTO: u32 = 0x1853_8067;
const DONDE_ESTA: u32 = 0x114D_9B74;
const INFORMACION: u32 = 0x1549_A966;
const PISTAS: u32 = 0x1654_AE6B;
const TANDA: u32 = 0x1F43_B675;
const INDICE: u32 = 0x1C53_BB6B;
const ETIQUETAS: u32 = 0x1254_C367;
const CAPITULOS: u32 = 0x1043_A770;
const ADJUNTOS: u32 = 0x1941_A469;
/// Un largo que no se dice (una tanda grabada sin saber cuánto iba a medir).
const SIN_LARGO: u64 = u64::MAX;
/// Las tablas de datos de un archivo (pistas, índice) no pesan más que esto.
const TOPE_DE_DATOS: u64 = 64 * 1024 * 1024;

fn mal<T>() -> Result<T, String> {
    Err("el archivo está cortado o dañado".into())
}

/// Lee de memoria el número con que se anuncia una caja y su largo. Devuelve además cuántos
/// bytes ocupan los dos.
fn cabeza(d: &[u8]) -> Option<(u32, u64, usize)> {
    let primero = *d.first()?;
    let n = primero.leading_zeros() as usize + 1;
    if n > 4 || d.len() < n {
        return None;
    }
    let id = d[..n].iter().fold(0u32, |a, b| (a << 8) | *b as u32);
    let (largo, m) = entero_variable(&d[n..])?;
    Some((id, largo, n + m))
}

/// Un entero de largo variable (el primer byte dice, con sus ceros a la izquierda, cuántos
/// bytes ocupa). Todos los bits en uno quieren decir «no se sabe».
fn entero_variable(d: &[u8]) -> Option<(u64, usize)> {
    let primero = *d.first()?;
    let n = primero.leading_zeros() as usize + 1;
    if n > 8 || d.len() < n {
        return None;
    }
    let mut v = (primero as u64) & (0xFFu64 >> n);
    let mut todos = v == (0xFFu64 >> n);
    for b in &d[1..n] {
        v = (v << 8) | *b as u64;
        todos &= *b == 0xFF;
    }
    Some((if todos { SIN_LARGO } else { v }, n))
}

/// Las cajas que hay, una tras otra, en un trozo de memoria.
fn cajas(mut d: &[u8]) -> Vec<(u32, &[u8])> {
    let mut lista = Vec::new();
    while let Some((id, largo, n)) = cabeza(d) {
        let fin = if largo == SIN_LARGO { d.len() } else { n.saturating_add(largo.min(usize::MAX as u64) as usize) };
        if fin > d.len() {
            break;
        }
        lista.push((id, &d[n..fin]));
        d = &d[fin..];
    }
    lista
}

fn caja(d: &[u8], id: u32) -> Option<&[u8]> {
    cajas(d).into_iter().find(|(i, _)| *i == id).map(|(_, c)| c)
}

fn entero(d: &[u8]) -> u64 {
    d.iter().take(8).fold(0u64, |a, b| (a << 8) | *b as u64)
}

fn decimal(d: &[u8]) -> f64 {
    match d.len() {
        4 => f32::from_be_bytes(d.try_into().unwrap()) as f64,
        8 => f64::from_be_bytes(d.try_into().unwrap()),
        _ => 0.0,
    }
}

/// Un Matroska abierto.
pub struct Mkv<R> {
    r: R,
    datos: Datos,
    /// El número de la pista de video, y cómo vienen guardadas sus imágenes.
    pista: u64,
    largo_de_trozo: usize,
    cabecera: Vec<u8>,
    /// Bytes que el archivo le quitó al comienzo de cada imagen para ahorrar, y hay que reponer.
    repuesto: Vec<u8>,
    /// Cuántas milmillonésimas de segundo vale una unidad de tiempo del archivo.
    escala: u64,
    /// Dónde empieza y dónde termina el contenido del archivo (las tandas y lo demás).
    desde: u64,
    hasta: u64,
    /// El índice: momento de cada imagen clave (millonésimas de segundo) y dónde empieza su tanda.
    indice: Vec<(i64, u64)>,
    /// Dónde está la primera tanda.
    primera_tanda: u64,
    /// Por dónde va la lectura, y si está dentro de una tanda: hasta dónde llega y cuál es su momento.
    pos: u64,
    tanda: Option<(u64, i64)>,
    /// Después de un salto: se dejan pasar las imágenes hasta la clave de este momento.
    clave_desde: Option<i64>,
}

impl<R: BufRead + Seek + Send> Mkv<R> {
    fn ir(&mut self, pos: u64) -> Result<(), String> {
        self.r.seek(SeekFrom::Start(pos)).map(|_| ()).map_err(|e| format!("no se pudo leer el video: {e}"))
    }

    /// Lee, donde está parada la lectura, el anuncio de una caja: su número, su largo y cuánto ocupa el anuncio.
    fn anuncio(&mut self) -> Result<Option<(u32, u64, u64)>, String> {
        let mut b = [0u8; 12];
        let mut leidos = 0;
        while leidos < b.len() {
            match self.r.read(&mut b[leidos..]) {
                Ok(0) => break,
                Ok(n) => leidos += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("no se pudo leer el video: {e}")),
            }
        }
        if leidos == 0 {
            return Ok(None);
        }
        let Some((id, largo, n)) = cabeza(&b[..leidos]) else { return mal() };
        // Se leyó de más: se vuelve a donde termina el anuncio.
        self.r.seek_relative(n as i64 - leidos as i64).map_err(|e| format!("no se pudo leer el video: {e}"))?;
        Ok(Some((id, largo, n as u64)))
    }

    fn contenido(&mut self, largo: u64, tope: u64) -> Result<Vec<u8>, String> {
        if largo > tope {
            return mal();
        }
        let mut d = vec![0u8; largo as usize];
        self.r.read_exact(&mut d).map_err(|_| "el archivo está cortado o dañado".to_string())?;
        Ok(d)
    }

    pub fn abrir(mut r: R) -> Result<Mkv<R>, String> {
        let total = r.seek(SeekFrom::End(0)).map_err(|e| format!("no se pudo leer el archivo: {e}"))?;
        let mut m = Mkv {
            r,
            datos: Datos { ancho: 0, alto: 0, giro: 0, duracion: 0.0, con_sonido: false, codec: Codec::H264, cuadros_por_segundo: 0.0 },
            pista: 0,
            largo_de_trozo: 4,
            cabecera: Vec::new(),
            repuesto: Vec::new(),
            escala: 1_000_000,
            desde: 0,
            hasta: total,
            indice: Vec::new(),
            primera_tanda: 0,
            pos: 0,
            tanda: None,
            clave_desde: None,
        };
        m.ir(0)?;
        // La cabecera del archivo, y después el segmento: adentro está todo.
        let Some((id, largo, n)) = m.anuncio()? else { return Err("no es un archivo Matroska".into()) };
        if id != u32::from_be_bytes(COMIENZO) || largo == SIN_LARGO {
            return Err("no es un archivo Matroska".into());
        }
        let mut pos = n + largo;
        loop {
            m.ir(pos)?;
            let Some((id, largo, n)) = m.anuncio()? else { return Err("el archivo no trae nada adentro".into()) };
            if id == SEGMENTO {
                m.desde = pos + n;
                m.hasta = if largo == SIN_LARGO { total } else { (m.desde.saturating_add(largo)).min(total) };
                break;
            }
            if largo == SIN_LARGO {
                return mal();
            }
            pos = pos.saturating_add(n + largo);
        }
        // Las cajas del segmento, hasta la primera tanda: los datos generales, las pistas, y
        // dónde está lo que quedó al final (el índice, casi siempre).
        let (mut informacion, mut pistas, mut indice, mut lugares): (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>, Vec<(u32, u64)>) = (None, None, None, Vec::new());
        let mut pos = m.desde;
        while pos < m.hasta {
            m.ir(pos)?;
            let Some((id, largo, n)) = m.anuncio()? else { break };
            if id == TANDA {
                m.primera_tanda = pos;
                break;
            }
            if largo == SIN_LARGO {
                return mal();
            }
            match id {
                INFORMACION => informacion = Some(m.contenido(largo, TOPE_DE_DATOS)?),
                PISTAS => pistas = Some(m.contenido(largo, TOPE_DE_DATOS)?),
                INDICE => indice = Some(m.contenido(largo, TOPE_DE_DATOS)?),
                DONDE_ESTA => {
                    let d = m.contenido(largo, TOPE_DE_DATOS)?;
                    for (id, uno) in cajas(&d) {
                        if id == 0x4DBB {
                            if let (Some(cual), Some(donde)) = (caja(uno, 0x53AB), caja(uno, 0x53AC)) {
                                lugares.push((entero(cual) as u32, entero(donde)));
                            }
                        }
                    }
                }
                _ => {}
            }
            pos = pos.saturating_add(n + largo);
        }
        if m.primera_tanda == 0 {
            return Err("el archivo no trae video".into());
        }
        // Lo que no estaba antes de la primera tanda se busca donde el archivo dice que está.
        for (cual, donde) in lugares {
            let lugar = match cual {
                INFORMACION if informacion.is_none() => &mut informacion,
                PISTAS if pistas.is_none() => &mut pistas,
                INDICE if indice.is_none() => &mut indice,
                _ => continue,
            };
            let pos = m.desde.saturating_add(donde);
            if pos >= m.hasta || m.ir(pos).is_err() {
                continue;
            }
            if let Ok(Some((id, largo, _))) = m.anuncio() {
                if id == cual && largo != SIN_LARGO {
                    *lugar = m.contenido(largo, TOPE_DE_DATOS).ok();
                }
            }
        }
        if let Some(d) = &informacion {
            // Cuánto vale una unidad de tiempo (si no lo dice, una milésima de segundo) y cuánto dura.
            m.escala = caja(d, 0x2AD7B1).map(entero).filter(|e| *e > 0 && *e <= 1_000_000_000).unwrap_or(1_000_000);
            m.datos.duracion = caja(d, 0x4489).map(decimal).filter(|x| x.is_finite() && *x > 0.0).map_or(0.0, |x| x * m.escala as f64 / 1e9);
        }
        m.leer_pistas(&pistas.ok_or("el archivo no dice qué pistas trae")?)?;
        if let Some(d) = &indice {
            for (id, punto) in cajas(d) {
                if id != 0xBB {
                    continue;
                }
                let Some(momento) = caja(punto, 0xB3).map(entero) else { continue };
                for (id, lugar) in cajas(punto) {
                    if id == 0xB7 && caja(lugar, 0xF7).map(entero) == Some(m.pista) {
                        if let Some(donde) = caja(lugar, 0xF1).map(entero) {
                            m.indice.push((m.a_millonesimas(momento as i64), m.desde.saturating_add(donde)));
                        }
                    }
                }
            }
            m.indice.retain(|(_, donde)| *donde < m.hasta);
            m.indice.sort_unstable();
        }
        // Cuántas imágenes por segundo: si el archivo no lo dijo, se mira cuánto separa a las primeras.
        m.pos = m.primera_tanda;
        if m.datos.cuadros_por_segundo <= 0.0 {
            let mut momentos = Vec::new();
            let mut una = Vec::new();
            while momentos.len() < 48 {
                match m.leer(&mut una) {
                    Ok(Some(pts)) => momentos.push(pts),
                    _ => break,
                }
            }
            momentos.sort_unstable();
            let mut pasos: Vec<i64> = momentos.windows(2).map(|p| p[1] - p[0]).filter(|p| *p > 0).collect();
            pasos.sort_unstable();
            m.datos.cuadros_por_segundo = pasos.get(pasos.len() / 2).map_or(30.0, |p| 1e6 / *p as f64);
            (m.pos, m.tanda, m.clave_desde) = (m.primera_tanda, None, None);
        }
        Ok(m)
    }

    fn a_millonesimas(&self, unidades: i64) -> i64 {
        (unidades as i128 * self.escala as i128 / 1000).clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }

    /// De la caja de pistas: cuál es la de video, en qué formato viene y si hay sonido.
    fn leer_pistas(&mut self, d: &[u8]) -> Result<(), String> {
        let mut desconocido = None;
        for (id, pista) in cajas(d) {
            if id != 0xAE {
                continue;
            }
            match caja(pista, 0x83).map(entero) {
                Some(2) => self.datos.con_sonido = true,
                Some(1) if self.pista == 0 => {
                    let formato = caja(pista, 0x86).map(|f| String::from_utf8_lossy(f).trim_end_matches('\0').to_string()).unwrap_or_default();
                    let (codec, datos_generales) = match (formato.as_str(), caja(pista, 0x63A2)) {
                        ("V_MPEG4/ISO/AVC", Some(g)) => (Codec::H264, cabecera_h264(g)?),
                        ("V_MPEGH/ISO/HEVC", Some(g)) => (Codec::Hevc, cabecera_hevc(g)?),
                        _ => {
                            desconocido = Some(formato);
                            continue;
                        }
                    };
                    let medidas = caja(pista, 0xE0).unwrap_or(&[]);
                    let (ancho, alto) = (caja(medidas, 0xB0).map_or(0, entero), caja(medidas, 0xBA).map_or(0, entero));
                    if ancho == 0 || alto == 0 || ancho > 16384 || alto > 16384 {
                        return Err(format!("el video dice medir {ancho}×{alto}, que no puede ser"));
                    }
                    // Hay archivos que le quitan a cada imagen unos bytes del comienzo, siempre los
                    // mismos, y los anotan aquí. Cualquier otra forma de comprimir no se entiende.
                    if let Some(c) = caja(pista, 0x6D80).and_then(|c| caja(c, 0x6240)).and_then(|c| caja(c, 0x5034)) {
                        match caja(c, 0x4254).map(entero) {
                            Some(3) => self.repuesto = caja(c, 0x4255).unwrap_or(&[]).to_vec(),
                            _ => return Err("el video viene comprimido de una manera que todavía no se entiende".into()),
                        }
                    }
                    self.pista = caja(pista, 0xD7).map_or(0, entero);
                    (self.datos.codec, self.datos.ancho, self.datos.alto) = (codec, ancho as usize, alto as usize);
                    (self.largo_de_trozo, self.cabecera) = datos_generales;
                    // Cuánto dura cada imagen, en milmillonésimas de segundo, si lo dice.
                    if let Some(dura) = caja(pista, 0x23E383).map(entero).filter(|d| *d > 1_000_000 && *d < 1_000_000_000) {
                        self.datos.cuadros_por_segundo = 1e9 / dura as f64;
                    }
                }
                _ => {}
            }
        }
        if self.pista == 0 {
            return Err(match desconocido {
                Some(f) if !f.is_empty() => format!("el video viene en un formato que todavía no se reproduce ({f})"),
                _ => "el archivo no trae video".into(),
            });
        }
        Ok(())
    }

    /// De un trozo (ya en memoria: número de pista, momento dentro de la tanda, marcas y la
    /// imagen), la imagen lista para el decodificador, si es de la pista de video. Devuelve su
    /// momento y si el propio trozo dice que es clave.
    fn de_un_trozo(&self, d: &[u8], de_la_tanda: i64, salida: &mut Vec<u8>) -> Result<Option<(i64, bool)>, String> {
        let Some((pista, n)) = entero_variable(d) else { return mal() };
        if pista != self.pista {
            return Ok(None);
        }
        let Some(resto) = d.get(n..).filter(|r| r.len() >= 3) else { return mal() };
        let momento = de_la_tanda.saturating_add(i16::from_be_bytes([resto[0], resto[1]]) as i64);
        // Varias imágenes en un mismo trozo es cosa del sonido: en video no se usa, y no se entiende.
        if resto[2] & 0x06 != 0 {
            return Ok(None);
        }
        salida.clear();
        salida.extend_from_slice(&self.repuesto);
        salida.extend_from_slice(&resto[3..]);
        poner_marcas(salida, 0, self.largo_de_trozo)?;
        Ok(Some((self.a_millonesimas(momento), resto[2] & 0x80 != 0)))
    }

    /// ¿Es de la pista de video el trozo que empieza donde está parada la lectura? (Se miran solo
    /// sus primeros bytes: el sonido se salta sin leerlo.)
    fn es_de_video(&mut self) -> Result<bool, String> {
        let visto = self.r.fill_buf().map_err(|e| format!("no se pudo leer el video: {e}"))?;
        match entero_variable(visto) {
            Some((pista, _)) => Ok(pista == self.pista),
            // Quedó partido justo en el borde de lo que hay leído: se lee entero, por si acaso.
            None => Ok(true),
        }
    }
}

impl<R: BufRead + Seek + Send> Contenedor for Mkv<R> {
    fn datos(&self) -> &Datos {
        &self.datos
    }

    fn leer(&mut self, salida: &mut Vec<u8>) -> Result<Option<i64>, String> {
        loop {
            if self.pos >= self.hasta {
                return Ok(None);
            }
            if self.tanda.is_some_and(|(fin, _)| self.pos >= fin) {
                self.tanda = None;
            }
            self.ir(self.pos)?;
            let Some((id, largo, n)) = self.anuncio()? else { return Ok(None) };
            let Some((fin_de_la_tanda, de_la_tanda)) = self.tanda else {
                // Entre tandas: se entra a la que sigue; lo demás (el índice, etiquetas) se salta.
                if id == TANDA {
                    self.tanda = Some((if largo == SIN_LARGO { self.hasta } else { (self.pos + n).saturating_add(largo).min(self.hasta) }, 0));
                    self.pos += n;
                } else if largo == SIN_LARGO {
                    return Ok(None);
                } else {
                    self.pos = self.pos.saturating_add(n + largo);
                }
                continue;
            };
            // Dentro de una tanda. Una que no dijo su largo termina donde empieza otra caja de las grandes.
            if matches!(id, TANDA | INDICE | ETIQUETAS | CAPITULOS | ADJUNTOS | DONDE_ESTA | INFORMACION | PISTAS) {
                self.tanda = None;
                continue;
            }
            if largo == SIN_LARGO || self.pos.saturating_add(n + largo) > fin_de_la_tanda.max(self.pos) && fin_de_la_tanda != self.hasta {
                // Algo no calza: se da la tanda por terminada y se busca la siguiente.
                self.pos = fin_de_la_tanda;
                self.tanda = None;
                continue;
            }
            let sigue = self.pos.saturating_add(n + largo);
            if sigue > self.hasta {
                // El archivo se corta a mitad de este trozo (una copia que no terminó): hasta aquí llega.
                return Ok(None);
            }
            let imagen = match id {
                // El momento de la tanda.
                0xE7 => {
                    let d = self.contenido(largo, 8)?;
                    self.tanda = Some((fin_de_la_tanda, entero(&d) as i64));
                    None
                }
                // Un trozo suelto: lleva en sus marcas si es clave.
                0xA3 if largo <= TOPE_DE_UNA_IMAGEN as u64 && self.es_de_video()? => {
                    let d = self.contenido(largo, TOPE_DE_UNA_IMAGEN as u64)?;
                    self.de_un_trozo(&d, de_la_tanda, salida)?
                }
                // Un trozo con acompañamiento: es clave si no dice apoyarse en otro.
                0xA0 if largo <= TOPE_DE_UNA_IMAGEN as u64 => {
                    let d = self.contenido(largo, TOPE_DE_UNA_IMAGEN as u64)?;
                    let se_apoya = caja(&d, 0xFB).is_some();
                    match caja(&d, 0xA1) {
                        Some(trozo) => self.de_un_trozo(trozo, de_la_tanda, salida)?.map(|(momento, _)| (momento, !se_apoya)),
                        None => None,
                    }
                }
                _ => None,
            };
            self.pos = sigue;
            let Some((momento, clave)) = imagen else { continue };
            // Después de un salto (y al partir) no se entrega nada hasta la imagen clave que toca.
            if let Some(desde) = self.clave_desde {
                if !clave || momento < desde {
                    continue;
                }
                self.clave_desde = None;
            }
            if clave {
                // Los datos generales del video van delante de cada imagen clave.
                salida.splice(0..0, self.cabecera.iter().copied());
            }
            return Ok(Some(momento));
        }
    }

    fn saltar(&mut self, momento: i64) -> Result<(), String> {
        self.tanda = None;
        // Con índice: la última imagen clave de ese momento o de antes, y la tanda donde está.
        if let Some((de_la_clave, donde)) = self.indice.iter().rev().find(|(t, _)| *t <= momento).or(self.indice.first()).copied() {
            self.pos = donde;
            self.clave_desde = Some(de_la_clave.min(momento));
            return Ok(());
        }
        // Sin índice se recorren las tandas mirando solo el momento de cada una, hasta la última
        // que empieza antes del momento pedido (dejando unos segundos de margen: la imagen clave
        // puede estar en la tanda anterior). El decodificador parte de la primera clave que encuentre.
        let buscado = momento.saturating_sub(10_000_000);
        let (mut pos, mut elegida) = (self.primera_tanda, self.primera_tanda);
        while pos < self.hasta {
            self.ir(pos)?;
            let Some((id, largo, n)) = self.anuncio()? else { break };
            if largo == SIN_LARGO {
                // Sin largos no hay cómo saltar de tanda en tanda sin leerlas: se parte del comienzo.
                elegida = self.primera_tanda;
                break;
            }
            if id == TANDA {
                // El momento viene primero dentro de la tanda.
                let de_la_tanda = match self.anuncio()? {
                    Some((0xE7, l, _)) if l <= 8 => {
                        let d = self.contenido(l, 8)?;
                        self.a_millonesimas(entero(&d) as i64)
                    }
                    _ => i64::MAX,
                };
                if de_la_tanda > buscado {
                    break;
                }
                elegida = pos;
            }
            pos = pos.saturating_add(n + largo);
        }
        self.pos = elegida;
        self.clave_desde = Some(i64::MIN);
        Ok(())
    }
}
