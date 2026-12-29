// ---------- Gestor de apps ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas (tablet, tap, swipe…).

#[test]
fn gestor_quita_y_pone_apps_y_lo_recuerda() {
    quita_y_pone_desde_el_gestor(AppId::Calc);
}

/// Desinstala una app desde el Gestor de apps, comprueba que se recuerda, y la vuelve a instalar.
/// Desliza la lista hacia arriba hasta que lo que tiene ese nombre quede en la parte de la
/// pantalla que se puede tocar (sobre la barra de abajo).
fn traer_a_la_vista(h: &mut Harness<'static, OsApp>, label: &str) {
    for _ in 0..12 {
        let r = h.get_by_label(label).rect();
        if r.bottom() < LANDSCAPE[1] - NAV_H - 8.0 {
            return;
        }
        swipe(h, pos2(500.0, 520.0), pos2(500.0, 340.0), 6);
        h.run_steps(30);
    }
    panic!("«{label}» no llegó a quedar a la vista");
}

fn quita_y_pone_desde_el_gestor(id: AppId) {
    let nombre = id.name();
    let dir = fresh_dir();
    let mut app = OsApp::create_in(None, dir.clone());
    app.phase = Phase::Desktop;
    let mut h = tablet_with(app, LANDSCAPE);
    h.run_steps(3);
    tap(&mut h, "Gestor de apps");
    assert_eq!(h.state().current, Some(AppId::Store));
    // Desinstalar pide confirmación (segundo toque). Con muchas apps la fila puede quedar más
    // abajo de lo que se ve: se desliza la lista hasta tenerla a la vista, como haría una persona.
    traer_a_la_vista(&mut h, &format!("Desinstalar {nombre}"));
    tap(&mut h, &format!("Desinstalar {nombre}"));
    assert!(h.state().is_installed(id));
    tap(&mut h, &format!("Sí, desinstalar {nombre}"));
    assert!(!h.state().is_installed(id));
    tap(&mut h, "Inicio");
    assert!(h.query_by_label(nombre).is_none(), "ya no está en el escritorio");
    // Un reinicio del sistema lo recuerda.
    assert!(!OsApp::create_in(None, dir.clone()).installed.contains(&id));
    // Volver a instalarla desde «Disponibles».
    tap(&mut h, "Gestor de apps");
    tap(&mut h, "Disponibles");
    tap(&mut h, &format!("Instalar {nombre}"));
    assert!(!h.state().store.installing.is_empty(), "se está instalando");
    h.run_steps(120);
    assert!(h.state().is_installed(id));
    assert!(OsApp::create_in(None, dir).installed.contains(&id));
    tap(&mut h, "Inicio");
    tap(&mut h, nombre);
    assert_eq!(h.state().current, Some(id));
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
    assert!(h.state().term.lines.iter().any(|l| l.contains("Calculadora")));
    // La ayuda de «abrir» nombra las apps que esta compilación trae, ni más ni menos.
    type_line(&mut h, "abrir");
    let ayuda = h.state().term.lines.last().unwrap().clone();
    assert!(ayuda.contains("calculadora") && ayuda.contains("musica"), "{ayuda}");
    assert_eq!(ayuda.contains("pdfcraft"), cfg!(feature = "pdfcraft"), "{ayuda}");
}
