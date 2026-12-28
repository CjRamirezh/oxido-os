//! Pruebas del sonido sin Android: leer y decodificar una canción, el volumen, la entrega de
//! firmware a los chips y lo que el perfil del equipo dice del camino al parlante. (Que el
//! parlante suene de verdad se comprueba en el equipo: `sonido tono` y `sonido oir`.)

use crate::directo::firmware;
use crate::sonido::{abrir_fuente, con_volumen};
use std::path::{Path, PathBuf};

fn carpeta(nombre: &str) -> PathBuf {
    let c = std::env::temp_dir().join(format!("oxido-sonido-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(&c).unwrap();
    c
}

/// Un archivo WAV con una nota, de tantos canales y a tal frecuencia de muestreo.
fn wav(ruta: &Path, nota: f64, segundos: f64, canales: u16, frecuencia: u32) {
    let cuadros = (frecuencia as f64 * segundos) as u32;
    let datos = cuadros * canales as u32 * 2;
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + datos).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&canales.to_le_bytes());
    w.extend_from_slice(&frecuencia.to_le_bytes());
    w.extend_from_slice(&(frecuencia * canales as u32 * 2).to_le_bytes());
    w.extend_from_slice(&(canales * 2).to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&datos.to_le_bytes());
    for i in 0..cuadros {
        let m = ((i as f64 / frecuencia as f64 * nota * std::f64::consts::TAU).sin() * 20000.0) as i16;
        for _ in 0..canales {
            w.extend_from_slice(&m.to_le_bytes());
        }
    }
    std::fs::write(ruta, w).unwrap();
}

/// Cuántas veces por segundo cruza el cero hacia arriba: la nota, contada a mano.
fn nota_de(muestras: &[i16], frecuencia: u32) -> f64 {
    let izquierda: Vec<i16> = muestras.chunks_exact(2).map(|c| c[0]).collect();
    let cruces = izquierda.windows(2).filter(|p| p[0] < 0 && p[1] >= 0).count();
    cruces as f64 * frecuencia as f64 / izquierda.len() as f64
}

#[test]
fn una_cancion_se_decodifica_a_dos_canales_y_dura_lo_que_dura() {
    let c = carpeta("decodificar");
    // Una nota de 440 Hz, un segundo, en un solo canal y a 22 050 Hz.
    wav(&c.join("una nota.wav"), 440.0, 1.0, 1, 22050);
    let mut fuente = abrir_fuente(&c.join("una nota.wav")).unwrap();
    assert_eq!(fuente.frecuencia, 22050, "se toca a la frecuencia del archivo: la convierte el equipo");
    let (mut todo, mut tramo) = (Vec::new(), Vec::new());
    while fuente.siguiente(&mut tramo).unwrap() {
        assert_eq!(tramo.len() % 2, 0, "siempre salen pares: izquierda y derecha");
        todo.extend_from_slice(&tramo);
    }
    assert_eq!(todo.len(), 22050 * 2, "un segundo, en dos canales");
    assert!(todo.chunks_exact(2).all(|p| p[0] == p[1]), "de un canal salen dos iguales");
    assert!((nota_de(&todo, 22050) - 440.0).abs() < 2.0, "la nota es la misma: {}", nota_de(&todo, 22050));
    // Con dos canales, pasan como vienen.
    wav(&c.join("dos.wav"), 880.0, 0.5, 2, 48000);
    let mut fuente = abrir_fuente(&c.join("dos.wav")).unwrap();
    let mut cuenta = 0;
    while fuente.siguiente(&mut tramo).unwrap() {
        cuenta += tramo.len();
    }
    assert_eq!((fuente.frecuencia, cuenta), (48000, 24000 * 2));
    // Lo que no es música se dice, sin romper nada.
    std::fs::write(c.join("no es.mp3"), b"esto no es una cancion").unwrap();
    assert!(abrir_fuente(&c.join("no es.mp3")).is_err());
    assert!(abrir_fuente(&c.join("no existe.wav")).is_err());
    let _ = std::fs::remove_dir_all(&c);
}

#[test]
fn se_puede_saltar_a_un_momento_de_la_cancion() {
    let c = carpeta("saltar");
    wav(&c.join("larga.wav"), 440.0, 4.0, 2, 44100);
    let mut fuente = abrir_fuente(&c.join("larga.wav")).unwrap();
    let quedo = fuente.saltar(3.0).expect("un WAV se puede recorrer");
    assert!((quedo - 3.0).abs() < 0.1, "quedó en {quedo} s");
    // Desde ahí queda un segundo de música.
    let (mut cuadros, mut tramo) = (0, Vec::new());
    while fuente.siguiente(&mut tramo).unwrap() {
        cuadros += tramo.len() / 2;
    }
    assert!((cuadros as f64 / 44100.0 - 1.0).abs() < 0.1, "quedaba {} s", cuadros as f64 / 44100.0);
    let _ = std::fs::remove_dir_all(&c);
}

#[test]
fn el_volumen_baja_parejo_y_a_cero_calla() {
    let original = [20000i16, -20000, 100, -100, 32767, -32768];
    let mut m = original;
    con_volumen(&mut m, 1.0);
    assert_eq!(m, original, "a todo volumen no se toca nada");
    con_volumen(&mut m, 0.5);
    // La mitad del control es un cuarto de la amplitud: así se siente parejo al oído.
    assert_eq!(m, [5000, -5000, 25, -25, 8191, -8192]);
    let mut m = original;
    con_volumen(&mut m, 0.0);
    assert_eq!(m, [0; 6]);
    let mut m = original;
    con_volumen(&mut m, 7.0);
    assert_eq!(m, original, "más que el máximo es el máximo");
}

/// Una nota pura, en dos canales, a tal frecuencia de muestreo.
fn onda(nota: f64, segundos: f64, frecuencia: u32, amplitud: f64) -> Vec<i16> {
    (0..(frecuencia as f64 * segundos) as usize)
        .flat_map(|i| {
            let m = ((i as f64 / frecuencia as f64 * nota * std::f64::consts::TAU).sin() * amplitud) as i16;
            [m, m]
        })
        .collect()
}

fn pico(muestras: &[i16]) -> i32 {
    muestras.iter().map(|m| (*m as i32).abs()).max().unwrap_or(0)
}

/// La amplitud de una nota pura, sacada de su valor eficaz. (El pico no sirve para notas
/// agudas: con pocas muestras por ciclo, ninguna cae justo en la cresta.)
fn amplitud(muestras: &[i16]) -> f64 {
    (muestras.iter().map(|m| (*m as f64).powi(2)).sum::<f64>() / muestras.len() as f64).sqrt() * std::f64::consts::SQRT_2
}

#[test]
fn una_cancion_a_otra_frecuencia_se_convierte_sin_cambiarle_la_nota_ni_el_largo() {
    use crate::sonido::remuestreo::Remuestreador;
    // El caso de la tablet: una canción a 22 050 muestras por segundo, que su salida no acepta.
    let entrada = onda(440.0, 1.0, 22050, 20000.0);
    let mut salida = Vec::new();
    Remuestreador::nuevo(22050, 48000).convertir(&entrada, &mut salida);
    let cuadros = salida.len() / 2;
    assert!((cuadros as i64 - 48000).abs() < 40, "un segundo sigue siendo un segundo: {cuadros} cuadros");
    // (Se mira lejos de los bordes, donde todavía entra el silencio de antes y después.)
    let centro = &salida[4000..salida.len() - 4000];
    assert!((nota_de(centro, 48000) - 440.0).abs() < 1.0, "la nota no cambia: {}", nota_de(centro, 48000));
    assert!((amplitud(centro) - 20000.0).abs() < 200.0, "ni el volumen: {}", amplitud(centro));
    assert!(centro.chunks_exact(2).all(|p| p[0] == p[1]), "los dos canales salen iguales");
    // Una nota aguda, cerca del tope de lo que el archivo puede guardar, pasa casi entera.
    let aguda = onda(8000.0, 0.5, 22050, 20000.0);
    let mut salida = Vec::new();
    Remuestreador::nuevo(22050, 48000).convertir(&aguda, &mut salida);
    let centro = &salida[4000..salida.len() - 4000];
    assert!((nota_de(centro, 48000) - 8000.0).abs() < 10.0);
    assert!(amplitud(centro) > 19000.0, "amplitud {}", amplitud(centro));
    // Un valor fijo sale igual de fijo: el conversor no agrega ni quita volumen.
    let fijo = vec![12345i16; 2 * 4000];
    let mut salida = Vec::new();
    Remuestreador::nuevo(44100, 48000).convertir(&fijo, &mut salida);
    assert!(salida[200..salida.len() - 200].iter().all(|m| (*m - 12345).abs() <= 1));
}

#[test]
fn al_bajar_de_frecuencia_se_quita_lo_que_no_cabe() {
    use crate::sonido::remuestreo::Remuestreador;
    // De 96 000 a 48 000: una nota de 1 000 Hz pasa igual…
    let mut salida = Vec::new();
    Remuestreador::nuevo(96000, 48000).convertir(&onda(1000.0, 0.5, 96000, 20000.0), &mut salida);
    let centro = &salida[2000..salida.len() - 2000];
    assert!((nota_de(centro, 48000) - 1000.0).abs() < 3.0);
    assert!((amplitud(centro) - 20000.0).abs() < 300.0, "amplitud {}", amplitud(centro));
    // …y una de 40 000 Hz, que a 48 000 no se puede representar, casi desaparece en vez de
    // volverse otra nota que no estaba.
    let mut salida = Vec::new();
    Remuestreador::nuevo(96000, 48000).convertir(&onda(40000.0, 0.5, 96000, 20000.0), &mut salida);
    assert!(pico(&salida[2000..salida.len() - 2000]) < 300, "pico {}", pico(&salida[2000..salida.len() - 2000]));
}

#[test]
fn convertir_por_tramos_da_lo_mismo_que_de_una_vez() {
    use crate::sonido::remuestreo::Remuestreador;
    // La música llega por tramos de tamaños cualquiera: el resultado no puede depender de eso.
    let entrada = onda(523.0, 0.4, 22050, 15000.0);
    let mut de_una = Vec::new();
    Remuestreador::nuevo(22050, 48000).convertir(&entrada, &mut de_una);
    let mut por_tramos = Vec::new();
    let mut conversor = Remuestreador::nuevo(22050, 48000);
    let mut resto = &entrada[..];
    for largo in [2usize, 38, 1152 * 2, 6, 4096, 2, 2, 700].iter().cycle() {
        if resto.is_empty() {
            break;
        }
        let n = (*largo).min(resto.len());
        conversor.convertir(&resto[..n], &mut por_tramos);
        resto = &resto[n..];
    }
    assert_eq!(por_tramos, de_una);
    // Y la salida elige bien a qué frecuencia tocar cada canción.
    use crate::sonido::frecuencia_de_salida;
    assert_eq!(frecuencia_de_salida(44100, &[48000, 44100]), 44100, "la que la salida acepta va tal cual");
    assert_eq!(frecuencia_de_salida(22050, &[48000, 44100]), 48000, "la que no, a la preferida");
    assert_eq!(frecuencia_de_salida(22050, &[]), 48000);
}

#[test]
fn el_firmware_se_entrega_como_lo_pide_el_kernel() {
    // Así se ve un pedido del kernel: una carpeta con el nombre del archivo que espera, con
    // «loading» (donde se avisa que empieza y que terminó) y «data» (donde va el contenido).
    let c = carpeta("firmware");
    let (pedidos, del_fabricante) = (c.join("pedidos"), c.join("vendor/firmware"));
    std::fs::create_dir_all(&del_fabricante).unwrap();
    std::fs::write(del_fabricante.join("amplificador.cnt"), b"configuracion del amplificador").unwrap();
    for nombre in ["amplificador.cnt", "otro-chip.bin"] {
        std::fs::create_dir_all(pedidos.join(nombre)).unwrap();
        std::fs::write(pedidos.join(nombre).join("loading"), "0").unwrap();
        std::fs::write(pedidos.join(nombre).join("data"), "").unwrap();
    }
    // (El kernel deja ahí también un archivo suelto con el tiempo que espera: no es un pedido.)
    std::fs::write(pedidos.join("timeout"), "60").unwrap();
    assert_eq!(firmware::pedidos_pendientes(&pedidos), [pedidos.join("amplificador.cnt"), pedidos.join("otro-chip.bin")]);
    // El que está en el equipo se entrega entero…
    let carpetas = [del_fabricante.clone()];
    assert_eq!(firmware::atender_pedido(&pedidos.join("amplificador.cnt"), &carpetas).unwrap(), Some(30));
    assert_eq!(std::fs::read(pedidos.join("amplificador.cnt/data")).unwrap(), b"configuracion del amplificador");
    assert_eq!(std::fs::read_to_string(pedidos.join("amplificador.cnt/loading")).unwrap(), "0", "y se cierra el pedido");
    // …y el que no está, se dice que no está, sin escribir nada.
    assert_eq!(firmware::atender_pedido(&pedidos.join("otro-chip.bin"), &carpetas).unwrap(), None);
    assert_eq!(std::fs::read(pedidos.join("otro-chip.bin/data")).unwrap(), b"");
    // Un pedido con un nombre que intenta salirse de la carpeta no se atiende.
    std::fs::write(c.join("secreto"), b"no es firmware").unwrap();
    assert_eq!(firmware::atender_pedido(Path::new(".."), &carpetas).unwrap(), None);
    let _ = std::fs::remove_dir_all(&c);
}

#[test]
fn el_perfil_dice_como_llegar_al_parlante() {
    let p = crate::perfil::de_referencia();
    let s = p.sonido.as_ref().expect("la SM-T510 tiene su sonido descrito");
    assert_eq!((s.tarjeta, s.salida), (0, 0));
    // Su salida suena bien a estas dos frecuencias; lo demás se convierte a la primera.
    assert_eq!(s.frecuencias, [48000, 44100]);
    // El camino al parlante: la salida principal directo al amplificador.
    let camino: Vec<(&str, &str)> = s.parlante.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    assert_eq!(camino, [("ABOX SPUS OUT0", "SIFS1"), ("ABOX SIFS1", "SPUS OUT0"), ("ABOX UAIF SPK3", "SIFS1")]);
    // Los ajustes con que parte son los de Android en ese equipo; la ruta se pone después y manda.
    assert_eq!(s.inicial.len(), 76);
    assert!(s.inicial.iter().any(|(n, v)| n == "ABOX SPUS OUT0" && v == "SIFS0"));
    // El firmware de sus chips está en la partición del fabricante.
    let f = s.firmware.as_ref().unwrap();
    assert_eq!((f.particion.as_str(), f.carpetas.as_slice()), ("vendor", &["firmware".to_string()][..]));
    // Y por dónde se graba, para comprobar el parlante con el micrófono.
    assert_eq!(s.entrada, Some(9));
    assert!(s.microfono.iter().any(|(n, _)| n == "MIC1 MIC1 On"));
    // Un equipo sin esa descripción no suena, y lo sabe.
    assert!(crate::perfil::generico_descrito(None, "", None).sonido.is_none());
}

#[test]
fn sin_tarjeta_de_sonido_se_dice_y_no_se_cae() {
    // Una tarjeta que no existe: abrir su mezclador o una salida falla con un mensaje, nada más.
    let e = crate::sonido::alsa::Mezclador::abrir(97).err().expect("no hay tarjeta 97");
    assert!(e.to_string().contains("/dev/snd/controlC97"), "{e}");
    assert!(crate::sonido::alsa::Salida::abrir(97, 0, 48000, 2).is_err());
    assert!(crate::sonido::alsa::Entrada::abrir(97, 0, 48000, 2).is_err());
}

#[test]
fn al_cambiar_de_camino_se_deshace_el_anterior() {
    use crate::sonido::{pasos, Destino};
    let s = crate::perfil::de_referencia().sonido.clone().unwrap();
    let valor = |pasos: &[(String, String)], nombre: &str| pasos.iter().rev().find(|(n, _)| n == nombre).map(|(_, v)| v.clone());
    // La primera vez van todos los ajustes iniciales y después el camino.
    let primera = pasos(&s, None, Destino::Parlante);
    assert_eq!(primera.len(), s.inicial.len() + s.parlante.len());
    assert_eq!(valor(&primera, "ABOX UAIF SPK3").as_deref(), Some("SIFS1"), "el camino manda sobre lo inicial");
    // Del parlante a los audífonos: el amplificador del parlante se suelta antes de que el de
    // los audífonos se encienda, y lo que nadie tocó no se vuelve a fijar.
    let a_los_audifonos = pasos(&s, Some(Destino::Parlante), Destino::Audifonos);
    let donde = |nombre: &str, v: &str| a_los_audifonos.iter().position(|(n, w)| n == nombre && w == v);
    let (suelta, enciende) = (donde("ABOX UAIF SPK3", "RESERVED").expect("suelta el parlante"), donde("HP HP On", "1").expect("enciende los audífonos"));
    assert!(suelta < enciende);
    assert_eq!(valor(&a_los_audifonos, "ABOX SPUS OUT0").as_deref(), Some("SIFS0"));
    assert_eq!(valor(&a_los_audifonos, "MIC1 MIC1 On"), None, "el micrófono queda como estaba");
    // Y de vuelta, los audífonos quedan apagados y el parlante igual que la primera vez.
    let de_vuelta = pasos(&s, Some(Destino::Audifonos), Destino::Parlante);
    assert_eq!(valor(&de_vuelta, "HP HP On").as_deref(), Some("0"));
    for (nombre, _) in s.parlante.iter().chain([&("AVC Bypass Mode".to_string(), String::new())]) {
        assert_eq!(valor(&de_vuelta, nombre), valor(&primera, nombre), "{nombre}");
    }
    // Repetir el mismo destino solo vuelve a poner su camino.
    assert_eq!(pasos(&s, Some(Destino::Parlante), Destino::Parlante), s.parlante);
}

#[test]
fn los_audifonos_no_suenan_mas_fuerte_que_con_android() {
    // Las ganancias son las que Android usaba en este equipo (su `mixer_gains.xml`): subirlas
    // aquí es subirle el tope a algo que va pegado al oído.
    let s = crate::perfil::de_referencia().sonido.as_ref().unwrap();
    for (nombre, tope) in [("DAC Gain", 139), ("Headphone Volume", 0), ("HP Analog Volume AVCBypass", 59)] {
        let v: i32 = s.audifonos.iter().find(|(n, _)| n == nombre).unwrap_or_else(|| panic!("falta {nombre}")).1.parse().unwrap();
        assert!(v <= tope, "{nombre} = {v}");
    }
}
