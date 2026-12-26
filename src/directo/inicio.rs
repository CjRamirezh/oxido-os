//! Óxido OS como «init»: el primer y único programa que el kernel pone a correr.
//!
//! Cuando el kernel arranca con Óxido OS como `/init` (desde la partición de
//! recuperación de la tablet) no hay nada más: ni Android, ni un intérprete de
//! órdenes. Este archivo hace lo mínimo que un sistema necesita antes de dibujar:
//! montar `/dev`, `/proc` y `/sys`, montar el disco de datos y, al terminar,
//! reiniciar o apagar la máquina (un `init` no puede simplemente «salir»).

use crate::plataforma::registrar;
use std::ffi::CString;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Dónde queda el disco de datos de Óxido OS una vez montado.
pub const DATOS: &str = "/datos";

/// ¿Somos el primer programa del sistema (PID 1)?
pub fn somos_init() -> bool {
    std::process::id() == 1
}

fn montar(origen: &str, destino: &str, tipo: &str, banderas: libc::c_ulong, opciones: &str) -> std::io::Result<()> {
    let _ = std::fs::create_dir_all(destino);
    let (o, d, t, op) = (CString::new(origen)?, CString::new(destino)?, CString::new(tipo)?, CString::new(opciones)?);
    let r = unsafe { libc::mount(o.as_ptr(), d.as_ptr(), t.as_ptr(), banderas, op.as_ptr() as *const libc::c_void) };
    if r != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Busca una partición por su nombre («cache», «misc»…) preguntándole al kernel.
pub fn particion(nombre: &str) -> Option<PathBuf> {
    particion_en(Path::new("/sys/class/block"), nombre).map(|n| Path::new("/dev").join(n))
}

/// Lo mismo, leyendo de una carpeta dada (para las pruebas). Devuelve el nombre del dispositivo.
pub fn particion_en(sys: &Path, nombre: &str) -> Option<String> {
    let buscado = format!("PARTNAME={nombre}");
    let mut hallados: Vec<String> = std::fs::read_dir(sys)
        .ok()?
        .flatten()
        .filter(|e| std::fs::read_to_string(e.path().join("uevent")).is_ok_and(|t| t.lines().any(|l| l == buscado)))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    hallados.sort();
    hallados.into_iter().next()
}

/// Ensayo bajo Android: se encierra en `carpeta` (vacía) con una vista propia de los montajes,
/// para quedar como queda un init recién arrancado por el kernel. Lo que monte después no se
/// ve desde fuera y desaparece cuando el programa termina.
pub fn encerrarse(carpeta: &Path) -> std::io::Result<()> {
    let ruta = CString::new(carpeta.to_string_lossy().as_bytes())?;
    let raiz = CString::new("/")?;
    let nada = CString::new("none")?;
    unsafe {
        if libc::unshare(libc::CLONE_NEWNS) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        // Privado: ningún montaje hecho aquí se propaga al resto del sistema.
        if libc::mount(nada.as_ptr(), raiz.as_ptr(), std::ptr::null(), libc::MS_REC | libc::MS_PRIVATE, std::ptr::null()) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if libc::chroot(ruta.as_ptr()) != 0 || libc::chdir(raiz.as_ptr()) != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Monta lo básico del sistema (`/dev`, `/proc`, `/sys`, `/tmp`) y manda lo que se registre
/// al registro del kernel. Es lo primero que hace un init: sin esto no se puede ni preguntar
/// qué equipo es este.
pub fn montar_lo_basico() {
    const NOSUID: libc::c_ulong = libc::MS_NOSUID;
    let pasos: [(&str, &str, &str, libc::c_ulong, &str); 4] = [
        ("devtmpfs", "/dev", "devtmpfs", NOSUID, "mode=0755"),
        ("proc", "/proc", "proc", NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, ""),
        ("sysfs", "/sys", "sysfs", NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, ""),
        ("tmpfs", "/tmp", "tmpfs", NOSUID | libc::MS_NODEV, "mode=0755,size=64m"),
    ];
    let mut errores = Vec::new();
    for (origen, destino, tipo, banderas, opciones) in pasos {
        if let Err(e) = montar(origen, destino, tipo, banderas, opciones) {
            // EBUSY = ya estaba montado (el kernel monta /dev solo en algunos casos).
            if e.raw_os_error() != Some(libc::EBUSY) {
                errores.push(format!("no se pudo montar {destino}: {e}"));
            }
        }
    }
    // Desde aquí lo que se «imprime» va al registro del kernel (se lee con dmesg).
    redirigir_salida();
    for e in errores {
        registrar(&e);
    }
}

/// Monta el disco de datos y deja el sistema listo. Devuelve la carpeta donde guardar.
///
/// El disco es la partición con ese nombre: la que diga el perfil del equipo (en la SM-T510,
/// `cache`, que Android casi no usa). Si no se puede montar, se sigue con memoria: el sistema
/// funciona pero no recuerda nada.
pub fn montar_datos(nombre_de_particion: &str) -> PathBuf {
    const NOSUID: libc::c_ulong = libc::MS_NOSUID;
    // El disco de datos puede tardar un momento en aparecer: el kernel detecta el almacenamiento en paralelo.
    let mut datos = None;
    for intento in 0..50 {
        if let Some(dev) = particion(nombre_de_particion) {
            let dev = dev.to_string_lossy().into_owned();
            match montar(&dev, DATOS, "ext4", libc::MS_NOATIME | NOSUID | libc::MS_NODEV, "") {
                Ok(()) => {
                    registrar(&format!("disco de datos: {dev} montado en {DATOS}"));
                    datos = Some(PathBuf::from(DATOS).join("oxido"));
                }
                Err(e) => registrar(&format!("no se pudo montar el disco de datos {dev}: {e}")),
            }
            break;
        }
        if intento == 49 {
            registrar(&format!("no apareció la partición de datos ({nombre_de_particion})"));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let datos = datos.unwrap_or_else(|| {
        registrar("sin disco de datos: el sistema no recordará los cambios");
        PathBuf::from("/tmp/oxido")
    });
    cargar_modulos(Path::new("/modulos"));
    let _ = std::fs::create_dir_all(&datos);
    if datos.starts_with(DATOS) {
        // Lo que pase en este arranque queda escrito en el disco (el registro del kernel se pierde al reiniciar).
        if let Err(e) = crate::plataforma::copiar_registro_en(&datos) {
            registrar(&format!("no se pudo copiar el registro al disco de datos: {e}"));
        }
    }
    quitar_orden_de_recuperacion();
    datos
}

/// Carga los módulos del kernel (controladores) que vengan en una carpeta del disco de inicio,
/// en orden alfabético. La tablet no los necesita (su kernel trae todo dentro); el emulador
/// del PC sí: su pantalla y su puntero son módulos.
pub fn cargar_modulos(carpeta: &Path) {
    let Ok(dir) = std::fs::read_dir(carpeta) else { return };
    let mut archivos: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().contains(".ko")).collect();
    archivos.sort();
    let sin_opciones = CString::new("").unwrap();
    for ruta in archivos {
        let Ok(f) = std::fs::File::open(&ruta) else { continue };
        // Bandera 4 = el archivo viene comprimido (zstd, xz o gzip): el kernel lo descomprime.
        let comprimido = !ruta.to_string_lossy().ends_with(".ko");
        let banderas: libc::c_int = if comprimido { 4 } else { 0 };
        let r = unsafe { libc::syscall(libc::SYS_finit_module, std::os::fd::AsRawFd::as_raw_fd(&f), sin_opciones.as_ptr(), banderas) };
        if r == 0 {
            registrar(&format!("módulo cargado: {}", ruta.display()));
        } else {
            registrar(&format!("no se pudo cargar el módulo {}: {}", ruta.display(), std::io::Error::last_os_error()));
        }
    }
}

/// Opciones que llegan por la línea de órdenes del kernel: `oxido.densidad=1`, `oxido.giro=90`,
/// `oxido.segundos=30`, `oxido.abrir=notas`, `oxido.pantalla=kms`, `oxido.barras=1`…
/// Devuelve pares (nombre, valor).
pub fn opciones_del_kernel() -> Vec<(String, String)> {
    opciones_en(&std::fs::read_to_string("/proc/cmdline").unwrap_or_default())
}

/// Lo mismo a partir de un texto (para las pruebas).
pub fn opciones_en(linea: &str) -> Vec<(String, String)> {
    linea
        .split_whitespace()
        .filter_map(|p| p.strip_prefix("oxido."))
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Manda la salida normal y la de errores al registro del kernel (`/dev/kmsg`).
fn redirigir_salida() {
    if let Ok(c) = CString::new("/dev/kmsg") {
        let fd = unsafe { libc::open(c.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC) };
        if fd >= 0 {
            unsafe {
                libc::dup2(fd, 1);
                libc::dup2(fd, 2);
                if fd > 2 {
                    libc::close(fd);
                }
            }
            crate::plataforma::AL_KERNEL.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Si la tablet llegó aquí por la orden «arrancar en recuperación», hay que borrarla;
/// si no, el cargador de arranque volvería a entrar aquí en cada encendido en vez de ir a Android.
/// (Es lo mismo que hace cualquier recuperación: limpiar el mensaje de la partición `misc`.)
pub fn quitar_orden_de_recuperacion() {
    let Some(dev) = particion("misc") else { return };
    match quitar_orden_en(&dev) {
        Ok(true) => registrar("orden de arrancar en recuperación borrada: el próximo encendido va a Android"),
        Ok(false) => {}
        Err(e) => registrar(&format!("no se pudo revisar la orden de arranque en {}: {e}", dev.display())),
    }
}

/// Borra la orden `boot-recovery` del archivo o partición dado. `Ok(true)` si había una.
pub fn quitar_orden_en(ruta: &Path) -> std::io::Result<bool> {
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(ruta)?;
    let mut orden = [0u8; 32];
    f.read_exact(&mut orden)?;
    if !orden.starts_with(b"boot-recovery") {
        return Ok(false);
    }
    // El mensaje son 32 bytes de orden, 32 de estado y 768 de instrucciones para la recuperación.
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&[0u8; 832])?;
    f.sync_all()?;
    Ok(true)
}

/// Cómo termina el sistema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Final {
    /// Reiniciar: el cargador de arranque abre Android (LineageOS).
    Reiniciar,
    Apagar,
}

/// Guarda todo en disco y reinicia o apaga la máquina. No vuelve.
pub fn terminar(como: Final) -> ! {
    registrar(match como {
        Final::Reiniciar => "reiniciando…",
        Final::Apagar => "apagando…",
    });
    // Solo el init de verdad reinicia la máquina: en una prueba (bajo Android) basta con salir.
    if !somos_init() {
        std::process::exit(0);
    }
    crate::plataforma::cerrar_copia_del_registro();
    unsafe {
        libc::sync();
        if let Ok(d) = CString::new(DATOS) {
            if libc::umount2(d.as_ptr(), 0) != 0 {
                // Quedó algún archivo abierto: al menos dejar el disco en solo lectura, que
                // también lo cierra limpio (sin esto, el próximo montaje tiene que repararlo).
                libc::mount(std::ptr::null(), d.as_ptr(), std::ptr::null(), libc::MS_REMOUNT | libc::MS_RDONLY, std::ptr::null());
            }
        }
        libc::sync();
        // La llamada «reboot» del kernel, con sus dos números mágicos de seguridad.
        const MAGIA1: libc::c_long = 0xfee1dead_u32 as i32 as libc::c_long;
        const MAGIA2: libc::c_long = 672274793;
        let orden: libc::c_long = match como {
            Final::Reiniciar => 0x0123_4567,
            Final::Apagar => 0x4321_FEDC,
        };
        libc::syscall(libc::SYS_reboot, MAGIA1, MAGIA2, orden, 0 as libc::c_long);
    }
    // Un init no puede terminar (el kernel entraría en pánico): si el reinicio no ocurrió, esperar.
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
