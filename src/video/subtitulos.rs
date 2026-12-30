//! Subtítulos: el texto que acompaña a un video, en un archivo aparte con su mismo nombre.
//!
//! El formato de siempre es SubRip (`.srt`): bloques separados por una línea en blanco, cada uno
//! con un número, una línea con el momento en que aparece y en que se va
//! (`00:01:02,500 --> 00:01:05,000`) y el texto. WebVTT (`.vtt`) es casi lo mismo, con punto en
//! vez de coma. Aquí se leen los dos con la misma rutina, que perdona lo que suelen traer de
//! raro estos archivos: el número que falta, horas de un solo dígito, marcas de letra cursiva o
//! de posición entre el texto, y letras en la codificación antigua de Windows en vez de UTF-8.

use std::path::{Path, PathBuf};

/// Un texto y el tiempo en que está a la vista, en millonésimas de segundo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linea {
    pub desde: i64,
    pub hasta: i64,
    pub texto: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subtitulos {
    /// En orden de aparición.
    lineas: Vec<Linea>,
}

/// Un archivo de subtítulos no pesa más que esto (una película entera anda por los 100 KB), ni
/// trae más textos que estos.
const TOPE_DE_ARCHIVO: u64 = 8 * 1024 * 1024;
const TOPE_DE_LINEAS: usize = 50_000;

/// Pasa a texto los bytes de un archivo: UTF-8 si lo es (con o sin su marca al comienzo), UTF-16
/// si trae esa marca, y si no, la codificación antigua de Windows para Europa occidental, que es
/// como vienen muchos subtítulos en español.
pub fn a_texto(bytes: &[u8]) -> String {
    if let Some(resto) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(resto).into_owned();
    }
    for (marca, grande) in [([0xFFu8, 0xFE], false), ([0xFE, 0xFF], true)] {
        if let Some(resto) = bytes.strip_prefix(&marca) {
            let pares: Vec<u16> = resto.chunks_exact(2).map(|p| if grande { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) }).collect();
            return String::from_utf16_lossy(&pares);
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        // Cada byte es una letra; los de 0x80 a 0x9F son los signos que Windows agregó (comillas, rayas).
        Err(_) => bytes
            .iter()
            .map(|b| match b {
                0x80 => '€',
                0x85 => '…',
                0x91 => '‘',
                0x92 => '’',
                0x93 => '“',
                0x94 => '”',
                0x96 => '–',
                0x97 => '—',
                otro => *otro as char,
            })
            .collect(),
    }
}

/// Un momento escrito como `01:02:03,500`, `1:02:03.5` o `02:03.500`, en millonésimas de segundo.
fn momento(texto: &str) -> Option<i64> {
    let texto = texto.trim();
    let (entero, fraccion) = match texto.split_once([',', '.']) {
        Some((e, f)) => (e, f),
        None => (texto, ""),
    };
    let mut segundos = 0i64;
    let partes: Vec<&str> = entero.split(':').collect();
    if partes.is_empty() || partes.len() > 3 {
        return None;
    }
    for parte in &partes {
        let n: i64 = parte.trim().parse().ok().filter(|n| (0..100_000).contains(n))?;
        segundos = segundos * 60 + n;
    }
    // La fracción: los dígitos que traiga, como millonésimas.
    let digitos: String = fraccion.chars().take_while(|c| c.is_ascii_digit()).take(6).collect();
    let millonesimas = if digitos.is_empty() { 0 } else { digitos.parse::<i64>().ok()? * 10i64.pow(6 - digitos.len() as u32) };
    Some(segundos * 1_000_000 + millonesimas)
}

/// Saca del texto las marcas que no son para leer: `<i>`, `<font color=…>`, `{\an8}`.
fn sin_marcas(texto: &str) -> String {
    let mut limpio = String::with_capacity(texto.len());
    let mut cierre: Option<char> = None;
    for c in texto.chars() {
        match (cierre, c) {
            (Some(fin), c) if c == fin => cierre = None,
            (Some(_), _) => {}
            (None, '<') => cierre = Some('>'),
            (None, '{') => cierre = Some('}'),
            (None, c) => limpio.push(c),
        }
    }
    limpio
}

impl Subtitulos {
    /// Lee un archivo de subtítulos (SubRip o WebVTT). Lo que no se entiende se salta.
    pub fn de_texto(texto: &str) -> Subtitulos {
        let mut lineas: Vec<Linea> = Vec::new();
        let mut renglones = texto.lines().map(|r| r.trim_end_matches('\r')).peekable();
        while let Some(renglon) = renglones.next() {
            // Se busca el renglón de los tiempos; lo anterior (el número, o el título de WebVTT) se salta.
            let Some((desde, resto)) = renglon.split_once("-->") else { continue };
            // Después del segundo tiempo puede venir la posición en pantalla: no se usa.
            let hasta = resto.trim().split_whitespace().next().unwrap_or("");
            let (Some(desde), Some(hasta)) = (momento(desde), momento(hasta)) else { continue };
            let mut suyo = String::new();
            while let Some(r) = renglones.peek() {
                if r.trim().is_empty() || r.contains("-->") {
                    break;
                }
                let limpio = sin_marcas(r);
                if !limpio.trim().is_empty() && suyo.len() < 600 {
                    if !suyo.is_empty() {
                        suyo.push('\n');
                    }
                    suyo.push_str(limpio.trim());
                }
                renglones.next();
            }
            if hasta > desde && !suyo.is_empty() && lineas.len() < TOPE_DE_LINEAS {
                lineas.push(Linea { desde, hasta, texto: suyo });
            }
        }
        lineas.sort_by_key(|l| l.desde);
        Subtitulos { lineas }
    }

    pub fn de_archivo(ruta: &Path) -> Option<Subtitulos> {
        if std::fs::metadata(ruta).ok()?.len() > TOPE_DE_ARCHIVO {
            return None;
        }
        let s = Subtitulos::de_texto(&a_texto(&std::fs::read(ruta).ok()?));
        (!s.lineas.is_empty()).then_some(s)
    }

    /// Los subtítulos de un video: un archivo `.srt` o `.vtt` con su mismo nombre, en su misma
    /// carpeta (`pelicula.mkv` → `pelicula.srt`). También vale con el idioma entremedio
    /// (`pelicula.es.srt`); si hay varios, gana el que diga español.
    pub fn de(video: &Path) -> Option<(PathBuf, Subtitulos)> {
        let carpeta = video.parent()?;
        let nombre = video.file_stem()?.to_string_lossy().to_lowercase();
        let mut candidatos: Vec<(u8, PathBuf)> = Vec::new();
        for e in std::fs::read_dir(carpeta).ok()?.flatten().take(5000) {
            let ruta = e.path();
            let suyo = ruta.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let Some(sin_apellido) = suyo.strip_suffix(".srt").or_else(|| suyo.strip_suffix(".vtt")) else { continue };
            let Some(extra) = sin_apellido.strip_prefix(nombre.as_str()) else { continue };
            // Primero el del mismo nombre justo; después el que dice español; después cualquier otro idioma.
            let orden = match extra {
                "" => 0,
                ".es" | ".spa" | ".esp" | ".español" | ".spanish" | ".es-419" | ".es-es" | ".lat" => 1,
                otro if otro.starts_with('.') && !otro[1..].contains('.') => 2,
                _ => continue,
            };
            candidatos.push((orden, ruta));
        }
        candidatos.sort();
        candidatos.into_iter().find_map(|(_, ruta)| Subtitulos::de_archivo(&ruta).map(|s| (ruta, s)))
    }

    pub fn cuantos(&self) -> usize {
        self.lineas.len()
    }

    /// El texto que va en ese momento (millonésimas de segundo), si va alguno. Si dos se pisan,
    /// vale el que empezó último.
    pub fn en(&self, momento: i64) -> Option<&str> {
        let hasta = self.lineas.partition_point(|l| l.desde <= momento);
        // Los textos duran pocos segundos: basta mirar unos pocos hacia atrás.
        self.lineas[hasta.saturating_sub(8)..hasta].iter().rev().find(|l| l.hasta > momento).map(|l| l.texto.as_str())
    }
}
