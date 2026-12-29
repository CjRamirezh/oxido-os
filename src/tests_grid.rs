// ---------- GridCraft (motor real): solo en la compilación que lo trae ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas (tablet, tap, tap_at…).

/// Abre GridCraft desde el escritorio y el libro de ejemplo desde la biblioteca.
fn abrir_presupuesto(h: &mut Harness<'static, OsApp>) {
    tap(h, "GridCraft");
    assert_eq!(h.state().current, Some(AppId::Grid));
    h.run_steps(4);
    tap(h, "Abrir Presupuesto de ejemplo");
    h.run_steps(4);
}

/// Toca una celda de la hoja abierta (fila y columna desde cero).
fn tocar_celda(h: &mut Harness<'static, OsApp>, fila: u32, col: u32) {
    let r = h.state().grid.rect_de_celda(fila, col).expect("hay una hoja abierta");
    tap_at(h, r.center());
}

#[test]
fn gridcraft_abre_un_libro_y_su_motor_calcula() {
    let mut h = tablet(LANDSCAPE);
    abrir_presupuesto(&mut h);
    let g = &h.state().grid;
    assert!(g.abierto.is_some(), "el libro debe abrirse: {:?}", g.mensaje);
    assert_eq!(g.texto(2, 0), "Concepto");
    // Los totales los calcula el motor al abrir: no vienen escritos en el archivo de ejemplo.
    assert_eq!(g.texto(9, 1), "850,000");
    assert_eq!(g.texto(9, 2), "844,900");
    assert_eq!(g.texto(9, 3), "5,100");
    assert_eq!(g.texto_de_entrada(9, 1), "=SUM(B4:B9)");
    assert!(!g.sucio());
}

#[test]
fn gridcraft_se_escribe_en_una_celda_y_recalcula() {
    let mut h = tablet(LANDSCAPE);
    abrir_presupuesto(&mut h);
    // Tocar una celda la elige y muestra arriba lo que tiene.
    tocar_celda(&mut h, 4, 2);
    assert_eq!(h.state().grid.sel, (4, 2));
    assert_eq!(h.state().grid.entrada, "241500");
    // Se escribe otro número en la barra de entrada y se acepta con el botón.
    let campo = h.get_by_label("Contenido de la celda").rect();
    tap_at(&mut h, campo.center());
    h.key_combination_modifiers(egui::Modifiers::COMMAND, &[Key::A]);
    h.step();
    h.event(Event::Text("200000".into()));
    h.step();
    assert!(h.state().grid.editando);
    tap(&mut h, "Escribir en la celda");
    h.run_steps(3);
    let g = &h.state().grid;
    assert_eq!(g.texto(4, 2), "200,000");
    assert_eq!(g.texto(4, 3), "20,000", "la diferencia de esa fila");
    assert_eq!(g.texto(9, 2), "803,400", "el total de la columna");
    assert!(g.sucio());
    // Deshacer devuelve el valor de antes; rehacer, el nuevo.
    tap(&mut h, "Deshacer");
    assert_eq!(h.state().grid.texto(4, 2), "241,500");
    tap(&mut h, "Rehacer");
    assert_eq!(h.state().grid.texto(4, 2), "200,000");
}

#[test]
fn gridcraft_con_intro_se_sigue_escribiendo_en_la_celda_de_abajo() {
    let mut h = tablet(LANDSCAPE);
    abrir_presupuesto(&mut h);
    tocar_celda(&mut h, 12, 0);
    let campo = h.get_by_label("Contenido de la celda").rect();
    tap_at(&mut h, campo.center());
    type_line(&mut h, "uno");
    h.run_steps(2);
    assert_eq!(h.state().grid.texto(12, 0), "uno");
    assert_eq!(h.state().grid.sel, (13, 0), "Intro baja a la celda siguiente");
    // Sin tocar nada más, lo que se escribe va a esa celda.
    type_line(&mut h, "dos");
    h.run_steps(2);
    assert_eq!(h.state().grid.texto(13, 0), "dos");
    // Volver a una celda con contenido y aceptar con Intro deja marcado lo de la siguiente:
    // escribir lo reemplaza en vez de agregarse al final.
    tocar_celda(&mut h, 11, 0);
    let campo = h.get_by_label("Contenido de la celda").rect();
    tap_at(&mut h, campo.center());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().grid.sel, (12, 0));
    assert_eq!(h.state().grid.entrada, "uno");
    type_line(&mut h, "otro");
    h.run_steps(2);
    assert_eq!(h.state().grid.texto(12, 0), "otro", "reemplaza, no agrega");
}

#[test]
fn gridcraft_entiende_formulas_y_numeros_a_la_espanola() {
    let dir = fresh_dir();
    let mut g = gridapp::GridState::new(dir.join("Documentos"));
    g.nueva();
    let escribir = |g: &mut gridapp::GridState, fila: u32, texto: &str| {
        g.elegir(fila, 0);
        g.entrada = texto.to_string();
        g.escribir().unwrap_or_else(|e| panic!("{texto}: {e}"));
    };
    escribir(&mut g, 0, "12,5");
    escribir(&mut g, 1, "7.5");
    escribir(&mut g, 2, "=SUMA(A1:A2)");
    escribir(&mut g, 3, "=SUM(A1,A2)");
    escribir(&mut g, 4, "=SI(A3>10;\"mucho\";\"poco\")");
    escribir(&mut g, 5, "hola, mundo");
    assert_eq!(g.texto(0, 0), "12.5", "la coma decimal se entiende como número");
    assert_eq!(g.texto(2, 0), "20");
    assert_eq!(g.texto(3, 0), "20");
    assert_eq!(g.texto(4, 0), "mucho");
    assert_eq!(g.texto(5, 0), "hola, mundo", "un texto con coma sigue siendo texto");
    // Una fórmula que no se entiende no cambia la celda y lo dice.
    g.elegir(6, 0);
    g.entrada = "=SUMA(".to_string();
    g.entrada.push_str("A1;;;)))");
    assert!(g.escribir().is_err());
    assert_eq!(g.texto(6, 0), "");
}

#[test]
fn gridcraft_guarda_y_vuelve_a_abrir() {
    let dir = fresh_dir();
    let docs = dir.join("Documentos");
    let mut g = gridapp::GridState::new(docs.clone());
    g.nueva();
    g.elegir(0, 0);
    g.entrada = "21".into();
    g.escribir().unwrap();
    g.elegir(1, 0);
    g.entrada = "=A1*2".into();
    g.escribir().unwrap();
    assert!(g.sucio());
    let guardado = g.guardar().unwrap();
    assert_eq!(guardado, docs.join("Hoja nueva.xlsx"));
    assert!(!g.sucio(), "guardado, ya no hay cambios pendientes");
    // Otro libro nuevo no pisa al anterior.
    g.nueva();
    assert_eq!(g.guardar().unwrap(), docs.join("Hoja nueva (2).xlsx"));
    // Se abre de nuevo desde el disco, con otro motor.
    let mut otra = gridapp::GridState::new(docs.clone());
    otra.abrir(&guardado).unwrap();
    assert_eq!(otra.texto(1, 0), "42");
    assert_eq!(otra.texto_de_entrada(1, 0), "=A1*2");
    otra.mirar();
    let nombres: Vec<&str> = otra.biblioteca.iter().map(|e| e.nombre.as_str()).collect();
    assert!(nombres.contains(&"Hoja nueva") && nombres.contains(&"Presupuesto de ejemplo"), "{nombres:?}");
}

#[test]
fn gridcraft_abre_csv_y_lo_guarda_como_xlsx_sin_tocar_el_original() {
    let dir = fresh_dir();
    let docs = dir.join("Documentos");
    std::fs::create_dir_all(&docs).unwrap();
    let csv = docs.join("Notas del curso.csv");
    std::fs::write(&csv, "nombre,nota\nAna,6.5\nLuis,5.5\n").unwrap();
    let mut g = gridapp::GridState::new(docs.clone());
    g.abrir(&csv).unwrap();
    assert_eq!(g.texto(1, 0), "Ana");
    g.elegir(3, 1);
    g.entrada = "=PROMEDIO(B2:B3)".into();
    g.escribir().unwrap();
    assert_eq!(g.texto(3, 1), "6");
    let guardado = g.guardar().unwrap();
    assert_eq!(guardado, docs.join("Notas del curso.xlsx"));
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), "nombre,nota\nAna,6.5\nLuis,5.5\n", "el csv queda como estaba");
}

#[test]
fn gridcraft_atras_pregunta_antes_de_perder_cambios() {
    let mut h = tablet(LANDSCAPE);
    abrir_presupuesto(&mut h);
    tap(&mut h, "Atrás");
    h.run_steps(2);
    assert!(h.state().grid.abierto.is_none(), "sin cambios, atrás vuelve a la biblioteca");
    assert_eq!(h.state().current, Some(AppId::Grid));
    tap(&mut h, "Abrir Presupuesto de ejemplo");
    h.run_steps(3);
    {
        let g = &mut h.state_mut().grid;
        g.elegir(0, 5);
        g.entrada = "algo".into();
        g.escribir().unwrap();
    }
    h.run_steps(2);
    tap(&mut h, "Atrás");
    h.run_steps(2);
    assert!(h.state().grid.confirmar_cierre, "con cambios, pregunta");
    tap(&mut h, "Salir sin guardar");
    h.run_steps(2);
    assert!(h.state().grid.abierto.is_none());
}

#[test]
fn gridcraft_dibuja_los_graficos_y_los_bordes_del_libro() {
    let mut h = tablet(LANDSCAPE);
    abrir_presupuesto(&mut h);
    assert_eq!(h.state().grid.graficos(), 1, "el libro de ejemplo trae un gráfico");
    // Dibujar la hoja con su gráfico y sus bordes no falla ni deja avisos.
    h.run_steps(5);
    assert!(h.state().grid.mensaje.is_none());
    // El gráfico sigue a los datos: lo arma el motor con las celdas de ese momento.
    let dir = fresh_dir();
    let mut g = gridapp::GridState::new(dir.join("Documentos"));
    g.mirar();
    g.abrir(&dir.join("Documentos").join("Presupuesto de ejemplo.xlsx")).unwrap();
    let antes = g.formas_del_grafico(0).expect("el gráfico se arma");
    assert!(antes.barras >= 12, "seis conceptos por dos series: {antes:?}");
    assert!(antes.textos.iter().any(|t| t == "Previsto y gastado"), "{antes:?}");
    assert!(antes.textos.iter().any(|t| t == "Arriendo"), "los nombres del eje salen de las celdas: {antes:?}");
    g.elegir(3, 0);
    g.entrada = "Alquiler".into();
    g.escribir().unwrap();
    let despues = g.formas_del_grafico(0).unwrap();
    assert!(despues.textos.iter().any(|t| t == "Alquiler") && !despues.textos.iter().any(|t| t == "Arriendo"), "{despues:?}");
}

#[test]
fn gridcraft_se_puede_quitar_y_volver_a_poner() {
    quita_y_pone_desde_el_gestor(AppId::Grid);
}
