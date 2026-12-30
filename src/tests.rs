//! Pruebas que usan Óxido OS como una persona usaría la tablet:
//! pantalla de 1920×1200 píxeles a densidad 1,5 (1280×800 puntos), toques y
//! deslizamientos con el dedo (eventos táctiles + puntero, como los manda la
//! pantalla táctil real), teclado para escribir y nada de atajos internos para
//! abrir apps: todo se hace tocando lo que se ve en pantalla.

use super::*;
use egui::{accesskit::Role, Event, Key, PointerButton, TouchDeviceId, TouchId, TouchPhase};
use egui_kittest::{kittest::Queryable, Harness};

const LANDSCAPE: [f32; 2] = [1280.0, 800.0];
const PORTRAIT: [f32; 2] = [800.0, 1280.0];

fn tablet_with(app: OsApp, size: [f32; 2]) -> Harness<'static, OsApp> {
    Harness::builder()
        .with_size(vec2(size[0], size[1]))
        .with_pixels_per_point(1.5) // densidad real de la SM-T510
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(apply_style)
        .build_ui_state(|ui, app: &mut OsApp| app.frame(ui), app)
}

/// Carpeta de datos nueva y vacía para cada prueba (como una tablet recién estrenada).
fn fresh_dir() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("datos-de-prueba")
        .join(format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn fresh_app() -> OsApp {
    let mut app = OsApp::create_in(None, fresh_dir());
    // Las pruebas no hacen sonar los altavoces: el tiempo de la canción avanza en silencio.
    app.music.audio_off = true;
    app
}

/// Tablet ya en el escritorio (como tras desbloquear).
fn tablet(size: [f32; 2]) -> Harness<'static, OsApp> {
    let mut app = fresh_app();
    app.phase = Phase::Desktop;
    let mut h = tablet_with(app, size);
    h.run_steps(3);
    h
}

fn touch(h: &Harness<'static, OsApp>, phase: TouchPhase, pos: Pos2) {
    h.event(Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: Some(0.4) });
}

/// Un toque con el dedo: lo mismo que envía la pantalla táctil (toque + puntero emulado).
fn tap_at(h: &mut Harness<'static, OsApp>, pos: Pos2) {
    touch(h, TouchPhase::Start, pos);
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    touch(h, TouchPhase::End, pos);
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.event(Event::PointerGone);
    h.step();
    h.step();
}

/// Toca lo que en pantalla tenga ese nombre.
fn tap(h: &mut Harness<'static, OsApp>, label: &str) {
    let r = h.get_by_label(label).rect();
    tap_at(h, r.center());
}

/// Deslizar el dedo de `a` a `b` en varios pasos, como un gesto real.
fn swipe(h: &mut Harness<'static, OsApp>, a: Pos2, b: Pos2, steps: usize) {
    touch(h, TouchPhase::Start, a);
    h.event(Event::PointerMoved(a));
    h.event(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for i in 1..=steps {
        let p = a + (b - a) * (i as f32 / steps as f32);
        touch(h, TouchPhase::Move, p);
        h.event(Event::PointerMoved(p));
        h.step();
    }
    touch(h, TouchPhase::End, b);
    h.event(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.event(Event::PointerGone);
    h.step();
    h.step();
}

/// Deja correr el sistema hasta que se cumpla algo que depende de un hilo aparte (abrir un
/// documento). Si no pasa en un tiempo largo, la prueba falla diciendo qué se esperaba.
#[allow(dead_code)]
fn esperar_a_que(h: &mut Harness<'static, OsApp>, que: &str, listo: impl Fn(&OsApp) -> bool) {
    let partida = std::time::Instant::now();
    loop {
        h.step();
        if listo(h.state()) {
            return;
        }
        assert!(partida.elapsed().as_secs() < 60, "se esperó un minuto a que {que}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn type_line(h: &mut Harness<'static, OsApp>, text: &str) {
    h.event(Event::Text(text.to_string()));
    h.step();
    h.key_press(Key::Enter);
    h.step();
    h.step();
}

// ------------------------------------------------------------------

#[test]
fn enciende_arranca_y_se_desbloquea_deslizando() {
    let mut h = tablet_with(fresh_app(), LANDSCAPE);
    h.run_steps(30);
    assert!(matches!(h.state().phase, Phase::Boot(_)), "debe empezar en la pantalla de arranque");
    // El arranque dura unos 4,4 s.
    h.run_steps(60 * 5);
    assert!(h.state().phase == Phase::Lock, "tras arrancar debe mostrar la pantalla de bloqueo");
    // Un deslizamiento corto no desbloquea.
    swipe(&mut h, pos2(640.0, 600.0), pos2(640.0, 560.0), 6);
    assert!(h.state().phase == Phase::Lock, "un gesto corto no debe desbloquear");
    // Deslizar hacia arriba desbloquea.
    swipe(&mut h, pos2(640.0, 650.0), pos2(640.0, 300.0), 20);
    assert!(h.state().phase == Phase::Desktop, "deslizar hacia arriba debe desbloquear");
}

#[test]
fn cada_app_se_abre_tocando_su_icono_y_vuelve_con_inicio() {
    let mut h = tablet(LANDSCAPE);
    for &id in AppId::ALL {
        tap(&mut h, id.name());
        assert_eq!(h.state().current, Some(id), "tocar «{}» debe abrirla", id.name());
        tap(&mut h, "Inicio");
        assert_eq!(h.state().current, None, "Inicio debe volver al escritorio desde {}", id.name());
    }
    assert_eq!(h.state().open.len(), AppId::ALL.len(), "todas quedan en recientes");
}

#[test]
fn el_dock_abre_apps() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Dock Archivos");
    assert_eq!(h.state().current, Some(AppId::Files));
}

#[test]
fn recientes_cambia_y_cierra_apps() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Notas");
    tap(&mut h, "Inicio");
    tap(&mut h, "Archivos");
    tap(&mut h, "Recientes");
    assert!(h.state().show_recents);
    tap(&mut h, "Reciente Notas");
    assert_eq!(h.state().current, Some(AppId::Notes));
    tap(&mut h, "Recientes");
    tap(&mut h, "Cerrar Archivos");
    assert!(!h.state().open.contains(&AppId::Files));
    tap(&mut h, "Cerrar todo");
    assert!(h.state().open.is_empty() && h.state().current.is_none());
}

#[test]
fn botones_de_la_ventana_minimizar_y_cerrar() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Calculadora");
    tap(&mut h, "Minimizar app");
    assert_eq!(h.state().current, None);
    assert!(h.state().open.contains(&AppId::Calc), "minimizar la deja abierta");
    tap(&mut h, "Calculadora");
    tap(&mut h, "Cerrar app");
    assert!(!h.state().open.contains(&AppId::Calc), "cerrar la quita de recientes");
}

#[test]
fn panel_rapido_cambia_ajustes_y_se_cierra() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Panel rápido");
    assert!(h.state().quick_panel);
    let dark = h.state().settings.dark;
    tap(&mut h, "Modo oscuro");
    assert_ne!(h.state().settings.dark, dark);
    tap(&mut h, "Modo avión");
    assert!(h.state().settings.airplane);
    tap(&mut h, "Modo avión");
    // Tocar fuera del panel lo cierra.
    tap_at(&mut h, pos2(640.0, 700.0));
    assert!(!h.state().quick_panel);
}

#[test]
fn terminal_con_comandos_reales() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Terminal");
    type_line(&mut h, "mkdir proyectos");
    type_line(&mut h, "cd proyectos");
    type_line(&mut h, "echo hola tablet > saludo.txt");
    type_line(&mut h, "cat saludo.txt");
    type_line(&mut h, "pwd");
    {
        let s = h.state();
        assert!(s.fs.is_dir("/home/usuario/proyectos"));
        assert_eq!(s.fs.read("/home/usuario/proyectos/saludo.txt").as_deref(), Some("hola tablet"));
        assert!(s.term.lines.iter().any(|l| l == "hola tablet"), "cat debe mostrar el contenido");
        assert!(s.term.lines.iter().any(|l| l == "/home/usuario/proyectos"));
    }
    type_line(&mut h, "comando_que_no_existe");
    assert!(h.state().term.lines.last().unwrap().contains("comando no encontrado"));
    type_line(&mut h, "abrir dibujo");
    assert_eq!(h.state().current, Some(AppId::Paint));
}

#[test]
fn terminal_bloquear_y_reiniciar() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Terminal");
    type_line(&mut h, "bloquear");
    assert!(h.state().phase == Phase::Lock);
    tap(&mut h, "Desbloquear");
    assert!(h.state().phase == Phase::Desktop);
    assert_eq!(h.state().current, Some(AppId::Terminal), "al desbloquear sigue la app abierta");
    h.state_mut().term_focus = true;
    h.step();
    type_line(&mut h, "reiniciar");
    assert!(matches!(h.state().phase, Phase::Boot(_)));
    assert!(h.state().open.is_empty());
}

#[test]
fn dibujar_con_el_dedo_y_deshacer() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Dibujo");
    let c = h.get_by_label("Lienzo").rect();
    swipe(&mut h, c.left_center() + vec2(80.0, 0.0), c.center() + vec2(100.0, 120.0), 25);
    swipe(&mut h, c.center() - vec2(0.0, 150.0), c.center() + vec2(0.0, 150.0), 25);
    {
        let s = &h.state().paint.strokes;
        assert_eq!(s.len(), 2, "cada trazo con el dedo es un trazo");
        assert!(s.iter().all(|t| t.points.len() >= 10), "los trazos deben seguir el dedo");
        assert!(s.iter().flat_map(|t| &t.points).all(|p| c.contains(*p)), "nada se dibuja fuera del lienzo");
    }
    tap(&mut h, "Deshacer");
    assert_eq!(h.state().paint.strokes.len(), 1);
    tap(&mut h, "Borrar todo");
    assert!(h.state().paint.strokes.is_empty());
}

#[test]
fn calculadora_a_toques() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Calculadora");
    for k in ["1", "2", "×", "3", "="] {
        tap(&mut h, k);
    }
    assert_eq!(h.state().calc.display, "36");
    for k in ["C", "7", ",", "5", "+", "2", ",", "5", "="] {
        tap(&mut h, k);
    }
    assert_eq!(h.state().calc.display, "10");
    for k in ["C", "9", "÷", "0", "="] {
        tap(&mut h, k);
    }
    assert_eq!(h.state().calc.display, "Error", "dividir entre cero no debe colgar la app");
    for k in ["C", "1", "0", "÷", "4", "="] {
        tap(&mut h, k);
    }
    assert_eq!(h.state().calc.display, "2,5");
}

#[test]
fn archivos_navegar_editar_y_volver_atras() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Archivos");
    tap(&mut h, "Documentos");
    assert_eq!(h.state().files.cwd, "/home/usuario/Documentos");
    tap(&mut h, "ideas.txt");
    assert_eq!(h.state().files.open.as_deref(), Some("/home/usuario/Documentos/ideas.txt"));
    // Escribir en el editor: tocar el texto y teclear.
    let editor = h.get_by_role(Role::MultilineTextInput).rect();
    tap_at(&mut h, editor.center());
    h.key_press(Key::End);
    h.event(Event::Text("\n- Probado en la tablet".into()));
    h.step();
    tap(&mut h, "Guardar");
    assert!(h.state().fs.read("/home/usuario/Documentos/ideas.txt").unwrap().contains("Probado en la tablet"));
    // Atrás: cierra el archivo, luego sube de carpeta, luego sale de la app.
    tap(&mut h, "Atrás");
    assert!(h.state().files.open.is_none());
    tap(&mut h, "Atrás");
    assert_eq!(h.state().files.cwd, "/home/usuario");
}

#[test]
fn notas_crear_y_escribir() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Notas");
    let before = h.state().notes.len();
    tap(&mut h, "+  Nueva nota");
    assert_eq!(h.state().notes.len(), before + 1);
    let title = h.get_by_role(Role::TextInput).rect();
    tap_at(&mut h, title.center());
    h.event(Event::Text("Prueba real".into()));
    h.step();
    assert_eq!(h.state().notes[0].title, "Prueba real");
}

#[test]
fn ajustes_muestran_el_estado_real_de_la_tablet() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Ajustes");
    tap(&mut h, "Acerca de la tablet");
    let _ = h.get_by_label("Galaxy Tab A 10.1 (2019) · SM-T510 (solo Wi-Fi)");
    let _ = h.get_by_label("Bootloader desbloqueado · LineageOS 21 (32 bits)");
    // La tablet de la persona es la de 2 GB: el simulador ya no supone 3 GB.
    let _ = h.get_by_label("2 GB (1909 MiB utilizables)");
    let _ = h.get_by_label("Óxido OS 0.2 (simulador)");
    tap(&mut h, "Fondo de pantalla");
    let _ = h.get_by_label("Océano");
}

#[test]
fn guia_parte_de_la_tablet_ya_desbloqueada() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Guía tablet");
    let s = h.state();
    assert!(s.guide_done[2] && s.guide_done[3], "desbloqueo OEM y bootloader vienen hechos");
    assert_eq!(s.guide_step, 1, "empieza por guardar LineageOS");
    tap(&mut h, "Marcar como hecho");
    assert!(h.state().guide_done[1]);
    assert_eq!(h.state().guide_step, 2);
    tap(&mut h, "Cómo volver atrás");
    assert_eq!(h.state().guide_step, 10, "el último paso");
    assert_eq!(crate::guide::STEPS.len(), 11);
}

/// Comprueba que nada se sale de la pantalla ni se pisa, en horizontal y en vertical.
fn check_home_layout(size: [f32; 2]) {
    let h = tablet(size);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(size[0], size[1]));
    let note = h.get_by_label("Widget de notas").rect();
    let mut rects = vec![("Widget de notas".to_string(), note)];
    for &id in AppId::ALL {
        rects.push((id.name().to_string(), h.get_by_label(id.name()).rect()));
    }
    // En la barra de abajo va PDFCraft solo si esta compilación lo trae.
    for id in [AppId::Files, AppId::Pdf, AppId::Notes, AppId::Terminal, AppId::Store].into_iter().filter(|a| AppId::ALL.contains(a)) {
        let n = format!("Dock {}", id.name());
        rects.push((n.clone(), h.get_by_label(&n).rect()));
    }
    for (name, r) in &rects {
        assert!(screen.contains_rect(*r), "{name} se sale de la pantalla {size:?}: {r:?}");
    }
    for (i, (a, ra)) in rects.iter().enumerate() {
        for (b, rb) in rects.iter().skip(i + 1) {
            let overlap = ra.intersect(*rb);
            assert!(
                !overlap.is_positive() || overlap.area() < 1.0,
                "{a} {ra:?} y {b} {rb:?} se pisan en {size:?}"
            );
        }
    }
}

#[test]
fn escritorio_cabe_en_horizontal() {
    check_home_layout(LANDSCAPE);
}

#[test]
fn escritorio_cabe_en_vertical() {
    check_home_layout(PORTRAIT);
}

#[test]
fn todas_las_apps_se_dibujan_en_ambas_orientaciones() {
    for size in [LANDSCAPE, PORTRAIT] {
        for &id in AppId::ALL {
            let mut app = fresh_app();
            app.phase = Phase::Desktop;
            app.open_app(id);
            let mut h = tablet_with(app, size);
            // Si falta algún símbolo de la fuente, la prueba falla (como se vería un cuadrado vacío).
            h.run_steps(10);
            let _ = h.get_by_label("Cerrar app");
        }
    }
}

#[test]
fn bateria_baja_con_el_uso_y_el_ahorro_la_alarga() {
    let mut a = tablet(LANDSCAPE);
    let mut b = tablet(LANDSCAPE);
    b.state_mut().settings.saver = true;
    let (sa, sb) = (a.state().battery, b.state().battery);
    a.run_steps(600);
    b.run_steps(600);
    let da = sa - a.state().battery;
    let db = sb - b.state().battery;
    assert!(da > 0.0 && db > 0.0, "la batería debe bajar con el tiempo");
    assert!(db < da, "el ahorro de energía debe gastar menos");
}

// ---------- sistema de archivos y terminal sin interfaz ----------

#[test]
fn rutas_relativas_y_protegidas() {
    use shell::Vfs;
    assert_eq!(Vfs::resolve("/home/usuario", "../usuario/./Documentos"), "/home/usuario/Documentos");
    assert_eq!(Vfs::resolve("/sistema", "~"), "/home/usuario");
    assert_eq!(Vfs::resolve("/", ".."), "/");
    let mut fs = Vfs::new();
    assert!(fs.remove("/sistema").is_err(), "las carpetas del sistema están protegidas");
    assert!(fs.write("/no/existe.txt", "x").is_err());
    fs.mkdir("/home/usuario/a").unwrap();
    fs.write("/home/usuario/a/b.txt", "x").unwrap();
    fs.remove("/home/usuario/a").unwrap();
    assert!(!fs.exists("/home/usuario/a/b.txt"), "borrar una carpeta borra su contenido");
}

/// En la tablet no habrá fuentes de emoji del PC: todo texto del sistema debe
/// poder dibujarse solo con las fuentes que lleva la app.
#[test]
fn todos_los_textos_se_dibujan_sin_fuentes_del_sistema() {
    let sources = [include_str!("main.rs"), include_str!("apps.rs"), include_str!("guide.rs"), include_str!("shell.rs"), include_str!("pdfapp.rs"), include_str!("store.rs"), include_str!("music.rs")];
    let chars: std::collections::BTreeSet<char> = sources.iter().flat_map(|s| s.chars()).filter(|c| !c.is_ascii()).collect();
    let missing = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let m2 = missing.clone();
    let mut h = Harness::builder().build_ui(move |ui| {
        let mut out = m2.lock().unwrap();
        out.clear();
        for c in &chars {
            if !ui.fonts_mut(|f| f.has_glyph(&FontId::proportional(14.0), *c)) {
                out.push(*c);
            }
        }
    });
    h.run_steps(1);
    assert!(missing.lock().unwrap().is_empty(), "faltan símbolos en las fuentes: {}", missing.lock().unwrap());
}

// ---------- teclado en pantalla ----------

/// Escribe tocando las teclas del teclado en pantalla, letra a letra.
fn type_on_screen(h: &mut Harness<'static, OsApp>, text: &str) {
    for c in text.chars() {
        let label = match c {
            ' ' => "Tecla espacio".to_string(),
            '\n' => "Tecla intro".to_string(),
            c => format!("Tecla {c}"),
        };
        if c.is_ascii_digit() && h.query_by_label(&label).is_none() {
            tap(h, "Tecla números");
        }
        if c.is_alphabetic() && h.query_by_label(&label).is_none() {
            tap(h, "Tecla letras");
        }
        tap(h, &label);
    }
}

#[test]
fn teclado_aparece_al_tocar_un_campo_y_escribe() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Notas");
    assert!(h.query_by_label("Tecla q").is_none(), "sin campo tocado no hay teclado");
    tap(&mut h, "+  Nueva nota");
    let title = h.get_by_role(Role::TextInput).rect();
    tap_at(&mut h, title.center());
    assert!(h.state().kb.visible(), "tocar un campo abre el teclado");
    // Mayúscula de un solo uso, luego minúsculas.
    tap(&mut h, "Tecla mayúsculas");
    type_on_screen(&mut h, "mi diseno");
    // Quitar las dos últimas letras y escribirlas con ñ; luego una vocal con tilde.
    for _ in 0..2 {
        tap(&mut h, "Tecla borrar");
    }
    type_on_screen(&mut h, "ño ");
    tap(&mut h, "Tecla tilde");
    type_on_screen(&mut h, "u");
    assert_eq!(h.state().notes[0].title, "Mi diseño ú");
}

#[test]
fn teclado_escribe_comandos_en_la_terminal_y_numeros() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Terminal");
    h.run_steps(3);
    assert!(h.state().kb.visible(), "la terminal abre el teclado al empezar");
    type_on_screen(&mut h, "mkdir tablet2\n");
    h.run_steps(3);
    assert!(h.state().fs.is_dir("/home/usuario/tablet2"), "intro ejecuta el comando escrito con el teclado");
    assert!(h.state().kb.visible(), "la terminal sigue lista para escribir tras intro");
}

#[test]
fn teclado_no_tapa_el_campo_y_se_oculta() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Terminal");
    h.run_steps(3);
    let kb = h.get_by_label("Teclado").rect();
    let input = h.get_by_role(Role::TextInput).rect();
    assert!(input.bottom() <= kb.top(), "la línea de comandos queda por encima del teclado");
    tap(&mut h, "Ocultar teclado");
    h.run_steps(4);
    assert!(!h.state().kb.visible());
    // Tocar el campo lo vuelve a abrir; salir de la app lo cierra.
    let input = h.get_by_role(Role::TextInput).rect();
    tap_at(&mut h, input.center());
    assert!(h.state().kb.visible());
    tap(&mut h, "Minimizar app");
    h.run_steps(4);
    assert!(!h.state().kb.visible(), "al salir de la app el teclado se va");
}

#[test]
fn teclado_se_cierra_al_tocar_fuera() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Notas");
    let editor = h.get_by_role(Role::MultilineTextInput).rect();
    tap_at(&mut h, editor.center());
    assert!(h.state().kb.visible());
    // Tocar la lista de notas (fuera del campo y del teclado).
    tap_at(&mut h, pos2(140.0, 300.0));
    h.run_steps(4);
    assert!(!h.state().kb.visible());
}

#[test]
fn teclado_aguanta_una_pulsacion_larga() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Terminal");
    h.run_steps(3);
    // Un dedo real mantiene la tecla unos 150-300 ms (10-20 fotogramas).
    let r = h.get_by_label("Tecla mayúsculas").rect();
    touch(&h, TouchPhase::Start, r.center());
    h.event(Event::PointerMoved(r.center()));
    h.event(Event::PointerButton { pos: r.center(), button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.run_steps(20);
    assert!(h.state().kb.visible(), "mantener una tecla no debe cerrar el teclado");
    touch(&h, TouchPhase::End, r.center());
    h.event(Event::PointerButton { pos: r.center(), button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(5);
    type_on_screen(&mut h, "ls");
    assert_eq!(h.state().term.input, "Ls");
}

#[test]
fn teclado_se_puede_desactivar_en_ajustes() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Ajustes");
    tap(&mut h, "Pantalla");
    h.state_mut().kb.enabled = false;
    tap(&mut h, "Inicio");
    tap(&mut h, "Terminal");
    h.run_steps(3);
    assert!(!h.state().kb.visible());
    assert!(h.query_by_label("Tecla q").is_none());
}

#[test]
fn teclado_cabe_en_vertical() {
    let mut h = tablet(PORTRAIT);
    tap(&mut h, "Notas");
    let editor = h.get_by_role(Role::MultilineTextInput).rect();
    tap_at(&mut h, editor.center());
    assert!(h.state().kb.visible());
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(PORTRAIT[0], PORTRAIT[1]));
    for k in ["Tecla q", "Tecla p", "Tecla ñ", "Tecla borrar", "Ocultar teclado", "Tecla intro"] {
        assert!(screen.contains_rect(h.get_by_label(k).rect()), "{k} se sale de la pantalla en vertical");
    }
    h.key_press(Key::End);
    h.step();
    type_on_screen(&mut h, "\nhola\nadios");
    assert!(h.state().notes[0].body.contains("hola\nadios"), "en una nota, intro hace salto de línea");
}

// Pruebas del gestor de apps, y las de PDFCraft cuando la compilación lo trae.
include!("tests_gestor.rs");
#[cfg(feature = "pdfcraft")]
include!("tests_pdf.rs");
#[cfg(feature = "gridcraft")]
include!("tests_grid.rs");
#[cfg(feature = "wordcraft")]
include!("tests_word.rs");
#[cfg(feature = "deckcraft")]
include!("tests_deck.rs");
#[cfg(all(feature = "gridcraft", feature = "wordcraft", feature = "deckcraft"))]
include!("tests_artcraft.rs");

// Pruebas de la app Música.
include!("tests_music.rs");
include!("tests_videoapp.rs");
include!("tests_fotos.rs");
include!("tests_bloqueo.rs");


// ---------- equipo real (batería, memoria, brillo) ----------

/// Un equipo de mentira que informa lo que la tablet real informó el 25-12-2026.
struct EquipoDePrueba {
    brillos: std::sync::Arc<std::sync::Mutex<Vec<f32>>>,
}

impl plataforma::Puente for EquipoDePrueba {
    fn nombre(&self) -> &'static str {
        "Android"
    }
    fn leer(&mut self) -> plataforma::Lectura {
        plataforma::Lectura {
            bateria: Some(67.0),
            cargando: Some(true),
            mem_total_mib: Some(1909),
            mem_usada_mib: Some(1210),
            wifi: Some(true),
            red: None,
        }
    }
    fn brillo(&mut self, nivel: f32) -> bool {
        self.brillos.lock().unwrap().push(nivel);
        true
    }
}

#[test]
fn con_equipo_real_muestra_bateria_y_memoria_reales() {
    let brillos = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut app = fresh_app();
    app.phase = Phase::Desktop;
    app.equipo = plataforma::Equipo::con_puente(Box::new(EquipoDePrueba { brillos: brillos.clone() }));
    let mut h = tablet_with(app, LANDSCAPE);
    h.run_steps(3);
    assert_eq!(h.state().battery, 67.0);
    assert!(h.state().charging);
    assert_eq!(h.state().mem_used(), 1210);
    assert_eq!(h.state().mem_total(), 1909);
    // El brillo de Ajustes llega a la pantalla real, una sola vez mientras no cambie.
    assert_eq!(brillos.lock().unwrap().as_slice(), &[0.85]);
    assert!(h.state().equipo.brillo_real);
    // La batería real no se «gasta» sola como la simulada.
    h.run_steps(120);
    assert_eq!(h.state().battery, 67.0);
}

#[test]
fn sin_equipo_real_la_bateria_es_simulada() {
    let mut h = tablet(LANDSCAPE);
    let antes = h.state().battery;
    h.run_steps(200);
    assert!(h.state().battery < antes, "la batería simulada baja con el tiempo");
    assert!(!h.state().equipo.es_real());
    assert_eq!(h.state().mem_total(), crate::perfil::actual().memoria.mib);
}

#[test]
fn meminfo_se_interpreta_como_en_la_tablet() {
    // Tal cual lo entregó la SM-T510.
    let texto = "MemTotal:        1955172 kB\nMemFree:           55216 kB\nMemAvailable:     640260 kB\nBuffers:            5880 kB\n";
    assert_eq!(plataforma::memoria_de(texto), Some((1909, 1284)));
    assert_eq!(plataforma::memoria_de("nada"), None);
}

// ---------- Óxido OS como pantalla de inicio: apps de Android y acciones del equipo ----------

/// Un Android de mentira con tres apps; anota qué se le pidió abrir.
struct AndroidDePrueba {
    pedido: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl plataforma::Puente for AndroidDePrueba {
    fn nombre(&self) -> &'static str {
        "Android"
    }
    fn leer(&mut self) -> plataforma::Lectura {
        plataforma::Lectura::default()
    }
    fn apps_externas(&mut self) -> Option<Vec<plataforma::AppExterna>> {
        let app = |n: &str, id: &str| plataforma::AppExterna { nombre: n.into(), id: id.into() };
        Some(vec![app("Navegador", "org.lineageos.jelly"), app("Ajustes", "com.android.settings"), app("Cámara", "org.lineageos.aperture")])
    }
    fn abrir_externa(&mut self, id: &str) -> bool {
        self.pedido.lock().unwrap().push(format!("abrir {id}"));
        id != "org.lineageos.jelly" // el navegador «falla» para probar el aviso
    }
    fn acciones(&self) -> Vec<(&'static str, &'static str)> {
        vec![("ajustes-android", "Ajustes de Android"), ("girar", "Girar pantalla")]
    }
    fn accion(&mut self, id: &str) -> bool {
        if id == "ajustes-android" {
            self.pedido.lock().unwrap().push("ajustes".into());
            return true;
        }
        false
    }
}

fn tablet_con_android(size: [f32; 2]) -> (Harness<'static, OsApp>, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let pedido = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut app = fresh_app();
    app.phase = Phase::Desktop;
    app.equipo = plataforma::Equipo::con_puente(Box::new(AndroidDePrueba { pedido: pedido.clone() }));
    let mut h = tablet_with(app, size);
    h.run_steps(3);
    (h, pedido)
}

#[test]
fn el_gestor_lista_y_abre_las_apps_de_android() {
    for size in [LANDSCAPE, PORTRAIT] {
        let (mut h, pedido) = tablet_con_android(size);
        tap(&mut h, "Gestor de apps");
        tap(&mut h, "Android");
        // En orden alfabético y con su paquete a la vista.
        let _ = h.get_by_label("Abrir Ajustes");
        let _ = h.get_by_label("Abrir Navegador");
        tap(&mut h, "Abrir Cámara");
        assert_eq!(pedido.lock().unwrap().as_slice(), &["abrir org.lineageos.aperture".to_string()]);
        assert!(h.state().toast.is_none());
        // Si Android no logra abrirla, Óxido OS avisa.
        tap(&mut h, "Abrir Navegador");
        assert_eq!(h.state().toast.as_ref().map(|t| t.0.as_str()), Some("No se pudo abrir Navegador"));
    }
}

#[test]
fn sin_android_el_gestor_no_tiene_esa_pestana() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Gestor de apps");
    assert!(h.query_by_label("Android").is_none());
    let _ = h.get_by_label("Almacenamiento");
}

#[test]
fn el_panel_rapido_tiene_las_acciones_del_equipo() {
    for size in [LANDSCAPE, PORTRAIT] {
        let (mut h, pedido) = tablet_con_android(size);
        tap(&mut h, "Panel rápido");
        // «Ajustes de Android» la atiende el equipo…
        tap(&mut h, "Ajustes de Android");
        assert_eq!(pedido.lock().unwrap().as_slice(), &["ajustes".to_string()]);
        assert!(h.state().pedidos.is_empty());
        // …y «Girar pantalla» queda pedida a quien dibuja el sistema.
        tap(&mut h, "Panel rápido");
        tap(&mut h, "Girar pantalla");
        assert_eq!(h.state().pedidos, vec!["girar".to_string()]);
    }
    // En el simulador no hay acciones del equipo.
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Panel rápido");
    assert!(h.query_by_label("Girar pantalla").is_none());
}

// ---------- el sistema recuerda cómo lo dejaron ----------

#[test]
fn recuerda_ajustes_notas_dibujo_y_archivos_al_volver_a_encender() {
    let dir = fresh_dir();
    {
        let mut app = OsApp::create_in(None, dir.clone());
        app.music.audio_off = true;
        app.phase = Phase::Desktop;
        let mut h = tablet_with(app, LANDSCAPE);
        h.run_steps(3);
        // Cambios hechos tocando la pantalla, como una persona.
        tap(&mut h, "Panel rápido");
        tap(&mut h, "Modo oscuro");
        assert!(!h.state().settings.dark);
        // Y otros directos sobre el sistema.
        let os = h.state_mut();
        os.settings.wallpaper = 2;
        os.settings.brightness = 0.5;
        os.notes.push(Note { title: "Lista".into(), body: "pan\nñandú".into() });
        os.sel_note = 2;
        os.paint.strokes.push(Stroke2 { points: vec![pos2(10.0, 20.0), pos2(30.5, 40.25)], color: Color32::from_rgb(1, 2, 3), width: 9.0 });
        os.fs.nodes.insert("/home/usuario/nuevo.txt".into(), Some("hola".into()));
        os.guide_done[0] = true;
        os.kb.enabled = false;
        // Pasan unos segundos de uso: el sistema guarda solo.
        h.run_steps(200);
        assert!(memoria::archivo(&dir).is_file(), "debe existir estado.json");
    }
    // «Se apaga» y vuelve a encender con la misma carpeta de datos.
    let os = OsApp::create_in(None, dir.clone());
    assert!(!os.settings.dark);
    assert_eq!(os.settings.wallpaper, 2);
    assert_eq!(os.settings.brightness, 0.5);
    assert_eq!(os.notes.len(), 3);
    assert_eq!(os.notes[2].body, "pan\nñandú");
    assert_eq!(os.sel_note, 2);
    assert_eq!(os.paint.strokes.len(), 1);
    assert_eq!(os.paint.strokes[0].points, vec![pos2(10.0, 20.0), pos2(30.5, 40.25)]);
    assert_eq!(os.paint.strokes[0].color, Color32::from_rgb(1, 2, 3));
    assert_eq!(os.fs.nodes.get("/home/usuario/nuevo.txt"), Some(&Some("hola".to_string())));
    assert!(os.fs.nodes.contains_key("/home/usuario/LEEME.txt"), "los archivos de fábrica siguen ahí");
    assert!(os.guide_done[0]);
    assert!(!os.kb.enabled);
}

#[test]
fn si_nada_cambia_no_vuelve_a_escribir() {
    let dir = fresh_dir();
    let mut os = OsApp::create_in(None, dir.clone());
    assert!(os.guardar_ahora(), "la primera vez sí escribe");
    assert!(!os.guardar_ahora(), "sin cambios no escribe");
    os.settings.dnd = true;
    assert!(os.guardar_si_cambio(10.0), "pasado el plazo, un cambio se guarda");
    os.settings.bluetooth = true;
    assert!(!os.guardar_si_cambio(10.5), "dentro del plazo, espera");
    assert!(os.guardar_si_cambio(12.5), "y después lo guarda");
    let de_nuevo = OsApp::create_in(None, dir);
    assert!(de_nuevo.settings.dnd && de_nuevo.settings.bluetooth);
}

#[test]
fn un_estado_danado_no_impide_arrancar() {
    let dir = fresh_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(memoria::archivo(&dir), "{ esto no es json").unwrap();
    let os = OsApp::create_in(None, dir.clone());
    // Arranca como de fábrica y deja el archivo malo aparte, por si sirve para rescatar algo.
    assert!(os.settings.dark);
    assert_eq!(os.notes.len(), 2);
    assert!(!memoria::archivo(&dir).exists());
    assert!(dir.join("estado.json.dañado").is_file());

    // Valores fuera de rango (un archivo editado a mano) se corrigen en vez de romper el sistema.
    std::fs::write(memoria::archivo(&dir), r#"{"version":1,"ajustes":{"brillo":99.0,"fondo":4000,"tamano_iconos":-3.0},"nota_elegida":50,"guia_paso":999}"#).unwrap();
    let os = OsApp::create_in(None, dir.clone());
    assert_eq!(os.settings.brightness, 1.0);
    assert!(os.settings.wallpaper < WALLPAPERS.len());
    assert!(os.settings.icon_size >= 56.0);
    assert_eq!(os.sel_note, 0);
    assert!(os.guide_step < os.guide_done.len());
    assert!(os.fs.nodes.contains_key("/"), "sin archivos guardados, quedan los de fábrica");

    // Un estado de una versión futura se deja intacto y se parte de fábrica.
    std::fs::write(memoria::archivo(&dir), r#"{"version":99,"ajustes":{"oscuro":false}}"#).unwrap();
    let os = OsApp::create_in(None, dir.clone());
    assert!(os.settings.dark);
}

// ---------- en un equipo real no se muestran datos inventados ----------

#[test]
fn con_android_las_conexiones_son_las_reales() {
    let (mut h, pedido) = tablet_con_android(LANDSCAPE);
    tap(&mut h, "Ajustes");
    // Nada de redes de mentira: el estado real y un botón hacia los Ajustes de Android.
    assert!(h.query_by_label("Casa_5G   · señal alta").is_none());
    // Este Android de prueba no dice nada del Wi-Fi: la pantalla no inventa que está conectado.
    let _ = h.get_by_label("El equipo no informa si hay Wi-Fi");
    tap(&mut h, "Abrir Ajustes de Android");
    assert_eq!(pedido.lock().unwrap().as_slice(), &["ajustes".to_string()]);
    // En el panel rápido, «Wi-Fi» no es un interruptor de adorno: abre los ajustes de Android.
    tap(&mut h, "Inicio");
    tap(&mut h, "Panel rápido");
    let antes = h.state().settings.wifi;
    tap(&mut h, "Wi-Fi");
    assert_eq!(pedido.lock().unwrap().len(), 2);
    assert_eq!(h.state().settings.wifi, antes);
    assert!(!h.state().quick_panel, "el panel se cierra al salir hacia Android");
    // Los ajustes propios de Óxido OS sí siguen siendo interruptores.
    tap(&mut h, "Panel rápido");
    tap(&mut h, "Modo oscuro");
    assert!(!h.state().settings.dark);
}

/// Un equipo sin Android (como el modo directo): mide el procesador y no maneja conexiones.
pub(crate) struct KernelDePrueba;

impl plataforma::Puente for KernelDePrueba {
    fn nombre(&self) -> &'static str {
        "kernel Linux"
    }
    fn leer(&mut self) -> plataforma::Lectura {
        plataforma::Lectura { wifi: Some(true), ..Default::default() }
    }
    fn actividad(&mut self) -> Option<plataforma::Actividad> {
        Some(plataforma::Actividad {
            nucleos: vec![0.10, 0.20, 0.30, 0.40, 0.50, 0.60, 0.70, 0.80],
            procesos: vec![
                plataforma::Proceso { pid: 1, nombre: "oxido-directo".into(), mem_mib: 92.4 },
                plataforma::Proceso { pid: 4563, nombre: "composer@2.1-se".into(), mem_mib: 5.0 },
            ],
        })
    }
}

#[test]
fn sin_android_el_monitor_muestra_lo_que_mide_el_kernel() {
    let mut app = fresh_app();
    app.phase = Phase::Desktop;
    app.equipo = plataforma::Equipo::con_puente(Box::new(KernelDePrueba));
    let mut h = tablet_with(app, LANDSCAPE);
    h.run_steps(3);
    tap(&mut h, "Monitor");
    h.run_steps(3);
    let _ = h.get_by_label("Uso por núcleo (medido por el kernel)");
    let _ = h.get_by_label("oxido-directo");
    let _ = h.get_by_label("composer@2.1-se");
    assert!(h.query_by_label("compositor").is_none(), "sin procesos de ejemplo cuando hay datos reales");
    assert_eq!(h.state().monitor.real.as_ref().map(|a| a.nucleos.len()), Some(8));
    // El gráfico de uso total sigue a la medición real (promedio 45 %).
    assert!((h.state().monitor.hist.last().copied().unwrap() - 0.45).abs() < 0.001);

    // En Ajustes, el estado real (este equipo sí informa que hay Wi-Fi) y sin botón hacia Android.
    tap(&mut h, "Inicio");
    tap(&mut h, "Ajustes");
    let _ = h.get_by_label("Conectada a una red Wi-Fi");
    assert!(h.query_by_label("Abrir Ajustes de Android").is_none());

    // Sin Android y sin un perfil que diga cuál es el Wi-Fi, tocar «Wi-Fi» avisa que no se puede,
    // en vez de fingir que lo apaga.
    tap(&mut h, "Inicio");
    tap(&mut h, "Panel rápido");
    tap(&mut h, "Wi-Fi");
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.contains("no sabe manejar el Wi-Fi")));
    assert!(h.state().settings.wifi);
    // Si el perfil lo dice, es un interruptor de verdad (y viene apagado).
    h.state_mut().wifi.disponible = true;
    h.run_steps(2);
    assert!(!h.state().settings.wifi_directo);
    tap(&mut h, "Wi-Fi");
    assert!(h.state().settings.wifi_directo);
    tap(&mut h, "Wi-Fi");
    assert!(!h.state().settings.wifi_directo);
    h.state_mut().wifi.disponible = false;
    h.run_steps(2);
    // El Bluetooth tampoco, si el perfil no dice cómo; si lo dice, es un interruptor de verdad.
    let antes = h.state().settings.bluetooth;
    tap(&mut h, "Bluetooth");
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.contains("no sabe manejar el Bluetooth")));
    assert_eq!(h.state().settings.bluetooth, antes);
    h.state_mut().bluetooth.disponible = true;
    h.run_steps(2);
    tap(&mut h, "Bluetooth");
    assert_eq!(h.state().settings.bluetooth, !antes);
}

#[test]
fn en_el_simulador_el_monitor_avisa_que_es_simulado() {
    let mut h = tablet(LANDSCAPE);
    tap(&mut h, "Monitor");
    let _ = h.get_by_label("Uso por núcleo (simulado)");
    let _ = h.get_by_label("Lista de ejemplo: solo las apps de Óxido OS abiertas son reales.");
}

#[test]
fn uso_de_nucleos_desde_proc_stat() {
    // Dos lecturas de /proc/stat separadas por un segundo (100 tics por núcleo).
    let antes = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0 0 0\nintr 1 2 3\n";
    let ahora = "cpu  175 0 125 900 0 0 0 0 0 0\ncpu0 100 0 75 425 0 0 0 0 0 0\ncpu1 75 0 50 475 0 0 0 0 0 0\nintr 4 5 6\n";
    let (a, b) = (plataforma::tiempos_de_nucleos(antes), plataforma::tiempos_de_nucleos(ahora));
    assert_eq!(a.len(), 2, "la línea «cpu» (el total) no cuenta como núcleo");
    assert_eq!(plataforma::uso_entre(&a, &b), vec![0.75, 0.25]);
    // La primera lectura no tiene con qué compararse: uso cero, no un número inventado.
    assert_eq!(plataforma::uso_entre(&[], &b), vec![0.0, 0.0]);
    assert!(plataforma::tiempos_de_nucleos("basura").is_empty());
}

/// Óxido OS es el único programa del equipo: si un motor de documentos falla por dentro con un
/// archivo raro, eso tiene que volver como un error que se muestra, no botar el sistema.
#[test]
fn una_falla_interna_de_un_motor_vuelve_como_error() {
    let bien = plataforma::protegido("sumar", || 2 + 2);
    assert_eq!(bien, Ok(4));
    let mal: Result<u32, String> = plataforma::protegido("abrir un archivo de prueba", || panic!("esto es una falla de prueba, no un error del sistema"));
    let aviso = mal.unwrap_err();
    assert!(aviso.contains("abrir un archivo de prueba"), "{aviso}");
    assert!(!aviso.contains("falla de prueba"), "el detalle técnico va al registro, no a la pantalla: {aviso}");
    // Y el programa sigue andando.
    assert_eq!(plataforma::protegido("seguir", || "sigue"), Ok("sigue"));
}

/// Las apps de ArtCraft viven en otros dos manifiestos (con-pdfcraft/Cargo.toml y
/// con-artcraft/Cargo.toml) que compilan estas mismas fuentes. Los tres deben pedir lo mismo en
/// todo lo demás: si uno cambia una biblioteca y otro no, el sistema con esas apps y el sistema
/// base dejarían de ser el mismo.
#[test]
fn los_manifiestos_piden_lo_mismo() {
    let raiz = raiz_del_repositorio();
    let leer = |ruta: std::path::PathBuf| -> Vec<String> {
        let texto = std::fs::read_to_string(&ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
        let mut lineas: Vec<String> =
            texto.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect();
        lineas.sort();
        lineas
    };
    let base = leer(raiz.join("Cargo.toml"));
    // Lo único propio de cada variante: sus apps, las bibliotecas que ellas fijan, y las rutas un nivel más arriba.
    let de_pdfcraft: &[&str] = &["pdfcraft-", "hayro", "lopdf", "vello_", "[patch.crates-io]", "pdfcraft = []"];
    let de_artcraft: &[&str] = &["gridcraft", "wordcraft", "deckcraft", "tipografias = []", "epaint = { path"];
    let variantes: [(&str, Vec<&str>, &str); 2] = [
        ("con-pdfcraft", de_pdfcraft.to_vec(), ", \"pdfcraft\"]"),
        ("con-artcraft", [de_pdfcraft, de_artcraft].concat(), ", \"pdfcraft\", \"gridcraft\", \"wordcraft\", \"deckcraft\"]"),
    ];
    for (carpeta, propias, rasgos) in variantes {
        // Los rasgos de fábrica se comparan antes de filtrar: esa línea nombra a las apps.
        let mut variante: Vec<String> = leer(raiz.join(carpeta).join("Cargo.toml"))
            .into_iter()
            .map(|l| l.replace("\"../", "\"").replace(rasgos, "]"))
            .filter(|l| !propias.iter().any(|p| l.contains(p)) || base.contains(l))
            .collect();
        variante.sort();
        assert_eq!(base, variante, "Cargo.toml y {carpeta}/Cargo.toml ya no coinciden");
    }
}

/// La carpeta del repositorio, se compile con el manifiesto que se compile.
fn raiz_del_repositorio() -> &'static std::path::Path {
    let aqui = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if aqui.ends_with("con-pdfcraft") || aqui.ends_with("con-artcraft") {
        aqui.parent().unwrap()
    } else {
        aqui
    }
}

// ---------- Documentos por USB ----------

#[test]
fn la_pregunta_por_los_documentos_se_contesta_tocando() {
    for (boton, esperado) in [("Permitir", true), ("No permitir", false)] {
        let mut h = tablet(PORTRAIT);
        h.state_mut().archivos_usb.pregunta = true;
        h.run_steps(3);
        let _ = h.get_by_label("¿Mostrarle tus archivos a este computador?");
        tap(&mut h, boton);
        assert_eq!(h.state().archivos_usb.respuesta, Some(esperado), "al tocar «{boton}»");
        assert!(!h.state().archivos_usb.pregunta);
        h.run_steps(2);
        assert!(h.query_by_label("¿Mostrarle tus archivos a este computador?").is_none(), "la pregunta se va al contestar");
    }
}

#[test]
fn bloqueada_no_pregunta_por_los_documentos() {
    let mut app = fresh_app();
    app.phase = Phase::Lock;
    app.archivos_usb.pregunta = true;
    let mut h = tablet_with(app, PORTRAIT);
    h.run_steps(3);
    assert!(h.query_by_label("¿Mostrarle tus archivos a este computador?").is_none());
    // El puerto de diagnóstico sí pregunta con la tablet bloqueada (es otra puerta).
    h.state_mut().puerto.pregunta = true;
    h.run_steps(2);
    let _ = h.get_by_label("¿Dejar pasar a este computador?");
}

#[test]
fn ajustes_deja_elegir_a_quien_se_le_muestran_los_documentos() {
    use crate::plataforma::PermisoUsb;
    // Las puertas USB existen cuando Óxido OS corre en un equipo de verdad, sin Android.
    let mut app = fresh_app();
    app.phase = Phase::Desktop;
    app.equipo = plataforma::Equipo::con_puente(Box::new(EquipoDePrueba { brillos: Default::default() }));
    app.archivos_usb.disponible = true;
    let mut h = tablet_with(app, PORTRAIT);
    h.run_steps(3);
    tap(&mut h, "Ajustes");
    h.run_steps(3);
    let _ = h.get_by_label("Archivos por USB");
    assert_eq!(h.state().archivos_usb.permiso, PermisoUsb::Cerrado, "viene cerrado");
    let _ = h.get_by_label("La tablet no ofrece sus archivos por el cable.");
    tap(&mut h, "Compartir siempre");
    assert_eq!(h.state().archivos_usb.permiso, PermisoUsb::Siempre);
    tap(&mut h, "No compartir");
    assert_eq!(h.state().archivos_usb.permiso, PermisoUsb::Cerrado);
    // Lo elegido se recuerda de un arranque a otro.
    h.state_mut().archivos_usb.permiso = PermisoUsb::Preguntar;
    let guardado = h.state().estado();
    let mut otra = fresh_app();
    otra.aplicar_estado(guardado);
    assert_eq!(otra.archivos_usb.permiso, PermisoUsb::Preguntar);
}

// ---------- Bluetooth ----------

fn orejas(enlace: bluetooth::Enlace, guardado: bool) -> bluetooth::Aparato {
    bluetooth::Aparato { direccion: "AB:CD:EF:12:34:56".parse().unwrap(), nombre: "Orejas".into(), clase: 0x240404, guardado, enlace, aviso: None }
}

#[test]
fn ajustes_maneja_el_bluetooth() {
    use bluetooth::{Encendido, Enlace, Pedido, Vista};
    let mut app = fresh_app();
    app.phase = Phase::Desktop;
    app.equipo = plataforma::Equipo::con_puente(Box::new(KernelDePrueba));
    app.settings.bluetooth = true;
    let mut h = tablet_with(app, PORTRAIT);
    h.run_steps(3);
    tap(&mut h, "Ajustes");
    h.run_steps(3);
    assert!(h.query_by_label("Buscar aparatos").is_none(), "sin un chip que manejar, no se ofrece");
    h.state_mut().bluetooth.disponible = true;
    h.run_steps(2);
    let _ = h.get_by_label("Encendiendo…");
    h.state_mut().bluetooth.vista = Vista { encendido: Encendido::Listo, ..Default::default() };
    h.run_steps(2);
    let d = orejas(Enlace::Suelto, false).direccion;
    // Cada botón pide lo suyo, y nada más.
    tap(&mut h, "Buscar aparatos");
    assert_eq!(std::mem::take(&mut h.state_mut().bluetooth.pedidos), [Pedido::Buscar]);
    for (enlace, guardado, estado, boton, pedido) in [
        (Enlace::Suelto, false, "Audífonos · cerca", "Conectar", Pedido::Conectar(d)),
        (Enlace::Conectando, false, "Audífonos · conectando…", "Cancelar", Pedido::Desconectar(d)),
        (Enlace::Sonido, true, "Audífonos · conectado: el sonido sale por aquí", "Desconectar", Pedido::Desconectar(d)),
        (Enlace::Suelto, true, "Audífonos · emparejado", "Olvidar", Pedido::Olvidar(d)),
    ] {
        h.state_mut().bluetooth.vista.aparatos = vec![orejas(enlace, guardado)];
        h.run_steps(2);
        let _ = h.get_by_label("Orejas");
        let _ = h.get_by_label(estado);
        assert_eq!(h.query_by_label("Olvidar").is_some(), guardado, "solo se olvida lo emparejado");
        tap(&mut h, boton);
        assert_eq!(std::mem::take(&mut h.state_mut().bluetooth.pedidos), [pedido], "{boton}");
    }
    // Una falla se explica en vez de mostrar una lista vacía.
    h.state_mut().bluetooth.vista = Vista { encendido: Encendido::Falla("el chip no contestó".into()), ..Default::default() };
    h.run_steps(2);
    let _ = h.get_by_label("Motivo: el chip no contestó.");
    tap(&mut h, "Intentar de nuevo");
    assert_eq!(h.state().bluetooth.pedidos, [Pedido::Encender]);
    assert!(h.query_by_label("Buscar aparatos").is_none());
}

// ---------- Wi-Fi ----------

#[test]
fn ajustes_maneja_el_wifi() {
    use wifi::{Conexion, Encendido, Enlace, Etapa, Pedido, RedVista, Seguridad, Vista};
    let mut app = fresh_app();
    app.phase = Phase::Desktop;
    app.equipo = plataforma::Equipo::con_puente(Box::new(KernelDePrueba));
    let mut h = tablet_with(app, PORTRAIT);
    h.run_steps(3);
    tap(&mut h, "Ajustes");
    h.run_steps(3);
    assert!(h.query_by_label("Redes con clave (WPA2) y abiertas").is_none(), "sin una interfaz que manejar, no se ofrece");
    h.state_mut().wifi.disponible = true;
    h.run_steps(2);
    // Viene apagado: está el interruptor y nada más.
    let _ = h.get_by_label("Redes con clave (WPA2) y abiertas");
    assert!(!h.state().settings.wifi_directo);
    assert!(h.query_by_label("Buscar redes").is_none());
    h.state_mut().settings.wifi_directo = true;
    h.run_steps(2);
    let _ = h.get_by_label("Encendiendo…");
    let red = |nombre: &str, seguridad, guardada, enlace, aviso: Option<&str>| RedVista { nombre: nombre.into(), barras: 3, seguridad, guardada, enlace, aviso: aviso.map(String::from) };
    h.state_mut().wifi.vista = Vista { encendido: Encendido::Listo, redes: vec![red("cafe", Seguridad::Abierta, false, Enlace::Suelta, None)], ..Default::default() };
    // (Para que la pantalla no pida por su cuenta la búsqueda de cada tanto.)
    h.state_mut().wifi.ultima_busqueda = f64::MAX;
    h.run_steps(2);
    tap(&mut h, "Buscar redes");
    assert_eq!(std::mem::take(&mut h.state_mut().wifi.pedidos), [Pedido::Buscar]);
    // A una red abierta se entra de un toque, y se avisa que no cifra.
    let _ = h.get_by_label("abierta · señal buena · sin clave: lo que viaja no va cifrado");
    tap(&mut h, "Conectar");
    assert_eq!(std::mem::take(&mut h.state_mut().wifi.pedidos), [Pedido::Conectar { nombre: "cafe".into(), clave: None }]);

    // Una red con clave la pide antes: aparece el campo, y «Conectar» manda lo escrito.
    h.state_mut().wifi.vista.redes = vec![red("casa", Seguridad::Wpa2, false, Enlace::Suelta, None)];
    h.run_steps(2);
    tap(&mut h, "Conectar");
    h.run_steps(2);
    assert!(h.state().wifi.pedidos.is_empty(), "todavía no se pide nada");
    assert_eq!(h.state().wifi.pidiendo_clave, Some(("casa".into(), String::new())));
    // Con una clave demasiado corta se explica y no se manda.
    h.state_mut().wifi.pidiendo_clave = Some(("casa".into(), "corta".into()));
    h.run_steps(2);
    let _ = h.get_by_label("La clave tiene entre 8 y 63 letras, números o signos.");
    h.state_mut().wifi.pidiendo_clave = Some(("casa".into(), "la clave de casa".into()));
    h.run_steps(2);
    assert!(h.query_by_label("La clave tiene entre 8 y 63 letras, números o signos.").is_none());
    // (Hay dos «Conectar»: el de la red y el del campo. El del campo es el de más abajo.)
    let abajo = h.query_all_by_label("Conectar").map(|n| n.rect()).max_by(|a, b| a.center().y.total_cmp(&b.center().y)).unwrap();
    tap_at(&mut h, abajo.center());
    assert_eq!(std::mem::take(&mut h.state_mut().wifi.pedidos), [Pedido::Conectar { nombre: "casa".into(), clave: Some("la clave de casa".into()) }]);
    assert_eq!(h.state().wifi.pidiendo_clave, None, "el campo se cierra");

    // Cada estado muestra lo suyo y ofrece lo que corresponde.
    for (seguridad, guardada, enlace, aviso, linea, boton, pedido) in [
        (Seguridad::Wpa2, false, Enlace::Conectando(Etapa::Claves), None, "WPA2 · señal buena · comprobando la clave…", "Cancelar", Some(Pedido::Desconectar)),
        (Seguridad::Wpa2, true, Enlace::Conectada, None, "WPA2 · señal buena · conectada", "Desconectar", Some(Pedido::Desconectar)),
        (Seguridad::Wpa2, true, Enlace::Suelta, None, "WPA2 · señal buena · guardada", "Conectar", Some(Pedido::Conectar { nombre: "casa".into(), clave: None })),
        (Seguridad::Wpa2, true, Enlace::Suelta, None, "WPA2 · señal buena · guardada", "Olvidar", Some(Pedido::Olvidar("casa".into()))),
        // Una guardada cuya clave dejó de servir: se pide de nuevo en vez de insistir con la vieja.
        (Seguridad::Wpa2, true, Enlace::Suelta, Some("La clave no es correcta"), "No se conectó: La clave no es correcta.", "Cambiar clave", None),
        (Seguridad::Wpa3, false, Enlace::Suelta, None, "Solo WPA3: todavía no", "", None),
        (Seguridad::Empresa, false, Enlace::Suelta, None, "De empresa: todavía no", "", None),
        (Seguridad::Antigua, false, Enlace::Suelta, None, "Seguridad antigua: no", "", None),
    ] {
        h.state_mut().wifi.pidiendo_clave = None;
        h.state_mut().wifi.vista.redes = vec![red("casa", seguridad, guardada, enlace, aviso)];
        h.run_steps(2);
        let _ = h.get_by_label(linea);
        assert_eq!(h.query_by_label("Olvidar").is_some(), guardada, "solo se olvida lo guardado");
        if boton.is_empty() {
            assert!(h.query_by_label("Conectar").is_none(), "{linea}: no se ofrece entrar");
            continue;
        }
        tap(&mut h, boton);
        assert_eq!(std::mem::take(&mut h.state_mut().wifi.pedidos), pedido.clone().into_iter().collect::<Vec<_>>(), "{boton}");
        if pedido.is_none() {
            assert_eq!(h.state().wifi.pidiendo_clave, Some(("casa".into(), String::new())), "{boton} abre el campo de la clave");
        }
    }

    // Conectada, se ve con qué dirección.
    h.state_mut().wifi.vista.conexion = Some(Conexion {
        nombre: "casa".into(),
        ip: "192.168.1.23".parse().unwrap(),
        mascara: "255.255.255.0".parse().unwrap(),
        puerta: None,
        dns: vec![],
        senal: Some(-58),
        velocidad: Some(433.3),
        frecuencia: 5540,
    });
    h.run_steps(2);
    let _ = h.get_by_label("Dirección 192.168.1.23 · 5 GHz · -58 dBm · 433 Mb/s");
    // El modo avión lo apaga sin cambiar lo que la persona eligió.
    h.state_mut().settings.airplane = true;
    h.run_steps(2);
    let _ = h.get_by_label("Apagado mientras esté el modo avión.");
    assert!(h.state().settings.wifi_directo);
    h.state_mut().settings.airplane = false;
    // Una falla se explica en vez de mostrar una lista vacía.
    h.state_mut().wifi.vista = Vista { encendido: Encendido::Falla("el chip no contestó".into()), ..Default::default() };
    h.run_steps(2);
    let _ = h.get_by_label("Motivo: el chip no contestó.");
    tap(&mut h, "Intentar de nuevo");
    assert_eq!(h.state().wifi.pedidos, [Pedido::Encender]);
    // Lo elegido se recuerda de un arranque a otro, y de fábrica viene apagado.
    let guardado = h.state().estado();
    let mut otra = fresh_app();
    assert!(!otra.settings.wifi_directo);
    otra.aplicar_estado(guardado);
    assert!(otra.settings.wifi_directo);
}

#[test]
fn emparejar_pregunta_por_el_numero() {
    use bluetooth::{Encendido, Pedido, Pregunta, Vista};
    let pregunta = |escribirlo| Vista {
        encendido: Encendido::Listo,
        pregunta: Some(Pregunta { direccion: "AB:CD:EF:12:34:56".parse().unwrap(), nombre: "Orejas".into(), codigo: 4_321, escribirlo }),
        ..Default::default()
    };
    for (boton, si) in [("Es el mismo", true), ("No es el mismo", false)] {
        let mut h = tablet(PORTRAIT);
        h.state_mut().bluetooth.vista = pregunta(false);
        h.run_steps(3);
        assert!(h.query_by_label_contains("004 321").is_some(), "con sus ceros adelante");
        tap(&mut h, boton);
        assert_eq!(h.state().bluetooth.pedidos, [Pedido::Contestar(si)]);
        h.run_steps(2);
        assert!(h.query_by_label_contains("004 321").is_none());
    }
    // El que se escribe en el otro aparato no se puede confirmar aquí.
    let mut h = tablet(PORTRAIT);
    h.state_mut().bluetooth.vista = pregunta(true);
    h.run_steps(3);
    assert!(h.query_by_label("Es el mismo").is_none());
    tap(&mut h, "Cancelar");
    assert_eq!(h.state().bluetooth.pedidos, [Pedido::Contestar(false)]);
    // Con la tablet bloqueada, quien la encuentre no puede emparejar nada.
    let mut app = fresh_app();
    app.phase = Phase::Lock;
    app.bluetooth.vista = pregunta(false);
    let mut h = tablet_with(app, PORTRAIT);
    h.run_steps(3);
    assert!(h.query_by_label_contains("004 321").is_none() && h.query_by_label("Es el mismo").is_none());
}

#[test]
fn archivos_muestra_lo_que_llego_a_documentos() {
    let mut h = tablet(PORTRAIT);
    // Llega un PDF y una carta por fuera de las apps, como los deja un computador por USB.
    let documentos = h.state().carpeta_documentos();
    std::fs::write(documentos.join("Contrato.pdf"), [0x25u8, 0x50, 0x44, 0x46, 0x2d, 0xff, 0xfe, 0x00, 0x01]).unwrap();
    std::fs::write(documentos.join("carta.txt"), "Hola desde el computador").unwrap();
    tap(&mut h, "Archivos");
    h.run_steps(3);
    tap(&mut h, "Documentos");
    h.run_steps(2);
    let _ = h.get_by_label("Contrato.pdf");
    // El texto se abre en el editor…
    tap(&mut h, "carta.txt");
    h.run_steps(2);
    assert_eq!(h.state().files.buf, "Hola desde el computador");
    assert!(!h.state().files.no_es_texto);
    // …y lo que no es texto se muestra como lo que es, sin editor que pueda dañarlo.
    tap(&mut h, "Contrato.pdf");
    h.run_steps(2);
    assert!(h.state().files.no_es_texto);
    assert!(h.query_by_label("Guardar").is_none());
    assert_eq!(std::fs::read(documentos.join("Contrato.pdf")).unwrap().len(), 9);
}
