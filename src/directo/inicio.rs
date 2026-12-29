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
            // EBUSY = ya estaba montado: el kernel monta /dev solo si se le configura así
            // (CONFIG_DEVTMPFS_MOUNT), y lo deja sin restricciones. Se le ponen las mismas
            // que habría tenido montado aquí.
            if e.raw_os_error() != Some(libc::EBUSY) {
                errores.push(format!("no se pudo montar {destino}: {e}"));
            } else if let Err(e) = montar(origen, destino, tipo, banderas | libc::MS_REMOUNT, "") {
                errores.push(format!("{destino} ya estaba montado y no se le pudieron poner sus restricciones: {e}"));
            }
        }
    }
    // Lo que el kernel guardó del arranque anterior (el final de su registro, si el equipo
    // reserva memoria para eso): es lo único que queda cuando el kernel se cae. Si este kernel
    // no lo ofrece, no pasa nada.
    let _ = montar("pstore", "/sys/fs/pstore", "pstore", NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, "");
    // Desde aquí lo que se «imprime» va al registro del kernel (se lee con dmesg).
    redirigir_salida();
    for e in errores {
        registrar(&e);
    }
}

/// Monta el disco de datos y deja el sistema listo. Devuelve la carpeta donde guardar.
///
/// El disco es la partición que diga el perfil del equipo (en la SM-T510, `userdata`, la
/// grande) o, si esa no se puede montar, la de reserva (`cache`). Si ninguna, se sigue con
/// memoria: el sistema funciona pero no recuerda nada.
pub fn montar_datos(particiones: &[&str]) -> PathBuf {
    const NOSUID: libc::c_ulong = libc::MS_NOSUID;
    let mut datos = None;
    'buscar: for (i, nombre) in particiones.iter().enumerate() {
        // El disco puede tardar un momento en aparecer: el kernel detecta el almacenamiento en
        // paralelo. (Para cuando se prueba la de reserva, ya apareció todo lo que iba a aparecer.)
        let intentos = if i == 0 { 50 } else { 1 };
        for intento in 0..intentos {
            if let Some(dev) = particion(nombre) {
                let dev = dev.to_string_lossy().into_owned();
                match montar(&dev, DATOS, "ext4", libc::MS_NOATIME | NOSUID | libc::MS_NODEV, "") {
                    Ok(()) => {
                        registrar(&format!("disco de datos: {dev} ({nombre}) montado en {DATOS}"));
                        datos = Some(PathBuf::from(DATOS).join("oxido"));
                        break 'buscar;
                    }
                    Err(e) => registrar(&format!("no se pudo montar el disco de datos {dev} ({nombre}): {e}")),
                }
                break;
            }
            if intento + 1 == intentos {
                registrar(&format!("no apareció la partición de datos ({nombre})"));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if i + 1 < particiones.len() {
            registrar(&format!("se prueba con la partición de reserva ({})", particiones[i + 1]));
        }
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

/// ¿Corre Óxido OS desde un disco y no desde un disco de inicio en memoria? Es decir: ¿es el
/// sistema instalado del equipo, el que el kernel monta como raíz y arranca en cada encendido?
pub fn raiz_en_disco() -> bool {
    raiz_en_disco_segun(&std::fs::read_to_string("/proc/mounts").unwrap_or_default())
}

/// Lo mismo a partir del texto de `/proc/mounts` (para las pruebas).
pub fn raiz_en_disco_segun(montajes: &str) -> bool {
    montajes
        .lines()
        .filter_map(|l| {
            let mut campos = l.split_whitespace().skip(1);
            let (donde, tipo) = (campos.next()?, campos.next()?);
            (donde == "/").then_some(tipo)
        })
        .any(|tipo| !matches!(tipo, "rootfs" | "ramfs" | "tmpfs"))
}

// ---------- La red de seguridad del arranque ----------
//
// Cuando Óxido OS es el sistema del equipo no hay un Android al que volver: si fallara apenas
// parte, cada reinicio caería en lo mismo y, sin Android, tampoco hay cómo entrar desde el PC.
// Por eso se cuenta en el disco de datos cada arranque que no llegó a funcionar; al tercero
// seguido, en vez de intentarlo otra vez, se reinicia en la recuperación del equipo.

/// Cuántos arranques seguidos pueden quedar sin terminar antes de pedir rescate.
pub const INTENTOS_DE_ARRANQUE: u32 = 3;
const ARCHIVO_DE_INTENTOS: &str = "arranques-sin-terminar";
/// Si este archivo existe (con una cantidad de segundos), el próximo arranque corre ese tiempo y
/// vuelve a la recuperación. Sirve para probar una instalación desde el PC: una sola vez.
const ARCHIVO_DE_PRUEBA: &str = "prueba-de-arranque";

/// Qué toca hacer en este arranque, según lo anotado en el disco de datos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arranque {
    Normal,
    /// Correr estos segundos y volver a la recuperación (se pidió desde fuera, para probar).
    Prueba(f64),
    /// Demasiados arranques seguidos no llegaron a funcionar: hay que salir de aquí.
    Rescate,
}

fn escribir_y_asegurar(ruta: &Path, texto: &str) {
    if let Ok(mut f) = std::fs::File::create(ruta) {
        let _ = f.write_all(texto.as_bytes());
        let _ = f.sync_all();
    }
    // Que también quede escrito el nombre del archivo en su carpeta.
    if let Some(carpeta) = ruta.parent().and_then(|c| std::fs::File::open(c).ok()) {
        let _ = carpeta.sync_all();
    }
}

/// Anota que empieza un arranque y dice qué hacer. Se llama una vez, con el disco de datos montado.
pub fn revisar_arranque(datos: &Path) -> Arranque {
    // La prueba pedida vale una sola vez: se borra antes de hacer nada más.
    let prueba = datos.join(ARCHIVO_DE_PRUEBA);
    let pedida = std::fs::read_to_string(&prueba).ok().and_then(|t| t.trim().parse::<f64>().ok()).filter(|s| (5.0..=3600.0).contains(s));
    if prueba.exists() {
        let _ = std::fs::remove_file(&prueba);
        if let Ok(carpeta) = std::fs::File::open(datos) {
            let _ = carpeta.sync_all();
        }
    }
    let contador = datos.join(ARCHIVO_DE_INTENTOS);
    let sin_terminar: u32 = std::fs::read_to_string(&contador).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    if sin_terminar >= INTENTOS_DE_ARRANQUE {
        // Se empieza de cero: después del rescate, el próximo encendido vuelve a intentarlo.
        escribir_y_asegurar(&contador, "0\n");
        return Arranque::Rescate;
    }
    escribir_y_asegurar(&contador, &format!("{}\n", sin_terminar + 1));
    match pedida {
        Some(segundos) => Arranque::Prueba(segundos),
        None => Arranque::Normal,
    }
}

/// El sistema ya está funcionando (o terminó como debía): este arranque no cuenta como fallido.
pub fn arranque_sano(datos: &Path) {
    escribir_y_asegurar(&datos.join(ARCHIVO_DE_INTENTOS), "0\n");
}

/// Dónde quedó el disco de datos en este arranque (para dar el arranque por sano al terminar).
static DATOS_DE_ESTE_ARRANQUE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Recuerda la carpeta de datos de este arranque (la usa `terminar`).
pub fn recordar_datos(datos: &Path) {
    let _ = DATOS_DE_ESTE_ARRANQUE.set(datos.to_path_buf());
}

/// Reemplaza el programa del sistema (`/init`) por uno nuevo, cuando Óxido OS es el sistema
/// instalado del equipo. La raíz está montada de solo lectura: se abre para escribir solo lo
/// que dura el cambio. El programa que está corriendo queda como `/init.anterior`.
pub fn reemplazar_programa(programa: &[u8], etiqueta: &str) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let raiz = CString::new("/")?;
    let remontar = |banderas: libc::c_ulong| -> std::io::Result<()> {
        if unsafe { libc::mount(std::ptr::null(), raiz.as_ptr(), std::ptr::null(), libc::MS_REMOUNT | banderas, std::ptr::null()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    };
    remontar(0)?;
    let cambio = (|| -> std::io::Result<()> {
        let mut nuevo = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o755).open("/init.nuevo")?;
        nuevo.write_all(programa)?;
        nuevo.sync_all()?;
        drop(nuevo);
        let _ = std::fs::remove_file("/init.anterior");
        std::fs::hard_link("/init", "/init.anterior")?;
        // El cambio de nombre es de una vez: o queda el viejo o queda el nuevo, nunca a medias.
        std::fs::rename("/init.nuevo", "/init")?;
        // Qué versión quedó (lo lee `scripts/sistema.sh estado` desde la recuperación).
        if !etiqueta.is_empty() {
            std::fs::write("/oxido-version", format!("{etiqueta}\n"))?;
        }
        std::fs::File::open("/")?.sync_all()
    })();
    unsafe { libc::sync() };
    // Pase lo que pase, la raíz vuelve a quedar de solo lectura.
    let cierre = remontar(libc::MS_RDONLY);
    cambio.and(cierre)
}

/// Cómo termina el sistema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Final {
    /// Reiniciar con el arranque normal: Android, si el equipo lo conserva; Óxido OS de nuevo,
    /// si es el sistema del equipo.
    Reiniciar,
    Apagar,
    /// Reiniciar en la recuperación del equipo (TWRP en la SM-T510): ahí hay adb para darle
    /// mantenimiento desde el PC.
    Recuperacion,
}

/// El sistema no pudo seguir (no abrió la pantalla, falló por dentro): reinicia, pero sin dar
/// este arranque por bueno. Así, si pasa tres veces seguidas, el siguiente pide rescate.
pub fn rendirse() -> ! {
    registrar("el sistema no pudo seguir: reiniciando…");
    apagar_la_maquina(Final::Reiniciar)
}

/// Guarda todo en disco y reinicia o apaga la máquina. No vuelve.
pub fn terminar(como: Final) -> ! {
    registrar(match como {
        Final::Reiniciar => "reiniciando…",
        Final::Apagar => "apagando…",
        Final::Recuperacion => "reiniciando en la recuperación…",
    });
    // Solo el init de verdad reinicia la máquina: en una prueba (bajo Android) basta con salir.
    if !somos_init() {
        std::process::exit(0);
    }
    // Llegar hasta aquí es haber terminado como se debe: no es un arranque fallido.
    if let Some(datos) = DATOS_DE_ESTE_ARRANQUE.get() {
        arranque_sano(datos);
    }
    apagar_la_maquina(como)
}

/// Cierra el disco de datos y le pide al kernel reiniciar o apagar. No vuelve.
fn apagar_la_maquina(como: Final) -> ! {
    // Solo el init de verdad reinicia la máquina: en una prueba (bajo Android) basta con salir.
    if !somos_init() {
        std::process::exit(1);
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
        if como == Final::Recuperacion {
            // Reiniciar «con recado»: el kernel le deja dicho al cargador de arranque que abra
            // la recuperación. Es lo mismo que hace Android con «adb reboot recovery».
            const CON_RECADO: libc::c_long = 0xA1B2_C3D4_u32 as i32 as libc::c_long;
            libc::syscall(libc::SYS_reboot, MAGIA1, MAGIA2, CON_RECADO, c"recovery".as_ptr());
            // Si el kernel no lo aceptó, sigue abajo con un reinicio corriente.
        }
        let orden: libc::c_long = match como {
            Final::Reiniciar | Final::Recuperacion => 0x0123_4567,
            Final::Apagar => 0x4321_FEDC,
        };
        libc::syscall(libc::SYS_reboot, MAGIA1, MAGIA2, orden, 0 as libc::c_long);
    }
    // Un init no puede terminar (el kernel entraría en pánico): si el reinicio no ocurrió, esperar.
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
