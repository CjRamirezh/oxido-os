//! Pruebas de la segunda pantalla (la tablet como otro monitor de un computador): lo que viaja
//! por el puerto, el hilo que decodifica (con un decodificador de mentira), la imagen en la
//! pantalla y los toques de vuelta.

use crate::directo::puerto::adb::{leer_mensaje, Atencion, Canal, Corriente, Mensaje, Respuesta, Sesion, A_CLSE, A_CNXN, A_OKAY, A_OPEN, A_WRTE, MAX_DATOS, VERSION};
use crate::directo::tactil::Fase;
use crate::directo::{Motor, Traductor};
use crate::directo::pantalla::Giro;
use crate::segunda::{medidas_del_servicio, trama, Enlace, Fabrica, Receptor, T_DEDO, T_FIN, T_MOSTRADA, T_PASO, T_SALUDO, T_VIDEO};
use crate::video::{Cuadro, Decodificador, Recogida};
use crate::{AppId, OsApp, Phase};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Un decodificador de mentira sin atraso: por cada imagen comprimida entrega una de un solo
/// tono, el que dice el byte que sigue a la marca.
struct Inmediato {
    listas: VecDeque<(u8, i64)>,
}

impl Decodificador for Inmediato {
    fn entregar(&mut self, datos: &[u8], pts: i64) -> Result<bool, String> {
        assert_eq!(datos[..4], [0, 0, 0, 1], "llega con sus marcas");
        self.listas.push_back((datos[4], pts));
        Ok(true)
    }
    fn terminar(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn recoger(&mut self, destino: &mut Cuadro, _espera: Duration) -> Result<Recogida, String> {
        let Some((tono, pts)) = self.listas.pop_front() else { return Ok(Recogida::Nada) };
        destino.preparar(320, 200, 320);
        destino.brillo.fill(tono);
        destino.color.fill(128);
        Ok(Recogida::Imagen(Some(pts)))
    }
}

fn de_mentira() -> Fabrica {
    Arc::new(|_| Ok(Box::new(Inmediato { listas: VecDeque::new() }) as Box<dyn Decodificador>))
}

fn esperar(mut que: impl FnMut() -> bool) {
    let partida = Instant::now();
    while !que() {
        assert!(partida.elapsed() < Duration::from_secs(5), "no pasó lo que se esperaba");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn video(marca: i64, tono: u8) -> Vec<u8> {
    trama(T_VIDEO, &[&marca.to_le_bytes()[..], &[0, 0, 0, 1, tono, 7, 7]].concat())
}

/// Parte en mensajes lo que la tablet le dice al computador.
fn mensajes(mut datos: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut lista = Vec::new();
    while datos.len() >= 5 {
        let largo = u32::from_le_bytes(datos[1..5].try_into().unwrap()) as usize;
        lista.push((datos[0], datos[5..5 + largo].to_vec()));
        datos = &datos[5 + largo..];
    }
    assert!(datos.is_empty(), "sobraron bytes de un mensaje a medias");
    lista
}

fn dicho(enlace: &Enlace) -> Vec<(u8, Vec<u8>)> {
    let mut todo = Vec::new();
    while let Some(parte) = enlace.por_decir(1 << 20) {
        todo.extend(parte);
    }
    mensajes(&todo)
}

fn sistema() -> OsApp {
    use std::sync::atomic::AtomicUsize;
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("datos-de-prueba").join(format!("segunda-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    let mut os = OsApp::create_in(None, dir);
    os.music.audio_off = true;
    os.phase = Phase::Desktop;
    os.segunda.fabrica = Some(de_mentira());
    os
}

#[test]
fn el_nombre_del_servicio_dice_las_medidas() {
    assert_eq!(medidas_del_servicio("pantalla:1280x800"), Some((1280, 800)));
    assert_eq!(medidas_del_servicio("pantalla:1920x1200"), Some((1920, 1200)));
    for malo in ["pantalla:", "pantalla:1280", "pantalla:0x0", "pantalla:99999x800", "pantalla:axb", "shell:pantalla", "pantalla:1280x800x3"] {
        assert_eq!(medidas_del_servicio(malo), None, "{malo}");
    }
}

#[test]
fn lo_que_llega_cortado_en_cualquier_parte_se_arma_igual() {
    let enlace = Enlace::nuevo(320, 200);
    let mut receptor = Receptor::nuevo(enlace.clone());
    let todo = [video(1000, 40), trama(T_PASO, &[]), trama(T_PASO, &25u32.to_le_bytes()), video(2000, 80), trama(b'?', b"algo que no se conoce")].concat();
    // De a tres bytes: ningún mensaje llega entero.
    for trozo in todo.chunks(3) {
        assert!(receptor.recibir(trozo));
    }
    assert_eq!(enlace.cuenta.recibidas.load(Ordering::Relaxed), 2);
    assert_eq!(enlace.cuenta.atraso_ms.load(Ordering::Relaxed), 25);
    assert!(!enlace.terminado());
    // La despedida del computador cierra el canal y termina la transmisión.
    assert!(!receptor.recibir(&trama(T_FIN, &[])));
    assert!(enlace.terminado());
    assert!(enlace.motivo().contains("dejó de transmitir"));
}

#[test]
fn un_mensaje_imposible_corta_la_transmision() {
    let enlace = Enlace::nuevo(320, 200);
    let mut receptor = Receptor::nuevo(enlace.clone());
    assert!(!receptor.recibir(&[T_VIDEO, 0xFF, 0xFF, 0xFF, 0x7F, 1, 2, 3]));
    assert!(enlace.terminado());
}

#[test]
fn si_el_canal_se_suelta_la_transmision_termina() {
    let enlace = Enlace::nuevo(320, 200);
    drop(Receptor::nuevo(enlace.clone()));
    assert!(enlace.terminado());
    assert!(!enlace.entregar(1, vec![0, 0, 0, 1, 9]));
}

#[test]
fn la_imagen_del_computador_llega_a_la_pantalla_y_se_avisa_que_se_mostro() {
    let mut os = sistema();
    let mut motor = Motor::nuevo(1920, 1200, 1.5);
    let enlace = Enlace::nuevo(320, 200);
    os.segunda.empezar(enlace.clone(), (1920, 1200), 0.0).unwrap();
    assert!(os.segunda.activa());
    // El saludo dice cómo es la pantalla de la tablet.
    assert_eq!(dicho(&enlace), vec![(T_SALUDO, b"version=1 pantalla=1920x1200".to_vec())]);
    // Antes de la primera imagen: la pantalla espera.
    motor.fotograma(&mut os, 0.1, Vec::new());
    assert!(os.segunda.fuente().is_none());
    let mut receptor = Receptor::nuevo(enlace.clone());
    assert!(receptor.recibir(&video(777, 200)));
    esperar(|| enlace.cuadro().is_some());
    // Pasado el letrero del comienzo, la imagen ocupa la pantalla entera (misma forma: 16 por 10).
    motor.fotograma(&mut os, 6.0, Vec::new());
    motor.fotograma(&mut os, 6.1, Vec::new());
    let (donde, cuadro) = os.segunda.fuente().expect("la imagen está a la vista");
    assert_eq!((donde.width(), donde.height()), (1280.0, 800.0));
    assert_eq!(cuadro.pts, 777);
    // Sin capa del equipo la pinta el dibujante: un gris claro en toda la pantalla.
    let p = motor.lienzo.px[600 * 1920 + 960].to_le_bytes();
    assert!(p[0] > 180 && p[0] == p[1] && p[1] == p[2], "el centro quedó {p:?}");
    let esquina = motor.lienzo.px[1199 * 1920 + 5].to_le_bytes();
    assert!(esquina[0] > 180, "la esquina quedó {esquina:?}");
    // Quien la muestra avisa, y eso viaja al computador una sola vez por imagen.
    os.segunda.se_mostro(777);
    os.segunda.se_mostro(777);
    assert_eq!(dicho(&enlace), vec![(T_MOSTRADA, 777i64.to_le_bytes().to_vec())]);
    // Una imagen nueva reemplaza a la anterior.
    assert!(receptor.recibir(&video(888, 30)));
    esperar(|| enlace.cuadro().is_some_and(|c| c.pts == 888));
    motor.fotograma(&mut os, 6.2, Vec::new());
    let p = motor.lienzo.px[600 * 1920 + 960].to_le_bytes();
    assert!(p[0] < 60, "el centro quedó {p:?}");
    // El computador se va: la tablet vuelve al escritorio y lo dice.
    drop(receptor);
    motor.fotograma(&mut os, 6.3, Vec::new());
    assert!(!os.segunda.activa());
    assert!(os.toast.as_ref().is_some_and(|(t, _)| t.contains("dejó de transmitir")));
    motor.fotograma(&mut os, 6.4, Vec::new());
    assert!(os.segunda.fuente().is_none());
}

#[test]
fn los_toques_viajan_al_computador_y_tres_dedos_traen_el_boton_de_salir() {
    let mut os = sistema();
    let mut motor = Motor::nuevo(1920, 1200, 1.5);
    let mut t = Traductor::nuevo((1200.0, 1920.0), Giro::Derecha, 1.5);
    let enlace = Enlace::nuevo(320, 200);
    os.segunda.empezar(enlace.clone(), (1920, 1200), 0.0).unwrap();
    let mut receptor = Receptor::nuevo(enlace.clone());
    assert!(receptor.recibir(&video(1, 100)));
    esperar(|| enlace.cuadro().is_some());
    let mut reloj = 6.0;
    motor.fotograma(&mut os, reloj, Vec::new());
    dicho(&enlace);
    let mut dedo = |os: &mut OsApp, motor: &mut Motor, reloj: &mut f64, id: u64, fase: Fase, x: f32, y: f32| {
        let mut ev = Vec::new();
        t.dedo_en(id, fase, egui::pos2(x, y), &mut ev);
        *reloj += 0.02;
        motor.fotograma(os, *reloj, ev);
    };
    let de_dedo = |m: &(u8, Vec<u8>)| -> (u8, u8, u16, u16) {
        assert_eq!(m.0, T_DEDO);
        (m.1[0], m.1[1], u16::from_le_bytes([m.1[2], m.1[3]]), u16::from_le_bytes([m.1[4], m.1[5]]))
    };
    // Un dedo que toca al centro, se mueve a la esquina de abajo a la derecha y se levanta.
    dedo(&mut os, &mut motor, &mut reloj, 5, Fase::Toca, 640.0, 400.0);
    dedo(&mut os, &mut motor, &mut reloj, 5, Fase::Mueve, 1280.0, 800.0);
    dedo(&mut os, &mut motor, &mut reloj, 5, Fase::Suelta, 1280.0, 800.0);
    let d: Vec<_> = dicho(&enlace).iter().map(de_dedo).collect();
    assert_eq!(d, vec![(0, 0, 32768, 32768), (0, 1, 65535, 65535), (0, 2, 65535, 65535)]);
    // Lo que hay debajo (el escritorio) no se enteró de nada.
    assert_eq!(os.current, None);
    // Dos dedos: cada uno con su número.
    dedo(&mut os, &mut motor, &mut reloj, 7, Fase::Toca, 0.0, 0.0);
    dedo(&mut os, &mut motor, &mut reloj, 8, Fase::Toca, 320.0, 200.0);
    let d: Vec<_> = dicho(&enlace).iter().map(de_dedo).collect();
    assert_eq!(d, vec![(0, 0, 0, 0), (1, 0, 16384, 16384)]);
    // El tercero no es para el computador: allá se levantan los otros dos, y aquí aparece el letrero.
    dedo(&mut os, &mut motor, &mut reloj, 9, Fase::Toca, 900.0, 600.0);
    let d: Vec<_> = dicho(&enlace).iter().map(de_dedo).collect();
    assert_eq!(d, vec![(0, 2, 0, 0), (1, 2, 16384, 16384)]);
    for id in [7, 8, 9] {
        dedo(&mut os, &mut motor, &mut reloj, id, Fase::Mueve, 500.0, 500.0);
        dedo(&mut os, &mut motor, &mut reloj, id, Fase::Suelta, 500.0, 500.0);
    }
    assert!(dicho(&enlace).is_empty(), "los dedos del gesto no viajan");
    assert!(os.segunda.activa());
    // Con el letrero a la vista, un toque en «Salir» termina la transmisión y se le avisa al computador.
    dedo(&mut os, &mut motor, &mut reloj, 3, Fase::Toca, 640.0 + 260.0 - 62.0, 14.0 + 28.0);
    dedo(&mut os, &mut motor, &mut reloj, 3, Fase::Suelta, 640.0 + 260.0 - 62.0, 14.0 + 28.0);
    assert!(!os.segunda.activa(), "el botón de salir cierra la segunda pantalla");
    assert!(enlace.terminado());
    assert_eq!(dicho(&enlace), vec![(T_FIN, vec![])]);
    assert!(!receptor.recibir(&video(2, 100)), "al computador se le cierra el canal");
}

#[test]
fn bloqueada_la_tablet_la_segunda_pantalla_se_cierra() {
    let mut os = sistema();
    let mut motor = Motor::nuevo(1920, 1200, 1.5);
    let enlace = Enlace::nuevo(320, 200);
    os.segunda.empezar(enlace.clone(), (1920, 1200), 0.0).unwrap();
    motor.fotograma(&mut os, 0.1, Vec::new());
    os.bloquear();
    motor.fotograma(&mut os, 0.2, Vec::new());
    assert!(!os.segunda.activa());
    assert!(enlace.terminado());
}

#[test]
fn si_el_decodificador_no_abre_la_transmision_termina_diciendo_por_que() {
    let mut os = sistema();
    os.segunda.fabrica = Some(Arc::new(|_| Err("no hay chip".to_string())));
    let enlace = Enlace::nuevo(320, 200);
    os.segunda.empezar(enlace.clone(), (1920, 1200), 0.0).unwrap();
    esperar(|| enlace.terminado());
    assert!(enlace.motivo().contains("no hay chip"));
}

// ---------- El pedido desde la tablet (la app «Segunda pantalla») ----------

/// El pedido es uno solo para todo el programa: las pruebas que lo usan van de a una.
static DE_A_UNA: Mutex<()> = Mutex::new(());

#[test]
fn abrir_la_app_le_pide_la_pantalla_al_computador_que_este_atento() {
    use crate::segunda::{atentos, error_del_pc, pedido_pendiente, Espera, T_ERROR, T_PEDIDO};
    let _turno = DE_A_UNA.lock().unwrap_or_else(|e| e.into_inner());
    let mut os = sistema();
    let mut motor = Motor::nuevo(1920, 1200, 1.5);
    // Sin puerto (el simulador) no hay a quién pedirle: abrir la app solo explica.
    os.open_app(AppId::Second);
    motor.fotograma(&mut os, 0.1, Vec::new());
    assert!(!pedido_pendiente());
    os.close_app(AppId::Second);
    // Con el puerto abierto, abrir la app es pedir. Mientras ningún computador esté atento, el pedido espera.
    os.puerto.disponible = true;
    os.puerto.permiso = crate::plataforma::PermisoUsb::Siempre;
    os.settings.pantalla_nitida = true;
    os.settings.pantalla_a_la_izquierda = true;
    assert_eq!(atentos(), 0);
    os.open_app(AppId::Second);
    motor.fotograma(&mut os, 0.2, Vec::new());
    assert!(pedido_pendiente());
    // Llega un computador a esperar: recibe el pedido, con lo que la persona eligió, una sola vez.
    let mut espera = Espera::nueva();
    assert_eq!(atentos(), 1);
    assert!(espera.recibir(&trama(T_PASO, &[])));
    assert_eq!(espera.por_enviar(), Some(trama(T_PEDIDO, b"tamano=1920x1200 lado=izquierda")));
    assert_eq!(espera.por_enviar(), None);
    assert!(!pedido_pendiente());
    // Si el computador no pudo, lo dice, y la app lo muestra; pedir de nuevo lo borra.
    let aviso = trama(T_ERROR, "no hay una salida de video libre".as_bytes());
    assert!(espera.recibir(&aviso[..7]) && espera.recibir(&aviso[7..]));
    assert_eq!(error_del_pc().as_deref(), Some("no hay una salida de video libre"));
    motor.fotograma(&mut os, 0.3, Vec::new());
    os.segunda_pedir();
    assert_eq!(error_del_pc(), None);
    assert_eq!(espera.por_enviar(), Some(trama(T_PEDIDO, b"tamano=1920x1200 lado=izquierda")));
    // Con el puerto cerrado no se pide nada.
    os.puerto.permiso = crate::plataforma::PermisoUsb::Cerrado;
    os.segunda_pedir();
    assert!(!pedido_pendiente());
    // El computador se va: ya no hay nadie atento.
    drop(espera);
    assert_eq!(atentos(), 0);
    motor.fotograma(&mut os, 0.4, Vec::new());
}

#[test]
fn un_pedido_viejo_no_convierte_la_tablet_en_pantalla_de_repente() {
    use crate::segunda::{pedir, Espera, VIGENCIA_DEL_PEDIDO};
    let _turno = DE_A_UNA.lock().unwrap_or_else(|e| e.into_inner());
    assert!(VIGENCIA_DEL_PEDIDO <= Duration::from_secs(30));
    // Un mensaje desmedido del computador cierra el canal de espera.
    let mut espera = Espera::nueva();
    assert!(!espera.recibir(&[b'E', 0xFF, 0xFF, 0xFF, 0x7F]));
    // Y un pedido se entrega a un solo computador, aunque haya dos atentos.
    let mut otra = Espera::nueva();
    pedir("tamano=1280x800 lado=derecha");
    assert!(espera.por_enviar().is_some());
    assert!(otra.por_enviar().is_none());
}

// ---------- Por el puerto ----------

/// Un cable en memoria: lo que «el PC» va a decir, y lo que el equipo contestó.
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
    fn leer(&mut self, destino: &mut [u8]) -> std::io::Result<()> {
        if self.del_pc.len() < destino.len() {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "se desenchufó el cable"));
        }
        for b in destino.iter_mut() {
            *b = self.del_pc.pop_front().unwrap();
        }
        Ok(())
    }

    fn escribir(&mut self, datos: &[u8]) -> std::io::Result<()> {
        self.al_pc.extend_from_slice(datos);
        Ok(())
    }
}

/// Lo que pasó con un canal abierto de mentira.
#[derive(Default)]
struct Anotado {
    recibido: Vec<u8>,
    por_decir: VecDeque<Vec<u8>>,
    /// Con este byte en lo recibido, el canal pide cerrarse.
    cerrar_con: Option<u8>,
    /// Lo que dice al cerrarse.
    despedida: Option<Vec<u8>>,
    soltado: bool,
}

struct DeMentira(Arc<Mutex<Anotado>>);

impl Corriente for DeMentira {
    fn recibir(&mut self, datos: &[u8]) -> bool {
        let mut a = self.0.lock().unwrap();
        a.recibido.extend_from_slice(datos);
        let cerrar = a.cerrar_con.is_some_and(|b| datos.contains(&b));
        if cerrar {
            if let Some(d) = a.despedida.take() {
                a.por_decir.push_back(d);
            }
        }
        !cerrar
    }
    fn por_enviar(&mut self, _max: usize) -> Option<Vec<u8>> {
        self.0.lock().unwrap().por_decir.pop_front()
    }
}

impl Drop for DeMentira {
    fn drop(&mut self) {
        self.0.lock().unwrap().soltado = true;
    }
}

struct Equipo {
    anotado: Arc<Mutex<Anotado>>,
    pedidos: Vec<String>,
    permite: bool,
}

impl Atencion for Equipo {
    fn senas(&self) -> (String, String, String) {
        ("oxido".into(), "prueba".into(), "prueba".into())
    }
    fn permitir(&mut self, _llave: Option<&[u8]>) -> bool {
        true
    }
    fn lee_entrada(&self, _orden: &str) -> bool {
        false
    }
    fn ejecutar(&mut self, orden: &str, _entrada: Vec<u8>) -> Respuesta {
        Respuesta::bien(format!("hecho: {orden}\n"))
    }
    fn reiniciar(&mut self, _destino: &str) -> Respuesta {
        Respuesta::bien("")
    }
    fn despues(&mut self, _que: &str) {}
    fn abrir_corriente(&mut self, nombre: &str) -> Option<Box<dyn Corriente>> {
        self.pedidos.push(nombre.to_string());
        self.permite.then(|| Box::new(DeMentira(self.anotado.clone())) as Box<dyn Corriente>)
    }
}

fn saludo() -> Mensaje {
    Mensaje::nuevo(A_CNXN, VERSION, MAX_DATOS as u32, &b"host::\0"[..])
}

fn conversar(cable: &mut Cable, equipo: &mut Equipo) -> Vec<Mensaje> {
    let mut sesion = Sesion::nueva(cable, equipo);
    let fin = sesion.atender();
    assert_eq!(fin.kind(), std::io::ErrorKind::UnexpectedEof);
    drop(sesion);
    cable.contestado()
}

fn equipo() -> Equipo {
    Equipo { anotado: Default::default(), pedidos: Vec::new(), permite: true }
}

#[test]
fn por_el_puerto_el_canal_queda_abierto_y_los_datos_van_y_vienen() {
    let mut e = equipo();
    e.anotado.lock().unwrap().por_decir.extend([b"hola".to_vec(), b"un toque".to_vec(), b"otro".to_vec()]);
    let mut cable = Cable::default();
    cable
        .dice(saludo())
        .dice(Mensaje::nuevo(A_OPEN, 7, 0, &b"pantalla:1280x800\0"[..]))
        .dice(Mensaje::nuevo(A_WRTE, 7, 1, &b"imagen 1"[..]))
        // El PC todavía no acusa el «hola»: lo siguiente de la tablet espera.
        .dice(Mensaje::nuevo(A_WRTE, 7, 1, &b"imagen 2"[..]))
        .dice(Mensaje::nuevo(A_OKAY, 7, 1, &b""[..]))
        .dice(Mensaje::nuevo(A_OKAY, 7, 1, &b""[..]))
        .dice(Mensaje::nuevo(A_CLSE, 7, 1, &b""[..]));
    let m = conversar(&mut cable, &mut e);
    assert_eq!(e.pedidos, ["pantalla:1280x800"]);
    let resumen: Vec<(u32, Vec<u8>)> = m[1..].iter().map(|m| (m.orden, m.datos.clone())).collect();
    assert_eq!(
        resumen,
        vec![
            (A_OKAY, vec![]),             // el canal quedó abierto…
            (A_WRTE, b"hola".to_vec()),   // …y la tablet habla apenas puede
            (A_OKAY, vec![]),             // acuse de «imagen 1»
            (A_OKAY, vec![]),             // acuse de «imagen 2» (sin mandar nada: falta el acuse del PC)
            (A_WRTE, b"un toque".to_vec()), // llegó el acuse: sale lo siguiente
            (A_WRTE, b"otro".to_vec()),
        ]
    );
    assert!(m[1..].iter().all(|m| m.arg1 == 7), "todo va por el canal del PC");
    let a = e.anotado.lock().unwrap();
    assert_eq!(a.recibido, b"imagen 1imagen 2");
    assert!(a.soltado, "cuando el PC cierra, el canal se suelta");
}

#[test]
fn por_el_puerto_la_tablet_tambien_puede_cerrar() {
    let mut e = equipo();
    {
        let mut a = e.anotado.lock().unwrap();
        a.cerrar_con = Some(b'!');
        a.por_decir.push_back(b"un toque".to_vec());
    }
    let mut cable = Cable::default();
    cable
        .dice(saludo())
        .dice(Mensaje::nuevo(A_OPEN, 3, 0, &b"pantalla:640x400\0"[..]))
        .dice(Mensaje::nuevo(A_WRTE, 3, 1, &b"sigue"[..]))
        .dice(Mensaje::nuevo(A_WRTE, 3, 1, &b"fin!"[..]))
        // Lo que el PC alcance a mandar después ya no tiene a quién llegarle.
        .dice(Mensaje::nuevo(A_WRTE, 3, 1, &b"tarde"[..]))
        .dice(Mensaje::nuevo(A_OPEN, 4, 0, &b"shell:estado\0"[..]));
    let m = conversar(&mut cable, &mut e);
    let resumen: Vec<(u32, Vec<u8>)> = m[1..].iter().map(|m| (m.orden, m.datos.clone())).collect();
    assert_eq!(
        resumen,
        vec![
            (A_OKAY, vec![]),               // abre
            (A_WRTE, b"un toque".to_vec()), // la tablet habla
            (A_OKAY, vec![]),               // acuse de «sigue»
            (A_OKAY, vec![]),               // acuse de «fin!»…
            (A_CLSE, vec![]),               // …y la tablet cierra el canal
            (A_OKAY, vec![]),               // las órdenes corrientes siguen andando
            (A_WRTE, b"hecho: estado\n".to_vec()),
        ]
    );
    let a = e.anotado.lock().unwrap();
    assert_eq!(a.recibido, b"siguefin!");
    assert!(a.soltado);
}

#[test]
fn por_el_puerto_la_tablet_se_despide_si_el_pc_no_le_debe_acuses() {
    let mut e = equipo();
    {
        let mut a = e.anotado.lock().unwrap();
        a.cerrar_con = Some(b'!');
        a.despedida = Some(b"adios".to_vec());
    }
    let mut cable = Cable::default();
    cable.dice(saludo()).dice(Mensaje::nuevo(A_OPEN, 3, 0, &b"pantalla:640x400\0"[..])).dice(Mensaje::nuevo(A_WRTE, 3, 1, &b"fin!"[..]));
    let m = conversar(&mut cable, &mut e);
    let resumen: Vec<(u32, Vec<u8>)> = m[1..].iter().map(|m| (m.orden, m.datos.clone())).collect();
    assert_eq!(resumen, vec![(A_OKAY, vec![]), (A_OKAY, vec![]), (A_WRTE, b"adios".to_vec()), (A_CLSE, vec![])]);
}

#[test]
fn por_el_puerto_si_el_sistema_no_la_abre_el_pc_recibe_un_no() {
    let mut e = equipo();
    e.permite = false;
    let mut cable = Cable::default();
    cable.dice(saludo()).dice(Mensaje::nuevo(A_OPEN, 9, 0, &b"pantalla:1280x800\0"[..]));
    let m = conversar(&mut cable, &mut e);
    assert_eq!((m[1].orden, m[1].arg0, m[1].arg1), (A_CLSE, 0, 9));
}

#[test]
fn un_saludo_nuevo_suelta_los_canales_abiertos() {
    let mut e = equipo();
    let mut cable = Cable::default();
    cable.dice(saludo()).dice(Mensaje::nuevo(A_OPEN, 7, 0, &b"pantalla:1280x800\0"[..])).dice(saludo()).dice(Mensaje::nuevo(A_WRTE, 7, 1, &b"de antes"[..]));
    conversar(&mut cable, &mut e);
    let a = e.anotado.lock().unwrap();
    assert!(a.soltado && a.recibido.is_empty());
}
