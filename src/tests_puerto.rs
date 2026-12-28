//! Pruebas del puerto de diagnóstico: el protocolo de `adb` del lado del equipo, hablando con
//! un «PC» de mentira que manda los mismos mensajes que la herramienta real.

use crate::directo::puerto::adb::{
    leer_mensaje, servicio, Atencion, Canal, Mensaje, Modo, Respuesta, Servicio, Sesion, A_AUTH, A_CLSE, A_CNXN, A_OKAY, A_OPEN, A_WRTE, MAX_DATOS, VERSION,
};
use std::collections::VecDeque;
use std::io;

/// Un canal en memoria: lo que «el PC» va a decir, y lo que el equipo contestó.
#[derive(Default)]
struct Cable {
    del_pc: VecDeque<u8>,
    al_pc: Vec<u8>,
}

impl Cable {
    fn dice(&mut self, m: Mensaje) -> &mut Self {
        self.del_pc.extend(m.cabecera());
        self.del_pc.extend(&m.datos);
        self
    }

    /// Los mensajes que el equipo mandó, en orden.
    fn contestado(&self) -> Vec<Mensaje> {
        let mut lector = Cable { del_pc: self.al_pc.iter().copied().collect(), al_pc: Vec::new() };
        let mut lista = Vec::new();
        while !lector.del_pc.is_empty() {
            lista.push(leer_mensaje(&mut lector).expect("el equipo mandó un mensaje mal formado"));
        }
        lista
    }
}

impl Canal for Cable {
    fn leer(&mut self, destino: &mut [u8]) -> io::Result<()> {
        if self.del_pc.len() < destino.len() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "se desenchufó el cable"));
        }
        for b in destino.iter_mut() {
            *b = self.del_pc.pop_front().unwrap();
        }
        Ok(())
    }

    fn escribir(&mut self, datos: &[u8]) -> io::Result<()> {
        self.al_pc.extend_from_slice(datos);
        Ok(())
    }
}

/// Un equipo de mentira: anota lo que le piden y contesta cosas simples.
#[derive(Default)]
struct Equipo {
    /// Deja pasar a cualquiera sin preguntar.
    abierto: bool,
    /// Lo que «la persona» contesta cuando se le pregunta por un PC nuevo.
    acepta: bool,
    preguntas: Vec<Option<Vec<u8>>>,
    corridas: Vec<(String, Vec<u8>)>,
    despues: Vec<String>,
}

impl Atencion for Equipo {
    fn senas(&self) -> (String, String, String) {
        ("oxido".into(), "SM-T510".into(), "gta3xlwifi".into())
    }

    fn permitir(&mut self, llave: Option<&[u8]>) -> bool {
        self.preguntas.push(llave.map(|l| l.to_vec()));
        self.abierto || (llave.is_some() && self.acepta)
    }

    fn lee_entrada(&self, orden: &str) -> bool {
        orden.starts_with("guardar")
    }

    fn ejecutar(&mut self, orden: &str, entrada: Vec<u8>) -> Respuesta {
        self.corridas.push((orden.to_string(), entrada));
        match orden {
            "estado" => Respuesta::bien("todo bien\n"),
            "falla" => Respuesta::mal("no se pudo"),
            "mucho" => Respuesta::bien(vec![b'x'; 10_000]),
            o if o.starts_with("guardar") => Respuesta::bien("guardado\n"),
            _ => Respuesta::mal(format!("orden desconocida: {orden}")),
        }
    }

    fn reiniciar(&mut self, destino: &str) -> Respuesta {
        Respuesta { salida: b"reiniciando\n".to_vec(), despues: Some(format!("reiniciar {destino}")), ..Default::default() }
    }

    fn despues(&mut self, que: &str) {
        self.despues.push(que.to_string());
    }
}

fn saludo_del_pc(max: u32) -> Mensaje {
    Mensaje::nuevo(A_CNXN, VERSION, max, &b"host::features=shell_v2,cmd,stat_v2"[..])
}

fn abre(canal: u32, servicio: &str) -> Mensaje {
    Mensaje::nuevo(A_OPEN, canal, 0, format!("{servicio}\0").into_bytes())
}

/// Corre la conversación hasta que «se desenchufa el cable» y devuelve lo que el equipo contestó.
fn conversar(cable: &mut Cable, equipo: &mut Equipo) -> Vec<Mensaje> {
    let fin = Sesion::nueva(cable, equipo).atender();
    assert_eq!(fin.kind(), io::ErrorKind::UnexpectedEof, "la conversación debe terminar al desenchufar: {fin}");
    cable.contestado()
}

/// Un paquete de `shell,v2`: etiqueta, largo y datos.
fn paquete(etiqueta: u8, datos: &[u8]) -> Vec<u8> {
    [&[etiqueta][..], &(datos.len() as u32).to_le_bytes(), datos].concat()
}

#[test]
fn el_equipo_saluda_y_se_presenta() {
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(1 << 20));
    let mut equipo = Equipo { abierto: true, ..Default::default() };
    let m = conversar(&mut cable, &mut equipo);
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].orden, m[0].arg0, m[0].arg1), (A_CNXN, VERSION, MAX_DATOS as u32));
    let senas = String::from_utf8(m[0].datos.clone()).unwrap();
    assert!(senas.starts_with("device::"), "{senas}");
    for trozo in ["ro.product.name=oxido;", "ro.product.model=SM-T510;", "ro.product.device=gta3xlwifi;", "features=shell_v2"] {
        assert!(senas.contains(trozo), "falta «{trozo}» en {senas}");
    }
}

#[test]
fn una_orden_va_y_vuelve_y_el_canal_se_cierra() {
    // `adb exec-out estado`: el PC abre el canal 7; el equipo le pone el suyo (1), manda la
    // salida, espera el acuse y cierra.
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(1 << 20)).dice(abre(7, "exec:estado")).dice(Mensaje::nuevo(A_OKAY, 7, 1, [])).dice(Mensaje::nuevo(A_CLSE, 7, 1, []));
    let mut equipo = Equipo { abierto: true, ..Default::default() };
    let m = conversar(&mut cable, &mut equipo);
    assert_eq!(m[1], Mensaje::nuevo(A_OKAY, 1, 7, []));
    assert_eq!(m[2], Mensaje::nuevo(A_WRTE, 1, 7, &b"todo bien\n"[..]));
    assert_eq!(m[3], Mensaje::nuevo(A_CLSE, 1, 7, []));
    assert_eq!(m.len(), 4);
    assert_eq!(equipo.corridas, vec![("estado".to_string(), vec![])]);
}

#[test]
fn con_paquetes_viaja_tambien_si_la_orden_fallo() {
    // `adb shell falla`: con «shell,v2» los errores van aparte y al final va el código de salida.
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(1 << 20)).dice(abre(3, "shell,v2,raw:falla")).dice(Mensaje::nuevo(A_OKAY, 3, 1, []));
    let mut equipo = Equipo { abierto: true, ..Default::default() };
    let m = conversar(&mut cable, &mut equipo);
    assert_eq!(m[2].orden, A_WRTE);
    assert_eq!(m[2].datos, [paquete(2, b"no se pudo\n"), paquete(3, &[1])].concat());
    assert_eq!(m[3], Mensaje::nuevo(A_CLSE, 1, 3, []));
    // Y cuando resulta: la salida y un cero.
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(1 << 20)).dice(abre(3, "shell,v2,raw:estado")).dice(Mensaje::nuevo(A_OKAY, 3, 1, []));
    let m = conversar(&mut cable, &mut Equipo { abierto: true, ..Default::default() });
    assert_eq!(m[2].datos, [paquete(1, b"todo bien\n"), paquete(3, &[0])].concat());
}

#[test]
fn una_salida_larga_va_en_trozos_y_cada_uno_espera_su_acuse() {
    // Un PC antiguo que solo acepta 4096 bytes por mensaje: 10 000 bytes son tres envíos.
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(4096)).dice(abre(5, "exec:mucho"));
    for _ in 0..3 {
        cable.dice(Mensaje::nuevo(A_OKAY, 5, 1, []));
    }
    let m = conversar(&mut cable, &mut Equipo { abierto: true, ..Default::default() });
    let envios: Vec<usize> = m.iter().filter(|x| x.orden == A_WRTE).map(|x| x.datos.len()).collect();
    assert_eq!(envios, vec![4096, 4096, 1808]);
    assert_eq!(m.last().unwrap().orden, A_CLSE);

    // Si el PC cierra a mitad de camino, no se le manda el resto.
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(4096)).dice(abre(5, "exec:mucho")).dice(Mensaje::nuevo(A_CLSE, 5, 1, []));
    let m = conversar(&mut cable, &mut Equipo { abierto: true, ..Default::default() });
    assert_eq!(m.iter().filter(|x| x.orden == A_WRTE).count(), 1);
}

#[test]
fn una_orden_que_lee_recibe_lo_que_el_pc_le_manda() {
    // `adb shell -T "guardar notas.txt" < archivo`: el contenido llega en paquetes de entrada
    // (aquí, cortados a la mala entre dos mensajes) y termina con «fin de la entrada».
    let entrada = [paquete(0, b"hola "), paquete(0, b"mundo"), paquete(4, &[])].concat();
    let (a, b) = entrada.split_at(7);
    let mut cable = Cable::default();
    cable
        .dice(saludo_del_pc(1 << 20))
        .dice(abre(9, "shell,v2,raw:guardar notas.txt"))
        .dice(Mensaje::nuevo(A_WRTE, 9, 1, a))
        .dice(Mensaje::nuevo(A_WRTE, 9, 1, b))
        .dice(Mensaje::nuevo(A_OKAY, 9, 1, []));
    let mut equipo = Equipo { abierto: true, ..Default::default() };
    let m = conversar(&mut cable, &mut equipo);
    assert_eq!(equipo.corridas, vec![("guardar notas.txt".to_string(), b"hola mundo".to_vec())]);
    // Abrió, acusó los dos envíos, contestó y cerró.
    let ordenes: Vec<u32> = m.iter().skip(1).map(|x| x.orden).collect();
    assert_eq!(ordenes, vec![A_OKAY, A_OKAY, A_OKAY, A_WRTE, A_CLSE]);
    assert_eq!(m[4].datos, [paquete(1, b"guardado\n"), paquete(3, &[0])].concat());

    // `adb exec-in "guardar x" < archivo`: en crudo, el «terminé» del PC es cerrar el canal.
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(1 << 20)).dice(abre(9, "exec:guardar x")).dice(Mensaje::nuevo(A_WRTE, 9, 1, &b"datos"[..])).dice(Mensaje::nuevo(A_CLSE, 9, 1, []));
    let mut equipo = Equipo { abierto: true, ..Default::default() };
    conversar(&mut cable, &mut equipo);
    assert_eq!(equipo.corridas, vec![("guardar x".to_string(), b"datos".to_vec())]);
}

#[test]
fn sin_permiso_no_pasa_nadie() {
    // El equipo pide identificarse; el PC prueba con su firma, después manda su llave pública,
    // y recién ahí se le pregunta a la persona.
    let conversacion = |acepta: bool| {
        let mut cable = Cable::default();
        cable
            .dice(saludo_del_pc(1 << 20))
            .dice(abre(4, "exec:estado")) // intenta colarse antes de tiempo
            .dice(Mensaje::nuevo(A_AUTH, 2, 0, vec![1u8; 256]))
            .dice(Mensaje::nuevo(A_AUTH, 3, 0, &b"llave-publica usuario@pc\0"[..]))
            .dice(abre(5, "exec:estado"))
            .dice(Mensaje::nuevo(A_OKAY, 5, 1, []));
        let mut equipo = Equipo { acepta, ..Default::default() };
        let m = conversar(&mut cable, &mut equipo);
        (m, equipo)
    };
    let (m, equipo) = conversacion(true);
    let ordenes: Vec<u32> = m.iter().map(|x| x.orden).collect();
    assert_eq!(ordenes, vec![A_AUTH, A_AUTH, A_CNXN, A_OKAY, A_WRTE, A_CLSE]);
    assert_eq!((m[0].arg0, m[0].datos.len()), (1, 20), "un desafío de 20 bytes");
    assert_eq!(equipo.corridas.len(), 1, "solo corrió la orden que llegó después del permiso");
    assert_eq!(equipo.preguntas, vec![None, Some(b"llave-publica usuario@pc\0".to_vec())]);

    // Si la persona dice que no, no hay saludo ni órdenes.
    let (m, equipo) = conversacion(false);
    assert_eq!(m.iter().map(|x| x.orden).collect::<Vec<_>>(), vec![A_AUTH, A_AUTH]);
    assert!(equipo.corridas.is_empty());
}

#[test]
fn lo_que_no_se_ofrece_se_rechaza_y_reiniciar_ocurre_al_final() {
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(1 << 20)).dice(abre(2, "sync:")).dice(abre(3, "reboot:recovery")).dice(Mensaje::nuevo(A_OKAY, 3, 2, []));
    let mut equipo = Equipo { abierto: true, ..Default::default() };
    let m = conversar(&mut cable, &mut equipo);
    // «sync:» (copiar archivos al modo de Android) no existe aquí: se cierra sin abrir.
    assert_eq!(m[1], Mensaje::nuevo(A_CLSE, 0, 2, []));
    // «adb reboot recovery»: contesta, cierra y recién entonces reinicia.
    assert_eq!(m[2], Mensaje::nuevo(A_OKAY, 2, 3, []));
    assert_eq!(m[3], Mensaje::nuevo(A_WRTE, 2, 3, &b"reiniciando\n"[..]));
    assert_eq!(m[4], Mensaje::nuevo(A_CLSE, 2, 3, []));
    assert_eq!(equipo.despues, vec!["reiniciar recovery".to_string()]);
}

#[test]
fn un_mensaje_mal_formado_corta_la_conversacion() {
    let mut cable = Cable::default();
    cable.dice(saludo_del_pc(1 << 20));
    cable.del_pc.extend([0x41u8; 24]); // 24 bytes que no son una cabecera
    let fin = Sesion::nueva(&mut cable, &mut Equipo { abierto: true, ..Default::default() }).atender();
    assert_eq!(fin.kind(), io::ErrorKind::InvalidData);
    // Y uno que dice traer más datos de los que se aceptan, también.
    let mut cable = Cable::default();
    let mut enorme = Mensaje::nuevo(A_WRTE, 1, 1, []).cabecera();
    enorme[12..16].copy_from_slice(&(64u32 << 20).to_le_bytes());
    cable.del_pc.extend(enorme);
    assert_eq!(Sesion::nueva(&mut cable, &mut Equipo::default()).atender().kind(), io::ErrorKind::InvalidData);
}

#[test]
fn entiende_los_nombres_de_servicio_de_adb() {
    let orden = |texto: &str, modo| Servicio::Orden { texto: texto.to_string(), modo };
    assert_eq!(servicio(b"shell:estado\0"), orden("estado", Modo::Crudo));
    assert_eq!(servicio(b"exec:captura"), orden("captura", Modo::Crudo));
    assert_eq!(servicio(b"shell,v2,raw:tocar 600 960\0"), orden("tocar 600 960", Modo::Paquetes));
    assert_eq!(servicio(b"shell,v2,TERM=xterm-256color,pty:\0"), orden("", Modo::Paquetes), "«adb shell» a secas");
    assert_eq!(servicio(b"shell,raw:registro"), orden("registro", Modo::Crudo));
    assert_eq!(servicio(b"reboot:recovery\0"), Servicio::Reinicio("recovery".into()));
    assert_eq!(servicio(b"reboot:\0"), Servicio::Reinicio(String::new()));
    assert_eq!(servicio(b"sync:\0"), Servicio::Desconocido("sync:".into()));
    assert_eq!(servicio(b"shellfish:x"), Servicio::Desconocido("shellfish:x".into()));
}

// ---------- Las órdenes ----------

#[test]
fn las_comillas_que_pone_adb_se_quitan() {
    use crate::directo::puerto::ordenes::{resto, sin_comillas, verbo};
    // `adb exec-out leer Documentos/a-b.txt` llega con el argumento entre comillas simples.
    assert_eq!(sin_comillas("leer 'Documentos/a-b.txt'"), "leer Documentos/a-b.txt");
    assert_eq!(sin_comillas("texto 'hola' 'mundo'"), "texto hola mundo");
    assert_eq!(sin_comillas("texto \"dos  espacios\" y\\ uno"), "texto dos  espacios y uno");
    assert_eq!(sin_comillas("  tocar   600  960 "), "tocar 600 960");
    assert_eq!(sin_comillas("texto ''"), "texto ", "una palabra vacía también cuenta");
    assert_eq!(sin_comillas(""), "");
    assert_eq!((verbo("tocar 600 960"), resto("tocar 600 960")), ("tocar", "600 960"));
    assert_eq!((verbo(""), resto("estado")), ("", ""));
}

#[test]
fn los_archivos_no_se_salen_de_la_carpeta_de_datos() {
    use crate::directo::puerto::ordenes::{crc32, ruta_segura, sin_el_sistema, Idioma};
    let datos = std::env::temp_dir().join(format!("oxido-puerto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&datos);
    std::fs::create_dir_all(&datos).unwrap();
    assert_eq!(ruta_segura(&datos, "Documentos/a.txt"), Some(datos.join("Documentos/a.txt")));
    assert_eq!(ruta_segura(&datos, "/Documentos/a.txt"), Some(datos.join("Documentos/a.txt")), "una ruta «desde la raíz» es desde la carpeta de datos");
    assert_eq!(ruta_segura(&datos, "../fuera.txt"), None);
    assert_eq!(ruta_segura(&datos, "Documentos/../../fuera.txt"), None);

    // Escribir, listar, leer, sumar y borrar.
    let r = sin_el_sistema("escribir Documentos/nota.txt", b"hola".to_vec(), &datos, Idioma::Es);
    assert_eq!(r.codigo, 0, "{}", String::from_utf8_lossy(&r.errores));
    assert_eq!(std::fs::read(datos.join("Documentos/nota.txt")).unwrap(), b"hola");
    assert_eq!(String::from_utf8(sin_el_sistema("archivos Documentos", vec![], &datos, Idioma::Es).salida).unwrap(), "nota.txt  4 bytes\n");
    assert_eq!(sin_el_sistema("leer Documentos/nota.txt", vec![], &datos, Idioma::Es).salida, b"hola");
    assert_eq!(String::from_utf8(sin_el_sistema("suma Documentos/nota.txt", vec![], &datos, Idioma::Es).salida).unwrap(), format!("4 bytes · crc32 {:08x}\n", crc32(b"hola")));
    assert_eq!(sin_el_sistema("borrar Documentos/nota.txt", vec![], &datos, Idioma::Es).codigo, 0);
    assert!(!datos.join("Documentos/nota.txt").exists());
    // Un archivo demasiado grande no se suma por el puerto: tardaría más de lo que `adb`
    // espera, y se cortaría la conexión. Se dice, en vez de intentarlo. (El archivo de la
    // prueba dice medir 300 MiB sin ocuparlos.)
    std::fs::File::create(datos.join("Documentos/pelicula.mkv")).unwrap().set_len(300 * 1024 * 1024).unwrap();
    let r = sin_el_sistema("suma Documentos/pelicula.mkv", vec![], &datos, Idioma::Es);
    assert_eq!(r.codigo, 1);
    assert!(String::from_utf8_lossy(&r.errores).contains("mide 300 MiB"), "{}", String::from_utf8_lossy(&r.errores));
    let _ = std::fs::remove_file(datos.join("Documentos/pelicula.mkv"));
    // Lo que intenta salirse se rechaza sin tocar nada.
    for orden in ["leer ../../etc/passwd", "escribir ../fuera.txt", "borrar ../fuera.txt", "archivos .."] {
        assert_eq!(sin_el_sistema(orden, b"x".to_vec(), &datos, Idioma::Es).codigo, 1, "{orden}");
    }
    assert!(!datos.parent().unwrap().join("fuera.txt").exists());
    // La suma es la CRC-32 de siempre (la de zip y de `zlib.crc32`).
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
    let _ = std::fs::remove_dir_all(&datos);
}

#[test]
fn ordenes_desconocidas_y_reinicios() {
    use crate::directo::puerto::ordenes::{es_del_sistema, lee_entrada, sin_el_sistema, Idioma};
    let datos = std::env::temp_dir();
    let r = sin_el_sistema("rm -rf /", vec![], &datos, Idioma::Es);
    assert_eq!(r.codigo, 1);
    assert!(String::from_utf8_lossy(&r.errores).contains("orden desconocida: rm"));
    assert_eq!(sin_el_sistema("ayuda", vec![], &datos, Idioma::Es).codigo, 0);
    // Reiniciar no ocurre al contestar: queda pedido para después de cerrar el canal.
    assert_eq!(sin_el_sistema("reiniciar", vec![], &datos, Idioma::Es).despues.as_deref(), Some("reiniciar"));
    assert_eq!(sin_el_sistema("reiniciar recovery", vec![], &datos, Idioma::Es).despues.as_deref(), Some("recuperacion"));
    assert_eq!(sin_el_sistema("apagar", vec![], &datos, Idioma::Es).despues.as_deref(), Some("apagar"));
    let r = sin_el_sistema("reiniciar bootloader", vec![], &datos, Idioma::Es);
    assert!(r.codigo == 1 && r.despues.is_none());
    // Fuera del equipo instalado, «actualizar» no cambia nada.
    assert_eq!(sin_el_sistema("actualizar 4 00000000", b"hola".to_vec(), &datos, Idioma::Es).codigo, 1);
    // Quién atiende cada cosa.
    assert!(es_del_sistema("tocar 1 2") && es_del_sistema("captura") && !es_del_sistema("registro") && !es_del_sistema("actualizar 1 2"));
    assert!(lee_entrada("escribir a.txt") && lee_entrada("actualizar 1 2") && !lee_entrada("leer a.txt"));
}

#[test]
fn cada_orden_tiene_nombre_en_espanol_y_en_ingles() {
    use crate::directo::puerto::ordenes::{interpretar, sin_el_sistema, Idioma, AYUDA, HELP};
    // En inglés se entiende igual: por dentro queda con su nombre en español, y se anota el idioma.
    for (pedida, queda) in [
        ("status", "estado"),
        ("screenshot", "captura"),
        ("tap 600 960", "tocar 600 960"),
        ("swipe 1 2 3 4 200", "deslizar 1 2 3 4 200"),
        ("text hello world", "texto hello world"),
        ("open notes", "abrir notes"),
        ("key power", "tecla encendido"),
        ("key volup", "tecla subir"),
        ("key voldown", "tecla bajar"),
        ("read 'Documentos/a-b.txt'", "leer Documentos/a-b.txt"),
        ("reboot recovery", "reiniciar recovery"),
        ("poweroff", "apagar"),
        ("help", "ayuda"),
    ] {
        assert_eq!(interpretar(pedida), (queda.to_string(), Idioma::En), "{pedida}");
    }
    // En español queda como está; y lo que se llama igual en los dos idiomas cuenta como español.
    for pedida in ["estado", "tocar 600 960", "tecla encendido", "kernel 20", "ls Documentos", "getprop ro.product.device", "volar"] {
        assert_eq!(interpretar(pedida), (pedida.to_string(), Idioma::Es), "{pedida}");
    }
    // Se contesta en el idioma en que se pidió.
    let datos = std::env::temp_dir();
    let salida = |orden: &str| {
        let (orden, idioma) = interpretar(orden);
        let r = sin_el_sistema(&orden, vec![], &datos, idioma);
        (String::from_utf8_lossy(&[r.salida, r.errores].concat()).into_owned(), r.despues)
    };
    assert_eq!(salida("ayuda").0, AYUDA);
    assert_eq!(salida("help").0, HELP);
    assert_eq!(salida("reiniciar"), ("reiniciando…\n".to_string(), Some("reiniciar".to_string())));
    assert_eq!(salida("reboot"), ("rebooting…\n".to_string(), Some("reiniciar".to_string())));
    assert_eq!(salida("reboot recovery").1.as_deref(), Some("recuperacion"));
    assert!(salida("read ../x").0.contains("inside the data folder"));
    assert!(salida("leer ../x").0.contains("dentro de la carpeta de datos"));
    // Las dos ayudas nombran las mismas órdenes: ninguna quedó sin su par.
    for (es, en) in [("estado", "status"), ("captura", "screenshot"), ("tocar", "tap"), ("deslizar", "swipe"), ("escribir", "write"), ("actualizar", "update"), ("apagar", "poweroff"), ("movimiento", "motion"), ("wifi conectar", "wifi connect"), ("wifi probar", "wifi test"), ("medir copia", "bench copy")] {
        assert!(AYUDA.contains(es) && HELP.contains(en), "{es} / {en}");
    }
}

#[test]
fn las_ordenes_de_medicion() {
    use crate::directo::puerto::ordenes::{interpretar, sin_el_sistema, Idioma};
    let datos = std::env::temp_dir();
    let pedir = |orden: &str| {
        let (orden, idioma) = interpretar(orden);
        sin_el_sistema(&orden, vec![], &datos, idioma)
    };
    // «ver» entrega lo que el kernel cuenta de sí mismo, y nada más: ni otros archivos ni «..».
    let r = pedir("ver /proc/uptime");
    assert_eq!(r.codigo, 0);
    assert!(String::from_utf8_lossy(&r.salida).split_whitespace().next().is_some_and(|t| t.parse::<f64>().is_ok()));
    for orden in ["ver /etc/passwd", "ver /proc/../etc/passwd", "ver proc/uptime", "ver", "show /etc/hostname"] {
        assert_eq!(pedir(orden).codigo, 1, "{orden}");
    }
    assert_eq!(pedir("show /proc/uptime").codigo, 0);
    // «procesos» parte con la cuenta; este mismo programa de pruebas está entre ellos.
    let texto = String::from_utf8(pedir("procesos").salida).unwrap();
    let cuenta: u32 = texto.split_whitespace().next().unwrap().parse().unwrap();
    assert!(cuenta >= 1 && texto.lines().next().unwrap().contains("programas"), "{texto}");
    assert!(String::from_utf8(pedir("processes").salida).unwrap().lines().next().unwrap().contains("programs"));
    // «medir» dibuja de verdad, sin pantalla, y dice cuánto tardó cada fotograma.
    let texto = String::from_utf8(pedir("medir 2").salida).unwrap();
    assert!(texto.starts_with("2 fotogramas de 1200×1920 · ") && texto.contains("ms por fotograma (decidir"), "{texto}");
    assert_eq!(interpretar("bench 5"), ("medir 5".to_string(), Idioma::En));
    // La suma de un archivo se calcula por trozos (un archivo grande no cabe en la memoria) y
    // da lo mismo que la suma de siempre.
    let grande: Vec<u8> = (0..2_500_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    let ruta = std::env::temp_dir().join(format!("oxido-suma-{}", std::process::id()));
    std::fs::write(&ruta, &grande).unwrap();
    assert_eq!(crate::directo::puerto::ordenes::suma_de_archivo(&ruta).unwrap(), (2_500_000, crate::directo::puerto::ordenes::crc32(&grande)));
    let _ = std::fs::remove_file(&ruta);
    assert_eq!(crate::directo::puerto::ordenes::crc32(b"123456789"), 0xcbf4_3926);
    // A quién se le muestran los archivos por USB: la orden y sus palabras, en los dos idiomas.
    assert_eq!(interpretar("share always"), ("compartir siempre".to_string(), Idioma::En));
    assert_eq!(interpretar("share ask"), ("compartir preguntar".to_string(), Idioma::En));
    assert_eq!(interpretar("share closed"), ("compartir cerrado".to_string(), Idioma::En));
    assert_eq!(interpretar("compartir preguntar"), ("compartir preguntar".to_string(), Idioma::Es));
    assert!(crate::directo::puerto::ordenes::es_del_sistema("compartir siempre"));
    // «bluetooth» se dice igual en los dos idiomas: manda la palabra que sigue.
    for (pedida, queda, idioma) in [
        ("bluetooth", "bluetooth", Idioma::Es),
        ("bluetooth status", "bluetooth estado", Idioma::En),
        ("bluetooth on", "bluetooth encender", Idioma::En),
        ("bluetooth connect AB:CD:EF:12:34:56", "bluetooth conectar AB:CD:EF:12:34:56", Idioma::En),
        ("bluetooth tone 3", "bluetooth tono 3", Idioma::En),
        ("bluetooth olvidar AB:CD:EF:12:34:56", "bluetooth olvidar AB:CD:EF:12:34:56", Idioma::Es),
    ] {
        assert_eq!(interpretar(pedida), (queda.to_string(), idioma), "{pedida}");
    }
    assert!(crate::directo::puerto::ordenes::es_del_sistema("bluetooth buscar"));
    // Lo mismo «wifi».
    for (pedida, queda, idioma) in [
        ("wifi", "wifi", Idioma::Es),
        ("wifi status", "wifi estado", Idioma::En),
        ("wifi on", "wifi encender", Idioma::En),
        ("wifi connect la casa = una clave", "wifi conectar la casa = una clave", Idioma::En),
        ("wifi olvidar la casa", "wifi olvidar la casa", Idioma::Es),
    ] {
        assert_eq!(interpretar(pedida), (queda.to_string(), idioma), "{pedida}");
    }
    assert!(crate::directo::puerto::ordenes::es_del_sistema("wifi buscar"));
}

#[test]
fn bloqueado_con_pin_el_puerto_no_deja_mas_que_el_dedo() {
    use crate::directo::puerto::ordenes;
    use std::path::Path;
    // Lo que se puede: lo mismo que con el equipo en la mano.
    for si in ["", "ayuda", "estado", "captura", "tocar 1 2", "deslizar 1 2 3 4", "texto 1234", "intro", "tecla encendido", "bloquear", "dormir", "despertar", "girar", "reiniciar", "reiniciar recuperacion", "apagar"] {
        assert!(ordenes::permitida_con_pin(si), "{si}");
    }
    // Lo que no: leer, escribir, abrir o cambiar algo sin pasar por la pantalla.
    for no in [
        "registro", "kernel", "dmesg", "memoria", "procesos", "ver /proc/mounts", "medir", "abrir notas", "inicio", "atras", "desbloquear", "compartir siempre", "archivos", "ls", "leer estado.json",
        "cat estado.json", "escribir a", "borrar a", "suma a", "sonido oir", "actualizar 1 2", "bluetooth", "bluetooth conectar AB:CD:EF:12:34:56", "wifi", "wifi conectar casa = clave", "movimiento", "cualquier cosa",
    ] {
        assert!(!ordenes::permitida_con_pin(no), "{no}");
    }
    // Y ni desbloqueado se toca por aquí el archivo del PIN.
    let datos = Path::new("/datos/oxido");
    for ruta in ["bloqueo.json", "/bloqueo.json", "./bloqueo.json", "bloqueo.json.nuevo"] {
        assert!(ordenes::ruta_segura(datos, ruta).is_none(), "{ruta}");
    }
    assert!(ordenes::ruta_segura(datos, "Documentos/bloqueo.json").is_some(), "un documento que se llame igual es otra cosa");
}

#[test]
fn el_registro_del_arranque_anterior_junta_lo_que_guardo_el_kernel() {
    use crate::directo::puerto::ordenes::registro_del_arranque_anterior;
    let carpeta = std::env::temp_dir().join(format!("oxido-pstore-{}", std::process::id()));
    let suelto = std::env::temp_dir().join(format!("oxido-last-kmsg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&carpeta);
    let _ = std::fs::remove_file(&suelto);
    let fuentes = [carpeta.as_path(), suelto.as_path()];
    // Sin nada (el kernel no ofrece guardar) y con la carpeta vacía: no hay registro.
    assert!(registro_del_arranque_anterior(&fuentes).is_err());
    std::fs::create_dir_all(&carpeta).unwrap();
    std::fs::write(&suelto, b"").unwrap();
    assert_eq!(registro_del_arranque_anterior(&fuentes).unwrap_err(), "el kernel no guardó nada del arranque anterior");
    // Con archivos: van todos, los de la carpeta en orden y después el suelto, cada uno con su
    // nombre; lo que no es texto no estorba.
    std::fs::write(carpeta.join("dmesg-ramoops-0"), b"Kernel panic - not syncing\n").unwrap();
    std::fs::write(carpeta.join("console-ramoops-0"), b"ultima linea \xff\n").unwrap();
    std::fs::write(&suelto, b"registro entero\n").unwrap();
    let texto = registro_del_arranque_anterior(&fuentes).unwrap();
    let donde = |que: &str| texto.find(que).unwrap_or_else(|| panic!("falta «{que}» en {texto}"));
    let (consola, caida, entero) = (donde("=== console-ramoops-0 (15 bytes) ==="), donde("=== dmesg-ramoops-0 (27 bytes) ==="), donde(&format!("=== {} (16 bytes) ===", suelto.file_name().unwrap().to_string_lossy())));
    assert!(consola < caida && caida < entero && texto.contains("ultima linea") && texto.ends_with("registro entero\n\n"), "{texto}");
    let _ = std::fs::remove_dir_all(&carpeta);
    let _ = std::fs::remove_file(&suelto);
}
