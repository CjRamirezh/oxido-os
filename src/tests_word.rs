// ---------- WordCraft (lectores, paginador y dibujante reales): solo en la compilación que lo trae ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas (tablet, tap, tap_at…).

/// Abre WordCraft desde el escritorio y el documento de ejemplo desde la biblioteca.
fn abrir_bienvenida_de_wordcraft(h: &mut Harness<'static, OsApp>) {
    tap(h, "WordCraft");
    assert_eq!(h.state().current, Some(AppId::Word));
    h.run_steps(4);
    tap(h, "Abrir Bienvenida a WordCraft");
    esperar_a_que(h, "WordCraft termine de abrir", |os| !os.word.ocupada());
    h.run_steps(6);
}

#[test]
fn wordcraft_abre_pagina_y_dibuja_un_docx() {
    let mut h = tablet(LANDSCAPE);
    abrir_bienvenida_de_wordcraft(&mut h);
    let w = &h.state().word;
    let d = w.doc.as_ref().unwrap_or_else(|| panic!("el documento debe abrirse: {:?}", w.mensaje));
    assert!(d.paginas() >= 1);
    let (ancho, alto) = d.tamano(0).unwrap();
    assert!(ancho > 400.0 && alto > ancho, "una hoja vertical: {ancho}×{alto}");
    // El texto de la página sale del paginador, renglón por renglón.
    let texto = d.texto_de_pagina(0);
    assert!(texto.contains("Bienvenida a WordCraft"), "{texto}");
    // Los títulos del documento, con su nivel.
    let titulos: Vec<(u8, &str)> = d.esquema.iter().map(|t| (t.nivel, t.texto.as_str())).collect();
    assert_eq!(titulos, [(1, "Bienvenida a WordCraft"), (2, "Qué documentos abre"), (2, "Cómo se usa"), (2, "Lo que todavía no hace")]);
}

#[test]
fn wordcraft_dibuja_la_pagina_con_tinta() {
    // Una página dibujada tiene letras: no es toda blanca ni toda de un color.
    let dir = fresh_dir();
    let mut w = wordapp::WordState::new(dir.join("Documentos"), dir.join("Tipografías"));
    w.mirar();
    let ejemplo = dir.join("Documentos").join("Bienvenida a WordCraft.docx");
    w.abrir(&ejemplo).unwrap();
    let (oscuros, total) = w.tinta_de_pagina(0, 1.0).expect("la página se dibuja");
    assert!(total > 300_000, "una página a tamaño real: {total} píxeles");
    let parte = oscuros as f64 / total as f64;
    assert!(parte > 0.005 && parte < 0.4, "parte de la página con tinta: {parte}");
}

#[test]
fn wordcraft_busca_y_salta_por_el_esquema() {
    let mut h = tablet(LANDSCAPE);
    abrir_bienvenida_de_wordcraft(&mut h);
    tap(&mut h, "Buscar");
    let campo = h.get_by_label("Texto a buscar").rect();
    tap_at(&mut h, campo.center());
    h.event(Event::Text("markdown".into()));
    h.step();
    tap(&mut h, "Buscar en el documento");
    h.run_steps(2);
    let w = &h.state().word;
    assert_eq!(w.buscado.as_deref(), Some("markdown"));
    assert!(!w.hallazgos.is_empty() && w.hallazgos.iter().all(|x| x.trozo.to_lowercase().contains("markdown")), "se encuentra sin distinguir mayúsculas");
    tap(&mut h, "Resultado 1 página 1");
    h.run_steps(2);
    assert_eq!(h.state().word.pagina, 0);
    // El esquema lista los títulos; tocar uno lleva a su página.
    tap(&mut h, "Esquema");
    h.run_steps(2);
    tap(&mut h, "Cómo se usa   ·  1");
    h.run_steps(2);
    assert_eq!(h.state().word.pagina, 0);
    // Atrás cierra primero el panel y después el documento.
    tap(&mut h, "Atrás");
    assert_eq!(h.state().word.panel, wordapp::Panel::Ninguno);
    assert!(h.state().word.doc.is_some());
    tap(&mut h, "Atrás");
    assert!(h.state().word.doc.is_none());
    assert_eq!(h.state().current, Some(AppId::Word));
}

#[test]
fn wordcraft_abre_otros_formatos() {
    let dir = fresh_dir();
    let docs = dir.join("Documentos");
    std::fs::create_dir_all(&docs).unwrap();
    let casos: [(&str, &[u8]); 4] = [
        ("apuntes.md", b"# Apuntes\n\nUn parrafo con **negrita**.\n\n## Segunda parte\n\nOtro parrafo.\n"),
        ("carta.txt", b"Estimada Ana:\n\nTe escribo desde la tablet.\n"),
        ("pagina.html", b"<html><body><h1>Titulo</h1><p>Un parrafo de la pagina.</p></body></html>"),
        ("nota.rtf", b"{\\rtf1\\ansi{\\fonttbl{\\f0 Arial;}}\\f0\\fs24 Hola desde un archivo RTF.\\par}"),
    ];
    let mut w = wordapp::WordState::new(docs.clone(), dir.join("Tipografías"));
    for (nombre, contenido) in casos {
        let ruta = docs.join(nombre);
        std::fs::write(&ruta, contenido).unwrap();
        w.abrir(&ruta).unwrap_or_else(|e| panic!("{nombre}: {e}"));
        let d = w.doc.as_ref().unwrap();
        assert!(d.paginas() >= 1, "{nombre}");
        assert!(!d.texto_de_pagina(0).trim().is_empty(), "{nombre}: la página tiene texto");
    }
    // Un archivo que dice ser docx y no lo es: se rechaza con un mensaje, sin caerse.
    let falso = docs.join("roto.docx");
    std::fs::write(&falso, b"esto no es un docx").unwrap();
    assert!(w.abrir(&falso).is_err());
    assert!(w.doc.is_some(), "un archivo que no abre no cierra el que estaba abierto");
    // La biblioteca los lista a todos (y al de ejemplo).
    w.mirar();
    assert_eq!(w.biblioteca.len(), 6, "{:?}", w.biblioteca.iter().map(|e| &e.nombre).collect::<Vec<_>>());
}

#[test]
fn wordcraft_se_puede_quitar_y_volver_a_poner() {
    quita_y_pone_desde_el_gestor(AppId::Word);
}
