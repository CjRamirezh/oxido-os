// ---------- Música ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas.

#[test]
fn musica_lee_las_canciones_con_sus_datos() {
    let mut m = music::MusicState::new(fresh_dir().join("Música"));
    m.scan();
    assert_eq!(m.tracks.len(), 3, "tres canciones de ejemplo");
    let titles: Vec<&str> = m.tracks.iter().map(|t| t.title.as_str()).collect();
    assert!(titles.contains(&"Amanecer en Rust") && titles.contains(&"Lluvia en la tablet"), "{titles:?}");
    for t in &m.tracks {
        assert_eq!(t.artist, "Óxido");
        assert!(t.secs > 15.0 && t.secs < 30.0, "{} dura {}", t.title, t.secs);
        // El mismo decodificador que usa la reproducción real entrega sonido de verdad.
        use rodio::Source;
        let dec = rodio::Decoder::try_from(std::fs::File::open(&t.path).unwrap()).expect("se puede decodificar");
        let rate = dec.sample_rate();
        let samples: Vec<f32> = dec.take(rate as usize * 3).collect();
        assert!(samples.iter().any(|s| s.abs() > 0.05), "{} tiene sonido audible", t.title);
    }
}

#[test]
fn musica_reproduce_pausa_y_pasa_de_cancion_a_toques() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Música");
    assert_eq!(h.state().current, Some(AppId::Music));
    h.run_steps(3);
    tap(&mut h, "Canción Bucle del kernel");
    let i = h.state().music.tracks.iter().position(|t| t.title == "Bucle del kernel").unwrap();
    assert_eq!(h.state().music.current, Some(i));
    assert!(h.state().music.playing);
    h.run_steps(60);
    let now = h.ctx.input(|x| x.time);
    assert!(h.state().music.position(now) > 0.5, "el tiempo avanza mientras suena");
    tap(&mut h, "Pausa");
    assert!(!h.state().music.playing);
    tap(&mut h, "Reproducir");
    assert!(h.state().music.playing);
    tap(&mut h, "Siguiente");
    assert_eq!(h.state().music.current, Some((i + 1) % 3));
    tap(&mut h, "Anterior");
    assert_eq!(h.state().music.current, Some(i), "al principio de una canción, «anterior» va a la previa");
    // Sigue sonando en segundo plano.
    tap(&mut h, "Inicio");
    assert!(h.state().music.playing, "la música sigue al volver al escritorio");
    // Cerrar la app la detiene.
    tap(&mut h, "Recientes");
    tap(&mut h, "Cerrar Música");
    assert!(!h.state().music.playing);
}

#[test]
fn musica_salta_y_avanza_sola_al_terminar() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Música");
    h.run_steps(3);
    tap(&mut h, "Reproducir");
    let first = h.state().music.current.unwrap();
    let dur = h.state().music.track().unwrap().secs;
    // Tocar casi al final de la barra de tiempo.
    let bar = h.get_by_label("Posición").rect();
    tap_at(&mut h, pos2(bar.left() + bar.width() * 0.97, bar.center().y));
    let now = h.ctx.input(|x| x.time);
    assert!(h.state().music.position(now) > dur * 0.9, "saltó cerca del final");
    h.run_steps(120);
    assert_eq!(h.state().music.current, Some((first + 1) % 3), "al terminar pasa a la siguiente");
    // Repetir: todas → una → no.
    tap(&mut h, "Repetir");
    assert_eq!(h.state().music.repeat, music::Repeat::One);
    tap(&mut h, "Aleatorio");
    assert!(h.state().music.shuffle);
}

#[test]
fn musica_se_ve_en_vertical_y_aparece_en_el_gestor() {
    let mut h = tablet(PORTRAIT);
    tap(&mut h, "Música");
    h.run_steps(3);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(PORTRAIT[0], PORTRAIT[1]));
    for k in ["Reproducir", "Anterior", "Siguiente", "Aleatorio", "Repetir", "Posición", "Canción Amanecer en Rust"] {
        assert!(screen.contains_rect(h.get_by_label(k).rect()), "{k} se sale de la pantalla en vertical");
    }
    tap(&mut h, "Inicio");
    tap(&mut h, "Gestor de apps");
    let _ = h.get_by_label("Ficha de Música");
}

#[test]
fn una_tablet_ya_en_uso_recibe_musica_instalada() {
    // Lista guardada por la versión anterior (sin Música ni lista de apps conocidas).
    let dir = fresh_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("apps-instaladas.txt"), "ajustes\nnotas\nterminal\narchivos\napps\npdfcraft\n").unwrap();
    let app = OsApp::create_in(None, dir.clone());
    assert!(app.installed.contains(&AppId::Music), "la app nueva llega instalada");
    assert!(!app.installed.contains(&AppId::Paint), "lo que se desinstaló sigue desinstalado");
    // Si luego se desinstala, se recuerda.
    let mut app = app;
    app.uninstall(AppId::Music).unwrap();
    assert!(!OsApp::create_in(None, dir).installed.contains(&AppId::Music));
}
