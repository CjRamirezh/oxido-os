//! Decodificar con el programa `ffmpeg`, cuando está instalado. Es para el simulador del PC: ahí
//! no hay chip de video que Óxido OS sepa usar, y sin esto no habría cómo probar el reproductor
//! fuera de la tablet. En la tablet no existe `ffmpeg` (Óxido OS es el único programa del equipo).
//!
//! Se le habla por dos tubos: por uno entran las imágenes comprimidas, tal como las espera
//! cualquier decodificador (con sus marcas), y por el otro salen las imágenes en NV12, una tras
//! otra, sin nada entremedio: como todas pesan lo mismo, se sabe dónde termina cada una.
//!
//! Los tubos se atienden en dos hilos, uno por cada uno. Si no, el programa se queda esperando
//! que le lean lo que escribe mientras aquí se espera que lea lo que se le escribe.

use super::mp4::Codec;
use super::{Cuadro, Decodificador, Recogida};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::OnceLock;
use std::time::Duration;

/// ¿Está el programa en este computador? (Se mira una sola vez.)
pub fn disponible() -> bool {
    static HAY: OnceLock<bool> = OnceLock::new();
    *HAY.get_or_init(|| {
        // `OXIDO_SIN_FFMPEG` lo esconde, para probar cómo se ve un equipo sin decodificador.
        std::env::var_os("OXIDO_SIN_FFMPEG").is_none() && Command::new("ffmpeg").arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    })
}

pub struct Programa {
    proceso: Child,
    /// Hacia el hilo que le escribe. `None` = ya se avisó el final.
    entrada: Option<SyncSender<Vec<u8>>>,
    /// Desde el hilo que le lee: cada mensaje es una imagen entera.
    salida: Receiver<Vec<u8>>,
    ancho: usize,
    alto: usize,
}

impl Programa {
    pub fn abrir(codec: Codec, ancho: usize, alto: usize) -> Result<Programa, String> {
        // NV12 pide medidas pares.
        let (ancho, alto) = (ancho.next_multiple_of(2), alto.next_multiple_of(2));
        let formato = match codec {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
        };
        let mut proceso = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-probesize", "32", "-analyzeduration", "0", "-f", formato, "-i", "pipe:0"])
            .args(["-f", "rawvideo", "-pix_fmt", "nv12", "-fps_mode", "passthrough", "-s", &format!("{ancho}x{alto}"), "pipe:1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("no se pudo echar a andar ffmpeg: {e}"))?;
        let (mut hacia, mut desde) = (proceso.stdin.take().expect("tubo de entrada"), proceso.stdout.take().expect("tubo de salida"));
        let (entrada, por_escribir) = sync_channel::<Vec<u8>>(8);
        let (leidas, salida) = sync_channel::<Vec<u8>>(2);
        let hilo = |nombre: &str, trabajo: Box<dyn FnOnce() + Send>| std::thread::Builder::new().name(nombre.into()).spawn(trabajo).map(|_| ()).map_err(|e| e.to_string());
        hilo(
            "video-entra",
            Box::new(move || {
                // Al cerrarse la cola (no vienen más, o se soltó el decodificador) se cierra el
                // tubo, y con eso el programa entrega lo que le queda y termina.
                for trozo in por_escribir {
                    if hacia.write_all(&trozo).is_err() {
                        break;
                    }
                }
            }),
        )?;
        let peso = ancho * alto + ancho * (alto / 2);
        hilo(
            "video-sale",
            Box::new(move || loop {
                let mut imagen = vec![0u8; peso];
                if desde.read_exact(&mut imagen).is_err() || leidas.send(imagen).is_err() {
                    break;
                }
            }),
        )?;
        Ok(Programa { proceso, entrada: Some(entrada), salida, ancho, alto })
    }
}

impl Decodificador for Programa {
    fn entregar(&mut self, datos: &[u8], _pts: i64) -> Result<bool, String> {
        let Some(entrada) = &self.entrada else { return Err("ya se avisó el final".into()) };
        match entrada.try_send(datos.to_vec()) {
            Ok(()) => Ok(true),
            Err(TrySendError::Full(_)) => Ok(false),
            Err(TrySendError::Disconnected(_)) => Err("ffmpeg dejó de recibir el video".into()),
        }
    }

    fn terminar(&mut self) -> Result<(), String> {
        self.entrada = None;
        Ok(())
    }

    fn recoger(&mut self, destino: &mut Cuadro, espera: Duration) -> Result<Recogida, String> {
        match self.salida.recv_timeout(espera) {
            Ok(imagen) => {
                destino.preparar(self.ancho, self.alto, self.ancho);
                let brillo = self.ancho * self.alto;
                destino.brillo.copy_from_slice(&imagen[..brillo]);
                destino.color.copy_from_slice(&imagen[brillo..]);
                // Este camino no conserva el momento de cada imagen: salen en orden, y basta.
                Ok(Recogida::Imagen(None))
            }
            Err(RecvTimeoutError::Timeout) => Ok(Recogida::Nada),
            // El tubo se cerró: si ya se había avisado el final, es que terminó; si no, se cayó.
            Err(RecvTimeoutError::Disconnected) if self.entrada.is_none() => Ok(Recogida::Fin),
            Err(RecvTimeoutError::Disconnected) => Err("ffmpeg terminó antes de tiempo (¿el video está dañado?)".into()),
        }
    }
}

impl Drop for Programa {
    fn drop(&mut self) {
        let _ = self.proceso.kill();
        let _ = self.proceso.wait();
    }
}
