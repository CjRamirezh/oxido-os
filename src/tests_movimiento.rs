//! El sensor de movimiento: de las lecturas al borde que queda arriba. Todo con números
//! inventados; lo comprobado con el sensor de verdad está anotado en el README.

use crate::movimiento::{Armador, Ejes, Lado, Orientador};

const G: f32 = 1000.0;

/// Un orientador con los ejes del sensor iguales a los del panel y 1000 por cada g.
fn orientador() -> Orientador {
    Orientador::nuevo(Ejes::default(), G)
}

/// Lecturas iguales cada 0,1 s durante `segundos`, a partir del segundo `desde`.
fn quieta(o: &mut Orientador, lectura: [i32; 3], desde: f64, segundos: f64) -> Option<Lado> {
    let pasos = (segundos / 0.1).round() as usize;
    let mut lado = o.lado();
    for i in 0..pasos {
        lado = o.muestra(lectura, desde + i as f64 * 0.1);
    }
    lado
}

/// La lectura con el cielo a `grados` del borde de arriba y la pantalla levantada `inclinacion`
/// grados de la horizontal.
fn hacia(grados: f32, inclinacion: f32) -> [i32; 3] {
    let (a, i) = (grados.to_radians(), inclinacion.to_radians());
    [(G * i.sin() * a.sin()) as i32, (G * i.sin() * a.cos()) as i32, (G * i.cos()) as i32]
}

#[test]
fn parada_derecha_decide_que_arriba_es_arriba() {
    let mut o = orientador();
    assert_eq!(o.muestra(hacia(0.0, 70.0), 0.0), None, "con una sola lectura no se decide");
    assert_eq!(quieta(&mut o, hacia(0.0, 70.0), 0.1, 1.0), Some(Lado::Arriba));
    let l = o.lectura().unwrap();
    assert!((l.fuerza - 1.0).abs() < 0.01 && l.angulo.abs() < 1.0 && (l.inclinacion - 70.0).abs() < 1.0, "{l:?}");
}

#[test]
fn cada_borde_tiene_su_lado() {
    for (grados, lado) in [(0.0, Lado::Arriba), (90.0, Lado::Derecha), (180.0, Lado::Abajo), (-90.0, Lado::Izquierda)] {
        let mut o = orientador();
        assert_eq!(quieta(&mut o, hacia(grados, 80.0), 0.0, 1.0), Some(lado), "{grados}°");
    }
}

#[test]
fn al_girarla_cambia_despues_de_un_momento_y_no_antes() {
    let mut o = orientador();
    assert_eq!(quieta(&mut o, hacia(0.0, 70.0), 0.0, 1.0), Some(Lado::Arriba));
    // Recién girada todavía manda lo anterior: hay que esperar a que se asiente.
    assert_eq!(o.muestra(hacia(90.0, 70.0), 1.0), Some(Lado::Arriba));
    assert_eq!(o.muestra(hacia(90.0, 70.0), 1.1), Some(Lado::Arriba));
    assert_eq!(quieta(&mut o, hacia(90.0, 70.0), 1.2, 1.5), Some(Lado::Derecha));
}

#[test]
fn acostada_en_la_mesa_se_queda_como_estaba() {
    let mut o = orientador();
    assert_eq!(quieta(&mut o, [0, 0, 1000], 0.0, 2.0), None, "acostada desde el principio: sin decidir");
    assert_eq!(quieta(&mut o, hacia(90.0, 60.0), 2.0, 1.5), Some(Lado::Derecha));
    // Se deja en la mesa, un poco ladeada hacia otro borde: no cambia.
    assert_eq!(quieta(&mut o, hacia(180.0, 10.0), 3.5, 3.0), Some(Lado::Derecha));
    // Boca abajo sobre la mesa, tampoco.
    assert_eq!(quieta(&mut o, [0, 0, -1000], 6.5, 3.0), Some(Lado::Derecha));
}

#[test]
fn en_diagonal_no_va_y_viene() {
    let mut o = orientador();
    assert_eq!(quieta(&mut o, hacia(0.0, 70.0), 0.0, 1.0), Some(Lado::Arriba));
    // A 45° está justo entre dos lados; un poco más allá todavía no alcanza.
    assert_eq!(quieta(&mut o, hacia(45.0, 70.0), 1.0, 2.0), Some(Lado::Arriba));
    assert_eq!(quieta(&mut o, hacia(55.0, 70.0), 3.0, 2.0), Some(Lado::Arriba));
    // Pasados los 60° ya es el otro lado…
    assert_eq!(quieta(&mut o, hacia(65.0, 70.0), 5.0, 2.0), Some(Lado::Derecha));
    // …y para volver hay que pasar igual de lejos hacia el primero.
    assert_eq!(quieta(&mut o, hacia(45.0, 70.0), 7.0, 2.0), Some(Lado::Derecha));
    assert_eq!(quieta(&mut o, hacia(35.0, 70.0), 9.0, 2.0), Some(Lado::Derecha));
    assert_eq!(quieta(&mut o, hacia(25.0, 70.0), 11.0, 2.0), Some(Lado::Arriba));
}

#[test]
fn sacudirla_no_la_gira() {
    let mut o = orientador();
    assert_eq!(quieta(&mut o, hacia(0.0, 70.0), 0.0, 1.0), Some(Lado::Arriba));
    // Golpes fuertes hacia un lado, alternados con caídas: nunca hay un rato tranquilo.
    for i in 0..40 {
        let lectura = if i % 2 == 0 { [2600, 0, 300] } else { [150, 0, 100] };
        assert_eq!(o.muestra(lectura, 1.0 + i as f64 * 0.1), Some(Lado::Arriba), "lectura {i}");
    }
}

#[test]
fn despues_de_apagar_el_sensor_se_decide_de_nuevo() {
    let mut o = orientador();
    assert_eq!(quieta(&mut o, hacia(0.0, 70.0), 0.0, 1.0), Some(Lado::Arriba));
    o.reiniciar();
    assert_eq!(o.lado(), None);
    assert!(o.lectura().is_none());
    assert_eq!(quieta(&mut o, hacia(-90.0, 70.0), 50.0, 1.0), Some(Lado::Izquierda));
}

#[test]
fn una_pausa_larga_no_arrastra_lo_viejo() {
    let mut o = orientador();
    assert_eq!(quieta(&mut o, hacia(0.0, 70.0), 0.0, 1.0), Some(Lado::Arriba));
    // Diez segundos sin lecturas: la que llega vale entera, sin mezclarse con la de antes.
    o.muestra(hacia(90.0, 70.0), 11.0);
    assert!((o.lectura().unwrap().angulo - 90.0).abs() < 1.0);
}

#[test]
fn los_ejes_del_sensor_se_llevan_a_los_del_panel() {
    assert_eq!(Ejes::desde(&["x", "y", "z"]).unwrap(), Ejes::default());
    let e = Ejes::desde(&["-y", "x", "+z"]).unwrap();
    assert_eq!(e.al_panel([1.0, 2.0, 3.0]), [-2.0, 1.0, 3.0]);
    // Con esos ejes, lo que el sensor marca en su «x» es el borde de arriba del panel.
    let mut o = Orientador::nuevo(e, G);
    assert_eq!(quieta(&mut o, [900, 0, 300], 0.0, 1.0), Some(Lado::Arriba));
    let mut o = Orientador::nuevo(e, G);
    assert_eq!(quieta(&mut o, [0, 900, 300], 0.0, 1.0), Some(Lado::Izquierda));

    assert!(Ejes::desde(&["x", "y"]).unwrap_err().contains("tres"));
    assert!(Ejes::desde(&["x", "x", "z"]).unwrap_err().contains("dos veces"));
    assert!(Ejes::desde(&["x", "y", "w"]).unwrap_err().contains("desconocido"));
}

#[test]
fn las_lecturas_se_arman_de_los_avisos_del_kernel() {
    let mut a = Armador::default();
    // Como los kernel de Samsung: movimientos relativos (tipo 2), con la hora en otros códigos.
    assert_eq!(a.aviso(2, 0, -30), None);
    assert_eq!(a.aviso(2, 1, 6400), None);
    assert_eq!(a.aviso(2, 2, 5000), None);
    assert_eq!(a.aviso(2, 7, 123), None);
    assert_eq!(a.aviso(2, 9, 456), None);
    assert_eq!(a.aviso(0, 0, 0), Some([-30, 6400, 5000]));
    // Un eje que vale cero no viene: se queda con el valor anterior (un error ínfimo).
    assert_eq!(a.aviso(2, 1, 6390), None);
    assert_eq!(a.aviso(0, 0, 0), Some([-30, 6390, 5000]));
    // Solo la hora, sin ejes: no es una lectura.
    assert_eq!(a.aviso(2, 7, 124), None);
    assert_eq!(a.aviso(0, 0, 0), None);
    // Como los demás kernel: posiciones (tipo 3).
    assert_eq!(a.aviso(3, 2, 4990), None);
    assert_eq!(a.aviso(0, 0, 0), Some([-30, 6390, 4990]));
}

#[test]
fn el_perfil_de_la_tablet_anota_su_sensor() {
    let p = crate::perfil::por_id("sm-t510").unwrap();
    let m = p.movimiento.as_ref().expect("la SM-T510 tiene sensor de movimiento");
    assert_eq!(m.entrada, "accelerometer_sensor");
    assert!(m.por_g > 0.0);
    assert!(Ejes::desde(&m.ejes).is_ok());
    assert!(crate::perfil::por_id("generico").unwrap().movimiento.is_none());

    // Un perfil con los ejes mal escritos no se acepta.
    let texto = include_str!("../equipos/sm-t510.json");
    let lineas: Vec<&str> = texto.lines().collect();
    let i = lineas.iter().position(|l| l.contains("\"ejes\"")).unwrap();
    let malo = [&lineas[..i], &["    \"ejes\": [\"x\", \"x\", \"z\"]"], &lineas[i + 1..]].concat().join("\n");
    assert!(crate::perfil::Perfil::desde_json(&malo).unwrap_err().contains("movimiento.ejes"));
}
