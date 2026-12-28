//! Entregarles a los controladores del kernel el firmware que piden.
//!
//! Hay chips que no funcionan sin un programa propio (su «firmware») que el kernel les carga al
//! arrancar: en la SM-T510, el amplificador de los parlantes y el procesador de sonido. El
//! kernel no trae esos archivos adentro. Primero los busca en una carpeta del disco y, si no
//! los encuentra, se los pide a un programa del sistema y lo espera un minuto. En Android ese
//! programa es `ueventd`. Sin Android no hay nadie, el minuto pasa y el chip queda mudo hasta
//! el próximo arranque.
//!
//! Aquí Óxido OS hace de ese programa: monta (solo para leer) la partición donde el fabricante
//! dejó el firmware, le dice al kernel que busque ahí, y atiende los pedidos que queden
//! esperando. El firmware es del fabricante y no se copia ni se reparte: se usa el que el
//! equipo ya tiene.
//!
//! El pedido es simple (`Documentation/firmware_class` del kernel): por cada archivo que
//! espera aparece una carpeta en `/sys/class/firmware/<nombre>/`; se escribe `1` en `loading`,
//! el contenido en `data` y `0` en `loading`. Con `-1` se le dice que no lo hay.

use crate::plataforma::registrar;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PEDIDOS: &str = "/sys/class/firmware";
/// Dónde el kernel busca por su cuenta antes de pedirle a nadie.
const DONDE_BUSCA_EL_KERNEL: &str = "/sys/module/firmware_class/parameters/path";
/// Dónde queda montada la partición del fabricante.
pub const MONTAJE: &str = "/tmp/firmware";

/// Lo que se ha entregado (o no se pudo) en este arranque, para contarlo.
static ANOTADO: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn anotar(texto: String) {
    registrar(&format!("firmware: {texto}"));
    if let Ok(mut lista) = ANOTADO.lock() {
        if lista.len() < 64 {
            lista.push(texto);
        }
    }
}

/// Lo entregado y lo fallado en este arranque, en orden.
pub fn anotado() -> Vec<String> {
    ANOTADO.lock().map(|l| l.clone()).unwrap_or_default()
}

/// Atiende un pedido: busca el archivo en las carpetas y lo entrega. `Ok(None)` = no está.
pub fn atender_pedido(pedido: &Path, carpetas: &[PathBuf]) -> std::io::Result<Option<usize>> {
    let Some(nombre) = pedido.file_name() else { return Ok(None) };
    // Un nombre de firmware es un nombre suelto (a veces con subcarpeta); nunca sube con «..».
    if Path::new(nombre).components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Ok(None);
    }
    let Some(contenido) = carpetas.iter().find_map(|c| std::fs::read(c.join(nombre)).ok()) else { return Ok(None) };
    std::fs::write(pedido.join("loading"), "1")?;
    // El kernel recibe de a una página: `write_all` sigue hasta el final.
    let entregado = std::fs::OpenOptions::new().write(true).open(pedido.join("data")).and_then(|mut d| d.write_all(&contenido));
    // Pase lo que pase, se cierra el pedido: con `0` si llegó entero, con `-1` si no.
    std::fs::write(pedido.join("loading"), if entregado.is_ok() { "0" } else { "-1" })?;
    entregado.map(|_| Some(contenido.len()))
}

/// Los pedidos que están esperando ahora.
pub fn pedidos_pendientes(en: &Path) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(en) else { return Vec::new() };
    let mut lista: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.join("loading").exists()).collect();
    lista.sort();
    lista
}

/// Echa a andar el hilo que atiende los pedidos de firmware. `particion`: la que tiene los
/// archivos (se monta solo para leer); `carpetas`: dónde están dentro de ella.
pub fn atender(particion: String, carpetas: Vec<String>) {
    let hilo = std::thread::Builder::new().name("firmware".into()).spawn(move || {
        // La partición puede tardar un momento en aparecer. Mientras no esté, los pedidos
        // esperan (el kernel les da un minuto).
        let inicio = Instant::now();
        let mut donde: Vec<PathBuf> = Vec::new();
        let mut avisado = false;
        let mut sin_archivo: Vec<PathBuf> = Vec::new();
        loop {
            if donde.is_empty() {
                if let Some(dev) = super::inicio::particion(&particion) {
                    match montar_para_leer(&dev.to_string_lossy()) {
                        Ok(()) => {
                            donde = carpetas.iter().map(|c| Path::new(MONTAJE).join(c.trim_start_matches('/'))).collect();
                            // Para lo que el kernel pida más adelante: que lo encuentre solo.
                            if let Some(primera) = donde.first() {
                                let _ = std::fs::write(DONDE_BUSCA_EL_KERNEL, primera.to_string_lossy().as_bytes());
                            }
                            registrar(&format!("firmware: se toma de la partición «{particion}» ({})", dev.display()));
                        }
                        Err(e) if !avisado => {
                            avisado = true;
                            anotar(format!("no se pudo montar «{particion}»: {e}"));
                        }
                        Err(_) => {}
                    }
                } else if !avisado && inicio.elapsed() > Duration::from_secs(10) {
                    avisado = true;
                    anotar(format!("no apareció la partición «{particion}»"));
                }
            }
            if !donde.is_empty() {
                for pedido in pedidos_pendientes(Path::new(PEDIDOS)) {
                    if sin_archivo.contains(&pedido) {
                        continue;
                    }
                    let nombre = pedido.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    match atender_pedido(&pedido, &donde) {
                        Ok(Some(bytes)) => anotar(format!("«{nombre}» entregado ({bytes} bytes)")),
                        Ok(None) => {
                            // No lo hay: se le dice al kernel, para que no espere el minuto entero.
                            let _ = std::fs::write(pedido.join("loading"), "-1");
                            anotar(format!("«{nombre}» no está en el equipo"));
                            sin_archivo.push(pedido);
                        }
                        Err(e) => anotar(format!("«{nombre}» no se pudo entregar: {e}")),
                    }
                }
            }
            // Los pedidos del arranque llegan en los primeros segundos; después, de tarde en tarde.
            std::thread::sleep(Duration::from_millis(if inicio.elapsed() < Duration::from_secs(30) { 40 } else { 1000 }));
        }
    });
    if let Err(e) = hilo {
        registrar(&format!("firmware: no se pudo lanzar su hilo: {e}"));
    }
}

fn montar_para_leer(dispositivo: &str) -> std::io::Result<()> {
    use std::ffi::CString;
    let _ = std::fs::create_dir_all(MONTAJE);
    let (o, d, t) = (CString::new(dispositivo)?, CString::new(MONTAJE)?, CString::new("ext4")?);
    let banderas = libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC | libc::MS_NOATIME;
    if unsafe { libc::mount(o.as_ptr(), d.as_ptr(), t.as_ptr(), banderas, std::ptr::null()) } != 0 {
        let e = std::io::Error::last_os_error();
        // EBUSY = ya estaba montada.
        if e.raw_os_error() != Some(libc::EBUSY) {
            return Err(e);
        }
    }
    Ok(())
}
