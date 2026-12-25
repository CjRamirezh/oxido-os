// ---------- PDFCraft (motor real) y gestor de apps ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas (tablet, tap, swipe…).

/// Abre PDFCraft desde el escritorio y el documento de bienvenida desde la biblioteca.
fn open_welcome(h: &mut Harness<'static, OsApp>) {
    tap(h, "PDFCraft");
    assert_eq!(h.state().current, Some(AppId::Pdf));
    h.run_steps(4);
    tap(h, "Abrir Bienvenida a PDFCraft");
    h.run_steps(6);
}

#[test]
fn pdfcraft_abre_y_dibuja_un_pdf_con_su_motor() {
    let mut h = tablet(LANDSCAPE);
    open_welcome(&mut h);
    let s = h.state();
    assert!(s.pdf.doc.is_some(), "el documento debe abrirse: {:?}", s.pdf.message);
    assert_eq!(s.pdf.doc_pages(), 4);
    assert_eq!(s.pdf.view, pdfapp::PdfView::Read);
    // Tamaño A4 leído por el motor.
    let (w, hh) = s.pdf.page_size(0).unwrap();
    assert!((w - 595.0).abs() < 1.0 && (hh - 842.0).abs() < 1.0, "A4: {w}×{hh}");
    // Las miniaturas se tocan para saltar de página.
    tap(&mut h, "Página 3");
    h.run_steps(4);
    assert_eq!(h.state().pdf.page, 2, "tocar la miniatura 3 lleva a la página 3");
    tap(&mut h, "Página siguiente");
    h.run_steps(4);
    assert_eq!(h.state().pdf.page, 3);
}

#[test]
fn pdfcraft_busca_texto_y_muestra_marcadores() {
    let mut h = tablet(LANDSCAPE);
    open_welcome(&mut h);
    tap(&mut h, "Buscar");
    let field = h.get_by_label("Texto a buscar").rect();
    tap_at(&mut h, field.center());
    h.event(Event::Text("tablet".into()));
    h.step();
    tap(&mut h, "Buscar en el documento");
    let pages: std::collections::BTreeSet<usize> = h.state().pdf.hits.iter().map(|x| x.page).collect();
    assert_eq!(pages, [2usize, 3].into_iter().collect(), "«tablet» está en las páginas 3 y 4");
    assert!(h.state().pdf.hits.iter().all(|x| !x.rects.is_empty() && x.snippet.to_lowercase().contains("tablet")));
    tap(&mut h, "Resultado 1 página 3");
    h.run_steps(3);
    assert_eq!(h.state().pdf.page, 2);
    // Marcadores escritos en el PDF de ejemplo.
    tap(&mut h, "Marcadores");
    let _ = h.get_by_label("Organizar páginas   ·  2");
}

#[test]
fn pdfcraft_organiza_paginas_deshace_y_guarda() {
    let mut h = tablet(LANDSCAPE);
    open_welcome(&mut h);
    tap(&mut h, "Organizar");
    assert_eq!(h.state().pdf.view, pdfapp::PdfView::Organize);
    tap(&mut h, "Elegir página 1");
    assert!(h.state().pdf.selected.contains(&0));
    tap(&mut h, "Girar");
    let (w, hh) = h.state().pdf.page_size(0).unwrap();
    assert!(w > hh, "tras girar, la página 1 queda apaisada");
    tap(&mut h, "Ninguna");
    tap(&mut h, "Elegir página 2");
    tap(&mut h, "Borrar");
    assert_eq!(h.state().pdf.doc_pages(), 3);
    assert!(h.state().pdf.dirty());
    tap(&mut h, "Deshacer");
    assert_eq!(h.state().pdf.doc_pages(), 4, "deshacer recupera la página");
    tap(&mut h, "Elegir página 4");
    tap(&mut h, "Duplicar");
    assert_eq!(h.state().pdf.doc_pages(), 5);
    tap(&mut h, "En blanco");
    assert_eq!(h.state().pdf.doc_pages(), 6);
    tap(&mut h, "Guardar");
    assert!(!h.state().pdf.dirty(), "guardado: {:?}", h.state().pdf.message);
    // Lo guardado es un PDF válido que el motor vuelve a abrir con los cambios.
    let path = h.state().pdf.doc.as_ref().unwrap().path.clone();
    let mut again = pdfapp::PdfState::new(path.parent().unwrap().to_path_buf());
    again.open(&path, None).unwrap();
    assert_eq!(again.doc_pages(), 6);
    let (w, hh) = again.page_size(0).unwrap();
    assert!(w > hh, "el giro quedó guardado en el archivo");
}

#[test]
fn pdfcraft_extrae_y_combina() {
    let mut h = tablet(LANDSCAPE);
    open_welcome(&mut h);
    tap(&mut h, "Organizar");
    tap(&mut h, "Elegir página 2");
    tap(&mut h, "Elegir página 3");
    tap(&mut h, "Extraer");
    let dir = h.state().pdf.docs_dir.clone();
    let out = dir.join("Bienvenida a PDFCraft (páginas).pdf");
    assert!(out.exists(), "el extracto se guarda en la biblioteca: {:?}", h.state().pdf.message);
    let mut x = pdfapp::PdfState::new(dir.clone());
    x.open(&out, None).unwrap();
    assert_eq!(x.doc_pages(), 2);
    // Combinar: añadir la ficha técnica (2 páginas) al final.
    tap(&mut h, "Combinar");
    tap(&mut h, "Elegir Ficha técnica SM-T510");
    assert_eq!(h.state().pdf.doc_pages(), 6, "{:?}", h.state().pdf.message);
}

#[test]
fn pdfcraft_atras_vuelve_a_la_biblioteca_y_avisa_si_hay_cambios() {
    let mut h = tablet(LANDSCAPE);
    open_welcome(&mut h);
    tap(&mut h, "Organizar");
    tap(&mut h, "Elegir página 1");
    tap(&mut h, "Girar");
    tap(&mut h, "Atrás");
    assert_eq!(h.state().pdf.view, pdfapp::PdfView::Read);
    tap(&mut h, "Atrás");
    assert!(h.state().pdf.confirm_close, "con cambios sin guardar, pregunta antes de cerrar");
    tap(&mut h, "Descartar cambios");
    assert_eq!(h.state().pdf.view, pdfapp::PdfView::Library);
    assert!(h.state().pdf.doc.is_none());
}

#[test]
fn pdfcraft_se_ve_en_vertical() {
    let mut h = tablet(PORTRAIT);
    open_welcome(&mut h);
    assert_eq!(h.state().pdf.doc_pages(), 4);
    tap(&mut h, "Organizar");
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(PORTRAIT[0], PORTRAIT[1]));
    for k in ["Girar", "Borrar", "Extraer", "Elegir todas", "Elegir página 1"] {
        assert!(screen.contains_rect(h.get_by_label(k).rect()), "{k} se sale de la pantalla en vertical");
    }
}

#[test]
fn gestor_quita_y_pone_apps_y_lo_recuerda() {
    let dir = fresh_dir();
    let mut app = OsApp::create_in(None, dir.clone());
    app.phase = Phase::Desktop;
    let mut h = tablet_with(app, LANDSCAPE);
    h.run_steps(3);
    tap(&mut h, "Gestor de apps");
    assert_eq!(h.state().current, Some(AppId::Store));
    // Desinstalar pide confirmación (segundo toque).
    tap(&mut h, "Desinstalar PDFCraft");
    assert!(h.state().is_installed(AppId::Pdf));
    tap(&mut h, "Sí, desinstalar PDFCraft");
    assert!(!h.state().is_installed(AppId::Pdf));
    tap(&mut h, "Inicio");
    assert!(h.query_by_label("PDFCraft").is_none(), "ya no está en el escritorio");
    // Un reinicio del sistema lo recuerda.
    assert!(!OsApp::create_in(None, dir.clone()).installed.contains(&AppId::Pdf));
    // Volver a instalarla desde «Disponibles».
    tap(&mut h, "Gestor de apps");
    tap(&mut h, "Disponibles");
    tap(&mut h, "Instalar PDFCraft");
    assert!(!h.state().store.installing.is_empty(), "se está instalando");
    h.run_steps(120);
    assert!(h.state().is_installed(AppId::Pdf));
    assert!(OsApp::create_in(None, dir).installed.contains(&AppId::Pdf));
    tap(&mut h, "Inicio");
    tap(&mut h, "PDFCraft");
    assert_eq!(h.state().current, Some(AppId::Pdf));
}

#[test]
fn gestor_ficha_detener_y_apps_del_sistema() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Notas");
    tap(&mut h, "Inicio");
    tap(&mut h, "Gestor de apps");
    assert!(h.query_by_label("Desinstalar Ajustes").is_none(), "las apps del sistema no se quitan");
    assert!(h.state_mut().uninstall(AppId::Settings).is_err());
    tap(&mut h, "Ficha de Notas");
    assert_eq!(h.state().store.detail, Some(AppId::Notes));
    tap(&mut h, "Detener");
    assert!(!h.state().open.contains(&AppId::Notes));
    tap(&mut h, "Borrar datos");
    tap(&mut h, "Toca otra vez para borrar los datos");
    assert!(h.state().notes.is_empty());
    tap(&mut h, "Atrás");
    assert_eq!(h.state().store.detail, None);
    tap(&mut h, "Almacenamiento");
    let _ = h.get_by_label("Lo que más ocupa");
}

#[test]
fn terminal_pone_y_quita_apps() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Terminal");
    type_line(&mut h, "desinstalar calculadora");
    assert!(!h.state().is_installed(AppId::Calc));
    type_line(&mut h, "abrir calculadora");
    assert!(h.state().term.lines.last().unwrap().contains("no está instalada"));
    type_line(&mut h, "desinstalar ajustes");
    assert!(h.state().term.lines.last().unwrap().contains("no se puede desinstalar"));
    type_line(&mut h, "instalar calculadora");
    h.run_steps(120);
    assert!(h.state().is_installed(AppId::Calc));
    type_line(&mut h, "apps");
    assert!(h.state().term.lines.iter().any(|l| l.contains("PDFCraft")));
}
