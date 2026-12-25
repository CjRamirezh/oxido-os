//! Óxido OS sin Android: un solo programa en Rust que dibuja directo en la pantalla
//! del kernel Linux y lee el panel táctil del kernel. No hay Android, ni servidor
//! gráfico, ni controlador del chip gráfico: cada píxel lo calcula `raster`.
//!
//! Es el mismo sistema (las mismas apps) que el simulador y la app de Android; solo
//! cambia quién pone los píxeles y de dónde vienen los toques.

pub mod pantalla;
pub mod tactil;

use crate::plataforma::{registrar, Equipo, Lectura, Puente};
use crate::raster::{Dibujante, Lienzo};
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
    /// Densidad de la pantalla: 1,5 en la SM-T510.
    pub densidad: f32,
    /// Salir solo después de estos segundos (red de seguridad en las pruebas).
    pub segundos: Option<f64>,
    /// Ruta del framebuffer; `None` = buscarlo.
    pub fb: Option<String>,
    /// App que se abre al empezar (salta el arranque y el bloqueo).
    pub abrir: Option<AppId>,
    /// Solo mostrar barras de colores (para comprobar la pantalla) y salir.
    pub prueba_pantalla: bool,
    /// Solo decir qué pantalla y qué dispositivos de entrada hay, y salir.
    pub info: bool,
    /// Sin pantalla: dibujar en memoria y guardar un PNG (para revisar en el PC).
    pub png: Option<PathBuf>,
    /// Tamaño en píxeles para `png` (por defecto el de la tablet en vertical, 1200×1920).
    pub tamano: (usize, usize),
}

impl Opciones {
    /// Lee las opciones de la línea de órdenes. `Err` trae el texto de ayuda o el error.
    pub fn de_argumentos(args: &[String]) -> Result<Opciones, String> {
        let mut o = Opciones {
            datos: PathBuf::from("oxido-datos"),
            control: None,
            giro: Giro::Normal,
            densidad: 1.5,
            segundos: None,
            fb: None,
            abrir: None,
            prueba_pantalla: false,
            info: false,
            png: None,
            tamano: (1200, 1920),
        };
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
                }
                "--densidad" => o.densidad = valor(&mut i)?.parse().map_err(|_| "densidad no válida".to_string())?,
                "--segundos" => o.segundos = Some(valor(&mut i)?.parse().map_err(|_| "segundos no válidos".to_string())?),
                "--fb" => o.fb = Some(valor(&mut i)?),
                "--abrir" => {
                    let v = valor(&mut i)?;
                    o.abrir = Some(AppId::from_name(&v).ok_or_else(|| format!("no existe la app '{v}'"))?);
                }
                "--prueba-pantalla" => o.prueba_pantalla = true,
                "--info" => o.info = true,
                "--png" => o.png = Some(valor(&mut i)?.into()),
                "--tamano" => {
                    let v = valor(&mut i)?;
                    let par = v.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                    o.tamano = par.filter(|(a, b)| *a >= 100 && *b >= 100).ok_or_else(|| format!("tamaño no válido: {v} (ej. 1920x1200)"))?;
                }
                "--ayuda" | "-h" | "--help" => return Err(AYUDA.to_string()),
                otro => return Err(format!("opción desconocida: {otro}\n\n{AYUDA}")),
            }
            i += 1;
        }
        if !(0.5..=4.0).contains(&o.densidad) {
            return Err("la densidad debe estar entre 0,5 y 4".into());
        }
        Ok(o)
    }
}

pub const AYUDA: &str = "Óxido OS directo sobre el kernel Linux (sin Android)

  --datos <carpeta>     dónde guardar los datos del sistema
  --control <carpeta>   carpeta para pedir capturas (archivo «captura») o salir («salir»)
  --giro <0|90|180|270> orientación de lo dibujado respecto del panel
  --densidad <n>        píxeles por punto (1.5 en la SM-T510)
  --segundos <n>        salir solo tras n segundos
  --abrir <app>         abrir una app al empezar
  --fb <ruta>           framebuffer a usar (por defecto lo busca)
  --prueba-pantalla     mostrar barras de colores y salir
  --info                decir qué pantalla y entradas hay, y salir
  --png <archivo>       sin pantalla: dibujar en memoria y guardar la imagen
  --tamano <AxB>        tamaño en píxeles para --png (por defecto 1200x1920)

Para salir en la tablet: mantén Volumen+ y Volumen− a la vez dos segundos.";

/// Batería, memoria, Wi-Fi y brillo leídos de los archivos del kernel (`/sys`, `/proc`).
pub struct PuenteLinux {
    bateria: Option<PathBuf>,
    brillo: Option<(PathBuf, f32)>,
}

impl PuenteLinux {
    pub fn nuevo() -> Self {
        let bateria = ["/sys/class/power_supply/battery", "/sys/class/power_supply/BAT0", "/sys/class/power_supply/BAT1"]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.join("capacity").exists());
        let brillo = std::fs::read_dir("/sys/class/backlight").ok().and_then(|d| {
            d.flatten().find_map(|e| {
                let max: f32 = std::fs::read_to_string(e.path().join("max_brightness")).ok()?.trim().parse().ok()?;
                (max > 0.0).then(|| (e.path().join("brightness"), max))
            })
        });
        PuenteLinux { bateria, brillo }
    }

    /// Apaga o enciende la luz de la pantalla (para «dormir» la tablet).
    pub fn luz(&self, nivel: f32) {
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
}

impl Motor {
    /// `ancho` y `alto` en píxeles de lo que se dibuja.
    pub fn nuevo(ancho: usize, alto: usize, densidad: f32) -> Self {
        let ctx = egui::Context::default();
        crate::apply_style(&ctx);
        Motor { ctx, dibujante: Dibujante::nuevo(), lienzo: Lienzo::nuevo(ancho, alto), densidad, fotogramas: 0 }
    }

    pub fn cambiar_tamano(&mut self, ancho: usize, alto: usize) {
        self.lienzo = Lienzo::nuevo(ancho, alto);
    }

    /// Corre un fotograma: devuelve cuánto esperar antes del siguiente si no pasa nada.
    pub fn fotograma(&mut self, os: &mut OsApp, tiempo: f64, eventos: Vec<Event>) -> Duration {
        let tam = vec2(self.lienzo.ancho as f32 / self.densidad, self.lienzo.alto as f32 / self.densidad);
        let mut entrada = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, tam)),
            time: Some(tiempo),
            events: eventos,
            focused: true,
            ..Default::default()
        };
        entrada.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.densidad);
        let salida = self.ctx.run_ui(entrada, |ui| os.frame(ui));
        self.dibujante.actualizar_texturas(&salida.textures_delta);
        let primitivas = self.ctx.tessellate(salida.shapes, salida.pixels_per_point);
        self.dibujante.pintar(&mut self.lienzo, &primitivas, salida.pixels_per_point);
        self.fotogramas += 1;
        salida.viewport_output.get(&ViewportId::ROOT).map(|v| v.repaint_delay).unwrap_or(Duration::from_millis(500))
    }

}

/// Guarda una imagen como PNG.
pub fn guardar_png(lienzo: &Lienzo, ruta: &Path) -> Result<(), String> {
    if let Some(dir) = ruta.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    image::save_buffer(ruta, &lienzo.rgba(), lienzo.ancho as u32, lienzo.alto as u32, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
}

/// Primera y última fila que cambiaron entre dos imágenes del mismo tamaño.
pub fn filas_cambiadas(antes: &Lienzo, ahora: &Lienzo) -> Option<(usize, usize)> {
    if antes.ancho != ahora.ancho || antes.alto != ahora.alto {
        return Some((0, ahora.alto));
    }
    let w = ahora.ancho;
    let distinta = |y: usize| antes.px[y * w..(y + 1) * w] != ahora.px[y * w..(y + 1) * w];
    let primera = (0..ahora.alto).find(|y| distinta(*y))?;
    let ultima = (primera..ahora.alto).rev().find(|y| distinta(*y)).unwrap_or(primera);
    Some((primera, ultima + 1))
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
pub fn principal(o: Opciones) -> i32 {
    crate::plataforma::registrar_fallos();
    if let Some(ruta) = &o.png {
        return solo_png(&o, ruta);
    }
    let mut pantalla = match Pantalla::abrir(o.fb.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            registrar(&format!("no se pudo abrir la pantalla: {e}"));
            return 2;
        }
    };
    registrar(&format!("pantalla: {} · camino: {}", pantalla.descripcion(), pantalla.camino()));
    let mut entradas = tactil::abrir_todos();
    for d in &entradas {
        registrar(&format!("entrada: {}", d.descripcion()));
    }
    if o.info {
        return 0;
    }

    let mut giro = o.giro;
    let (lw, lh) = giro.logico(pantalla.ancho, pantalla.alto);
    if o.prueba_pantalla {
        let mut l = Lienzo::nuevo(lw, lh);
        patron(&mut l);
        let _ = pantalla.encender(true);
        if let Err(e) = pantalla.mostrar(&l, giro, None) {
            registrar(&format!("no se pudo mostrar: {e}"));
            return 3;
        }
        registrar("barras de colores en pantalla");
        std::thread::sleep(Duration::from_secs_f64(o.segundos.unwrap_or(5.0)));
        return 0;
    }

    let puente = PuenteLinux::nuevo();
    let luz = PuenteLinux::nuevo();
    let mut os = OsApp::create_in(None, o.datos.clone());
    os.equipo = Equipo::con_puente(Box::new(puente));
    // Sin Android no hay servicio de sonido: Música avanza en silencio por ahora.
    os.music.audio_off = true;
    if let Some(id) = o.abrir {
        os.phase = Phase::Desktop;
        os.open_app(id);
    }

    let mut motor = Motor::nuevo(lw, lh, o.densidad);
    let mut traductor = Traductor::nuevo((pantalla.ancho as f32, pantalla.alto as f32), giro, o.densidad);
    let mut previo = Lienzo::nuevo(lw, lh);
    let mut primero = true;
    let inicio = Instant::now();
    let mut dormida = false;
    let (mut vol_mas, mut vol_menos) = (false, false);
    let mut ambos_desde: Option<Instant> = None;
    let mut espera = Duration::ZERO;
    let (mut t_pintar, mut t_mostrar, mut n_medidos) = (0.0f64, 0.0f64, 0u32);
    let mut ultimo_informe = Instant::now();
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

        // 2. Leer el panel y los botones.
        let mut avisos = Vec::new();
        for d in entradas.iter_mut() {
            d.leer(&mut avisos);
        }
        let mut eventos = Vec::new();
        let mut girar = false;
        for a in avisos {
            match a {
                Aviso::Dedo { .. } if !dormida => traductor.traducir(a, &mut eventos),
                Aviso::Dedo { .. } => {}
                Aviso::Tecla { codigo: tactil::KEY_POWER, pulsada: true } => {
                    // Botón de encendido: duerme o despierta la pantalla (y bloquea).
                    dormida = !dormida;
                    if dormida {
                        luz.luz(0.0);
                        os.phase = Phase::Lock;
                    } else {
                        luz.luz(os.settings.brightness.max(0.04));
                    }
                }
                Aviso::Tecla { codigo: tactil::KEY_VOLUMEUP, pulsada } => vol_mas = pulsada,
                Aviso::Tecla { codigo: tactil::KEY_VOLUMEDOWN, pulsada } => vol_menos = pulsada,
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
        if os.pedir_giro {
            os.pedir_giro = false;
            girar = true;
        }
        if girar {
            giro = giro.siguiente();
            let (w, h) = giro.logico(pantalla.ancho, pantalla.alto);
            motor.cambiar_tamano(w, h);
            previo = Lienzo::nuevo(w, h);
            traductor.giro = giro;
            pantalla.repintar_todo();
            primero = true;
        }

        if dormida {
            espera = Duration::from_millis(1000);
            continue;
        }

        // 4. Un fotograma: el sistema decide qué pintar y el dibujante pone los píxeles.
        let t0 = Instant::now();
        let pedida = motor.fotograma(&mut os, ahora, eventos);
        let t1 = Instant::now();
        let cambio = if primero { Some((0, motor.lienzo.alto)) } else { filas_cambiadas(&previo, &motor.lienzo) };
        if let Some(filas) = cambio {
            if let Err(e) = pantalla.mostrar(&motor.lienzo, giro, Some(filas)) {
                registrar(&format!("no se pudo mostrar: {e}"));
                return 3;
            }
            std::mem::swap(&mut previo, &mut motor.lienzo);
            // El lienzo de trabajo queda con la imagen vieja; el próximo fotograma lo repinta entero.
            primero = false;
        }
        let t2 = Instant::now();
        t_pintar += (t1 - t0).as_secs_f64();
        t_mostrar += (t2 - t1).as_secs_f64();
        n_medidos += 1;
        if ultimo_informe.elapsed() > Duration::from_secs(10) {
            registrar(&format!(
                "rendimiento: {} fotogramas · pintar {:.1} ms · mostrar {:.1} ms (promedio)",
                n_medidos,
                t_pintar * 1000.0 / n_medidos as f64,
                t_mostrar * 1000.0 / n_medidos as f64
            ));
            (t_pintar, t_mostrar, n_medidos) = (0.0, 0.0, 0);
            ultimo_informe = Instant::now();
        }
        if let Some(ruta) = capturar {
            // La imagen recién mostrada quedó en `previo`.
            match guardar_png(&previo, &ruta) {
                Ok(()) => registrar(&format!("captura guardada en {}", ruta.display())),
                Err(e) => registrar(&format!("no se pudo guardar la captura: {e}")),
            }
        }

        // 5. ¿Cuánto esperar? Lo que pida el sistema, sin pasar de 60 fotogramas por segundo.
        let gastado = t0.elapsed();
        let minimo = Duration::from_millis(16).saturating_sub(gastado);
        espera = pedida.max(minimo).min(Duration::from_secs(1));
    }
    luz.luz(os.settings.brightness.max(0.2));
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
    let mut motor = Motor::nuevo(o.tamano.0, o.tamano.1, o.densidad);
    let t0 = Instant::now();
    let n = 30;
    for i in 0..n {
        motor.fotograma(&mut os, i as f64 / 60.0, Vec::new());
    }
    let por_fotograma = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    match guardar_png(&motor.lienzo, ruta) {
        Ok(()) => {
            registrar(&format!("imagen guardada en {} ({:.1} ms por fotograma)", ruta.display(), por_fotograma));
            0
        }
        Err(e) => {
            registrar(&format!("no se pudo guardar la imagen: {e}"));
            1
        }
    }
}
