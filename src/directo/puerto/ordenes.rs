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
    ("sonido", &["sound"]),
    ("movimiento", &["motion"]),
    ("video", &[]),
    ("procesadores", &["cpus"]),
    ("reproducir", &["play"]),
    ("pantalla", &["display"]),
    ("wifi", &[]),
    ("bluetooth", &[]),
    ("reiniciar", &["reboot", "restart"]),
    ("apagar", &["poweroff", "shutdown"]),
    ("actualizar", &["update"]),
    ("ayuda", &["help"]),
];

/// Lo que se le puede pedir al Bluetooth, en español y en inglés.
const BLUETOOTH: &[(&str, &str)] =
    &[("estado", "status"), ("encender", "on"), ("apagar", "off"), ("buscar", "search"), ("conectar", "connect"), ("desconectar", "disconnect"), ("olvidar", "forget"), ("tono", "tone"), ("probar", "test")];

/// Deja una orden lista para atenderla: sin las comillas que agrega `adb` y con su nombre en
/// español, venga en el idioma que venga. Devuelve también en qué idioma se pidió.
pub fn interpretar(orden: &str) -> (String, Idioma) {
    let limpia = sin_comillas(orden);
    let pedido = verbo(&limpia);
    // Estas se llaman igual en los dos idiomas: lo que dice el idioma es la palabra que sigue.
    if pedido == "bluetooth" || pedido == "wifi" {
        let que = verbo(resto(&limpia));
        if let Some((propia, _)) = BLUETOOTH.iter().find(|(_, ingles)| *ingles == que) {
            return (format!("{pedido} {propia} {}", resto(resto(&limpia))).trim_end().to_string(), Idioma::En);
        }
    }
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
  kernel previous [n]     what the kernel kept from the previous boot (the end of its log: why it died)
  memory                  the device's memory, as the kernel reports it
  processes               how many programs are running and how much memory each one takes
  show <file>             a file from /proc or /sys, exactly as the kernel gives it
  bench [n]               how long it takes to draw n full frames, off screen (60)
  bench copy [n]          how long it takes to bring a full frame to the screen, for each rotation
  bench video [n]         how long it takes to paint a video frame full screen
  cpus [push <part>|release]   the processors' frequency; (experimental) raise their floor to
                          that part of their maximum (0 to 1), or give it back
  video <file> [n]        (experimental) decodes a whole video from the data folder without showing
                          it (an MP4, or a raw H.264 file) and logs how many frames came out and how
                          fast; with a raw H.264 file and n, it saves frame number n as video.png
  screenshot              the screen, as a PNG:  adb exec-out screenshot > shot.png

Drive (x and y are pixels of the screenshot)
  tap x y                 a tap
  swipe x1 y1 x2 y2 [ms]  drag a finger (300 ms)
  text <anything>         type it into the field that has the cursor
  enter                   the Enter key
  key power|volup|voldown a physical button
  open <app>              open an app (notes, terminal, settings…)
  play <file>             open a video from the data folder in the Videos app (Videos/trip.mp4)
  play [pause|resume|seek <seconds>|fullscreen|close]   drive the open video (no word: how it goes)
  display [exit]          the second screen (the tablet as one more monitor of a computer, with
                          scripts/segunda_pantalla.py): how the stream is going, or end it
  home · back             the buttons of the bottom bar
  lock · unlock · sleep · wake · rotate

Files (inside Óxido OS's data folder)
  files [folder]          what is there
  read <file>             its contents:  adb exec-out read registro.txt > registro.txt
  write <file>            saves it:  adb shell -T write Documentos/a.txt < a.txt
  delete <file>
  checksum <file>         size and CRC-32, to check a copy

Sound (without Android the system talks to the kernel's sound card itself)
  sound                   the sound card, the outputs, the firmware handed to the chips, and
                          how the last test tone went
  sound controls [text]   the mixer controls and their values (those whose name has the text)
  sound set <name> = <value>   set a mixer control
  sound route [speaker|headphones]   set from scratch the controls the device profile lists for
                          that output (no word: the one in use)
  sound tone [seconds] [output]   play a test tone (2 s) wherever the route points
  sound listen [seconds] [input]   record from the microphone (3 s) into oido.wav, in the data
                          folder: to check the speaker sounds without being there to hear it

Motion (the sensor that tells which way the device is held; with it the screen turns by itself)
  motion [seconds]        the sensor, its latest reading and which edge of the screen it takes
                          to be up; with seconds (up to 4), it turns the sensor on for that
                          long and lists every reading that arrives

Wi-Fi (without Android the system turns the chip on, joins networks and gets an address itself)
  wifi status             whether it is on, the networks in range and the connection
  wifi on|off|search
  wifi connect <network>  join a saved or an open network
  wifi connect <network> = <password>   join a WPA2 network for the first time
  wifi disconnect · wifi forget <network>
  wifi test [address]     a ping: whether the network's gateway (or that address) answers, and how fast

Bluetooth
  bluetooth status        whether it is on, and the devices paired or found
  bluetooth on|off|search
  bluetooth connect|disconnect|forget <address>   (connecting to a new one pairs with it)
  bluetooth tone [seconds]   play a test tone (2 s) through the connected headphones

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
  kernel anterior [n]     lo que el kernel guardó del arranque anterior (el final de su registro: por qué se cayó)
  memoria                 la memoria del equipo, según el kernel
  procesos                cuántos programas corren y cuánta memoria ocupa cada uno
  ver <archivo>           un archivo de /proc o de /sys, tal cual lo entrega el kernel
  medir [n]               cuánto tarda en dibujar n fotogramas completos, sin pantalla (60)
  medir copia [n]         cuánto tarda en llevar un fotograma completo a la pantalla, con cada giro
  medir video [n]         cuánto tarda en pintar una imagen de video a pantalla completa
  procesadores [empujar <parte>|soltar]   a qué frecuencia van los procesadores; (de prueba)
                          subirles el piso a esa parte de su máximo (0 a 1), o devolvérselo
  video <archivo> [n]     (de prueba) decodifica entero, sin mostrarlo, un video de la carpeta de
                          datos (un MP4, o un H.264 crudo) y anota en el registro cuántas imágenes
                          salieron y a qué ritmo; con un H.264 crudo y n, guarda la imagen n como video.png
  captura                 la pantalla, como PNG:  adb exec-out captura > foto.png

Manejar (x e y son píxeles de la captura)
  tocar x y               un toque
  deslizar x1 y1 x2 y2 [ms]   arrastrar el dedo (300 ms)
  texto <lo que sea>      escribirlo en el campo que tenga el cursor
  intro                   la tecla Intro
  tecla encendido|subir|bajar   un botón físico
  abrir <app>             abrir una app (notas, terminal, ajustes…)
  reproducir <archivo>    abrir un video de la carpeta de datos en la app Videos (Videos/paseo.mp4)
  reproducir [pausa|sigue|saltar <segundos>|completa|cerrar]   manejar el video abierto
                          (sin palabra: cómo va)
  pantalla [salir]        la segunda pantalla (la tablet como otro monitor de un computador, con
                          scripts/segunda_pantalla.py): cómo va la transmisión, o terminarla
  inicio · atras          los botones de la barra de abajo
  bloquear · desbloquear · dormir · despertar · girar

Archivos (dentro de la carpeta de datos de Óxido OS)
  archivos [carpeta]      lo que hay
  leer <archivo>          su contenido:  adb exec-out leer registro.txt > registro.txt
  escribir <archivo>      lo guarda:  adb shell -T escribir Documentos/a.txt < a.txt
  borrar <archivo>
  suma <archivo>          tamaño y suma CRC-32, para comprobar una copia

Sonido (sin Android, el sistema le habla él mismo a la tarjeta de sonido del kernel)
  sonido                  la tarjeta, las salidas, el firmware entregado a los chips y cómo
                          salió el último tono de prueba
  sonido controles [texto]   los controles del mezclador y sus valores (los que tengan el texto)
  sonido fijar <nombre> = <valor>   fija un control del mezclador
  sonido ruta [parlante|audifonos]   fija de cero los controles que el perfil del equipo anota
                          para esa salida (sin palabra: la que está en uso)
  sonido tono [segundos] [salida]   toca un tono de prueba (2 s) por donde esté puesto el camino
  sonido oir [segundos] [entrada]   graba con el micrófono (3 s) en oido.wav, en la carpeta de
                          datos: para comprobar que el parlante suena sin estar ahí para oírlo

Movimiento (el sensor que dice cómo está puesto el equipo; con él la pantalla gira sola)
  movimiento [segundos]   el sensor, su última lectura y qué borde de la pantalla da por
                          puesto arriba; con segundos (hasta 4), lo enciende ese rato y
                          lista cada lectura que llega

Wi-Fi (sin Android, el sistema enciende el chip, entra a las redes y pide dirección él mismo)
  wifi                    si está encendido, las redes al alcance y la conexión
  wifi encender|apagar|buscar
  wifi conectar <red>     entrar a una red guardada o a una abierta
  wifi conectar <red> = <clave>   entrar por primera vez a una red WPA2
  wifi desconectar · wifi olvidar <red>
  wifi probar [dirección] un «ping»: si contesta la salida de la red (o esa dirección) y en cuánto

Bluetooth
  bluetooth               si está encendido, y los aparatos emparejados o hallados
  bluetooth encender|apagar|buscar
  bluetooth conectar|desconectar|olvidar <dirección>   (conectar con uno nuevo lo empareja)
  bluetooth tono [segundos]   toca un tono de prueba (2 s) por el audífono conectado

El equipo
  compartir [cerrado|preguntar|siempre]   a quién se le muestran los archivos (Documentos,
                              Música, Videos y Fotos) por USB, en el administrador de archivos de un computador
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
        "estado" | "captura" | "tocar" | "deslizar" | "texto" | "intro" | "tecla" | "abrir" | "inicio" | "atras" | "bloquear" | "desbloquear" | "dormir" | "despertar" | "girar" | "compartir" | "bluetooth" | "wifi" | "reproducir" | "pantalla"
    )
}

/// Lo que se puede pedir con el equipo bloqueado con PIN: lo mismo que puede hacer quien lo
/// tiene en la mano (ver la pantalla de bloqueo, tocarla, dormirlo, reiniciarlo) y saber quién
/// es. Todo lo demás —leer o escribir archivos, el registro, abrir apps, cambiar el programa—
/// espera a que lo desbloqueen en su pantalla. Es una lista de lo permitido, no de lo
/// prohibido: una orden nueva parte cerrada.
pub fn permitida_con_pin(orden: &str) -> bool {
    matches!(
        verbo(orden),
        "" | "ayuda" | "estado" | "captura" | "tocar" | "deslizar" | "texto" | "intro" | "tecla" | "bloquear" | "dormir" | "despertar" | "girar" | "getprop" | "reiniciar" | "apagar"
    )
}

pub fn bloqueada_con_pin(idioma: Idioma) -> Respuesta {
    Respuesta::mal(idioma.t(
        "el equipo está bloqueado con PIN: hay que desbloquearlo en su pantalla\n",
        "the device is locked with a PIN: it has to be unlocked on its screen\n",
    ))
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

/// Cómo salió el último tono de prueba (lo toca un hilo aparte: tarda más de lo que conviene
/// tener esperando al computador).
static ULTIMO_TONO: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Un La de 880 Hz, a un tercio del volumen, con entrada y salida suaves: los cuadros de `desde` a
/// `hasta` de un tono que dura `segundos`.
fn trozo_de_tono(desde: usize, hasta: usize, frecuencia: f64, segundos: f64) -> Vec<i16> {
    (desde..hasta)
        .flat_map(|i| {
            let t = i as f64 / frecuencia;
            let borde = (t * 50.0).min(1.0).min((segundos - t) * 50.0).max(0.0);
            let m = ((t * 880.0 * std::f64::consts::TAU).sin() * 0.33 * borde * 32767.0) as i16;
            [m, m]
        })
        .collect()
}

/// El Bluetooth por el puerto: cómo está, y pedirle lo mismo que se le puede pedir en Ajustes.
pub fn bluetooth(os: &mut crate::OsApp, argumento: &str, idioma: Idioma) -> Respuesta {
    use crate::bluetooth::{hci, tubo, Direccion, Encendido, Enlace, Pedido};
    if !os.bluetooth.disponible {
        return Respuesta::mal(idioma.t("Óxido OS no maneja el Bluetooth de este equipo\n", "Óxido OS does not handle this device's Bluetooth\n"));
    }
    let hecho = |es: &str, en: &str| Respuesta::bien(format!("{}\n", idioma.t(es, en)));
    let v = &os.bluetooth.vista;
    let que = verbo(argumento);
    match que {
        "" | "estado" => {
            let mut t = match &v.encendido {
                Encendido::Apagado => idioma.t("apagado", "off").to_string(),
                Encendido::Encendiendo => idioma.t("encendiendo", "starting").to_string(),
                Encendido::Listo if v.buscando => idioma.t("encendido, buscando", "on, searching").to_string(),
                Encendido::Listo => idioma.t("encendido", "on").to_string(),
                Encendido::Falla(e) => format!("{}: {e}", idioma.t("no partió", "failed")),
            };
            if let Some(v) = v.volumen {
                t += &format!(" · {} {:.0} %", idioma.t("volumen del aparato", "device volume"), v as f32 / 1.27);
            }
            t.push('\n');
            for a in &v.aparatos {
                let enlace = match a.enlace {
                    Enlace::Suelto => "",
                    Enlace::Conectando => idioma.t(" · conectando", " · connecting"),
                    Enlace::Conectado => idioma.t(" · conectado", " · connected"),
                    Enlace::Sonido => idioma.t(" · conectado, con sonido", " · connected, with sound"),
                };
                let guardado = if a.guardado { idioma.t(" · emparejado", " · paired") } else { "" };
                let aviso = a.aviso.as_ref().map(|e| format!(" · {e}")).unwrap_or_default();
                t += &format!("  {}  {} «{}»{guardado}{enlace}{aviso}\n", a.direccion, hci::tipo(a.clase), a.nombre);
            }
            Respuesta::bien(t)
        }
        "encender" | "apagar" => {
            os.settings.bluetooth = que == "encender";
            if os.settings.bluetooth {
                os.bluetooth.pedir(Pedido::Encender);
            }
            hecho("hecho", "done")
        }
        _ if v.encendido != Encendido::Listo => Respuesta::mal(idioma.t("está apagado: primero «bluetooth encender»\n", "it is off: «bluetooth on» first\n")),
        "buscar" => {
            os.bluetooth.pedir(Pedido::Buscar);
            hecho("buscando unos diez segundos. Lo que aparezca: adb shell bluetooth", "searching for about ten seconds. What shows up: adb shell bluetooth status")
        }
        "conectar" | "desconectar" | "olvidar" => match resto(argumento).parse::<Direccion>() {
            Ok(d) if v.aparatos.iter().any(|a| a.direccion == d) => {
                os.bluetooth.pedir(match que {
                    "conectar" => Pedido::Conectar(d),
                    "desconectar" => Pedido::Desconectar(d),
                    _ => Pedido::Olvidar(d),
                });
                hecho("pedido. Cómo va: adb shell bluetooth", "requested. How it goes: adb shell bluetooth status")
            }
            Ok(_) => Respuesta::mal(idioma.t("ese aparato no está en la lista: primero «bluetooth buscar»\n", "that device is not on the list: «bluetooth search» first\n")),
            Err(e) => Respuesta::mal(format!("{e}\n")),
        },
        "tono" => {
            let Some(f) = tubo().frecuencia() else {
                return Respuesta::mal(idioma.t("no hay un audífono conectado\n", "no headphones are connected\n"));
            };
            if os.music.playing {
                return Respuesta::mal(idioma.t("hay música sonando: primero en pausa\n", "music is playing: pause it first\n"));
            }
            let segundos = resto(argumento).parse::<f64>().unwrap_or(2.0).clamp(0.2, 30.0);
            let lanzado = std::thread::Builder::new().name("tono-bluetooth".into()).spawn(move || {
                let partida = std::time::Instant::now();
                let total = (f as f64 * segundos) as usize;
                let r = (0..total).step_by(4096).try_for_each(|i| tubo().escribir(&trozo_de_tono(i, (i + 4096).min(total), f as f64, segundos)));
                tubo().vaciar();
                crate::plataforma::registrar(&match r {
                    Ok(()) => format!("bluetooth: tono de prueba de {segundos} s entregado en {:.2} s", partida.elapsed().as_secs_f64()),
                    Err(e) => format!("bluetooth: el tono de prueba falló a los {:.2} s: {e}", partida.elapsed().as_secs_f64()),
                });
            });
            match lanzado {
                Ok(_) => hecho("tono de 880 Hz. Cómo salió: adb shell registro", "880 Hz tone. How it went: adb shell log"),
                Err(e) => Respuesta::mal(format!("{e}\n")),
            }
        }
        _ => Respuesta::mal(idioma.t(
            "uso: bluetooth [encender | apagar | buscar | conectar <dirección> | desconectar <dirección> | olvidar <dirección> | tono [segundos]]\n",
            "usage: bluetooth status | on | off | search | connect <address> | disconnect <address> | forget <address> | tone [seconds]\n",
        )),
    }
}

fn nombre_de_destino(destino: crate::sonido::Destino, idioma: Idioma) -> &'static str {
    match destino {
        crate::sonido::Destino::Parlante => idioma.t("los parlantes", "the speakers"),
        crate::sonido::Destino::Audifonos => idioma.t("los audífonos", "the headphones"),
        crate::sonido::Destino::Bluetooth => idioma.t("el audífono Bluetooth", "the Bluetooth headphones"),
    }
}

/// Las órdenes de sonido: mirar y fijar el mezclador y tocar un tono. Sirven para dar con el
/// camino al parlante en un equipo nuevo, y para saber por qué uno no suena.
fn sonido(argumento: &str, datos: &Path, idioma: Idioma) -> Respuesta {
    use crate::sonido::alsa::{Mezclador, Tipo};
    use crate::sonido::Destino;
    let config = crate::perfil::actual().sonido.clone();
    let tarjeta = config.as_ref().map(|c| c.tarjeta).unwrap_or(0);
    let (que, resto) = match argumento.split_once(char::is_whitespace) {
        Some((q, r)) => (q, r.trim()),
        None => (argumento, ""),
    };
    let abrir = || Mezclador::abrir(tarjeta).map_err(|e| Respuesta::mal(format!("{}: {e}\n", idioma.t("no se pudo abrir el mezclador", "could not open the mixer"))));
    match que {
        "" | "estado" | "status" => {
            let leer = |ruta: &str| std::fs::read_to_string(ruta).unwrap_or_default();
            let sangria = |t: &str| t.lines().map(|l| format!("  {}\n", l.trim_end())).collect::<String>();
            let mut t = String::new();
            let tarjetas = leer("/proc/asound/cards");
            t += idioma.t("tarjetas de sonido:\n", "sound cards:\n");
            t += &if tarjetas.trim().is_empty() { idioma.t("  (el kernel no ofrece ninguna)\n", "  (the kernel offers none)\n").to_string() } else { sangria(&tarjetas) };
            t += idioma.t("salidas:\n", "outputs:\n");
            t += &sangria(&leer("/proc/asound/pcm").lines().filter(|l| l.contains("playback")).collect::<Vec<_>>().join("\n"));
            match &config {
                Some(c) => {
                    t += &match idioma {
                        Idioma::Es => format!("perfil del equipo: tarjeta {}, salida {} · {} ajustes iniciales, {} del parlante y {} de los audífonos\n", c.tarjeta, c.salida, c.inicial.len(), c.parlante.len(), c.audifonos.len()),
                        Idioma::En => format!("device profile: card {}, output {} · {} initial settings, {} for the speaker and {} for headphones\n", c.tarjeta, c.salida, c.inicial.len(), c.parlante.len(), c.audifonos.len()),
                    };
                    t += &format!("{}: {}\n", idioma.t("el sonido sale por", "sound goes to"), nombre_de_destino(crate::sonido::destino(), idioma));
                    // Los controles que el perfil nombra y este kernel no tiene.
                    if let Ok(m) = Mezclador::abrir(c.tarjeta) {
                        let faltan: Vec<&str> = c.inicial.iter().chain(c.parlante.iter()).chain(c.audifonos.iter()).map(|(n, _)| n.as_str()).filter(|n| !m.controles().iter().any(|k| k.nombre == *n)).collect();
                        t += &format!("{}: {}\n", idioma.t("controles del mezclador", "mixer controls"), m.controles().len());
                        if !faltan.is_empty() {
                            t += &format!("{}: {}\n", idioma.t("el perfil nombra controles que el mezclador no tiene", "the profile names controls the mixer does not have"), faltan.join(" · "));
                        }
                    }
                }
                None => t += idioma.t("perfil del equipo: no dice cómo sacar sonido\n", "device profile: it does not say how to get sound out\n"),
            }
            let firmware = crate::directo::firmware::anotado();
            t += idioma.t("firmware:\n", "firmware:\n");
            t += &if firmware.is_empty() { idioma.t("  (no se ha entregado ninguno)\n", "  (none handed over)\n").to_string() } else { sangria(&firmware.join("\n")) };
            let tono = ULTIMO_TONO.lock().map(|u| u.clone()).unwrap_or_default();
            if !tono.is_empty() {
                t += &format!("{}: {tono}\n", idioma.t("último tono", "last tone"));
            }
            Respuesta::bien(t)
        }
        "controles" | "controls" => {
            let m = match abrir() {
                Ok(m) => m,
                Err(r) => return r,
            };
            let mut t = String::new();
            for c in m.controles().iter().filter(|c| resto.is_empty() || c.nombre.to_lowercase().contains(&resto.to_lowercase())) {
                let valor = m.leer_control(c).unwrap_or_else(|e| format!("({e})"));
                let rango = match c.tipo {
                    Tipo::Numero => format!("  [{}..{}]", c.minimo, c.maximo),
                    Tipo::Opcion => format!("  [{}]", m.opciones(c).join(" | ")),
                    _ => String::new(),
                };
                t += &format!("{} = {valor}{rango}\n", c.nombre);
            }
            if t.is_empty() {
                return Respuesta::mal(idioma.t("ningún control tiene ese texto en el nombre\n", "no control has that text in its name\n"));
            }
            Respuesta::bien(t)
        }
        "fijar" | "set" => {
            let Some((nombre, valor)) = resto.split_once('=').map(|(n, v)| (n.trim(), v.trim())).filter(|(n, v)| !n.is_empty() && !v.is_empty()) else {
                return Respuesta::mal(idioma.t("uso: sonido fijar <nombre del control> = <valor>\n", "usage: sound set <control name> = <value>\n"));
            };
            let m = match abrir() {
                Ok(m) => m,
                Err(r) => return r,
            };
            match m.fijar(nombre, valor) {
                Ok(()) => Respuesta::bien(format!("{nombre} = {}\n", m.leer(nombre).unwrap_or_default())),
                Err(e) => Respuesta::mal(format!("{e}\n")),
            }
        }
        "ruta" | "route" => {
            let Some(c) = &config else { return Respuesta::mal(idioma.t("el perfil del equipo no dice cómo sacar sonido\n", "the device profile does not say how to get sound out\n")) };
            match resto {
                "" => {}
                "parlante" | "speaker" => crate::sonido::elegir_destino(Destino::Parlante),
                "audifonos" | "audífonos" | "headphones" if !c.audifonos.is_empty() => crate::sonido::elegir_destino(Destino::Audifonos),
                "audifonos" | "audífonos" | "headphones" => return Respuesta::mal(idioma.t("el perfil del equipo no dice cómo llevar el sonido a los audífonos\n", "the device profile does not say how to get sound to the headphones\n")),
                _ => return Respuesta::mal(idioma.t("uso: sonido ruta [parlante|audifonos]\n", "usage: sound route [speaker|headphones]\n")),
            }
            let cual = nombre_de_destino(crate::sonido::destino(), idioma);
            match crate::sonido::preparar(c, true) {
                Ok(fallas) if fallas.is_empty() => Respuesta::bien(format!("{cual}: {}\n", idioma.t("camino puesto, todos los controles quedaron fijados", "route set, every control was set"))),
                Ok(fallas) => Respuesta::bien(format!("{cual}: {}:\n{}", idioma.t("camino puesto, menos esto", "route set, except for this"), fallas.iter().map(|f| format!("  {f}\n")).collect::<String>())),
                Err(e) => Respuesta::mal(format!("{e}\n")),
            }
        }
        "tono" | "tone" => {
            let mut numeros = resto.split_whitespace().filter_map(|p| p.parse::<f64>().ok());
            let segundos = numeros.next().unwrap_or(2.0).clamp(0.2, 30.0);
            let salida = numeros.next().map(|n| n as u32).or(config.as_ref().map(|c| c.salida)).unwrap_or(0);
            // El camino se arma solo si nadie lo ha armado en este arranque: así se puede
            // probar un camino puesto a mano con `sonido fijar` sin que el tono lo deshaga.
            if let Some(c) = config.as_ref().filter(|_| !crate::sonido::camino_armado()) {
                let _ = crate::sonido::preparar(c, false);
            }
            if let Ok(mut u) = ULTIMO_TONO.lock() {
                *u = idioma.t("sonando…", "playing…").to_string();
            }
            let lanzado = std::thread::Builder::new().name("tono".into()).spawn(move || {
                let partida = std::time::Instant::now();
                let resultado = crate::sonido::alsa::Salida::abrir(tarjeta, salida, 48000, 2).and_then(|mut pcm| {
                    let total = (48000.0 * segundos) as usize;
                    let mut escritos = 0;
                    while escritos < total {
                        let trozo = trozo_de_tono(escritos, (escritos + 4800).min(total), 48000.0, segundos);
                        pcm.escribir(&trozo)?;
                        escritos += trozo.len() / 2;
                    }
                    pcm.vaciar();
                    Ok(escritos)
                });
                let texto = match resultado {
                    Ok(cuadros) => format!("{cuadros} cuadros por la salida {salida} en {:.2} s (lo pedido: {segundos:.2} s)", partida.elapsed().as_secs_f64()),
                    Err(e) => format!("falló por la salida {salida} a los {:.2} s: {e}", partida.elapsed().as_secs_f64()),
                };
                crate::plataforma::registrar(&format!("sonido: tono de prueba: {texto}"));
                if let Ok(mut u) = ULTIMO_TONO.lock() {
                    *u = texto;
                }
            });
            match lanzado {
                Ok(_) => Respuesta::bien(match idioma {
                    Idioma::Es => format!("tono de 880 Hz por la salida {salida} durante {segundos} s. Cómo salió: adb shell sonido\n"),
                    Idioma::En => format!("880 Hz tone through output {salida} for {segundos} s. How it went: adb shell sound\n"),
                }),
                Err(e) => Respuesta::mal(format!("{e}\n")),
            }
        }
        // Grabar con el micrófono a un archivo WAV de la carpeta de datos. Sirve para comprobar,
        // sin oídos, que el parlante suena: se graba mientras se toca el tono.
        "oir" | "listen" => {
            let mut numeros = resto.split_whitespace().filter_map(|p| p.parse::<f64>().ok());
            let segundos = numeros.next().unwrap_or(3.0).clamp(0.5, 30.0);
            let Some(entrada) = numeros.next().map(|n| n as u32).or(config.as_ref().and_then(|c| c.entrada)) else {
                return Respuesta::mal(idioma.t("el perfil del equipo no dice por qué entrada se graba\n", "the device profile does not say which input records\n"));
            };
            // Los controles de partida se fijan antes: si los fijara el primer sonido que se toque, con
            // el micrófono ya abierto, le cortaría el camino a mitad de la grabación.
            if let Some(c) = &config {
                let _ = crate::sonido::preparar(c, false);
            }
            let fallas = match (&config, Mezclador::abrir(tarjeta)) {
                (Some(c), Ok(m)) => crate::sonido::aplicar(&m, &c.microfono),
                _ => Vec::new(),
            };
            let destino = datos.join("oido.wav");
            let lanzado = std::thread::Builder::new().name("oido".into()).spawn(move || {
                let resultado = crate::sonido::alsa::Entrada::abrir(tarjeta, entrada, 48000, 2).and_then(|mut mic| {
                    let mut muestras = vec![0i16; (48000.0 * segundos) as usize * 2];
                    for trozo in muestras.chunks_mut(4800 * 2) {
                        mic.leer(trozo)?;
                    }
                    let mut wav = Vec::with_capacity(44 + muestras.len() * 2);
                    let datos = (muestras.len() * 2) as u32;
                    wav.extend_from_slice(b"RIFF");
                    wav.extend_from_slice(&(36 + datos).to_le_bytes());
                    wav.extend_from_slice(b"WAVEfmt ");
                    for v in [16u32, 0x0002_0001, 48000, 48000 * 4, 0x0010_0004] {
                        wav.extend_from_slice(&v.to_le_bytes());
                    }
                    wav.extend_from_slice(b"data");
                    wav.extend_from_slice(&datos.to_le_bytes());
                    muestras.iter().for_each(|m| wav.extend_from_slice(&m.to_le_bytes()));
                    std::fs::write(&destino, wav)?;
                    Ok(muestras.iter().map(|m| m.unsigned_abs() as u32).max().unwrap_or(0))
                });
                crate::plataforma::registrar(&match resultado {
                    Ok(pico) => format!("sonido: grabación de {segundos} s por la entrada {entrada} en oido.wav (pico {pico} de 32767)"),
                    Err(e) => format!("sonido: no se pudo grabar por la entrada {entrada}: {e}"),
                });
            });
            match lanzado {
                Ok(_) => Respuesta::bien(format!(
                    "{}{}\n",
                    match idioma {
                        Idioma::Es => format!("grabando {segundos} s por la entrada {entrada} en oido.wav (queda en la carpeta de datos; cómo salió: adb shell registro)"),
                        Idioma::En => format!("recording {segundos} s from input {entrada} into oido.wav (in the data folder; how it went: adb shell log)"),
                    },
                    fallas.iter().map(|f| format!("\n  {f}")).collect::<String>()
                )),
                Err(e) => Respuesta::mal(format!("{e}\n")),
            }
        }
        _ => Respuesta::mal(idioma.t("uso: sonido [controles [texto] | fijar <nombre> = <valor> | ruta [parlante|audifonos] | tono [segundos] [salida] | oir [segundos] [entrada]]\n", "usage: sound [controls [text] | set <name> = <value> | route [speaker|headphones] | tone [seconds] [output] | listen [seconds] [input]]\n")),
    }
}

/// El Wi-Fi que maneja Óxido OS: lo mismo que se puede hacer en Ajustes › Conexiones.
pub fn wifi(os: &mut crate::OsApp, argumento: &str, idioma: Idioma) -> Respuesta {
    use crate::wifi::{Encendido, Enlace, Pedido, Seguridad};
    if !os.wifi.disponible {
        return Respuesta::mal(idioma.t("Óxido OS no maneja el Wi-Fi de este equipo\n", "Óxido OS does not handle this device's Wi-Fi\n"));
    }
    let hecho = |es: &str, en: &str| Respuesta::bien(format!("{}\n", idioma.t(es, en)));
    let v = &os.wifi.vista;
    let que = verbo(argumento);
    match que {
        "" | "estado" => {
            let mut t = match &v.encendido {
                _ if os.settings.airplane => idioma.t("apagado (modo avión)", "off (airplane mode)").to_string(),
                Encendido::Apagado => idioma.t("apagado", "off").to_string(),
                Encendido::Encendiendo => idioma.t("encendiendo", "starting").to_string(),
                Encendido::Listo if v.buscando => idioma.t("encendido, buscando", "on, searching").to_string(),
                Encendido::Listo => idioma.t("encendido", "on").to_string(),
                Encendido::Falla(e) => format!("{}: {e}", idioma.t("no partió", "failed")),
            };
            t.push('\n');
            if let Some(c) = &v.conexion {
                let o_nada = |d: Option<String>| d.unwrap_or_else(|| idioma.t("ninguna", "none").to_string());
                t += &match idioma {
                    Idioma::Es => format!("conectado a «{}» · dirección {} (máscara {}) · salida por {} · nombres por {}\n", c.nombre, c.ip, c.mascara, o_nada(c.puerta.map(|p| p.to_string())), o_nada((!c.dns.is_empty()).then(|| c.dns.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(", ")))),
                    Idioma::En => format!("connected to «{}» · address {} (mask {}) · gateway {} · name servers {}\n", c.nombre, c.ip, c.mascara, o_nada(c.puerta.map(|p| p.to_string())), o_nada((!c.dns.is_empty()).then(|| c.dns.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(", ")))),
                };
                t += &format!("{}: {}\n", idioma.t("hora por la red", "network time"), crate::wifi::hora::en_palabras(&v.hora, &v.hora_falla, true));
                let mut detalle = c.banda().to_string();
                if let Some(s) = c.senal {
                    detalle += &format!(" · {s} dBm");
                }
                if let Some(mb) = c.velocidad {
                    detalle += &format!(" · {mb:.0} Mb/s");
                }
                t += &format!("{detalle}\n");
            }
            for r in &v.redes {
                let enlace = match r.enlace {
                    Enlace::Suelta => String::new(),
                    Enlace::Conectando(etapa) => format!(" · {}", match idioma {
                        Idioma::Es => etapa.texto().to_lowercase(),
                        Idioma::En => format!("connecting ({etapa:?})"),
                    }),
                    Enlace::Conectada => idioma.t(" · conectada", " · connected").to_string(),
                };
                let guardada = if r.guardada { idioma.t(" · guardada", " · saved") } else { "" };
                let aviso = r.aviso.as_ref().map(|e| format!(" · {e}")).unwrap_or_default();
                t += &format!("  {} «{}» · {}{guardada}{enlace}{aviso}\n", "▂▄▆█".chars().take(r.barras.max(1) as usize).collect::<String>(), r.nombre, idioma.t(r.seguridad.nombre(), r.seguridad.nombre_en()));
            }
            Respuesta::bien(t)
        }
        "encender" | "apagar" => {
            os.settings.wifi_directo = que == "encender";
            if os.settings.wifi_directo {
                os.wifi.pedir(Pedido::Encender);
            }
            hecho("hecho", "done")
        }
        _ if v.encendido != Encendido::Listo => Respuesta::mal(idioma.t("está apagado: primero «wifi encender»\n", "it is off: «wifi on» first\n")),
        "buscar" => {
            os.wifi.pedir(Pedido::Buscar);
            hecho("buscando unos segundos. Lo que aparezca: adb shell wifi", "searching for a few seconds. What shows up: adb shell wifi status")
        }
        "desconectar" => {
            os.wifi.pedir(Pedido::Desconectar);
            hecho("pedido", "requested")
        }
        "probar" => {
            // Un «ping»: por defecto a la salida de la red (no sale de la casa); o a la dirección que se diga.
            let Some(c) = &v.conexion else { return Respuesta::mal(idioma.t("no hay conexión\n", "there is no connection\n")) };
            let destino = match resto(argumento) {
                "" => match c.puerta {
                    Some(p) => p,
                    None => return Respuesta::mal(idioma.t("la red no dio una salida: wifi probar <dirección>\n", "the network gave no gateway: wifi test <address>\n")),
                },
                texto => match texto.parse::<std::net::Ipv4Addr>() {
                    Ok(d) => d,
                    Err(_) => return Respuesta::mal(idioma.t("eso no es una dirección (como 192.168.1.1)\n", "that is not an address (like 192.168.1.1)\n")),
                },
            };
            let Some(interfaz) = os.wifi.interfaz.clone() else { return Respuesta::mal("sin interfaz\n") };
            match crate::wifi::eco::probar(&interfaz, destino, std::time::Duration::from_millis(2500)) {
                Ok(t) => Respuesta::bien(format!("{destino}: {} {:.1} ms\n", idioma.t("contestó en", "answered in"), t.as_secs_f64() * 1000.0)),
                Err(e) => Respuesta::mal(format!("{destino}: {}: {e}\n", idioma.t("no contestó", "no answer"))),
            }
        }
        "conectar" | "olvidar" => {
            // «red = clave»: la clave es lo que sigue al último « = ».
            let (nombre, clave) = match resto(argumento).rsplit_once(" = ").filter(|_| que == "conectar") {
                Some((n, c)) => (n.trim(), Some(c.trim().to_string())),
                None => (resto(argumento), None),
            };
            let Some(red) = v.redes.iter().find(|r| r.nombre == nombre) else {
                return Respuesta::mal(idioma.t("esa red no está en la lista: primero «wifi buscar»\n", "that network is not on the list: «wifi search» first\n"));
            };
            if que == "olvidar" {
                os.wifi.pedir(Pedido::Olvidar(red.nombre.clone()));
                return hecho("olvidada", "forgotten");
            }
            if !red.se_puede() {
                return Respuesta::mal(idioma.t("Óxido OS no sabe entrar a una red con esa seguridad\n", "Óxido OS cannot join a network with that security\n"));
            }
            if red.seguridad == Seguridad::Wpa2 && clave.is_none() && !red.guardada {
                return Respuesta::mal(idioma.t("falta la clave: wifi conectar <red> = <clave>\n", "the password is missing: wifi connect <network> = <password>\n"));
            }
            if clave.as_ref().is_some_and(|c| !crate::wifi::wpa::clave_valida(c)) {
                return Respuesta::mal(idioma.t("la clave tiene entre 8 y 63 letras, números o signos\n", "the password is 8 to 63 letters, digits or symbols\n"));
            }
            os.wifi.pedir(Pedido::Conectar { nombre: red.nombre.clone(), clave });
            hecho("pedido. Cómo va: adb shell wifi", "requested. How it goes: adb shell wifi status")
        }
        _ => Respuesta::mal(idioma.t(
            "uso: wifi [encender | apagar | buscar | conectar <red> [= <clave>] | desconectar | olvidar <red> | probar [dirección]]\n",
            "usage: wifi status | on | off | search | connect <network> [= <password>] | disconnect | forget <network> | test [address]\n",
        )),
    }
}

/// El sensor de movimiento: qué es, qué está leyendo y qué entiende de eso. Con segundos, lo
/// deja encendido ese rato (aunque el giro automático esté desactivado) y lista las lecturas
/// crudas: sirve para averiguar, en un equipo nuevo, cuánto marca por cada g y cómo van sus ejes.
fn movimiento(argumento: &str, idioma: Idioma) -> Respuesta {
    use crate::directo::acelerometro;
    let Some(perfil) = crate::perfil::actual().movimiento.as_ref() else {
        return Respuesta::mal(idioma.t(
            "el perfil de este equipo no anota un sensor de movimiento (sección «movimiento»)\n",
            "this device's profile lists no motion sensor (section «movimiento»)\n",
        ));
    };
    let segundos = argumento.replace(',', ".").parse::<f64>().ok().filter(|s| *s > 0.0);
    let desde = acelerometro::estado().map(|e| e.lecturas).unwrap_or(0);
    let estado = match segundos {
        Some(s) => acelerometro::observar(s),
        None => acelerometro::estado(),
    };
    let Some(e) = estado else {
        return Respuesta::mal(idioma.t("el sensor de movimiento no está en marcha (solo se abre cuando Óxido OS maneja la pantalla)\n", "the motion sensor is not running (it is only opened when Óxido OS drives the screen)\n"));
    };
    let mut t = String::new();
    if let Some(falla) = &e.falla {
        t += &format!("{}: {falla}\n", idioma.t("falla", "failure"));
    }
    if e.nombre.is_empty() {
        t += &format!("{}: {}\n", idioma.t("sensor: todavía no aparece el que anota el perfil", "sensor: the one the profile lists has not shown up yet"), perfil.entrada);
        return Respuesta::bien(t);
    }
    t += &match idioma {
        Idioma::Es => format!(
            "sensor: {} en {} · {} · {} lecturas\n",
            e.nombre,
            e.ruta,
            match (e.con_interruptor, e.encendido) {
                (false, _) => "el kernel lo entrega siempre encendido",
                (true, true) => "encendido",
                (true, false) => "apagado (se enciende con el giro automático y la pantalla despierta)",
            },
            e.lecturas
        ),
        Idioma::En => format!(
            "sensor: {} at {} · {} · {} readings\n",
            e.nombre,
            e.ruta,
            match (e.con_interruptor, e.encendido) {
                (false, _) => "the kernel keeps it always on",
                (true, true) => "on",
                (true, false) => "off (it turns on with auto-rotate and the screen awake)",
            },
            e.lecturas
        ),
    };
    t += &format!("{}: {} · {}: {}\n", idioma.t("perfil: por cada g marca", "profile: per g it reads"), perfil.por_g, idioma.t("ejes del panel (derecha, arriba, afuera)", "panel axes (right, up, out)"), perfil.ejes.join(" "));
    if let Some(s) = segundos {
        let nuevas = (e.lecturas - desde.min(e.lecturas)) as usize;
        t += &match idioma {
            Idioma::Es => format!("en {s} s llegaron {nuevas} lecturas (x y z, como las entrega el sensor):\n"),
            Idioma::En => format!("in {s} s {nuevas} readings arrived (x y z, as the sensor gives them):\n"),
        };
        let saltar = e.recientes.len().saturating_sub(nuevas);
        for (cuando, l) in e.recientes.iter().skip(saltar) {
            let fuerza = ((l[0] as f64).powi(2) + (l[1] as f64).powi(2) + (l[2] as f64).powi(2)).sqrt();
            t += &format!("  {cuando:9.2} s  {:7} {:7} {:7}   {} {fuerza:.0}\n", l[0], l[1], l[2], idioma.t("en total", "in all"));
        }
    } else if let Some((_, l)) = e.recientes.back() {
        t += &format!("{}: {} {} {}\n", idioma.t("última lectura (x y z, como la entrega el sensor)", "latest reading (x y z, as the sensor gives it)"), l[0], l[1], l[2]);
    }
    match (&e.lectura, e.encendido) {
        (Some(l), true) => {
            t += &match idioma {
                Idioma::Es => format!(
                    "en el panel: derecha {:+.2} g · arriba {:+.2} g · afuera {:+.2} g · en total {:.2} g\nel cielo queda a {:.0}° (0 = borde de arriba, 90 = borde derecho) · la pantalla se levanta {:.0}° de la horizontal\n",
                    l.g[0], l.g[1], l.g[2], l.fuerza, l.angulo, l.inclinacion
                ),
                Idioma::En => format!(
                    "on the panel: right {:+.2} g · up {:+.2} g · out {:+.2} g · in all {:.2} g\nthe sky is at {:.0}° (0 = top edge, 90 = right edge) · the screen is raised {:.0}° from level\n",
                    l.g[0], l.g[1], l.g[2], l.fuerza, l.angulo, l.inclinacion
                ),
            };
            t += &match (e.lado, idioma) {
                (Some(lado), Idioma::Es) => format!("borde que queda arriba: {}\n", lado.nombre()),
                (Some(lado), Idioma::En) => format!("edge taken to be up: {}\n", lado.nombre_en()),
                (None, Idioma::Es) => "borde que queda arriba: sin decidir (acostada, en diagonal, moviéndose o recién encendido)\n".to_string(),
                (None, Idioma::En) => "edge taken to be up: undecided (lying flat, diagonal, moving or just turned on)\n".to_string(),
            };
        }
        _ => t += idioma.t("sin lecturas ahora: prueba  adb shell movimiento 2\n", "no readings right now: try  adb shell motion 2\n"),
    }
    Respuesta::bien(t)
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
    // El PIN no se lee, no se cambia ni se borra por aquí: eso se hace en Ajustes, sabiéndolo. Y
    // las claves de los aparatos Bluetooth no salen del equipo: con ellas, otro pasaría por él.
    let reservado = ruta.parent() == Some(datos) && ruta.file_name().is_some_and(|n| [crate::bloqueo::ARCHIVO, crate::bluetooth::ARCHIVO, crate::wifi::ARCHIVO].iter().any(|r| n.to_string_lossy().starts_with(r)));
    (!reservado).then_some(ruta)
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

/// Dónde deja un kernel lo que guardó del arranque anterior: la carpeta de pstore (la monta
/// `inicio`; solo existe si el equipo le reserva memoria) y, en los kernels de Samsung, un
/// archivo con el registro entero.
pub(crate) const DEL_ARRANQUE_ANTERIOR: &[&str] = &["/sys/fs/pstore", "/proc/last_kmsg"];

/// Lo que el kernel guardó del arranque anterior: el final de su registro y, si alcanzó a
/// anotarla, su caída. Cada fuente es un archivo o una carpeta de archivos; van en ese orden.
pub(crate) fn registro_del_arranque_anterior(fuentes: &[&Path]) -> Result<String, String> {
    let mut archivos = Vec::new();
    for fuente in fuentes {
        match std::fs::read_dir(fuente) {
            Ok(carpeta) => {
                let mut suyos: Vec<_> = carpeta.flatten().map(|a| a.path()).collect();
                suyos.sort();
                archivos.extend(suyos);
            }
            Err(_) => archivos.push(fuente.to_path_buf()),
        }
    }
    let mut texto = String::new();
    for archivo in archivos {
        let Ok(bytes) = std::fs::read(&archivo) else { continue };
        if bytes.is_empty() {
            continue;
        }
        let nombre = archivo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        texto += &format!("=== {nombre} ({} bytes) ===\n{}\n", bytes.len(), String::from_utf8_lossy(&bytes));
    }
    if texto.is_empty() {
        return Err("el kernel no guardó nada del arranque anterior".into());
    }
    Ok(texto)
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
        "kernel" | "dmesg" if matches!(verbo(argumento), "anterior" | "previous") => match registro_del_arranque_anterior(&DEL_ARRANQUE_ANTERIOR.iter().map(Path::new).collect::<Vec<_>>()) {
            Ok(t) => Respuesta::bien(ultimas_lineas(&t, resto(argumento).parse::<usize>().ok().filter(|n| *n > 0).unwrap_or(400))),
            Err(e) => Respuesta::mal(e),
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
        "medir" if verbo(argumento) == "copia" || verbo(argumento) == "copy" => {
            // Cuánto cuesta llevar lo dibujado a la pantalla, con cada giro (sin tocar la pantalla).
            let equipo = crate::perfil::actual();
            let con_panel = if equipo.pantalla.ancho > 0 && equipo.pantalla.alto > 0 { equipo } else { crate::perfil::de_referencia() };
            let (w, h) = (con_panel.pantalla.ancho as usize, con_panel.pantalla.alto as usize);
            let veces = resto(argumento).parse::<u32>().ok().filter(|n| (1..=200).contains(n)).unwrap_or(20);
            let mut t = match idioma {
                Idioma::Es => format!("copiar a la pantalla un fotograma entero de {w}×{h}, promedio de {veces} (fila por fila → por baldosas):\n"),
                Idioma::En => format!("copying a full {w}×{h} frame to the screen, average of {veces} (row by row → by tiles):\n"),
            };
            for (giro, simple, ahora) in crate::directo::pantalla::medir_copia(w, h, veces) {
                let grados = match giro {
                    crate::directo::pantalla::Giro::Normal => 0,
                    crate::directo::pantalla::Giro::Derecha => 90,
                    crate::directo::pantalla::Giro::Invertido => 180,
                    crate::directo::pantalla::Giro::Izquierda => 270,
                };
                t += &format!("  {} {grados:>3}°: {simple:5.1} ms → {ahora:5.1} ms\n", idioma.t("giro", "rotation"));
            }
            Respuesta::bien(t)
        }
        "medir" if verbo(argumento) == "video" => {
            // Cuánto cuesta pintar un video a pantalla completa, con la tablet acostada (sin tocar la pantalla).
            let equipo = crate::perfil::actual();
            let con_panel = if equipo.pantalla.ancho > 0 && equipo.pantalla.alto > 0 { equipo } else { crate::perfil::de_referencia() };
            let (w, h) = (con_panel.pantalla.ancho.max(con_panel.pantalla.alto) as usize, con_panel.pantalla.ancho.min(con_panel.pantalla.alto) as usize);
            let veces = resto(argumento).parse::<u32>().ok().filter(|n| (1..=200).contains(n)).unwrap_or(20);
            let ms = crate::raster::medir_video(w, h, veces, 0);
            let con_uno = crate::raster::medir_video(w, h, veces.min(5), 1);
            Respuesta::bien(match idioma {
                Idioma::Es => format!("pintar una imagen de video de 1280×720 hasta llenar la pantalla ({w}×{h}), promedio de {veces}: {ms:.1} ms (con un solo núcleo: {con_uno:.1} ms)\n(a eso se suma llevarla a la pantalla: adb shell medir copia)\n"),
                Idioma::En => format!("painting a 1280×720 video frame to fill the screen ({w}×{h}), average of {veces}: {ms:.1} ms (on a single core: {con_uno:.1} ms)\n(bringing it to the screen comes on top: adb shell bench copy)\n"),
            })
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
        "procesadores" => {
            // De prueba: con «empujar <parte>» sube el piso de frecuencia a esa parte del máximo
            // (0 a 1) mientras dure la orden «medir» que venga después; «soltar» lo devuelve.
            static EMPUJE: std::sync::Mutex<Option<crate::directo::empuje::Empuje>> = std::sync::Mutex::new(None);
            let mut empuje = EMPUJE.lock().unwrap_or_else(|e| e.into_inner());
            let empuje = empuje.get_or_insert_with(crate::directo::empuje::Empuje::nuevo);
            let mut palabras = argumento.split_whitespace();
            match palabras.next().unwrap_or("") {
                "empujar" | "push" => {
                    let parte = palabras.next().and_then(|p| p.parse::<f32>().ok()).unwrap_or(1.0);
                    empuje.poner(false, 0.0);
                    empuje.poner(true, parte);
                }
                "soltar" | "release" => empuje.poner(false, 0.0),
                _ => {}
            }
            Respuesta::bien(empuje.estado())
        }
        "sonido" => sonido(argumento, datos, idioma),
        "movimiento" => movimiento(argumento, idioma),
        "video" => {
            // De prueba: decodifica con el chip de video un archivo H.264 crudo de la carpeta de
            // datos, en un hilo aparte; el resultado queda en el registro.
            let mut palabras = argumento.split_whitespace();
            // El nombre puede traer espacios: si todo lo que sigue es un archivo que existe, es ese.
            let entero = ruta_segura(datos, argumento).filter(|r| r.is_file());
            let Some(ruta) = entero.or_else(|| palabras.next().and_then(|a| ruta_segura(datos, a))) else { return Respuesta::mal("uso: video <archivo.mp4 | archivo.h264> [imagen que se guarda como video.png]\n") };
            // Un MP4 se decodifica como lo hace el reproductor, con el decodificador del equipo.
            if crate::app_que_abre(&ruta.to_string_lossy()) == Some(crate::AppId::Video) {
                let lanzado = std::thread::Builder::new().name("video".into()).spawn(move || match crate::plataforma::protegido("medir un video", || crate::video::medir(&ruta)).and_then(|m| m) {
                    Ok(m) => crate::plataforma::registrar(&format!(
                        "video: {} de {}×{} · {} imágenes comprimidas · salieron {} en {:.2} s ({:.0} por segundo){}",
                        m.datos.codec.nombre(),
                        m.datos.ancho,
                        m.datos.alto,
                        m.comprimidas,
                        m.imagenes,
                        m.segundos,
                        if m.segundos > 0.0 { m.imagenes as f64 / m.segundos } else { 0.0 },
                        if m.en_orden { "" } else { " · sus momentos no vienen en orden" }
                    )),
                    Err(e) => crate::plataforma::registrar(&format!("video: no resultó: {e}")),
                });
                return match lanzado {
                    Ok(_) => Respuesta::bien("decodificando; cómo salió: adb shell registro\n"),
                    Err(e) => Respuesta::mal(format!("{e}\n")),
                };
            }
            let cual = palabras.next().and_then(|n| n.parse::<usize>().ok());
            let nombre = &crate::perfil::actual().sin_android.decodificador_de_video;
            let Some(dispositivo) = (!nombre.is_empty()).then(|| crate::directo::video::buscar(nombre)).flatten() else {
                return Respuesta::mal("este equipo no tiene anotado un decodificador de video, o el kernel no lo ofrece\n");
            };
            let salida = datos.join("video.png");
            let lanzado = std::thread::Builder::new().name("video".into()).spawn(move || {
                let guardar = cual.map(|c| (c, salida.as_path()));
                match crate::directo::video::decodificar(&dispositivo, &ruta, guardar) {
                    Ok(i) => crate::plataforma::registrar(&format!(
                        "video: {}×{} · {} trozos entregados · {} imágenes en {:.2} s ({:.0} por segundo)",
                        i.ancho,
                        i.alto,
                        i.entregadas,
                        i.imagenes,
                        i.segundos,
                        if i.segundos > 0.0 { i.imagenes as f64 / i.segundos } else { 0.0 }
                    )),
                    Err(e) => crate::plataforma::registrar(&format!("video: no resultó: {e}")),
                }
            });
            match lanzado {
                Ok(_) => Respuesta::bien("decodificando; cómo salió: adb shell registro\n"),
                Err(e) => Respuesta::mal(format!("{e}\n")),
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
