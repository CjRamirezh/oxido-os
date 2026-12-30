// ---------- Fotos ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas.

/// Una imagen de prueba de `ancho`×`alto`: roja a la izquierda y azul a la derecha, con una
/// franja verde arriba (así se nota hacia dónde quedó girada).
fn imagen_de_prueba(ancho: u32, alto: u32) -> image::RgbImage {
    image::RgbImage::from_fn(ancho, alto, |x, y| if y < alto / 4 { image::Rgb([0, 200, 0]) } else if x < ancho / 2 { image::Rgb([220, 0, 0]) } else { image::Rgb([0, 0, 220]) })
}

/// La guarda como JPEG. Con `orientacion`, le agrega la nota con que las cámaras dicen cómo
/// estaban tomadas (6 = hay que girarla un cuarto a la derecha para verla derecha).
fn guardar_jpeg(ruta: &std::path::Path, imagen: &image::RgbImage, orientacion: Option<u8>) {
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90).encode(imagen.as_raw(), imagen.width(), imagen.height(), image::ExtendedColorType::Rgb8).unwrap();
    if let Some(o) = orientacion {
        // Un trozo «Exif» mínimo, justo después del comienzo del archivo: una sola anotación, la orientación.
        let mut nota = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        nota.extend([o, 0, 0, 0, 0, 0, 0, 0]);
        let mut trozo = vec![0xFF, 0xE1];
        trozo.extend(((nota.len() + 2) as u16).to_be_bytes());
        trozo.extend(nota);
        bytes.splice(2..2, trozo);
    }
    std::fs::write(ruta, bytes).unwrap();
}

#[test]
fn fotos_lee_cada_formato_endereza_las_de_camara_y_achica_las_grandes() {
    use image::ImageEncoder;
    let dir = fresh_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let imagen = imagen_de_prueba(120, 80);
    // Cada formato, con la biblioteca que también los escribe.
    guardar_jpeg(&dir.join("a.jpg"), &imagen, None);
    imagen.save(dir.join("a.png")).unwrap();
    imagen.save(dir.join("a.bmp")).unwrap();
    imagen.save(dir.join("a.gif")).unwrap();
    image::codecs::webp::WebPEncoder::new_lossless(std::fs::File::create(dir.join("a.webp")).unwrap()).write_image(imagen.as_raw(), 120, 80, image::ExtendedColorType::Rgb8).unwrap();
    for nombre in ["a.jpg", "a.png", "a.bmp", "a.gif", "a.webp"] {
        let l = crate::fotosapp::leer(&dir.join(nombre), 2560).unwrap_or_else(|e| panic!("{nombre}: {e}"));
        assert_eq!((l.ancho, l.alto, l.original, l.rgba.len()), (120, 80, (120, 80), 120 * 80 * 4), "{nombre}");
        // Abajo a la izquierda es roja, abajo a la derecha azul, arriba verde.
        let en = |x: usize, y: usize| -> [u8; 4] { l.rgba[(y * 120 + x) * 4..][..4].try_into().unwrap() };
        let (rojo, azul, verde) = (en(20, 60), en(100, 60), en(60, 8));
        assert!(rojo[0] > 150 && rojo[2] < 90 && azul[2] > 150 && azul[0] < 90 && verde[1] > 130 && verde[0] < 90, "{nombre}: {rojo:?} {azul:?} {verde:?}");
        assert!(l.rgba.chunks(4).all(|p| p[3] == 255), "{nombre}: opaca");
    }
    // Una foto de cámara tomada con el aparato parado viene acostada, con una nota que dice
    // cómo girarla: se muestra derecha (la franja verde de «arriba» queda a la derecha).
    guardar_jpeg(&dir.join("parada.jpg"), &imagen, Some(6));
    let l = crate::fotosapp::leer(&dir.join("parada.jpg"), 2560).unwrap();
    assert_eq!((l.ancho, l.alto), (80, 120), "queda de pie");
    let en = |x: usize, y: usize| -> [u8; 4] { l.rgba[(y * 80 + x) * 4..][..4].try_into().unwrap() };
    assert!(en(74, 60)[1] > 130 && en(74, 60)[0] < 90, "el verde, a la derecha: {:?}", en(74, 60));
    // Una grande se achica a lo pedido, sin deformarla, y se sabe cuánto medía.
    guardar_jpeg(&dir.join("grande.jpg"), &imagen_de_prueba(4000, 3000), None);
    let l = crate::fotosapp::leer(&dir.join("grande.jpg"), 1000).unwrap();
    assert_eq!((l.ancho, l.alto, l.original), (1000, 750, (4000, 3000)));
    // Con transparencia, los colores salen ya multiplicados por ella.
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 128])).save(dir.join("media.png")).unwrap();
    let l = crate::fotosapp::leer(&dir.join("media.png"), 100).unwrap();
    assert_eq!(l.rgba[..4], [100, 50, 25, 128]);
    // Lo que no es una imagen, o está cortado, se rechaza con su motivo y sin caerse.
    std::fs::write(dir.join("nada.jpg"), b"esto no es una foto").unwrap();
    assert!(crate::fotosapp::leer(&dir.join("nada.jpg"), 100).is_err());
    let entera = std::fs::read(dir.join("a.png")).unwrap();
    std::fs::write(dir.join("cortada.png"), &entera[..entera.len() / 2]).unwrap();
    assert!(crate::fotosapp::leer(&dir.join("cortada.png"), 100).is_err());
    assert!(crate::fotosapp::leer(&dir.join("no-esta.png"), 100).is_err());
}

/// Una tablet con dos fotos propias en la carpeta Fotos, además de las dos de ejemplo.
fn tablet_con_fotos() -> Harness<'static, OsApp> {
    let h = tablet(LANDSCAPE);
    let dir = h.state().fotos.dir.clone();
    std::fs::create_dir_all(dir.join("Viaje")).unwrap();
    guardar_jpeg(&dir.join("Cerro.jpg"), &imagen_de_prueba(640, 480), None);
    guardar_jpeg(&dir.join("Viaje").join("Playa.jpg"), &imagen_de_prueba(300, 500), Some(6));
    std::fs::write(dir.join("Rota.png"), b"no es una imagen").unwrap();
    h
}

#[test]
fn fotos_muestra_la_cuadricula_con_sus_miniaturas() {
    let mut h = tablet_con_fotos();
    tap(&mut h, "Fotos");
    assert_eq!(h.state().current, Some(AppId::Photos));
    h.run_steps(3);
    // Las dos de ejemplo que trae la app, las dos propias (una en su carpeta) y la que no es imagen.
    let nombres: Vec<&str> = h.state().fotos.fotos.iter().map(|f| f.nombre.as_str()).collect();
    assert_eq!(nombres, ["Cerro", "Rota", "Viaje/Playa".rsplit('/').next().unwrap(), "Óxido OS - Atardecer", "Óxido OS - Océano"]);
    // Las miniaturas las saca otro hilo; la que no es imagen se queda sin la suya.
    correr_hasta(&mut h, |os| ["Cerro", "Playa", "Óxido OS - Atardecer", "Óxido OS - Océano"].iter().all(|n| os.fotos.con_miniatura(n)));
    h.run_steps(5);
    assert!(!h.state().fotos.con_miniatura("Rota"));
    // Quedan guardadas en el disco, para el próximo encendido.
    let guardadas = std::fs::read_dir(h.state().data_dir.join("cache").join("fotos")).unwrap().count();
    assert_eq!(guardadas, 4);
    // Una foto copiada después aparece al mirar de nuevo; las de ejemplo, borradas, no vuelven.
    guardar_jpeg(&h.state().fotos.dir.join("Nueva.jpg"), &imagen_de_prueba(64, 64), None);
    std::fs::remove_file(h.state().fotos.dir.join("Óxido OS - Océano.jpg")).unwrap();
    h.state_mut().archivos_cambiaron();
    h.run_steps(3);
    assert_eq!(h.state().fotos.fotos.len(), 5);
    assert!(h.state().fotos.fotos.iter().any(|f| f.nombre == "Nueva") && !h.state().fotos.fotos.iter().any(|f| f.nombre == "Óxido OS - Océano"));
}

#[test]
fn fotos_abre_una_foto_pasa_a_la_siguiente_acerca_gira_y_va_a_pantalla_completa() {
    let mut h = tablet_con_fotos();
    tap(&mut h, "Fotos");
    h.run_steps(3);
    tap(&mut h, "Foto Cerro");
    assert_eq!(h.state().fotos.abierta.as_ref().map(|a| a.indice), Some(0));
    correr_hasta(&mut h, |os| os.fotos.a_la_vista().is_some());
    assert_eq!(h.state().fotos.a_la_vista(), Some(((640, 480), (640, 480))));
    // Acercar y alejar; nunca más chica que entera.
    tap(&mut h, "Acercar");
    tap(&mut h, "Acercar");
    let zoom = h.state().fotos.abierta.as_ref().unwrap().zoom;
    assert!(zoom > 2.4 && zoom < 2.7, "{zoom}");
    for _ in 0..4 {
        tap(&mut h, "Alejar");
    }
    assert_eq!(h.state().fotos.abierta.as_ref().unwrap().zoom, 1.0);
    // Girar: un cuarto de vuelta cada vez.
    tap(&mut h, "Girar la foto");
    assert_eq!(h.state().fotos.abierta.as_ref().unwrap().giro, 1);
    // La siguiente: la que no es imagen dice que no se puede mostrar, y se sigue de largo.
    tap(&mut h, "Foto siguiente");
    correr_hasta(&mut h, |os| os.fotos.abierta.as_ref().is_some_and(|a| a.falla.is_some()));
    tap(&mut h, "Foto siguiente");
    correr_hasta(&mut h, |os| os.fotos.a_la_vista().is_some());
    // «Playa» es de cámara, tomada de pie: se muestra de pie, y la app sabe cuánto mide.
    assert_eq!(h.state().fotos.a_la_vista(), Some(((500, 300), (500, 300))));
    assert_eq!(h.state().fotos.abierta.as_ref().unwrap().giro, 0, "cada foto parte sin girar");
    tap(&mut h, "Foto anterior");
    assert_eq!(h.state().fotos.abierta.as_ref().unwrap().indice, 1);
    // Pantalla completa, y «Atrás»: primero sale de ella, después cierra la foto, después sale de la app.
    tap(&mut h, "Pantalla completa");
    assert!(h.state().fotos.abierta.as_ref().unwrap().completa);
    assert!(h.state_mut().fotos_back());
    h.run_steps(2);
    assert!(!h.state().fotos.abierta.as_ref().unwrap().completa);
    assert!(h.state_mut().fotos_back());
    assert!(h.state().fotos.abierta.is_none());
    assert!(!h.state_mut().fotos_back());
    // En la primera no hay «anterior», ni «siguiente» en la última.
    h.run_steps(2);
    tap(&mut h, "Foto Cerro");
    h.run_steps(2);
    assert!(h.query_by_label("Foto anterior").is_none() && h.query_by_label("Foto siguiente").is_some());
    // Un toque en la foto esconde los controles, y otro los trae.
    tap(&mut h, "Foto");
    h.run_steps(30);
    assert!(h.query_by_label("Girar la foto").is_none());
}

#[test]
fn archivos_abre_las_imagenes_en_fotos() {
    for nombre in ["/home/usuario/Fotos/a.JPG", "b.jpeg", "c.png", "d.webp", "e.gif", "f.bmp"] {
        assert_eq!(crate::app_que_abre(nombre), Some(AppId::Photos), "{nombre}");
    }
    let mut h = tablet_con_fotos();
    let ruta = h.state().fotos.dir.join("Viaje").join("Playa.jpg");
    h.state_mut().fotos.abrir_ruta(&ruta).unwrap();
    assert_eq!(h.state().fotos.abierta.as_ref().map(|a| a.indice), Some(2));
    // Una imagen de fuera de la carpeta Fotos no se abre ahí, y se dice por qué.
    assert!(h.state_mut().fotos.abrir_ruta(std::path::Path::new("/tmp/otra.png")).is_err());
    // Cerrar la app cierra la foto.
    h.state_mut().open_app(AppId::Photos);
    h.state_mut().close_app(AppId::Photos);
    assert!(h.state().fotos.abierta.is_none());
}
