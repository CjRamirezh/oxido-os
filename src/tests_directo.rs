//! Pruebas de Óxido OS «directo» (sin Android): el dibujante por software, el giro de
//! pantalla y el panel táctil del kernel. Corren en el PC con los mismos píxeles y los
//! mismos avisos que entrega la tablet (panel de 1200×1920, densidad 1,5).

use crate::directo::pantalla::{fila_del_panel, Giro};
use crate::directo::tactil::{Aviso, Dispositivo, Fase};
use crate::directo::{Motor, Opciones, Traductor};
use crate::raster::{Dano, Lienzo, LADO};
use crate::{AppId, OsApp, Phase};
use egui::Event;

const PANEL: (usize, usize) = (1200, 1920);
const DENSIDAD: f32 = 1.5;

fn carpeta() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("datos-de-prueba")
        .join(format!("directo-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn sistema() -> OsApp {
    let mut os = OsApp::create_in(None, carpeta());
    os.music.audio_off = true;
    os.phase = Phase::Desktop;
    os
}

/// Un toque del dedo en el panel (en píxeles del panel), tal como lo informa el kernel.
fn toque(motor: &mut Motor, os: &mut OsApp, t: &mut Traductor, reloj: &mut f64, x: f32, y: f32) {
    let (nx, ny) = (x / t.panel.0, y / t.panel.1);
    let mut ev = Vec::new();
    t.traducir(Aviso::Dedo { id: 0, fase: Fase::Toca, x: nx, y: ny }, &mut ev);
    *reloj += 1.0 / 60.0;
    motor.fotograma(os, *reloj, ev);
    let mut ev = Vec::new();
    t.traducir(Aviso::Dedo { id: 0, fase: Fase::Suelta, x: nx, y: ny }, &mut ev);
    *reloj += 0.05;
    motor.fotograma(os, *reloj, ev);
    for _ in 0..3 {
        *reloj += 1.0 / 60.0;
        motor.fotograma(os, *reloj, Vec::new());
    }
}

/// Repinta la pantalla entera desde cero con el estado actual y devuelve la imagen.
fn desde_cero(motor: &mut Motor, os: &mut OsApp, reloj: f64) -> Lienzo {
    motor.dibujante.repintar_todo = true;
    motor.fotograma(os, reloj, Vec::new());
    motor.lienzo.clone()
}

fn distintos(a: &Lienzo, b: &Lienzo) -> usize {
    a.px.iter().zip(&b.px).filter(|(x, y)| x != y).count()
}

#[test]
fn el_dibujante_pinta_el_escritorio() {
    let mut os = sistema();
    let mut motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
    for i in 0..4 {
        motor.fotograma(&mut os, i as f64 / 60.0, Vec::new());
    }
    let l = &motor.lienzo;
    // El fondo «Atardecer óxido»: naranjo arriba a la izquierda, morado abajo a la derecha.
    let [r, g, b, a] = l.pixel(8, 120);
    assert!(r > 200 && g > 90 && b < 110 && a == 255, "arriba a la izquierda debe ser naranjo: {:?}", [r, g, b, a]);
    let [r, _, b, _] = l.pixel(1190, 1700);
    assert!(b > r, "abajo a la derecha debe tirar a morado");
    // Hay letras: en la zona del reloj grande debe haber píxeles casi blancos.
    // (El fondo ahí es naranjo, con poco azul: un píxel con mucho azul solo puede ser de una letra.)
    let blancos = (100..330).flat_map(|y| (80..600).map(move |x| (x, y))).filter(|(x, y)| l.pixel(*x, *y)[2] > 180).count();
    assert!(blancos > 500, "el reloj del escritorio debe verse (hay {blancos} píxeles blancos)");
    // Ningún píxel queda transparente: la pantalla es opaca.
    assert!(l.px.iter().all(|p| p >> 24 == 255));
}

#[test]
fn una_pantalla_quieta_no_se_repinta() {
    let mut os = sistema();
    os.open_app(AppId::Calc);
    let mut motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
    let mut dano = None;
    for i in 0..6 {
        dano = motor.fotograma(&mut os, i as f64 / 60.0, Vec::new()).1;
    }
    assert_eq!(dano, None, "sin cambios no debe repintarse nada");
    assert_eq!(motor.dibujante.baldosas_pintadas, 0);
}

#[test]
fn repintar_solo_lo_que_cambia_da_la_misma_imagen_que_repintar_todo() {
    let mut os = sistema();
    let mut motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
    let mut t = Traductor::nuevo((PANEL.0 as f32, PANEL.1 as f32), Giro::Normal, DENSIDAD);
    let mut reloj = 0.0;
    for _ in 0..4 {
        reloj += 1.0 / 60.0;
        motor.fotograma(&mut os, reloj, Vec::new());
    }
    // Abrir Ajustes tocando su icono (primera fila, primera columna del escritorio vertical).
    toque(&mut motor, &mut os, &mut t, &mut reloj, 285.0, 620.0);
    assert_eq!(os.current, Some(AppId::Settings), "el toque debe abrir Ajustes");
    // Cambiar de sección dentro de Ajustes («Pantalla») y volver al inicio.
    toque(&mut motor, &mut os, &mut t, &mut reloj, 120.0, 242.0);
    let incremental = motor.lienzo.clone();
    let completa = desde_cero(&mut motor, &mut os, reloj);
    assert_eq!(distintos(&incremental, &completa), 0, "tras varios cambios parciales la imagen debe ser idéntica a pintarla entera");

    // Botón Inicio de la barra de abajo: vuelve el escritorio.
    toque(&mut motor, &mut os, &mut t, &mut reloj, 600.0, 1884.0);
    assert_eq!(os.current, None);
    let incremental = motor.lienzo.clone();
    let completa = desde_cero(&mut motor, &mut os, reloj);
    assert_eq!(distintos(&incremental, &completa), 0);
}

#[test]
fn saltarse_lo_tapado_no_cambia_la_imagen() {
    for app in [None, Some(AppId::Settings), Some(AppId::Files), Some(AppId::Store), Some(AppId::Guide)] {
        let pintar = |sin_tapar: bool| {
            let mut os = sistema();
            if let Some(a) = app {
                os.open_app(a);
            }
            let mut motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
            motor.dibujante.sin_tapar = sin_tapar;
            for i in 0..4 {
                motor.fotograma(&mut os, i as f64 / 60.0, Vec::new());
            }
            desde_cero(&mut motor, &mut os, 0.1)
        };
        let (mut con, sin) = (pintar(false), pintar(true));
        // Las dos imágenes se pintan en momentos distintos, y la pantalla muestra la hora: si
        // justo cambió el minuto entre una y otra, se repite la primera.
        if distintos(&con, &sin) != 0 {
            con = pintar(false);
        }
        assert_eq!(distintos(&con, &sin), 0, "con {app:?} abierta, ocultar lo tapado no debe cambiar ningún píxel");
    }
}

#[test]
fn un_hilo_o_muchos_dan_la_misma_imagen() {
    let pintar = |hilos: usize| {
        let mut os = sistema();
        os.open_app(AppId::Guide);
        let mut motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
        motor.dibujante.hilos = hilos;
        for i in 0..4 {
            motor.fotograma(&mut os, i as f64 / 60.0, Vec::new());
        }
        motor.lienzo.clone()
    };
    assert_eq!(distintos(&pintar(1), &pintar(8)), 0);
}

#[test]
fn el_dano_cubre_lo_que_cambio() {
    let mut os = sistema();
    os.open_app(AppId::Calc);
    let mut motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
    let mut t = Traductor::nuevo((PANEL.0 as f32, PANEL.1 as f32), Giro::Normal, DENSIDAD);
    let mut reloj = 0.0;
    for _ in 0..5 {
        reloj += 1.0 / 60.0;
        motor.fotograma(&mut os, reloj, Vec::new());
    }
    let antes = motor.lienzo.clone();
    // Un toque en medio de la calculadora cambia algo (una tecla o el visor).
    let mut ev = Vec::new();
    t.traducir(Aviso::Dedo { id: 0, fase: Fase::Toca, x: 0.5, y: 0.5 }, &mut ev);
    reloj += 1.0 / 60.0;
    let (_, dano) = motor.fotograma(&mut os, reloj, ev);
    let despues = &motor.lienzo;
    if let Some(d) = dano {
        assert!(d.x1 <= PANEL.0 && d.y1 <= PANEL.1 && d.x0 % LADO == 0 && d.y0 % LADO == 0);
        // Fuera de la zona informada no puede haber cambiado ningún píxel.
        for y in 0..PANEL.1 {
            for x in 0..PANEL.0 {
                if antes.px[y * PANEL.0 + x] != despues.px[y * PANEL.0 + x] {
                    assert!(x >= d.x0 && x < d.x1 && y >= d.y0 && y < d.y1, "cambió ({x},{y}) fuera del daño {d:?}");
                }
            }
        }
        assert!(d.area() < PANEL.0 * PANEL.1, "un toque no debería repintar la pantalla entera");
    } else {
        assert_eq!(distintos(&antes, despues), 0);
    }
}

#[test]
fn el_giro_lleva_cada_punto_del_panel_a_su_lugar() {
    // Una imagen de prueba donde cada píxel dice su propia posición.
    for giro in [Giro::Normal, Giro::Derecha, Giro::Invertido, Giro::Izquierda] {
        let (w, h) = (12usize, 20usize); // panel en miniatura, vertical como el de la tablet
        let (lw, lh) = giro.logico(w, h);
        let mut l = Lienzo::nuevo(lw, lh);
        for y in 0..lh {
            for x in 0..lw {
                l.px[y * lw + x] = ((y as u32) << 16) | x as u32;
            }
        }
        for y in 0..h {
            let mut fila = vec![0u32; w];
            fila_del_panel(&l, giro, w, h, y, &mut fila, &|p| p);
            for (x, p) in fila.iter().enumerate() {
                // Lo que se ve en el punto (x, y) del panel debe ser justo donde «cae» un toque ahí.
                let (lx, ly) = giro.panel_a_logico(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32);
                assert_eq!((p & 0xFFFF, p >> 16), (lx as u32, ly as u32), "giro {giro:?}, panel ({x},{y})");
            }
        }
    }
    assert_eq!(Giro::Normal.logico(1200, 1920), (1200, 1920));
    assert_eq!(Giro::Derecha.logico(1200, 1920), (1920, 1200));
    assert_eq!(Giro::Normal.siguiente().siguiente().siguiente().siguiente(), Giro::Normal);
    assert_eq!(Giro::desde("90"), Some(Giro::Derecha));
    assert_eq!(Giro::desde("45"), None);
}

#[test]
fn en_horizontal_los_toques_tambien_caen_donde_se_ve() {
    // Tablet girada: lo dibujado mide 1920×1200 y el panel sigue siendo 1200×1920.
    let giro = Giro::Derecha;
    let (lw, lh) = giro.logico(PANEL.0, PANEL.1);
    let mut os = sistema();
    let mut motor = Motor::nuevo(lw, lh, DENSIDAD);
    let mut t = Traductor::nuevo((PANEL.0 as f32, PANEL.1 as f32), giro, DENSIDAD);
    let mut reloj = 0.0;
    for _ in 0..4 {
        reloj += 1.0 / 60.0;
        motor.fotograma(&mut os, reloj, Vec::new());
    }
    // El botón Inicio está al centro de la barra inferior de lo dibujado: (960, 1164) px.
    // En el panel eso queda en x = 1200 - 1164 = 36, y = 960.
    os.open_app(AppId::Notes);
    toque(&mut motor, &mut os, &mut t, &mut reloj, 36.0, 960.0);
    assert_eq!(os.current, None, "tocar Inicio con la tablet girada debe volver al escritorio");
}

#[test]
fn panel_tactil_protocolo_del_kernel() {
    // Lo mismo que manda «sec_touchscreen» en la SM-T510: ranura, identificador, posición, fin de paquete.
    let mut d = Dispositivo::de_prueba(1199, 1919);
    let mut avisos = Vec::new();
    for (tipo, codigo, valor) in [(3, 0x2f, 0), (3, 0x39, 4242), (3, 0x35, 600), (3, 0x36, 960), (1, 0x14a, 1), (0, 0, 0)] {
        d.procesar(tipo, codigo, valor, &mut avisos);
    }
    assert_eq!(avisos.len(), 1);
    let Aviso::Dedo { id, fase, x, y } = avisos[0] else { panic!("debía ser un dedo") };
    assert_eq!((id, fase), (0, Fase::Toca));
    assert!((x - 600.0 / 1199.0).abs() < 1e-4 && (y - 960.0 / 1919.0).abs() < 1e-4);

    // Se mueve, entra un segundo dedo, y se levantan los dos.
    avisos.clear();
    for (tipo, codigo, valor) in [(3, 0x35, 650), (0, 0, 0), (3, 0x2f, 1), (3, 0x39, 4243), (3, 0x35, 100), (3, 0x36, 200), (0, 0, 0)] {
        d.procesar(tipo, codigo, valor, &mut avisos);
    }
    assert!(matches!(avisos[0], Aviso::Dedo { id: 0, fase: Fase::Mueve, .. }));
    assert!(matches!(avisos[1], Aviso::Dedo { id: 1, fase: Fase::Toca, .. }));
    avisos.clear();
    for (tipo, codigo, valor) in [(3, 0x2f, 0), (3, 0x39, -1), (3, 0x2f, 1), (3, 0x39, -1), (0, 0, 0)] {
        d.procesar(tipo, codigo, valor, &mut avisos);
    }
    assert!(matches!(avisos[0], Aviso::Dedo { id: 0, fase: Fase::Suelta, .. }));
    assert!(matches!(avisos[1], Aviso::Dedo { id: 1, fase: Fase::Suelta, .. }));

    // Botones físicos: encendido (116) pulsado y soltado; la repetición (valor 2) se ignora.
    avisos.clear();
    for (tipo, codigo, valor) in [(1, 116, 1), (0, 0, 0), (1, 116, 2), (1, 116, 0), (0, 0, 0)] {
        d.procesar(tipo, codigo, valor, &mut avisos);
    }
    assert_eq!(avisos, vec![Aviso::Tecla { codigo: 116, pulsada: true }, Aviso::Tecla { codigo: 116, pulsada: false }]);
}

#[test]
fn solo_el_primer_dedo_hace_de_puntero() {
    let mut t = Traductor::nuevo((1200.0, 1920.0), Giro::Normal, 1.5);
    let mut ev = Vec::new();
    t.traducir(Aviso::Dedo { id: 0, fase: Fase::Toca, x: 0.5, y: 0.5 }, &mut ev);
    t.traducir(Aviso::Dedo { id: 1, fase: Fase::Toca, x: 0.1, y: 0.1 }, &mut ev);
    t.traducir(Aviso::Dedo { id: 1, fase: Fase::Suelta, x: 0.1, y: 0.1 }, &mut ev);
    t.traducir(Aviso::Dedo { id: 0, fase: Fase::Suelta, x: 0.5, y: 0.5 }, &mut ev);
    let toques = ev.iter().filter(|e| matches!(e, Event::Touch { .. })).count();
    let botones = ev.iter().filter(|e| matches!(e, Event::PointerButton { .. })).count();
    assert_eq!(toques, 4, "cada dedo avisa su toque");
    assert_eq!(botones, 2, "solo el primer dedo pulsa y suelta el puntero");
    // El centro del panel, en puntos (densidad 1,5): 400 × 640.
    let Some(Event::PointerMoved(p)) = ev.iter().find(|e| matches!(e, Event::PointerMoved(_))) else { panic!() };
    assert!((p.x - 400.0).abs() < 0.01 && (p.y - 640.0).abs() < 0.01);
}

#[test]
fn opciones_de_la_linea_de_ordenes() {
    let a = |s: &str| -> Vec<String> { std::iter::once("oxido-directo").chain(s.split_whitespace()).map(String::from).collect() };
    let o = Opciones::de_argumentos(&a("--datos /tmp/x --giro 90 --segundos 30 --abrir monitor --control /tmp/c")).unwrap();
    assert_eq!(o.giro, Giro::Derecha);
    assert_eq!(o.segundos, Some(30.0));
    assert_eq!(o.abrir, Some(AppId::Monitor));
    assert_eq!(o.datos, std::path::PathBuf::from("/tmp/x"));
    assert!(Opciones::de_argumentos(&a("--giro 45")).is_err());
    assert!(Opciones::de_argumentos(&a("--abrir nada")).is_err());
    assert!(Opciones::de_argumentos(&a("--no-existe")).is_err());
    assert!(Opciones::de_argumentos(&a("--datos")).is_err(), "falta el valor");
    assert_eq!(Opciones::de_argumentos(&a("--tamano 1920x1200 --png x.png")).unwrap().tamano, Some((1920, 1200)));
    // El camino de pantalla y el formato de píxel se pueden pedir a mano.
    use crate::perfil::CaminoDePantalla;
    assert_eq!(Opciones::de_argumentos(&a("--info")).unwrap().pantalla, None, "por defecto manda el perfil del equipo");
    let o = Opciones::de_argumentos(&a("--pantalla kms --fb /dev/dri/card1 --formato xbgr8888")).unwrap();
    assert_eq!((o.pantalla, o.fb.as_deref(), o.formato.as_deref()), (Some(CaminoDePantalla::Kms), Some("/dev/dri/card1"), Some("xbgr8888")));
    assert_eq!(Opciones::de_argumentos(&a("--pantalla framebuffer")).unwrap().pantalla, Some(CaminoDePantalla::Framebuffer));
    assert!(Opciones::de_argumentos(&a("--pantalla wayland")).is_err());
    assert!(Opciones::de_argumentos(&a("--formato RGB565")).is_err());
}

// ---------- La pantalla por DRM/KMS ----------

/// Números al azar repetibles, para las pruebas.
fn azar_de(semilla: u32) -> impl FnMut(usize) -> usize {
    let mut s = semilla;
    move |n| {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((s >> 8) as usize) % n.max(1)
    }
}

#[test]
fn la_copia_por_zonas_da_lo_mismo_que_fila_por_fila() {
    use crate::directo::pantalla::{copiar_zona, pixel_de_pantalla, Zona};
    let mut azar = azar_de(2026);
    // Un panel chico, que no calza con las baldosas, y otro lo bastante grande como para que la
    // copia se reparta entre hilos. Dos formatos de pantalla: el corriente y uno con los colores
    // en otro orden. Y una memoria de pantalla con filas más largas que la imagen.
    for (w, h, zonas) in [(70usize, 100usize, 60), (410, 530, 6)] {
        for giro in [Giro::Normal, Giro::Derecha, Giro::Invertido, Giro::Izquierda] {
            for formato in [(0, 8, 16, 0xFF00_0000u32), (16, 8, 0, 0)] {
                let (lw, lh) = giro.logico(w, h);
                let mut l = Lienzo::nuevo(lw, lh);
                for (i, p) in l.px.iter_mut().enumerate() {
                    *p = (i as u32).wrapping_mul(2_654_435_761) & 0x00FF_FFFF;
                }
                let conv = |p: u32| pixel_de_pantalla(p, formato.0, formato.1, formato.2, formato.3);
                let paso = w * 4 + 12;
                for vez in 0..zonas {
                    // La primera, la pantalla entera; las demás, rectángulos al azar (también vacíos).
                    let zona = if vez == 0 {
                        Zona::todo(w, h)
                    } else {
                        let (x0, y0) = (azar(w), azar(h));
                        Zona { x0, y0, x1: (x0 + azar(w)).min(w), y1: (y0 + azar(h)).min(h) }
                    };
                    const MARCA: u32 = 0xDEAD_BEEF;
                    let mut mem = vec![MARCA; paso / 4 * h];
                    if zona.pixeles() > 0 {
                        unsafe { copiar_zona(&l, giro, w, h, zona, mem.as_mut_ptr() as *mut u8, paso, formato) };
                    }
                    let mut fila = vec![0u32; w];
                    for y in 0..h {
                        fila_del_panel(&l, giro, w, h, y, &mut fila, &conv);
                        for x in 0..paso / 4 {
                            let dentro = x < w && (zona.x0..zona.x1).contains(&x) && (zona.y0..zona.y1).contains(&y);
                            let esperado = if dentro { fila[x] } else { MARCA };
                            assert_eq!(mem[y * (paso / 4) + x], esperado, "giro {giro:?}, formato {formato:?}, zona {zona:?}, panel ({x},{y})");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn lo_que_cambia_en_lo_dibujado_cae_en_su_zona_del_panel() {
    use crate::raster::Dano;
    let mut azar = azar_de(7);
    let (w, h) = (36usize, 50usize);
    for giro in [Giro::Normal, Giro::Derecha, Giro::Invertido, Giro::Izquierda] {
        let (lw, lh) = giro.logico(w, h);
        for _ in 0..200 {
            let (x0, y0) = (azar(lw), azar(lh));
            let d = Dano { x0, y0, x1: (x0 + 1 + azar(lw)).min(lw), y1: (y0 + 1 + azar(lh)).min(lh) };
            let z = giro.zona_del_panel(d, w, h);
            // La zona tiene los mismos píxeles que lo que cambió, ni más ni menos…
            assert_eq!(z.pixeles(), (d.x1 - d.x0) * (d.y1 - d.y0), "giro {giro:?}, {d:?} → {z:?}");
            // …y cada punto suyo viene de un punto de lo que cambió.
            for (x, y) in [(z.x0, z.y0), (z.x1 - 1, z.y0), (z.x0, z.y1 - 1), (z.x1 - 1, z.y1 - 1)] {
                let (lx, ly) = giro.panel_a_logico(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32);
                assert!((d.x0..d.x1).contains(&(lx as usize)) && (d.y0..d.y1).contains(&(ly as usize)), "giro {giro:?}, {d:?} → {z:?}: ({x},{y}) viene de ({lx},{ly})");
            }
        }
        // Todo lo dibujado es todo el panel.
        assert_eq!(giro.zona_del_panel(Dano::todo(lw, lh), w, h), crate::directo::pantalla::Zona::todo(w, h));
    }
}

#[test]
fn con_dos_imagenes_y_zonas_la_pantalla_siempre_queda_completa() {
    use crate::directo::pantalla::{DosImagenes, Zona};
    // Un panel de 24×40: cada punto guarda en qué fotograma se pintó por última vez.
    const W: usize = 24;
    const H: usize = 40;
    let mut imagenes = [vec![u32::MAX; W * H], vec![u32::MAX; W * H]];
    let mut dibujado = vec![0u32; W * H];
    let mut dos = DosImagenes::nuevo(1);
    let mut azar = azar_de(99);
    for fotograma in 1..=800u32 {
        // Cambia un rectángulo al azar; de vez en cuando cambia todo.
        let zona = (azar(10) != 0).then(|| {
            let (x0, y0) = (azar(W), azar(H));
            Zona { x0, y0, x1: (x0 + 1 + azar(8)).min(W), y1: (y0 + 1 + azar(8)).min(H) }
        });
        let z = zona.unwrap_or(Zona::todo(W, H));
        for y in z.y0..z.y1 {
            dibujado[y * W + z.x0..y * W + z.x1].fill(fotograma);
        }
        // De vez en cuando, un giro o un despertar: hay que repintar las dos imágenes.
        if azar(25) == 0 {
            imagenes = [vec![u32::MAX; W * H], vec![u32::MAX; W * H]];
            dos.repintar_todo();
        }
        let c = dos.zona_por_copiar(zona).unwrap_or(Zona::todo(W, H));
        for y in c.y0..c.y1 {
            imagenes[dos.atras][y * W + c.x0..y * W + c.x1].copy_from_slice(&dibujado[y * W + c.x0..y * W + c.x1]);
        }
        // La imagen de atrás es la que pasa a pantalla: tiene que ser igual a lo dibujado.
        assert!(imagenes[dos.atras] == dibujado, "fotograma {fotograma}: quedaron puntos viejos en pantalla");
        dos.alternar();
    }
}

/// Cuánto tarda la copia a la pantalla en este computador, con cada giro (no comprueba nada: muestra).
///   cargo test --release --lib cuanto_tarda_la_copia -- --ignored --nocapture
#[test]
#[ignore = "es una medida, no una prueba"]
fn cuanto_tarda_la_copia_a_la_pantalla() {
    for (giro, simple, ahora) in crate::directo::pantalla::medir_copia(1200, 1920, 20) {
        println!("{giro:?}: {simple:.1} ms fila por fila → {ahora:.1} ms por baldosas");
    }
}

#[test]
fn con_dos_imagenes_alternadas_la_pantalla_siempre_queda_completa() {
    use crate::directo::pantalla::DosImagenes;
    // Un panel de 40 filas: cada fila guarda en qué fotograma se pintó por última vez.
    const ALTO: usize = 40;
    let mut imagenes = [[u32::MAX; ALTO]; 2];
    let mut dibujado = [0u32; ALTO];
    let mut dos = DosImagenes::nuevo(1);
    let mut semilla = 12345u32;
    let mut azar = move |n: u32| {
        semilla = semilla.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (semilla >> 8) % n
    };
    for fotograma in 1..=600u32 {
        // Cambia un tramo de filas al azar; de vez en cuando cambia todo.
        let dano = match azar(10) {
            0 => None,
            _ => {
                let a = azar(ALTO as u32) as usize;
                Some((a, (a + 1 + azar(8) as usize).min(ALTO)))
            }
        };
        let (a, b) = dano.unwrap_or((0, ALTO));
        dibujado[a..b].fill(fotograma);
        // De vez en cuando, un giro o un despertar: hay que repintar las dos imágenes.
        if azar(25) == 0 {
            imagenes = [[u32::MAX; ALTO]; 2];
            dos.repintar_todo();
        }
        let (c0, c1) = dos.filas_por_copiar(dano).unwrap_or((0, ALTO));
        imagenes[dos.atras][c0..c1].copy_from_slice(&dibujado[c0..c1]);
        // La imagen de atrás es la que pasa a pantalla: tiene que ser igual a lo dibujado.
        assert_eq!(imagenes[dos.atras], dibujado, "fotograma {fotograma}: quedaron filas viejas en pantalla");
        dos.alternar();
    }
}

#[test]
fn kms_elige_la_pantalla_propia_del_equipo_su_resolucion_y_su_controlador() {
    use crate::directo::kms::{elegir_conector, elegir_crtc, elegir_modo, nombre_de_conector, Codificador, Modo, CONECTADO, SIN_SABER};
    const DESCONECTADO: u32 = 2;
    let (hdmi, edp, dsi, escritura) = (11, 14, 16, 18);
    // Cada salida: (tipo, estado, cuántas resoluciones ofrece).
    // Con un monitor enchufado y el panel propio, gana el panel propio.
    assert_eq!(elegir_conector(&[(hdmi, CONECTADO, 5), (edp, CONECTADO, 2)]), Some(1));
    // Si el panel no está, el monitor.
    assert_eq!(elegir_conector(&[(edp, DESCONECTADO, 0), (hdmi, CONECTADO, 5)]), Some(1));
    // Un panel que no sabe decir si está conectado sirve cuando nadie más lo está…
    assert_eq!(elegir_conector(&[(hdmi, DESCONECTADO, 0), (dsi, SIN_SABER, 1)]), Some(1));
    // …pero no le gana a uno que sí dice estarlo.
    assert_eq!(elegir_conector(&[(dsi, SIN_SABER, 1), (hdmi, CONECTADO, 5)]), Some(1));
    // Sin resoluciones no hay nada que mostrar; y la salida «de escritura» no es una pantalla.
    assert_eq!(elegir_conector(&[(hdmi, CONECTADO, 0), (escritura, CONECTADO, 3)]), None);
    assert_eq!(elegir_conector(&[]), None);

    // La resolución: la que el panel marca como propia (bit 8); si no marca, la primera.
    let m = |w: u16, h: u16, tipo: u32| Modo { hdisplay: w, vdisplay: h, tipo, ..Default::default() };
    assert_eq!(elegir_modo(&[m(1920, 1080, 0), m(1280, 800, 8), m(640, 480, 0)]).map(|m| m.hdisplay), Some(1280));
    assert_eq!(elegir_modo(&[m(1920, 1080, 0), m(640, 480, 0)]).map(|m| m.hdisplay), Some(1920));
    assert!(elegir_modo(&[]).is_none());

    // El controlador de salida: el que la salida ya usa; si no, el primero que pueda alimentarla
    // (cada bit de `possible_crtcs` es una posición en la lista de controladores).
    let cod = |crtc_id: u32, possible_crtcs: u32| Codificador { crtc_id, possible_crtcs, ..Default::default() };
    assert_eq!(elegir_crtc(&[40, 50, 60], Some(&cod(50, 0b111)), &[cod(0, 0b001)]), Some(50));
    assert_eq!(elegir_crtc(&[40, 50, 60], None, &[cod(0, 0b110)]), Some(50));
    assert_eq!(elegir_crtc(&[40, 50, 60], Some(&cod(0, 0b100)), &[cod(0, 0b100)]), Some(60));
    assert_eq!(elegir_crtc(&[40, 50, 60], Some(&cod(99, 0)), &[cod(0, 0b001)]), Some(40), "un controlador que no está en la lista no cuenta");
    assert_eq!(elegir_crtc(&[40], None, &[cod(0, 0b010)]), None);

    assert_eq!(nombre_de_conector(edp, 1), "eDP-1");
    assert_eq!(nombre_de_conector(hdmi, 2), "HDMI-A-2");
    assert_eq!(nombre_de_conector(dsi, 1), "DSI-1");
    assert_eq!(nombre_de_conector(99, 1), "Unknown-1");
}

#[test]
fn cada_formato_de_pantalla_recibe_los_colores_en_su_lugar() {
    use crate::directo::kms::{formatos_en_orden, FORMATOS};
    use crate::directo::pantalla::pixel_de_pantalla;
    // Un píxel de lo dibujado: rojo 0x11, verde 0x22, azul 0x33.
    let dibujado = u32::from_le_bytes([0x11, 0x22, 0x33, 0x00]);
    for f in FORMATOS {
        let en_memoria = pixel_de_pantalla(dibujado, f.rojo, f.verde, f.azul, f.opaco).to_le_bytes();
        // Los nombres del kernel se leen del bit más alto al más bajo: «XRGB» en memoria es azul, verde, rojo, relleno.
        let esperado = if f.nombre.ends_with("RGB8888") { [0x33, 0x22, 0x11, 0xFF] } else { [0x11, 0x22, 0x33, 0xFF] };
        assert_eq!(en_memoria, esperado, "{}", f.nombre);
    }
    // El framebuffer clásico de la SM-T510 y el camino de Samsung usan el orden directo.
    assert_eq!(pixel_de_pantalla(dibujado, 0, 8, 16, 0xFF00_0000).to_le_bytes(), [0x11, 0x22, 0x33, 0xFF]);

    // El orden en que se prueban: el de siempre, o con el pedido a mano adelante.
    let nombres = |pedido| formatos_en_orden(pedido).unwrap().iter().map(|f| f.nombre).collect::<Vec<_>>();
    assert_eq!(nombres(None), ["XRGB8888", "XBGR8888", "ARGB8888", "ABGR8888"]);
    assert_eq!(nombres(Some("abgr8888")), ["ABGR8888", "XRGB8888", "XBGR8888", "ARGB8888"]);
    assert!(formatos_en_orden(Some("RGB565")).is_err());
}

#[test]
fn reconoce_el_aviso_de_que_la_imagen_ya_esta_en_pantalla() {
    use crate::directo::kms::hay_aviso_de_volteo;
    // Cada aviso del kernel: tipo, largo total y sus datos.
    let aviso = |tipo: u32, largo: u32| {
        let mut v = vec![0u8; largo as usize];
        v[..4].copy_from_slice(&tipo.to_ne_bytes());
        v[4..8].copy_from_slice(&largo.to_ne_bytes());
        v
    };
    let (refresco, volteo) = (1, 2);
    assert!(hay_aviso_de_volteo(&aviso(volteo, 32)));
    assert!(!hay_aviso_de_volteo(&aviso(refresco, 32)));
    assert!(hay_aviso_de_volteo(&[aviso(refresco, 32), aviso(volteo, 32)].concat()), "puede venir detrás de otro aviso");
    assert!(!hay_aviso_de_volteo(&[]));
    assert!(!hay_aviso_de_volteo(&aviso(volteo, 32)[..6]), "un aviso cortado no cuenta");
    // Un largo imposible no deja al programa dando vueltas.
    assert!(!hay_aviso_de_volteo(&[aviso(refresco, 8), vec![0u8; 16]].concat()));
}

#[test]
fn la_hora_local_es_la_de_chile() {
    use chrono::TimeZone;
    assert!(crate::fijar_zona("America/Santiago") || crate::ahora_local().and_utc().timestamp() > 0);
    // 25 de diciembre de 2026, 17:11 UTC: en Chile es horario de verano (UTC−3).
    let verano = chrono::Utc.with_ymd_and_hms(2026, 12, 25, 17, 11, 0).unwrap();
    assert_eq!(crate::hora_local_de(verano).format("%H:%M").to_string(), "14:11");
    // 1 de julio: horario de invierno (UTC−4).
    let invierno = chrono::Utc.with_ymd_and_hms(2026, 7, 1, 16, 0, 0).unwrap();
    assert_eq!(crate::hora_local_de(invierno).format("%H:%M").to_string(), "12:00");
    assert!(!crate::fijar_zona("Marte/Olympus"), "una zona que no existe se rechaza");
}

#[test]
fn dano_se_une() {
    let a = Dano { x0: 64, y0: 0, x1: 128, y1: 64 };
    let b = Dano { x0: 0, y0: 128, x1: 64, y1: 192 };
    assert_eq!(a.unir(b), Dano { x0: 0, y0: 0, x1: 128, y1: 192 });
    assert_eq!(Dano::todo(1200, 1920).area(), 1200 * 1920);
}

// ---------- Óxido OS como primer programa del sistema (init) ----------

#[test]
fn encuentra_las_particiones_por_nombre() {
    // Una copia en miniatura de /sys/class/block de la tablet.
    let sys = carpeta().join("sys");
    for (dev, nombre) in [("mmcblk0p14", "misc"), ("mmcblk0p28", "cache"), ("mmcblk0p33", "userdata")] {
        std::fs::create_dir_all(sys.join(dev)).unwrap();
        std::fs::write(sys.join(dev).join("uevent"), format!("MAJOR=179\nMINOR=28\nDEVNAME={dev}\nDEVTYPE=partition\nPARTN=28\nPARTNAME={nombre}\n")).unwrap();
    }
    std::fs::create_dir_all(sys.join("mmcblk0")).unwrap();
    std::fs::write(sys.join("mmcblk0").join("uevent"), "DEVNAME=mmcblk0\nDEVTYPE=disk\n").unwrap();
    use crate::directo::inicio::particion_en;
    assert_eq!(particion_en(&sys, "cache").as_deref(), Some("mmcblk0p28"));
    assert_eq!(particion_en(&sys, "misc").as_deref(), Some("mmcblk0p14"));
    assert_eq!(particion_en(&sys, "cach"), None, "el nombre debe calzar entero");
    assert_eq!(particion_en(&sys, "recovery"), None);
}

#[test]
fn borra_la_orden_de_arrancar_en_recuperacion_y_nada_mas() {
    use crate::directo::inicio::quitar_orden_en;
    let dir = carpeta();
    std::fs::create_dir_all(&dir).unwrap();
    // Una partición «misc» de mentira: la orden al principio y otros datos más adelante.
    let ruta = dir.join("misc.img");
    let mut datos = vec![0xAAu8; 4096];
    datos[..13].copy_from_slice(b"boot-recovery");
    datos[13..32].fill(0);
    std::fs::write(&ruta, &datos).unwrap();
    assert!(quitar_orden_en(&ruta).unwrap());
    let despues = std::fs::read(&ruta).unwrap();
    assert!(despues[..832].iter().all(|b| *b == 0), "la orden, el estado y las instrucciones quedan en cero");
    assert!(despues[832..].iter().all(|b| *b == 0xAA), "lo demás no se toca");
    assert_eq!(despues.len(), 4096);
    // Sin orden pendiente no se escribe nada.
    assert!(!quitar_orden_en(&ruta).unwrap());
    std::fs::write(&ruta, vec![0x55u8; 4096]).unwrap();
    assert!(!quitar_orden_en(&ruta).unwrap());
    assert!(std::fs::read(&ruta).unwrap().iter().all(|b| *b == 0x55));
}

#[test]
fn como_init_ofrece_reiniciar_y_apagar_en_vez_de_salir() {
    use crate::directo::PuenteLinux;
    use crate::plataforma::Puente;
    let mut p = PuenteLinux::nuevo();
    let ids = |p: &PuenteLinux| p.acciones().iter().map(|a| a.0).collect::<Vec<_>>();
    assert_eq!(ids(&p), vec!["girar", "dormir", "salir"]);
    p.inicio = true;
    assert_eq!(ids(&p), vec!["girar", "dormir", "reiniciar", "apagar"]);
    // Ninguna la ejecuta el puente: quedan pedidas a quien dibuja (que es quien puede reiniciar).
    assert!(!p.accion("reiniciar"));
    assert!(!crate::directo::inicio::somos_init());
    // Mientras el equipo conserva Android, reiniciar lleva a Android; cuando Óxido OS es el
    // sistema del equipo, reiniciar vuelve a Óxido OS y el letrero lo dice.
    let letrero = |p: &PuenteLinux| p.acciones().iter().find(|a| a.0 == "reiniciar").map(|a| a.1);
    assert_eq!(letrero(&p), Some("Reiniciar en Android"));
    p.instalado = true;
    assert_eq!(letrero(&p), Some("Reiniciar"));
    assert_eq!(ids(&p), vec!["girar", "dormir", "reiniciar", "apagar"]);
}

#[test]
fn reconoce_si_el_sistema_corre_desde_un_disco() {
    use crate::directo::inicio::raiz_en_disco_segun;
    // Arrancado desde un disco de inicio en memoria (la imagen de la partición de recuperación, el emulador).
    assert!(!raiz_en_disco_segun("rootfs / rootfs rw 0 0\ndevtmpfs /dev devtmpfs rw,nosuid 0 0\n/dev/block/mmcblk0p28 /datos ext4 rw,noatime 0 0\n"));
    // Como sistema del equipo: el kernel montó la partición de sistema como raíz (así lo muestra el kernel 4.4).
    assert!(raiz_en_disco_segun("rootfs / rootfs rw 0 0\n/dev/root / ext4 ro,relatime 0 0\ndevtmpfs /dev devtmpfs rw 0 0\n"));
    // Un kernel nuevo no muestra la línea «rootfs».
    assert!(raiz_en_disco_segun("/dev/vdb / ext4 ro,relatime 0 0\nproc /proc proc rw 0 0\n"));
    // Un disco montado en otra parte no cuenta, y sin datos no se supone nada.
    assert!(!raiz_en_disco_segun("tmpfs / tmpfs rw 0 0\n/dev/sda1 /datos ext4 rw 0 0\n"));
    assert!(!raiz_en_disco_segun(""));
}

#[test]
fn tres_arranques_sin_terminar_piden_rescate() {
    use crate::directo::inicio::{arranque_sano, revisar_arranque, Arranque, INTENTOS_DE_ARRANQUE};
    let datos = carpeta();
    std::fs::create_dir_all(&datos).unwrap();
    let cuenta = || std::fs::read_to_string(datos.join("arranques-sin-terminar")).unwrap().trim().to_string();
    // Cada arranque queda anotado como «sin terminar» apenas parte.
    assert_eq!(revisar_arranque(&datos), Arranque::Normal);
    assert_eq!(cuenta(), "1");
    // Cuando el sistema lleva un rato funcionando (o termina como debe), la cuenta vuelve a cero.
    arranque_sano(&datos);
    assert_eq!(cuenta(), "0");
    // Tres arranques seguidos que se caen antes de eso…
    for _ in 0..INTENTOS_DE_ARRANQUE {
        assert_eq!(revisar_arranque(&datos), Arranque::Normal);
    }
    // …y el cuarto ya no lo intenta: pide rescate. Después se empieza de cero.
    assert_eq!(revisar_arranque(&datos), Arranque::Rescate);
    assert_eq!(cuenta(), "0");
    assert_eq!(revisar_arranque(&datos), Arranque::Normal);
}

#[test]
fn la_prueba_de_arranque_vale_una_sola_vez() {
    use crate::directo::inicio::{arranque_sano, revisar_arranque, Arranque};
    let datos = carpeta();
    std::fs::create_dir_all(&datos).unwrap();
    let pedido = datos.join("prueba-de-arranque");
    std::fs::write(&pedido, "45\n").unwrap();
    assert_eq!(revisar_arranque(&datos), Arranque::Prueba(45.0));
    assert!(!pedido.exists(), "el pedido se borra antes de hacer nada más");
    assert_eq!(revisar_arranque(&datos), Arranque::Normal);
    arranque_sano(&datos);
    // Un pedido sin sentido se borra igual y no cambia nada.
    std::fs::write(&pedido, "mañana").unwrap();
    assert_eq!(revisar_arranque(&datos), Arranque::Normal);
    assert!(!pedido.exists());
    std::fs::write(&pedido, "100000").unwrap();
    assert_eq!(revisar_arranque(&datos), Arranque::Normal);
    assert!(!pedido.exists());
}

#[test]
fn opciones_por_la_linea_del_kernel() {
    use crate::directo::inicio::opciones_en;
    let linea = "console=ttyS0 quiet oxido.densidad=1 root=/dev/ram0 oxido.giro=90 oxido.sinvalor oxido.abrir=pdf";
    let o = opciones_en(linea);
    assert_eq!(o, vec![("densidad".to_string(), "1".to_string()), ("giro".to_string(), "90".to_string()), ("abrir".to_string(), "pdf".to_string())]);
    assert!(opciones_en("").is_empty());
}

/// En la tablet, cuando Android se va con la pantalla dormida, el panel táctil queda apagado
/// (el kernel de Samsung tiene un interruptor para eso) y hay que encenderlo para recibir toques.
#[test]
fn enciende_el_panel_tactil_si_el_kernel_lo_dejo_apagado() {
    let dir = carpeta();
    std::fs::create_dir_all(&dir).unwrap();
    let interruptor = dir.join("enabled");
    std::fs::write(&interruptor, "0\n").unwrap();
    let panel = Dispositivo::de_prueba_con_interruptor(&interruptor);
    assert_eq!(panel.encendido(), Some(false));
    assert!(panel.encender(true), "estaba apagado: hay que avisar que se encendió");
    assert_eq!(std::fs::read_to_string(&interruptor).unwrap().trim(), "1");
    assert_eq!(panel.encendido(), Some(true));
    assert!(!panel.encender(true), "ya encendido: no se toca");
    assert!(panel.encender(false), "al dormir la pantalla se apaga");
    assert_eq!(panel.encendido(), Some(false));

    // Un kernel sin ese interruptor (el del emulador): no hay nada que encender.
    let sin = Dispositivo::de_prueba(1199, 1919);
    assert_eq!(sin.encendido(), None);
    assert!(!sin.encender(true));
}

#[test]
fn el_video_crudo_se_parte_en_sus_imagenes_y_el_nv12_se_pasa_a_colores() {
    use crate::directo::video::{de_nv12, imagenes_de};
    // Tres imágenes: cada una empieza con su separador (tipo 9); la primera trae además los
    // datos del video (7 y 8) y una imagen entera (5), las otras una imagen predicha (1).
    let separador4 = [0u8, 0, 0, 1, 9, 0xf0];
    let separador3 = [0u8, 0, 1, 9, 0xf0];
    let mut video = Vec::new();
    video.extend_from_slice(&separador4);
    video.extend_from_slice(&[0, 0, 0, 1, 0x67, 1, 2, 3, 0, 0, 0, 1, 0x68, 4, 0, 0, 1, 0x65, 9, 9, 9]);
    let segunda = video.len();
    video.extend_from_slice(&separador3);
    video.extend_from_slice(&[0, 0, 1, 0x41, 7, 7]);
    let tercera = video.len();
    video.extend_from_slice(&separador4);
    video.extend_from_slice(&[0, 0, 1, 0x41, 8]);
    assert_eq!(imagenes_de(&video), vec![0, segunda, tercera]);
    // Sin separadores no hay cómo partirlo aquí; y un archivo cortado no hace leer más allá.
    assert!(imagenes_de(&[0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x65, 3]).is_empty());
    assert!(imagenes_de(&[0, 0, 1]).is_empty() && imagenes_de(&[]).is_empty());

    // NV12: una hoja con el brillo y otra con el color a mitad de tamaño (un par por cada 2×2).
    // Gris medio sin color, y los colores puros de la norma de televisión (BT.601).
    let unico = |y: u8, u: u8, v: u8| {
        let l = de_nv12(&[y; 8], &[u, v, u, v], 4, 4, 2);
        (l.px[0] & 0xff, (l.px[0] >> 8) & 0xff, (l.px[0] >> 16) & 0xff, l.px.iter().all(|p| *p == l.px[0]) && l.px[0] >> 24 == 0xff)
    };
    assert_eq!(unico(126, 128, 128), (128, 128, 128, true));
    assert_eq!(unico(16, 128, 128), (0, 0, 0, true));
    assert_eq!(unico(235, 128, 128), (255, 255, 255, true));
    let (r, g, b, _) = unico(81, 90, 240);
    assert!(r > 250 && g < 5 && b < 5, "rojo: {r} {g} {b}");
    let (r, g, b, _) = unico(41, 240, 110);
    assert!(r < 5 && g < 5 && b > 250, "azul: {r} {g} {b}");
    // Las filas de la memoria pueden ser más largas que la imagen: lo que sobra no se mira.
    let brillo = [16u8, 235, 99, 99, 235, 16, 99, 99];
    let l = de_nv12(&brillo, &[128, 128, 77, 77], 4, 2, 2);
    assert_eq!(l.px.iter().map(|p| p & 0xff).collect::<Vec<_>>(), vec![0, 255, 255, 0]);
}

#[test]
fn dos_toques_con_la_pantalla_dormida_llegan_como_una_tecla() {
    use crate::directo::tactil::{pedir_doble_toque, Aviso, KEY_GESTO_DORMIDA, KEY_HOMEPAGE};
    // El panel en bajo consumo avisa el gesto como una tecla: cualquiera de las dos que usan los
    // controladores de Samsung llega al sistema (que despierta la pantalla si estaba dormida).
    let mut d = Dispositivo::de_prueba(1199, 1919);
    for tecla in [KEY_HOMEPAGE, KEY_GESTO_DORMIDA] {
        let mut avisos = Vec::new();
        d.procesar(1, tecla, 1, &mut avisos);
        d.procesar(0, 0, 0, &mut avisos);
        d.procesar(1, tecla, 0, &mut avisos);
        d.procesar(0, 0, 0, &mut avisos);
        assert_eq!(avisos, vec![Aviso::Tecla { codigo: tecla, pulsada: true }, Aviso::Tecla { codigo: tecla, pulsada: false }]);
    }
    // El pedido al panel es escribir la orden en su archivo; lo que contesta queda al lado.
    let dir = std::env::temp_dir().join(format!("oxido-doble-toque-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cmd_result"), "aot_enable,1:OK\n").unwrap();
    let archivo = dir.join("cmd");
    assert_eq!(pedir_doble_toque(&archivo.to_string_lossy(), "aot_enable,1").unwrap(), "aot_enable,1:OK");
    assert_eq!(std::fs::read_to_string(&archivo).unwrap(), "aot_enable,1");
    // Un controlador que no deja leer la respuesta no es una falla; uno sin archivo, sí.
    std::fs::remove_file(dir.join("cmd_result")).unwrap();
    assert_eq!(pedir_doble_toque(&archivo.to_string_lossy(), "aot_enable,0").unwrap(), "");
    assert!(pedir_doble_toque(&dir.join("no/existe").to_string_lossy(), "x").is_err());
    let _ = std::fs::remove_dir_all(&dir);
    // El perfil de la tablet dice cómo pedírselo a su panel.
    let p = crate::perfil::por_id("sm-t510").unwrap();
    let dt = p.sin_android.doble_toque.as_ref().expect("la SM-T510 lo permite");
    assert_eq!((dt.archivo.as_str(), dt.activar.as_str(), dt.desactivar.as_str()), ("/sys/class/sec/tsp/cmd", "aot_enable,1", "aot_enable,0"));
    assert!(crate::perfil::por_id("generico").unwrap().sin_android.doble_toque.is_none());
}

#[test]
fn los_botones_de_volumen_suben_y_bajan_y_lo_avisan() {
    let mut os = sistema();
    os.music.set_volume(0.8);
    os.boton_de_volumen(true, 1.0);
    assert!((os.music.volume - 0.9).abs() < 1e-4);
    let aviso = os.toast.clone().expect("debe avisar en pantalla").0;
    assert!(aviso.starts_with("Volumen 90 %"), "{aviso}");
    assert!(aviso.contains("el sonido aún no está disponible"), "sin sonido, se dice: {aviso}");
    os.boton_de_volumen(true, 1.1);
    os.boton_de_volumen(true, 1.2);
    assert_eq!(os.music.volume, 1.0, "no pasa del máximo");
    for _ in 0..12 {
        os.boton_de_volumen(false, 2.0);
    }
    assert_eq!(os.music.volume, 0.0, "no baja de cero");
    assert!(os.toast.clone().unwrap().0.starts_with("Volumen 0 %"));

    // Con sonido de verdad no hace falta la aclaración.
    os.music.audio_off = false;
    os.boton_de_volumen(true, 3.0);
    assert_eq!(os.toast.clone().unwrap().0, "Volumen 10 %");
}

/// Como init, el registro se copia al disco de datos: el del kernel se pierde al reiniciar.
#[test]
fn el_registro_queda_copiado_en_el_disco() {
    let dir = carpeta();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("registro.txt"), "arranque de antes\n").unwrap();
    crate::plataforma::copiar_registro_en(&dir).unwrap();
    crate::plataforma::registrar("marca-de-prueba-del-registro");
    crate::plataforma::cerrar_copia_del_registro();
    crate::plataforma::registrar("esto ya no va al archivo");
    let texto = std::fs::read_to_string(dir.join("registro.txt")).unwrap();
    assert!(texto.lines().any(|l| l.ends_with("marca-de-prueba-del-registro")), "{texto}");
    assert!(!texto.contains("esto ya no va al archivo"));
    assert_eq!(std::fs::read_to_string(dir.join("registro-anterior.txt")).unwrap(), "arranque de antes\n");
}

// ---------- El puerto de diagnóstico, visto desde el sistema ----------

#[test]
fn el_puerto_de_diagnostico_ve_y_maneja_el_sistema() {
    use crate::directo::puerto::adb::Respuesta;
    use crate::directo::{orden_del_sistema, DedoRemoto};
    let mut os = sistema();
    os.phase = Phase::Lock;
    let mut motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
    let mut traductor = Traductor::nuevo((PANEL.0 as f32, PANEL.1 as f32), Giro::Normal, DENSIDAD);
    let mut dedo = DedoRemoto::default();
    let mut reloj = 0.0;
    // Una orden, y después los fotogramas que hagan falta para que el dedo remoto termine su
    // gesto (apoyar y levantar van en fotogramas distintos, como un dedo de verdad).
    let mut pedir = |orden: &str, os: &mut OsApp| -> Respuesta {
        let mut eventos = Vec::new();
        // La orden llega como por el puerto: en español o en inglés.
        let (orden, idioma) = crate::directo::puerto::ordenes::interpretar(orden);
        let r = orden_del_sistema(&orden, idioma, os, &motor, &mut dedo, &mut eventos, false, Giro::Normal, reloj);
        for vuelta in 0..200 {
            dedo.vencidos(&mut traductor, &mut eventos);
            reloj += 1.0 / 60.0;
            motor.fotograma(os, reloj, std::mem::take(&mut eventos));
            if dedo.en_curso() == 0 && vuelta >= 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        r
    };
    let texto = |r: &Respuesta| String::from_utf8_lossy(&r.salida).into_owned();

    // Mirar.
    let r = pedir("estado", &mut os);
    assert_eq!(r.codigo, 0);
    assert!(texto(&r).contains("fase: bloqueado") && texto(&r).contains("pantalla: 1200×1920 píxeles"), "{}", texto(&r));
    let r = pedir("captura", &mut os);
    assert!(r.salida.starts_with(b"\x89PNG"), "la captura es un PNG");
    let imagen = image::load_from_memory(&r.salida).unwrap();
    assert_eq!((imagen.width() as usize, imagen.height() as usize), PANEL, "del tamaño de la pantalla");

    // Manejar: un toque desbloquea, igual que con el dedo.
    assert_eq!(pedir("tocar 600 1700", &mut os).codigo, 0);
    assert!(os.phase == Phase::Desktop, "el toque remoto desbloqueó");
    assert_eq!(pedir("abrir notas", &mut os).codigo, 0);
    assert_eq!(os.current, Some(AppId::Notes));
    assert!(texto(&pedir("estado", &mut os)).contains("app en pantalla: Notas"));
    pedir("inicio", &mut os);
    assert_eq!(os.current, None);
    assert!(os.open.contains(&AppId::Notes), "ir al escritorio no cierra la app");
    pedir("abrir calc", &mut os);
    pedir("atras", &mut os);
    assert_eq!(os.current, None);
    pedir("bloquear", &mut os);
    assert!(os.phase == Phase::Lock);
    // Deslizar hacia arriba también desbloquea.
    assert_eq!(pedir("deslizar 600 1500 600 400 200", &mut os).codigo, 0);
    assert!(os.phase == Phase::Desktop);
    // «girar» y «dormir» quedan pedidos a quien maneja la pantalla.
    pedir("girar", &mut os);
    assert_eq!(std::mem::take(&mut os.pedidos), vec!["girar".to_string()]);

    // Lo mismo pedido en inglés, y contesta en inglés.
    let r = pedir("status", &mut os);
    assert!(texto(&r).contains("phase: in use") && texto(&r).contains("screen: 1200×1920 pixels"), "{}", texto(&r));
    assert_eq!(texto(&pedir("open notes", &mut os)), "opened: Notas\n");
    assert_eq!(os.current, Some(AppId::Notes));
    assert_eq!(texto(&pedir("home", &mut os)), "desktop\n");
    pedir("lock", &mut os);
    assert!(os.phase == Phase::Lock);
    assert_eq!(texto(&pedir("tap 600 1700", &mut os)), "tapped\n");
    assert!(os.phase == Phase::Desktop);
    assert!(String::from_utf8_lossy(&pedir("open nothing", &mut os).errores).contains("there is no app"));

    // El Bluetooth: sin chip se dice; con chip, se pide lo mismo que en Ajustes.
    assert_eq!(pedir("bluetooth", &mut os).codigo, 1);
    os.bluetooth.disponible = true;
    os.settings.bluetooth = false;
    assert_eq!(texto(&pedir("bluetooth", &mut os)), "apagado\n");
    assert_eq!(pedir("bluetooth buscar", &mut os).codigo, 1, "apagado no busca");
    assert_eq!(texto(&pedir("bluetooth on", &mut os)), "done\n");
    assert!(os.settings.bluetooth);
    os.bluetooth.pedidos.clear();
    use crate::bluetooth::{Aparato, Encendido, Enlace, Pedido};
    let direccion = "AB:CD:EF:12:34:56".parse().unwrap();
    os.bluetooth.vista.encendido = Encendido::Listo;
    os.bluetooth.vista.aparatos = vec![Aparato { direccion, nombre: "Orejas".into(), clase: 0x240404, guardado: true, enlace: Enlace::Sonido, aviso: None }];
    assert_eq!(texto(&pedir("bluetooth", &mut os)), "encendido\n  AB:CD:EF:12:34:56  Audífonos «Orejas» · emparejado · conectado, con sonido\n");
    pedir("bluetooth disconnect ab:cd:ef:12:34:56", &mut os);
    pedir("bluetooth buscar", &mut os);
    assert_eq!(std::mem::take(&mut os.bluetooth.pedidos), [Pedido::Desconectar(direccion), Pedido::Buscar]);
    for mala in ["bluetooth conectar", "bluetooth conectar 11:22:33:44:55:66", "bluetooth bailar"] {
        assert_eq!(pedir(mala, &mut os).codigo, 1, "{mala}");
    }
    assert!(os.bluetooth.pedidos.is_empty());

    // El Wi-Fi: lo mismo. Sin interfaz se dice; con ella, se pide lo que se pide en Ajustes.
    {
        use crate::wifi::{Conexion, Encendido, Enlace, Etapa, Pedido, RedVista, Seguridad};
        assert_eq!(pedir("wifi", &mut os).codigo, 1);
        os.wifi.disponible = true;
        assert_eq!(texto(&pedir("wifi", &mut os)), "apagado\n");
        assert_eq!(pedir("wifi buscar", &mut os).codigo, 1, "apagado no busca");
        assert_eq!(texto(&pedir("wifi on", &mut os)), "done\n");
        assert!(os.settings.wifi_directo, "queda encendido como lo dejaría la persona");
        os.wifi.pedidos.clear();
        let red = |nombre: &str, seguridad, guardada, enlace| RedVista { nombre: nombre.into(), barras: 3, seguridad, guardada, enlace, aviso: None };
        os.wifi.vista.encendido = Encendido::Listo;
        os.wifi.vista.redes = vec![
            red("casa", Seguridad::Wpa2, true, Enlace::Conectada),
            red("del lado", Seguridad::Wpa2, false, Enlace::Suelta),
            red("cafe", Seguridad::Abierta, false, Enlace::Conectando(Etapa::Direccion)),
            red("oficina", Seguridad::Empresa, false, Enlace::Suelta),
        ];
        os.wifi.vista.conexion = Some(Conexion {
            nombre: "casa".into(),
            ip: "192.168.1.23".parse().unwrap(),
            mascara: "255.255.255.0".parse().unwrap(),
            puerta: Some("192.168.1.1".parse().unwrap()),
            dns: vec!["192.168.1.1".parse().unwrap(), "9.9.9.9".parse().unwrap()],
            senal: Some(-58),
            velocidad: Some(433.3),
            frecuencia: 5540,
        });
        let t = texto(&pedir("wifi", &mut os));
        assert!(t.starts_with("encendido\nconectado a «casa» · dirección 192.168.1.23 (máscara 255.255.255.0) · salida por 192.168.1.1 · nombres por 192.168.1.1, 9.9.9.9\nhora por la red: Preguntando la hora…\n5 GHz · -58 dBm · 433 Mb/s\n"), "{t}");
        assert!(t.contains("«casa» · WPA2 · guardada · conectada\n") && t.contains("«cafe» · abierta · pidiendo dirección…\n") && t.contains("«oficina» · de empresa\n"), "{t}");
        assert!(texto(&pedir("wifi status", &mut os)).contains("«cafe» · open · connecting"));
        // Cada orden pide lo suyo. La clave va después de « = » y puede traer espacios.
        pedir("wifi conectar casa", &mut os);
        pedir("wifi connect del lado = una clave larga", &mut os);
        pedir("wifi conectar cafe", &mut os);
        pedir("wifi desconectar", &mut os);
        pedir("wifi forget casa", &mut os);
        pedir("wifi buscar", &mut os);
        assert_eq!(
            std::mem::take(&mut os.wifi.pedidos),
            [
                Pedido::Conectar { nombre: "casa".into(), clave: None },
                Pedido::Conectar { nombre: "del lado".into(), clave: Some("una clave larga".into()) },
                Pedido::Conectar { nombre: "cafe".into(), clave: None },
                Pedido::Desconectar,
                Pedido::Olvidar("casa".into()),
                Pedido::Buscar,
            ]
        );
        // Lo que no se puede: una red que no está, una nueva sin clave, una clave que no puede
        // ser, una seguridad que Óxido OS no habla, una orden que no existe.
        for mala in ["wifi conectar", "wifi conectar otra", "wifi conectar del lado", "wifi conectar del lado = corta", "wifi conectar oficina", "wifi olvidar otra", "wifi bailar"] {
            assert_eq!(pedir(mala, &mut os).codigo, 1, "{mala}");
        }
        assert!(os.wifi.pedidos.is_empty());
        // En modo avión se dice por qué está apagado.
        os.settings.airplane = true;
        assert!(texto(&pedir("wifi", &mut os)).starts_with("apagado (modo avión)\n"));
        os.settings.airplane = false;
    }

    // Lo mal pedido se rechaza sin hacer nada.
    for orden in ["tocar 600", "deslizar 1 2 3", "abrir nada", "tecla f1", "volar"] {
        assert_eq!(pedir(orden, &mut os).codigo, 1, "{orden}");
    }
    assert!(os.phase == Phase::Desktop);
}

#[test]
fn con_la_pantalla_dormida_el_puerto_mira_pero_no_toca() {
    use crate::directo::{orden_del_sistema, DedoRemoto};
    let mut os = sistema();
    let motor = Motor::nuevo(PANEL.0, PANEL.1, DENSIDAD);
    let mut dedo = DedoRemoto::default();
    let mut eventos = Vec::new();
    let mut pedir = |orden: &str, os: &mut OsApp| orden_del_sistema(orden, Default::default(), os, &motor, &mut dedo, &mut eventos, true, Giro::Normal, 0.0);
    assert!(String::from_utf8_lossy(&pedir("estado", &mut os).salida).contains("dormida"));
    assert_eq!(pedir("captura", &mut os).codigo, 0);
    for orden in ["tocar 100 100", "abrir notas", "texto hola"] {
        let r = pedir(orden, &mut os);
        assert_eq!(r.codigo, 1, "{orden}");
        assert!(String::from_utf8_lossy(&r.errores).contains("despertar"));
    }
    assert_eq!(os.current, None);
}

#[test]
fn el_permiso_del_puerto_se_recuerda_y_viene_cerrado() {
    use crate::plataforma::PermisoUsb;
    let datos = carpeta();
    let mut os = OsApp::create_in(None, datos.clone());
    assert_eq!(os.puerto.permiso, PermisoUsb::Cerrado, "de fábrica, la puerta está cerrada");
    os.puerto.permiso = PermisoUsb::Preguntar;
    os.guardar_ahora();
    assert_eq!(OsApp::create_in(None, datos).puerto.permiso, PermisoUsb::Preguntar);
    assert_eq!(PermisoUsb::desde("siempre\n"), Some(PermisoUsb::Siempre));
    assert_eq!(PermisoUsb::desde("abierto"), None);
    // Los números con que el equipo se presenta por USB salen de su perfil.
    assert_eq!(crate::perfil::por_id("sm-t510").unwrap().sin_android.numeros_usb(), (0x04e8, 0x685d));
    assert_eq!(crate::perfil::por_id("generico").unwrap().sin_android.numeros_usb(), (0x18d1, 0x4ee7));
}

#[test]
fn el_enchufe_de_los_audifonos() {
    use crate::directo::tactil::{audifonos_puestos, KEY_MEDIA};
    // Un panel táctil no tiene enchufe: de él no sale ni «puestos» ni «fuera».
    let panel = Dispositivo::de_prueba(1199, 1919);
    assert_eq!(audifonos_puestos(std::slice::from_ref(&panel)), None);
    let mut lista = vec![panel, Dispositivo::de_prueba_con_enchufe()];
    let mut avisos = Vec::new();
    let mut llega = |lista: &mut Vec<Dispositivo>, paquete: &[(u16, u16, i32)]| {
        for (tipo, codigo, valor) in paquete {
            lista[1].procesar(*tipo, *codigo, *valor, &mut avisos);
        }
        audifonos_puestos(lista)
    };
    assert_eq!(llega(&mut lista, &[]), Some(false));
    // Sin micrófono (tres contactos): el controlador de la SM-T510 avisa el interruptor 2…
    assert_eq!(llega(&mut lista, &[(5, 2, 1), (0, 0, 0)]), Some(true));
    // …y al sacarlos apaga los dos, aunque el 4 nunca se haya encendido.
    assert_eq!(llega(&mut lista, &[(5, 2, 0), (5, 4, 0), (0, 0, 0)]), Some(false));
    // Con micrófono (cuatro contactos) avisa solo el 4.
    assert_eq!(llega(&mut lista, &[(5, 4, 1), (0, 0, 0)]), Some(true));
    // El botón del cable llega como una tecla más.
    llega(&mut lista, &[(1, KEY_MEDIA, 1), (0, 0, 0), (1, KEY_MEDIA, 0), (0, 0, 0)]);
    assert_eq!(llega(&mut lista, &[(5, 4, 0), (0, 0, 0)]), Some(false));
    assert_eq!(avisos, vec![Aviso::Tecla { codigo: KEY_MEDIA, pulsada: true }, Aviso::Tecla { codigo: KEY_MEDIA, pulsada: false }]);
}

#[test]
fn al_poner_y_sacar_los_audifonos_se_avisa() {
    let mut os = sistema();
    os.music.ensure_scanned();
    os.salida_de_sonido(crate::plataforma::Destino::Audifonos, 1.0);
    assert_eq!(os.toast.clone().unwrap().0, "Audífonos puestos · volumen 40 %");
    os.boton_de_volumen(true, 1.5);
    assert!(os.toast.clone().unwrap().0.starts_with("Volumen de los audífonos 50 %"));
    os.salida_de_sonido(crate::plataforma::Destino::Parlante, 2.0);
    assert_eq!(os.toast.clone().unwrap().0, "Audífonos fuera");
    os.salida_de_sonido(crate::plataforma::Destino::Audifonos, 3.0);
    os.music.play_index(0, 3.0);
    os.salida_de_sonido(crate::plataforma::Destino::Parlante, 4.0);
    assert_eq!(os.toast.clone().unwrap().0, "Audífonos fuera: la música quedó en pausa");
    // Lo mismo otra vez no cambia ni avisa nada.
    os.toast = None;
    os.salida_de_sonido(crate::plataforma::Destino::Parlante, 5.0);
    assert!(os.toast.is_none());
}

#[test]
fn bloqueada_con_pin_las_ordenes_no_entran_ni_muestran_lo_que_habia() {
    use crate::directo::puerto::ordenes::Idioma;
    use crate::directo::{orden_del_sistema, DedoRemoto};
    let mut os = sistema();
    os.bloqueo.poner("2468").unwrap();
    let mut motor = Motor::nuevo(1200, 800, 1.0);
    let mut dedo = DedoRemoto::default();
    let mut pide = |os: &mut OsApp, motor: &Motor, orden: &str, dormida: bool| orden_del_sistema(orden, Idioma::Es, os, motor, &mut dedo, &mut Vec::new(), dormida, Giro::Normal, 1.0);
    // Desbloqueada, todo sigue igual.
    assert_eq!(pide(&mut os, &motor, "abrir notas", false).codigo, 0);
    motor.fotograma(&mut os, 0.1, Vec::new());
    assert_eq!(pide(&mut os, &motor, "captura", false).codigo, 0);
    // Recién bloqueada, la imagen que hay es todavía la de la app: no se entrega.
    assert_eq!(pide(&mut os, &motor, "bloquear", false).codigo, 0);
    for dormida in [false, true] {
        assert_ne!(pide(&mut os, &motor, "captura", dormida).codigo, 0, "dormida: {dormida}");
    }
    // Con la pantalla de bloqueo ya dibujada, sí.
    motor.fotograma(&mut os, 0.2, Vec::new());
    assert_eq!(pide(&mut os, &motor, "captura", false).codigo, 0);
    // Con el teclado del PIN en pantalla, tampoco: se vería qué tecla se toca.
    motor.fotograma(&mut os, 0.3, vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    assert!(os.escribiendo_pin());
    assert_ne!(pide(&mut os, &motor, "captura", false).codigo, 0);
    for orden in ["desbloquear", "inicio", "abrir ajustes", "atras", "compartir siempre"] {
        assert_ne!(pide(&mut os, &motor, orden, false).codigo, 0, "{orden}");
        assert!(os.phase == Phase::Lock, "{orden}");
    }
    // Y el estado no cuenta qué había abierto.
    let estado = String::from_utf8_lossy(&pide(&mut os, &motor, "estado", false).salida).to_string();
    assert!(estado.contains("bloqueado (con PIN)") && !estado.contains("Notas"), "{estado}");
}

#[test]
fn la_pantalla_se_apaga_sola_tras_un_rato_sin_uso() {
    use crate::directo::{reposo, Reposo};
    // Con cinco minutos: avisa bajando la luz y después se apaga.
    assert_eq!(reposo(0.0, 5, false), Reposo::Despierta);
    assert_eq!(reposo(291.0, 5, false), Reposo::Despierta);
    assert_eq!(reposo(293.0, 5, false), Reposo::PorApagarse);
    assert_eq!(reposo(300.0, 5, false), Reposo::Apagada);
    // En la pantalla de bloqueo, un minuto, elija lo que elija.
    for minutos in crate::APAGAR_TRAS.into_iter().filter(|m| *m > 0) {
        assert_eq!(reposo(51.0, minutos, true), Reposo::Despierta);
        assert_eq!(reposo(60.0, minutos, true), Reposo::Apagada);
    }
    // «Nunca» es nunca.
    assert_eq!(reposo(1e6, 0, false), Reposo::Despierta);
    assert_eq!(reposo(1e6, 0, true), Reposo::Despierta);
}
