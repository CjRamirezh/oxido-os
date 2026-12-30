//! El archivo de un video, visto sin importar de qué clase es: de ahí salen las imágenes
//! comprimidas, una tras otra, cada una con su momento.
//!
//! Hay dos clases de archivo, y cada una se lee de otra manera:
//!
//! - **MP4** (`mp4.rs`) trae tablas que dicen dónde está cada imagen: se leen enteras al abrir.
//! - **Matroska**, los `.mkv` (`mkv.rs`), no trae tablas: las imágenes vienen intercaladas con
//!   el sonido en tandas, y se van encontrando a medida que se lee.
//!
//! Qué clase es se sabe por los primeros bytes del archivo, no por su apellido.

use super::mp4::{self, PistaDeVideo};
use super::Datos;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub trait Contenedor: Send {
    /// Lo que se sabe del video con solo abrirlo.
    fn datos(&self) -> &Datos;
    /// Deja en `salida` la próxima imagen comprimida, en el orden en que se decodifican y como
    /// la espera el decodificador (con sus marcas, y los datos generales delante de las claves).
    /// Devuelve el momento en que se muestra, en millonésimas de segundo; `None` = se acabó.
    fn leer(&mut self, salida: &mut Vec<u8>) -> Result<Option<i64>, String>;
    /// Se coloca en la imagen clave desde la que hay que decodificar para llegar a mostrar ese
    /// momento: la próxima que entregue `leer` es esa.
    fn saltar(&mut self, momento: i64) -> Result<(), String>;
}

/// Abre un archivo de video y reconoce de qué clase es.
pub fn abrir(ruta: &Path) -> Result<Box<dyn Contenedor>, String> {
    let mut archivo = std::fs::File::open(ruta).map_err(|e| format!("no se pudo abrir: {e}"))?;
    let mut comienzo = [0u8; 4];
    let leidos = archivo.read(&mut comienzo).map_err(|e| format!("no se pudo leer el archivo: {e}"))?;
    archivo.seek(SeekFrom::Start(0)).map_err(|e| format!("no se pudo leer el archivo: {e}"))?;
    if leidos == 4 && comienzo == super::mkv::COMIENZO {
        return Ok(Box::new(super::mkv::Mkv::abrir(std::io::BufReader::with_capacity(64 * 1024, archivo))?));
    }
    Ok(Box::new(EnMp4::abrir(archivo)?))
}

/// Un MP4 abierto: sus tablas, y por cuál imagen va.
pub struct EnMp4<R> {
    archivo: R,
    pista: PistaDeVideo,
    datos: Datos,
    siguiente: usize,
}

impl<R: Read + Seek + Send> EnMp4<R> {
    pub fn abrir(mut archivo: R) -> Result<EnMp4<R>, String> {
        let mp4 = mp4::leer(&mut archivo)?;
        let Some(pista) = mp4.video else {
            return Err(match &mp4.video_desconocido {
                Some(letras) => format!("el video viene en un formato que todavía no se reproduce ({letras})"),
                None => "el archivo no trae video".into(),
            });
        };
        let por_cuadro = pista.segundos_por_cuadro();
        let ultima = pista.muestras.iter().map(|m| m.pts).max().unwrap_or(0) as f64 / 1e6 + por_cuadro;
        let datos = Datos {
            ancho: pista.ancho as usize,
            alto: pista.alto as usize,
            giro: pista.giro,
            duracion: if mp4.duracion > 0.0 { mp4.duracion.max(ultima) } else { ultima },
            con_sonido: mp4.con_sonido,
            codec: pista.codec,
            cuadros_por_segundo: if por_cuadro > 0.0 { 1.0 / por_cuadro } else { 0.0 },
        };
        Ok(EnMp4 { archivo, pista, datos, siguiente: 0 })
    }
}

impl<R: Read + Seek + Send> Contenedor for EnMp4<R> {
    fn datos(&self) -> &Datos {
        &self.datos
    }

    fn leer(&mut self, salida: &mut Vec<u8>) -> Result<Option<i64>, String> {
        while let Some(muestra) = self.pista.muestras.get(self.siguiente) {
            let pts = muestra.pts;
            self.siguiente += 1;
            match self.pista.leer_muestra(&mut self.archivo, self.siguiente - 1, salida) {
                Ok(()) => return Ok(Some(pts)),
                // Una imagen que no se puede leer se salta: el video sigue con la próxima clave.
                Err(e) => crate::plataforma::registrar(&format!("video: imagen {}: {e}", self.siguiente - 1)),
            }
        }
        Ok(None)
    }

    fn saltar(&mut self, momento: i64) -> Result<(), String> {
        self.siguiente = self.pista.clave_para(momento);
        Ok(())
    }
}
