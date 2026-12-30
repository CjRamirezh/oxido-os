//! Pruebas del reproductor de video: el lector de MP4, la cola de imágenes y el reloj.

use crate::video::mp4::{self, Codec};
use crate::video::{Colores, Cuadro, Decodificador, Recogida, Reloj, Reproductor};
use std::io::Cursor;
use std::time::{Duration, Instant};

/// Un video de dos segundos hecho con ffmpeg: 160×96 a 24 cuadros por segundo, H.264 con
/// imágenes fuera de orden (cuadros B) y una imagen clave cada 12; con sonido AAC.
pub const PRUEBA: &[u8] = include_bytes!("video/prueba/prueba.mp4");

/// Otro, donde el sonido dura más que la imagen: un segundo de imagen y dos de sonido.
pub const SONIDO_LARGO: &[u8] = include_bytes!("video/prueba/sonido-largo.mp4");

fn carpeta() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("oxido-video-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn archivo_de_prueba() -> std::path::PathBuf {
    let ruta = carpeta().join("prueba.mp4");
    std::fs::write(&ruta, PRUEBA).unwrap();
    ruta
}

#[test]
fn el_lector_de_mp4_encuentra_las_imagenes_y_sus_tiempos() {
    let v = mp4::leer(&mut Cursor::new(PRUEBA)).unwrap();
    assert!(v.con_sonido);
    assert!((v.duracion - 2.0).abs() < 0.05, "dura {}", v.duracion);
    let p = v.video.expect("trae video");
    assert_eq!((p.codec, p.ancho, p.alto, p.giro), (Codec::H264, 160, 96, 0));
    assert_eq!(p.muestras.len(), 48);
    assert!((p.segundos_por_cuadro() - 1.0 / 24.0).abs() < 1e-4);
    // Las claves, cada 12; la primera se muestra en el momento cero.
    let claves: Vec<usize> = p.muestras.iter().enumerate().filter(|(_, m)| m.clave).map(|(i, _)| i).collect();
    assert_eq!(claves, [0, 12, 24, 36]);
    assert_eq!(p.muestras[0].pts, 0);
    // Vienen en orden de decodificación, que no es el de mostrarlas: la segunda se ve después
    // que la tercera.
    assert!(p.muestras[1].pts > p.muestras[2].pts);
    assert!(p.muestras.windows(2).all(|w| w[1].dts > w[0].dts), "se decodifican en orden");
    // Ordenadas por el momento en que se ven, van de a un cuadro, sin huecos ni repetidas.
    let mut momentos: Vec<i64> = p.muestras.iter().map(|m| m.pts).collect();
    momentos.sort_unstable();
    for (i, t) in momentos.iter().enumerate() {
        assert_eq!(*t, i as i64 * 1_000_000 / 24, "cuadro {i}");
    }
    // Para llegar a un momento hay que partir de la clave anterior.
    assert_eq!(p.clave_para(0), 0);
    assert_eq!(p.clave_para(490_000), 0);
    assert_eq!(p.clave_para(510_000), 12);
    assert_eq!(p.clave_para(99_000_000), 36);
}

#[test]
fn cada_imagen_sale_con_sus_marcas_y_las_claves_con_los_datos_del_video() {
    let p = mp4::leer(&mut Cursor::new(PRUEBA)).unwrap().video.unwrap();
    let mut datos = Vec::new();
    // Los tipos de trozo de una imagen (H.264): 7 y 8 son los datos generales, 5 una imagen
    // clave, 1 una corriente, 6 información aparte.
    let tipos = |d: &[u8]| -> Vec<u8> {
        let mut t = Vec::new();
        let mut i = 0;
        while i + 4 < d.len() {
            if d[i..i + 4] == [0, 0, 0, 1] {
                t.push(d[i + 4] & 31);
                i += 4;
            } else {
                i += 1;
            }
        }
        t
    };
    p.leer_muestra(&mut Cursor::new(PRUEBA), 0, &mut datos).unwrap();
    let t = tipos(&datos);
    assert_eq!(t[..2], [7, 8], "la clave parte con los datos generales: {t:?}");
    assert!(t.contains(&5), "{t:?}");
    p.leer_muestra(&mut Cursor::new(PRUEBA), 1, &mut datos).unwrap();
    let t = tipos(&datos);
    assert!(t.contains(&1) && !t.contains(&7) && !t.contains(&5), "{t:?}");
    assert_eq!(datos[..4], [0, 0, 0, 1]);
    assert!(p.leer_muestra(&mut Cursor::new(PRUEBA), 48, &mut datos).is_err());
}

#[test]
fn un_archivo_roto_o_ajeno_se_rechaza_sin_caerse() {
    assert!(mp4::leer(&mut Cursor::new(&b"esto no es un video"[..])).unwrap_err().contains("no es un archivo MP4"));
    assert!(mp4::leer(&mut Cursor::new(&[][..])).is_err());
    // Cortado antes de sus tablas (así queda un archivo cuya copia se interrumpió).
    let cortado = &PRUEBA[..PRUEBA.len() / 2];
    assert!(mp4::leer(&mut Cursor::new(cortado)).unwrap_err().contains("incompleto"));
    // Con cualquier byte cambiado no se cae: o lo lee, o dice por qué no.
    let mut semilla = 0x1234_5678u32;
    for _ in 0..3000 {
        let mut copia = PRUEBA.to_vec();
        for _ in 0..3 {
            semilla = semilla.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // Las tablas van al final del archivo: ahí se concentran los cambios.
            let desde = copia.len() - 6000;
            let donde = desde + (semilla >> 8) as usize % (copia.len() - desde);
            copia[donde] = (semilla >> 24) as u8;
        }
        if let Ok(v) = mp4::leer(&mut Cursor::new(&copia[..])) {
            if let Some(p) = v.video {
                let mut datos = Vec::new();
                for i in 0..p.muestras.len().min(60) {
                    let _ = p.leer_muestra(&mut Cursor::new(&copia[..]), i, &mut datos);
                }
                let _ = (p.segundos_por_cuadro(), p.clave_para(1_000_000));
            }
        }
    }
}

/// Un decodificador de mentira: por cada imagen comprimida entrega una de un solo tono, en el
/// orden en que se muestran (retiene dos, como uno de verdad con cuadros fuera de orden).
pub struct DeMentira {
    retenidas: std::collections::BTreeSet<i64>,
    fin: bool,
    pub conserva_el_momento: bool,
}

impl DeMentira {
    pub fn nuevo() -> Self {
        DeMentira { retenidas: Default::default(), fin: false, conserva_el_momento: true }
    }
}

impl Decodificador for DeMentira {
    fn entregar(&mut self, datos: &[u8], pts: i64) -> Result<bool, String> {
        assert_eq!(datos[..4], [0, 0, 0, 1], "llega con sus marcas");
        if self.retenidas.len() >= 6 {
            return Ok(false);
        }
        self.retenidas.insert(pts);
        Ok(true)
    }
    fn terminar(&mut self) -> Result<(), String> {
        self.fin = true;
        Ok(())
    }
    fn recoger(&mut self, destino: &mut Cuadro, _espera: Duration) -> Result<Recogida, String> {
        if self.retenidas.len() > 2 || (self.fin && !self.retenidas.is_empty()) {
            let pts = self.retenidas.pop_first().unwrap();
            destino.preparar(160, 96, 160);
            // El brillo dice qué cuadro es (de a un cuadro por nivel).
            let nivel = 16 + (pts * 24 / 1_000_000) as u8 * 2;
            destino.brillo.fill(nivel);
            destino.color.fill(128);
            return Ok(Recogida::Imagen(self.conserva_el_momento.then_some(pts)));
        }
        Ok(if self.fin { Recogida::Fin } else { Recogida::Nada })
    }
}

/// La fábrica del decodificador de mentira, para las pruebas de la app.
pub fn de_mentira() -> crate::video::Fabrica {
    Box::new(|_| Ok(Box::new(DeMentira::nuevo()) as Box<dyn Decodificador>))
}

fn esperar(mut que: impl FnMut() -> bool) {
    let partida = Instant::now();
    while !que() {
        assert!(partida.elapsed() < Duration::from_secs(5), "no pasó lo que se esperaba");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Mira el video de punta a punta, avanzando el reloj de a un cuadro, y anota qué imagen se ve.
fn mirar_entero(r: &Reproductor) -> Vec<i64> {
    let mut vistos = Vec::new();
    let mut reloj = 0.0;
    let partida = Instant::now();
    while !r.termino() {
        assert!(partida.elapsed() < Duration::from_secs(10), "se quedó esperando una imagen: van {} y el reloj en {reloj}", vistos.len());
        let t = r.turno(reloj);
        match t.cuadro {
            Some(c) => {
                vistos.push(c.pts);
                r.devolver(c);
                // Un pelo después del momento de la siguiente (sumar de a 1/24 se queda corto).
                reloj = vistos.len() as f64 / 24.0 + 0.001;
            }
            // Todavía no está decodificada la que toca: se espera, sin que corra el reloj.
            None => std::thread::sleep(Duration::from_millis(1)),
        }
        assert!(reloj < 5.0);
    }
    vistos
}

#[test]
fn el_reproductor_entrega_cada_imagen_a_su_hora_y_en_orden() {
    for conserva in [true, false] {
        let r = Reproductor::abrir_con(
            &archivo_de_prueba(),
            Box::new(move |_| {
                let mut d = DeMentira::nuevo();
                d.conserva_el_momento = conserva;
                Ok(Box::new(d) as Box<dyn Decodificador>)
            }),
        )
        .unwrap();
        assert_eq!((r.datos.ancho, r.datos.alto, r.datos.con_sonido), (160, 96, true));
        assert!((r.datos.cuadros_por_segundo - 24.0).abs() < 0.01);
        assert!((r.datos.duracion - 2.0).abs() < 0.05);
        let vistos = mirar_entero(&r);
        assert_eq!(vistos.len(), 48, "las 48, sin saltarse ninguna");
        assert!(vistos.windows(2).all(|w| w[1] > w[0]), "en el orden en que se muestran");
        assert_eq!(r.cuenta(), (48, 0));
    }
}

#[test]
fn el_reproductor_salta_a_otro_momento_y_se_salta_lo_atrasado() {
    let r = Reproductor::abrir_con(&archivo_de_prueba(), Box::new(|_| Ok(Box::new(DeMentira::nuevo()) as Box<dyn Decodificador>))).unwrap();
    // Sin que corra el reloj, decodifica unas pocas por adelantado y se detiene ahí.
    esperar(|| r.turno(-1.0).falta.is_some());
    std::thread::sleep(Duration::from_millis(80));
    assert!(r.cuenta().0 <= 6, "no se adelanta de más: {:?}", r.cuenta());
    // Salto a 1,3 s: decodifica desde la clave anterior (1,0 s), pero lo primero que entrega es
    // lo que se ve en 1,3 s.
    r.saltar(1.3);
    let mut primera = None;
    esperar(|| {
        primera = primera.take().or_else(|| r.primera());
        primera.is_some()
    });
    let pts = primera.unwrap().pts;
    assert!((pts - 1_300_000).abs() <= 1_000_000 / 48, "la primera tras el salto está en {pts}");
    // Si el reloj se adelanta un cuarto de segundo, se muestra la más reciente de las que hay
    // decodificadas, y las de entremedio se saltan.
    esperar(|| r.turno(-1.0).falta.is_some());
    std::thread::sleep(Duration::from_millis(80));
    let t = r.turno(1.55);
    let c = t.cuadro.expect("hay una para ese momento");
    assert!(c.pts <= 1_550_000 && c.pts > 1_400_000, "{}", c.pts);
    assert!(r.cuenta().1 >= 2, "se saltaron las atrasadas: {:?}", r.cuenta());
    // Y un salto al final termina.
    r.saltar(1.99);
    esperar(|| {
        let _ = r.turno(10.0);
        r.termino()
    });
}

#[test]
fn un_decodificador_que_falla_deja_el_motivo_y_no_bota_nada() {
    let r = Reproductor::abrir_con(&archivo_de_prueba(), Box::new(|_| Err("no hay chip".into()))).unwrap();
    esperar(|| r.termino());
    assert_eq!(r.falla().as_deref(), Some("no hay chip"));
    // Un archivo que no es video no llega a abrir nada.
    let otro = carpeta().join("nota.mp4");
    std::fs::write(&otro, "hola").unwrap();
    assert!(Reproductor::abrir_con(&otro, Box::new(|_| Err("x".into()))).is_err());
}

#[test]
fn los_colores_salen_de_brillo_y_color() {
    // Blanco, negro y gris, en los dos juegos de números.
    for c in [Colores::DE_SIEMPRE, Colores::ALTA_DEFINICION] {
        assert_eq!(c.pixel(235, 128, 128), 0xFFFF_FFFF);
        assert_eq!(c.pixel(16, 128, 128), 0xFF00_0000);
        let gris = c.pixel(126, 128, 128).to_le_bytes();
        assert!(gris[0] == gris[1] && gris[1] == gris[2] && (127..=129).contains(&gris[0]), "{gris:?}");
    }
    // Rojo puro de la televisión de siempre: (81, 90, 240).
    let [r, g, b, a] = Colores::DE_SIEMPRE.pixel(81, 90, 240).to_le_bytes();
    assert!(r >= 253 && g <= 2 && b <= 2 && a == 255, "{r} {g} {b}");
    // Y el de alta definición: (63, 102, 240).
    let [r, g, b, _] = Colores::ALTA_DEFINICION.pixel(63, 102, 240).to_le_bytes();
    assert!(r >= 252 && g <= 3 && b <= 3, "{r} {g} {b}");
    assert_eq!(Colores::para(1280, 720), Colores::ALTA_DEFINICION);
    assert_eq!(Colores::para(720, 576), Colores::DE_SIEMPRE);
}

#[test]
fn el_reloj_sigue_al_sonido_sin_temblar() {
    let mut reloj = Reloj::default();
    // El sonido avisa por dónde va con hasta 20 ms de desorden; el reloj no hereda ese desorden.
    let mut anterior = reloj.leer(10.0, 100.0);
    let mut semilla = 7u32;
    for i in 1..200 {
        semilla = semilla.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let ahora = 100.0 + i as f64 / 60.0;
        let ruido = ((semilla >> 16) % 20) as f64 / 1000.0;
        let t = reloj.leer(10.0 + i as f64 / 60.0 - ruido, ahora);
        let paso = t - anterior;
        assert!((paso - 1.0 / 60.0).abs() < 0.003, "paso de {paso}");
        anterior = t;
    }
    assert!((anterior - (10.0 + 199.0 / 60.0)).abs() < 0.025);
    // Un salto de verdad (otra parte del video) sí se sigue de inmediato.
    let t = reloj.leer(60.0, 104.0);
    assert!((t - 60.0).abs() < 1e-9);
}

/// De punta a punta con un decodificador de verdad (el programa ffmpeg), si está instalado: las
/// imágenes que salen son las del video. Sin ffmpeg, la prueba no dice nada.
#[cfg(not(target_os = "android"))]
#[test]
fn con_ffmpeg_salen_las_imagenes_de_verdad() {
    if !crate::video::programa::disponible() {
        eprintln!("(sin ffmpeg: no se prueba la decodificación de verdad)");
        return;
    }
    let r = Reproductor::abrir(&archivo_de_prueba()).unwrap();
    let mut vistos = Vec::new();
    let mut reloj = 0.0;
    let mut del_medio = None;
    let partida = Instant::now();
    while !r.termino() {
        assert!(partida.elapsed() < Duration::from_secs(20), "tarda demasiado: {:?} {:?}", r.cuenta(), r.falla());
        match r.turno(reloj).cuadro {
            Some(c) => {
                assert!(c.completo());
                vistos.push(c.pts);
                reloj = vistos.len() as f64 / 24.0 + 0.001;
                if vistos.len() == 24 {
                    del_medio = Some(c);
                } else {
                    r.devolver(c);
                }
            }
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    assert_eq!(r.falla(), None);
    assert_eq!(vistos.len(), 48);
    assert!(vistos.windows(2).all(|w| w[1] > w[0]));
    // El video de prueba es la carta de ajuste de ffmpeg: tiene colores vivos y distintos.
    let c = del_medio.unwrap();
    assert_eq!((c.ancho, c.alto), (160, 96));
    let px = c.a_colores();
    let distintos: std::collections::HashSet<u32> = px.iter().map(|p| p & 0x00E0_E0E0).collect();
    assert!(distintos.len() > 12, "solo {} colores", distintos.len());
}

/// Pinta una imagen de video en un rectángulo de una pantalla de `ancho`×`alto` píxeles, con el
/// dibujante de Óxido OS, como lo pide la app: cuatro esquinas, cada una con su punto de la imagen.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn pintar_video(cuadro: Cuadro, (ancho, alto): (usize, usize), donde: egui::Rect, giro: u16) -> crate::raster::Lienzo {
    use egui::{epaint::Vertex, pos2, Color32, Mesh, Rect};
    let id = crate::videoapp::TEXTURA;
    let mut dibujante = crate::raster::Dibujante::nuevo();
    dibujante.poner_video(id, std::sync::Arc::new(cuadro));
    // Un fondo rojo debajo: lo que el video no tape se nota.
    let mut fondo = Mesh::default();
    fondo.add_colored_rect(Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(ancho as f32, alto as f32)), Color32::RED);
    let esquinas = [donde.left_top(), donde.right_top(), donde.right_bottom(), donde.left_bottom()];
    let de_la_imagen = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    let corrida = (4 - giro as usize / 90) % 4;
    let mut malla = Mesh::with_texture(id);
    for (i, e) in esquinas.iter().enumerate() {
        malla.vertices.push(Vertex { pos: *e, uv: de_la_imagen[(i + corrida) % 4], color: Color32::WHITE });
    }
    malla.indices.extend([0, 1, 2, 0, 2, 3]);
    let todo = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(ancho as f32, alto as f32));
    let primitivas: Vec<egui::ClippedPrimitive> = [fondo, malla].into_iter().map(|m| egui::ClippedPrimitive { clip_rect: todo, primitive: egui::epaint::Primitive::Mesh(m) }).collect();
    // El dibujante necesita la textura de «sin textura» de egui para el fondo liso: un punto blanco.
    let mut delta = egui::TexturesDelta::default();
    delta.set.entry(egui::TextureId::default()).or_default().push(egui::epaint::ImageDelta::full(egui::ColorImage::filled([1, 1], Color32::WHITE), egui::TextureOptions::NEAREST));
    dibujante.actualizar_texturas(&mut delta);
    let mut lienzo = crate::raster::Lienzo::nuevo(ancho, alto);
    dibujante.pintar(&mut lienzo, &primitivas, 1.0);
    lienzo
}

/// Una imagen de prueba: el brillo sube de izquierda a derecha y de arriba abajo, y cada cuarto
/// tiene su color.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn cuadro_de_colores(ancho: usize, alto: usize, paso: usize) -> Cuadro {
    let mut c = Cuadro::default();
    c.preparar(ancho, alto, paso);
    for y in 0..alto {
        for x in 0..ancho {
            c.brillo[y * c.paso + x] = (40 + x * 120 / ancho + y * 60 / alto) as u8;
        }
    }
    for y in 0..alto.div_ceil(2) {
        for x in (0..ancho).step_by(2) {
            let (derecha, abajo) = (x >= ancho / 2, y >= alto / 4);
            c.color[y * c.paso + x] = if derecha { 200 } else { 60 };
            c.color[y * c.paso + x + 1] = if abajo { 190 } else { 70 };
        }
    }
    c
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn el_dibujante_pinta_el_video_al_tamano_justo_agrandado_y_girado() {
    use egui::{pos2, vec2, Rect};
    // Las filas ocupan más que el ancho, como las del chip (que las alinea).
    let cuadro = cuadro_de_colores(96, 64, 128);
    let colores = cuadro.colores();
    // 1. Al tamaño justo: cada píxel es exactamente el punto de la imagen.
    let l = pintar_video(cuadro.clone(), (200, 150), Rect::from_min_size(pos2(40.0, 30.0), vec2(96.0, 64.0)), 0);
    for (x, y) in [(0, 0), (1, 0), (95, 0), (0, 63), (95, 63), (47, 31), (48, 32), (13, 57)] {
        assert_eq!(l.px[(30 + y) * 200 + 40 + x], cuadro.punto(x, y, &colores), "punto ({x}, {y})");
    }
    // Lo de afuera no se toca, y lo de adentro no deja ver el fondo.
    assert_eq!(l.pixel(39, 30), [255, 0, 0, 255]);
    assert_eq!(l.pixel(136, 94), [255, 0, 0, 255]);
    assert!((30..94).all(|y| (40..136).all(|x| l.pixel(x, y) != [255, 0, 0, 255])));

    // 2. Al doble: los puntos originales siguen ahí, y entre uno y otro el brillo va de a poco
    // (no a saltos de dos píxeles iguales).
    let l = pintar_video(cuadro.clone(), (260, 200), Rect::from_min_size(pos2(20.0, 20.0), vec2(192.0, 128.0)), 0);
    let verde = |x: usize, y: usize| l.pixel(20 + x, 20 + y)[1] as i32;
    let fila: Vec<i32> = (20..60).map(|x| verde(x, 40)).collect();
    assert!(fila.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] <= 2), "sube de a poco: {fila:?}");
    assert!(fila[39] - fila[0] > 15, "{fila:?}");
    // Y los cuatro cuartos conservan su color: arriba a la izquierda tira a verde, abajo a la derecha a morado.
    let [r, g, b, _] = l.pixel(20 + 40, 20 + 20);
    assert!(g > r && g > b, "arriba a la izquierda: {r} {g} {b}");
    let [r, g, b, _] = l.pixel(20 + 150, 20 + 100);
    assert!(r > g && b > g, "abajo a la derecha: {r} {g} {b}");
    assert!(l.px.iter().all(|p| p >> 24 == 255), "todo opaco");

    // 3. Girado: un cuarto de vuelta a la derecha lleva la esquina de arriba a la izquierda de la
    // imagen a la de arriba a la derecha de la pantalla.
    let esquina = |l: &crate::raster::Lienzo, donde: Rect, sx: f32, sy: f32| {
        let (x, y) = (donde.center().x + sx * (donde.width() / 2.0 - 3.0), donde.center().y + sy * (donde.height() / 2.0 - 3.0));
        l.px[y as usize * l.ancho + x as usize]
    };
    let de_la_imagen = |sx: i32, sy: i32| cuadro.punto(if sx < 0 { 2 } else { 93 }, if sy < 0 { 2 } else { 61 }, &colores);
    let parecidos = |a: u32, b: u32| a.to_le_bytes().iter().zip(b.to_le_bytes()).all(|(x, y)| (*x as i32 - y as i32).abs() <= 6);
    let acostada = Rect::from_min_size(pos2(10.0, 10.0), vec2(96.0, 64.0));
    let parada = Rect::from_min_size(pos2(10.0, 10.0), vec2(64.0, 96.0));
    // (giro, esquina de la pantalla) → esquina de la imagen que se ve ahí.
    for (giro, donde, casos) in [
        (0u16, acostada, [((-1.0, -1.0), (-1, -1)), ((1.0, -1.0), (1, -1)), ((1.0, 1.0), (1, 1)), ((-1.0, 1.0), (-1, 1))]),
        (90, parada, [((1.0, -1.0), (-1, -1)), ((1.0, 1.0), (1, -1)), ((-1.0, 1.0), (1, 1)), ((-1.0, -1.0), (-1, 1))]),
        (180, acostada, [((1.0, 1.0), (-1, -1)), ((-1.0, 1.0), (1, -1)), ((-1.0, -1.0), (1, 1)), ((1.0, -1.0), (-1, 1))]),
        (270, parada, [((-1.0, 1.0), (-1, -1)), ((-1.0, -1.0), (1, -1)), ((1.0, -1.0), (1, 1)), ((1.0, 1.0), (-1, 1))]),
    ] {
        let l = pintar_video(cuadro.clone(), (140, 140), donde, giro);
        for ((sx, sy), (ix, iy)) in casos {
            let (visto, esperado) = (esquina(&l, donde, sx, sy), de_la_imagen(ix, iy));
            assert!(parecidos(visto, esperado), "giro {giro}: en la esquina ({sx}, {sy}) se ve {visto:08x} y debía verse la ({ix}, {iy}) de la imagen, {esperado:08x}");
        }
    }
}

/// Una imagen que no trae la memoria que dicen sus medidas no llega a pintarse (y no bota nada).
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn una_imagen_de_video_incompleta_no_se_pinta() {
    use egui::{pos2, vec2, Rect};
    let mut cuadro = cuadro_de_colores(96, 64, 96);
    cuadro.color.truncate(100);
    assert!(!cuadro.completo());
    let l = pintar_video(cuadro, (120, 90), Rect::from_min_size(pos2(10.0, 10.0), vec2(96.0, 64.0)), 0);
    assert!(l.px.iter().all(|p| p.to_le_bytes() == [255, 0, 0, 255]), "queda el fondo");
    // Con un ancho impar, la hoja del color lleva un byte más por fila: se pide ese lugar.
    let mut impar = Cuadro::default();
    impar.preparar(33, 17, 33);
    assert!(impar.completo() && impar.paso == 34);
    let l = pintar_video(impar, (60, 40), Rect::from_min_size(pos2(5.0, 5.0), vec2(33.0, 17.0)), 0);
    assert_eq!(l.pixel(37, 21), [0, 0, 0, 255], "negro: brillo 16 y sin color");
}

/// El sistema entero, pintado como en la tablet: la app abre el video, el dibujante lo pone en
/// pantalla y los controles quedan encima.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn el_sistema_muestra_el_video_con_sus_controles_encima() {
    use crate::directo::Motor;
    use crate::{AppId, OsApp, Phase};
    let datos = carpeta();
    let mut os = OsApp::create_in(None, datos);
    os.music.audio_off = true;
    os.phase = Phase::Desktop;
    // (Sin un equipo de verdad, el brillo se imita oscureciendo el dibujo: a tope, no lo toca.)
    os.settings.brightness = 1.0;
    os.video.fabrica = Some(de_mentira);
    let ruta = os.video.dir.join("Paseo.mp4");
    std::fs::create_dir_all(&os.video.dir).unwrap();
    std::fs::write(&ruta, PRUEBA).unwrap();
    os.open_app(AppId::Video);
    let mut motor = Motor::nuevo(1280, 800, 1.0);
    let mut reloj = 0.0;
    motor.fotograma(&mut os, reloj, Vec::new());
    os.video_abrir(&ruta, reloj).unwrap();
    // Corre hasta que haya una imagen pasada la mitad del primer segundo.
    let partida = Instant::now();
    while !os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some_and(|c| c.pts > 300_000)) {
        assert!(partida.elapsed() < Duration::from_secs(10));
        reloj += 1.0 / 60.0;
        motor.fotograma(&mut os, reloj, Vec::new());
        std::thread::sleep(Duration::from_millis(1));
    }
    // El decodificador de mentira entrega cada imagen de un gris que dice cuál es.
    let a = os.video.abierto.as_ref().unwrap();
    let cuadro = a.a_la_vista().unwrap();
    let gris = cuadro.punto(0, 0, &cuadro.colores());
    // La app ocupa de la barra de arriba (30) y su título (46) hasta la barra de abajo (48): el
    // video, de 160×96, entra agrandado y centrado. Lejos de los controles se ve su gris.
    let l = &motor.lienzo;
    for (x, y) in [(300, 200), (980, 200), (300, 560), (980, 560), (640, 250)] {
        assert_eq!(l.px[y * 1280 + x], gris, "en ({x}, {y})");
    }
    // A los lados de la imagen queda negro, y al centro está el botón de pausa (no el gris).
    assert_eq!(l.pixel(40, 400), [0, 0, 0, 255]);
    assert_ne!(l.px[(76 + 676 / 2) * 1280 + 640 - 30], gris, "el botón del centro va encima del video");
    // Con otra imagen, la pantalla cambia sola (el dibujante nota que la imagen es otra).
    let antes = cuadro.serie;
    let partida = Instant::now();
    while os.video.abierto.as_ref().unwrap().a_la_vista().unwrap().serie == antes {
        assert!(partida.elapsed() < Duration::from_secs(10));
        reloj += 1.0 / 60.0;
        motor.fotograma(&mut os, reloj, Vec::new());
        std::thread::sleep(Duration::from_millis(1));
    }
    let cuadro = os.video.abierto.as_ref().unwrap().a_la_vista().unwrap();
    assert_eq!(motor.lienzo.px[200 * 1280 + 300], cuadro.punto(0, 0, &cuadro.colores()));
    // Al cerrar el video, el dibujante suelta la imagen.
    assert!(motor.dibujante.tiene(crate::videoapp::TEXTURA));
    os.video_back();
    reloj += 1.0 / 60.0;
    motor.fotograma(&mut os, reloj, Vec::new());
    assert!(!motor.dibujante.tiene(crate::videoapp::TEXTURA));
}

/// Para mirar la app sin la tablet: abre el video de `OXIDO_VIDEO` con el decodificador del
/// equipo y guarda capturas en `OXIDO_CAPTURAS` (la lista, el video con sus controles y la
/// pantalla completa). No es una prueba: no corre sola.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[ignore]
fn capturas_de_video() {
    use crate::directo::Motor;
    use crate::{AppId, OsApp, Phase};
    let (Some(video), Some(salida)) = (std::env::var_os("OXIDO_VIDEO"), std::env::var_os("OXIDO_CAPTURAS")) else {
        eprintln!("faltan OXIDO_VIDEO y OXIDO_CAPTURAS");
        return;
    };
    let salida = std::path::PathBuf::from(salida);
    let giro: u16 = std::env::var("OXIDO_GIRO_DE_PRUEBA").ok().and_then(|g| g.parse().ok()).unwrap_or(0);
    let mut os = OsApp::create_in(None, carpeta());
    os.music.audio_off = true;
    os.phase = Phase::Desktop;
    os.settings.brightness = 1.0;
    std::fs::create_dir_all(&os.video.dir).unwrap();
    let ruta = os.video.dir.join(std::path::Path::new(&video).file_name().unwrap());
    std::fs::copy(&video, &ruta).unwrap();
    // Si el video trae un archivo de subtítulos al lado, también.
    let subtitulos = std::path::Path::new(&video).with_extension("srt");
    if subtitulos.exists() {
        std::fs::copy(&subtitulos, ruta.with_extension("srt")).unwrap();
    }
    std::fs::write(os.video.dir.join("Otro que no es video.mp4"), "x").unwrap();
    os.open_app(AppId::Video);
    let (ancho, alto) = if giro == 90 { (800, 1280) } else { (1280, 800) };
    let mut motor = Motor::nuevo(ancho, alto, 1.0);
    let mut reloj = 0.0;
    let mut correr = |os: &mut OsApp, motor: &mut Motor, segundos: f64| {
        let partida = Instant::now();
        while partida.elapsed().as_secs_f64() < segundos {
            reloj += 1.0 / 60.0;
            motor.fotograma(os, reloj, Vec::new());
            std::thread::sleep(Duration::from_millis(16));
        }
        reloj
    };
    let guardar = |motor: &Motor, nombre: &str| crate::directo::guardar_png(&motor.lienzo, &salida.join(nombre)).unwrap();
    correr(&mut os, &mut motor, 0.3);
    guardar(&motor, "video-1-lista.png");
    let ahora = correr(&mut os, &mut motor, 0.05);
    os.video_abrir(&ruta, ahora).unwrap();
    correr(&mut os, &mut motor, 1.5);
    guardar(&motor, "video-2-con-controles.png");
    correr(&mut os, &mut motor, 3.0);
    guardar(&motor, "video-3-sin-controles.png");
    os.video.abierto.as_mut().unwrap().completa = true;
    correr(&mut os, &mut motor, 0.5);
    guardar(&motor, "video-4-completa.png");
    let a = os.video.abierto.as_ref().unwrap();
    eprintln!("imágenes decodificadas y saltadas: {:?}; baldosas pintadas en el último fotograma: {}", a.cuenta(), motor.dibujante.baldosas_pintadas);
}

/// El sonido de un video lo lee el mismo motor que toca la música: de un MP4 saca la pista de
/// sonido (AAC) y se salta la de imagen.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn el_sonido_de_un_video_lo_lee_el_motor_de_musica() {
    let mut fuente = crate::sonido::abrir_fuente(&archivo_de_prueba()).unwrap();
    assert_eq!(fuente.frecuencia, 48000);
    let (mut tramo, mut todas) = (Vec::new(), Vec::new());
    while fuente.siguiente(&mut tramo).unwrap() {
        todas.extend_from_slice(&tramo);
    }
    // Dos segundos, dos canales; y es un tono de 440 Hz: cruza por cero unas 880 veces por segundo.
    let segundos = todas.len() as f64 / 2.0 / 48000.0;
    assert!((segundos - 2.0).abs() < 0.06, "{segundos} s de sonido");
    let izquierda: Vec<i16> = todas.iter().step_by(2).copied().collect();
    assert!(izquierda.iter().any(|m| m.abs() > 2000), "se oye");
    let medio = &izquierda[24000..72000];
    let cruces = medio.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
    assert!((860..=900).contains(&cruces), "{cruces} cruces por cero en un segundo");
    // Y se puede saltar a otro momento.
    let quedo = fuente.saltar(1.0).expect("salta");
    assert!((quedo - 1.0).abs() < 0.05, "quedó en {quedo}");
    assert!(fuente.siguiente(&mut tramo).unwrap());
}

/// En el simulador el sonido lo toca Rodio: también tiene que entender un MP4 con video.
#[cfg(feature = "sonido")]
#[test]
fn rodio_tambien_lee_el_sonido_de_un_video() {
    use rodio::Source;
    let dec = rodio::Decoder::try_from(std::fs::File::open(archivo_de_prueba()).unwrap()).expect("se puede decodificar");
    assert_eq!((dec.sample_rate(), dec.channels()), (48000, 2));
    let muestras: Vec<f32> = dec.take(48000).collect();
    assert!(muestras.iter().any(|m| m.abs() > 0.05), "se oye");
}

/// Desde el puerto de diagnóstico se abre un video, se ve cómo va y se maneja: es como se prueba
/// el reproductor en la tablet sin tocarla.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn el_puerto_de_diagnostico_abre_y_maneja_un_video() {
    use crate::directo::pantalla::Giro;
    use crate::directo::puerto::adb::Respuesta;
    use crate::directo::{orden_del_sistema, DedoRemoto, Motor};
    use crate::{AppId, OsApp, Phase};
    let mut os = OsApp::create_in(None, carpeta());
    os.music.audio_off = true;
    os.phase = Phase::Desktop;
    os.video.fabrica = Some(de_mentira);
    std::fs::create_dir_all(&os.video.dir).unwrap();
    std::fs::write(os.video.dir.join("Paseo.mp4"), PRUEBA).unwrap();
    let mut motor = Motor::nuevo(1280, 800, 1.0);
    let mut dedo = DedoRemoto::default();
    let mut reloj = 0.0;
    let mut pedir = |orden: &str, os: &mut OsApp| -> Respuesta {
        let mut eventos = Vec::new();
        let (orden, idioma) = crate::directo::puerto::ordenes::interpretar(orden);
        let r = orden_del_sistema(&orden, idioma, os, &motor, &mut dedo, &mut eventos, false, Giro::Normal, reloj);
        for _ in 0..12 {
            reloj += 1.0 / 60.0;
            motor.fotograma(os, reloj, Vec::new());
            std::thread::sleep(Duration::from_millis(2));
        }
        r
    };
    let texto = |r: &Respuesta| String::from_utf8_lossy(&r.salida).into_owned() + &String::from_utf8_lossy(&r.errores);
    // Sin video abierto.
    assert!(texto(&pedir("reproducir", &mut os)).contains("ningún video abierto"));
    assert_ne!(pedir("reproducir pausa", &mut os).codigo, 0);
    // Un archivo de fuera de la carpeta de datos no se abre; uno que no existe, tampoco.
    assert_ne!(pedir("reproducir ../../etc/passwd", &mut os).codigo, 0);
    assert_ne!(pedir("reproducir Videos/no-esta.mp4", &mut os).codigo, 0);
    assert!(os.video.abierto.is_none());
    // Abrirlo lo echa a andar en la app Videos.
    let r = pedir("reproducir Videos/Paseo.mp4", &mut os);
    assert_eq!(r.codigo, 0, "{}", texto(&r));
    assert!(texto(&r).contains("«Paseo» · corriendo") && texto(&r).contains("H.264 de 160×96 a 24.00 por segundo"), "{}", texto(&r));
    assert_eq!(os.current, Some(AppId::Video));
    assert!(os.video.corriendo());
    // En inglés, lo mismo.
    let r = pedir("play pause", &mut os);
    assert!(texto(&r).contains("paused") && !os.video.corriendo(), "{}", texto(&r));
    let r = pedir("reproducir saltar 1.5", &mut os);
    assert!(texto(&r).contains("1.500 s de"), "{}", texto(&r));
    let r = pedir("reproducir", &mut os);
    assert!(texto(&r).contains("imagen a la vista: 1.500"), "tras el salto se ve la imagen de ese momento: {}", texto(&r));
    assert_eq!(pedir("reproducir completa", &mut os).codigo, 0);
    assert!(os.video.abierto.as_ref().unwrap().completa);
    assert_eq!(pedir("reproducir sigue", &mut os).codigo, 0);
    assert!(os.video.corriendo());
    assert_eq!(pedir("reproducir cerrar", &mut os).codigo, 0);
    assert!(os.video.abierto.is_none());
    // Bloqueada con PIN, la orden no pasa.
    os.bloqueo.poner("2580").unwrap();
    os.bloquear();
    let r = pedir("reproducir Videos/Paseo.mp4", &mut os);
    assert_ne!(r.codigo, 0);
    assert!(os.video.abierto.is_none());
}

/// Medir un video entero con el decodificador del equipo (aquí, ffmpeg): salen todas las imágenes.
#[cfg(not(target_os = "android"))]
#[test]
fn medir_un_video_cuenta_todas_sus_imagenes() {
    if !crate::video::programa::disponible() {
        return;
    }
    let m = crate::video::medir(&archivo_de_prueba()).unwrap();
    assert_eq!((m.comprimidas, m.imagenes), (48, 48));
    assert!(m.en_orden && m.segundos > 0.0);
}

/// Un fotograma del video de ejemplo, en el segundo `t` de `total`: el engranaje de Óxido OS
/// girando y, abajo, algo para comprobar a ojo y oído que la imagen y el sonido van juntos: un
/// punto que recorre una línea y llega a la marca del final justo en cada segundo, que es cuando
/// suena un clic.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn pintar_el_ejemplo(ui: &mut egui::Ui, t: f64, total: f64) {
    use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Stroke};
    let todo = ui.ctx().content_rect();
    let p = ui.painter().clone();
    let naranjo = Color32::from_rgb(255, 122, 69);
    let fondo = Color32::from_rgb(12, 12, 18);
    crate::gradient(&p, todo, Color32::from_rgb(52, 24, 60), fondo);
    let (t32, parte) = (t as f32, t.fract() as f32);
    // El engranaje, con una onda que sale de él en cada segundo.
    let c = pos2(todo.center().x, todo.top() + 220.0);
    if t >= 1.0 && parte < 0.6 {
        let k = parte / 0.6;
        p.circle_stroke(c, 84.0 + 150.0 * k, Stroke::new(5.0 * (1.0 - k) + 1.0, naranjo.gamma_multiply(0.7 * (1.0 - k))));
    }
    for i in 0..12 {
        let a = t32 * 0.9 + i as f32 * std::f32::consts::TAU / 12.0;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([c + d * 62.0, c + d * 88.0], Stroke::new(17.0, naranjo));
    }
    p.circle_filled(c, 70.0, naranjo);
    p.circle_filled(c, 36.0, Color32::from_rgb(34, 18, 42));
    p.text(c + vec2(0.0, 150.0), Align2::CENTER_CENTER, "Óxido OS", FontId::proportional(64.0), Color32::WHITE);
    p.text(c + vec2(0.0, 206.0), Align2::CENTER_CENTER, "Video de ejemplo", FontId::proportional(24.0), Color32::from_gray(190));
    // La línea, la marca del final (que se enciende cuando suena el clic) y el punto.
    let (x0, x1, y) = (todo.left() + 260.0, todo.right() - 260.0, todo.top() + 548.0);
    p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(4.0, Color32::from_gray(70)));
    let encendida = t >= 1.0 && parte < 0.14;
    p.circle_filled(pos2(x1, y), if encendida { 26.0 } else { 16.0 }, if encendida { Color32::WHITE } else { Color32::from_gray(110) });
    p.circle_filled(pos2(x0 + (x1 - x0) * parte, y), 13.0, naranjo);
    let segundos = t as u32;
    p.text(pos2(todo.center().x, y + 62.0), Align2::CENTER_CENTER, format!("{}:{:02}", segundos / 60, segundos % 60), FontId::monospace(44.0), Color32::WHITE);
    p.text(pos2(todo.center().x, y + 112.0), Align2::CENTER_CENTER, "El punto llega a la marca justo cuando suena el clic", FontId::proportional(17.0), Color32::from_gray(150));
    // Aparece y se va de a poco.
    let velo = (1.0 - (t / 0.8).min(1.0)).max(1.0 - ((total - t) / 1.0).clamp(0.0, 1.0)) as f32;
    if velo > 0.0 {
        p.rect_filled(todo, 0.0, Color32::from_black_alpha((velo * 255.0) as u8));
    }
    let _ = Rect::NOTHING;
}

/// Arma el video de ejemplo que la app Videos trae de fábrica (`src/video/ejemplo.mp4`): las
/// imágenes las pinta el dibujante de Óxido OS, la música es la primera canción de ejemplo, y
/// `ffmpeg` lo comprime. No es una prueba: lo corre `scripts/video_de_ejemplo.sh`.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[ignore]
fn hacer_el_video_de_ejemplo() {
    use std::io::Write;
    let Some(salida) = std::env::var_os("OXIDO_VIDEO_DE_EJEMPLO") else {
        eprintln!("falta OXIDO_VIDEO_DE_EJEMPLO (dónde dejarlo)");
        return;
    };
    const ANCHO: usize = 1280;
    const ALTO: usize = 720;
    const RITMO: usize = 30;
    const SEGUNDOS: usize = 12;
    // El sonido: la canción, más baja, con un clic en cada segundo.
    let (frecuencia, musica) = crate::tunes::amanecer_en_muestras();
    let total = SEGUNDOS * frecuencia as usize;
    let mut sonido: Vec<f32> = (0..total).map(|i| musica.get(i).copied().unwrap_or(0) as f32 * 0.55).collect();
    for segundo in 1..SEGUNDOS {
        for i in 0..frecuencia as usize / 12 {
            let t = i as f32 / frecuencia as f32;
            sonido[segundo * frecuencia as usize + i] += 9000.0 * (std::f32::consts::TAU * 1400.0 * t).sin() * (-t * 70.0).exp();
        }
    }
    for (i, m) in sonido.iter_mut().enumerate() {
        let (desde_el_inicio, hasta_el_final) = (i as f32 / frecuencia as f32, (total - i) as f32 / frecuencia as f32);
        *m *= (desde_el_inicio / 0.3).min(1.0) * (hasta_el_final / 1.2).min(1.0);
    }
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + total as u32 * 2).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(frecuencia.to_le_bytes());
    wav.extend((frecuencia * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((total as u32 * 2).to_le_bytes());
    wav.extend(sonido.iter().flat_map(|m| (m.clamp(-32000.0, 32000.0) as i16).to_le_bytes()));
    let del_sonido = carpeta().join("ejemplo.wav");
    std::fs::write(&del_sonido, wav).unwrap();
    // ffmpeg recibe las imágenes por un tubo. Los colores van como en la alta definición (BT.709),
    // que es como los lee el reproductor en un video de 720 líneas.
    let mut ffmpeg = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{ANCHO}x{ALTO}"), "-r", &RITMO.to_string(), "-i", "pipe:0", "-i"])
        .arg(&del_sonido)
        .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
        .args(["-c:v", "libx264", "-profile:v", "high", "-preset", "veryslow", "-tune", "animation", "-crf", "30", "-g", "60", "-bf", "2"])
        // Con valores corrientes (nivel 4.0, cuatro imágenes de referencia): que lo acepte cualquier chip.
        .args(["-refs", "4", "-level:v", "4.0"])
        .args(["-c:a", "aac", "-b:a", "56k", "-ar", "48000", "-ac", "2", "-shortest", "-movflags", "+faststart"])
        // Sin nada que diga cuándo ni con qué se hizo: así sale igual cada vez.
        .args(["-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact", "-flags:a", "+bitexact"])
        .arg(&salida)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("hace falta ffmpeg");
    let mut tubo = ffmpeg.stdin.take().unwrap();
    let ctx = egui::Context::default();
    let mut dibujante = crate::raster::Dibujante::nuevo();
    let mut lienzo = crate::raster::Lienzo::nuevo(ANCHO, ALTO);
    for n in 0..SEGUNDOS * RITMO {
        let t = n as f64 / RITMO as f64;
        let entrada = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ANCHO as f32, ALTO as f32))), time: Some(t), ..Default::default() };
        let mut pintado = ctx.run_ui(entrada, |ui| pintar_el_ejemplo(ui, t, SEGUNDOS as f64));
        dibujante.actualizar_texturas(&mut pintado.textures_delta);
        let primitivas = ctx.tessellate(pintado.shapes, pintado.pixels_per_point);
        dibujante.repintar_todo = true;
        dibujante.pintar(&mut lienzo, &primitivas, pintado.pixels_per_point);
        tubo.write_all(&lienzo.rgba()).unwrap();
    }
    drop(tubo);
    assert!(ffmpeg.wait().unwrap().success(), "ffmpeg no pudo armar el video");
    println!("video de ejemplo: {} ({} bytes)", std::path::Path::new(&salida).display(), std::fs::metadata(&salida).map(|m| m.len()).unwrap_or(0));
}

/// Cuánto tarda este computador en pintar un video a pantalla completa (la de la tablet,
/// acostada). No es una prueba: `cargo test --release --lib cuanto_tarda_pintar_un_video -- --ignored --nocapture`.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[ignore]
fn cuanto_tarda_pintar_un_video() {
    for hilos in [1, 2, 4, 8, 0] {
        let ms = crate::raster::medir_video(1920, 1200, 30, hilos);
        println!("pintar un video de 1280×720 en 1920×1200 con {} núcleos: {ms:.2} ms", if hilos == 0 { "todos los".to_string() } else { hilos.to_string() });
    }
    for (giro, simple, ahora) in crate::directo::pantalla::medir_copia(1200, 1920, 20) {
        println!("copiar a la pantalla, giro {giro:?}: {simple:.2} ms → {ahora:.2} ms");
    }
}

/// Muy achicado (una miniatura) el dibujante toma otro camino por dentro: tiene que dar lo mismo.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn el_dibujante_tambien_pinta_el_video_muy_achicado() {
    use egui::{pos2, vec2, Rect};
    let cuadro = cuadro_de_colores(1280, 720, 1280);
    let colores = cuadro.colores();
    let donde = Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 56.0));
    let l = pintar_video(cuadro.clone(), (120, 80), donde, 0);
    // Cada píxel de la miniatura se parece al punto de la imagen que le queda al centro.
    for (x, y) in [(0usize, 0usize), (99, 0), (0, 55), (99, 55), (50, 28), (25, 40), (75, 10)] {
        let (ix, iy) = (((x as f32 + 0.5) * 12.8) as usize, ((y as f32 + 0.5) * 720.0 / 56.0) as usize);
        let (visto, esperado) = (l.px[(10 + y) * 120 + 10 + x].to_le_bytes(), cuadro.punto(ix, iy, &colores).to_le_bytes());
        assert!(visto.iter().zip(esperado).all(|(a, b)| (*a as i32 - b as i32).abs() <= 4), "en ({x}, {y}): {visto:?} y debía ser {esperado:?}");
    }
    assert_eq!(l.pixel(9, 10), [255, 0, 0, 255]);
    assert_eq!(l.pixel(110, 65), [255, 0, 0, 255]);
}

/// Un segundo de video en HEVC (H.265), el otro formato en que graban los teléfonos.
pub const HEVC: &[u8] = include_bytes!("video/prueba/hevc.mp4");

#[test]
fn el_lector_de_mp4_tambien_entrega_hevc() {
    let v = mp4::leer(&mut Cursor::new(HEVC)).unwrap();
    let p = v.video.expect("trae video");
    assert_eq!((p.codec, p.ancho, p.alto), (Codec::Hevc, 160, 96));
    assert_eq!(p.muestras.len(), 24);
    assert!(p.muestras[0].clave);
    // Los tipos de trozo de HEVC van en otros bits: 32, 33 y 34 son los datos generales del
    // video (VPS, SPS, PPS), y de 16 a 21, una imagen clave.
    let tipos = |d: &[u8]| -> Vec<u8> {
        let mut t = Vec::new();
        let mut i = 0;
        while i + 4 < d.len() {
            if d[i..i + 4] == [0, 0, 0, 1] {
                t.push((d[i + 4] >> 1) & 63);
                i += 4;
            } else {
                i += 1;
            }
        }
        t
    };
    let mut datos = Vec::new();
    p.leer_muestra(&mut Cursor::new(HEVC), 0, &mut datos).unwrap();
    let t = tipos(&datos);
    assert_eq!(t[..3], [32, 33, 34], "la clave parte con los datos generales: {t:?}");
    assert!(t.iter().any(|n| (16..=21).contains(n)), "{t:?}");
}

/// Y con un decodificador de verdad (ffmpeg, si está) salen sus 24 imágenes.
#[cfg(not(target_os = "android"))]
#[test]
fn con_ffmpeg_tambien_se_decodifica_hevc() {
    if !crate::video::programa::disponible() {
        return;
    }
    let ruta = carpeta().join("hevc.mp4");
    std::fs::write(&ruta, HEVC).unwrap();
    let m = crate::video::medir(&ruta).unwrap();
    assert_eq!((m.datos.codec, m.comprimidas, m.imagenes), (Codec::Hevc, 24, 24));
}

/// Una miniatura es la imagen achicada, recortada a lo que pide la lista, y derecha aunque el
/// video venga girado.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn la_miniatura_sale_achicada_y_derecha() {
    // La imagen de prueba tiene un color en cada cuarto: arriba a la izquierda tira a verde.
    let cuadro = cuadro_de_colores(320, 180, 320);
    let colores = cuadro.colores();
    let parecidos = |a: [u8; 4], b: u32| a.iter().zip(b.to_le_bytes()).take(3).all(|(x, y)| (*x as i32 - y as i32).abs() <= 12);
    let en = |m: &crate::video::Miniatura, x: usize, y: usize| -> [u8; 4] { m.rgba[(y * m.ancho + x) * 4..][..4].try_into().unwrap() };
    // Sin giro y con la misma forma: cada esquina de la miniatura es la de la imagen.
    let m = crate::video::achicar(&cuadro, 0, 80, 45);
    assert_eq!((m.ancho, m.alto, m.rgba.len()), (80, 45, 80 * 45 * 4));
    assert!(parecidos(en(&m, 2, 2), cuadro.punto(8, 8, &colores)), "{:?}", en(&m, 2, 2));
    assert!(parecidos(en(&m, 77, 42), cuadro.punto(310, 170, &colores)));
    assert!(m.rgba.chunks(4).all(|p| p[3] == 255), "opaca");
    // Girada un cuarto a la derecha: lo de arriba a la izquierda de la imagen queda arriba a la derecha.
    let m = crate::video::achicar(&cuadro, 90, 45, 80);
    assert!(parecidos(en(&m, 42, 2), cuadro.punto(8, 8, &colores)), "{:?}", en(&m, 42, 2));
    assert!(parecidos(en(&m, 2, 77), cuadro.punto(310, 170, &colores)));
    // En un rectángulo de otra forma se recorta lo que sobra, sin deformar: al centro va el centro.
    let m = crate::video::achicar(&cuadro, 0, 40, 40);
    assert!(parecidos(en(&m, 20, 20), cuadro.punto(160, 90, &colores)));
    // Y no se cae con medidas raras.
    let _ = crate::video::achicar(&cuadro, 270, 1, 1);
    let _ = crate::video::achicar(&cuadro, 180, 500, 3);
}

/// Con un decodificador de verdad, la miniatura del video de prueba tiene sus colores.
#[cfg(not(target_os = "android"))]
#[test]
fn con_ffmpeg_la_miniatura_es_una_imagen_del_video() {
    if !crate::video::programa::disponible() {
        return;
    }
    let m = crate::video::miniatura(&archivo_de_prueba(), None, 80, 48).unwrap();
    let distintos: std::collections::HashSet<[u8; 3]> = m.rgba.chunks(4).map(|p| [p[0] & 0xE0, p[1] & 0xE0, p[2] & 0xE0]).collect();
    assert!(distintos.len() > 8, "solo {} colores", distintos.len());
    // Un archivo que no es video no da miniatura, y lo dice.
    let otro = carpeta().join("nota.mp4");
    std::fs::write(&otro, "hola").unwrap();
    assert!(crate::video::miniatura(&otro, None, 80, 48).is_err());
}

/// Cuando el video lo muestra el equipo en una capa aparte, el dibujante deja un hueco
/// transparente en su lugar, y lo que se dibuja encima (los controles) queda tan opaco como es.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn el_dibujante_deja_un_hueco_para_la_capa_de_video() {
    use egui::{epaint::Vertex, pos2, vec2, Color32, Mesh, Rect};
    let id = crate::videoapp::TEXTURA;
    let mut dibujante = crate::raster::Dibujante::nuevo();
    dibujante.poner_hueco(id);
    let todo = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 256.0));
    let mut fondo = Mesh::default();
    fondo.add_colored_rect(todo, Color32::RED);
    // El hueco, de (32, 32) a (288, 224); encima, un velo negro a medias a la izquierda y un
    // rectángulo blanco opaco a la derecha.
    let donde = Rect::from_min_max(pos2(32.0, 32.0), pos2(288.0, 224.0));
    let mut hueco = Mesh::with_texture(id);
    for (e, uv) in [(donde.left_top(), pos2(0.0, 0.0)), (donde.right_top(), pos2(1.0, 0.0)), (donde.right_bottom(), pos2(1.0, 1.0)), (donde.left_bottom(), pos2(0.0, 1.0))] {
        hueco.vertices.push(Vertex { pos: e, uv, color: Color32::WHITE });
    }
    hueco.indices.extend([0, 1, 2, 0, 2, 3]);
    let mut encima = Mesh::default();
    encima.add_colored_rect(Rect::from_min_max(pos2(40.0, 40.0), pos2(100.0, 100.0)), Color32::from_black_alpha(170));
    encima.add_colored_rect(Rect::from_min_max(pos2(200.0, 40.0), pos2(260.0, 100.0)), Color32::WHITE);
    // Y un velo a medias fuera del hueco, sobre el fondo opaco.
    encima.add_colored_rect(Rect::from_min_max(pos2(0.0, 230.0), pos2(30.0, 250.0)), Color32::from_black_alpha(128));
    let primitivas: Vec<egui::ClippedPrimitive> = [fondo, hueco, encima].into_iter().map(|m| egui::ClippedPrimitive { clip_rect: todo, primitive: egui::epaint::Primitive::Mesh(m) }).collect();
    let mut delta = egui::TexturesDelta::default();
    delta.set.entry(egui::TextureId::default()).or_default().push(egui::epaint::ImageDelta::full(egui::ColorImage::filled([1, 1], Color32::WHITE), egui::TextureOptions::NEAREST));
    dibujante.actualizar_texturas(&mut delta);
    let mut l = crate::raster::Lienzo::nuevo(320, 256);
    dibujante.pintar(&mut l, &primitivas, 1.0);
    assert_eq!(l.pixel(150, 150), [0, 0, 0, 0], "el hueco es transparente");
    assert_eq!(l.pixel(33, 33), [0, 0, 0, 0]);
    assert_eq!(l.pixel(10, 10), [255, 0, 0, 255], "fuera del hueco, el fondo");
    assert_eq!(l.pixel(70, 70), [0, 0, 0, 170], "el velo sobre el hueco conserva su transparencia");
    assert_eq!(l.pixel(230, 70), [255, 255, 255, 255], "lo opaco sobre el hueco es opaco");
    let [r, g, b, a] = l.pixel(15, 240);
    assert!(a == 255 && (120..=130).contains(&r) && g == 0 && b == 0, "sobre el fondo opaco sigue todo opaco: {r} {g} {b} {a}");
    // Pintar de nuevo lo mismo no repinta nada: el hueco no cambia con cada imagen del video.
    dibujante.poner_hueco(id);
    assert_eq!(dibujante.pintar(&mut l, &primitivas, 1.0), None);
}

// ---------- Otras clases de archivo: MP4 «en pedazos» y Matroska ----------

/// El mismo video de prueba, guardado de otras tres maneras.
pub const PEDAZOS: &[u8] = include_bytes!("video/prueba/pedazos.mp4");
pub const MKV: &[u8] = include_bytes!("video/prueba/prueba.mkv");
pub const MKV_SIN_INDICE: &[u8] = include_bytes!("video/prueba/sin-indice.mkv");

fn en_archivo(nombre: &str, datos: &[u8]) -> std::path::PathBuf {
    let ruta = carpeta().join(nombre);
    std::fs::write(&ruta, datos).unwrap();
    ruta
}

/// Lee un archivo entero por su contenedor: el momento de cada imagen y los tipos de trozo de la primera.
fn leer_entero(ruta: &std::path::Path) -> (crate::video::Datos, Vec<i64>, Vec<u8>) {
    let mut c = crate::video::contenedor::abrir(ruta).unwrap();
    let datos = c.datos().clone();
    let (mut momentos, mut una, mut tipos) = (Vec::new(), Vec::new(), Vec::new());
    while let Some(pts) = c.leer(&mut una).unwrap() {
        assert_eq!(una[..4], [0, 0, 0, 1], "cada imagen llega con sus marcas");
        if momentos.is_empty() {
            let mut i = 0;
            while i + 4 < una.len() {
                if una[i..i + 4] == [0, 0, 0, 1] {
                    tipos.push(una[i + 4] & 31);
                    i += 4;
                } else {
                    i += 1;
                }
            }
        }
        momentos.push(pts);
        assert!(momentos.len() <= 1000);
    }
    (datos, momentos, tipos)
}

#[test]
fn un_mp4_en_pedazos_se_lee_igual_que_uno_corriente() {
    let v = mp4::leer(&mut Cursor::new(PEDAZOS)).unwrap();
    assert!(v.con_sonido);
    assert!((v.duracion - 2.0).abs() < 0.1, "dura {}", v.duracion);
    let p = v.video.expect("trae video");
    assert_eq!(p.muestras.len(), 48);
    let claves: Vec<usize> = p.muestras.iter().enumerate().filter(|(_, m)| m.clave).map(|(i, _)| i).collect();
    assert_eq!(claves, [0, 12, 24, 36]);
    // Los mismos momentos que en el archivo corriente, salvo el corrimiento que cada uno anota al comienzo.
    let otro = mp4::leer(&mut Cursor::new(PRUEBA)).unwrap().video.unwrap();
    let corrido = p.muestras[0].pts - otro.muestras[0].pts;
    assert!(corrido.abs() < 100_000, "corrido {corrido}");
    for (a, b) in p.muestras.iter().zip(&otro.muestras) {
        assert!((a.pts - b.pts - corrido).abs() <= 1, "{} y {}", a.pts, b.pts);
    }
    // Y cada imagen está donde dice: es la misma, byte por byte, que en el archivo corriente.
    let (mut una, mut otra) = (Vec::new(), Vec::new());
    for i in [0, 1, 11, 12, 47] {
        p.leer_muestra(&mut Cursor::new(PEDAZOS), i, &mut una).unwrap();
        otro.leer_muestra(&mut Cursor::new(PRUEBA), i, &mut otra).unwrap();
        assert!(una == otra, "imagen {i}");
    }
}

#[test]
fn un_mkv_entrega_las_imagenes_con_su_momento_y_se_puede_saltar() {
    for (nombre, archivo, con_indice) in [("prueba.mkv", MKV, true), ("sin-indice.mkv", MKV_SIN_INDICE, false)] {
        let ruta = en_archivo(nombre, archivo);
        let (datos, momentos, tipos) = leer_entero(&ruta);
        assert_eq!((datos.codec, datos.ancho, datos.alto, datos.con_sonido), (Codec::H264, 160, 96, true), "{nombre}");
        assert!((datos.cuadros_por_segundo - 24.0).abs() < 0.5, "{nombre}: {} por segundo", datos.cuadros_por_segundo);
        if con_indice {
            assert!((datos.duracion - 2.0).abs() < 0.1, "dura {}", datos.duracion);
        }
        assert_eq!(momentos.len(), 48, "{nombre}");
        assert_eq!(tipos[..2], [7, 8], "{nombre}: la primera es clave y parte con los datos generales: {tipos:?}");
        // Este formato anota los momentos en milésimas de segundo: de a un cuadro, con ese redondeo.
        let mut en_orden = momentos.clone();
        en_orden.sort_unstable();
        for (i, t) in en_orden.iter().enumerate() {
            assert!((t - i as i64 * 1_000_000 / 24).abs() <= 1000, "{nombre}: cuadro {i} en {t}");
        }
        assert!(momentos[1] > momentos[2], "{nombre}: vienen en el orden de decodificación");
        // Saltar a 1,3 s: lo que sigue es una imagen clave de ese momento o de antes.
        let mut c = crate::video::contenedor::abrir(&ruta).unwrap();
        let mut una = Vec::new();
        c.saltar(1_300_000).unwrap();
        let primera = c.leer(&mut una).unwrap().expect("hay imágenes");
        assert!(primera <= 1_300_000 && una[4] & 31 == 7, "{nombre}: tras el salto viene una clave, en {primera}");
        if con_indice {
            assert_eq!(primera, 1_000_000, "con índice, la clave justa");
        }
        // Y de ahí sigue hasta el final; después de terminar, volver al comienzo funciona.
        let mut cuantas = 1;
        while c.leer(&mut una).unwrap().is_some() {
            cuantas += 1;
        }
        assert_eq!(cuantas, 48 - (primera * 24 / 1_000_000) as usize, "{nombre}");
        c.saltar(0).unwrap();
        assert_eq!(c.leer(&mut una).unwrap(), Some(0));
    }
}

#[test]
fn un_mkv_roto_o_ajeno_se_rechaza_sin_caerse() {
    // Cortado a la mitad: se lee lo que hay.
    let (_, momentos, _) = leer_entero(&en_archivo("cortado.mkv", &MKV[..MKV.len() / 2]));
    assert!(momentos.len() > 5 && momentos.len() < 48, "{}", momentos.len());
    // Con bytes cambiados al azar, por todo el archivo: o se lee, o dice por qué no; nunca se cae ni se queda pegado.
    let ruta = carpeta().join("azar.mkv");
    let mut semilla = 0x0BAD_5EEDu32;
    let partida = Instant::now();
    for vuelta in 0..1500 {
        let mut copia = if vuelta % 2 == 0 { MKV.to_vec() } else { MKV_SIN_INDICE.to_vec() };
        for _ in 0..4 {
            semilla = semilla.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // La mitad de los cambios, en el comienzo, donde están los datos de las pistas.
            let donde = if semilla & 1 == 0 { (semilla >> 8) as usize % 700 } else { (semilla >> 8) as usize % copia.len() };
            copia[donde] = (semilla >> 24) as u8;
        }
        std::fs::write(&ruta, &copia).unwrap();
        if let Ok(mut c) = crate::video::contenedor::abrir(&ruta) {
            let mut una = Vec::new();
            for _ in 0..200 {
                if !matches!(c.leer(&mut una), Ok(Some(_))) {
                    break;
                }
            }
            let _ = c.saltar(1_000_000);
            let _ = c.leer(&mut una);
        }
    }
    assert!(partida.elapsed() < Duration::from_secs(60), "tarda demasiado: {:?}", partida.elapsed());
}

/// Con un decodificador de verdad (ffmpeg, si está), las tres maneras dan las 48 imágenes.
#[cfg(not(target_os = "android"))]
#[test]
fn con_ffmpeg_tambien_se_decodifican_el_mp4_en_pedazos_y_el_mkv() {
    if !crate::video::programa::disponible() {
        return;
    }
    for (nombre, archivo) in [("pedazos.mp4", PEDAZOS), ("prueba.mkv", MKV), ("sin-indice.mkv", MKV_SIN_INDICE)] {
        let m = crate::video::medir(&en_archivo(nombre, archivo)).unwrap();
        assert_eq!((m.comprimidas, m.imagenes), (48, 48), "{nombre}");
        let mini = crate::video::miniatura(&en_archivo(nombre, archivo), None, 80, 48).unwrap();
        assert_eq!(mini.rgba.len(), 80 * 48 * 4, "{nombre}");
    }
}

/// El sonido de esas otras clases de archivo también lo lee el motor de música.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn el_sonido_de_un_mkv_y_de_un_mp4_en_pedazos_tambien_se_lee() {
    for (nombre, archivo) in [("pedazos.mp4", PEDAZOS), ("prueba.mkv", MKV)] {
        let mut fuente = crate::sonido::abrir_fuente(&en_archivo(nombre, archivo)).unwrap_or_else(|e| panic!("{nombre}: {e}"));
        assert_eq!(fuente.frecuencia, 48000, "{nombre}");
        let (mut tramo, mut muestras) = (Vec::new(), 0usize);
        while fuente.siguiente(&mut tramo).unwrap() {
            muestras += tramo.len();
        }
        let segundos = muestras as f64 / 2.0 / 48000.0;
        assert!((segundos - 2.0).abs() < 0.1, "{nombre}: {segundos} s de sonido");
    }
}

// ---------- Subtítulos ----------

#[test]
fn los_subtitulos_se_leen_con_sus_tiempos_y_sin_sus_marcas() {
    use crate::video::subtitulos::{a_texto, Subtitulos};
    let srt = "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hola,</i> ¿cómo estás?\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000 X1:100 Y1:200\r\n{\\an8}Dos renglones\r\nque van juntos\r\n\r\nesto no es nada\r\n\r\n00:01:02,5 --> 0:01:03\r\nSin número, y con los tiempos escritos de otra manera\r\n\r\n4\r\n00:00:09,000 --> 00:00:08,000\r\nTermina antes de empezar: no vale\r\n";
    let s = Subtitulos::de_texto(srt);
    assert_eq!(s.cuantos(), 3);
    assert_eq!(s.en(999_999), None);
    assert_eq!(s.en(1_000_000), Some("Hola, ¿cómo estás?"));
    assert_eq!(s.en(2_499_999), Some("Hola, ¿cómo estás?"));
    assert_eq!(s.en(2_500_000), None, "entre uno y otro no hay nada");
    assert_eq!(s.en(3_500_000), Some("Dos renglones\nque van juntos"));
    assert_eq!(s.en(62_700_000), Some("Sin número, y con los tiempos escritos de otra manera"));
    assert_eq!(s.en(8_500_000), None);
    // WebVTT: con punto, sin horas, con un título arriba.
    let vtt = Subtitulos::de_texto("WEBVTT\n\nNOTE algo\n\n00:01.000 --> 00:02.000 align:center\n<v Ana>Hola\n\n01:00:00.000 --> 01:00:01.000\nUna hora después\n");
    assert_eq!((vtt.en(1_500_000), vtt.en(3_600_500_000)), (Some("Hola"), Some("Una hora después")));
    // Si dos se pisan, vale el que empezó último.
    let pisados = Subtitulos::de_texto("00:00:01,000 --> 00:00:05,000\nLargo\n\n00:00:02,000 --> 00:00:03,000\nCorto\n");
    assert_eq!((pisados.en(1_500_000), pisados.en(2_500_000), pisados.en(4_000_000)), (Some("Largo"), Some("Corto"), Some("Largo")));
    // Las letras: UTF-8 con y sin marca, UTF-16, y la codificación antigua de Windows.
    assert_eq!(a_texto("año".as_bytes()), "año");
    assert_eq!(a_texto(&[0xEF, 0xBB, 0xBF, b'a', 0xC3, 0xB1, b'o']), "año");
    assert_eq!(a_texto(&[0xFF, 0xFE, b'a', 0, 0xF1, 0, b'o', 0]), "año");
    assert_eq!(a_texto(&[b'a', 0xF1, b'o', 0x85]), "año…");
    // Cualquier cosa que no sea un archivo de subtítulos da cero textos, sin caerse.
    assert_eq!(Subtitulos::de_texto("--> --> -->\n99999999999999999999:00 --> x\n\n-->").cuantos(), 0);
    let mut semilla = 99u32;
    for _ in 0..500 {
        let mut copia = srt.as_bytes().to_vec();
        for _ in 0..6 {
            semilla = semilla.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let donde = (semilla >> 8) as usize % copia.len();
            copia[donde] = (semilla >> 24) as u8;
        }
        let s = Subtitulos::de_texto(&a_texto(&copia));
        let _ = s.en(1_500_000);
    }
}

#[test]
fn los_subtitulos_de_un_video_son_el_archivo_de_su_mismo_nombre() {
    use crate::video::subtitulos::Subtitulos;
    let dir = carpeta();
    let video = dir.join("Mi Paseo.mkv");
    std::fs::write(&video, MKV).unwrap();
    assert!(Subtitulos::de(&video).is_none(), "sin archivo al lado no hay subtítulos");
    let uno = "00:00:00,500 --> 00:00:01,500\n";
    std::fs::write(dir.join("Otro video.srt"), format!("{uno}De otro\n")).unwrap();
    std::fs::write(dir.join("Mi Paseo 2.srt"), format!("{uno}Del dos\n")).unwrap();
    assert!(Subtitulos::de(&video).is_none(), "los de otros videos no son suyos");
    // Con el idioma entremedio vale; si hay varios, gana el español; y gana a todos el de su nombre justo.
    std::fs::write(dir.join("Mi Paseo.en.srt"), format!("{uno}Hello\n")).unwrap();
    assert_eq!(Subtitulos::de(&video).unwrap().1.en(1_000_000), Some("Hello"));
    std::fs::write(dir.join("mi paseo.ES.vtt"), format!("WEBVTT\n\n{}Hola\n", uno.replace(',', "."))).unwrap();
    assert_eq!(Subtitulos::de(&video).unwrap().1.en(1_000_000), Some("Hola"));
    std::fs::write(dir.join("Mi Paseo.srt"), format!("{uno}El suyo\n")).unwrap();
    assert_eq!(Subtitulos::de(&video).unwrap().1.en(1_000_000), Some("El suyo"));
    // Uno vacío (o que no es de subtítulos) no cuenta: se usa el siguiente.
    std::fs::write(dir.join("Mi Paseo.srt"), "nada").unwrap();
    assert_eq!(Subtitulos::de(&video).unwrap().1.en(1_000_000), Some("Hola"));
}
