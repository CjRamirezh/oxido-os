// ---------- El PIN de la pantalla de bloqueo ----------
// Se incluye dentro de tests.rs: usa sus mismas ayudas.

use crate::bloqueo::{self, Bloqueo, Intento};

/// Escribe un PIN tocando sus números y «Listo».
fn teclea_pin(h: &mut Harness<'static, OsApp>, pin: &str) {
    for n in pin.chars() {
        tap(h, &format!("Número {n}"));
    }
    tap(h, "Listo");
}

fn desliza_para_desbloquear(h: &mut Harness<'static, OsApp>) {
    swipe(h, pos2(640.0, 650.0), pos2(640.0, 300.0), 20);
}

#[test]
fn el_pin_se_guarda_sin_guardarlo() {
    let dir = fresh_dir();
    let mut b = Bloqueo::leer(&dir);
    assert!(!b.hay_pin());
    assert_eq!(b.probar("0000", 0.0), Intento::Bien, "sin PIN no hay nada que comprobar");
    for malo in ["", "123", "1234567890123", "12a4", "１２３４", "12 34"] {
        assert!(b.poner(malo).is_err(), "«{malo}» no es un PIN");
    }
    assert!(!b.hay_pin());
    b.poner("481592").unwrap();
    let escrito = std::fs::read_to_string(dir.join(bloqueo::ARCHIVO)).unwrap();
    assert!(!escrito.contains("481592"), "{escrito}");
    // El mismo PIN puesto en otra tablet no deja el mismo rastro.
    let otra = fresh_dir();
    Bloqueo::leer(&otra).poner("481592").unwrap();
    assert_ne!(escrito, std::fs::read_to_string(otra.join(bloqueo::ARCHIVO)).unwrap());
    // Vale después de reiniciar.
    let mut b = Bloqueo::leer(&dir);
    assert!(b.hay_pin());
    assert_eq!(b.probar("481593", 0.0), Intento::Mal);
    assert_eq!(b.probar("481592", 0.0), Intento::Bien);
    b.quitar().unwrap();
    assert!(!b.hay_pin() && !Bloqueo::leer(&dir).hay_pin());
}

#[test]
fn errar_muchas_veces_obliga_a_esperar_y_reiniciar_no_lo_borra() {
    let dir = fresh_dir();
    let mut b = Bloqueo::leer(&dir);
    b.poner("2468").unwrap();
    // Lo que no puede ser un PIN no gasta intentos.
    for _ in 0..10 {
        assert_eq!(b.probar("12", 0.0), Intento::Mal);
    }
    for _ in 0..5 {
        assert_eq!(b.probar("1111", 10.0), Intento::Mal);
    }
    // Ahora hay que esperar, aunque se escriba el bueno.
    assert_eq!(b.probar("2468", 10.0), Intento::Espera(30.0));
    assert_eq!(b.probar("2468", 39.0), Intento::Espera(1.0));
    // Apagar y encender no ahorra la espera: parte de nuevo, con el reloj en cero.
    let mut b = Bloqueo::leer(&dir);
    assert_eq!(b.probar("2468", 1.0), Intento::Espera(30.0));
    assert_eq!(b.probar("1111", 31.5), Intento::Mal, "pasada la espera hay un intento más");
    assert_eq!(b.probar("2468", 32.0), Intento::Espera(59.5), "y la que sigue es más larga");
    assert_eq!(b.probar("2468", 92.0), Intento::Bien);
    // Acertar borra la cuenta.
    assert_eq!(b.probar("1111", 93.0), Intento::Mal);
    assert_eq!(b.falta(93.0), 0.0);
    assert!((0..40).map(bloqueo::espera_tras).collect::<Vec<_>>().windows(2).all(|p| p[0] <= p[1]), "la espera nunca se acorta");
}

#[test]
fn el_intento_se_anota_antes_de_comprobarlo() {
    // Si solo se anotara al final, cortar la energía a tiempo daría intentos gratis. Con el
    // archivo hecho de solo lectura no se puede mirar «a medias», pero sí que quede escrito.
    let dir = fresh_dir();
    Bloqueo::leer(&dir).poner("2468").unwrap();
    for i in 1..=3 {
        Bloqueo::leer(&dir).probar("1111", 0.0);
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(bloqueo::ARCHIVO)).unwrap()).unwrap();
        assert_eq!(v["fallos"], i, "cada encendido suma, no parte de cero");
    }
}

#[test]
fn un_archivo_de_pin_danado_no_abre_la_tablet() {
    let dir = fresh_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(bloqueo::ARCHIVO), b"{\"version\":1,").unwrap();
    let mut app = OsApp::create_in(None, dir.clone());
    app.music.audio_off = true;
    app.phase = Phase::Lock;
    assert!(app.pide_pin() && !app.entrar());
    let mut h = tablet_with(app, LANDSCAPE);
    h.run_steps(2);
    desliza_para_desbloquear(&mut h);
    let _ = h.get_by_label("El PIN guardado está dañado: hay que quitarlo desde la recuperación");
    teclea_pin(&mut h, "0000");
    assert!(h.state().phase == Phase::Lock);
    // Quitado el archivo (lo que hace `scripts/sistema.sh pin quitar`), vuelve a abrirse.
    std::fs::remove_file(dir.join(bloqueo::ARCHIVO)).unwrap();
    assert!(!OsApp::create_in(None, dir).pide_pin());
}

#[test]
fn se_pone_un_pin_en_ajustes_y_la_tablet_lo_pide() {
    for tamano in [LANDSCAPE, PORTRAIT] {
        let mut h = tablet(tamano);
        tap(&mut h, "Ajustes");
        tap(&mut h, "Seguridad");
        tap(&mut h, "Poner un PIN");
        h.run_steps(2);
        // Muy corto no sirve; y si la segunda vez no es igual, se parte de nuevo.
        teclea_pin(&mut h, "12");
        let _ = h.get_by_label("Tiene que llevar entre 4 y 12 números");
        teclea_pin(&mut h, "2468");
        teclea_pin(&mut h, "2469");
        let _ = h.get_by_label("No eran iguales. Elígelo de nuevo");
        assert!(!h.state().bloqueo.hay_pin());
        teclea_pin(&mut h, "2468");
        teclea_pin(&mut h, "2468");
        assert!(h.state().bloqueo.hay_pin() && h.state().teclado_pin.is_none());
        assert_eq!(h.state().toast.clone().unwrap().0, "PIN puesto: se pedirá al desbloquear");

        // Bloqueada, deslizar ya no entra: aparece el teclado.
        h.state_mut().bloquear();
        h.run_steps(2);
        let (ancho, alto) = (tamano[0], tamano[1]);
        swipe(&mut h, pos2(ancho / 2.0, alto * 0.8), pos2(ancho / 2.0, alto * 0.3), 20);
        assert!(h.state().phase == Phase::Lock);
        teclea_pin(&mut h, "1111");
        assert!(h.state().phase == Phase::Lock);
        let _ = h.get_by_label("Ese no es el PIN");
        // Borrar corrige un error de dedo.
        for tecla in ["Número 2", "Número 4", "Número 9", "Borrar", "Número 6", "Número 8", "Listo"] {
            tap(&mut h, tecla);
        }
        assert!(h.state().phase == Phase::Desktop, "con el PIN bueno entra");
        assert_eq!(h.state().current, Some(AppId::Settings), "y sigue donde estaba");
    }
}

#[test]
fn cambiar_o_quitar_el_pin_pide_el_de_ahora() {
    let mut h = tablet(LANDSCAPE);
    h.state_mut().bloqueo.poner("2468").unwrap();
    tap(&mut h, "Ajustes");
    tap(&mut h, "Seguridad");
    tap(&mut h, "Quitar el PIN");
    h.run_steps(2);
    teclea_pin(&mut h, "1111");
    assert!(h.state().bloqueo.hay_pin(), "sin saberlo no se quita");
    tap(&mut h, "Volver");
    assert!(h.state().teclado_pin.is_none());
    tap(&mut h, "Cambiar el PIN");
    h.run_steps(2);
    teclea_pin(&mut h, "2468");
    teclea_pin(&mut h, "13579");
    teclea_pin(&mut h, "13579");
    let ahora = h.ctx.input(|i| i.time);
    assert_eq!(h.state_mut().bloqueo.probar("2468", ahora), Intento::Mal, "el viejo ya no vale");
    tap(&mut h, "Quitar el PIN");
    h.run_steps(2);
    teclea_pin(&mut h, "13579");
    assert!(!h.state().bloqueo.hay_pin());
}

#[test]
fn con_pin_el_teclado_tambien_se_escribe_y_se_bloquea_tras_cinco_errores() {
    let mut app = fresh_app();
    app.bloqueo.poner("2468").unwrap();
    app.phase = Phase::Lock;
    let mut h = tablet_with(app, LANDSCAPE);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    for _ in 0..5 {
        type_line(&mut h, "1357");
    }
    h.run_steps(2);
    let _ = h.get_by_label("Demasiados intentos. Espera 30 segundos");
    type_line(&mut h, "2468");
    assert!(h.state().phase == Phase::Lock, "mientras corre la espera ni el bueno entra");
    // (A 60 fotogramas por segundo, 31 segundos.)
    h.run_steps(60 * 31);
    type_line(&mut h, "2468");
    assert!(h.state().phase == Phase::Desktop);
}

#[test]
fn con_pin_no_hay_atajos_para_entrar() {
    let mut app = fresh_app();
    app.bloqueo.poner("2468").unwrap();
    app.phase = Phase::Lock;
    assert!(!app.entrar(), "ni una orden de fuera ni una opción al partir");
    // Reiniciar el sistema desde Ajustes vuelve al bloqueo, no al escritorio.
    app.phase = Phase::Desktop;
    assert!(app.entrar());
    app.reboot(1.0);
    assert!(app.pide_pin());
    // La pregunta de un computador no la puede contestar quien no sabe el PIN.
    app.bloquear();
    app.puerto.pregunta = true;
    let mut h = tablet_with(app, LANDSCAPE);
    h.run_steps(3);
    assert!(h.query_by_label("¿Dejar pasar a este computador?").is_none());
    desliza_para_desbloquear(&mut h);
    assert!(h.query_by_label("Permitir").is_none());
    teclea_pin(&mut h, "2468");
    h.run_steps(2);
    let _ = h.get_by_label("¿Dejar pasar a este computador?");
}

#[test]
fn cada_salida_recuerda_su_volumen_al_reiniciar() {
    let mut app = fresh_app();
    app.music.set_volume(0.9);
    app.salida_de_sonido(crate::plataforma::Destino::Audifonos, 1.0);
    app.music.set_volume(0.3);
    // Se guarda con los audífonos puestos: su volumen no puede pasar a ser el de los parlantes.
    let e = app.estado();
    assert_eq!((e.volumen, e.volumen_audifonos), (0.9, 0.3));
    let mut otra = fresh_app();
    otra.aplicar_estado(e);
    assert_eq!(otra.music.volume, 0.9);
    otra.salida_de_sonido(crate::plataforma::Destino::Audifonos, 1.0);
    assert_eq!(otra.music.volume, 0.3);
}

#[test]
fn cuando_se_apaga_la_pantalla_se_elige_y_se_recuerda() {
    // En el PC la pantalla no es nuestra: no se ofrece.
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Ajustes");
    tap(&mut h, "Pantalla");
    assert!(h.query_by_label("Apagar la pantalla sola").is_none());
    h.state_mut().apaga_la_pantalla = true;
    h.run_steps(2);
    tap(&mut h, "10 min");
    let mut e = h.state().estado();
    assert_eq!(e.ajustes.apagar_tras, 10);
    let mut otra = fresh_app();
    otra.aplicar_estado(e.clone());
    assert_eq!(otra.settings.apagar_tras, 10);
    // Un valor que no se ofrece (un archivo tocado a mano) vuelve al de fábrica.
    e.ajustes.apagar_tras = 7;
    otra.aplicar_estado(e);
    assert_eq!(otra.settings.apagar_tras, 5);
}

#[test]
fn despertar_con_dos_toques_se_ofrece_donde_el_panel_lo_permite() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Ajustes");
    tap(&mut h, "Pantalla");
    assert!(h.query_by_label("Despertar con dos toques").is_none(), "sin un panel que lo permita, no se ofrece");
    h.state_mut().doble_toque_disponible = true;
    h.run_steps(2);
    let _ = h.get_by_label("Despertar con dos toques");
    // Viene activado, y lo elegido se recuerda.
    assert!(h.state().settings.doble_toque);
    h.state_mut().settings.doble_toque = false;
    let e = h.state().estado();
    let mut otra = fresh_app();
    assert!(otra.settings.doble_toque);
    otra.aplicar_estado(e);
    assert!(!otra.settings.doble_toque);
}
