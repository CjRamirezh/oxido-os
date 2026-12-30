//! Genera las capturas de `shots/`: cada pantalla del sistema recién instalado, pintada con el
//! dibujante por software (el mismo que pone los píxeles en la tablet sin Android) y con el
//! perfil del equipo de referencia.
//!
//! No es una prueba: está marcada para no correr sola. La corre `scripts/capturas.sh`, que
//! además deja el reloj fijo para que las imágenes salgan iguales cada vez.

use crate::directo::pantalla::Giro;
use crate::directo::tactil::{Aviso, Fase};
use crate::directo::{Motor, Traductor};
use crate::raster::Lienzo;
use crate::{AppId, OsApp, Phase};
use egui::{Event, Key, Modifiers};
use std::path::{Path, PathBuf};

/// Las capturas van a 1280×800: los puntos de la tablet en horizontal, uno por píxel.
const ANCHO: usize = 1280;
const ALTO: usize = 800;
const DENSIDAD: f32 = 1.0;

/// Un sistema recién instalado, con su dibujante y un dedo para tocarlo.
struct Escena {
    os: OsApp,
    motor: Motor,
    dedo: Traductor,
    reloj: f64,
}

impl Escena {
    /// Parte en el escritorio, con los datos de fábrica (una carpeta nueva cada vez).
    fn nueva() -> Escena {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let datos = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("datos-de-prueba")
            .join(format!("capturas-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&datos);
        let mut os = OsApp::create_in(None, datos);
        os.music.audio_off = true;
        os.phase = Phase::Desktop;
        Escena { os, motor: Motor::nuevo(ANCHO, ALTO, DENSIDAD), dedo: Traductor::nuevo((ANCHO as f32, ALTO as f32), Giro::Normal, DENSIDAD), reloj: 0.0 }
    }

    /// Con una app abierta.
    fn con(app: AppId) -> Escena {
        let mut e = Escena::nueva();
        e.os.open_app(app);
        e
    }

    fn fotograma(&mut self, eventos: Vec<Event>) {
        self.reloj += 1.0 / 30.0;
        self.motor.fotograma(&mut self.os, self.reloj, eventos);
    }

    /// Deja pasar el tiempo (las animaciones terminan, el Monitor junta historia).
    fn esperar(&mut self, segundos: f64) {
        for _ in 0..(segundos * 30.0).ceil() as usize {
            self.fotograma(Vec::new());
        }
    }

    fn aviso_del_dedo(&mut self, fase: Fase, x: f32, y: f32) {
        let mut eventos = Vec::new();
        self.dedo.traducir(Aviso::Dedo { id: 0, fase, x: x / ANCHO as f32, y: y / ALTO as f32 }, &mut eventos);
        self.fotograma(eventos);
    }

    /// Un trazo del dedo por esos puntos (en puntos de pantalla).
    fn trazo(&mut self, puntos: &[(f32, f32)]) {
        let (primero, ultimo) = (puntos[0], puntos[puntos.len() - 1]);
        self.aviso_del_dedo(Fase::Toca, primero.0, primero.1);
        for &(x, y) in &puntos[1..] {
            self.aviso_del_dedo(Fase::Mueve, x, y);
        }
        self.aviso_del_dedo(Fase::Suelta, ultimo.0, ultimo.1);
        self.esperar(0.1);
    }

    /// Texto escrito como con un teclado.
    fn escribir(&mut self, texto: &str) {
        self.fotograma(vec![Event::Text(texto.to_string())]);
    }

    fn intro(&mut self) {
        let tecla = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        self.fotograma(vec![tecla(true)]);
        self.fotograma(vec![tecla(false)]);
    }

    /// Pinta la pantalla entera desde cero y la guarda.
    fn guardar(&mut self, carpeta: &Path, nombre: &str) {
        self.esperar(1.0);
        self.motor.dibujante.repintar_todo = true;
        self.fotograma(Vec::new());
        let ruta = carpeta.join(format!("{nombre}.png"));
        guardar(&self.motor.lienzo, &ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
        println!("captura: {}", ruta.display());
    }
}

/// Guarda la imagen como PNG sin transparencia y con la compresión más fuerte: van al repositorio.
fn guardar(lienzo: &Lienzo, ruta: &Path) -> Result<(), String> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let rgb: Vec<u8> = lienzo.rgba().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let archivo = std::io::BufWriter::new(std::fs::File::create(ruta).map_err(|e| e.to_string())?);
    PngEncoder::new_with_quality(archivo, CompressionType::Best, FilterType::Adaptive)
        .write_image(&rgb, lienzo.ancho as u32, lienzo.alto as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())
}

/// Una curva suave entre dos alturas, para los trazos de la app Dibujo.
fn onda(x0: f32, x1: f32, y: f32, alto: f32, vueltas: f32) -> Vec<(f32, f32)> {
    (0..=60)
        .map(|i| {
            let t = i as f32 / 60.0;
            (x0 + (x1 - x0) * t, y + alto * (t * vueltas * std::f32::consts::TAU).sin())
        })
        .collect()
}

#[test]
#[ignore = "no es una prueba: rehace las capturas de shots/ (scripts/capturas.sh)"]
fn genera_las_capturas() {
    let carpeta = std::env::var_os("OXIDO_CAPTURAS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("shots"));
    std::fs::create_dir_all(&carpeta).unwrap();
    let c = carpeta.as_path();

    // El sistema.
    let mut e = Escena::nueva();
    e.os.phase = Phase::Lock;
    e.guardar(c, "bloqueo");

    // Bloqueada con PIN, a medio escribirlo y después de un error.
    let mut e = Escena::nueva();
    e.os.bloqueo.poner("2468").unwrap();
    e.os.phase = Phase::Lock;
    e.esperar(0.2);
    e.intro();
    e.escribir("1357");
    e.intro();
    e.escribir("24");
    e.guardar(c, "pin");

    let mut e = Escena::con(AppId::Settings);
    e.os.settings.page = 4;
    e.guardar(c, "seguridad");

    // El Wi-Fi, en un equipo que lo maneja: conectado a una red, con otras al alcance.
    let mut e = Escena::con(AppId::Settings);
    e.os.equipo = crate::plataforma::Equipo::con_puente(Box::new(crate::tests::KernelDePrueba));
    e.os.settings.wifi_directo = true;
    e.os.wifi.disponible = true;
    e.os.wifi.ultima_busqueda = f64::MAX;
    e.os.wifi.vista = {
        use crate::wifi::{Conexion, Encendido, Enlace, RedVista, Seguridad, Vista};
        let red = |nombre: &str, barras, seguridad, guardada, enlace| RedVista { nombre: nombre.into(), barras, seguridad, guardada, enlace, aviso: None };
        let redes = vec![
            red("Casa", 4, Seguridad::Wpa2, true, Enlace::Conectada),
            red("Taller", 3, Seguridad::Wpa2, true, Enlace::Suelta),
            red("Biblioteca", 2, Seguridad::Abierta, false, Enlace::Suelta),
            red("Oficina del frente", 1, Seguridad::Empresa, false, Enlace::Suelta),
        ];
        let conexion = Conexion {
            nombre: "Casa".into(),
            ip: "192.168.1.23".parse().unwrap(),
            mascara: "255.255.255.0".parse().unwrap(),
            puerta: "192.168.1.1".parse().ok(),
            dns: vec![],
            senal: Some(-52),
            velocidad: Some(433.0),
            frecuencia: 5540,
        };
        Vista { encendido: Encendido::Listo, redes, conexion: Some(conexion), ..Default::default() }
    };
    e.guardar(c, "wifi");

    // El Bluetooth, en un equipo que lo maneja: un audífono sonando y otros aparatos cerca.
    let mut e = Escena::con(AppId::Settings);
    e.os.equipo = crate::plataforma::Equipo::con_puente(Box::new(crate::tests::KernelDePrueba));
    e.os.settings.bluetooth = true;
    e.os.bluetooth.disponible = true;
    e.os.bluetooth.vista = {
        use crate::bluetooth::{Aparato, Direccion, Encendido, Enlace, Vista};
        let aparato = |n: u8, nombre: &str, clase, guardado, enlace| Aparato { direccion: Direccion([n; 6]), nombre: nombre.into(), clase, guardado, enlace, aviso: None };
        let aparatos = vec![aparato(1, "Audífonos de estudio", 0x240404, true, Enlace::Sonido), aparato(2, "Parlante de la cocina", 0x240414, true, Enlace::Suelto), aparato(3, "Parlante portátil", 0x240414, false, Enlace::Suelto)];
        Vista { encendido: Encendido::Listo, aparatos, ..Default::default() }
    };
    e.guardar(c, "bluetooth");

    Escena::nueva().guardar(c, "escritorio");

    let mut e = Escena::nueva();
    e.os.quick_panel = true;
    e.guardar(c, "panel-rapido");

    // Las apps, como quedan al abrirlas por primera vez.
    for (app, nombre) in [
        (AppId::Notes, "notas"),
        (AppId::Calc, "calculadora"),
        (AppId::Files, "archivos"),
        (AppId::Guide, "guia"),
        (AppId::Music, "musica"),
        (AppId::Store, "gestor"),
    ] {
        Escena::con(app).guardar(c, nombre);
    }

    // Videos: la lista, y el video de ejemplo detenido en un momento fijo. Para lo segundo hace
    // falta con qué decodificar (en el PC, el programa ffmpeg): sin eso, esa captura no se rehace.
    let mut e = Escena::con(AppId::Video);
    // (La miniatura la saca otro hilo: se espera a que llegue, si hay con qué decodificar.)
    let partida = std::time::Instant::now();
    while crate::video::hay_decodificador() && !e.os.video.con_miniatura("Óxido OS - Video de ejemplo") && partida.elapsed() < std::time::Duration::from_secs(20) {
        e.fotograma(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    e.guardar(c, "videos");
    let ejemplo = e.os.video.dir.join("Óxido OS - Video de ejemplo.mp4");
    if crate::video::hay_decodificador() && e.os.video_abrir(&ejemplo, e.reloj).is_ok() {
        let _ = e.os.video_pedir("pausa", None, e.reloj);
        let _ = e.os.video_pedir("saltar", Some(3.4), e.reloj);
        let partida = std::time::Instant::now();
        while !e.os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some_and(|c| (c.pts - 3_400_000).abs() < 20_000)) {
            assert!(partida.elapsed() < std::time::Duration::from_secs(30), "el video de ejemplo no llegó a mostrarse");
            e.fotograma(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        e.guardar(c, "video");
    } else {
        println!("(sin con qué decodificar video: la captura «video» no se rehace)");
    }

    // Fotos: la cuadrícula con sus miniaturas (las saca otro hilo: se espera a que lleguen) y
    // una de las imágenes de ejemplo en grande.
    let mut e = Escena::con(AppId::Photos);
    let partida = std::time::Instant::now();
    while !(e.os.fotos.con_miniatura("Óxido OS - Atardecer") && e.os.fotos.con_miniatura("Óxido OS - Océano")) && partida.elapsed() < std::time::Duration::from_secs(20) {
        e.fotograma(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    e.guardar(c, "fotos");
    e.os.fotos.abrir(0);
    let partida = std::time::Instant::now();
    while e.os.fotos.a_la_vista().is_none() && partida.elapsed() < std::time::Duration::from_secs(20) {
        e.fotograma(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    e.guardar(c, "foto");

    // Ajustes, en «Acerca de la tablet»: lo que dice el perfil del equipo.
    let mut e = Escena::con(AppId::Settings);
    e.os.settings.page = 5;
    e.guardar(c, "ajustes");

    // Monitor, con unos segundos de historia en el gráfico.
    let mut e = Escena::con(AppId::Monitor);
    e.esperar(14.0);
    e.guardar(c, "monitor");

    // Dibujo, con tres trazos hechos con el dedo.
    let mut e = Escena::con(AppId::Paint);
    e.esperar(0.5);
    e.trazo(&onda(260.0, 1020.0, 330.0, 70.0, 2.0));
    e.trazo(&onda(260.0, 1020.0, 450.0, 50.0, 3.0));
    e.trazo(&onda(260.0, 1020.0, 560.0, 30.0, 5.0));
    e.guardar(c, "dibujo");

    // La terminal con el teclado en pantalla, a medio escribir una orden.
    let mut e = Escena::con(AppId::Terminal);
    e.esperar(0.5);
    e.escribir("ayuda");
    e.guardar(c, "teclado");

    // La terminal a pantalla completa (teclado en pantalla desactivado), tras preguntar por el equipo.
    let mut e = Escena::con(AppId::Terminal);
    e.os.kb.enabled = false;
    e.esperar(0.5);
    e.escribir("neofetch");
    e.intro();
    e.guardar(c, "terminal");
}
