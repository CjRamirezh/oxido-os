//! Óxido OS sin Android: un solo programa en Rust que dibuja directo en la pantalla
//! del kernel Linux y lee el panel táctil del kernel. No hay Android, ni servidor
//! gráfico, ni controlador del chip gráfico: cada píxel lo calcula `raster`.
//!
//! Es el mismo sistema (las mismas apps) que el simulador y la app de Android; solo
//! cambia quién pone los píxeles y de dónde vienen los toques.

pub mod inicio;
pub mod kms;
pub mod pantalla;
pub mod tactil;

use crate::plataforma::{registrar, Actividad, Equipo, Lectura, Proceso, Puente};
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
        Motor { ctx, dibujante, lienzo: Lienzo::nuevo(ancho, alto), densidad, fotogramas: 0, tiempos: [0.0; 3] }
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
        let mut salida = self.ctx.run_ui(entrada, |ui| os.frame(ui));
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
        // El disco de datos es la partición que diga el perfil del equipo.
        o.datos = inicio::montar_datos(&equipo.sin_android.particion_datos);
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
    // Sin Android no hay servicio de sonido: Música avanza en silencio por ahora.
    os.music.audio_off = true;
    if let Some(id) = o.abrir {
        os.phase = Phase::Desktop;
        os.open_app(id);
    }

    let mut motor = Motor::nuevo(lw, lh, densidad);
    let mut traductor = Traductor::nuevo((pantalla.ancho as f32, pantalla.alto as f32), giro, densidad);
    let mut primero = true;
    let inicio = Instant::now();
    let mut dormida = false;
    let (mut vol_mas, mut vol_menos) = (false, false);
    let mut ambos_desde: Option<Instant> = None;
    let mut espera = Duration::ZERO;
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
            tactil::esperar(&entradas, ms);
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
        let mut eventos = Vec::new();
        let mut girar = false;
        let mut despertar = false;
        let mut dormir = false;
        for a in avisos {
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
                    if pulsada && !dormida {
                        os.boton_de_volumen(true, ahora);
                    }
                }
                Aviso::Tecla { codigo: tactil::KEY_VOLUMEDOWN, pulsada } => {
                    vol_menos = pulsada;
                    if pulsada && !dormida {
                        os.boton_de_volumen(false, ahora);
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
        if dormir {
            // Dormir: sin luz, bloqueado, con el panel de imagen y el táctil apagados.
            luz.luz(0.0);
            os.phase = Phase::Lock;
            os.guardar_ahora();
            let _ = pantalla.encender(false);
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
        if girar {
            giro = giro.siguiente();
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
            espera = Duration::from_millis(1000);
            continue;
        }

        if arranque_por_confirmar && inicio.elapsed() > Duration::from_secs(30) {
            arranque_por_confirmar = false;
            inicio::arranque_sano(&o.datos);
        }

        // 4. Un fotograma: el sistema decide qué pintar y el dibujante pone los píxeles.
        let t0 = Instant::now();
        let (pedida, dano) = motor.fotograma(&mut os, ahora, eventos);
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
        }
        if despertar {
            luz.luz(os.settings.brightness.max(0.04));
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
    }
    os.guardar_ahora();
    luz.luz(os.settings.brightness.max(0.2));
    if o.inicio {
        // Volumen+ y Volumen− juntos (o el fin de una prueba): reiniciar. Si era la prueba de
        // una instalación, a la recuperación.
        inicio::terminar(if volver_a_recuperacion { inicio::Final::Recuperacion } else { inicio::Final::Reiniciar });
    }
    0
}

/// Sin pantalla: corre el sistema unos fotogramas en memoria y guarda la imagen.
fn solo_png(o: &Opciones, ruta: &Path) -> i32 {
    let mut os = OsApp::create_in(None, o.datos.clone());
    os.music.audio_off = true;
    os.phase = Phase::Desktop;
    if let Some(id) = o.abrir {
        os.open_app(id);
    }
    // El tamaño del panel del equipo, en vertical; si su perfil no lo dice, el del equipo de referencia.
    let equipo = crate::perfil::actual();
    let con_panel = if equipo.pantalla.ancho > 0 && equipo.pantalla.alto > 0 { equipo } else { crate::perfil::de_referencia() };
    let tamano = o.tamano.unwrap_or((con_panel.pantalla.ancho as usize, con_panel.pantalla.alto as usize));
    let mut motor = Motor::nuevo(tamano.0, tamano.1, o.densidad.unwrap_or_else(|| con_panel.densidad()));
    let n = o.medir.max(1);
    // Los primeros fotogramas preparan letras y texturas: no cuentan para la medida.
    for i in 0..5 {
        motor.fotograma(&mut os, i as f64 / 60.0, Vec::new());
    }
    motor.tiempos = [0.0; 3];
    let t0 = Instant::now();
    for i in 0..n {
        // OXIDO_TODO=1 mide el peor caso: repintar la pantalla entera en cada fotograma.
        if std::env::var_os("OXIDO_TODO").is_some() {
            motor.dibujante.repintar_todo = true;
        }
        // Con el tiempo avanzando: así se miden también las animaciones.
        motor.fotograma(&mut os, (5 + i) as f64 / 60.0, Vec::new());
    }
    let ms = |s: f64| s * 1000.0 / n as f64;
    let por_fotograma = ms(t0.elapsed().as_secs_f64());
    match guardar_png(&motor.lienzo, ruta) {
        Ok(()) => {
            registrar(&format!(
                "imagen guardada en {} · {:.1} ms por fotograma (decidir {:.1} · triángulos {:.1} · pintar {:.1})",
                ruta.display(),
                por_fotograma,
                ms(motor.tiempos[0]),
                ms(motor.tiempos[1]),
                ms(motor.tiempos[2])
            ));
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
