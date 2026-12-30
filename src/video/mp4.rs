//! Lector de archivos MP4 (y MOV, que es su antecesor): de ahí salen las imágenes comprimidas
//! de un video, cada una con su momento.
//!
//! Un MP4 es una caja de cajas. Cada caja empieza con su largo y cuatro letras que dicen qué
//! es. La que importa se llama `moov`: adentro trae una `trak` por pista (la imagen, el sonido),
//! y cada pista trae tablas que dicen dónde está cada imagen dentro del archivo, cuánto pesa,
//! en qué momento va y si se puede empezar a mirar desde ella. Las imágenes mismas están aparte,
//! en la caja `mdat`, sin ningún orden que se pueda adivinar: por eso hay que leer las tablas.
//!
//! Aquí se lee solo la pista de video. El sonido lo lee Symphonia (`crate::sonido`), que ya
//! entiende estos archivos.
//!
//! Dos cosas que no son evidentes:
//!
//! - **El orden.** Las imágenes vienen guardadas en el orden en que hay que decodificarlas,
//!   que no siempre es el orden en que se muestran: una imagen puede apoyarse en otra que se
//!   muestra *después*. Por eso cada una trae dos tiempos: cuándo se decodifica y cuándo se ve.
//! - **Los separadores.** Dentro del MP4 cada trozo de una imagen va precedido por su largo. El
//!   decodificador los espera de la otra manera que tiene el formato H.264, con una marca fija
//!   (00 00 00 01) delante de cada trozo. Aquí se hace ese cambio, y se le agregan adelante los
//!   datos generales del video (tamaño, perfil), que el MP4 guarda aparte.
//!
//! Los archivos vienen de fuera y pueden estar dañados o hechos con mala intención: nada de lo
//! que dicen se cree sin revisarlo, y ningún número suyo decide cuánta memoria se pide sin un tope.

use std::io::{Read, Seek, SeekFrom};

/// En qué formato viene comprimida la imagen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
}

impl Codec {
    pub fn nombre(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::Hevc => "HEVC (H.265)",
        }
    }
}

/// Una imagen comprimida dentro del archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Muestra {
    /// Dónde empieza en el archivo, y cuánto pesa.
    pub desde: u64,
    pub largo: u32,
    /// Cuándo se decodifica y cuándo se muestra, en millonésimas de segundo.
    pub dts: i64,
    pub pts: i64,
    /// Se puede empezar a decodificar desde ella, sin las anteriores.
    pub clave: bool,
}

/// La pista de video de un archivo.
#[derive(Clone, Debug)]
pub struct PistaDeVideo {
    pub codec: Codec,
    /// El tamaño con que se muestra, en píxeles.
    pub ancho: u32,
    pub alto: u32,
    /// Cuánto hay que girarla al mostrarla, en grados hacia la derecha (0, 90, 180 o 270): los
    /// teléfonos graban siempre apaisado y anotan aquí cómo estaban tomados.
    pub giro: u16,
    /// Las imágenes, en el orden en que se decodifican.
    pub muestras: Vec<Muestra>,
    /// De cuántos bytes es el largo que precede a cada trozo de una imagen.
    largo_de_trozo: usize,
    /// Lo que hace falta para seguir armando la lista cuando el video viene «en pedazos»: el
    /// número de la pista, su escala de tiempo y dónde empieza la película dentro de ella.
    numero: u32,
    escala: u32,
    parte_en: i64,
    en_blanco: i64,
    /// Los datos generales del video, ya con sus marcas: van delante de cada imagen clave.
    pub cabecera: Vec<u8>,
}

/// Lo que se sabe de un archivo con solo leer sus tablas.
#[derive(Clone, Debug)]
pub struct Mp4 {
    pub video: Option<PistaDeVideo>,
    pub con_sonido: bool,
    /// Lo que dura, en segundos.
    pub duracion: f64,
    /// Si trae una pista de video en un formato que aquí no se reconoce, sus cuatro letras.
    pub video_desconocido: Option<String>,
}

/// Las tablas de un archivo no pesan más que esto, por largo que sea (una película de tres horas
/// anda por los 10 MB). Un archivo que diga más está dañado, o quiere que se pida memoria de más.
const TOPE_DE_TABLAS: u64 = 96 * 1024 * 1024;
/// Ni tiene más imágenes que estas (más de un día a 60 por segundo).
const TOPE_DE_MUESTRAS: usize = 6_000_000;
/// Una imagen comprimida no pesa más que esto.
pub const TOPE_DE_UNA_IMAGEN: u32 = 16 * 1024 * 1024;

const MARCA: [u8; 4] = [0, 0, 0, 1];

/// Un cursor sobre un trozo de memoria: cada lectura revisa que haya de dónde leer.
struct Cursor<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Cursor<'a> {
    fn nuevo(d: &'a [u8]) -> Self {
        Cursor { d, p: 0 }
    }
    fn tomar(&mut self, n: usize) -> Result<&'a [u8], String> {
        let fin = self.p.checked_add(n).filter(|f| *f <= self.d.len()).ok_or("el archivo está cortado o dañado")?;
        let t = &self.d[self.p..fin];
        self.p = fin;
        Ok(t)
    }
    fn saltar(&mut self, n: usize) -> Result<(), String> {
        self.tomar(n).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.tomar(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes(self.tomar(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.tomar(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_be_bytes(self.tomar(8)?.try_into().unwrap()))
    }
    fn resto(&self) -> &'a [u8] {
        &self.d[self.p..]
    }
}

/// Las cajas que hay, una tras otra, en un trozo de memoria: sus cuatro letras y su contenido.
/// Una caja con un largo imposible corta el recorrido ahí.
fn cajas(d: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut lista = Vec::new();
    let mut p = 0usize;
    while p + 8 <= d.len() {
        let largo = u32::from_be_bytes(d[p..p + 4].try_into().unwrap()) as u64;
        let tipo: [u8; 4] = d[p + 4..p + 8].try_into().unwrap();
        let (cabeza, largo) = match largo {
            // Largo 1: el de verdad viene después, en ocho bytes. Largo 0: hasta el final.
            1 if p + 16 <= d.len() => (16usize, u64::from_be_bytes(d[p + 8..p + 16].try_into().unwrap())),
            1 => break,
            0 => (8, (d.len() - p) as u64),
            n => (8, n),
        };
        if largo < cabeza as u64 || largo > (d.len() - p) as u64 {
            break;
        }
        let fin = p + largo as usize;
        lista.push((tipo, &d[p + cabeza..fin]));
        p = fin;
    }
    lista
}

fn caja<'a>(d: &'a [u8], tipo: &[u8; 4]) -> Option<&'a [u8]> {
    cajas(d).into_iter().find(|(t, _)| t == tipo).map(|(_, c)| c)
}

/// Lee de un archivo lo que dicen sus tablas. No lee ninguna imagen.
pub fn leer<R: Read + Seek>(archivo: &mut R) -> Result<Mp4, String> {
    let error = |e: std::io::Error| format!("no se pudo leer el archivo: {e}");
    let total = archivo.seek(SeekFrom::End(0)).map_err(error)?;
    let mut p = 0u64;
    let mut tablas: Option<Vec<u8>> = None;
    // Un video «en pedazos» trae, en vez de una tabla al comienzo, una tabla chica delante de
    // cada pedazo: se juntan todas (dónde empieza cada una en el archivo, y su contenido).
    let mut pedazos: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut peso_de_los_pedazos = 0u64;
    let mut reconocido = false;
    while p + 8 <= total {
        archivo.seek(SeekFrom::Start(p)).map_err(error)?;
        let mut cabeza = [0u8; 16];
        archivo.read_exact(&mut cabeza[..8]).map_err(error)?;
        let tipo: [u8; 4] = cabeza[4..8].try_into().unwrap();
        let mut largo = u32::from_be_bytes(cabeza[..4].try_into().unwrap()) as u64;
        let mut de_cabeza = 8u64;
        if largo == 1 {
            archivo.read_exact(&mut cabeza[8..16]).map_err(error)?;
            largo = u64::from_be_bytes(cabeza[8..16].try_into().unwrap());
            de_cabeza = 16;
        } else if largo == 0 {
            largo = total - p;
        }
        if largo < de_cabeza || largo > total - p {
            // Un archivo que se cortó al copiarlo: vale lo que se alcanzó a leer.
            break;
        }
        match &tipo {
            b"ftyp" | b"mdat" | b"free" | b"wide" | b"skip" => reconocido = true,
            b"moof" => {
                reconocido = true;
                let adentro = largo - de_cabeza;
                peso_de_los_pedazos += adentro;
                if peso_de_los_pedazos > TOPE_DE_TABLAS {
                    return Err("las tablas del archivo pesan demasiado: está dañado".into());
                }
                let mut datos = vec![0u8; adentro as usize];
                archivo.read_exact(&mut datos).map_err(error)?;
                pedazos.push((p, datos));
            }
            b"moov" => {
                reconocido = true;
                let adentro = largo - de_cabeza;
                if adentro > TOPE_DE_TABLAS {
                    return Err("las tablas del archivo pesan demasiado: está dañado".into());
                }
                let mut datos = vec![0u8; adentro as usize];
                archivo.read_exact(&mut datos).map_err(error)?;
                tablas = Some(datos);
            }
            _ => {}
        }
        p += largo;
    }
    let Some(tablas) = tablas else {
        return Err(if reconocido { "el archivo está incompleto: le faltan sus tablas (se cortó al copiarlo, o al grabarlo)".into() } else { "no es un archivo MP4".into() });
    };
    let mut mp4 = de_tablas(&tablas, total)?;
    if !pedazos.is_empty() {
        if let Some(pista) = &mut mp4.video {
            let de_fabrica = valores_de_fabrica(&tablas, pista.numero);
            let mut dts = i64::MIN;
            for (donde, pedazo) in &pedazos {
                // Un pedazo dañado se salta: el video sigue con el siguiente.
                let _ = agregar_pedazo(pista, pedazo, *donde, total, de_fabrica, &mut dts);
            }
            if let (Some(primera), Some(ultima)) = (pista.muestras.iter().map(|m| m.pts).min(), pista.muestras.iter().map(|m| m.pts).max()) {
                mp4.duracion = mp4.duracion.max((ultima - primera.min(0)) as f64 / 1e6);
            }
        }
    }
    if let Some(v) = &mp4.video {
        if v.muestras.is_empty() {
            mp4.video = None;
        }
    }
    Ok(mp4)
}

/// Lo mismo, a partir de la caja `moov` ya leída. `total` es el largo del archivo: ninguna
/// imagen puede estar más allá.
fn de_tablas(moov: &[u8], total: u64) -> Result<Mp4, String> {
    // La escala de tiempo general (unidades por segundo) y lo que dura todo.
    let (escala_general, duracion_general) = match caja(moov, b"mvhd") {
        Some(d) => {
            let mut c = Cursor::nuevo(d);
            let version = c.u8()?;
            c.saltar(3)?;
            if version == 1 {
                c.saltar(16)?;
                (c.u32()?, c.u64()?)
            } else {
                c.saltar(8)?;
                (c.u32()?, c.u32()? as u64)
            }
        }
        None => (1000, 0),
    };
    let mut mp4 = Mp4 { video: None, con_sonido: false, duracion: if escala_general > 0 { duracion_general as f64 / escala_general as f64 } else { 0.0 }, video_desconocido: None };
    for (tipo, trak) in cajas(moov) {
        if &tipo != b"trak" {
            continue;
        }
        let Some(mdia) = caja(trak, b"mdia") else { continue };
        let de_que = caja(mdia, b"hdlr").and_then(|h| h.get(8..12));
        match de_que {
            Some(b"soun") => mp4.con_sonido = true,
            Some(b"vide") if mp4.video.is_none() => match pista_de_video(trak, mdia, escala_general, total)? {
                Ok(pista) => {
                    if let (Some(primera), Some(ultima)) = (pista.muestras.iter().map(|m| m.pts).min(), pista.muestras.iter().map(|m| m.pts).max()) {
                        // Si el archivo no dice cuánto dura, lo dicen sus imágenes.
                        if mp4.duracion <= 0.0 {
                            mp4.duracion = (ultima - primera.min(0)) as f64 / 1e6;
                        }
                    }
                    mp4.video = Some(pista);
                }
                Err(letras) => mp4.video_desconocido = Some(letras),
            },
            _ => {}
        }
    }
    Ok(mp4)
}

/// Arma la pista de video. `Ok(Err(letras))` = viene en un formato que aquí no se reconoce.
fn pista_de_video(trak: &[u8], mdia: &[u8], escala_general: u32, total: u64) -> Result<Result<PistaDeVideo, String>, String> {
    // La escala de tiempo de la pista.
    let escala = {
        let mut c = Cursor::nuevo(caja(mdia, b"mdhd").ok_or("a la pista de video le falta su escala de tiempo")?);
        let version = c.u8()?;
        c.saltar(3)?;
        c.saltar(if version == 1 { 16 } else { 8 })?;
        c.u32()?
    };
    if escala == 0 {
        return Err("la pista de video dice una escala de tiempo imposible".into());
    }
    let tablas = caja(mdia, b"minf").and_then(|m| caja(m, b"stbl")).ok_or("a la pista de video le faltan sus tablas")?;

    // Qué formato es, sus medidas y sus datos generales.
    let mut c = Cursor::nuevo(caja(tablas, b"stsd").ok_or("la pista de video no dice en qué formato viene")?);
    c.saltar(8)?;
    let entradas = cajas(c.resto());
    let Some((letras, entrada)) = entradas.first() else { return Err("la pista de video no dice en qué formato viene".into()) };
    let codec = match letras {
        b"avc1" | b"avc3" => Codec::H264,
        b"hvc1" | b"hev1" => Codec::Hevc,
        otras => return Ok(Err(String::from_utf8_lossy(otras).trim().to_string())),
    };
    let mut c = Cursor::nuevo(entrada);
    c.saltar(24)?;
    let (ancho, alto) = (c.u16()? as u32, c.u16()? as u32);
    c.saltar(50)?;
    let extras = c.resto();
    let (largo_de_trozo, cabecera) = match codec {
        Codec::H264 => cabecera_h264(caja(extras, b"avcC").ok_or("al video le faltan sus datos generales (avcC)")?)?,
        Codec::Hevc => cabecera_hevc(caja(extras, b"hvcC").ok_or("al video le faltan sus datos generales (hvcC)")?)?,
    };
    if ancho == 0 || alto == 0 || ancho > 16384 || alto > 16384 {
        return Err(format!("el video dice medir {ancho}×{alto}, que no puede ser"));
    }

    // Cuánto dura cada imagen (de ahí sale cuándo se decodifica cada una).
    let mut duraciones: Vec<(u32, u32)> = Vec::new();
    if let Some(d) = caja(tablas, b"stts") {
        let mut c = Cursor::nuevo(d);
        c.saltar(4)?;
        for _ in 0..c.u32()?.min(TOPE_DE_MUESTRAS as u32) {
            duraciones.push((c.u32()?, c.u32()?));
        }
    }
    // Cuánto después de decodificarse se muestra cada una (solo si hay imágenes fuera de orden).
    let mut corrimientos: Vec<(u32, i64)> = Vec::new();
    if let Some(d) = caja(tablas, b"ctts") {
        let mut c = Cursor::nuevo(d);
        let version = c.u8()?;
        c.saltar(3)?;
        for _ in 0..c.u32()?.min(TOPE_DE_MUESTRAS as u32) {
            let cuantas = c.u32()?;
            // En la versión 0 el número no tiene signo, pero hay programas que igual lo escriben
            // negativo: leído con signo sirve para los dos casos (nadie corre una imagen 2^31).
            let _ = version;
            corrimientos.push((cuantas, c.i32()? as i64));
        }
    }
    // Cuánto pesa cada una.
    let mut c = Cursor::nuevo(caja(tablas, b"stsz").ok_or("la pista de video no dice cuánto pesa cada imagen")?);
    c.saltar(4)?;
    let (peso_fijo, cuantas) = (c.u32()?, c.u32()? as usize);
    if cuantas > TOPE_DE_MUESTRAS {
        return Err("el video dice tener más imágenes de las que puede tener".into());
    }
    let pesos = if peso_fijo == 0 { c.tomar(cuantas.checked_mul(4).ok_or("tabla imposible")?)? } else { &[][..] };
    let peso = |i: usize| if peso_fijo != 0 { peso_fijo } else { u32::from_be_bytes(pesos[i * 4..i * 4 + 4].try_into().unwrap()) };
    // Las imágenes van agrupadas en tandas: dónde empieza cada tanda en el archivo…
    let mut tandas: Vec<u64> = Vec::new();
    if let Some(d) = caja(tablas, b"stco") {
        let mut c = Cursor::nuevo(d);
        c.saltar(4)?;
        for _ in 0..c.u32()?.min(TOPE_DE_MUESTRAS as u32) {
            tandas.push(c.u32()? as u64);
        }
    } else if let Some(d) = caja(tablas, b"co64") {
        let mut c = Cursor::nuevo(d);
        c.saltar(4)?;
        for _ in 0..c.u32()?.min(TOPE_DE_MUESTRAS as u32) {
            tandas.push(c.u64()?);
        }
    }
    // …y cuántas imágenes trae cada una (dicho por tramos: «desde la tanda tal, tantas»).
    let mut por_tanda: Vec<(u32, u32)> = Vec::new();
    if let Some(d) = caja(tablas, b"stsc") {
        let mut c = Cursor::nuevo(d);
        c.saltar(4)?;
        for _ in 0..c.u32()?.min(TOPE_DE_MUESTRAS as u32) {
            let (primera, cuantas) = (c.u32()?, c.u32()?);
            c.saltar(4)?;
            por_tanda.push((primera, cuantas));
        }
    }
    // Cuáles son clave. Si la tabla no está, lo son todas.
    let mut claves: Option<Vec<u32>> = None;
    if let Some(d) = caja(tablas, b"stss") {
        let mut c = Cursor::nuevo(d);
        c.saltar(4)?;
        let mut lista = Vec::new();
        for _ in 0..c.u32()?.min(TOPE_DE_MUESTRAS as u32) {
            lista.push(c.u32()?);
        }
        lista.sort_unstable();
        claves = Some(lista);
    }
    // El comienzo: un archivo puede decir «la película empieza en tal momento de la pista», y
    // también «los primeros tantos segundos van en blanco».
    let (mut parte_en, mut en_blanco) = (0i64, 0i64);
    if let Some(d) = caja(trak, b"edts").and_then(|e| caja(e, b"elst")) {
        let mut c = Cursor::nuevo(d);
        let version = c.u8()?;
        c.saltar(3)?;
        for _ in 0..c.u32()?.min(64) {
            let (dura, desde) = if version == 1 { (c.u64()? as i64, c.u64()? as i64) } else { (c.u32()? as i64, c.i32()? as i64) };
            c.saltar(4)?;
            if desde < 0 {
                en_blanco = en_blanco.saturating_add(dura);
            } else {
                parte_en = desde;
                break;
            }
        }
    }
    let a_millonesimas = |unidades: i64, escala: u32| (unidades as i128 * 1_000_000 / escala.max(1) as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
    // (El comienzo se resta antes de cambiar de unidades: por separado, el redondeo de cada
    // cuenta dejaría algunas imágenes una millonésima corridas.)
    let en_blanco = a_millonesimas(en_blanco, escala_general);
    let momento = |unidades: i64| a_millonesimas(unidades.saturating_sub(parte_en), escala).saturating_add(en_blanco);

    // Con todo eso, la lista de imágenes.
    let mut muestras = Vec::with_capacity(cuantas);
    let (mut i, mut tramo) = (0usize, 0usize);
    let (mut dts, mut d_tramo, mut d_quedan) = (0i64, 0usize, duraciones.first().map_or(0, |d| d.0));
    let (mut c_tramo, mut c_quedan) = (0usize, corrimientos.first().map_or(0, |c| c.0));
    'tandas: for (t, &desde_tanda) in tandas.iter().enumerate() {
        let numero = t as u32 + 1;
        while tramo + 1 < por_tanda.len() && por_tanda[tramo + 1].0 <= numero {
            tramo += 1;
        }
        let en_esta = por_tanda.get(tramo).map_or(0, |p| p.1);
        let mut desde = desde_tanda;
        for _ in 0..en_esta {
            if i >= cuantas {
                break 'tandas;
            }
            let largo = peso(i);
            if largo > TOPE_DE_UNA_IMAGEN || desde.checked_add(largo as u64).is_none_or(|fin| fin > total) {
                // De aquí en adelante el archivo no tiene lo que dice: se reproduce hasta aquí.
                break 'tandas;
            }
            while d_quedan == 0 && d_tramo + 1 < duraciones.len() {
                d_tramo += 1;
                d_quedan = duraciones[d_tramo].0;
            }
            while c_quedan == 0 && c_tramo + 1 < corrimientos.len() {
                c_tramo += 1;
                c_quedan = corrimientos[c_tramo].0;
            }
            let corrimiento = if c_quedan > 0 { corrimientos[c_tramo].1 } else { 0 };
            let clave = claves.as_ref().is_none_or(|c| c.binary_search(&(i as u32 + 1)).is_ok());
            muestras.push(Muestra { desde, largo, dts: momento(dts), pts: momento(dts.saturating_add(corrimiento)), clave });
            dts = dts.saturating_add(duraciones.get(d_tramo).map_or(0, |d| d.1 as i64));
            d_quedan = d_quedan.saturating_sub(1);
            c_quedan = c_quedan.saturating_sub(1);
            desde += largo as u64;
            i += 1;
        }
    }
    // El número de la pista: va en su cabecera, después de las fechas.
    let numero = caja(trak, b"tkhd").and_then(|d| d.get(if d.first() == Some(&1) { 20..24 } else { 12..16 })).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap()));
    Ok(Ok(PistaDeVideo { codec, ancho, alto, giro: giro_de(caja(trak, b"tkhd")), muestras, largo_de_trozo, cabecera, numero, escala, parte_en, en_blanco }))
}

/// El giro que anota la pista: viene como una tabla de números para girar y deformar la imagen;
/// aquí solo se reconocen los cuatro giros derechos.
fn giro_de(tkhd: Option<&[u8]>) -> u16 {
    let Some(d) = tkhd else { return 0 };
    let desde = if d.first() == Some(&1) { 52 } else { 40 };
    let Some(m) = d.get(desde..desde + 36) else { return 0 };
    let n = |i: usize| i32::from_be_bytes(m[i * 4..i * 4 + 4].try_into().unwrap());
    // (a, b; c, d) en punto fijo de 16 bits: 1 = 65536.
    match (n(0).signum(), n(1).signum(), n(3).signum(), n(4).signum()) {
        (0, 1, -1, 0) => 90,
        (-1, 0, 0, -1) => 180,
        (0, -1, 1, 0) => 270,
        _ => 0,
    }
}

/// Los datos generales de un video H.264 (caja `avcC`): de cuántos bytes es el largo de cada
/// trozo, y los datos mismos (SPS y PPS) ya con sus marcas delante.
pub(super) fn cabecera_h264(d: &[u8]) -> Result<(usize, Vec<u8>), String> {
    let mut c = Cursor::nuevo(d);
    c.saltar(4)?;
    let largo_de_trozo = (c.u8()? & 3) as usize + 1;
    let mut cabecera = Vec::new();
    for vuelta in 0..2 {
        let cuantos = if vuelta == 0 { c.u8()? & 31 } else { c.u8()? };
        for _ in 0..cuantos {
            let n = c.u16()? as usize;
            cabecera.extend_from_slice(&MARCA);
            cabecera.extend_from_slice(c.tomar(n)?);
        }
    }
    Ok((largo_de_trozo, cabecera))
}

/// Lo mismo para HEVC (caja `hvcC`): ahí vienen en listas, una por tipo de dato.
pub(super) fn cabecera_hevc(d: &[u8]) -> Result<(usize, Vec<u8>), String> {
    let mut c = Cursor::nuevo(d);
    c.saltar(21)?;
    let largo_de_trozo = (c.u8()? & 3) as usize + 1;
    let mut cabecera = Vec::new();
    for _ in 0..c.u8()? {
        c.saltar(1)?;
        for _ in 0..c.u16()? {
            let n = c.u16()? as usize;
            cabecera.extend_from_slice(&MARCA);
            cabecera.extend_from_slice(c.tomar(n)?);
        }
    }
    Ok((largo_de_trozo, cabecera))
}

impl PistaDeVideo {
    /// Lo que dura un cuadro, en segundos (el más corriente entre los primeros).
    pub fn segundos_por_cuadro(&self) -> f64 {
        let mut pasos: Vec<i64> = self.muestras.windows(2).take(240).map(|p| p[1].dts - p[0].dts).filter(|p| *p > 0).collect();
        pasos.sort_unstable();
        pasos.get(pasos.len() / 2).map_or(1.0 / 30.0, |p| *p as f64 / 1e6)
    }

    /// La imagen clave desde la que hay que decodificar para llegar a mostrar ese momento
    /// (en millonésimas de segundo): la última que se muestra en ese momento o antes.
    pub fn clave_para(&self, momento: i64) -> usize {
        let mut elegida = 0;
        for (i, m) in self.muestras.iter().enumerate() {
            if m.clave {
                if m.pts > momento && i > 0 {
                    break;
                }
                elegida = i;
            }
        }
        elegida
    }

    /// Lee del archivo la imagen número `i` y la deja en `salida` como la espera el decodificador:
    /// cada trozo con su marca delante, y los datos generales al comienzo si es una imagen clave.
    pub fn leer_muestra<R: Read + Seek>(&self, archivo: &mut R, i: usize, salida: &mut Vec<u8>) -> Result<(), String> {
        let m = self.muestras.get(i).ok_or("no hay tal imagen")?;
        salida.clear();
        if m.clave {
            salida.extend_from_slice(&self.cabecera);
        }
        let desde = salida.len();
        salida.resize(desde + m.largo as usize, 0);
        archivo.seek(SeekFrom::Start(m.desde)).and_then(|_| archivo.read_exact(&mut salida[desde..])).map_err(|e| format!("no se pudo leer el video: {e}"))?;
        poner_marcas(salida, desde, self.largo_de_trozo)
    }
}

/// Cambia, de `desde` en adelante, el largo que precede a cada trozo por la marca fija.
pub(super) fn poner_marcas(datos: &mut Vec<u8>, desde: usize, n: usize) -> Result<(), String> {
    let mal = || "una imagen del video está dañada".to_string();
    if n == 4 {
        // El caso de siempre: el largo ocupa lo mismo que la marca, y se cambia en su lugar.
        let mut p = desde;
        while p < datos.len() {
            let cabeza = datos.get(p..p + 4).ok_or_else(mal)?;
            let largo = u32::from_be_bytes(cabeza.try_into().unwrap()) as usize;
            datos[p..p + 4].copy_from_slice(&MARCA);
            p = p.checked_add(4 + largo).filter(|f| *f <= datos.len()).ok_or_else(mal)?;
        }
        return Ok(());
    }
    let original = datos.split_off(desde);
    let mut p = 0;
    while p < original.len() {
        let cabeza = original.get(p..p + n).ok_or_else(mal)?;
        let largo = cabeza.iter().fold(0usize, |a, b| (a << 8) | *b as usize);
        let trozo = original.get(p + n..p + n + largo).ok_or_else(mal)?;
        datos.extend_from_slice(&MARCA);
        datos.extend_from_slice(trozo);
        p += n + largo;
    }
    Ok(())
}

/// Lo que un video «en pedazos» dice una sola vez, al comienzo, para todas las imágenes de una
/// pista que no digan otra cosa: cuánto duran, cuánto pesan y qué marcas llevan (caja `trex`).
fn valores_de_fabrica(moov: &[u8], pista: u32) -> (u32, u32, u32) {
    let Some(mvex) = caja(moov, b"mvex") else { return (0, 0, 0) };
    for (tipo, d) in cajas(mvex) {
        if &tipo == b"trex" && d.len() >= 24 && u32::from_be_bytes(d[4..8].try_into().unwrap()) == pista {
            let n = |i: usize| u32::from_be_bytes(d[i..i + 4].try_into().unwrap());
            return (n(12), n(16), n(20));
        }
    }
    (0, 0, 0)
}

/// Agrega a la lista las imágenes de un pedazo (caja `moof`, que empieza en `donde`). `dts` lleva
/// la cuenta del tiempo entre un pedazo y el siguiente, por si alguno no dice dónde empieza
/// (`i64::MIN` = todavía no se sabe).
fn agregar_pedazo(pista: &mut PistaDeVideo, moof: &[u8], donde: u64, total: u64, de_fabrica: (u32, u32, u32), dts: &mut i64) -> Result<(), String> {
    let a_millonesimas = |unidades: i64| (unidades.saturating_sub(pista.parte_en) as i128 * 1_000_000 / pista.escala.max(1) as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
    for (tipo, traf) in cajas(moof) {
        if &tipo != b"traf" {
            continue;
        }
        // La cabecera del pedazo para una pista: de quién es, y sus valores para todas sus imágenes.
        let mut c = Cursor::nuevo(caja(traf, b"tfhd").ok_or("pedazo sin cabecera")?);
        let marcas = c.u32()? & 0x00FF_FFFF;
        if c.u32()? != pista.numero {
            continue;
        }
        let base = if marcas & 0x1 != 0 { c.u64()? } else { donde };
        if marcas & 0x2 != 0 {
            c.saltar(4)?;
        }
        let dura = if marcas & 0x8 != 0 { c.u32()? } else { de_fabrica.0 };
        let pesa = if marcas & 0x10 != 0 { c.u32()? } else { de_fabrica.1 };
        let lleva = if marcas & 0x20 != 0 { c.u32()? } else { de_fabrica.2 };
        // En qué momento de la pista empieza.
        if let Some(d) = caja(traf, b"tfdt") {
            let mut c = Cursor::nuevo(d);
            let version = c.u8()?;
            c.saltar(3)?;
            *dts = if version == 1 { c.u64()? as i64 } else { c.u32()? as i64 };
        } else if *dts == i64::MIN {
            *dts = 0;
        }
        // Las tandas de imágenes del pedazo. Si una no dice dónde están sus datos, siguen a los de la anterior.
        let mut sigue_en = base;
        for (tipo, d) in cajas(traf) {
            if &tipo != b"trun" {
                continue;
            }
            let mut c = Cursor::nuevo(d);
            let version = c.u8()?;
            let marcas = u32::from_be_bytes([0, c.u8()?, c.u8()?, c.u8()?]);
            let cuantas = c.u32()? as usize;
            if pista.muestras.len() + cuantas > TOPE_DE_MUESTRAS {
                return Err("el video dice tener más imágenes de las que puede tener".into());
            }
            let mut desde = if marcas & 0x1 != 0 { base.wrapping_add(c.i32()? as i64 as u64) } else { sigue_en };
            let de_la_primera = if marcas & 0x4 != 0 { Some(c.u32()?) } else { None };
            for i in 0..cuantas {
                let duracion = if marcas & 0x100 != 0 { c.u32()? } else { dura };
                let largo = if marcas & 0x200 != 0 { c.u32()? } else { pesa };
                let suyas = if marcas & 0x400 != 0 { c.u32()? } else { lleva };
                let corrimiento = if marcas & 0x800 != 0 { if version == 0 { c.u32()? as i32 as i64 } else { c.i32()? as i64 } } else { 0 };
                let suyas = de_la_primera.filter(|_| i == 0).unwrap_or(suyas);
                if largo > TOPE_DE_UNA_IMAGEN || desde.checked_add(largo as u64).is_none_or(|fin| fin > total) {
                    return Err("un pedazo del video dice tener imágenes que no están en el archivo".into());
                }
                // Una imagen es clave si no dice que depende de otras (el bit 16 de sus marcas).
                pista.muestras.push(Muestra { desde, largo, dts: a_millonesimas(*dts).saturating_add(pista.en_blanco), pts: a_millonesimas(dts.saturating_add(corrimiento)).saturating_add(pista.en_blanco), clave: suyas & 0x0001_0000 == 0 });
                *dts = dts.saturating_add(duracion as i64);
                desde += largo as u64;
            }
            sigue_en = desde;
        }
    }
    Ok(())
}
