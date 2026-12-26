//! Las órdenes del puerto de diagnóstico: lo que un PC puede pedirle a Óxido OS con
//! `adb shell <orden>`. No es un intérprete de Unix; son estas y nada más.
//!
//! Hay dos clases. Las que necesitan la pantalla o el sistema andando (`estado`, `captura`,
//! `tocar`…) las atiende el bucle principal, entre un fotograma y otro. Las demás (`registro`,
//! `kernel`, los archivos) se atienden aquí mismo, en el hilo del puerto, y por eso responden
//! aunque el sistema esté ocupado.

use super::adb::Respuesta;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// En qué idioma se pidió una orden: en ese se contesta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Idioma {
    #[default]
    Es,
    En,
}

impl Idioma {
    /// El texto que corresponde a este idioma.
    pub fn t<'a>(self, es: &'a str, en: &'a str) -> &'a str {
        match self {
            Idioma::Es => es,
            Idioma::En => en,
        }
    }
}

/// Cada orden tiene su nombre en español y, al lado, sus nombres en inglés. Por dentro se
/// trabaja siempre con el nombre en español.
const NOMBRES: &[(&str, &[&str])] = &[
    ("estado", &["status"]),
    ("registro", &["log"]),
    ("memoria", &["memory"]),
    ("procesos", &["processes"]),
    ("ver", &["show"]),
    ("medir", &["bench"]),
    ("captura", &["screenshot", "capture"]),
    ("tocar", &["tap"]),
    ("deslizar", &["swipe"]),
    ("texto", &["text", "type"]),
    ("intro", &["enter"]),
    ("tecla", &["key"]),
    ("abrir", &["open"]),
    ("inicio", &["home"]),
    ("atras", &["back"]),
    ("bloquear", &["lock"]),
    ("desbloquear", &["unlock"]),
    ("dormir", &["sleep"]),
    ("despertar", &["wake"]),
    ("girar", &["rotate"]),
    ("compartir", &["share"]),
    ("archivos", &["files"]),
    ("leer", &["read"]),
    ("escribir", &["write"]),
    ("borrar", &["delete"]),
    ("suma", &["checksum"]),
    ("reiniciar", &["reboot", "restart"]),
    ("apagar", &["poweroff", "shutdown"]),
    ("actualizar", &["update"]),
    ("ayuda", &["help"]),
];

/// Deja una orden lista para atenderla: sin las comillas que agrega `adb` y con su nombre en
/// español, venga en el idioma que venga. Devuelve también en qué idioma se pidió.
pub fn interpretar(orden: &str) -> (String, Idioma) {
    let limpia = sin_comillas(orden);
    let pedido = verbo(&limpia);
    let Some((propio, _)) = NOMBRES.iter().find(|(_, ingles)| ingles.contains(&pedido)) else {
        return (limpia, Idioma::Es);
    };
    // Las pocas palabras que van después de la orden y también tienen idioma.
    let argumento = match (*propio, resto(&limpia)) {
        ("compartir", "closed" | "off") => "cerrado",
        ("compartir", "ask") => "preguntar",
        ("compartir", "always" | "on") => "siempre",
        ("tecla", "power") => "encendido",
        ("tecla", "volup" | "volume-up" | "up") => "subir",
        ("tecla", "voldown" | "volume-down" | "down") => "bajar",
        (_, otro) => otro,
    };
    (format!("{propio} {argumento}").trim_end().to_string(), Idioma::En)
}

pub const HELP: &str = "Óxido OS · diagnostic port. Use it with adb:  adb shell <command>

Look
  status                  what the system is doing (screen, app, battery, memory)
  log [n]                 the last n lines the system wrote down (200)
  kernel [n]              the last n lines of the kernel log (200)
  memory                  the device's memory, as the kernel reports it
  processes               how many programs are running and how much memory each one takes
  show <file>             a file from /proc or /sys, exactly as the kernel gives it
  bench [n]               how long it takes to draw n full frames, off screen (60)
  screenshot              the screen, as a PNG:  adb exec-out screenshot > shot.png

Drive (x and y are pixels of the screenshot)
  tap x y                 a tap
  swipe x1 y1 x2 y2 [ms]  drag a finger (300 ms)
  text <anything>         type it into the field that has the cursor
  enter                   the Enter key
  key power|volup|voldown a physical button
  open <app>              open an app (notes, terminal, settings…)
  home · back             the buttons of the bottom bar
  lock · unlock · sleep · wake · rotate

Files (inside Óxido OS's data folder)
  files [folder]          what is there
  read <file>             its contents:  adb exec-out read registro.txt > registro.txt
  write <file>            saves it:  adb shell -T write Documentos/a.txt < a.txt
  delete <file>
  checksum <file>         size and CRC-32, to check a copy

The device
  share [closed|ask|always]   who gets to see the files (Documents and Music) over USB, from
                          a computer's file manager (with no word: how it is now)
  reboot [recovery]       also: adb reboot  ·  adb reboot recovery
  poweroff
  update <bytes> <crc32> [version]   replaces the system program with the one sent
  help                    (every command also has a Spanish name:  adb shell ayuda)
";

pub const AYUDA: &str = "Óxido OS · puerto de diagnóstico. Se usa con adb:  adb shell <orden>

Ver
  estado                  qué está haciendo el sistema (pantalla, app, batería, memoria)
  registro [n]            las últimas n líneas que anotó el sistema (200)
  kernel [n]              las últimas n líneas del registro del kernel (200)
  memoria                 la memoria del equipo, según el kernel
  procesos                cuántos programas corren y cuánta memoria ocupa cada uno
  ver <archivo>           un archivo de /proc o de /sys, tal cual lo entrega el kernel
  medir [n]               cuánto tarda en dibujar n fotogramas completos, sin pantalla (60)
  captura                 la pantalla, como PNG:  adb exec-out captura > foto.png

Manejar (x e y son píxeles de la captura)
  tocar x y               un toque
  deslizar x1 y1 x2 y2 [ms]   arrastrar el dedo (300 ms)
  texto <lo que sea>      escribirlo en el campo que tenga el cursor
  intro                   la tecla Intro
  tecla encendido|subir|bajar   un botón físico
  abrir <app>             abrir una app (notas, terminal, ajustes…)
  inicio · atras          los botones de la barra de abajo
  bloquear · desbloquear · dormir · despertar · girar

Archivos (dentro de la carpeta de datos de Óxido OS)
  archivos [carpeta]      lo que hay
  leer <archivo>          su contenido:  adb exec-out leer registro.txt > registro.txt
  escribir <archivo>      lo guarda:  adb shell -T escribir Documentos/a.txt < a.txt
  borrar <archivo>
  suma <archivo>          tamaño y suma CRC-32, para comprobar una copia

El equipo
  compartir [cerrado|preguntar|siempre]   a quién se le muestran los archivos (Documentos y
                              Música) por USB, en el administrador de archivos de un computador
                              (sin palabra: cómo está)
  reiniciar [recuperacion]    también: adb reboot  ·  adb reboot recovery
  apagar
  actualizar <bytes> <crc32> [versión]   reemplaza el programa del sistema por el que se le manda
  ayuda                       (cada orden tiene también nombre en inglés:  adb shell help)
";

/// Deja una orden como la escribió la persona: `adb` a veces envuelve cada palabra entre
/// comillas (lo hace `adb exec-out`), como si del otro lado hubiera un intérprete de Unix.
/// Aquí se quitan: comillas simples y dobles, y la barra invertida delante de un carácter.
pub fn sin_comillas(orden: &str) -> String {
    let mut palabras: Vec<String> = Vec::new();
    let mut actual = String::new();
    let mut hay = false;
    let mut comilla: Option<char> = None;
    let mut letras = orden.chars();
    while let Some(c) = letras.next() {
        match (comilla, c) {
            (Some(q), c) if c == q => comilla = None,
            (Some('"'), '\\') | (None, '\\') => {
                if let Some(siguiente) = letras.next() {
                    actual.push(siguiente);
                    hay = true;
                }
            }
            (Some(_), c) => actual.push(c),
            (None, '\'' | '"') => {
                comilla = Some(c);
                hay = true;
            }
            (None, c) if c.is_whitespace() => {
                if hay {
                    palabras.push(std::mem::take(&mut actual));
                    hay = false;
                }
            }
            (None, c) => {
                actual.push(c);
                hay = true;
            }
        }
    }
    if hay {
        palabras.push(actual);
    }
    palabras.join(" ")
}

/// La primera palabra de una orden.
pub fn verbo(orden: &str) -> &str {
    orden.split_whitespace().next().unwrap_or("")
}

/// Lo que sigue a la primera palabra.
pub fn resto(orden: &str) -> &str {
    orden.trim_start().split_once(char::is_whitespace).map(|(_, r)| r.trim()).unwrap_or("")
}

/// ¿Lee esta orden lo que el PC le mande (un archivo)?
pub fn lee_entrada(orden: &str) -> bool {
    matches!(verbo(orden), "escribir" | "actualizar")
}

/// ¿La atiende el bucle del sistema? (Necesita la pantalla o el sistema andando.)
pub fn es_del_sistema(orden: &str) -> bool {
    matches!(
        verbo(orden),
        "estado" | "captura" | "tocar" | "deslizar" | "texto" | "intro" | "tecla" | "abrir" | "inicio" | "atras" | "bloquear" | "desbloquear" | "dormir" | "despertar" | "girar" | "compartir"
    )
}

/// La suma CRC-32 de siempre (la de zip, PNG y `zlib.crc32` de Python).
pub fn crc32(datos: &[u8]) -> u32 {
    !crc32_seguir(!0, datos)
}

/// La suma, de a trozos: se parte con `!0`, se pasa cada trozo y al final se invierte.
fn crc32_seguir(suma: u32, datos: &[u8]) -> u32 {
    static TABLA: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let tabla = TABLA.get_or_init(|| {
        let mut tabla = [0u32; 256];
        for (i, t) in tabla.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *t = c;
        }
        tabla
    });
    datos.iter().fold(suma, |c, b| tabla[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
}

/// El tamaño y la suma de un archivo, leyéndolo por trozos: un archivo de varios gigabytes no
/// cabe en la memoria del equipo.
pub fn suma_de_archivo(ruta: &Path) -> std::io::Result<(u64, u32)> {
    use std::io::Read;
    let mut archivo = std::fs::File::open(ruta)?;
    let mut trozo = vec![0u8; 1024 * 1024];
    let (mut largo, mut suma) = (0u64, !0u32);
    loop {
        match archivo.read(&mut trozo) {
            Ok(0) => return Ok((largo, !suma)),
            Ok(n) => {
                largo += n as u64;
                suma = crc32_seguir(suma, &trozo[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Lleva una ruta pedida por el PC adentro de la carpeta de datos. `None` si intenta salirse.
pub fn ruta_segura(datos: &Path, pedida: &str) -> Option<PathBuf> {
    let mut ruta = datos.to_path_buf();
    for parte in Path::new(pedida.trim().trim_start_matches('/')).components() {
        match parte {
            Component::Normal(p) => ruta.push(p),
            Component::CurDir => {}
            // Ni «..» ni rutas desde la raíz: nada fuera de la carpeta de datos.
            _ => return None,
        }
    }
    Some(ruta)
}

fn ultimas_lineas(texto: &str, n: usize) -> String {
    let lineas: Vec<&str> = texto.lines().collect();
    let desde = lineas.len().saturating_sub(n);
    let mut salida = lineas[desde..].join("\n");
    salida.push('\n');
    salida
}

fn cuantas(orden: &str) -> usize {
    resto(orden).parse().ok().filter(|n| *n > 0).unwrap_or(200)
}

/// El registro del kernel (lo que muestra `dmesg`).
#[cfg(any(target_os = "linux", target_os = "android"))]
fn registro_del_kernel() -> Result<String, String> {
    // Orden 10: cuánto mide; orden 3: leerlo entero sin borrarlo.
    let largo = unsafe { libc::klogctl(10, std::ptr::null_mut(), 0) };
    if largo <= 0 {
        return Err(format!("el kernel no entrega su registro: {}", std::io::Error::last_os_error()));
    }
    let mut datos = vec![0u8; largo as usize];
    let leido = unsafe { libc::klogctl(3, datos.as_mut_ptr() as *mut libc::c_char, largo) };
    if leido < 0 {
        return Err(format!("el kernel no entrega su registro: {}", std::io::Error::last_os_error()));
    }
    datos.truncate(leido as usize);
    Ok(String::from_utf8_lossy(&datos).into_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn registro_del_kernel() -> Result<String, String> {
    Err("aquí no hay kernel Linux".into())
}

/// Atiende una orden que no necesita al sistema. `datos` es la carpeta de datos de Óxido OS.
/// La orden llega con su nombre en español (ver `interpretar`); `idioma` dice cómo contestar.
pub fn sin_el_sistema(orden: &str, entrada: Vec<u8>, datos: &Path, idioma: Idioma) -> Respuesta {
    let argumento = resto(orden);
    let fuera = idioma.t("tiene que estar dentro de la carpeta de datos", "it has to be inside the data folder");
    match verbo(orden) {
        "" => Respuesta::bien("Óxido OS no tiene intérprete de órdenes de Unix. Prueba:  adb shell ayuda\nÓxido OS has no Unix shell. Try:  adb shell help\n"),
        "ayuda" => Respuesta::bien(idioma.t(AYUDA, HELP)),
        "registro" => match std::fs::read_to_string(datos.join("registro.txt")) {
            Ok(t) => Respuesta::bien(ultimas_lineas(&t, cuantas(orden))),
            Err(e) => Respuesta::mal(format!("{}: {e}", idioma.t("no hay registro en el disco de datos", "there is no log on the data disk"))),
        },
        "kernel" | "dmesg" => match registro_del_kernel() {
            Ok(t) => Respuesta::bien(ultimas_lineas(&t, cuantas(orden))),
            Err(e) => Respuesta::mal(e),
        },
        "memoria" => match std::fs::read_to_string("/proc/meminfo") {
            Ok(t) => Respuesta::bien(t.lines().take(8).collect::<Vec<_>>().join("\n") + "\n"),
            Err(e) => Respuesta::mal(format!("/proc/meminfo: {e}")),
        },
        "procesos" => Respuesta::bien(procesos(idioma)),
        "ver" => {
            // Solo lo que el kernel cuenta de sí mismo: nada fuera de /proc y /sys, y sin «..».
            let ruta = Path::new(argumento);
            let permitida = (argumento.starts_with("/proc/") || argumento.starts_with("/sys/")) && ruta.components().all(|c| !matches!(c, Component::ParentDir));
            if !permitida {
                return Respuesta::mal(idioma.t("ver <archivo>: tiene que ser de /proc o de /sys", "show <file>: it has to be under /proc or /sys"));
            }
            match std::fs::read(ruta) {
                Ok(mut bytes) => {
                    bytes.truncate(256 * 1024);
                    Respuesta::bien(bytes)
                }
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "medir" => {
            let n = argumento.parse::<u32>().ok().filter(|n| (1..=2000).contains(n)).unwrap_or(60);
            // Un sistema aparte, recién instalado y en memoria: no toca la pantalla ni los datos.
            let medida = crate::directo::medir_dibujo(Path::new("/tmp/oxido-medir"), None, None, None, n, true);
            let _ = std::fs::remove_dir_all("/tmp/oxido-medir");
            Respuesta::bien(format!("{}\n", medida.texto()))
        }
        "archivos" | "ls" => {
            let Some(ruta) = ruta_segura(datos, argumento) else { return Respuesta::mal(format!("{argumento}: {fuera}")) };
            match std::fs::read_dir(&ruta) {
                Ok(dir) => {
                    let mut filas: Vec<String> = dir
                        .flatten()
                        .map(|e| {
                            let nombre = e.file_name().to_string_lossy().into_owned();
                            match e.metadata() {
                                Ok(m) if m.is_dir() => format!("{nombre}/"),
                                Ok(m) => format!("{nombre}  {} bytes", m.len()),
                                Err(_) => nombre,
                            }
                        })
                        .collect();
                    filas.sort();
                    Respuesta::bien(filas.join("\n") + "\n")
                }
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "leer" | "cat" => {
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal(format!("{}: {fuera}", idioma.t("leer <archivo>", "read <file>"))) };
            match std::fs::read(&ruta) {
                Ok(bytes) => Respuesta::bien(bytes),
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "suma" => {
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal(format!("{}: {fuera}", idioma.t("suma <archivo>", "checksum <file>"))) };
            // Sumar tarda, y mientras tanto este hilo no atiende al computador: `adb` da por
            // perdida la conexión si pasan 5 segundos sin que le reciban lo que manda. Hasta
            // este tamaño alcanza de sobra; más allá, mejor decirlo que cortar la conexión.
            const TOPE: u64 = 256 * 1024 * 1024;
            match std::fs::metadata(&ruta) {
                Ok(m) if m.is_file() && m.len() > TOPE => {
                    return Respuesta::mal(match idioma {
                        Idioma::Es => format!("{argumento}: mide {} MiB, demasiado para sumarlo por el puerto (el tope son {} MiB). Tráelo y compáralo en el computador.\n", m.len() / 1048576, TOPE / 1048576),
                        Idioma::En => format!("{argumento}: it is {} MiB, too large to checksum over the port (the limit is {} MiB). Pull it and compare on the computer.\n", m.len() / 1048576, TOPE / 1048576),
                    })
                }
                _ => {}
            }
            match suma_de_archivo(&ruta) {
                Ok((largo, suma)) => Respuesta::bien(format!("{largo} bytes · crc32 {suma:08x}\n")),
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "escribir" => {
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal(format!("{}: {fuera}", idioma.t("escribir <archivo>", "write <file>"))) };
            match guardar_entero(&ruta, &entrada) {
                Ok(()) => Respuesta::bien(format!("{argumento}: {} bytes · crc32 {:08x}\n", entrada.len(), crc32(&entrada))),
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "borrar" => {
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal(format!("{}: {fuera}", idioma.t("borrar <archivo>", "delete <file>"))) };
            match std::fs::remove_file(&ruta) {
                Ok(()) => Respuesta::bien(format!("{argumento}: {}\n", idioma.t("borrado", "deleted"))),
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        // Lo que `adb` y los scripts preguntan para saber con quién hablan.
        "getprop" => {
            let equipo = crate::perfil::actual();
            let valor = match argumento {
                "ro.product.device" | "ro.product.vendor.device" => equipo.nombre_clave.clone(),
                "ro.product.model" | "ro.product.vendor.model" => equipo.modelo.clone(),
                "ro.product.name" => "oxido".to_string(),
                _ => String::new(),
            };
            Respuesta::bien(format!("{valor}\n"))
        }
        "reiniciar" => match argumento {
            "" => Respuesta { salida: idioma.t("reiniciando…\n", "rebooting…\n").into(), despues: Some("reiniciar".into()), ..Default::default() },
            "recuperacion" | "recovery" => Respuesta { salida: idioma.t("reiniciando en la recuperación…\n", "rebooting into recovery…\n").into(), despues: Some("recuperacion".into()), ..Default::default() },
            otro => Respuesta::mal(match idioma {
                Idioma::Es => format!("no sé reiniciar hacia «{otro}» (solo: reiniciar, reiniciar recuperacion)"),
                Idioma::En => format!("cannot reboot into «{otro}» (only: reboot, reboot recovery)"),
            }),
        },
        "apagar" => Respuesta { salida: idioma.t("apagando…\n", "powering off…\n").into(), despues: Some("apagar".into()), ..Default::default() },
        "actualizar" => actualizar(argumento, &entrada, idioma),
        otra => Respuesta::mal(format!("orden desconocida: {otra}. Las que hay:  adb shell ayuda\nunknown command: {otra}. The ones there are:  adb shell help")),
    }
}

/// Los programas que corren: cuántos son y los que más memoria ocupan. Lo cuenta el kernel en
/// `/proc`: los que no tienen memoria propia son hilos del propio kernel.
fn procesos(idioma: Idioma) -> String {
    let mut lista: Vec<(u64, u32, String, u32)> = Vec::new();
    let (mut del_kernel, mut hilos) = (0u32, 0u32);
    for entrada in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entrada.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let Ok(estado) = std::fs::read_to_string(entrada.path().join("status")) else { continue };
        let campo = |clave: &str| estado.lines().find_map(|l| l.strip_prefix(clave)).map(|v| v.trim().to_string());
        let nombre = campo("Name:").unwrap_or_default();
        let n_hilos = campo("Threads:").and_then(|v| v.parse().ok()).unwrap_or(1);
        hilos += n_hilos;
        match campo("VmRSS:").and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok()) {
            Some(kib) => lista.push((kib, pid, nombre, n_hilos)),
            None => del_kernel += 1,
        }
    }
    lista.sort_by(|a, b| b.0.cmp(&a.0));
    let mut salida = match idioma {
        Idioma::Es => format!("{} programas · {} hilos del kernel · {} hilos en total\n", lista.len(), del_kernel, hilos),
        Idioma::En => format!("{} programs · {} kernel threads · {} threads in total\n", lista.len(), del_kernel, hilos),
    };
    for (kib, pid, nombre, n_hilos) in lista.iter().take(15) {
        salida.push_str(&format!("{pid:>6}  {:>7.1} MiB  {n_hilos:>3} {}  {nombre}\n", *kib as f64 / 1024.0, idioma.t("hilos", "threads")));
    }
    salida
}

/// Escribe un archivo entero o no escribe nada: primero a un archivo aparte, bien guardado en
/// disco, y recién entonces toma el nombre definitivo.
fn guardar_entero(ruta: &Path, datos: &[u8]) -> std::io::Result<()> {
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    let provisorio = ruta.with_extension("nuevo-por-usb");
    let mut f = std::fs::File::create(&provisorio)?;
    f.write_all(datos)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&provisorio, ruta)?;
    if let Some(carpeta) = ruta.parent().and_then(|c| std::fs::File::open(c).ok()) {
        let _ = carpeta.sync_all();
    }
    Ok(())
}

/// Reemplaza el programa del sistema (`/init`) por el que mandó el PC. Solo cuando Óxido OS es
/// el sistema instalado del equipo. El anterior queda como `/init.anterior`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn actualizar(argumento: &str, programa: &[u8], idioma: Idioma) -> Respuesta {
    use crate::directo::inicio;
    let mut partes = argumento.split_whitespace();
    let (Some(bytes), Some(suma)) = (partes.next().and_then(|t| t.parse::<usize>().ok()), partes.next().and_then(|t| u32::from_str_radix(t.trim_start_matches("0x"), 16).ok())) else {
        return Respuesta::mal(idioma.t(
            "actualizar <bytes> <crc32>, con el programa por la entrada (scripts/usb.sh actualizar lo hace)",
            "update <bytes> <crc32>, with the program on standard input (scripts/usb.sh update does it)",
        ));
    };
    if !(inicio::somos_init() && inicio::raiz_en_disco()) {
        return Respuesta::mal(idioma.t("actualizar solo sirve cuando Óxido OS es el sistema instalado del equipo", "update only works when Óxido OS is the device's installed system"));
    }
    if programa.len() != bytes || crc32(programa) != suma {
        return Respuesta::mal(match idioma {
            Idioma::Es => format!("el programa llegó distinto ({} bytes, crc32 {:08x}): no se cambió nada", programa.len(), crc32(programa)),
            Idioma::En => format!("the program arrived different ({} bytes, crc32 {:08x}): nothing was changed", programa.len(), crc32(programa)),
        });
    }
    if programa.len() < 1 << 20 || !programa.starts_with(b"\x7fELF") {
        return Respuesta::mal(idioma.t("eso no parece un programa: no se cambió nada", "that does not look like a program: nothing was changed"));
    }
    // Lo que venga después de los dos números es el nombre de la versión.
    let etiqueta = partes.collect::<Vec<_>>().join(" ");
    match inicio::reemplazar_programa(programa, &etiqueta) {
        Ok(()) => Respuesta::bien(match idioma {
            Idioma::Es => format!("programa nuevo instalado ({} bytes). Vale desde el próximo arranque:  adb reboot\n", programa.len()),
            Idioma::En => format!("new program installed ({} bytes). It takes effect on the next boot:  adb reboot\n", programa.len()),
        }),
        Err(e) => Respuesta::mal(format!("{}: {e}", idioma.t("no se pudo instalar el programa nuevo", "could not install the new program"))),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn actualizar(_argumento: &str, _programa: &[u8], idioma: Idioma) -> Respuesta {
    Respuesta::mal(idioma.t("actualizar solo sirve en el equipo", "update only works on the device"))
}
