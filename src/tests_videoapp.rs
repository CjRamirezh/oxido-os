// ---------- Videos ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas. El decodificador es uno de mentira
// (`tests_video::DeMentira`): entrega una imagen gris por cada imagen del archivo.

/// Una tablet con un video bueno y un archivo que no es video en la carpeta Videos.
fn tablet_con_videos() -> Harness<'static, OsApp> {
    let mut h = tablet(LANDSCAPE);
    let dir = h.state().video.dir.clone();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Paseo.mp4"), crate::tests_video::PRUEBA).unwrap();
    std::fs::write(dir.join("Roto.mp4"), b"esto no es un video").unwrap();
    h.state_mut().video.fabrica = Some(crate::tests_video::de_mentira);
    h
}

/// Deja correr el sistema hasta que pase algo (las imágenes las decodifica otro hilo, a su ritmo).
fn correr_hasta(h: &mut Harness<'static, OsApp>, que: impl Fn(&OsApp) -> bool) {
    let partida = std::time::Instant::now();
    while !que(h.state()) {
        assert!(partida.elapsed() < std::time::Duration::from_secs(10), "no pasó lo que se esperaba");
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Deja los controles del video a la vista (corriendo, se esconden solos al rato): si no
/// están, un toque en el video los trae.
fn con_controles(h: &mut Harness<'static, OsApp>) {
    if h.query_by_label("Pantalla completa").is_none() && h.query_by_label("Salir de la pantalla completa").is_none() {
        tap(h, "Video");
    }
}

fn abierto<'a>(h: &'a Harness<'static, OsApp>) -> &'a crate::videoapp::Abierto {
    h.state().video.abierto.as_ref().expect("hay un video abierto")
}

fn posicion_del_video(h: &mut Harness<'static, OsApp>) -> f64 {
    let ahora = h.ctx.input(|i| i.time);
    let os = h.state_mut();
    let (video, musica) = (&mut os.video, &os.music);
    video.abierto.as_mut().unwrap().posicion(ahora, musica)
}

#[test]
fn videos_muestra_la_lista_y_dice_cual_no_se_puede_reproducir() {
    let mut h = tablet_con_videos();
    tap(&mut h, "Videos");
    assert_eq!(h.state().current, Some(AppId::Video));
    h.run_steps(3);
    let v = &h.state().video;
    // Con el de ejemplo que trae la app, son tres.
    assert_eq!(v.videos.iter().map(|v| v.nombre.as_str()).collect::<Vec<_>>(), ["Paseo", "Roto", "Óxido OS - Video de ejemplo"]);
    let d = v.videos[0].datos.as_ref().unwrap();
    assert_eq!((d.ancho, d.alto), (160, 96));
    assert!(v.videos[1].datos.is_err());
    let d = v.videos[2].datos.as_ref().expect("el de ejemplo se puede reproducir");
    assert_eq!((d.ancho, d.alto, d.con_sonido), (1280, 720, true));
    assert!((d.duracion - 12.0).abs() < 0.1 && (d.cuadros_por_segundo - 30.0).abs() < 0.01);
    // Cada video que se puede reproducir va teniendo su miniatura (la saca otro hilo); el roto, no.
    correr_hasta(&mut h, |os| os.video.con_miniatura("Paseo") && os.video.con_miniatura("Óxido OS - Video de ejemplo"));
    assert!(!h.state().video.con_miniatura("Roto"));
    // El que no es un video se dice en la lista, y tocarlo no abre nada.
    tap(&mut h, "Video Roto");
    assert!(h.state().video.abierto.is_none());
    assert!(h.state().video.mensaje.as_deref().is_some_and(|m| m.contains("No se puede reproducir «Roto.mp4»")), "{:?}", h.state().video.mensaje);
    // Un video copiado después aparece al mirar de nuevo (así llega uno por USB).
    std::fs::write(h.state().video.dir.join("Otro.mp4"), crate::tests_video::PRUEBA).unwrap();
    h.state_mut().archivos_cambiaron();
    h.run_steps(2);
    assert_eq!(h.state().video.videos.len(), 4);
    // El de ejemplo, si se borra, no vuelve a aparecer.
    std::fs::remove_file(h.state().video.dir.join("Óxido OS - Video de ejemplo.mp4")).unwrap();
    h.state_mut().archivos_cambiaron();
    h.run_steps(2);
    assert_eq!(h.state().video.videos.len(), 3);
}

#[test]
fn videos_reproduce_pausa_salta_y_termina() {
    let mut h = tablet_con_videos();
    tap(&mut h, "Videos");
    h.run_steps(3);
    tap(&mut h, "Video Paseo");
    assert!(abierto(&h).reproduciendo);
    // Llega la primera imagen y el tiempo avanza.
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    let primera = abierto(&h).a_la_vista().unwrap().pts;
    assert_eq!(primera, 0);
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some_and(|c| c.pts > 400_000)));
    let t = posicion_del_video(&mut h);
    assert!(t > 0.4 && t < 1.5, "va en {t}");
    // La imagen a la vista es la que le toca a ese momento (a lo más un cuadro atrás).
    let pts = abierto(&h).a_la_vista().unwrap().pts as f64 / 1e6;
    assert!(pts <= t && t - pts < 0.1, "imagen de {pts} con el reloj en {t}");

    // Pausa: el tiempo se detiene; reproducir: sigue. (Un toque en el video muestra los controles.)
    con_controles(&mut h);
    tap(&mut h, "Pausa");
    assert!(!abierto(&h).reproduciendo);
    let detenido = posicion_del_video(&mut h);
    h.run_steps(30);
    assert_eq!(posicion_del_video(&mut h), detenido);
    tap(&mut h, "Reproducir");
    assert!(abierto(&h).reproduciendo);

    // Retroceder más de lo que lleva lo deja en el comienzo.
    con_controles(&mut h);
    tap(&mut h, "Pausa");
    tap(&mut h, "Retroceder 10 segundos");
    assert_eq!(posicion_del_video(&mut h), 0.0);
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some_and(|c| c.pts == 0)));

    // Tocar la barra a tres cuartos lleva ahí, también en pausa: se ve la imagen de ese momento.
    let barra = h.get_by_label("Posición del video").rect();
    tap_at(&mut h, pos2(barra.left() + barra.width() * 0.75, barra.center().y));
    let t = posicion_del_video(&mut h);
    assert!((t - 1.5).abs() < 0.05, "quedó en {t}");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some_and(|c| (c.pts - 1_500_000).abs() < 45_000)));

    // Corriendo, un toque en el video esconde los controles y otro los trae de vuelta.
    tap(&mut h, "Reproducir");
    tap(&mut h, "Video");
    assert!(h.query_by_label("Pausa").is_none(), "los controles se escondieron");
    tap(&mut h, "Video");
    assert!(h.query_by_label("Pausa").is_some());
    tap(&mut h, "Pausa");

    // Sigue desde ahí hasta el final, y se detiene solo.
    tap(&mut h, "Reproducir");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.termino));
    assert!(!abierto(&h).reproduciendo);
    assert!(!h.state().video.corriendo());
    // «Reproducir» después del final lo empieza de nuevo.
    tap(&mut h, "Reproducir");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some_and(|c| c.pts < 300_000)));
    assert!(abierto(&h).reproduciendo && !abierto(&h).termino);
}

#[test]
fn videos_a_pantalla_completa_atras_y_en_segundo_plano() {
    let mut h = tablet_con_videos();
    tap(&mut h, "Videos");
    h.run_steps(3);
    tap(&mut h, "Video Paseo");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    con_controles(&mut h);
    tap(&mut h, "Pausa");
    // A pantalla completa el video ocupa todo, por encima de las barras del sistema.
    let antes = h.get_by_label("Video").rect();
    tap(&mut h, "Pantalla completa");
    assert!(abierto(&h).completa);
    let completa = h.get_by_label("Video").rect();
    assert!(completa.height() > antes.height() + 100.0 && (completa.height() - 800.0).abs() < 1.0, "{antes:?} → {completa:?}");
    // «Atrás» primero sale de la pantalla completa y después cierra el video.
    assert!(h.state_mut().video_back());
    h.run_steps(2);
    assert!(!abierto(&h).completa);
    tap(&mut h, "Reproducir");
    assert!(h.state().video.corriendo());
    // Al salir al escritorio el video queda en pausa: no corre sin que nadie lo mire.
    tap(&mut h, "Inicio");
    h.run_steps(2);
    assert!(!h.state().video.corriendo());
    assert!(h.state().video.abierto.is_some(), "sigue abierto, donde quedó");
    // Bloquear la tablet también lo detiene.
    tap(&mut h, "Videos");
    h.run_steps(2);
    tap(&mut h, "Reproducir");
    assert!(h.state().video.corriendo());
    h.state_mut().bloquear();
    assert!(!h.state().video.corriendo());
    h.state_mut().entrar();
    h.run_steps(2);
    // «Atrás» cierra el video y vuelve a la lista; otra vez, sale de la app.
    assert!(h.state_mut().video_back());
    assert!(h.state().video.abierto.is_none());
    assert!(!h.state_mut().video_back());
}

#[test]
fn archivos_abre_los_videos_en_la_app_videos() {
    assert_eq!(crate::app_que_abre("/home/usuario/Videos/Paseo.MP4"), Some(AppId::Video));
    assert_eq!(crate::app_que_abre("clase.mov"), Some(AppId::Video));
    let mut h = tablet_con_videos();
    let ruta = h.state().video.dir.join("Paseo.mp4");
    let ahora = h.ctx.input(|i| i.time);
    h.state_mut().video_abrir(&ruta, ahora).unwrap();
    h.state_mut().open_app(AppId::Video);
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    assert_eq!(abierto(&h).titulo, "Paseo");
    // Cerrar la app cierra el video.
    h.state_mut().close_app(AppId::Video);
    assert!(h.state().video.abierto.is_none());
}

#[test]
fn los_botones_de_musica_manejan_el_video_que_esta_a_la_vista() {
    let mut h = tablet_con_videos();
    // Sin video a la vista, los botones no son para él (son para Música).
    assert!(!h.state_mut().video_boton("alternar", 0.0));
    tap(&mut h, "Videos");
    h.run_steps(3);
    tap(&mut h, "Video Paseo");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    let ahora = h.ctx.input(|i| i.time);
    assert!(h.state_mut().video_boton("alternar", ahora));
    assert!(!h.state().video.corriendo(), "el botón lo pausó");
    assert!(h.state_mut().video_boton("pausar", ahora) && !h.state().video.corriendo());
    assert!(h.state_mut().video_boton("siguiente", ahora));
    assert!(posicion_del_video(&mut h) > 1.9, "diez segundos más allá es el final de un video de dos");
    assert!(h.state_mut().video_boton("anterior", ahora));
    assert_eq!(posicion_del_video(&mut h), 0.0);
    assert!(h.state_mut().video_boton("tocar", ahora) && h.state().video.corriendo());
    // Con la app en segundo plano, de nuevo son para Música.
    tap(&mut h, "Inicio");
    h.run_steps(2);
    assert!(!h.state_mut().video_boton("alternar", ahora));
}

#[test]
fn donde_quedo_un_video_se_recuerda_entre_encendidos() {
    let mut h = tablet_con_videos();
    tap(&mut h, "Videos");
    h.run_steps(3);
    tap(&mut h, "Video Paseo");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    // Se detiene pasado el primer segundo: queda anotado, sin cerrar el video.
    let ahora = h.ctx.input(|i| i.time);
    h.state_mut().video_pedir("pausa", None, ahora).unwrap();
    h.state_mut().video_pedir("saltar", Some(1.4), ahora).unwrap();
    h.run_steps(3);
    assert_eq!(h.state().video.donde_quedaron(), [("Paseo.mp4".to_string(), 1.0)]);
    // Eso va en lo que el sistema guarda, y vuelve al leerlo (aquí, en otra tablet con la misma carpeta).
    let guardado = serde_json::to_string(&h.state().estado()).unwrap();
    assert!(guardado.contains("\"videos\":[[\"Paseo.mp4\",1.0]]"), "{guardado}");
    let mut otra = OsApp::create_in(None, h.state().data_dir.clone());
    otra.aplicar_estado(serde_json::from_str(&guardado).unwrap());
    assert_eq!(otra.video.donde_quedaron(), [("Paseo.mp4".to_string(), 1.0)]);
    // Lo que no sea un nombre dentro de la carpeta, o un segundo que no puede ser, se ignora.
    otra.video.recordar_donde_quedaron(vec![("../afuera.mp4".into(), 3.0), ("/etc/passwd".into(), 3.0), ("Sub/otro.mp4".into(), 7.9), ("malo.mp4".into(), -2.0), (String::new(), 1.0)]);
    assert_eq!(otra.video.donde_quedaron(), [("Paseo.mp4".to_string(), 1.0), ("Sub/otro.mp4".to_string(), 7.0)]);
    // Un estado guardado antes de que existiera la app se sigue leyendo.
    let viejo = guardado.replace(",\"videos\":[[\"Paseo.mp4\",1.0]]", "");
    assert!(!viejo.contains("videos"));
    assert!(serde_json::from_str::<crate::memoria::Estado>(&viejo).unwrap().videos.is_empty());
    // Visto hasta el final, ya no hay dónde seguir.
    h.state_mut().video_pedir("sigue", None, ahora).unwrap();
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.termino));
    h.run_steps(2);
    assert!(h.state().video.donde_quedaron().is_empty());
}

#[test]
fn un_video_cuyo_sonido_dura_mas_que_la_imagen_termina_bien() {
    let mut h = tablet_con_videos();
    std::fs::write(h.state().video.dir.join("Largo.mp4"), crate::tests_video::SONIDO_LARGO).unwrap();
    tap(&mut h, "Videos");
    h.run_steps(3);
    // Dura lo que dura el sonido, dos segundos, aunque la imagen se acabe al primero.
    let d = h.state().video.videos.iter().find(|v| v.nombre == "Largo").unwrap().datos.clone().unwrap();
    assert!((d.duracion - 2.0).abs() < 0.05, "dura {}", d.duracion);
    tap(&mut h, "Video Largo");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    let ahora = h.ctx.input(|i| i.time);
    h.state_mut().video_pedir("pausa", None, ahora).unwrap();
    // En pausa, un salto a donde ya no hay imágenes (1,5 s) no se queda esperando una: es el final.
    h.state_mut().video_pedir("saltar", Some(1.5), ahora).unwrap();
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.termino));
    assert!(!abierto(&h).reproduciendo);
    // Y corriendo desde el principio (aquí sin sonido), termina al acabarse la imagen.
    tap(&mut h, "Reproducir");
    assert!(abierto(&h).reproduciendo && !abierto(&h).termino);
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.termino));
    // A pantalla completa, el aviso del volumen se ve igual.
    let ahora = h.ctx.input(|i| i.time);
    h.state_mut().video_pedir("completa", None, ahora).unwrap();
    h.state_mut().boton_de_volumen(true, ahora);
    h.run_steps(2);
    assert!(h.state().toast.is_some());
}

#[test]
fn los_subtitulos_aparecen_a_su_hora_y_se_pueden_esconder() {
    let mut h = tablet_con_videos();
    std::fs::write(h.state().video.dir.join("Paseo.srt"), "1\n00:00:00,400 --> 00:00:01,200\nBuenos días\n\n2\n00:00:01,300 --> 00:00:01,900\nY adiós\n").unwrap();
    tap(&mut h, "Videos");
    h.run_steps(3);
    tap(&mut h, "Video Paseo");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    assert!(abierto(&h).tiene_subtitulos());
    // El texto es el del momento en que va el video.
    let ahora = h.ctx.input(|i| i.time);
    h.state_mut().video_pedir("pausa", None, ahora).unwrap();
    for (momento, texto) in [(0.2, None), (0.8, Some("Buenos días")), (1.25, None), (1.5, Some("Y adiós"))] {
        h.state_mut().video_pedir("saltar", Some(momento), ahora).unwrap();
        h.run_steps(2);
        let va_en = posicion_del_video(&mut h);
        assert_eq!(abierto(&h).subtitulo(va_en), texto, "en {momento}");
    }
    // Con subtítulos hay un botón para esconderlos; escondidos, no hay texto, y el botón los trae de vuelta.
    con_controles(&mut h);
    tap(&mut h, "Ocultar los subtítulos");
    let va_en = posicion_del_video(&mut h);
    assert_eq!(abierto(&h).subtitulo(va_en), None);
    tap(&mut h, "Mostrar los subtítulos");
    assert_eq!(abierto(&h).subtitulo(va_en), Some("Y adiós"));
    // Un video sin archivo de subtítulos no tiene ese botón.
    tap(&mut h, "Cerrar el video");
    h.run_steps(2);
    tap(&mut h, "Video Óxido OS - Video de ejemplo");
    correr_hasta(&mut h, |os| os.video.abierto.as_ref().is_some_and(|a| a.a_la_vista().is_some()));
    con_controles(&mut h);
    assert!(!abierto(&h).tiene_subtitulos());
    assert!(h.query_by_label("Ocultar los subtítulos").is_none() && h.query_by_label("Mostrar los subtítulos").is_none());
}
