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
fn un_disco_en_su_carpeta_aparece_entero_y_en_orden() {
    let dir = fresh_dir().join("Música");
    let mut m = music::MusicState::new(dir.clone());
    m.scan();
    // Un WAV sin etiquetas: lo único que dice cuál es, es su nombre.
    let cancion = |ruta: std::path::PathBuf, segundos: u32| {
        let datos = 8000 * segundos;
        let mut w = b"RIFF".to_vec();
        w.extend((36 + datos).to_le_bytes());
        w.extend(b"WAVEfmt ");
        for v in [16u32, 0x0001_0001, 8000, 8000, 0x0008_0001] {
            w.extend(v.to_le_bytes());
        }
        w.extend(b"data");
        w.extend(datos.to_le_bytes());
        w.resize(w.len() + datos as usize, 128);
        std::fs::write(ruta, w).unwrap();
    };
    // Como lo deja quien copia un disco por USB: su carpeta, con carátula y lista, y otro doble.
    let disco = dir.join("Banda - Disco (1969) [MP3 320]");
    for (carpeta, nombre) in [("", "10. Diez.wav"), ("", "02. Dos.wav"), ("", "01 - Uno.wav"), ("Doble/CD1", "1) Abre.wav"), ("Doble/CD2", "1. Cierra.wav"), ("", ".oculta.wav")] {
        let donde = disco.join(carpeta);
        std::fs::create_dir_all(&donde).unwrap();
        cancion(donde.join(nombre), 2);
    }
    std::fs::write(disco.join("folder.jpg"), "x").unwrap();
    std::fs::write(disco.join("lista.m3u"), "01 - Uno.wav").unwrap();
    m.volver_a_mirar();
    m.ensure_scanned();
    let titulos: Vec<&str> = m.tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titulos[..3], ["Amanecer en Rust", "Bucle del kernel", "Lluvia en la tablet"], "las sueltas, primero");
    assert_eq!(titulos[3..], ["Uno", "Dos", "Diez", "Abre", "Cierra"], "y el disco en su orden, no por abecedario");
    assert_eq!((m.tracks[3].album.as_str(), m.tracks[7].album.as_str()), ("Banda - Disco (1969) [MP3 320]", "CD2"));
    // Suena una, y llegan y se van otras: sigue siendo la misma.
    m.audio_off = true;
    m.play_index(4, 0.0);
    cancion(disco.join("03. Tres.wav"), 2);
    std::fs::remove_file(disco.join("01 - Uno.wav")).unwrap();
    m.volver_a_mirar();
    m.ensure_scanned();
    assert_eq!(m.track().unwrap().title, "Dos");
    assert_eq!(m.tracks[3..].iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Dos", "Tres", "Diez", "Abre", "Cierra"]);
    // Un archivo que cambió se lee de nuevo; una canción que empieza con un número lo conserva.
    cancion(disco.join("10. Diez.wav"), 5);
    cancion(disco.join("99 globos.wav"), 2);
    m.volver_a_mirar();
    m.ensure_scanned();
    assert_eq!(m.tracks.iter().find(|t| t.title == "Diez").unwrap().secs, 5.0);
    assert!(m.tracks.iter().any(|t| t.title == "99 globos"));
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

#[test]
fn los_audifonos_tienen_su_volumen_y_al_sacarlos_la_musica_se_pausa() {
    let dir = std::env::temp_dir().join(format!("oxido-audifonos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut m = crate::music::MusicState::new(dir.clone());
    m.audio_off = true;
    m.ensure_scanned();
    m.set_volume(1.0);
    m.play_index(0, 0.0);
    // Al ponerlos, la canción sigue donde iba, y más bajo que por los parlantes.
    m.usar_salida(crate::plataforma::Destino::Audifonos, 2.0);
    assert!(m.playing && m.con_audifonos());
    assert!(m.volume < 0.5, "no parten al volumen de los parlantes: {}", m.volume);
    assert!((m.position(3.0) - 3.0).abs() < 0.01);
    m.set_volume(0.6);
    // Al sacarlos se pausa, y los parlantes vuelven a su volumen.
    m.usar_salida(crate::plataforma::Destino::Parlante, 4.0);
    assert!(!m.playing && !m.con_audifonos());
    assert_eq!(m.volume, 1.0);
    assert!((m.position(9.0) - 4.0).abs() < 0.01, "queda en el momento en que se sacaron");
    // De nuevo puestos: recuerdan el suyo, y no se pone a sonar sola.
    m.usar_salida(crate::plataforma::Destino::Audifonos, 10.0);
    assert!(!m.playing);
    assert_eq!(m.volume, 0.6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn el_volumen_que_pone_el_aparato_no_se_mezcla_con_el_de_la_tablet() {
    use crate::plataforma::Destino;
    let mut m = music::MusicState::new(fresh_dir().join("Música"));
    m.usar_salida(Destino::Bluetooth, 0.0);
    let antes = m.volumenes();
    m.volumen_del_aparato(Some(0.9));
    assert_eq!((m.volume, m.volumenes()), (0.9, antes), "el suyo se muestra, pero no se guarda como propio");
    m.set_volume(0.3);
    m.usar_salida(Destino::Parlante, 0.0);
    assert_eq!(m.volume, antes[0]);
    // El siguiente, que no se deja manejar, parte con el volumen de siempre.
    m.usar_salida(Destino::Bluetooth, 0.0);
    assert_eq!(m.volume, music::VOLUMEN_DE_BLUETOOTH);
}
