//! Óxido OS sin Android: un solo programa en Rust que dibuja directo en la pantalla
//! del kernel Linux y lee el panel táctil del kernel. No hay Android, ni servidor
//! gráfico, ni controlador del chip gráfico: cada píxel lo calcula `raster`.
//!
//! Es el mismo sistema (las mismas apps) que el simulador y la app de Android; solo
//! cambia quién pone los píxeles y de dónde vienen los toques.

pub mod acelerometro;
pub mod empuje;
pub mod escalador;
pub mod inicio;
pub mod kms;
pub mod pantalla;
pub mod archivos_usb;
pub mod firmware;
pub mod puerto;
pub mod usb;
pub mod tactil;
pub mod video;

use crate::plataforma::{registrar, Actividad, Destino, Equipo, Lectura, Proceso, Puente};
use crate::raster::{Dano, Dibujante, Lienzo};
use crate::{AppId, OsApp, Phase};
use egui::{pos2, vec2, Event, PointerButton, Pos2, Rect, TouchDeviceId, TouchId, TouchPhase, ViewportId};
use pantalla::{Giro, Pantalla};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tactil::{Aviso, Fase};

/// Cómo arrancar el sistema directo.
pub struct Opciones {
    /// Carpeta con los datos del sistema (apps instaladas, documentos, música).
    pub datos: PathBuf,
    /// Carpeta de control: ahí se piden capturas (`captura`) o la salida (`salir`) desde fuera.
    pub control: Option<PathBuf>,
    pub giro: Giro,
    /// Densidad de la pantalla (píxeles por punto). `None` = la del perfil del equipo.
    pub densidad: Option<f32>,
    /// Perfil de equipo pedido a mano (`equipos/<id>.json`). `None` = reconocer el equipo.
    pub equipo: Option<String>,
    /// Salir solo después de estos segundos (red de seguridad en las pruebas).
    pub segundos: Option<f64>,
    /// Ruta de la pantalla (`/dev/fb0`, `/dev/dri/card0`); `None` = buscarla.
    pub fb: Option<String>,
    /// Camino de pantalla pedido a mano. `None` = el del perfil del equipo.
    pub pantalla: Option<crate::perfil::CaminoDePantalla>,
    /// Con DRM/KMS: formato de píxel a probar primero (para un equipo que muestre los colores cambiados).
    pub formato: Option<String>,
    /// El puerto de diagnóstico: «usb» o un puerto serie (`/dev/ttyS1`). `None` = por USB cuando
    /// Óxido OS es el primer programa del equipo, y ninguno si no.
    pub puerto: Option<String>,
    /// Dónde está el chip de Bluetooth, dicho a mano: un dispositivo, un puerto serie con un chip
    /// simulado (el emulador) o `tcp:127.0.0.1:9000`. `None` = lo que diga el perfil del equipo,
    /// y solo cuando Óxido OS es el primer programa.
    pub bluetooth: Option<String>,
    /// La interfaz de Wi-Fi, dicha a mano (`wlan0`). `None` = la que diga el perfil del equipo, y
    /// solo cuando Óxido OS es el primer programa.
    pub wifi: Option<String>,
    /// App que se abre al empezar (salta el arranque y el bloqueo).
    pub abrir: Option<AppId>,
    /// Solo mostrar barras de colores (para comprobar la pantalla) y salir.
    pub prueba_pantalla: bool,
    /// Solo decir qué pantalla y qué dispositivos de entrada hay, y salir.
    pub info: bool,
    /// Sin pantalla: dibujar en memoria y guardar un PNG (para revisar en el PC).
    pub png: Option<PathBuf>,
    /// Tamaño en píxeles para `png`. `None` = el del panel del equipo, en vertical.
    pub tamano: Option<(usize, usize)>,
    /// Con `png`: cuántos fotogramas correr para medir el rendimiento.
    pub medir: u32,
    /// Zona horaria (nombre IANA). `None` = la guardada en los datos, o la de Chile continental.
    pub zona: Option<String>,
    /// Óxido OS es el primer programa del sistema: monta lo básico y, al terminar, reinicia o apaga.
    pub inicio: bool,
    /// El giro vino por la línea de órdenes (si no, se usa el que la persona dejó).
    pub giro_elegido: bool,
    /// Ensayo de `inicio` bajo Android: encerrarse antes en esta carpeta vacía.
    pub ensayo: Option<PathBuf>,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            datos: PathBuf::from("oxido-datos"),
            control: None,
            giro: Giro::Normal,
            densidad: None,
            equipo: None,
            segundos: None,
            fb: None,
            pantalla: None,
            formato: None,
            puerto: None,
            bluetooth: None,
            wifi: None,
            abrir: None,
            prueba_pantalla: false,
            info: false,
            png: None,
            tamano: None,
            medir: 30,
            zona: None,
            inicio: false,
            giro_elegido: false,
            ensayo: None,
        }
    }
}

impl Opciones {
    /// Lee las opciones de la línea de órdenes. `Err` trae el texto de ayuda o el error.
    pub fn de_argumentos(args: &[String]) -> Result<Opciones, String> {
        let mut o = Opciones::default();
        let mut i = 1;
        let valor = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("falta el valor de {}", args[*i - 1]))
        };
        while i < args.len() {
            match args[i].as_str() {
                "--datos" => o.datos = valor(&mut i)?.into(),
                "--control" => o.control = Some(valor(&mut i)?.into()),
                "--giro" => {
                    let v = valor(&mut i)?;
                    o.giro = Giro::desde(&v).ok_or_else(|| format!("giro desconocido: {v} (usa 0, 90, 180 o 270)"))?;
                    o.giro_elegido = true;
                }
                "--inicio" => o.inicio = true,
                "--ensayo-inicio" => {
                    o.ensayo = Some(valor(&mut i)?.into());
                    o.inicio = true;
                }
                "--densidad" => o.densidad = Some(valor(&mut i)?.parse().map_err(|_| "densidad no válida".to_string())?),
                "--equipo" => {
                    let v = valor(&mut i)?;
                    if crate::perfil::por_id(&v).is_none() {
                        let hay: Vec<&str> = crate::perfil::todos().iter().map(|p| p.id.as_str()).collect();
                        return Err(format!("no hay perfil para el equipo '{v}' (hay: {})", hay.join(", ")));
                    }
                    o.equipo = Some(v);
                }
                "--segundos" => o.segundos = Some(valor(&mut i)?.parse().map_err(|_| "segundos no válidos".to_string())?),
                "--fb" => o.fb = Some(valor(&mut i)?),
                "--pantalla" => {
                    let v = valor(&mut i)?;
                    let nombres = crate::perfil::CaminoDePantalla::NOMBRES.join(", ");
                    o.pantalla = Some(crate::perfil::CaminoDePantalla::desde(&v).ok_or_else(|| format!("camino de pantalla desconocido: {v} (usa {nombres})"))?);
                }
                "--formato" => {
                    let v = valor(&mut i)?;
                    kms::formatos_en_orden(Some(&v))?;
                    o.formato = Some(v);
                }
                "--puerto" => o.puerto = Some(valor(&mut i)?),
                "--bluetooth" => o.bluetooth = Some(valor(&mut i)?),
                "--wifi" => o.wifi = Some(valor(&mut i)?),
                "--abrir" => {
                    let v = valor(&mut i)?;
                    o.abrir = Some(AppId::from_name(&v).ok_or_else(|| format!("no existe la app '{v}'"))?);
                }
                "--prueba-pantalla" => o.prueba_pantalla = true,
                "--info" => o.info = true,
                "--png" => o.png = Some(valor(&mut i)?.into()),
                "--zona" => o.zona = Some(valor(&mut i)?),
                "--medir" => o.medir = valor(&mut i)?.parse().map_err(|_| "número de fotogramas no válido".to_string())?,
                "--tamano" => {
                    let v = valor(&mut i)?;
                    let par = v.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                    o.tamano = Some(par.filter(|(a, b)| *a >= 100 && *b >= 100).ok_or_else(|| format!("tamaño no válido: {v} (ej. 1920x1200)"))?);
                }
                "--ayuda" | "-h" | "--help" => return Err(AYUDA.to_string()),
                otro => return Err(format!("opción desconocida: {otro}\n\n{AYUDA}")),
            }
            i += 1;
        }
        if o.densidad.is_some_and(|d| !(0.5..=4.0).contains(&d)) {
            return Err("la densidad debe estar entre 0,5 y 4".into());
        }
        Ok(o)
    }
}

pub const AYUDA: &str = "Óxido OS directo sobre el kernel Linux (sin Android)

  --datos <carpeta>     dónde guardar los datos del sistema
  --control <carpeta>   carpeta para pedir capturas (archivo «captura») o salir («salir»)
  --giro <0|90|180|270> orientación de lo dibujado respecto del panel
  --densidad <n>        píxeles por punto (por defecto, la del perfil del equipo)
  --equipo <id>         usar ese perfil de equipo en vez de reconocerlo (ver equipos/)
  --segundos <n>        salir solo tras n segundos
  --abrir <app>         abrir una app al empezar
  --pantalla <camino>   cómo llegar al panel: auto, kms (DRM/KMS), framebuffer o decon (Samsung).
                        Por defecto, lo que diga el perfil del equipo
  --fb <ruta>           qué pantalla usar: /dev/fb0, /dev/dri/card0… (por defecto la busca)
  --formato <nombre>    con DRM/KMS, formato de píxel a probar primero: XRGB8888, XBGR8888,
                        ARGB8888 o ABGR8888 (si los colores salen cambiados)
  --puerto <usb|ruta>   abrir el puerto de diagnóstico (para manejar el equipo con adb) por USB o
                        por un puerto serie como /dev/ttyS1. Sin esto, solo por USB y solo cuando
                        Óxido OS es el primer programa del equipo; lo abre la persona en Ajustes
  --bluetooth <ruta>    dónde está el chip de Bluetooth: un dispositivo, o un chip simulado en un
                        puerto serie (/dev/ttyS2) o en la red (tcp:127.0.0.1:9000)
  --wifi <interfaz>     la interfaz de Wi-Fi que maneja Óxido OS (wlan0). Sin esto, la del perfil
                        del equipo, y solo cuando Óxido OS es el primer programa
  --prueba-pantalla     mostrar barras de colores y salir
  --zona <nombre>       zona horaria, p. ej. America/Santiago (se recuerda para la próxima vez)
  --info                decir qué pantalla y entradas hay, y salir
  --inicio              comportarse como primer programa del sistema (montar /dev, /proc, /sys
                        y el disco de datos). Se activa solo cuando el kernel lo arranca como init.
  --ensayo-inicio <carpeta>
                        ensayar lo anterior bajo Android: se encierra en esa carpeta vacía, con
                        montajes propios que no se ven desde fuera (las demás rutas son relativas a ella)
  --png <archivo>       sin pantalla: dibujar en memoria y guardar la imagen
  --tamano <AxB>        tamaño en píxeles para --png (por defecto, el panel del equipo)
  --medir <n>           con --png: correr n fotogramas y decir cuánto tarda cada etapa

Para salir en la tablet: mantén Volumen+ y Volumen− a la vez dos segundos.";

/// Batería, memoria, Wi-Fi y brillo leídos de los archivos del kernel (`/sys`, `/proc`).
pub struct PuenteLinux {
    bateria: Option<PathBuf>,
    brillo: Option<(PathBuf, f32)>,
    /// Óxido OS es todo el sistema (no hay Android al que volver sin reiniciar).
    pub inicio: bool,
    /// Óxido OS es además el sistema instalado del equipo: reiniciar vuelve a Óxido OS.
    pub instalado: bool,
    /// Última lectura de los tiempos de cada núcleo (para sacar el uso por diferencia).
    nucleos_antes: Vec<(u64, u64)>,
}

impl PuenteLinux {
    pub fn nuevo() -> Self {
        let mut p = PuenteLinux { bateria: None, brillo: None, inicio: false, instalado: false, nucleos_antes: Vec::new() };
        p.buscar();
        p
    }

    /// Busca la batería y la luz de pantalla entre los archivos del kernel. Se repite mientras
    /// falte alguna: al arrancar como init pueden aparecer un poco después que nosotros.
    fn buscar(&mut self) {
        if self.bateria.is_none() {
            self.bateria = ["/sys/class/power_supply/battery", "/sys/class/power_supply/BAT0", "/sys/class/power_supply/BAT1"]
                .iter()
                .map(PathBuf::from)
                .find(|p| p.join("capacity").exists());
        }
        if self.brillo.is_none() {
            self.brillo = std::fs::read_dir("/sys/class/backlight").ok().and_then(|d| {
                d.flatten().find_map(|e| {
                    let max: f32 = std::fs::read_to_string(e.path().join("max_brightness")).ok()?.trim().parse().ok()?;
                    (max > 0.0).then(|| (e.path().join("brightness"), max))
                })
            });
        }
    }

    /// Apaga o enciende la luz de la pantalla (para «dormir» la tablet).
    pub fn luz(&mut self, nivel: f32) {
        self.buscar();
        if let Some((ruta, max)) = &self.brillo {
            let _ = std::fs::write(ruta, format!("{}", (nivel.clamp(0.0, 1.0) * max).round() as u32));
        }
    }
}

impl Default for PuenteLinux {
    fn default() -> Self {
        Self::nuevo()
    }
}

impl Puente for PuenteLinux {
    fn nombre(&self) -> &'static str {
        "kernel Linux"
    }

    fn leer(&mut self) -> Lectura {
        self.buscar();
        let mut l = Lectura::default();
        if let Some((total, usada)) = crate::plataforma::leer_meminfo() {
            l.mem_total_mib = Some(total);
            l.mem_usada_mib = Some(usada);
        }
        if let Some(b) = &self.bateria {
            let leer = |n: &str| std::fs::read_to_string(b.join(n)).ok().map(|s| s.trim().to_string());
            l.bateria = leer("capacity").and_then(|s| s.parse().ok());
            l.cargando = leer("status").map(|s| s == "Charging" || s == "Full");
        }
        if let Ok(redes) = std::fs::read_dir("/sys/class/net") {
            let wifi = redes.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("wl")).any(|e| {
                std::fs::read_to_string(e.path().join("operstate")).map(|s| s.trim() == "up").unwrap_or(false)
            });
            l.wifi = Some(wifi);
        }
        l
    }

    fn brillo(&mut self, nivel: f32) -> bool {
        // Nunca del todo a oscuras: con 0 no se vería nada para volver a subirlo.
        self.luz(nivel.max(0.04));
        self.brillo.is_some()
    }

    fn actividad(&mut self) -> Option<Actividad> {
        let ahora = crate::plataforma::tiempos_de_nucleos(&std::fs::read_to_string("/proc/stat").ok()?);
        if ahora.is_empty() {
            return None;
        }
        let nucleos = crate::plataforma::uso_entre(&self.nucleos_antes, &ahora);
        self.nucleos_antes = ahora;
        Some(Actividad { nucleos, procesos: procesos_del_kernel(12) })
    }

    fn acciones(&self) -> Vec<(&'static str, &'static str)> {
        // Las atiende el bucle principal (devuelven `false` en `accion`).
        if self.inicio && self.instalado {
            // No hay otro sistema al que ir: reiniciar vuelve aquí mismo.
            vec![("girar", "Girar"), ("dormir", "Apagar pantalla"), ("reiniciar", "Reiniciar"), ("apagar", "Apagar tablet")]
        } else if self.inicio {
            vec![("girar", "Girar"), ("dormir", "Apagar pantalla"), ("reiniciar", "Reiniciar en Android"), ("apagar", "Apagar tablet")]
        } else {
            vec![("girar", "Girar pantalla"), ("dormir", "Apagar pantalla"), ("salir", "Volver a Android")]
        }
    }
}

/// Convierte los avisos del panel en lo que egui entiende (toques y puntero).
pub struct Traductor {
    /// Tamaño del panel en píxeles.
    pub panel: (f32, f32),
    pub giro: Giro,
    pub densidad: f32,
    /// El dedo que hace de puntero (el primero en tocar).
    principal: Option<u64>,
}

impl Traductor {
    pub fn nuevo(panel: (f32, f32), giro: Giro, densidad: f32) -> Self {
        Traductor { panel, giro, densidad, principal: None }
    }

    fn punto(&self, x: f32, y: f32) -> Pos2 {
        let (px, py) = (x * self.panel.0, y * self.panel.1);
        let (lx, ly) = self.giro.panel_a_logico(px, py, self.panel.0, self.panel.1);
        pos2(lx / self.densidad, ly / self.densidad)
    }

    pub fn traducir(&mut self, aviso: Aviso, eventos: &mut Vec<Event>) {
        let Aviso::Dedo { id, fase, x, y } = aviso else { return };
        let pos = self.punto(x, y);
        self.dedo_en(id, fase, pos, eventos);
    }

    /// Un dedo en un punto de lo dibujado (en puntos, ya con el giro aplicado). Así llegan los
    /// toques del puerto de diagnóstico, que se dan sobre la captura de pantalla.
    pub fn dedo_en(&mut self, id: u64, fase: Fase, pos: Pos2, eventos: &mut Vec<Event>) {
        let phase = match fase {
            Fase::Toca => TouchPhase::Start,
            Fase::Mueve => TouchPhase::Move,
            Fase::Suelta => TouchPhase::End,
        };
        eventos.push(Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None });
        match fase {
            Fase::Toca => {
                if self.principal.is_none() {
                    self.principal = Some(id);
                    eventos.push(Event::PointerMoved(pos));
                    eventos.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
                }
            }
            Fase::Mueve => {
                if self.principal == Some(id) {
                    eventos.push(Event::PointerMoved(pos));
                }
            }
            Fase::Suelta => {
                if self.principal == Some(id) {
                    self.principal = None;
                    eventos.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
                    eventos.push(Event::PointerGone);
                }
            }
        }
    }
}

/// Un fotograma del sistema sin pantalla real: egui decide qué pintar y `raster` lo pinta.
/// Lo usan el modo directo y las pruebas (que así revisan los mismos píxeles que verá la tablet).
pub struct Motor {
    pub ctx: egui::Context,
    pub dibujante: Dibujante,
    pub lienzo: Lienzo,
    pub densidad: f32,
    pub fotogramas: u64,
    /// Segundos acumulados en cada etapa: decidir qué pintar (egui), partirlo en triángulos y pintarlos.
    pub tiempos: [f64; 3],
    /// Lo que hay en la imagen es el escritorio o una app, no la pantalla de bloqueo. (Al
    /// bloquear, la imagen anterior sigue ahí hasta el fotograma siguiente; y si la pantalla
    /// se duerme, hasta que despierte.)
    pub muestra_escritorio: bool,
    /// El video lo muestra el equipo en una capa aparte, por debajo de esta imagen: aquí, en su
    /// lugar, se deja un hueco transparente en vez de pintarlo.
    pub con_capa: bool,
}

impl Motor {
    /// `ancho` y `alto` en píxeles de lo que se dibuja.
    pub fn nuevo(ancho: usize, alto: usize, densidad: f32) -> Self {
        let ctx = egui::Context::default();
        crate::apply_style(&ctx);
        let mut dibujante = Dibujante::nuevo();
        // OXIDO_HILOS=n fuerza el número de hilos del dibujante (para medir).
        if let Some(n) = std::env::var("OXIDO_HILOS").ok().and_then(|v| v.parse().ok()) {
            dibujante.hilos = n;
        }
        Motor { ctx, dibujante, lienzo: Lienzo::nuevo(ancho, alto), densidad, fotogramas: 0, tiempos: [0.0; 3], muestra_escritorio: false, con_capa: false }
    }

    pub fn cambiar_tamano(&mut self, ancho: usize, alto: usize) {
        self.lienzo = Lienzo::nuevo(ancho, alto);
        self.dibujante.repintar_todo = true;
    }

    /// Corre un fotograma. Devuelve cuánto esperar antes del siguiente si no pasa nada,
    /// y la zona de la imagen que cambió (`None` = quedó igual).
    pub fn fotograma(&mut self, os: &mut OsApp, tiempo: f64, eventos: Vec<Event>) -> (Duration, Option<Dano>) {
        let tam = vec2(self.lienzo.ancho as f32 / self.densidad, self.lienzo.alto as f32 / self.densidad);
        let mut entrada = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, tam)),
            time: Some(tiempo),
            events: eventos,
            focused: true,
            ..Default::default()
        };
        entrada.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.densidad);
        let t0 = Instant::now();
        let antes = os.phase == Phase::Desktop;
        // La imagen de un video se le entrega al dibujante tal como sale del decodificador.
        os.video.dibujante_propio = true;
        let mut salida = self.ctx.run_ui(entrada, |ui| os.frame(ui));
        match os.video.para_el_dibujante() {
            crate::videoapp::ParaElDibujante::Poner(_) if self.con_capa => self.dibujante.poner_hueco(crate::videoapp::TEXTURA),
            crate::videoapp::ParaElDibujante::Poner(cuadro) => self.dibujante.poner_video(crate::videoapp::TEXTURA, cuadro),
            crate::videoapp::ParaElDibujante::Quitar => self.dibujante.quitar_video(crate::videoapp::TEXTURA),
            crate::videoapp::ParaElDibujante::Nada => {}
        }
        // Lo mismo con la pantalla de un computador (la segunda pantalla).
        match os.segunda.para_el_dibujante() {
            crate::videoapp::ParaElDibujante::Poner(_) if self.con_capa => self.dibujante.poner_hueco(crate::segunda::TEXTURA),
            crate::videoapp::ParaElDibujante::Poner(cuadro) => self.dibujante.poner_video(crate::segunda::TEXTURA, cuadro),
            crate::videoapp::ParaElDibujante::Quitar => self.dibujante.quitar_video(crate::segunda::TEXTURA),
            crate::videoapp::ParaElDibujante::Nada => {}
        }
        self.muestra_escritorio = antes || os.phase == Phase::Desktop;
        let t1 = Instant::now();
        self.dibujante.actualizar_texturas(&mut salida.textures_delta);
        let primitivas = self.ctx.tessellate(salida.shapes, salida.pixels_per_point);
        let t2 = Instant::now();
        let dano = self.dibujante.pintar(&mut self.lienzo, &primitivas, salida.pixels_per_point);
        let t3 = Instant::now();
        self.tiempos[0] += (t1 - t0).as_secs_f64();
        self.tiempos[1] += (t2 - t1).as_secs_f64();
        self.tiempos[2] += (t3 - t2).as_secs_f64();
        self.fotogramas += 1;
        let espera = salida.viewport_output.get(&ViewportId::ROOT).map(|v| v.repaint_delay).unwrap_or(Duration::from_millis(500));
        (espera, dano)
    }

}

/// Qué hacer con la pantalla según cuánto lleva sin que nadie la use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reposo {
    Despierta,
    /// Está por apagarse: baja la luz para avisar, y un toque la devuelve.
    PorApagarse,
    Apagada,
}

/// `quieta`: segundos sin uso. `minutos`: lo elegido en Ajustes (0 = nunca). En la pantalla de
/// bloqueo no hay nada que leer: ahí espera un minuto como mucho.
pub fn reposo(quieta: f64, minutos: u32, bloqueada: bool) -> Reposo {
    const AVISO: f64 = 8.0;
    if minutos == 0 {
        return Reposo::Despierta;
    }
    let tope = if bloqueada { 60.0 } else { minutos as f64 * 60.0 };
    match quieta {
        q if q >= tope => Reposo::Apagada,
        q if q >= tope - AVISO => Reposo::PorApagarse,
        _ => Reposo::Despierta,
    }
}

/// Guarda una imagen como PNG.
pub fn guardar_png(lienzo: &Lienzo, ruta: &Path) -> Result<(), String> {
    if let Some(dir) = ruta.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    image::save_buffer(ruta, &lienzo.rgba(), lienzo.ancho as u32, lienzo.alto as u32, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
}

/// Barras de colores con letreros: sirve para comprobar colores y orientación del panel.
fn patron(l: &mut Lienzo) {
    let colores: [u32; 8] = [0xFFFFFFFF, 0xFF00FFFF, 0xFFFFFF00, 0xFF00FF00, 0xFFFF00FF, 0xFF0000FF, 0xFFFF0000, 0xFF000000];
    for y in 0..l.alto {
        for x in 0..l.ancho {
            let c = if y < l.alto / 8 {
                // Franja superior: degradado de negro a rojo (la esquina de arriba a la izquierda es negra).
                0xFF00_0000 | (x * 255 / l.ancho.max(1)) as u32
            } else {
                colores[x * 8 / l.ancho.max(1)]
            };
            l.px[y * l.ancho + x] = c;
        }
    }
}

/// Los toques pedidos por el puerto de diagnóstico, repartidos en el tiempo como los de un dedo
/// de verdad: apoyar, moverse y levantar ocurren en fotogramas distintos.
#[derive(Default)]
pub struct DedoRemoto {
    pasos: std::collections::VecDeque<(Instant, Fase, Pos2)>,
}

impl DedoRemoto {
    /// El momento en que puede empezar un gesto nuevo: ahora, o cuando termine el que está en curso.
    fn desde(&self) -> Instant {
        let ahora = Instant::now();
        self.pasos.back().map(|(t, _, _)| *t + Duration::from_millis(40)).filter(|t| *t > ahora).unwrap_or(ahora)
    }

    pub fn tocar(&mut self, punto: Pos2) {
        let t = self.desde();
        self.pasos.push_back((t, Fase::Toca, punto));
        self.pasos.push_back((t + Duration::from_millis(70), Fase::Suelta, punto));
    }

    pub fn deslizar(&mut self, de: Pos2, a: Pos2, ms: u64) {
        let t = self.desde();
        let tramos = (ms / 16).clamp(2, 120);
        self.pasos.push_back((t, Fase::Toca, de));
        for i in 1..=tramos {
            let f = i as f32 / tramos as f32;
            self.pasos.push_back((t + Duration::from_millis(ms * i / tramos), Fase::Mueve, de + (a - de) * f));
        }
        self.pasos.push_back((t + Duration::from_millis(ms + 30), Fase::Suelta, a));
    }

    /// Entrega los pasos a los que ya les llegó la hora. Apoyar y levantar nunca van en el
    /// mismo fotograma: el sistema tiene que alcanzar a ver el dedo puesto.
    pub fn vencidos(&mut self, traductor: &mut Traductor, eventos: &mut Vec<Event>) {
        let ahora = Instant::now();
        while let Some((t, fase, punto)) = self.pasos.front().copied() {
            if t > ahora {
                break;
            }
            self.pasos.pop_front();
            traductor.dedo_en(DEDO_REMOTO, fase, punto, eventos);
            if fase != Fase::Mueve {
                break;
            }
        }
    }

    /// Cuánto falta para el próximo paso (`None` = no hay gesto en curso).
    pub fn proximo(&self) -> Option<Duration> {
        self.pasos.front().map(|(t, _, _)| t.saturating_duration_since(Instant::now()))
    }

    pub fn en_curso(&self) -> usize {
        self.pasos.len()
    }
}

/// El número con que se distingue el dedo del puerto de diagnóstico de los del panel.
const DEDO_REMOTO: u64 = 9000;

/// La imagen como PNG en memoria (para mandarla por el puerto de diagnóstico).
pub fn png_en_memoria(lienzo: &Lienzo) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&lienzo.rgba(), lienzo.ancho as u32, lienzo.alto as u32, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(png)
}

/// Lo que se le dice a la persona cuando terminan de llegar archivos desde un computador.
pub fn aviso_de_llegada(llegados: &[(String, String)]) -> String {
    match llegados {
        [(carpeta, nombre)] => format!("Llegó «{nombre}» a {carpeta}"),
        varios => {
            let primera = &varios[0].0;
            if varios.iter().all(|(c, _)| c == primera) {
                format!("Llegaron {} archivos a {primera}", varios.len())
            } else {
                format!("Llegaron {} archivos", varios.len())
            }
        }
    }
}

/// El nombre de un permiso en el idioma en que se preguntó.
fn permiso_en(permiso: crate::plataforma::PermisoUsb, idioma: puerto::ordenes::Idioma) -> &'static str {
    use crate::plataforma::PermisoUsb;
    match (permiso, idioma) {
        (p, puerto::ordenes::Idioma::Es) => p.nombre(),
        (PermisoUsb::Cerrado, _) => "closed",
        (PermisoUsb::Preguntar, _) => "ask",
        (PermisoUsb::Siempre, _) => "always",
    }
}

/// Qué está sonando, en una línea.
fn musica_en_una_linea(os: &OsApp, ahora: f64, idioma: puerto::ordenes::Idioma) -> String {
    let sin_sonido = if os.music.audio_off {
        idioma.t(" (este equipo no tiene salida de sonido: avanza en silencio)", " (this device has no sound output: it plays silently)")
    } else {
        match os.music.destino {
            crate::plataforma::Destino::Parlante => "",
            crate::plataforma::Destino::Audifonos => idioma.t(" · por los audífonos", " · on headphones"),
            crate::plataforma::Destino::Bluetooth => idioma.t(" · por Bluetooth", " · over Bluetooth"),
        }
    };
    match os.music.track() {
        Some(t) => format!(
            "{} «{}» · {} {} {}{sin_sonido}",
            if os.music.playing { idioma.t("sonando", "playing") } else { idioma.t("en pausa", "paused") },
            t.title,
            crate::music::fmt_time(os.music.position(ahora)),
            idioma.t("de", "of"),
            crate::music::fmt_time(t.secs)
        ),
        None => format!("{}{sin_sonido}", idioma.t("nada", "nothing")),
    }
}

/// Lo que hay en la pantalla. Es lo dibujado, salvo cuando el video va en una capa aparte del
/// equipo: ahí lo dibujado tiene un hueco, y para la captura se arma la imagen completa pintando
/// el video por debajo (con el procesador: una captura puede darse ese tiempo).
fn lo_que_se_ve<'a>(motor: &'a Motor, os: &OsApp) -> std::borrow::Cow<'a, Lienzo> {
    match imagen_para_la_capa(os).filter(|_| motor.con_capa) {
        Some((donde, giro, cuadro, _)) => {
            let d = motor.densidad;
            std::borrow::Cow::Owned(crate::raster::con_el_video_debajo(&motor.lienzo, cuadro, [donde.left() * d, donde.top() * d, donde.right() * d, donde.bottom() * d], giro))
        }
        None => std::borrow::Cow::Borrowed(&motor.lienzo),
    }
}

/// La imagen que va en la capa de video del equipo, si hay una a la vista: dónde (en puntos),
/// cuánto hay que girarla, la imagen, y si es de la segunda pantalla (que tapa a la app Videos).
fn imagen_para_la_capa(os: &OsApp) -> Option<(egui::Rect, u16, std::sync::Arc<crate::video::Cuadro>, bool)> {
    match os.segunda.fuente() {
        Some((donde, cuadro)) => Some((donde, 0, cuadro, true)),
        None if os.segunda.activa() => None,
        None => os.video.a_la_vista.zip(os.video.cuadro_a_la_vista()).map(|((donde, giro), cuadro)| (donde, giro, cuadro, false)),
    }
}

/// El video abierto en la app Videos, en una línea.
fn video_en_una_linea(os: &mut OsApp, ahora: f64, idioma: puerto::ordenes::Idioma) -> String {
    let musica = &os.music;
    let Some(a) = os.video.abierto.as_mut() else { return idioma.t("ningún video abierto", "no video open").to_string() };
    let posicion = a.posicion(ahora, musica);
    let (decodificadas, saltadas) = a.cuenta();
    let d = a.datos().clone();
    let como = if a.termino {
        idioma.t("terminó", "ended")
    } else if a.reproduciendo {
        idioma.t("corriendo", "playing")
    } else {
        idioma.t("en pausa", "paused")
    };
    let sonido = match (d.con_sonido, a.suena()) {
        (false, _) => idioma.t("sin sonido", "no sound"),
        (true, true) => idioma.t("con sonido", "with sound"),
        (true, false) => idioma.t("su sonido no está saliendo", "its sound is not playing"),
    };
    let completa = if a.completa { idioma.t(" · a pantalla completa", " · full screen") } else { "" };
    let subtitulos = match (a.tiene_subtitulos(), a.con_subtitulos) {
        (false, _) => "",
        (true, true) => idioma.t(" · con subtítulos", " · with subtitles"),
        (true, false) => idioma.t(" · con subtítulos (escondidos)", " · with subtitles (hidden)"),
    };
    let a_la_vista = a.a_la_vista().map(|c| format!("{:.3}", c.pts as f64 / 1e6)).unwrap_or_else(|| "-".into());
    match idioma {
        puerto::ordenes::Idioma::Es => format!(
            "«{}» · {como} · {posicion:.3} s de {:.3} · imagen a la vista: {a_la_vista} · {} de {}×{} a {:.2} por segundo · {sonido} · imágenes: {decodificadas} decodificadas, {saltadas} saltadas{completa}{subtitulos}",
            a.titulo, d.duracion, d.codec.nombre(), d.ancho, d.alto, d.cuadros_por_segundo
        ),
        puerto::ordenes::Idioma::En => format!(
            "«{}» · {como} · {posicion:.3} s of {:.3} · frame on screen: {a_la_vista} · {} {}×{} at {:.2} per second · {sonido} · frames: {decodificadas} decoded, {saltadas} skipped{completa}{subtitulos}",
            a.titulo, d.duracion, d.codec.nombre(), d.ancho, d.alto, d.cuadros_por_segundo
        ),
    }
}

/// Cómo están los archivos por USB (Documentos, Música, Videos y Fotos), en una línea.
fn documentos_por_usb(puerta: &crate::plataforma::PuertoUsb, idioma: puerto::ordenes::Idioma) -> String {
    if !puerta.disponible {
        return idioma.t("no disponible aquí", "not available here").to_string();
    }
    let nota = if puerta.falla {
        idioma.t(" · el kernel no aceptó ofrecerlos por el cable (ver el registro)", " · the kernel refused to offer them over the cable (see the log)")
    } else if puerta.conectado {
        idioma.t(" · un computador los está viendo", " · a computer is looking at them")
    } else if puerta.pregunta {
        idioma.t(" · un computador espera permiso en la pantalla", " · a computer is waiting for permission on the screen")
    } else {
        ""
    };
    format!("{}{nota}", permiso_en(puerta.permiso, idioma))
}

/// Una orden del puerto de diagnóstico que necesita al sistema: mirar cómo está, ver su
/// pantalla o manejarlo. Los puntos van en píxeles de la captura. La orden llega con su nombre
/// en español; `idioma` dice en cuál contestar.
#[allow(clippy::too_many_arguments)]
pub fn orden_del_sistema(
    orden: &str,
    idioma: puerto::ordenes::Idioma,
    os: &mut OsApp,
    motor: &Motor,
    dedo: &mut DedoRemoto,
    eventos: &mut Vec<Event>,
    dormida: bool,
    giro: Giro,
    ahora: f64,
) -> puerto::adb::Respuesta {
    use puerto::adb::Respuesta;
    use puerto::ordenes::Idioma;
    let argumento = puerto::ordenes::resto(orden);
    let numeros: Vec<f32> = argumento.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    let (ancho, alto) = (motor.lienzo.ancho as f32, motor.lienzo.alto as f32);
    // De píxeles de la captura a puntos del sistema.
    let punto = |x: f32, y: f32| pos2(x.clamp(0.0, ancho - 1.0) / motor.densidad, y.clamp(0.0, alto - 1.0) / motor.densidad);
    let hecho = |es: &str, en: &str| Respuesta::bien(format!("{}\n", idioma.t(es, en)));
    if os.pide_pin() && !puerto::ordenes::permitida_con_pin(orden) {
        return puerto::ordenes::bloqueada_con_pin(idioma);
    }
    match puerto::ordenes::verbo(orden) {
        "estado" => {
            let equipo = crate::perfil::actual();
            let con_pin = os.pide_pin();
            let fase = match os.phase {
                Phase::Boot(_) => idioma.t("arrancando", "booting"),
                Phase::Lock if con_pin => idioma.t("bloqueado (con PIN)", "locked (with a PIN)"),
                Phase::Lock => idioma.t("bloqueado", "locked"),
                Phase::Desktop => idioma.t("en uso", "in use"),
            };
            let abiertas: Vec<&str> = os.open.iter().map(|a| a.name()).collect();
            let grados = match giro {
                Giro::Normal => 0,
                Giro::Derecha => 90,
                Giro::Invertido => 180,
                Giro::Izquierda => 270,
            };
            let en_pantalla = os.current.map(|a| a.name()).unwrap_or(idioma.t("ninguna (escritorio)", "none (desktop)"));
            let abiertas = if abiertas.is_empty() { idioma.t("ninguna", "none").to_string() } else { abiertas.join(", ") };
            // Lo que no se ve en la pantalla de bloqueo tampoco se cuenta por el cable.
            let reservado = idioma.t("(no se dice: está bloqueada con PIN)", "(not told: it is locked with a PIN)");
            let en_pantalla = if con_pin { reservado } else { en_pantalla };
            let abiertas = if con_pin { reservado.to_string() } else { abiertas };
            let musica = if con_pin { reservado.to_string() } else { musica_en_una_linea(os, ahora, idioma) };
            let encendido = crate::shell::fmt_uptime(ahora - os.boot_time);
            let (w, h, densidad) = (motor.lienzo.ancho, motor.lienzo.alto, motor.densidad);
            let (bateria, usada, total) = (os.battery, os.mem_used(), os.mem_total());
            Respuesta::bien(match idioma {
                Idioma::Es => format!(
                    "sistema: Óxido OS 0.2 · {} (perfil «{}») · {}\n\
                     fase: {fase}\n\
                     app en pantalla: {en_pantalla}\n\
                     apps abiertas: {abiertas}\n\
                     pantalla: {w}×{h} píxeles · giro {grados}° · densidad {densidad} · {}\n\
                     batería: {bateria:.0} %{}\n\
                     memoria: {usada} de {total} MiB\n\
                     encendido: {encendido}\n\
                     puerto de diagnóstico: {}\n\
                     archivos por USB: {}\n\
                     música: {}\n",
                    equipo.linea_modelo(),
                    equipo.id,
                    os.equipo.origen(),
                    if dormida { "dormida" } else { "despierta" },
                    if os.charging { " (cargando)" } else { "" },
                    os.puerto.permiso.nombre(),
                    documentos_por_usb(&os.archivos_usb, idioma),
                    musica,
                ),
                Idioma::En => format!(
                    "system: Óxido OS 0.2 · {} (profile «{}») · {}\n\
                     phase: {fase}\n\
                     app on screen: {en_pantalla}\n\
                     open apps: {abiertas}\n\
                     screen: {w}×{h} pixels · rotation {grados}° · density {densidad} · {}\n\
                     battery: {bateria:.0} %{}\n\
                     memory: {usada} of {total} MiB\n\
                     uptime: {encendido}\n\
                     diagnostic port: {}\n\
                     files over USB: {}\n\
                     music: {}\n",
                    equipo.linea_modelo(),
                    equipo.id,
                    os.equipo.origen(),
                    if dormida { "asleep" } else { "awake" },
                    if os.charging { " (charging)" } else { "" },
                    permiso_en(os.puerto.permiso, idioma),
                    documentos_por_usb(&os.archivos_usb, idioma),
                    musica,
                ),
            })
        }
        // A quién se le muestran los archivos por USB. Sin palabra, cuenta cómo está.
        "compartir" => {
            if !os.archivos_usb.disponible {
                return Respuesta::mal(idioma.t("aquí no se pueden ofrecer archivos por USB\n", "files cannot be offered over USB here\n"));
            }
            if !argumento.is_empty() {
                match crate::plataforma::PermisoUsb::desde(argumento) {
                    Some(p) => os.archivos_usb.permiso = p,
                    None => return Respuesta::mal(idioma.t("uso: compartir [cerrado|preguntar|siempre]\n", "usage: share [closed|ask|always]\n")),
                }
            }
            Respuesta::bien(format!("{}: {}\n", idioma.t("archivos por USB", "files over USB"), documentos_por_usb(&os.archivos_usb, idioma)))
        }
        "bluetooth" => puerto::ordenes::bluetooth(os, argumento, idioma),
        "wifi" => puerto::ordenes::wifi(os, argumento, idioma),
        // Mientras alguien escribe su PIN no se mira: la tecla que toca se ilumina, y con
        // capturas seguidas un computador lo leería.
        "captura" if os.escribiendo_pin() => Respuesta::mal(idioma.t("alguien está escribiendo el PIN: la pantalla no se muestra\n", "someone is typing the PIN: the screen is not shown\n")),
        // Recién bloqueada, la imagen todavía es la del escritorio.
        "captura" if os.pide_pin() && motor.muestra_escritorio => {
            Respuesta::mal(idioma.t("bloqueada con PIN y con la pantalla dormida: primero «despertar»\n", "locked with a PIN and the screen is asleep: «wake» it first\n"))
        }
        "captura" => match png_en_memoria(&lo_que_se_ve(motor, os)) {
            Ok(png) => Respuesta::bien(png),
            Err(e) => Respuesta::mal(format!("{}: {e}", idioma.t("no se pudo armar la captura", "could not build the screenshot"))),
        },
        _ if dormida => Respuesta::mal(idioma.t("la pantalla está dormida: primero «despertar»", "the screen is asleep: «wake» it first")),
        "tocar" if numeros.len() == 2 => {
            dedo.tocar(punto(numeros[0], numeros[1]));
            hecho("toque", "tapped")
        }
        "deslizar" if numeros.len() >= 4 => {
            let ms = numeros.get(4).map(|m| m.clamp(50.0, 5000.0) as u64).unwrap_or(300);
            dedo.deslizar(punto(numeros[0], numeros[1]), punto(numeros[2], numeros[3]), ms);
            hecho("deslizado", "swiped")
        }
        "tocar" | "deslizar" => Respuesta::mal(idioma.t(
            "tocar x y · deslizar x1 y1 x2 y2 [ms] (en píxeles de la captura)",
            "tap x y · swipe x1 y1 x2 y2 [ms] (in pixels of the screenshot)",
        )),
        "texto" if !argumento.is_empty() => {
            eventos.push(Event::Text(argumento.to_string()));
            hecho("escrito", "typed")
        }
        "intro" => {
            for pressed in [true, false] {
                eventos.push(Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Default::default() });
            }
            hecho("intro", "enter")
        }
        "tecla" => match argumento {
            "subir" | "bajar" => {
                os.boton_de_volumen(argumento == "subir", ahora);
                hecho("volumen", "volume")
            }
            _ => Respuesta::mal(idioma.t("tecla encendido|subir|bajar", "key power|volup|voldown")),
        },
        "abrir" => match AppId::from_name(argumento) {
            Some(app) => {
                os.entrar();
                os.open_app(app);
                Respuesta::bien(format!("{}: {}\n", idioma.t("abierta", "opened"), app.name()))
            }
            None => Respuesta::mal(match idioma {
                Idioma::Es => format!("no existe la app «{argumento}»"),
                Idioma::En => format!("there is no app «{argumento}»"),
            }),
        },
        "pantalla" => match argumento {
            // Lo pide el hilo del puerto cuando un computador abre el canal de la segunda pantalla.
            "llega" => {
                let Some(enlace) = crate::segunda::tomar_ofrecido() else { return Respuesta::mal(idioma.t("ningún computador está pidiendo transmitir\n", "no computer is asking to stream\n")) };
                if !os.entrar() {
                    return puerto::ordenes::bloqueada_con_pin(idioma);
                }
                match os.segunda.empezar(enlace, (motor.lienzo.ancho, motor.lienzo.alto), ahora) {
                    Ok(()) => {
                        // Un video que corría queda en pausa: la pantalla del computador lo tapa.
                        os.video.pausar(&os.music);
                        hecho("transmitiendo", "streaming")
                    }
                    Err(e) => Respuesta::mal(e),
                }
            }
            "salir" | "exit" => {
                os.segunda.salir("se cerró por el puerto");
                hecho("hecho", "done")
            }
            _ => Respuesta::bien(match os.segunda.en_una_linea() {
                Some(linea) => format!("{}: {linea}\n", idioma.t("transmitiendo", "streaming")),
                None => idioma.t("ningún computador está transmitiendo (se empieza desde el computador: scripts/segunda_pantalla.py)\n", "no computer is streaming (it starts from the computer: scripts/segunda_pantalla.py)\n").to_string(),
            }),
        },
        "reproducir" => {
            let mut palabras = argumento.split_whitespace();
            let que = match palabras.next().unwrap_or("") {
                "" | "estado" | "status" => "",
                "pausa" | "pause" => "pausa",
                "sigue" | "resume" => "sigue",
                "saltar" | "seek" => "saltar",
                "completa" | "fullscreen" => "completa",
                "cerrar" | "close" => "cerrar",
                // De diagnóstico: el camino por el escalador y la capa de la pantalla.
                "capa" | "layer" => {
                    return match palabras.next().unwrap_or("") {
                        "si" | "on" => {
                            escalador::permitir(true);
                            hecho("el video va por el escalador y su capa, si el equipo los tiene", "video goes through the scaler and its layer, if the device has them")
                        }
                        "no" | "off" => {
                            escalador::permitir(false);
                            hecho("el video lo pinta el procesador", "video is painted by the processor")
                        }
                        "foto" | "photo" => {
                            escalador::pedir_foto();
                            hecho("la próxima imagen que convierta el escalador queda en capa.png", "the next frame the scaler converts is saved as capa.png")
                        }
                        _ => Respuesta::mal(idioma.t("reproducir capa si|no|foto\n", "play layer on|off|photo\n")),
                    };
                }
                // Lo que no es una de esas palabras es el archivo que hay que abrir.
                _ => {
                    let Some(ruta) = puerto::ordenes::ruta_segura(&os.data_dir, argumento) else { return Respuesta::mal(idioma.t("ese archivo queda fuera de la carpeta de datos\n", "that file is outside the data folder\n")) };
                    if !os.entrar() {
                        return puerto::ordenes::bloqueada_con_pin(idioma);
                    }
                    return match os.video_abrir(&ruta, ahora) {
                        Ok(()) => {
                            os.open_app(AppId::Video);
                            Respuesta::bien(format!("{}\n", video_en_una_linea(os, ahora, idioma)))
                        }
                        Err(e) => Respuesta::mal(format!("{e}\n")),
                    };
                }
            };
            let momento = palabras.next().and_then(|m| m.parse::<f64>().ok());
            if !que.is_empty() && os.video_pedir(que, momento, ahora).is_err() {
                return Respuesta::mal(idioma.t("no hay un video abierto, o falta a qué segundo saltar\n", "there is no video open, or the second to seek to is missing\n"));
            }
            Respuesta::bien(format!("{}\n", video_en_una_linea(os, ahora, idioma)))
        }
        "inicio" => {
            os.entrar();
            os.ir_al_escritorio();
            hecho("escritorio", "desktop")
        }
        "atras" => {
            os.atras();
            hecho("atrás", "back")
        }
        "bloquear" => {
            os.bloquear();
            hecho("bloqueado", "locked")
        }
        "desbloquear" => {
            os.entrar();
            hecho("desbloqueado", "unlocked")
        }
        "dormir" | "girar" => {
            os.pedidos.push(puerto::ordenes::verbo(orden).to_string());
            hecho("hecho", "done")
        }
        otra => Respuesta::mal(format!("{}: {otra}", idioma.t("orden desconocida", "unknown command"))),
    }
}

/// Punto de entrada del sistema directo. Devuelve el código de salida del programa.
pub fn principal(mut o: Opciones) -> i32 {
    crate::plataforma::registrar_fallos();
    if let Some(carpeta) = &o.ensayo {
        if let Err(e) = inicio::encerrarse(carpeta) {
            registrar(&format!("no se pudo preparar el ensayo en {}: {e}", carpeta.display()));
            return 4;
        }
    }
    if o.inicio {
        // Primer programa del sistema: montar lo básico antes que nada.
        inicio::montar_lo_basico();
        // Ajustes que vienen por la línea de órdenes del kernel (los usa el emulador).
        for (nombre, valor) in inicio::opciones_del_kernel() {
            match nombre.as_str() {
                "densidad" => {
                    if let Some(d) = valor.parse().ok().filter(|d| (0.5..=4.0).contains(d)) {
                        o.densidad = Some(d);
                    }
                }
                "equipo" => match crate::perfil::por_id(&valor) {
                    Some(_) => o.equipo = Some(valor),
                    None => registrar(&format!("no hay perfil para el equipo «{valor}»: se reconoce solo")),
                },
                "giro" => {
                    if let Some(g) = Giro::desde(&valor) {
                        o.giro = g;
                        o.giro_elegido = true;
                    }
                }
                "segundos" => o.segundos = valor.parse().ok(),
                "pantalla" => match crate::perfil::CaminoDePantalla::desde(&valor) {
                    Some(c) => o.pantalla = Some(c),
                    None => registrar(&format!("camino de pantalla desconocido: oxido.pantalla={valor}")),
                },
                "fb" => o.fb = Some(valor),
                "formato" => match kms::formatos_en_orden(Some(&valor)) {
                    Ok(_) => o.formato = Some(valor),
                    Err(e) => registrar(&e),
                },
                "barras" => o.prueba_pantalla = valor != "0",
                "puerto" => o.puerto = Some(valor),
                "bluetooth" => o.bluetooth = Some(valor),
                "wifi" => o.wifi = Some(valor),
                "abrir" => o.abrir = AppId::from_name(&valor),
                "zona" => o.zona = Some(valor),
                _ => registrar(&format!("opción del kernel desconocida: oxido.{nombre}")),
            }
        }
        if inicio::somos_init() {
            // Un init no puede morir: ante un fallo grave, se reinicia (y el arranque queda
            // anotado como fallido).
            let anterior = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                anterior(info);
                inicio::rendirse();
            }));
        }
    }
    // Qué equipo es este. Sin pantalla (solo dibujar un PNG en el PC) no hay nada que
    // reconocer: se usa el pedido o el de referencia.
    let pedido = o.equipo.as_deref().and_then(crate::perfil::por_pedido).or_else(crate::perfil::pedido);
    let mut equipo = match pedido {
        Some(p) => p,
        None if o.png.is_some() => crate::perfil::de_referencia().clone(),
        None => crate::perfil::del_kernel(),
    };
    // Probando una instalación desde el PC: al terminar se vuelve a la recuperación, donde hay adb.
    let mut volver_a_recuperacion = false;
    if o.inicio {
        // Lo primero, porque hay apuro: los chips de sonido piden su firmware apenas parte el
        // kernel y lo esperan un minuto. (Solo cuando Óxido OS es el primer programa: si no, de
        // eso se encarga quien lo sea.)
        if inicio::somos_init() {
            let del_sonido = equipo.sonido.as_ref().and_then(|s| s.firmware.as_ref());
            // (El de Bluetooth y el del Wi-Fi los leen solos sus controladores; aquí basta con
            // montar la partición.)
            let de_radios = equipo.bluetooth.as_ref().and_then(|b| b.firmware.as_ref()).or(equipo.wifi.as_ref().and_then(|w| w.firmware.as_ref()));
            if let Some(f) = del_sonido.or(de_radios) {
                firmware::atender(f.particion.clone(), f.carpetas.clone());
            }
        }
        // El disco de datos es la partición que diga el perfil del equipo.
        o.datos = inicio::montar_datos(&equipo.sin_android.particiones_de_datos());
        if inicio::somos_init() && o.datos.starts_with(inicio::DATOS) {
            inicio::recordar_datos(&o.datos);
            let instalado = inicio::raiz_en_disco();
            if instalado {
                registrar("Óxido OS es el sistema de este equipo: el kernel lo arrancó desde el disco");
            }
            match inicio::revisar_arranque(&o.datos) {
                inicio::Arranque::Normal => {}
                inicio::Arranque::Prueba(segundos) => {
                    registrar(&format!("prueba de arranque pedida: {segundos} s y de vuelta a la recuperación"));
                    o.segundos = Some(segundos);
                    volver_a_recuperacion = true;
                }
                inicio::Arranque::Rescate => {
                    registrar(&format!("{} arranques seguidos no llegaron a funcionar: se sale a pedir rescate", inicio::INTENTOS_DE_ARRANQUE));
                    // Con Óxido OS como sistema, el rescate es la recuperación; si vive en la
                    // partición de recuperación, es el arranque normal (Android).
                    inicio::terminar(if instalado { inicio::Final::Recuperacion } else { inicio::Final::Reiniciar });
                }
            }
        }
    }
    elegir_zona(&o);
    if let Some(ruta) = &o.png {
        crate::perfil::fijar(equipo);
        return solo_png(&o, ruta);
    }
    // Al arrancar como init, el kernel puede tardar un momento en tener lista la pantalla.
    let intentos = if o.inicio { 100 } else { 1 };
    let mut pantalla = None;
    for i in 0..intentos {
        let pedido = pantalla::Pedido {
            ruta: o.fb.as_deref(),
            camino: o.pantalla.unwrap_or_else(|| equipo.camino_de_pantalla()),
            formato: o.formato.as_deref(),
            solo_mirar: o.info,
        };
        match Pantalla::abrir(&pedido) {
            Ok(p) => {
                pantalla = Some(p);
                break;
            }
            Err(e) if i + 1 == intentos => registrar(&format!("no se pudo abrir la pantalla: {e}")),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let Some(mut pantalla) = pantalla else {
        if o.inicio {
            inicio::rendirse();
        }
        return 2;
    };
    registrar(&format!("pantalla: {} · camino: {}", pantalla.descripcion(), pantalla.camino()));
    // Un equipo sin perfil no dice cómo es su panel: se anota el que resultó tener.
    equipo.completar_panel(pantalla.ancho as u32, pantalla.alto as u32);
    let densidad = o.densidad.unwrap_or_else(|| equipo.densidad());
    registrar(&format!(
        "equipo: {} (perfil «{}») · {} · densidad {densidad}",
        equipo.linea_modelo(),
        equipo.id,
        equipo.linea_procesador()
    ));
    if !crate::perfil::fijar(equipo) {
        registrar("el perfil del equipo ya estaba fijado: se usa ese");
    }
    let mut entradas = tactil::abrir_todos();
    let mut entradas_vistas = tactil::cuantos_hay();
    let mut revisar_entradas = Instant::now();
    let mut reencendidos = 0;
    for d in &entradas {
        if o.info {
            // Solo mirar: no se cambia nada en el equipo.
            if d.tactil && d.encendido() == Some(false) {
                registrar(&format!("{} está apagado (bajo consumo): al correr de verdad se enciende", d.nombre));
            }
        } else if d.tactil && d.encender(true) {
            registrar(&format!("{} estaba apagado (bajo consumo): encendido", d.nombre));
        }
        registrar(&format!("entrada: {}", d.descripcion()));
    }
    if o.info {
        return 0;
    }

    // La orientación que la persona dejó la última vez, salvo que se pida otra.
    let archivo_giro = o.datos.join("giro");
    let mut giro = o.giro;
    if !o.giro_elegido {
        if let Some(g) = std::fs::read_to_string(&archivo_giro).ok().and_then(|t| Giro::desde(t.trim())) {
            giro = g;
        }
    }
    let (lw, lh) = giro.logico(pantalla.ancho, pantalla.alto);
    if o.prueba_pantalla {
        let mut l = Lienzo::nuevo(lw, lh);
        patron(&mut l);
        let _ = pantalla.encender(true);
        if let Err(e) = pantalla.mostrar(&l, giro, None) {
            registrar(&format!("no se pudo mostrar: {e}"));
            return 3;
        }
        // Al detener Android la luz de fondo queda en cero: sin esto las barras no se ven.
        PuenteLinux::nuevo().luz(0.8);
        registrar("barras de colores en pantalla");
        std::thread::sleep(Duration::from_secs_f64(o.segundos.unwrap_or(5.0)));
        if o.inicio {
            inicio::terminar(inicio::Final::Reiniciar);
        }
        return 0;
    }

    let mut puente = PuenteLinux::nuevo();
    puente.inicio = o.inicio;
    puente.instalado = o.inicio && inicio::somos_init() && inicio::raiz_en_disco();
    let mut luz = PuenteLinux::nuevo();
    let mut os = OsApp::create_in(None, o.datos.clone());
    os.equipo = Equipo::con_puente(Box::new(puente));
    // Sin Android no hay servicio de sonido: Óxido OS le habla directo al kernel (`sonido/`),
    // si el perfil del equipo dice cómo se arma el camino al parlante. Si no, Música avanza
    // en silencio.
    os.music.audio_off = crate::perfil::actual().sonido.is_none();
    if let Some(id) = o.abrir.filter(|_| os.entrar()) {
        os.open_app(id);
    }

    let mut motor = Motor::nuevo(lw, lh, densidad);
    let mut traductor = Traductor::nuevo((pantalla.ancho as f32, pantalla.alto as f32), giro, densidad);
    let mut primero = true;
    let inicio = Instant::now();
    let mut dormida = false;
    // Cuándo se usó por última vez (para apagar la pantalla sola) y si ya se bajó la luz.
    os.apaga_la_pantalla = true;
    // Despertar con dos toques, si el perfil dice cómo se le pide al panel táctil.
    let doble_toque = crate::perfil::actual().sin_android.doble_toque.clone().filter(|d| Path::new(&d.archivo).exists());
    os.doble_toque_disponible = doble_toque.is_some();
    // Lo último que se le pidió al panel (para no repetirlo en cada vuelta).
    let mut doble_toque_pedido: Option<bool> = None;
    let mut ultimo_uso = 0.0f64;
    let mut atenuada = false;
    let (mut vol_mas, mut vol_menos) = (false, false);
    let mut ambos_desde: Option<Instant> = None;
    let mut espera = Duration::ZERO;

    // El puerto de diagnóstico. Por USB solo se ofrece cuando Óxido OS es el primer programa
    // del equipo (si no, el USB es de Android o de la recuperación); por un puerto serie,
    // cuando se pide. Viene cerrado: lo abre la persona en Ajustes.
    // El USB del equipo es de Óxido OS solo cuando es el primer programa (si no, es de Android
    // o de la recuperación), o cuando se pide a mano.
    let usb_propio = (o.puerto.as_deref() == Some("usb") || (o.inicio && inicio::somos_init())) && usb::controlador().is_some();
    let identidad_usb = {
        let equipo = crate::perfil::actual();
        let o_sino = |t: &str, reserva: &str| if t.is_empty() { reserva.to_string() } else { t.to_string() };
        usb::IdentidadUsb {
            fabricante: o_sino(&equipo.fabricante, "Oxido OS"),
            producto: format!("Oxido OS · {}", o_sino(&equipo.modelo, &equipo.nombre)),
            serie: format!("oxido-{}", equipo.id),
            solo_puerto: equipo.sin_android.numeros_usb(),
            solo_archivos: equipo.sin_android.numeros_usb_archivos(false),
            ambos: equipo.sin_android.numeros_usb_archivos(true),
        }
    };
    let via = match o.puerto.as_deref() {
        Some("usb") => true,
        Some(_) => true,
        None => usb_propio,
    }
    .then(|| match o.puerto.as_deref() {
        Some(ruta) if ruta != "usb" => puerto::Via::Serie(ruta.to_string()),
        _ => puerto::Via::Usb(identidad_usb.clone()),
    });
    // Pedirlo a mano por un puerto serie (el emulador) es abrirlo para esa corrida, salvo
    // que ya se haya elegido otra cosa.
    if o.puerto.as_deref().is_some_and(|p| p != "usb") && os.puerto.permiso == crate::plataforma::PermisoUsb::Cerrado {
        os.puerto.permiso = crate::plataforma::PermisoUsb::Siempre;
    }
    // Un pedido dejado en el disco de datos (desde la recuperación) fija el permiso una vez.
    let pedido_de_permiso = o.datos.join("puerto-usb");
    if let Some(p) = std::fs::read_to_string(&pedido_de_permiso).ok().and_then(|t| crate::plataforma::PermisoUsb::desde(&t)) {
        registrar(&format!("puerto de diagnóstico: permiso fijado desde fuera: {}", p.nombre()));
        os.puerto.permiso = p;
        os.guardar_ahora();
    }
    let _ = std::fs::remove_file(&pedido_de_permiso);
    os.puerto.disponible = via.is_some();
    let puerto = via.map(|v| puerto::Puerto::abrir(v, o.datos.clone(), os.puerto.permiso, os.pide_pin()));
    // Los documentos por USB: la tablet en el administrador de archivos de un computador.
    // También viene cerrado. Un pedido dejado en el disco de datos lo fija una vez.
    let pedido_de_archivos = o.datos.join("archivos-usb");
    if let Some(p) = std::fs::read_to_string(&pedido_de_archivos).ok().and_then(|t| crate::plataforma::PermisoUsb::desde(&t)) {
        registrar(&format!("archivos por USB: permiso fijado desde fuera: {}", p.nombre()));
        os.archivos_usb.permiso = p;
        os.guardar_ahora();
    }
    let _ = std::fs::remove_file(&pedido_de_archivos);
    os.archivos_usb.disponible = usb_propio;
    let archivos_usb = usb_propio.then(|| {
        let equipo = crate::perfil::actual();
        let senas = archivos_usb::mtp::Senas {
            fabricante: "Óxido OS".to_string(),
            modelo: if equipo.modelo.is_empty() { equipo.nombre.clone() } else { equipo.modelo.clone() },
            version: "0.2".to_string(),
            serie: identidad_usb.serie.clone(),
        };
        // Cada carpeta compartida es, para el computador, un «almacenamiento» con su nombre.
        let carpetas = vec![("Documentos".to_string(), os.carpeta_documentos()), ("Música".to_string(), os.carpeta_musica()), ("Videos".to_string(), os.carpeta_videos()), ("Fotos".to_string(), os.carpeta_fotos())];
        archivos_usb::ArchivosUsb::abrir(identidad_usb.clone(), senas, carpetas, o.datos.join("recibiendo"), os.archivos_usb.permiso)
    });
    // Lo que va llegando desde el computador (carpeta y nombre), para avisarlo de una vez
    // cuando termine la tanda.
    let mut llegados: Vec<(String, String)> = Vec::new();
    let mut ultima_llegada = Instant::now();
    let mut dedo_remoto = DedoRemoto::default();
    // El sensor de movimiento, si el perfil del equipo dice cuál es: con él la pantalla gira sola.
    let sensor = crate::perfil::actual().movimiento.as_ref().map(|m| acelerometro::Sensor::abrir(&m.entrada, m.ejes(), m.por_g));
    // Los audífonos solo cuentan si el perfil del equipo dice cómo llevarles el sonido.
    let con_audifonos = crate::perfil::actual().sonido.as_ref().is_some_and(|s| !s.audifonos.is_empty());
    let mut enchufados = false;
    // El Bluetooth: el chip es de Óxido OS solo cuando es el primer programa (si no, es de Android),
    // o cuando se dice a mano dónde está.
    let chip = match (&o.bluetooth, &crate::perfil::actual().bluetooth) {
        (Some(d), _) => Some(crate::bluetooth::hilo::Donde::desde(d)),
        (None, Some(b)) if o.inicio && inicio::somos_init() => Some(crate::bluetooth::hilo::Donde::Chip {
            dispositivo: b.dispositivo.clone(),
            vendor: b.firmware.as_ref().map(|f| (PathBuf::from(firmware::MONTAJE), f.carpetas.first().cloned().unwrap_or_default())),
        }),
        _ => None,
    };
    let mut bluetooth = chip.map(|d| crate::bluetooth::hilo::Encargado::nuevo(d, o.datos.clone(), crate::bluetooth::tubo().clone()));
    os.bluetooth.disponible = bluetooth.is_some();
    // El Wi-Fi: igual que el Bluetooth, es de Óxido OS solo cuando es el primer programa, o
    // cuando se dice a mano cuál es la interfaz.
    let donde_wifi = match (&o.wifi, &crate::perfil::actual().wifi) {
        (Some(i), _) => Some(crate::wifi::hilo::Donde { interfaz: i.clone(), ..Default::default() }),
        (None, Some(w)) if o.inicio && inicio::somos_init() => Some(crate::wifi::hilo::Donde {
            interfaz: w.interfaz.clone(),
            vendor: w.firmware.as_ref().map(|f| (PathBuf::from(firmware::MONTAJE), f.carpetas.first().cloned().unwrap_or_default())),
            direccion_en: (!w.direccion_en.is_empty()).then(|| PathBuf::from(&w.direccion_en)),
        }),
        _ => None,
    };
    os.wifi.interfaz = donde_wifi.as_ref().map(|d| d.interfaz.clone());
    let mut wifi = donde_wifi.map(|d| crate::wifi::hilo::Encargado::nuevo(d, o.datos.clone()));
    os.wifi.disponible = wifi.is_some();
    // El video en una capa propia de la pantalla, puesta ahí por el escalador: solo si el perfil
    // dice cuál es el escalador y la pantalla sabe mostrar capas. Si no, lo pinta el procesador.
    let nombre_del_escalador = &crate::perfil::actual().sin_android.escalador_de_video;
    let mut escalador = (!nombre_del_escalador.is_empty() && pantalla.admite_capa()).then(|| escalador::Escalador::abrir(nombre_del_escalador)).and_then(|e| match e {
        Ok(e) => Some(e),
        Err(e) => {
            registrar(&format!("video: sin escalador ({e}): las imágenes las pinta el procesador"));
            None
        }
    });
    // La última imagen puesta en la capa: cuál, dónde y con qué giro.
    let mut ultima_capa: Option<(u64, pantalla::Zona, u16)> = None;
    let mut volumen_comun = crate::bluetooth::VolumenComun::default();

    // La segunda pantalla: su hilo avisa por aquí cuando hay una imagen nueva del computador.
    let aviso_de_la_segunda = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
    if aviso_de_la_segunda >= 0 {
        crate::segunda::fijar_despertador(Box::new(move || {
            let uno = 1u64.to_ne_bytes();
            unsafe { libc::write(aviso_de_la_segunda, uno.as_ptr() as *const libc::c_void, 8) };
        }));
    }

    let mut primer_fotograma_anotado = false;
    // Un PC espera que la persona conteste en pantalla si lo deja pasar.
    let mut permiso_en_espera: Option<(std::sync::mpsc::Sender<puerto::adb::Respuesta>, Instant)> = None;
    let (mut t_pintar, mut t_mostrar, mut n_medidos) = (0.0f64, 0.0f64, 0u32);
    let mut ultimo_informe = Instant::now();
    // El arranque se da por bueno cuando el sistema lleva un rato funcionando (ver `inicio`).
    let mut arranque_por_confirmar = o.inicio && inicio::somos_init() && o.datos.starts_with(inicio::DATOS);
    let _ = pantalla.encender(true);
    if let Some(c) = &o.control {
        let _ = std::fs::create_dir_all(c);
    }

    loop {
        // 1. Esperar a que pase algo (un toque, un botón) o a que el sistema pida repintar.
        let tope = if o.control.is_some() { 250 } else { 1000 };
        let ms = espera.as_millis().min(tope) as i32;
        if ms > 0 {
            let avisos: Vec<i32> = puerto.iter().map(|p| p.aviso).chain(archivos_usb.iter().map(|a| a.aviso)).chain(bluetooth.iter().filter_map(|b| b.aviso())).chain(wifi.iter().filter_map(|w| w.aviso())).chain(sensor.iter().map(|s| s.aviso)).chain((aviso_de_la_segunda >= 0).then_some(aviso_de_la_segunda)).collect();
            tactil::esperar(&entradas, ms, &avisos);
        }
        if aviso_de_la_segunda >= 0 {
            let mut cuenta = [0u8; 8];
            unsafe { libc::read(aviso_de_la_segunda, cuenta.as_mut_ptr() as *mut libc::c_void, 8) };
        }
        let ahora = inicio.elapsed().as_secs_f64();
        if o.segundos.is_some_and(|s| ahora >= s) {
            registrar("tiempo cumplido: saliendo");
            break;
        }

        // Al arrancar como init, el panel táctil puede aparecer después que nosotros:
        // cada tanto se mira si el kernel tiene dispositivos nuevos.
        if revisar_entradas.elapsed() > Duration::from_secs(2) {
            revisar_entradas = Instant::now();
            let hay = tactil::cuantos_hay();
            if hay != entradas_vistas {
                entradas_vistas = hay;
                entradas = tactil::abrir_todos();
                for d in &entradas {
                    registrar(&format!("entrada (nueva revisión): {}", d.descripcion()));
                }
            }
            // Y si algo dejó el panel táctil apagado mientras la pantalla está encendida, se vuelve a encender.
            if !dormida {
                for d in entradas.iter().filter(|d| d.tactil) {
                    if d.encender(true) && reencendidos < 5 {
                        reencendidos += 1;
                        registrar(&format!("{} estaba apagado: encendido de nuevo", d.nombre));
                    }
                }
            }
        }

        // 2. Leer el panel y los botones.
        let mut avisos = Vec::new();
        for d in entradas.iter_mut() {
            d.leer(&mut avisos);
        }
        if !avisos.is_empty() {
            ultimo_uso = ahora;
        }
        let mut eventos = Vec::new();
        if !dormida {
            dedo_remoto.vencidos(&mut traductor, &mut eventos);
        }
        // El enchufe de los audífonos: se mira cómo está, no qué avisó; así da lo mismo si ya
        // estaban puestos al encender o si se perdió un aviso.
        if let Some(puestos) = tactil::audifonos_puestos(&entradas).filter(|p| *p != enchufados) {
            enchufados = puestos;
            registrar(match (puestos, con_audifonos) {
                (true, true) => "audífonos puestos: el sonido sale por ellos",
                (true, false) => "audífonos puestos (el perfil del equipo no dice cómo llevarles el sonido)",
                (false, _) => "audífonos fuera",
            });
        }
        let mut botones = Vec::new();
        if let Some(b) = &mut bluetooth {
            let pedidos = std::mem::take(&mut os.bluetooth.pedidos);
            (os.bluetooth.vista, botones) = b.atender(os.settings.bluetooth && !os.settings.airplane, os.music.playing || os.video.sonando(), pedidos);
        }
        if let Some(w) = &mut wifi {
            let pedidos = std::mem::take(&mut os.wifi.pedidos);
            crate::wifi::hora::querer(os.settings.hora_por_red);
            os.wifi.vista = w.atender(os.settings.wifi_directo && !os.settings.airplane, pedidos);
        }
        // Por dónde sale el sonido: lo inalámbrico primero, porque conectarlo fue a propósito.
        let destino = if os.bluetooth.vista.con_sonido().is_some() {
            Destino::Bluetooth
        } else if enchufados && con_audifonos {
            Destino::Audifonos
        } else {
            Destino::Parlante
        };
        if destino != os.music.destino {
            // Un equipo sin salida propia igual suena por Bluetooth.
            os.music.audio_off = destino != Destino::Bluetooth && crate::perfil::actual().sonido.is_none();
            os.salida_de_sonido(destino, ahora);
        }
        // El volumen: uno solo, si el aparato se deja manejar. Sus botones mueven el de la tablet, y
        // el de la tablet mueve el suyo.
        if bluetooth.is_some() {
            use crate::bluetooth::{Cuadre, Pedido};
            let suyo = os.bluetooth.vista.volumen;
            match volumen_comun.cuadrar(suyo, os.music.volume, ahora) {
                Cuadre::Tomar { volumen, avisar } => {
                    os.music.volumen_del_aparato(Some(volumen));
                    if avisar {
                        os.avisar_volumen(ahora);
                    }
                }
                Cuadre::Mandar(v) => os.bluetooth.pedir(Pedido::Volumen(v)),
                Cuadre::Nada if suyo.is_none() => os.music.volumen_del_aparato(None),
                Cuadre::Nada => {}
            }
        }
        // Los botones del audífono Bluetooth hacen lo mismo que los del cable.
        for b in botones {
            use crate::bluetooth::Boton;
            // Con un video a la vista, los botones son para él.
            let para_el_video = match b {
                Boton::Tocar => "tocar",
                Boton::Pausar => "pausar",
                Boton::Alternar => "alternar",
                Boton::Siguiente => "siguiente",
                Boton::Anterior => "anterior",
                Boton::Subir | Boton::Bajar => "",
            };
            if !para_el_video.is_empty() && os.video_boton(para_el_video, ahora) {
                continue;
            }
            os.music.ensure_scanned();
            match b {
                Boton::Tocar if os.music.playing => {}
                Boton::Pausar if !os.music.playing => {}
                Boton::Tocar | Boton::Pausar | Boton::Alternar => os.music.toggle(ahora),
                Boton::Siguiente => os.music.next(ahora, true),
                Boton::Anterior => os.music.prev(ahora),
                Boton::Subir | Boton::Bajar => os.boton_de_volumen(b == Boton::Subir, ahora),
            }
        }
        let mut girar = false;
        let mut despertar = false;
        let mut dormir = false;
        for a in avisos {
            // Dormida, los botones de volumen no hacen nada (la tablet puede ir en un bolso),
            // salvo que haya música en los audífonos: ahí están los del cable.
            let con_volumen = !dormida || (os.music.con_audifonos() && os.music.playing);
            match a {
                Aviso::Dedo { .. } if !dormida => traductor.traducir(a, &mut eventos),
                Aviso::Dedo { .. } => {}
                Aviso::Tecla { codigo: tactil::KEY_POWER, pulsada: true } => {
                    // Botón de encendido: duerme o despierta la pantalla (y bloquea).
                    dormida = !dormida;
                    if dormida {
                        dormir = true;
                    } else {
                        despertar = true;
                    }
                }
                Aviso::Tecla { codigo: tactil::KEY_VOLUMEUP, pulsada } => {
                    vol_mas = pulsada;
                    if pulsada && con_volumen {
                        os.boton_de_volumen(true, ahora);
                    }
                }
                Aviso::Tecla { codigo: tactil::KEY_VOLUMEDOWN, pulsada } => {
                    vol_menos = pulsada;
                    if pulsada && con_volumen {
                        os.boton_de_volumen(false, ahora);
                    }
                }
                // Dos toques en la pantalla dormida: el panel, en bajo consumo, lo avisa como una
                // tecla. Despierta igual que el botón de encendido. (Despierta, esa tecla no dice nada.)
                Aviso::Tecla { codigo: tactil::KEY_HOMEPAGE | tactil::KEY_GESTO_DORMIDA, pulsada } => {
                    if pulsada && dormida && doble_toque_pedido == Some(true) {
                        registrar("dos toques en la pantalla dormida: se despierta");
                        dormida = false;
                        despertar = true;
                    }
                }
                // Los botones de música (el del cable de los audífonos), también dormida.
                Aviso::Tecla { codigo, pulsada: true } => {
                    let para_el_video = match codigo {
                        tactil::KEY_MEDIA | tactil::KEY_PLAYPAUSE => "alternar",
                        tactil::KEY_NEXTSONG => "siguiente",
                        tactil::KEY_PREVIOUSSONG => "anterior",
                        _ => "",
                    };
                    if !para_el_video.is_empty() && !dormida && os.video_boton(para_el_video, ahora) {
                        continue;
                    }
                    os.music.ensure_scanned();
                    match codigo {
                        tactil::KEY_MEDIA | tactil::KEY_PLAYPAUSE => os.music.toggle(ahora),
                        tactil::KEY_NEXTSONG => os.music.next(ahora, true),
                        tactil::KEY_PREVIOUSSONG => os.music.prev(ahora),
                        _ => {}
                    }
                }
                Aviso::Tecla { .. } => {}
            }
        }
        // Volumen+ y Volumen− juntos dos segundos: salir (para volver a Android).
        if vol_mas && vol_menos {
            let desde = *ambos_desde.get_or_insert_with(Instant::now);
            if desde.elapsed() > Duration::from_secs(2) {
                registrar("Volumen+ y Volumen− mantenidos: saliendo");
                break;
            }
        } else {
            ambos_desde = None;
        }

        // 3. Órdenes desde fuera (pruebas desde el PC).
        let mut capturar: Option<PathBuf> = None;
        if let Some(c) = &o.control {
            if c.join("salir").exists() {
                let _ = std::fs::remove_file(c.join("salir"));
                registrar("orden de salir recibida");
                break;
            }
            if c.join("captura").exists() {
                let _ = std::fs::remove_file(c.join("captura"));
                capturar = Some(c.join("captura.png"));
            }
            if c.join("girar").exists() {
                let _ = std::fs::remove_file(c.join("girar"));
                girar = true;
            }
        }
        if let Some(p) = &puerto {
            p.vaciar_aviso();
            p.fijar_permiso(os.puerto.permiso);
            p.fijar_bloqueo(os.pide_pin());
            // Mientras un computador da órdenes o espera respuesta, la pantalla no se apaga.
            if p.hubo_uso() || permiso_en_espera.is_some() {
                ultimo_uso = ahora;
            }
            os.puerto.conectado = p.conectado();
            while let Ok(pedido) = p.pedidos.try_recv() {
                let texto = pedido.texto.as_str();
                let respuesta = match puerto::ordenes::verbo(texto) {
                    // Un PC pide pasar: se le pregunta a la persona (y se despierta la pantalla).
                    "permiso" => {
                        if let (None, Some(tx)) = (&permiso_en_espera, pedido.respuesta) {
                            os.puerto.pregunta = true;
                            os.puerto.respuesta = None;
                            permiso_en_espera = Some((tx, Instant::now()));
                            if dormida {
                                dormida = false;
                                despertar = true;
                            }
                        }
                        continue;
                    }
                    // Lo que el puerto dejó pedido para después de contestar: lo atiende el
                    // mismo camino que el panel rápido.
                    "reiniciar" | "apagar" | "recuperacion" if pedido.respuesta.is_none() => {
                        os.pedidos.push(texto.to_string());
                        continue;
                    }
                    // Un computador empieza a transmitir su pantalla: se despierta para mostrarla.
                    "pantalla" if puerto::ordenes::resto(texto) == "llega" => {
                        if dormida && !os.pide_pin() {
                            dormida = false;
                            despertar = true;
                        }
                        orden_del_sistema(texto, pedido.idioma, &mut os, &motor, &mut dedo_remoto, &mut eventos, dormida, giro, ahora)
                    }
                    "despertar" => {
                        if dormida {
                            dormida = false;
                            despertar = true;
                        }
                        puerto::adb::Respuesta::bien(pedido.idioma.t("despierta\n", "awake\n"))
                    }
                    "tecla" if puerto::ordenes::resto(texto) == "encendido" => {
                        dormida = !dormida;
                        if dormida {
                            dormir = true;
                        } else {
                            despertar = true;
                        }
                        puerto::adb::Respuesta::bien(if dormida { pedido.idioma.t("pantalla apagada\n", "screen off\n") } else { pedido.idioma.t("pantalla encendida\n", "screen on\n") })
                    }
                    _ => orden_del_sistema(texto, pedido.idioma, &mut os, &motor, &mut dedo_remoto, &mut eventos, dormida, giro, ahora),
                };
                if let Some(tx) = pedido.respuesta {
                    let _ = tx.send(respuesta);
                }
            }
            // La respuesta de la persona a «¿dejar pasar a este computador?». Sin respuesta en
            // un rato, es que no.
            if let Some((tx, desde)) = &permiso_en_espera {
                let contesto = os.puerto.respuesta.take().or_else(|| (desde.elapsed() > Duration::from_secs(50)).then_some(false));
                if let Some(si) = contesto {
                    os.puerto.pregunta = false;
                    registrar(if si { "puerto de diagnóstico: la persona dejó pasar al PC" } else { "puerto de diagnóstico: no se dejó pasar al PC" });
                    let _ = tx.send(if si { puerto::adb::Respuesta::bien("") } else { puerto::adb::Respuesta::mal("no se permitió") });
                    permiso_en_espera = None;
                }
            }
        }
        if let Some(a) = &archivos_usb {
            a.vaciar_aviso();
            a.fijar(os.archivos_usb.permiso, os.phase == Phase::Desktop);
            os.archivos_usb.conectado = a.conectado();
            os.archivos_usb.falla = a.falla();
            // Un computador pide ver los documentos: se le pregunta a la persona (y se
            // despierta la pantalla), y lo que conteste se le entrega a la puerta.
            let (respuesta, aparece) = os.archivos_usb.poner_al_dia_la_pregunta(a.pregunta());
            if let Some(si) = respuesta {
                a.contestar(si);
            }
            if aparece {
                ultimo_uso = ahora;
                if dormida {
                    dormida = false;
                    despertar = true;
                }
            }
            // Lo que el computador cambió: se vuelve a mirar la carpeta y se avisa lo que llegó.
            let novedades = a.novedades();
            if !novedades.is_empty() {
                os.archivos_cambiaron();
                for novedad in novedades {
                    if let archivos_usb::mtp::Cambio::Llego { carpeta, nombre } = novedad {
                        if !llegados.iter().any(|(c, n)| *c == carpeta && *n == nombre) {
                            llegados.push((carpeta, nombre));
                        }
                        ultima_llegada = Instant::now();
                    }
                }
            }
            if !llegados.is_empty() && ultima_llegada.elapsed() > Duration::from_millis(1200) {
                os.avisar_a(aviso_de_llegada(&llegados), ahora);
                llegados.clear();
            }
        }
        let mut salir = false;
        for pedido in std::mem::take(&mut os.pedidos) {
            match pedido.as_str() {
                "girar" => girar = true,
                "dormir" => {
                    dormida = true;
                    dormir = true;
                }
                "salir" => salir = true,
                "reiniciar" | "apagar" | "recuperacion" if o.inicio => {
                    os.guardar_ahora();
                    if let Some(b) = &mut bluetooth {
                        b.cerrar();
                    }
                    if let Some(w) = &mut wifi {
                        w.cerrar();
                    }
                    inicio::terminar(match pedido.as_str() {
                        "apagar" => inicio::Final::Apagar,
                        "recuperacion" => inicio::Final::Recuperacion,
                        _ => inicio::Final::Reiniciar,
                    });
                }
                _ => {}
            }
        }
        if salir {
            registrar("salida pedida desde el panel rápido");
            break;
        }
        // Con un video corriendo la pantalla no se apaga sola: mirarlo es usarla.
        if despertar || os.video.corriendo() || os.segunda.activa() {
            ultimo_uso = ahora;
        }
        // Sin uso, la pantalla se apaga sola. Un momento antes baja la luz.
        if !dormida {
            let estado = reposo(ahora - ultimo_uso, os.settings.apagar_tras, os.phase != Phase::Desktop);
            if estado == Reposo::Apagada {
                registrar("sin uso: se apaga la pantalla");
                dormida = true;
                dormir = true;
            } else if (estado == Reposo::PorApagarse) != atenuada {
                atenuada = !atenuada;
                let brillo = os.settings.brightness;
                luz.luz(if atenuada { brillo * 0.3 } else { brillo }.max(0.04));
            }
        }
        if dormir {
            atenuada = false;
            // Dormir: sin luz, bloqueado, con el panel de imagen y el táctil apagados.
            luz.luz(0.0);
            os.segunda.salir("la tablet se durmió");
            os.bloquear();
            if let Some(p) = &puerto {
                p.fijar_bloqueo(os.pide_pin());
            }
            if let Some(a) = &archivos_usb {
                a.fijar(os.archivos_usb.permiso, false);
            }
            os.guardar_ahora();
            let _ = pantalla.encender(false);
            // Antes de apagar el panel táctil se le dice si tiene que quedar atento a dos toques
            // (así, al apagarlo, queda en bajo consumo en vez de apagado del todo).
            if let Some(d) = &doble_toque {
                let quiere = os.settings.doble_toque;
                if doble_toque_pedido != Some(quiere) {
                    match tactil::pedir_doble_toque(&d.archivo, if quiere { &d.activar } else { &d.desactivar }) {
                        Ok(respuesta) => {
                            registrar(&format!("panel táctil: despertar con dos toques {}: {respuesta}", if quiere { "activado" } else { "desactivado" }));
                            doble_toque_pedido = Some(quiere);
                        }
                        Err(e) => registrar(&format!("panel táctil: no aceptó el pedido de despertar con dos toques: {e}")),
                    }
                }
            }
            for d in entradas.iter().filter(|d| d.tactil) {
                d.encender(false);
            }
        }
        if despertar {
            for d in entradas.iter().filter(|d| d.tactil) {
                d.encender(true);
            }
            // Encender el panel, repintar todo (la memoria de pantalla pudo perderse) y recién entonces dar luz.
            let _ = pantalla.encender(true);
            pantalla.repintar_todo();
            motor.dibujante.repintar_todo = true;
            primero = true;
        }
        // El giro: a mano (un paso más), o solo, cuando el sensor de movimiento dice que otro
        // borde quedó arriba. El sensor avisa solo cuando su decisión cambia: girar a mano se
        // respeta hasta que el equipo se gire de verdad.
        let mut nuevo_giro = girar.then(|| giro.siguiente());
        if let Some(s) = &sensor {
            s.vaciar_aviso();
            let automatico = os.settings.autorotate && !dormida;
            s.querer(automatico);
            if let Some(lado) = s.cambio().filter(|_| automatico && nuevo_giro.is_none()) {
                let pedido = Giro::con_arriba(lado);
                if pedido != giro {
                    registrar(&format!("sensor de movimiento: quedó arriba el borde «{}» del panel: se gira la pantalla", lado.nombre()));
                    nuevo_giro = Some(pedido);
                }
            }
        }
        if let Some(pedido) = nuevo_giro {
            giro = pedido;
            let _ = std::fs::write(&archivo_giro, match giro {
                Giro::Normal => "0",
                Giro::Derecha => "90",
                Giro::Invertido => "180",
                Giro::Izquierda => "270",
            });
            let (w, h) = giro.logico(pantalla.ancho, pantalla.alto);
            motor.cambiar_tamano(w, h);
            traductor.giro = giro;
            pantalla.repintar_todo();
            primero = true;
        }

        if dormida {
            // Dormida no se dibuja nada, pero la música sigue: cuando termina una canción hay
            // que pasar a la siguiente.
            let sonando = os.music.tick(ahora);
            espera = Duration::from_millis(if sonando { 250 } else { 1000 });
            continue;
        }

        if arranque_por_confirmar && inicio.elapsed() > Duration::from_secs(30) {
            arranque_por_confirmar = false;
            inicio::arranque_sano(&o.datos);
        }

        // 4. Un fotograma: el sistema decide qué pintar y el dibujante pone los píxeles.
        let t0 = Instant::now();
        motor.con_capa = escalador.is_some() && escalador::permitido();
        let (pedida, dano) = motor.fotograma(&mut os, ahora, eventos);
        // El video, si está a la vista y hay escalador: se convierte la imagen que toca y se pone
        // en su capa, justo donde el dibujante dejó el hueco.
        let mut cambio_la_capa = false;
        // La imagen de la segunda pantalla que queda a la vista con este fotograma (su marca).
        let mut mostrada_de_la_segunda: Option<i64> = None;
        let mut falla_del_escalador = None;
        if let Some(esc) = &mut escalador {
            let (lw, lh) = (motor.lienzo.ancho, motor.lienzo.alto);
            let a_la_vista = imagen_para_la_capa(&os).filter(|_| motor.con_capa).and_then(|(donde, giro_del_video, cuadro, de_la_segunda)| {
                if de_la_segunda {
                    mostrada_de_la_segunda = Some(cuadro.pts);
                }
                // De puntos a píxeles de lo dibujado (un píxel es del video si su centro cae adentro,
                // que es como lo decide el dibujante), y de ahí a píxeles del panel.
                let borde = |v: f32| (v * motor.densidad - 0.5).ceil().max(0.0) as usize;
                let hueco = Dano { x0: borde(donde.left()).min(lw), y0: borde(donde.top()).min(lh), x1: borde(donde.right()).min(lw), y1: borde(donde.bottom()).min(lh) };
                let zona = giro.zona_del_panel(hueco, pantalla.ancho, pantalla.alto);
                let grados = match giro {
                    Giro::Normal => 0,
                    Giro::Derecha => 90,
                    Giro::Invertido => 180,
                    Giro::Izquierda => 270,
                };
                (zona.x1 >= zona.x0 + 16 && zona.y1 >= zona.y0 + 16).then_some((cuadro, zona, (grados + giro_del_video) % 360))
            });
            match a_la_vista {
                Some((cuadro, zona, grados)) if ultima_capa != Some((cuadro.serie, zona, grados)) => match esc.convertir(&cuadro, zona.x1 - zona.x0, zona.y1 - zona.y0, grados, &o.datos) {
                    Ok(c) => {
                        let habia = ultima_capa.is_some();
                        if pantalla.poner_capa(Some(pantalla::Capa { fd: c.fd, ancho: c.ancho as u32, alto: c.alto as u32, azul_primero: c.azul_primero, zona })) {
                            ultima_capa = Some((cuadro.serie, zona, grados));
                            cambio_la_capa = true;
                            // La primera vez, la interfaz entera se copia de nuevo (ahora con su transparencia).
                            primero |= !habia;
                        } else {
                            falla_del_escalador = Some((cuadro, "la pantalla no aceptó la capa".to_string()));
                        }
                    }
                    Err(e) => falla_del_escalador = Some((cuadro, e)),
                },
                Some(_) => {}
                None => {
                    if ultima_capa.take().is_some() {
                        pantalla.poner_capa(None);
                        cambio_la_capa = true;
                        primero = true;
                    }
                }
            }
        }
        if let Some((cuadro, motivo)) = falla_del_escalador {
            // Sin escalador se sigue como antes: la imagen la pinta el procesador.
            registrar(&format!("video: el escalador no resultó ({motivo}): las imágenes las pinta el procesador"));
            escalador = None;
            motor.con_capa = false;
            ultima_capa = None;
            pantalla.poner_capa(None);
            motor.dibujante.poner_video(if os.segunda.activa() { crate::segunda::TEXTURA } else { crate::videoapp::TEXTURA }, cuadro);
            primero = true;
            os.video.pedir_fotograma = true;
        }
        // En el fotograma pudo bloquearse o desbloquearse: el puerto lo sabe de inmediato.
        if let Some(p) = &puerto {
            p.fijar_bloqueo(os.pide_pin());
        }
        let t1 = Instant::now();
        let cambio = if primero { Some(Dano::todo(motor.lienzo.ancho, motor.lienzo.alto)) } else { dano };
        if let Some(zona) = cambio {
            if let Err(e) = pantalla.mostrar(&motor.lienzo, giro, Some(zona)) {
                registrar(&format!("no se pudo mostrar: {e}"));
                if o.inicio {
                    inicio::rendirse();
                }
                return 3;
            }
            primero = false;
            cambio_la_capa = false;
            if !primer_fotograma_anotado {
                // Cuánto pasó desde que partió el kernel hasta que hubo algo que ver.
                primer_fotograma_anotado = true;
                if let Some(s) = std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok()) {
                    registrar(&format!("primer fotograma en pantalla a los {s:.2} s de partir el kernel"));
                }
            }
        }
        if cambio_la_capa {
            // Cambió la imagen del video y la interfaz no: se muestra la capa nueva con la interfaz de antes.
            if let Err(e) = pantalla.mostrar_la_capa() {
                registrar(&format!("video: no se pudo mostrar la capa: {e}"));
            }
        }
        if despertar {
            luz.luz(os.settings.brightness.max(0.04));
        }
        // La imagen del computador ya está en la pantalla: se le avisa, y así mide el atraso.
        // (Sin capa la pinta el dibujante: la que está a la vista es la última que se le pasó.)
        if let Some(marca) = mostrada_de_la_segunda.or_else(|| os.segunda.fuente().map(|(_, c)| c.pts)) {
            os.segunda.se_mostro(marca);
        }
        let t2 = Instant::now();
        t_pintar += (t1 - t0).as_secs_f64();
        t_mostrar += (t2 - t1).as_secs_f64();
        n_medidos += 1;
        if ultimo_informe.elapsed() > Duration::from_secs(10) {
            let ms = |s: f64| s * 1000.0 / n_medidos as f64;
            registrar(&format!(
                "rendimiento: {} fotogramas · {:.1} ms (decidir {:.1} · triángulos {:.1} · pintar {:.1}) · mostrar {:.1} ms",
                n_medidos,
                ms(t_pintar),
                ms(motor.tiempos[0]),
                ms(motor.tiempos[1]),
                ms(motor.tiempos[2]),
                ms(t_mostrar)
            ));
            motor.tiempos = [0.0; 3];
            (t_pintar, t_mostrar, n_medidos) = (0.0, 0.0, 0);
            ultimo_informe = Instant::now();
        }
        if let Some(ruta) = capturar {
            match guardar_png(&motor.lienzo, &ruta) {
                Ok(()) => registrar(&format!("captura guardada en {}", ruta.display())),
                Err(e) => registrar(&format!("no se pudo guardar la captura: {e}")),
            }
        }

        // 5. ¿Cuánto esperar? Lo que pida el sistema, sin pasar de 60 fotogramas por segundo.
        let gastado = t0.elapsed();
        let minimo = Duration::from_millis(16).saturating_sub(gastado);
        espera = pedida.max(minimo).min(Duration::from_secs(1));
        if let Some(falta) = dedo_remoto.proximo() {
            espera = espera.min(falta);
        }
    }
    os.guardar_ahora();
    if let Some(b) = &mut bluetooth {
        b.cerrar();
    }
    if let Some(w) = &mut wifi {
        w.cerrar();
    }
    luz.luz(os.settings.brightness.max(0.2));
    if o.inicio {
        // Volumen+ y Volumen− juntos (o el fin de una prueba): reiniciar. Si era la prueba de
        // una instalación, a la recuperación.
        inicio::terminar(if volver_a_recuperacion { inicio::Final::Recuperacion } else { inicio::Final::Reiniciar });
    }
    0
}

/// Sin pantalla: corre el sistema unos fotogramas en memoria y guarda la imagen.
/// Lo que tarda el sistema en dibujar, medido sin pantalla: milisegundos por fotograma, en
/// total y por etapa (decidir qué pintar, armar los triángulos, pintar los píxeles).
pub struct Medida {
    pub fotogramas: u32,
    pub tamano: (usize, usize),
    pub por_fotograma: f64,
    pub etapas: [f64; 3],
    pub lienzo: Lienzo,
}

impl Medida {
    pub fn texto(&self) -> String {
        format!(
            "{} fotogramas de {}×{} · {:.1} ms por fotograma (decidir {:.1} · triángulos {:.1} · pintar {:.1})",
            self.fotogramas, self.tamano.0, self.tamano.1, self.por_fotograma, self.etapas[0], self.etapas[1], self.etapas[2]
        )
    }
}

/// Dibuja `n` fotogramas del sistema recién instalado en una imagen en memoria y mide cuánto
/// tarda cada uno. Con `todo`, cada fotograma repinta la pantalla entera (el peor caso). Es la
/// misma medida en cualquier parte: en el PC, bajo Android o dentro de Óxido OS.
pub fn medir_dibujo(datos: &Path, abrir: Option<AppId>, tamano: Option<(usize, usize)>, densidad: Option<f32>, n: u32, todo: bool) -> Medida {
    let mut os = OsApp::create_in(None, datos.to_path_buf());
    os.music.audio_off = true;
    os.phase = Phase::Desktop;
    if let Some(id) = abrir {
        os.open_app(id);
    }
    // El tamaño del panel del equipo, en vertical; si su perfil no lo dice, el del equipo de referencia.
    let equipo = crate::perfil::actual();
    let con_panel = if equipo.pantalla.ancho > 0 && equipo.pantalla.alto > 0 { equipo } else { crate::perfil::de_referencia() };
    let tamano = tamano.unwrap_or((con_panel.pantalla.ancho as usize, con_panel.pantalla.alto as usize));
    let mut motor = Motor::nuevo(tamano.0, tamano.1, densidad.unwrap_or_else(|| con_panel.densidad()));
    let n = n.max(1);
    // Los primeros fotogramas preparan letras y texturas: no cuentan para la medida.
    for i in 0..5 {
        motor.fotograma(&mut os, i as f64 / 60.0, Vec::new());
    }
    motor.tiempos = [0.0; 3];
    let t0 = Instant::now();
    for i in 0..n {
        if todo {
            motor.dibujante.repintar_todo = true;
        }
        // Con el tiempo avanzando: así se miden también las animaciones.
        motor.fotograma(&mut os, (5 + i) as f64 / 60.0, Vec::new());
    }
    let ms = |s: f64| s * 1000.0 / n as f64;
    Medida { fotogramas: n, tamano, por_fotograma: ms(t0.elapsed().as_secs_f64()), etapas: [ms(motor.tiempos[0]), ms(motor.tiempos[1]), ms(motor.tiempos[2])], lienzo: motor.lienzo }
}

fn solo_png(o: &Opciones, ruta: &Path) -> i32 {
    // OXIDO_TODO=1 mide el peor caso: repintar la pantalla entera en cada fotograma.
    let medida = medir_dibujo(&o.datos, o.abrir, o.tamano, o.densidad, o.medir, std::env::var_os("OXIDO_TODO").is_some());
    match guardar_png(&medida.lienzo, ruta) {
        Ok(()) => {
            registrar(&format!("imagen guardada en {} · {}", ruta.display(), medida.texto()));
            0
        }
        Err(e) => {
            registrar(&format!("no se pudo guardar la imagen: {e}"));
            1
        }
    }
}

/// Zona horaria por defecto: la de la persona dueña de la tablet.
pub const ZONA_INICIAL: &str = "America/Santiago";

/// Sin Android nadie nos dice la hora local: la zona viene de `--zona`, del archivo
/// `zona-horaria` en la carpeta de datos, o es la inicial.
fn elegir_zona(o: &Opciones) {
    let archivo = o.datos.join("zona-horaria");
    let guardada = std::fs::read_to_string(&archivo).ok();
    let nombre = o.zona.clone().or(guardada.clone()).unwrap_or_else(|| ZONA_INICIAL.to_string());
    let nombre = nombre.trim().to_string();
    if crate::fijar_zona(&nombre) {
        if o.zona.is_some() && guardada.as_deref().map(str::trim) != Some(nombre.as_str()) {
            let _ = std::fs::create_dir_all(&o.datos);
            let _ = std::fs::write(&archivo, &nombre);
        }
    } else {
        registrar(&format!("zona horaria desconocida: {nombre}; uso {ZONA_INICIAL}"));
        crate::fijar_zona(ZONA_INICIAL);
    }
}

/// Los programas que más memoria usan, leídos de `/proc` (como hace `top`).
pub fn procesos_del_kernel(cuantos: usize) -> Vec<Proceso> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    let mut lista: Vec<Proceso> = dir
        .flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_string_lossy().parse().ok()?;
            let estado = std::fs::read_to_string(e.path().join("status")).ok()?;
            let campo = |n: &str| estado.lines().find_map(|l| l.strip_prefix(n)).map(|v| v.trim().to_string());
            let nombre = campo("Name:")?;
            // Los hilos del kernel no tienen memoria propia (sin «VmRSS»): se omiten.
            let kib: f32 = campo("VmRSS:")?.split_whitespace().next()?.parse().ok()?;
            Some(Proceso { pid, nombre, mem_mib: kib / 1024.0 })
        })
        .collect();
    lista.sort_by(|a, b| b.mem_mib.total_cmp(&a.mem_mib));
    lista.truncate(cuantos);
    lista
}
