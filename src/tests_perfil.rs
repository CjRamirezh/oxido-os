//! Pruebas del perfil por equipo: que los archivos de `equipos/` estén bien escritos, que la
//! tablet de referencia se siga describiendo igual, que se la reconozca por sus señas reales
//! y que un equipo sin perfil se describa con lo que él mismo informa.

use crate::perfil::{self, CaminoDePantalla, Perfil};

/// Lo que la SM-T510 dice de sí misma (copiado de la tablet el 25-12-2026).
const LINEA_DEL_KERNEL: &str = "console=ram loglevel=4 bootmode=2 androidboot.hardware=exynos7904 androidboot.em.model=SM-T510 androidboot.bootloader=T510XXU5CWA1";
const ARBOL: &str = "Samsung GTA3XLWIFI EUR OPEN 03 board based on EXYNOS7904\0";

#[test]
fn todos_los_perfiles_estan_bien_escritos() {
    let todos = perfil::todos();
    assert!(!perfil::de_referencia().es_generico(), "el primero de la lista es el equipo de referencia");
    assert!(perfil::por_id(perfil::GENERICO).is_some(), "tiene que haber un perfil genérico");
    for p in todos {
        assert_eq!(todos.iter().filter(|q| q.id == p.id).count(), 1, "el id «{}» está repetido", p.id);
    }
    // Cada archivo de equipos/ está en la lista del programa, y dice lo mismo.
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let raiz = if raiz.ends_with("con-pdfcraft") || raiz.ends_with("con-artcraft") { raiz.parent().unwrap() } else { raiz };
    let mut vistos = 0;
    for entrada in std::fs::read_dir(raiz.join("equipos")).unwrap().flatten() {
        let ruta = entrada.path();
        if ruta.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let texto = std::fs::read_to_string(&ruta).unwrap();
        let p = Perfil::desde_json(&texto).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
        assert_eq!(ruta.file_stem().unwrap().to_string_lossy(), p.id.as_str(), "el archivo se llama como su id");
        assert_eq!(perfil::por_id(&p.id), Some(&p), "falta sumar {} a ARCHIVOS en src/perfil.rs", ruta.display());
        vistos += 1;
    }
    assert_eq!(vistos, todos.len());
}

#[test]
fn un_perfil_mal_escrito_se_rechaza() {
    let bueno = include_str!("../equipos/sm-t510.json");
    assert!(Perfil::desde_json(bueno).is_ok());
    // Un campo que no existe (un error de tipeo) no pasa en silencio.
    assert!(Perfil::desde_json(&bueno.replace("\"graficos\"", "\"grafcos\"")).is_err());
    assert!(Perfil::desde_json(&bueno.replace("\"decon\"", "\"mágico\"")).is_err());
    assert!(Perfil::desde_json(&bueno.replace("\"id\": \"sm-t510\"", "\"id\": \"sm t510\"")).is_err());
    assert!(Perfil::desde_json(&bueno.replace("\"densidad\": 1.5", "\"densidad\": 9")).is_err());
    // El firmware del sonido y el del Bluetooth salen de una sola partición, que se monta una vez.
    assert!(Perfil::desde_json(&bueno.replace("\"vendor\", \"carpetas\": [\"etc/wifi\"]", "\"otra\", \"carpetas\": [\"etc/wifi\"]")).is_err());
    // Los cuatro caminos de pantalla sí se aceptan.
    let caminos = [("auto", CaminoDePantalla::Auto), ("kms", CaminoDePantalla::Kms), ("framebuffer", CaminoDePantalla::Framebuffer), ("decon", CaminoDePantalla::Decon)];
    assert_eq!(caminos.map(|(nombre, _)| nombre), CaminoDePantalla::NOMBRES);
    for (nombre, camino) in caminos {
        let p = Perfil::desde_json(&bueno.replace("\"decon\"", &format!("\"{nombre}\""))).unwrap();
        assert_eq!(p.camino_de_pantalla(), camino, "{nombre}");
    }
}

/// La tablet de referencia se describe con las mismas palabras que cuando estaban escritas a mano.
#[test]
fn la_sm_t510_se_describe_como_siempre() {
    let p = perfil::por_id("sm-t510").unwrap();
    assert_eq!(p.linea_modelo(), "Galaxy Tab A 10.1 (2019) · SM-T510 (solo Wi-Fi)");
    assert_eq!(p.linea_breve(), "Galaxy Tab A 10.1 · SM-T510");
    assert_eq!(p.presentacion(), "Samsung Galaxy Tab A 10.1 (2019), modelo SM-T510");
    assert_eq!(p.nombre_y_modelo(), "Galaxy Tab A 10.1 (2019) SM-T510");
    assert_eq!(p.linea_procesador(), "Exynos 7904 · 2× Cortex-A73 1,8 GHz + 6× Cortex-A53 1,6 GHz");
    assert_eq!(p.cpu_corta(), "Exynos 7904 (2x A73 + 6x A53)");
    assert_eq!(p.linea_nucleos_del_arranque(), "CPU0-5: Cortex-A53 @ 1.6 GHz · CPU6-7: Cortex-A73 @ 1.8 GHz");
    assert_eq!(p.linea_pantalla(), "10,1\" TFT · 1920 × 1200");
    assert_eq!(p.linea_resolucion(), "1920 × 1200 px · 10,1\" · 224 ppp · se dibuja a 1280 × 800 puntos");
    assert_eq!(
        p.texto_dispositivo(),
        "modelo=SM-T510\nnombre_clave=gta3xlwifi\nsoc=Exynos 7904\ncpu=2x Cortex-A73 1.8GHz + 6x Cortex-A53 1.6GHz\ngpu=Mali-G71 MP2\npantalla=1920x1200 10.1\"\nbateria=6150 mAh"
    );
    assert_eq!(p.total_nucleos(), 8);
    // Los dos núcleos rápidos son los últimos que numera el kernel.
    assert_eq!((p.nucleo_corto(0), p.nucleo_corto(5), p.nucleo_corto(6), p.nucleo_corto(7), p.nucleo_corto(8)), ("A53", "A53", "A73", "A73", ""));
    assert_eq!(p.puntos(), (1280.0, 800.0));
    assert_eq!(p.densidad(), 1.5);
    assert_eq!(p.camino_de_pantalla(), CaminoDePantalla::Decon);
    // Los datos van en la partición grande; si no se puede montar, en la chica.
    assert_eq!(p.sin_android.particiones_de_datos(), ["userdata", "cache"]);
    assert_eq!(perfil::SinAndroid { particion_datos_de_reserva: String::new(), ..p.sin_android.clone() }.particiones_de_datos(), ["userdata"]);
    // Por USB se presenta con los números que ya usa su recuperación: unos para el puerto de
    // diagnóstico solo y otros cuando ofrece sus documentos (con o sin el puerto).
    assert_eq!(p.sin_android.numeros_usb(), (0x04e8, 0x685d));
    assert_eq!(p.sin_android.numeros_usb_archivos(false), (0x04e8, 0x6860));
    assert_eq!(p.sin_android.numeros_usb_archivos(true), (0x04e8, 0x6860));
    // Un equipo que no los dice usa los genéricos, distintos según lo que ofrezca.
    let generico = perfil::SinAndroid { usb: String::new(), usb_archivos: String::new(), ..p.sin_android.clone() };
    assert_eq!(generico.numeros_usb(), (0x18d1, 0x4ee7));
    assert_eq!(generico.numeros_usb_archivos(false), (0x18d1, 0x4ee1));
    assert_eq!(generico.numeros_usb_archivos(true), (0x18d1, 0x4ee2));
    assert_eq!(p.arranque.as_ref().unwrap().particion, "recovery");
}

#[test]
fn reconoce_la_tablet_por_sus_senas() {
    // Sin Android: por lo que el cargador de arranque le pasa al kernel, o por el árbol de dispositivos.
    let senas = perfil::senas_de(LINEA_DEL_KERNEL, "", "");
    assert_eq!(senas, vec!["SM-T510".to_string()]);
    assert_eq!(perfil::buscar(&senas).map(|p| p.id.as_str()), Some("sm-t510"));
    let senas = perfil::senas_de("console=ttyS0 quiet", ARBOL, "");
    assert_eq!(perfil::buscar(&senas).map(|p| p.id.as_str()), Some("sm-t510"));
    // Como app: Android da el modelo y el nombre clave del fabricante aunque la ROM se llame distinto.
    let android = ["TrebleDroid vanilla", "tdgsi_a64_ab", "gta3xlwifi"].map(String::from);
    assert_eq!(perfil::buscar(&android).map(|p| p.id.as_str()), Some("sm-t510"));
    // Otro equipo no se confunde con la tablet, ni el genérico calza con nada.
    assert!(perfil::buscar(&perfil::senas_de("root=/dev/sda1", "", "Portátil de Ejemplo 15\n")).is_none());
    assert!(perfil::buscar(&[String::new(), "  ".into()]).is_none());
}

#[test]
fn un_equipo_sin_perfil_se_describe_solo() {
    // Un PC: el kernel da el nombre del procesador y un bloque por núcleo.
    let pc = "processor\t: 0\nvendor_id\t: Ejemplo\nmodel name\t: Procesador de Ejemplo @ 2.50GHz\n\n\
              processor\t: 1\nmodel name\t: Procesador de Ejemplo @ 2.50GHz\n\n\
              processor\t: 2\nmodel name\t: Procesador de Ejemplo @ 2.50GHz\n\n\
              processor\t: 3\nmodel name\t: Procesador de Ejemplo @ 2.50GHz\n";
    let p = perfil::generico_descrito(Some("Portátil de Ejemplo 15"), pc, Some(15_900));
    assert!(p.es_generico());
    assert_eq!(p.nombre, "Portátil de Ejemplo 15");
    assert_eq!(p.linea_modelo(), "Portátil de Ejemplo 15");
    assert_eq!(p.linea_procesador(), "Procesador de Ejemplo @ 2.50GHz · 4 núcleos");
    assert_eq!(p.memoria.nominal, "16 GB");
    assert_eq!(p.camino_de_pantalla(), CaminoDePantalla::Auto);
    assert_eq!(p.linea_pantalla(), "No informada");

    // Un equipo ARM: el tipo de cada núcleo sale de su número de parte (así lo informa la SM-T510).
    let mut arm = String::new();
    for i in 0..8 {
        let parte = if i < 6 { "0xd03" } else { "0xd09" };
        arm.push_str(&format!("processor\t: {i}\nmodel name\t: ARMv8 Processor rev 4 (v8l)\nCPU part\t: {parte}\n\n"));
    }
    arm.push_str("Hardware\t: Samsung Exynos7904\n");
    let p = perfil::generico_descrito(None, &arm, Some(1909));
    assert_eq!(p.nombre, "Equipo sin perfil");
    assert_eq!(p.procesador.nombre, "Samsung Exynos7904");
    assert_eq!(p.linea_procesador(), "Samsung Exynos7904 · 6× Cortex-A53 + 2× Cortex-A73");
    assert_eq!((p.nucleo_corto(0), p.nucleo_corto(7)), ("A53", "A73"));
    assert_eq!(p.linea_nucleos_del_arranque(), "CPU0-5: Cortex-A53 · CPU6-7: Cortex-A73");
    assert_eq!(p.memoria.nominal, "2 GB");

    // Sin nada que leer, igual hay un perfil con el que el sistema puede partir.
    let p = perfil::generico_descrito(None, "", None);
    assert_eq!((p.total_nucleos(), p.linea_procesador().as_str()), (0, "Procesador"));
}

#[test]
fn la_densidad_y_el_panel_de_un_equipo_sin_perfil() {
    // Que el lado corto quede en unos 800 puntos, como en la tablet de referencia.
    assert_eq!(perfil::densidad_para(1200, 1920), 1.5);
    assert_eq!(perfil::densidad_para(1280, 800), 1.0);
    assert_eq!(perfil::densidad_para(1920, 1080), 1.25);
    assert_eq!(perfil::densidad_para(2560, 1600), 2.0);
    assert_eq!(perfil::densidad_para(480, 800), 1.0, "nunca menos de 1");
    assert_eq!(perfil::densidad_para(0, 0), 1.0);

    let mut p = perfil::generico_descrito(None, "", None);
    p.completar_panel(1080, 1920);
    assert_eq!((p.pantalla.ancho, p.pantalla.alto, p.densidad()), (1080, 1920, 1.25));
    assert_eq!(p.linea_pantalla(), "1920 × 1080");
    // Un equipo con perfil no cambia por lo que diga el panel.
    let mut t = perfil::por_id("sm-t510").unwrap().clone();
    t.completar_panel(800, 600);
    assert_eq!((t.pantalla.ancho, t.pantalla.alto), (1200, 1920));
}

/// Lo que se ve en pantalla sale del perfil: Ajustes y la terminal nombran el equipo de referencia.
#[test]
fn el_sistema_muestra_lo_que_dice_el_perfil() {
    let p = perfil::actual();
    assert_eq!(p.id, "sm-t510", "las pruebas corren con el equipo de referencia");
    let fs = crate::shell::Vfs::new();
    assert_eq!(fs.read("/sistema/dispositivo").as_deref(), Some(p.texto_dispositivo().as_str()));
    assert!(fs.read("/home/usuario/LEEME.txt").unwrap().contains("para la Samsung Galaxy Tab A 10.1 (2019), modelo SM-T510."));
    assert_eq!(fs.read("/sistema/drivers/pantalla.drv").as_deref(), Some("framebuffer simple 1920x1200 32bpp (estado: listo)"));
    assert_eq!(crate::store::storage_gb(), 32.0);
}
