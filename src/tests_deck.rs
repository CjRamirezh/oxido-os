// ---------- DeckCraft (lectores, dibujante y control de la presentación reales) ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas (tablet, tap, tap_at…).

/// Abre DeckCraft desde el escritorio y la presentación de ejemplo desde la biblioteca.
fn abrir_bienvenida_de_deckcraft(h: &mut Harness<'static, OsApp>) {
    tap(h, "DeckCraft");
    assert_eq!(h.state().current, Some(AppId::Deck));
    h.run_steps(4);
    tap(h, "Abrir Bienvenida a DeckCraft");
    esperar_a_que(h, "DeckCraft termine de abrir", |os| !os.deck.ocupada());
    h.run_steps(6);
}

#[test]
fn deckcraft_abre_un_pptx_y_muestra_sus_diapositivas() {
    let mut h = tablet(LANDSCAPE);
    abrir_bienvenida_de_deckcraft(&mut h);
    let k = &h.state().deck;
    let d = k.doc.as_ref().unwrap_or_else(|| panic!("la presentación debe abrirse: {:?}", k.mensaje));
    assert_eq!(d.diapositivas(), 5);
    assert_eq!(d.titulo(0), "Bienvenida a DeckCraft");
    assert_eq!(d.titulo(4), "Un gráfico de muestra");
    assert!(d.notas(0).contains("notas del orador"));
    assert!(d.notas(1).trim().is_empty());
    let (w, alto) = d.tamano();
    assert!((w / alto - 16.0 / 9.0).abs() < 0.01, "diapositivas de 16:9: {w}×{alto}");
    // Tocar una miniatura lleva a esa diapositiva; los botones de los lados, a la de al lado.
    tap(&mut h, "Diapositiva 3: Cómo se usa");
    h.run_steps(3);
    assert_eq!(h.state().deck.actual, 2);
    tap(&mut h, "Diapositiva siguiente");
    h.run_steps(3);
    assert_eq!(h.state().deck.actual, 3);
    tap(&mut h, "Diapositiva anterior");
    assert_eq!(h.state().deck.actual, 2);
}

#[test]
fn deckcraft_dibuja_la_diapositiva_con_tinta() {
    let dir = fresh_dir();
    let mut k = deckapp::DeckState::new(dir.join("Documentos"), dir.join("Tipografías"));
    k.mirar();
    k.abrir(&dir.join("Documentos").join("Bienvenida a DeckCraft.pptx")).unwrap();
    // La del gráfico tiene barras de color y letras; la del título, solo letras.
    let (con_color, total) = k.tinta_de_diapositiva(4, 960).expect("la diapositiva se dibuja");
    assert_eq!(total, 960 * 540);
    let parte = con_color as f64 / total as f64;
    assert!(parte > 0.03 && parte < 0.6, "parte de la diapositiva del gráfico que no es fondo: {parte}");
    let (con_color, _) = k.tinta_de_diapositiva(0, 960).unwrap();
    assert!(con_color > 500, "el título se dibuja: {con_color} píxeles");
}

/// En qué diapositiva y en qué paso va la presentación.
fn donde_va(h: &Harness<'static, OsApp>) -> Option<(usize, usize)> {
    h.state().deck.presentando.as_ref().map(|m| (m.show.slide, m.show.step))
}

#[test]
fn deckcraft_presenta_a_pantalla_completa_y_vuelve() {
    let mut h = tablet(LANDSCAPE);
    abrir_bienvenida_de_deckcraft(&mut h);
    tap(&mut h, "Diapositiva 3: Cómo se usa");
    h.run_steps(2);
    tap(&mut h, "Presentar");
    h.run_steps(3);
    assert_eq!(donde_va(&h), Some((2, 0)), "parte en la diapositiva que se estaba viendo");
    // Mientras se presenta, lo de atrás no se toca: la barra del sistema queda tapada.
    tap(&mut h, "Paso siguiente");
    h.run_steps(2);
    assert_eq!(donde_va(&h), Some((3, 0)));
    // La diapositiva 4 tiene cuatro renglones que entran de a uno: cuatro toques sin cambiar de
    // diapositiva, y el quinto pasa a la siguiente.
    for paso in 1..=4 {
        tap(&mut h, "Paso siguiente");
        h.run_steps(2);
        assert_eq!(donde_va(&h), Some((3, paso)));
    }
    tap(&mut h, "Paso anterior");
    h.run_steps(2);
    assert_eq!(donde_va(&h), Some((3, 3)), "atrás deshace el último renglón");
    tap(&mut h, "Paso siguiente");
    tap(&mut h, "Paso siguiente");
    h.run_steps(2);
    assert_eq!(donde_va(&h), Some((4, 0)));
    // Pasada la última viene la pantalla de fin, y un toque más termina.
    tap(&mut h, "Paso siguiente");
    h.run_steps(2);
    assert!(h.state().deck.presentando.as_ref().is_some_and(|m| m.show.ended), "pantalla de fin");
    tap(&mut h, "Paso siguiente");
    h.run_steps(2);
    assert!(h.state().deck.presentando.is_none());
    assert_eq!(h.state().deck.actual, 4, "queda en la última que mostró");
    assert_eq!(h.state().current, Some(AppId::Deck));
    // La equis termina en cualquier momento.
    tap(&mut h, "Presentar");
    h.run_steps(2);
    tap(&mut h, "Terminar la presentación");
    h.run_steps(2);
    assert!(h.state().deck.presentando.is_none());
}

#[test]
fn deckcraft_al_presentar_lo_que_entra_con_un_toque_no_se_ve_antes() {
    let dir = fresh_dir();
    let mut k = deckapp::DeckState::new(dir.join("Documentos"), dir.join("Tipografías"));
    k.mirar();
    k.abrir(&dir.join("Documentos").join("Bienvenida a DeckCraft.pptx")).unwrap();
    assert_eq!(k.pasos(3), 4, "los cuatro renglones de la diapositiva 4");
    assert_eq!(k.pasos(0), 0);
    // Con cada paso hay un renglón más dibujado; con todos, lo mismo que la diapositiva entera.
    let tinta: Vec<usize> = (0..=4).map(|paso| k.tinta_del_paso(3, Some(paso), 960).unwrap().0).collect();
    assert!(tinta[0] > 300, "el título está desde el principio: {tinta:?}");
    assert!(tinta.windows(2).all(|par| par[1] > par[0] + 200), "cada paso agrega un renglón: {tinta:?}");
    assert_eq!(tinta[4], k.tinta_de_diapositiva(3, 960).unwrap().0);
}

#[test]
fn deckcraft_salta_las_ocultas_y_rechaza_lo_que_no_es_presentacion() {
    let dir = fresh_dir();
    let docs = dir.join("Documentos");
    let mut k = deckapp::DeckState::new(docs.clone(), dir.join("Tipografías"));
    k.mirar();
    k.abrir(&docs.join("Bienvenida a DeckCraft.pptx")).unwrap();
    k.ocultar_para_probar(1);
    k.presentar();
    k.avanzar();
    assert_eq!(k.presentando.as_ref().map(|m| m.show.slide), Some(2), "la oculta no sale al presentar");
    k.retroceder();
    assert_eq!(k.presentando.as_ref().map(|m| m.show.slide), Some(0));
    k.dejar_de_presentar();
    // Un archivo que no es una presentación.
    let falso = docs.join("roto.pptx");
    std::fs::write(&falso, b"esto no es una presentacion").unwrap();
    assert!(k.abrir(&falso).is_err());
    assert!(k.doc.is_some(), "un archivo que no abre no cierra el que estaba abierto");
}

#[test]
fn deckcraft_se_puede_quitar_y_volver_a_poner() {
    quita_y_pone_desde_el_gestor(AppId::Deck);
}
