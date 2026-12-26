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

pub const AYUDA: &str = "Óxido OS · puerto de diagnóstico. Se usa con adb:  adb shell <orden>

Ver
  estado                  qué está haciendo el sistema (pantalla, app, batería, memoria)
  registro [n]            las últimas n líneas que anotó el sistema (200)
  kernel [n]              las últimas n líneas del registro del kernel (200)
  memoria                 la memoria del equipo, según el kernel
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
  reiniciar [recuperacion]    también: adb reboot  ·  adb reboot recovery
  apagar
  actualizar <bytes> <crc32>  reemplaza el programa del sistema por el que se le manda
  ayuda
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
        "estado" | "captura" | "tocar" | "deslizar" | "texto" | "intro" | "tecla" | "abrir" | "inicio" | "atras" | "bloquear" | "desbloquear" | "dormir" | "despertar" | "girar"
    )
}

/// La suma CRC-32 de siempre (la de zip, PNG y `zlib.crc32` de Python).
pub fn crc32(datos: &[u8]) -> u32 {
    let mut tabla = [0u32; 256];
    for (i, t) in tabla.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    !datos.iter().fold(!0u32, |c, b| tabla[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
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
pub fn sin_el_sistema(orden: &str, entrada: Vec<u8>, datos: &Path) -> Respuesta {
    let argumento = resto(orden);
    match verbo(orden) {
        "" => Respuesta::bien("Óxido OS no tiene intérprete de órdenes de Unix. Prueba:  adb shell ayuda\n"),
        "ayuda" | "help" => Respuesta::bien(AYUDA),
        "registro" => match std::fs::read_to_string(datos.join("registro.txt")) {
            Ok(t) => Respuesta::bien(ultimas_lineas(&t, cuantas(orden))),
            Err(e) => Respuesta::mal(format!("no hay registro en el disco de datos: {e}")),
        },
        "kernel" | "dmesg" => match registro_del_kernel() {
            Ok(t) => Respuesta::bien(ultimas_lineas(&t, cuantas(orden))),
            Err(e) => Respuesta::mal(e),
        },
        "memoria" => match std::fs::read_to_string("/proc/meminfo") {
            Ok(t) => Respuesta::bien(t.lines().take(8).collect::<Vec<_>>().join("\n") + "\n"),
            Err(e) => Respuesta::mal(format!("/proc/meminfo: {e}")),
        },
        "archivos" | "ls" => {
            let Some(ruta) = ruta_segura(datos, argumento) else { return Respuesta::mal("esa ruta se sale de la carpeta de datos") };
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
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal("leer <archivo>: tiene que estar dentro de la carpeta de datos") };
            match std::fs::read(&ruta) {
                Ok(bytes) => Respuesta::bien(bytes),
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "suma" => {
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal("suma <archivo> (dentro de la carpeta de datos)") };
            match std::fs::read(&ruta) {
                Ok(bytes) => Respuesta::bien(format!("{} bytes · crc32 {:08x}\n", bytes.len(), crc32(&bytes))),
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "escribir" => {
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal("escribir <archivo> (dentro de la carpeta de datos)") };
            match guardar_entero(&ruta, &entrada) {
                Ok(()) => Respuesta::bien(format!("{argumento}: {} bytes · crc32 {:08x}\n", entrada.len(), crc32(&entrada))),
                Err(e) => Respuesta::mal(format!("{argumento}: {e}")),
            }
        }
        "borrar" => {
            let Some(ruta) = ruta_segura(datos, argumento).filter(|_| !argumento.is_empty()) else { return Respuesta::mal("borrar <archivo> (dentro de la carpeta de datos)") };
            match std::fs::remove_file(&ruta) {
                Ok(()) => Respuesta::bien(format!("{argumento}: borrado\n")),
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
            "" => Respuesta { salida: "reiniciando…\n".into(), despues: Some("reiniciar".into()), ..Default::default() },
            "recuperacion" | "recovery" => Respuesta { salida: "reiniciando en la recuperación…\n".into(), despues: Some("recuperacion".into()), ..Default::default() },
            otro => Respuesta::mal(format!("no sé reiniciar hacia «{otro}» (solo: reiniciar, reiniciar recuperacion)")),
        },
        "apagar" => Respuesta { salida: "apagando…\n".into(), despues: Some("apagar".into()), ..Default::default() },
        "actualizar" => actualizar(argumento, &entrada),
        otra => Respuesta::mal(format!("orden desconocida: {otra}. Las que hay:  adb shell ayuda")),
    }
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
fn actualizar(argumento: &str, programa: &[u8]) -> Respuesta {
    use crate::directo::inicio;
    let mut partes = argumento.split_whitespace();
    let (Some(bytes), Some(suma)) = (partes.next().and_then(|t| t.parse::<usize>().ok()), partes.next().and_then(|t| u32::from_str_radix(t.trim_start_matches("0x"), 16).ok())) else {
        return Respuesta::mal("actualizar <bytes> <crc32>, con el programa por la entrada (scripts/usb.sh actualizar lo hace)");
    };
    if !(inicio::somos_init() && inicio::raiz_en_disco()) {
        return Respuesta::mal("actualizar solo sirve cuando Óxido OS es el sistema instalado del equipo");
    }
    if programa.len() != bytes || crc32(programa) != suma {
        return Respuesta::mal(format!("el programa llegó distinto ({} bytes, crc32 {:08x}): no se cambió nada", programa.len(), crc32(programa)));
    }
    if programa.len() < 1 << 20 || !programa.starts_with(b"\x7fELF") {
        return Respuesta::mal("eso no parece un programa: no se cambió nada");
    }
    match inicio::reemplazar_programa(programa) {
        Ok(()) => Respuesta::bien(format!("programa nuevo instalado ({} bytes). Vale desde el próximo arranque:  adb reboot\n", programa.len())),
        Err(e) => Respuesta::mal(format!("no se pudo instalar el programa nuevo: {e}")),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn actualizar(_argumento: &str, _programa: &[u8]) -> Respuesta {
    Respuesta::mal("actualizar solo sirve en el equipo")
}
