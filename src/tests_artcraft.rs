// ---------- Las apps de ArtCraft con el resto del sistema ----------
// Se incluye dentro de tests.rs cuando la compilación trae GridCraft, WordCraft y DeckCraft.

#[test]
fn archivos_ofrece_abrir_cada_documento_en_su_app() {
    let mut h = tablet(LANDSCAPE);
    {
        // Los archivos de ejemplo aparecen la primera vez que cada app mira su biblioteca.
        let os = h.state_mut();
        os.grid.mirar();
        os.word.mirar();
        os.deck.mirar();
    }
    let casos = [
        ("Presupuesto de ejemplo.xlsx", AppId::Grid),
        ("Bienvenida a WordCraft.docx", AppId::Word),
        ("Bienvenida a DeckCraft.pptx", AppId::Deck),
    ];
    for (archivo, app) in casos {
        tap(&mut h, "Inicio");
        tap(&mut h, "Archivos");
        if h.state().files.cwd != "/home/usuario/Documentos" {
            tap(&mut h, "Documentos");
        }
        tap(&mut h, archivo);
        h.run_steps(2);
        tap(&mut h, &format!("Abrir en {}", app.name()));
        esperar_a_que(&mut h, "la app termine de abrir", |os| !os.word.ocupada() && !os.deck.ocupada());
        h.run_steps(3);
        let os = h.state();
        assert_eq!(os.current, Some(app), "{archivo}");
        let abierto = match app {
            AppId::Grid => os.grid.abierto.is_some(),
            AppId::Word => os.word.doc.is_some(),
            _ => os.deck.doc.is_some(),
        };
        assert!(abierto, "{archivo} debe quedar abierto en {}", app.name());
    }
}

#[test]
fn un_archivo_que_no_abre_se_avisa_y_no_bota_nada() {
    let mut h = tablet(LANDSCAPE);
    let docs = h.state().word.docs_dir.clone();
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("roto.docx"), b"esto no es un docx").unwrap();
    std::fs::write(docs.join("rota.pptx"), b"esto no es una presentacion").unwrap();
    // (Un texto con nombre de xlsx GridCraft lo abre como texto: manda el contenido. Uno que
    // empieza como xlsx y está cortado, no.)
    std::fs::write(docs.join("roto.xlsx"), b"PK\x03\x04\x14\x00\x00\x00\x08\x00 un libro cortado").unwrap();
    for (app, boton) in [("WordCraft", "Abrir roto"), ("DeckCraft", "Abrir rota"), ("GridCraft", "Abrir roto")] {
        tap(&mut h, "Inicio");
        tap(&mut h, app);
        h.run_steps(4);
        tap(&mut h, boton);
        esperar_a_que(&mut h, "la app termine de intentar abrirlo", |os| !os.word.ocupada() && !os.deck.ocupada());
        h.run_steps(3);
        let os = h.state();
        let (abierto, mensaje) = match app {
            "WordCraft" => (os.word.doc.is_some(), os.word.mensaje.clone()),
            "DeckCraft" => (os.deck.doc.is_some(), os.deck.mensaje.clone()),
            _ => (os.grid.abierto.is_some(), os.grid.mensaje.clone()),
        };
        assert!(!abierto, "{app}: nada queda abierto");
        assert!(mensaje.is_some_and(|(texto, es_error)| es_error && texto.starts_with("No se pudo abrir")), "{app}: lo dice en pantalla");
    }
}

#[test]
fn el_escritorio_cabe_con_las_apps_de_artcraft() {
    // Con dieciséis apps, en horizontal van en cinco columnas y ninguna pisa la barra de abajo.
    check_home_layout(LANDSCAPE);
    check_home_layout(PORTRAIT);
    assert_eq!(AppId::ALL.len(), 16);
}
