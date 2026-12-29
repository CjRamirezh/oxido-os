//! Capturas de las apps de ArtCraft (GridCraft, WordCraft, DeckCraft), pintadas con el dibujante
//! por software: el mismo que pone los píxeles en la tablet sin Android.
//!
//! No es una prueba: está marcada para no correr sola. Sirve para mirar cómo quedan las apps
//! sin tener la tablet a mano, y de aquí salen las tres capturas de estas apps que hay en
//! shots/ (las copia scripts/capturas.sh):
//!
//!   OXIDO_CAPTURAS=/una/carpeta cargo test --manifest-path con-artcraft/Cargo.toml \
//!       --lib capturas_de_artcraft -- --ignored

use crate::directo::Motor;
use crate::raster::Lienzo;
use crate::{AppId, OsApp, Phase};
use std::path::{Path, PathBuf};

const ANCHO: usize = 1280;
const ALTO: usize = 800;

struct Escena {
    os: OsApp,
    motor: Motor,
    reloj: f64,
}

impl Escena {
    fn con(app: AppId) -> Escena {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let datos = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("datos-de-prueba")
            .join(format!("artcraft-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&datos);
        let mut os = OsApp::create_in(None, datos);
        os.music.audio_off = true;
        os.phase = Phase::Desktop;
        os.open_app(app);
        Escena { os, motor: Motor::nuevo(ANCHO, ALTO, 1.0), reloj: 0.0 }
    }

    fn esperar(&mut self, segundos: f64) {
        for _ in 0..(segundos * 30.0).ceil() as usize {
            self.reloj += 1.0 / 30.0;
            self.motor.fotograma(&mut self.os, self.reloj, Vec::new());
        }
    }

    fn guardar(&mut self, carpeta: &Path, nombre: &str) {
        self.esperar(1.0);
        self.motor.dibujante.repintar_todo = true;
        self.esperar(0.04);
        let ruta = carpeta.join(format!("{nombre}.png"));
        guardar(&self.motor.lienzo, &ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
        println!("captura: {}", ruta.display());
    }
}

fn guardar(lienzo: &Lienzo, ruta: &Path) -> Result<(), String> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let rgb: Vec<u8> = lienzo.rgba().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let archivo = std::io::BufWriter::new(std::fs::File::create(ruta).map_err(|e| e.to_string())?);
    // Sin transparencia y con la compresión más fuerte: tres de estas van al repositorio.
    PngEncoder::new_with_quality(archivo, CompressionType::Best, FilterType::Adaptive)
        .write_image(&rgb, lienzo.ancho as u32, lienzo.alto as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())
}

#[test]
#[ignore = "no es una prueba: guarda capturas de las apps de ArtCraft para mirarlas"]
fn capturas_de_artcraft() {
    let carpeta = std::env::var_os("OXIDO_CAPTURAS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("capturas-artcraft"));
    std::fs::create_dir_all(&carpeta).unwrap();
    let c = carpeta.as_path();

    // Con OXIDO_MIRAR=<archivo> se captura solo ese archivo, abierto en la app que le toca.
    if let Some(archivo) = std::env::var_os("OXIDO_MIRAR").map(PathBuf::from) {
        let app = crate::app_que_abre(&archivo.to_string_lossy()).expect("ninguna app abre ese tipo de archivo");
        let mut e = Escena::con(app);
        match app {
            AppId::Grid => e.os.grid.abrir(&archivo).unwrap(),
            AppId::Word => e.os.word.abrir(&archivo).unwrap(),
            AppId::Deck => e.os.deck.abrir(&archivo).unwrap(),
            _ => panic!("para eso están las capturas de PDFCraft"),
        }
        e.guardar(c, "mirar");
        return;
    }

    let mut e = Escena::con(AppId::Grid);
    e.guardar(c, "gridcraft-biblioteca");
    let libro = e.os.grid.docs_dir.join("Presupuesto de ejemplo.xlsx");
    e.os.grid.abrir(&libro).unwrap();
    e.os.grid.elegir(9, 1);
    e.guardar(c, "gridcraft");

    let mut e = Escena::con(AppId::Word);
    e.guardar(c, "wordcraft-biblioteca");
    let doc = e.os.word.docs_dir.join("Bienvenida a WordCraft.docx");
    e.os.word.abrir(&doc).unwrap();
    e.guardar(c, "wordcraft");
    e.os.word.panel = crate::wordapp::Panel::Esquema;
    e.guardar(c, "wordcraft-esquema");

    let mut e = Escena::con(AppId::Deck);
    e.guardar(c, "deckcraft-biblioteca");
    let pres = e.os.deck.docs_dir.join("Bienvenida a DeckCraft.pptx");
    e.os.deck.abrir(&pres).unwrap();
    e.guardar(c, "deckcraft");
    e.os.deck.actual = 4;
    e.guardar(c, "deckcraft-grafico");
    e.os.deck.presentar();
    e.guardar(c, "deckcraft-presentando");

    // El escritorio con las apps nuevas.
    let mut e = Escena::con(AppId::Grid);
    e.os.current = None;
    e.guardar(c, "escritorio");
}

/// Barrido de resistencia: abre con cada app todos los archivos de una carpeta y dibuja algo de
/// cada uno. Un archivo puede rechazarse con un error (uno dañado, un formato a medias), pero
/// ninguno debe botar el programa ni dejarlo pegado.
///
///   OXIDO_BARRIDO=/carpeta/con/archivos cargo test --manifest-path con-artcraft/Cargo.toml \
///       --lib barrido_de_archivos -- --ignored --nocapture
#[test]
#[ignore = "no es una prueba fija: recorre los archivos de la carpeta que diga OXIDO_BARRIDO"]
fn barrido_de_archivos() {
    let Some(carpeta) = std::env::var_os("OXIDO_BARRIDO").map(PathBuf::from) else {
        println!("sin OXIDO_BARRIDO no hay nada que recorrer");
        return;
    };
    let mut archivos: Vec<PathBuf> = Vec::new();
    let mut por_ver = vec![carpeta];
    while let Some(c) = por_ver.pop() {
        for e in std::fs::read_dir(&c).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                por_ver.push(p);
            } else {
                archivos.push(p);
            }
        }
    }
    archivos.sort();
    let datos = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("datos-de-prueba").join(format!("barrido-{}", std::process::id()));
    let mut grid = crate::gridapp::GridState::new(datos.join("Documentos"));
    let mut word = crate::wordapp::WordState::new(datos.join("Documentos"), datos.join("Tipografías"));
    let mut deck = crate::deckapp::DeckState::new(datos.join("Documentos"), datos.join("Tipografías"));
    let (mut abiertos, mut rechazados, mut caidos, mut lentos) = (0, Vec::new(), Vec::new(), Vec::new());
    for a in &archivos {
        let nombre = a.file_name().unwrap().to_string_lossy().into_owned();
        let partida = std::time::Instant::now();
        // Lo que no esté protegido dentro de las apps se nota aquí como una caída.
        let hecho = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Option<Result<String, String>> {
            if crate::artcraft::es_de_tipo(a, crate::gridapp::TIPOS) {
                Some(grid.abrir(a).map(|_| {
                    let mut celdas = 0;
                    for (i, _) in grid.hojas() {
                        let _ = grid.activar_hoja(i);
                        for f in 0..60 {
                            for c in 0..20 {
                                celdas += usize::from(!grid.texto(f, c).is_empty());
                            }
                        }
                    }
                    format!("{} hojas, {celdas} celdas con algo", grid.hojas().len())
                }))
            } else if crate::artcraft::es_de_tipo(a, crate::wordapp::TIPOS) {
                Some(word.abrir(a).and_then(|_| {
                    let paginas = word.doc.as_ref().map(|d| d.paginas()).unwrap_or(0);
                    let (tinta, _) = word.tinta_de_pagina(0, 1.0).ok_or("la primera página no se pudo dibujar")?;
                    Ok(format!("{paginas} páginas, {tinta} píxeles de tinta en la primera"))
                }))
            } else if crate::artcraft::es_de_tipo(a, crate::deckapp::TIPOS) {
                Some(deck.abrir(a).and_then(|_| {
                    let n = deck.doc.as_ref().map(|d| d.diapositivas()).unwrap_or(0);
                    let mut dibujadas = 0;
                    for i in 0..n {
                        dibujadas += usize::from(deck.tinta_de_diapositiva(i, 320).is_some());
                    }
                    deck.tinta_de_diapositiva(0, 1280).ok_or("la primera diapositiva no se pudo dibujar")?;
                    if dibujadas != n {
                        return Err(format!("solo se dibujaron {dibujadas} de {n} diapositivas"));
                    }
                    Ok(format!("{n} diapositivas"))
                }))
            } else {
                None
            }
        }));
        let tardo = partida.elapsed().as_secs_f64();
        match hecho {
            Ok(None) => continue,
            Ok(Some(Ok(que))) => {
                abiertos += 1;
                println!("bien      {tardo:6.2} s  {nombre}: {que}");
            }
            Ok(Some(Err(e))) => {
                println!("rechazado {tardo:6.2} s  {nombre}: {e}");
                rechazados.push(nombre.clone());
            }
            Err(_) => {
                println!("CAÍDA     {tardo:6.2} s  {nombre}");
                caidos.push(nombre.clone());
            }
        }
        if tardo > 5.0 {
            lentos.push(format!("{nombre} ({tardo:.1} s)"));
        }
    }
    println!("\n{abiertos} abiertos · {} rechazados · {} caídas · {} de más de 5 s", rechazados.len(), caidos.len(), lentos.len());
    println!("rechazados: {rechazados:?}");
    println!("lentos: {lentos:?}");
    assert!(caidos.is_empty(), "archivos que botaron el programa: {caidos:?}");
}
