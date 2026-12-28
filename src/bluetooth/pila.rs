//! Las conexiones: buscar, llamar, emparejar, cifrar y abrir canales (HCI y L2CAP).
//!
//! No toca el chip ni mira el reloj. Se le pasa cada paquete que llega con la hora
//! (`recibir`), se le da cuerda cada tanto (`pulso`) y deja en `tomar` lo que hay que mandar.
//!
//! El camino de una conexión con un audífono, siempre en este orden:
//!
//! 1. Llamar (o contestar, si es uno ya emparejado).
//! 2. Autenticar: con la clave guardada, o emparejando si la persona lo pidió.
//! 3. Cifrar, y revisar que la clave usada no sea corta: hay un ataque conocido (KNOB) que
//!    consiste en convencer a los dos de usar una de un byte.
//! 4. Recién ahí, los canales: primero el de la música, después el de los botones.

use super::avdtp::{self, Estado, Sesion};
use super::hci::*;
use super::mando::Mando;
use super::sbc::Codificador;
use super::{sdp, Aparato, Boton, Direccion, Encendido, Enlace, Guardado, Pedido, Pregunta, Tubo, Vista};
use std::collections::VecDeque;
use std::sync::Arc;

/// Cómo se presenta este equipo.
const MI_NOMBRE: &str = "Óxido OS";
/// Computador tipo tableta, que entrega sonido.
const MI_CLASE: u32 = 0x28_011C;
/// Lo más largo que se acepta por un canal: cabe en un solo paquete de casi cualquier chip.
const MI_TOPE: u16 = 1000;

const PUERTA_FICHA: u16 = 0x0001;
const PUERTA_MANDO: u16 = 0x0017;
const PUERTA_SONIDO: u16 = 0x0019;

/// La clave más corta que se acepta, en bytes (la mínima de la especificación desde 2019).
const CLAVE_MINIMA: u8 = 7;
/// Cuánta música se manda por adelantado, en segundos: lo que aguanta un tropiezo de la radio.
const ADELANTO: f64 = 0.08;
/// Cuánto silencio va antes de la música cuando el audífono estaba en reposo, en segundos. Muchos
/// parlantes tardan en despertar y se tragan lo primero que les llega: uno de verdad, medido con el
/// micrófono de la tablet, perdía entre 0,5 y 0,8 segundos del comienzo de cada canción.
const DESPERTAR: f64 = 0.8;

const NO_EMPAREJO: &str = "no se completó el emparejamiento. Ponlo en modo de emparejar y prueba de nuevo";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paso {
    Llamando,
    Autenticando,
    Cifrando,
    MirandoClave,
    Lista,
    /// Ya se mandó colgar.
    Colgando,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Uso {
    Ficha,
    /// La conversación sobre el sonido.
    Senas,
    Musica,
    Mando,
}

struct Canal {
    mio: u16,
    /// 0 mientras el otro no conteste.
    suyo: u16,
    uso: Uso,
    /// Lo abrimos nosotros.
    nuestro: bool,
    /// Los dos acuerdos que hacen falta para usarlo: el nuestro y el suyo.
    acuerdos: (bool, bool),
    tope: u16,
    desde: f64,
    /// El otro abrió uno igual al mismo tiempo: este se cierra apenas conteste.
    sobra: bool,
}

impl Canal {
    fn abierto(&self) -> bool {
        self.acuerdos == (true, true)
    }
}

struct Conexion {
    direccion: Direccion,
    manija: Option<u16>,
    paso: Paso,
    /// La partimos nosotros.
    nuestra: bool,
    /// La persona pidió emparejar con este aparato.
    emparejar: bool,
    /// Un intento que nadie pidió (al encender): si no resulta, no se dice nada.
    callada: bool,
    clase: u32,
    limite: f64,
    cifrada: bool,
    clave_nueva: Option<([u8; 16], u8)>,
    /// Trajo una clave de prueba, de las que cualquiera conoce.
    clave_de_prueba: bool,
    /// Qué tiene para emparejar (pantalla, teclado…) y si exige que la persona compare.
    capacidades: u8,
    exige_comparar: bool,
    a_medias: Vec<u8>,
    canales: Vec<Canal>,
    /// Pedidos de canal que llegaron antes de cifrar: (identificador, puerta, su número).
    retenidos: Vec<(u8, u16, u16)>,
    numero: u8,
    sesion: Option<Sesion>,
    codificador: Option<Codificador>,
    mando: Mando,
    /// Cuándo tomar la iniciativa, si el otro no la toma.
    /// Cuántos cuadros de silencio faltan antes de la música, para que despierte.
    por_despertar: usize,
    empezar_a: Option<f64>,
    autenticar_a: Option<f64>,
    mando_a: Option<f64>,
    /// Paquetes que el chip tiene sin confirmar.
    en_el_aire: usize,
    // La música: número y momento del paquete siguiente, y cuánta va desde cuándo.
    paquete: u16,
    momento: u32,
    partio: f64,
    van: u64,
    ultima_musica: f64,
}

impl Conexion {
    fn nueva(direccion: Direccion, clase: u32, nuestra: bool, ahora: f64) -> Self {
        Conexion {
            direccion,
            manija: None,
            paso: Paso::Llamando,
            nuestra,
            emparejar: false,
            callada: false,
            clase,
            limite: ahora + 20.0,
            cifrada: false,
            clave_nueva: None,
            clave_de_prueba: false,
            capacidades: 3,
            exige_comparar: false,
            a_medias: Vec::new(),
            canales: Vec::new(),
            retenidos: Vec::new(),
            numero: 0,
            sesion: None,
            codificador: None,
            mando: Mando::default(),
            por_despertar: 0,
            empezar_a: None,
            autenticar_a: None,
            mando_a: None,
            en_el_aire: 0,
            paquete: 0,
            momento: 0,
            partio: 0.0,
            van: 0,
            ultima_musica: 0.0,
        }
    }

    fn canal(&self, uso: Uso) -> Option<&Canal> {
        self.canales.iter().find(|c| c.uso == uso && !c.sobra)
    }

    fn enlace(&self) -> Enlace {
        match self.paso {
            Paso::Lista if self.canal(Uso::Musica).is_some_and(Canal::abierto) => Enlace::Sonido,
            // Mientras se conversa el sonido, para la persona todavía se está conectando.
            Paso::Lista if self.empezar_a.is_some() || self.sesion.as_ref().is_some_and(|s| s.estado != Estado::Fallido) => Enlace::Conectando,
            Paso::Lista => Enlace::Conectado,
            Paso::Colgando => Enlace::Suelto,
            _ => Enlace::Conectando,
        }
    }
}

/// Un aparato que apareció al buscar.
struct Hallado {
    direccion: Direccion,
    nombre: Option<String>,
    clase: u32,
    /// Cómo escucha las llamadas y a qué hora va su reloj: ayuda a que conteste antes.
    escucha: u8,
    reloj: u16,
    sin_nombre: bool,
}

pub struct Pila {
    por_mandar: Vec<Vec<u8>>,
    ordenes: VecDeque<Vec<u8>>,
    /// La orden que espera respuesta, y hasta cuándo. Va una a la vez.
    en_curso: Option<(u16, f64)>,
    /// El chip dijo que puede recibir otra.
    turno: bool,
    lista: bool,
    rota: Option<String>,
    // Los datos salen de a paquetes de este largo, y solo tantos a la vez.
    tope_de_datos: usize,
    libres: usize,
    datos: VecDeque<(u16, Vec<u8>)>,
    conexiones: Vec<Conexion>,
    hallados: Vec<Hallado>,
    buscando: bool,
    pidiendo_nombre: Option<Direccion>,
    pub guardados: Vec<Guardado>,
    /// La lista de emparejados cambió: hay que escribirla.
    pub guardar: bool,
    avisos: Vec<(Direccion, String)>,
    pregunta: Option<Pregunta>,
    /// Volver a llamar a uno que se perdió: a quién, cuándo y cuántas van.
    volver_a: Option<(Direccion, f64, u32)>,
    tubo: Arc<Tubo>,
    sonando: bool,
    pub botones: Vec<Boton>,
    /// Lo que conviene dejar escrito en el registro del sistema.
    pub anotar: Vec<String>,
    canal_siguiente: u16,
}

fn direccion_en(d: &[u8]) -> Option<Direccion> {
    Some(Direccion(d.get(..6)?.try_into().ok()?))
}

fn clase_en(d: &[u8]) -> u32 {
    u32::from_le_bytes([d[0], d[1], d[2], 0])
}

fn u16_en(d: &[u8], en: usize) -> u16 {
    u16::from_le_bytes([d[en], d[en + 1]])
}

/// ¿Puede servir aquí? Lo que recibe sonido, y lo que no dice qué es.
fn sirve(clase: u32) -> bool {
    // (El bit 18 es «reproduce»: lo ponen los parlantes que se declaran de otra clase.)
    es_de_sonido(clase) || matches!(clase >> 8 & 0x1F, 0 | 31) || (clase & 1 << 18 != 0 && clase >> 8 & 0x1F != 2)
}

impl Pila {
    pub fn nueva(guardados: Vec<Guardado>, tubo: Arc<Tubo>, ahora: f64) -> Pila {
        let mut p = Pila {
            por_mandar: Vec::new(),
            ordenes: VecDeque::new(),
            en_curso: None,
            turno: true,
            lista: false,
            rota: None,
            tope_de_datos: 0,
            libres: 0,
            datos: VecDeque::new(),
            conexiones: Vec::new(),
            hallados: Vec::new(),
            buscando: false,
            pidiendo_nombre: None,
            guardados,
            guardar: false,
            avisos: Vec::new(),
            pregunta: None,
            volver_a: None,
            tubo,
            sonando: false,
            botones: Vec::new(),
            anotar: Vec::new(),
            canal_siguiente: 0x40,
        };
        p.ordenar(REINICIAR, &[]);
        for que in [VERSION, TAMANOS, MI_DIRECCION] {
            p.ordenar(que, &[]);
        }
        // Todos los avisos, incluidos los del emparejamiento simple.
        p.ordenar(QUE_AVISOS, &[0xFF, 0xFF, 0xFB, 0xFF, 0x07, 0xF8, 0xBF, 0x3D]);
        // Los aparatos pueden pedir cambiar de papel y descansar entre paquete y paquete.
        p.ordenar(POLITICA, &0x0005u16.to_le_bytes());
        let mut nombre = [0u8; 248];
        nombre[..MI_NOMBRE.len()].copy_from_slice(MI_NOMBRE.as_bytes());
        p.ordenar(PONER_NOMBRE, &nombre);
        p.ordenar(PONER_CLASE, &MI_CLASE.to_le_bytes()[..3]);
        p.ordenar(EMPAREJAR_SIMPLE, &[1]);
        // Que al buscar llegue también el nombre.
        p.ordenar(MODO_DE_BUSQUEDA, &[2]);
        p.ordenar(ESPERA_AL_LLAMAR, &0x2000u16.to_le_bytes());
        p.escuchar();
        p.pulso(ahora);
        p
    }

    /// Lo que hay que mandarle al chip ahora.
    pub fn tomar(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.por_mandar)
    }

    pub fn falla(&self) -> Option<&str> {
        self.rota.as_deref()
    }

    fn ordenar(&mut self, codigo: u16, datos: &[u8]) {
        self.ordenes.push_back(orden(codigo, datos));
    }

    /// Escuchar llamadas solo si hay alguien emparejado que pueda llamar. Aparecer cuando otros
    /// buscan, nunca.
    fn escuchar(&mut self) {
        let modo = if self.guardados.is_empty() { 0 } else { 2 };
        self.ordenar(ESCUCHAR, &[modo]);
    }

    fn romper(&mut self, texto: String) {
        if self.rota.is_none() {
            self.anotar.push(texto.clone());
            self.rota = Some(texto);
            self.tubo.fijar(None);
        }
    }

    fn avisar(&mut self, de: Direccion, texto: String) {
        self.avisos.retain(|(d, _)| *d != de);
        self.avisos.push((de, texto));
    }

    fn por_direccion(&self, d: Direccion) -> Option<usize> {
        self.conexiones.iter().position(|c| c.direccion == d)
    }

    fn por_manija(&self, m: u16) -> Option<usize> {
        self.conexiones.iter().position(|c| c.manija == Some(m & 0x0FFF))
    }

    fn guardado(&self, d: Direccion) -> Option<&Guardado> {
        self.guardados.iter().find(|g| g.direccion == d)
    }

    fn nombre_de(&self, d: Direccion) -> String {
        let hallado = self.hallados.iter().find(|h| h.direccion == d).and_then(|h| h.nombre.clone());
        hallado.or_else(|| self.guardado(d).map(|g| g.nombre.clone()).filter(|n| !n.is_empty())).unwrap_or_else(|| d.to_string())
    }

    /// Cómo se le llama en el registro del sistema: sin la dirección entera.
    fn rotulo(&self, d: Direccion) -> String {
        match self.nombre_de(d) {
            n if n == d.to_string() => format!("({})", d.corta()),
            n => format!("«{n}» ({})", d.corta()),
        }
    }

    // ---------- Lo que pide la persona ----------

    pub fn pedir(&mut self, pedido: Pedido, ahora: f64) {
        match pedido {
            Pedido::Buscar if !self.buscando && self.lista => {
                // Lo hallado antes se olvida, salvo lo que se esté usando.
                let en_uso: Vec<Direccion> = self.conexiones.iter().map(|c| c.direccion).collect();
                self.hallados.retain(|h| en_uso.contains(&h.direccion));
                self.avisos.clear();
                self.buscando = true;
                // Unos diez segundos, buscando a todos.
                self.ordenar(BUSCAR, &[0x33, 0x8B, 0x9E, 8, 0]);
            }
            Pedido::DejarDeBuscar => self.dejar_de_buscar(),
            Pedido::Conectar(d) => {
                self.volver_a = None;
                self.conectar(d, false, ahora);
            }
            Pedido::Desconectar(d) => {
                self.volver_a = None;
                self.colgar(d, ahora);
            }
            Pedido::Olvidar(d) => {
                self.volver_a = None;
                self.colgar(d, ahora);
                self.avisos.retain(|(a, _)| *a != d);
                if self.guardado(d).is_some() {
                    self.guardados.retain(|g| g.direccion != d);
                    self.guardar = true;
                    self.escuchar();
                }
            }
            Pedido::Contestar(si) => {
                if let Some(p) = self.pregunta.take().filter(|p| !p.escribirlo || !si) {
                    if p.escribirlo {
                        self.colgar(p.direccion, ahora);
                    } else {
                        self.ordenar(if si { CONFIRMAR } else { NO_CONFIRMAR }, &p.direccion.0);
                    }
                }
            }
            Pedido::Sonando(si) => {
                self.sonando = si;
                for i in 0..self.conexiones.len() {
                    self.conexiones[i].mando.fijar_sonando(si);
                    self.mandar_del_mando(i);
                }
            }
            Pedido::Volumen(v) => {
                for i in 0..self.conexiones.len() {
                    self.conexiones[i].mando.fijar_volumen(v);
                    self.mandar_del_mando(i);
                }
            }
            Pedido::Buscar | Pedido::Encender | Pedido::Apagar => {}
        }
        self.despachar(ahora);
    }

    fn dejar_de_buscar(&mut self) {
        if self.buscando {
            self.buscando = false;
            self.ordenar(DEJAR_DE_BUSCAR, &[]);
        }
    }

    fn conectar(&mut self, d: Direccion, callada: bool, ahora: f64) {
        if !self.lista || self.por_direccion(d).is_some() {
            return;
        }
        // Una llamada a la vez, y un solo aparato para la música.
        let otros: Vec<Direccion> = self.conexiones.iter().map(|c| c.direccion).collect();
        for o in otros {
            self.colgar(o, ahora);
        }
        self.avisos.retain(|(a, _)| *a != d);
        self.dejar_de_buscar();
        if let Some(otro) = self.pidiendo_nombre.take() {
            self.ordenar(DEJAR_EL_NOMBRE, &otro.0);
        }
        let hallado = self.hallados.iter().find(|h| h.direccion == d);
        let clase = hallado.map(|h| h.clase).or(self.guardado(d).map(|g| g.clase)).unwrap_or(0);
        let (escucha, reloj) = hallado.map(|h| (h.escucha, h.reloj | 0x8000)).unwrap_or((1, 0));
        let mut c = Conexion::nueva(d, clase, true, ahora);
        c.emparejar = self.guardado(d).is_none();
        c.callada = callada;
        self.conexiones.push(c);
        let mut datos = d.0.to_vec();
        // Cualquier tamaño de paquete, y se acepta cambiar de papel.
        datos.extend_from_slice(&0xCC18u16.to_le_bytes());
        datos.extend_from_slice(&[escucha, 0]);
        datos.extend_from_slice(&reloj.to_le_bytes());
        datos.push(1);
        self.ordenar(LLAMAR, &datos);
        self.anotar.push(format!("llamando a {}", self.rotulo(d)));
    }

    /// Termina una conexión (o una llamada que todavía no contestan).
    fn colgar(&mut self, d: Direccion, ahora: f64) {
        let Some(i) = self.por_direccion(d) else { return };
        if self.conexiones[i].paso == Paso::Colgando {
            return;
        }
        self.soltar_sonido(i);
        self.conexiones[i].paso = Paso::Colgando;
        self.conexiones[i].limite = ahora + 5.0;
        match self.conexiones[i].manija {
            // 0x13: la persona de este lado terminó la conexión.
            Some(m) => self.ordenar(COLGAR, &[m as u8, (m >> 8) as u8, 0x13]),
            None => self.ordenar(DEJAR_DE_LLAMAR, &d.0),
        }
    }

    /// Termina todo (se va a apagar): cuelga y deja de escuchar.
    pub fn soltar_todo(&mut self, ahora: f64) {
        self.volver_a = None;
        self.dejar_de_buscar();
        for d in self.conexiones.iter().map(|c| c.direccion).collect::<Vec<_>>() {
            self.colgar(d, ahora);
        }
        self.despachar(ahora);
    }

    /// ¿No queda nada en curso? (Para apagar el chip sin cortar a nadie a la mitad.)
    pub fn quieta(&self) -> bool {
        self.conexiones.is_empty() && self.en_curso.is_none() && self.ordenes.is_empty()
    }

    /// Se desistió de una conexión por algo que la persona debe saber.
    fn desistir(&mut self, i: usize, texto: String, ahora: f64) {
        let (d, callada) = (self.conexiones[i].direccion, self.conexiones[i].callada);
        self.anotar.push(format!("{}: {texto}", self.rotulo(d)));
        if !callada {
            self.avisar(d, texto);
        }
        self.colgar(d, ahora);
    }

    /// La conexión ya no existe.
    fn quitar(&mut self, i: usize) {
        self.soltar_sonido(i);
        let c = self.conexiones.remove(i);
        self.libres += c.en_el_aire;
        if let Some(m) = c.manija {
            self.datos.retain(|(de, _)| *de != m);
        }
        if self.pregunta.as_ref().is_some_and(|p| p.direccion == c.direccion) {
            self.pregunta = None;
        }
    }

    /// Por esta conexión ya no sale música.
    fn soltar_sonido(&mut self, i: usize) {
        if self.conexiones[i].codificador.take().is_some() {
            self.tubo.fijar(None);
        }
    }

    // ---------- El paso del tiempo ----------

    pub fn pulso(&mut self, ahora: f64) {
        if let Some((que, hasta)) = self.en_curso {
            if ahora > hasta {
                self.romper(format!("el chip no contestó una orden (0x{que:04x})"));
            }
        }
        if self.rota.is_some() {
            return;
        }
        for i in (0..self.conexiones.len()).rev() {
            let c = &mut self.conexiones[i];
            if c.paso != Paso::Lista && ahora > c.limite {
                if c.paso == Paso::Colgando {
                    self.quitar(i);
                } else {
                    self.desistir(i, motivo(0x22), ahora);
                }
                continue;
            }
            if c.autenticar_a.is_some_and(|t| ahora >= t) {
                c.autenticar_a = None;
                if let Some(m) = c.manija.filter(|_| c.paso == Paso::Autenticando) {
                    self.ordenar(AUTENTICAR, &m.to_le_bytes());
                }
            }
            let c = &mut self.conexiones[i];
            if c.empezar_a.is_some_and(|t| ahora >= t) {
                c.empezar_a = None;
                match c.canal(Uso::Senas).map(Canal::abierto) {
                    None => self.abrir_canal(i, Uso::Senas, ahora),
                    Some(true) => self.con_la_sesion(i, ahora, |s, t| s.empezar(t)),
                    Some(false) => {}
                }
            }
            if self.conexiones[i].mando_a.is_some_and(|t| ahora >= t) {
                self.conexiones[i].mando_a = None;
                if self.conexiones[i].canal(Uso::Mando).is_none() {
                    self.abrir_canal(i, Uso::Mando, ahora);
                }
            }
            // Un canal que no termina de abrirse.
            if let Some(k) = self.conexiones[i].canales.iter().position(|c| !c.abierto() && ahora > c.desde + 10.0) {
                self.cerrar_canal(i, k, true, ahora);
            }
            if self.conexiones[i].sesion.is_some() {
                self.con_la_sesion(i, ahora, |s, t| s.pulso(t));
            }
        }
        if let Some((d, cuando, van)) = self.volver_a.filter(|v| ahora >= v.1 && self.conexiones.is_empty()) {
            self.volver_a = (van < 3).then_some((d, cuando + 15.0 * (van + 1) as f64, van + 1));
            self.conectar(d, true, ahora);
        }
        self.pedir_un_nombre();
        self.mandar_musica(ahora);
        self.despachar(ahora);
    }

    /// Cada cuánto conviene darle cuerda, en segundos.
    pub fn paciencia(&self, ahora: f64) -> f64 {
        let suena = self.conexiones.iter().find(|c| c.codificador.is_some() && c.sesion.as_ref().is_some_and(|s| s.estado == Estado::Sonando));
        if let Some((c, forma)) = suena.and_then(|c| Some((c, c.codificador.as_ref()?.forma))) {
            // Hasta que toque mandar el paquete siguiente.
            (c.partio + c.van as f64 / forma.frecuencia as f64 - ADELANTO - ahora).clamp(0.005, 0.04)
        } else if self.sonando && self.tubo.frecuencia().is_some() {
            0.03
        } else if self.conexiones.is_empty() && !self.buscando && self.en_curso.is_none() {
            1.0
        } else {
            0.25
        }
    }

    /// Le pregunta el nombre a uno de los hallados que no lo dijo al presentarse.
    fn pedir_un_nombre(&mut self) {
        if self.buscando || self.pidiendo_nombre.is_some() || !self.lista || self.conexiones.iter().any(|c| c.paso != Paso::Lista) {
            return;
        }
        if let Some(h) = self.hallados.iter().find(|h| h.nombre.is_none() && !h.sin_nombre && sirve(h.clase)) {
            let mut datos = h.direccion.0.to_vec();
            datos.extend_from_slice(&[h.escucha, 0]);
            datos.extend_from_slice(&(h.reloj | 0x8000).to_le_bytes());
            self.pidiendo_nombre = Some(h.direccion);
            self.ordenar(PEDIR_NOMBRE, &datos);
        }
    }

    /// Pasa a `por_mandar` lo que el chip puede recibir ahora.
    fn despachar(&mut self, ahora: f64) {
        if self.en_curso.is_none() && self.turno {
            if let Some(o) = self.ordenes.pop_front() {
                let que = u16_en(&o, 1);
                self.en_curso = Some((que, ahora + if que == REINICIAR { 8.0 } else { 5.0 }));
                self.por_mandar.push(o);
            }
        }
        while self.libres > 0 {
            let Some((m, p)) = self.datos.pop_front() else { break };
            let Some(i) = self.por_manija(m) else { continue };
            self.libres -= 1;
            self.conexiones[i].en_el_aire += 1;
            self.por_mandar.push(p);
        }
    }

    // ---------- Lo que dice el chip ----------

    pub fn recibir(&mut self, p: &[u8], ahora: f64) {
        match p {
            [AVISO, que, _, datos @ ..] => self.aviso(*que, datos, ahora),
            [DATOS, a, b, _, _, datos @ ..] => {
                let cabeza = u16::from_le_bytes([*a, *b]);
                self.datos_de(cabeza & 0x0FFF, cabeza >> 12 & 3, datos, ahora);
            }
            _ => {}
        }
        self.despachar(ahora);
    }

    fn aviso(&mut self, que: u8, d: &[u8], ahora: f64) {
        // Cada aviso tiene un largo fijo mínimo; uno más corto se ignora entero.
        let minimo = match que {
            FIN_DE_BUSQUEDA | FALLA_DEL_CHIP => 1,
            HALLADO | HALLADO_CON_SENAL => 15,
            HALLADO_CON_NOMBRE => 15,
            CONECTADO => 11,
            LLAMAN => 10,
            DESCONECTADO | CIFRADO | ORDEN_EN_CURSO => 4,
            AUTENTICADO | ORDEN_CUMPLIDA => 3,
            NOMBRE | EMPAREJADO => 7,
            ENTREGADOS => 1,
            PIDEN_PIN | PIDEN_CLAVE | PIDEN_CAPACIDADES | PIDEN_CODIGO => 6,
            CLAVE_NUEVA => 23,
            SUS_CAPACIDADES => 9,
            PIDEN_CONFIRMAR | MOSTRAR_CODIGO => 10,
            _ => return,
        };
        if d.len() < minimo {
            return;
        }
        match que {
            ORDEN_CUMPLIDA => {
                self.turno = d[0] > 0;
                self.cumplida(u16_en(d, 1), &d[3..], ahora);
            }
            ORDEN_EN_CURSO => {
                self.turno = d[1] > 0;
                let que = u16_en(d, 2);
                self.respondio(que);
                if d[0] != 0 {
                    self.no_quiso(que, d[0], ahora);
                }
            }
            FALLA_DEL_CHIP => self.romper(format!("el chip avisó una falla (0x{:02x})", d[0])),
            FIN_DE_BUSQUEDA => self.buscando = false,
            HALLADO | HALLADO_CON_SENAL => {
                // (Con señal traen un byte «reservado» menos y la señal al final: el mismo largo.)
                let clase = if que == HALLADO { 9 } else { 8 };
                for t in d[1..].chunks_exact(14).take(d[0] as usize) {
                    let Some(dir) = direccion_en(t) else { return };
                    self.hallado(dir, t[6], clase_en(&t[clase..]), u16_en(t, clase + 3), None);
                }
            }
            HALLADO_CON_NOMBRE => {
                let Some(dir) = direccion_en(&d[1..]) else { return };
                let nombre = nombre_en(&d[15..]);
                self.hallado(dir, d[7], clase_en(&d[9..]), u16_en(d, 12), nombre);
            }
            NOMBRE => {
                let Some(dir) = direccion_en(&d[1..]) else { return };
                if self.pidiendo_nombre == Some(dir) {
                    self.pidiendo_nombre = None;
                }
                let nombre = if d[0] == 0 { limpio(&d[7..]) } else { None };
                if let Some(h) = self.hallados.iter_mut().find(|h| h.direccion == dir) {
                    h.sin_nombre = nombre.is_none();
                    h.nombre = nombre.clone().or(h.nombre.take());
                }
                if let (Some(n), Some(g)) = (nombre, self.guardados.iter_mut().find(|g| g.direccion == dir)) {
                    if g.nombre != n {
                        g.nombre = n;
                        self.guardar = true;
                    }
                }
            }
            LLAMAN => self.llaman(d, ahora),
            CONECTADO => self.conectado(d, ahora),
            DESCONECTADO => {
                let Some(i) = self.por_manija(u16_en(d, 1)).filter(|_| d[0] == 0) else { return };
                let c = &self.conexiones[i];
                let (dir, paso, callada) = (c.direccion, c.paso, c.callada);
                self.quitar(i);
                self.anotar.push(format!("{}: {}", self.rotulo(dir), motivo(d[3])));
                match paso {
                    // La señal se perdió estando en uso: se le vuelve a llamar un par de veces.
                    Paso::Lista if d[3] == 0x08 => self.volver_a = Some((dir, ahora + 3.0, 0)),
                    // Se fue a mitad de camino: eso hay que contarlo.
                    Paso::Autenticando | Paso::Cifrando | Paso::MirandoClave if !callada => self.avisar(dir, motivo(d[3])),
                    _ => {}
                }
            }
            AUTENTICADO => {
                let Some(i) = self.por_manija(u16_en(d, 1)) else { return };
                if self.conexiones[i].paso != Paso::Autenticando {
                    return;
                }
                if self.conexiones[i].clave_de_prueba {
                    self.desistir(i, "usa una clave de prueba, que no protege nada".into(), ahora);
                } else if d[0] == 0 {
                    self.conexiones[i].paso = Paso::Cifrando;
                    let m = u16_en(d, 1);
                    self.ordenar(CIFRAR, &[m as u8, (m >> 8) as u8, 1]);
                } else if matches!(d[0], 0x23 | 0x2A) {
                    // Los dos partieron a la vez: si el otro no termina lo suyo, se repite.
                    self.conexiones[i].autenticar_a = Some(ahora + 1.0);
                } else {
                    let texto = if self.conexiones[i].emparejar && matches!(d[0], 0x05 | 0x06 | 0x18) { NO_EMPAREJO.into() } else { motivo(d[0]) };
                    self.desistir(i, texto, ahora);
                }
            }
            CIFRADO => {
                let Some(i) = self.por_manija(u16_en(d, 1)) else { return };
                let paso = self.conexiones[i].paso;
                if matches!(paso, Paso::Colgando) {
                    return;
                }
                if d[0] != 0 || d[3] == 0 {
                    // Dejar de cifrar a mitad de camino tampoco se acepta.
                    return self.desistir(i, if d[0] != 0 { motivo(d[0]) } else { "quiso seguir sin cifrar".into() }, ahora);
                }
                if matches!(paso, Paso::Autenticando | Paso::Cifrando) {
                    self.conexiones[i].paso = Paso::MirandoClave;
                    let m = u16_en(d, 1);
                    self.ordenar(LARGO_DE_LA_CLAVE, &m.to_le_bytes());
                }
            }
            ENTREGADOS => {
                for t in d[1..].chunks_exact(4).take(d[0] as usize) {
                    if let Some(i) = self.por_manija(u16_en(t, 0)) {
                        let n = (u16_en(t, 2) as usize).min(self.conexiones[i].en_el_aire);
                        self.conexiones[i].en_el_aire -= n;
                        self.libres += n;
                    }
                }
            }
            _ => self.emparejamiento(que, d),
        }
    }

    fn hallado(&mut self, direccion: Direccion, escucha: u8, clase: u32, reloj: u16, nombre: Option<String>) {
        let hay = self.hallados.len();
        match self.hallados.iter_mut().find(|h| h.direccion == direccion) {
            Some(h) => {
                (h.escucha, h.clase, h.reloj) = (escucha, clase, reloj);
                h.nombre = nombre.or(h.nombre.take());
            }
            // (En un lugar muy concurrido no se junta una lista sin fin.)
            None if hay < 64 => self.hallados.push(Hallado { direccion, nombre, clase, escucha, reloj, sin_nombre: false }),
            None => {}
        }
    }

    /// El emparejamiento. Todo lo que no haya pedido la persona se niega.
    fn emparejamiento(&mut self, que: u8, d: &[u8]) {
        let Some(dir) = direccion_en(if que == EMPAREJADO { &d[1..] } else { d }) else { return };
        let Some(i) = self.por_direccion(dir) else {
            // De alguien con quien no hay conexión no debería llegar nada de esto.
            match que {
                PIDEN_CLAVE => self.ordenar(NO_HAY_CLAVE, &dir.0),
                PIDEN_PIN => self.ordenar(NO_HAY_PIN, &dir.0),
                PIDEN_CAPACIDADES => self.ordenar(NEGAR_CAPACIDADES, &[&dir.0[..], &[0x18]].concat()),
                PIDEN_CONFIRMAR => self.ordenar(NO_CONFIRMAR, &dir.0),
                PIDEN_CODIGO => self.ordenar(NO_HAY_CODIGO, &dir.0),
                _ => {}
            }
            return;
        };
        let emparejar = self.conexiones[i].emparejar;
        match que {
            PIDEN_CLAVE => match self.guardado(dir).map(|g| g.clave) {
                Some(clave) if !emparejar => self.ordenar(DAR_CLAVE, &[&dir.0[..], &clave].concat()),
                _ => self.ordenar(NO_HAY_CLAVE, &dir.0),
            },
            // El emparejamiento antiguo: los audífonos sin teclas usan todos «0000».
            PIDEN_PIN if emparejar => {
                let mut datos = dir.0.to_vec();
                datos.push(4);
                datos.extend_from_slice(b"0000");
                datos.extend_from_slice(&[0; 12]);
                self.ordenar(DAR_PIN, &datos);
            }
            PIDEN_PIN => self.ordenar(NO_HAY_PIN, &dir.0),
            // Pantalla y sí/no; sin nada por otro camino; emparejar para siempre.
            PIDEN_CAPACIDADES if emparejar => self.ordenar(DAR_CAPACIDADES, &[&dir.0[..], &[1, 0, 4]].concat()),
            // 0x18: aquí no se está emparejando.
            PIDEN_CAPACIDADES => self.ordenar(NEGAR_CAPACIDADES, &[&dir.0[..], &[0x18]].concat()),
            SUS_CAPACIDADES => {
                self.conexiones[i].capacidades = d[6];
                self.conexiones[i].exige_comparar = d[8] & 1 != 0;
            }
            PIDEN_CONFIRMAR if emparejar => {
                let c = &self.conexiones[i];
                // Un audífono no tiene dónde mostrar el número: tocarlo en la lista fue aceptar.
                if c.capacidades == 3 || !c.exige_comparar {
                    self.ordenar(CONFIRMAR, &dir.0);
                } else {
                    let codigo = u32::from_le_bytes([d[6], d[7], d[8], d[9]]);
                    self.conexiones[i].limite += 30.0;
                    self.pregunta = Some(Pregunta { direccion: dir, nombre: self.nombre_de(dir), codigo, escribirlo: false });
                }
            }
            PIDEN_CONFIRMAR => self.ordenar(NO_CONFIRMAR, &dir.0),
            MOSTRAR_CODIGO if emparejar => {
                let codigo = u32::from_le_bytes([d[6], d[7], d[8], d[9]]);
                self.conexiones[i].limite += 30.0;
                self.pregunta = Some(Pregunta { direccion: dir, nombre: self.nombre_de(dir), codigo, escribirlo: true });
            }
            PIDEN_CODIGO => self.ordenar(NO_HAY_CODIGO, &dir.0),
            EMPAREJADO => self.pregunta = None,
            CLAVE_NUEVA => {
                let mut clave = [0u8; 16];
                clave.copy_from_slice(&d[6..22]);
                let tipo = d[22];
                // Tipo 3: una clave «de prueba», que cualquiera conoce. No se acepta.
                if tipo == 3 {
                    self.conexiones[i].clave_de_prueba = true;
                } else if self.conexiones[i].paso == Paso::Lista {
                    // El otro la renovó estando ya conectados.
                    if let Some(g) = self.guardados.iter_mut().find(|g| g.direccion == dir && tipo == 6) {
                        g.clave = clave;
                        self.guardar = true;
                    }
                } else if emparejar || (tipo == 6 && self.guardado(dir).is_some()) {
                    self.conexiones[i].clave_nueva = Some((clave, tipo));
                }
            }
            _ => {}
        }
    }

    /// La orden en curso ya tuvo respuesta.
    fn respondio(&mut self, que: u16) {
        if self.en_curso.is_some_and(|(q, _)| q == que) {
            self.en_curso = None;
        }
    }

    fn cumplida(&mut self, que: u16, d: &[u8], ahora: f64) {
        self.respondio(que);
        let estado = d.first().copied().unwrap_or(0);
        match que {
            REINICIAR | TAMANOS if estado != 0 => self.romper(format!("el chip no quiso partir (0x{estado:02x})")),
            TAMANOS if d.len() >= 8 => {
                self.tope_de_datos = (u16_en(d, 1) as usize).max(27);
                self.libres = u16_en(d, 4) as usize;
            }
            VERSION if d.len() >= 9 => self.anotar.push(format!("chip con HCI {}, fabricante {}", d[1], u16_en(d, 5))),
            // La última de la partida.
            ESCUCHAR if !self.lista => {
                if self.tope_de_datos == 0 || self.libres == 0 {
                    return self.romper("el chip no dijo cuántos datos recibe".into());
                }
                self.lista = true;
                self.anotar.push("listo".into());
                // El último que se usó, si está cerca, vuelve solo.
                if let Some(g) = self.guardados.first() {
                    let d = g.direccion;
                    self.conectar(d, true, ahora);
                }
            }
            LARGO_DE_LA_CLAVE if d.len() >= 3 => {
                let Some(i) = self.por_manija(u16_en(d, 1)).filter(|i| self.conexiones[*i].paso == Paso::MirandoClave) else { return };
                match (estado, d.get(3)) {
                    (0, Some(n)) if *n >= CLAVE_MINIMA => self.lista_para_usar(i, ahora),
                    // 0x01: el chip no conoce la pregunta (son los muy antiguos).
                    (1, _) => self.lista_para_usar(i, ahora),
                    (0, n) => {
                        let n = n.copied().unwrap_or(0);
                        self.desistir(i, format!("usa una clave demasiado corta para ser segura ({n} bytes)"), ahora);
                    }
                    _ => self.desistir(i, motivo(estado), ahora),
                }
            }
            LARGO_DE_LA_CLAVE => {
                // Sin saber el largo no se sigue.
                if let Some(i) = self.conexiones.iter().position(|c| c.paso == Paso::MirandoClave) {
                    self.desistir(i, motivo(estado), ahora);
                }
            }
            _ => {}
        }
    }

    /// El chip no aceptó empezar una orden de las largas.
    fn no_quiso(&mut self, que: u16, codigo: u8, ahora: f64) {
        match que {
            BUSCAR => self.buscando = false,
            PEDIR_NOMBRE => {
                if let Some(h) = self.pidiendo_nombre.take().and_then(|d| self.hallados.iter_mut().find(|h| h.direccion == d)) {
                    h.sin_nombre = true;
                }
            }
            LLAMAR => {
                if let Some(i) = self.conexiones.iter().position(|c| c.manija.is_none() && c.nuestra) {
                    let (d, callada) = (self.conexiones[i].direccion, self.conexiones[i].callada);
                    self.quitar(i);
                    if !callada {
                        self.avisar(d, motivo(codigo));
                    }
                }
            }
            AUTENTICAR | CIFRAR => {
                let espera = if que == AUTENTICAR { Paso::Autenticando } else { Paso::Cifrando };
                if let Some(i) = self.conexiones.iter().position(|c| c.paso == espera) {
                    self.desistir(i, motivo(codigo), ahora);
                }
            }
            _ => {}
        }
    }

    /// Un aparato llama a esta tablet.
    fn llaman(&mut self, d: &[u8], ahora: f64) {
        let Some(dir) = direccion_en(d) else { return };
        let conocido = self.guardado(dir).is_some();
        let hay_otro = self.conexiones.iter().any(|c| c.direccion != dir);
        // Tipo 1: datos. (Los otros son voz.)
        if d[9] != 1 || !conocido || hay_otro {
            // 0x0F: a esa dirección no se le contesta; 0x0D: no hay lugar.
            let por = if d[9] == 1 && !conocido { 0x0F } else { 0x0D };
            return self.ordenar(RECHAZAR_LLAMADA, &[&dir.0[..], &[por]].concat());
        }
        if self.por_direccion(dir).is_none() {
            self.volver_a = None;
            self.conexiones.push(Conexion::nueva(dir, clase_en(&d[6..]), false, ahora));
        }
        // 0: contestar tomando el mando del ritmo, que es lo que conviene a quien manda música.
        self.ordenar(ACEPTAR_LLAMADA, &[&dir.0[..], &[0]].concat());
    }

    fn conectado(&mut self, d: &[u8], ahora: f64) {
        let Some(dir) = direccion_en(&d[3..]) else { return };
        if d[9] != 1 {
            return;
        }
        let manija = u16_en(d, 1) & 0x0FFF;
        let Some(i) = self.por_direccion(dir) else {
            // Nadie la pidió: se corta.
            if d[0] == 0 {
                self.ordenar(COLGAR, &[manija as u8, (manija >> 8) as u8, 0x13]);
            }
            return;
        };
        if d[0] != 0 {
            let (callada, paso) = (self.conexiones[i].callada, self.conexiones[i].paso);
            self.quitar(i);
            if !callada && paso != Paso::Colgando {
                self.anotar.push(format!("{}: {}", self.rotulo(dir), motivo(d[0])));
                self.avisar(dir, motivo(d[0]));
            }
            return;
        }
        self.conexiones[i].manija = Some(manija);
        if self.conexiones[i].paso == Paso::Colgando {
            // Contestó justo cuando ya se había desistido.
            return self.ordenar(COLGAR, &[manija as u8, (manija >> 8) as u8, 0x13]);
        }
        self.volver_a = None;
        self.conexiones[i].paso = Paso::Autenticando;
        self.conexiones[i].limite = ahora + 25.0;
        self.ordenar(AUTENTICAR, &manija.to_le_bytes());
    }

    /// Autenticada y cifrada: ya se pueden abrir canales.
    fn lista_para_usar(&mut self, i: usize, ahora: f64) {
        let nombre = self.nombre_de(self.conexiones[i].direccion);
        let c = &mut self.conexiones[i];
        (c.paso, c.cifrada, c.callada) = (Paso::Lista, true, false);
        let (dir, clase, nuestra) = (c.direccion, c.clase, c.nuestra);
        // Lo recién emparejado se guarda, y el que se usa pasa al primer lugar.
        if let Some((clave, tipo)) = c.clave_nueva.take() {
            c.emparejar = false;
            let antes = self.guardados.iter().find(|g| g.direccion == dir).map(|g| g.tipo_de_clave);
            self.guardados.retain(|g| g.direccion != dir);
            let sin_nombre = nombre == dir.to_string();
            self.guardados.insert(0, Guardado { direccion: dir, nombre: if sin_nombre { String::new() } else { nombre.clone() }, clase, clave, tipo_de_clave: if tipo == 6 { antes.unwrap_or(0) } else { tipo } });
            self.guardar = true;
            self.escuchar();
        } else if let Some(j) = self.guardados.iter().position(|g| g.direccion == dir).filter(|j| *j > 0) {
            let g = self.guardados.remove(j);
            self.guardados.insert(0, g);
            self.guardar = true;
        }
        self.anotar.push(format!("conectado a {}", self.rotulo(dir)));
        for (id, puerta, suyo) in std::mem::take(&mut self.conexiones[i].retenidos) {
            self.piden_canal(i, id, puerta, suyo, ahora);
        }
        // Si llamamos nosotros, partimos nosotros. Si llamó el audífono, se le da un momento:
        // varios quieren llevar ellos la conversación.
        self.conexiones[i].empezar_a = Some(if nuestra { ahora } else { ahora + 1.5 });
    }

    // ---------- Los canales (L2CAP) ----------

    /// Un pedazo de datos: el principio de un mensaje o su continuación.
    fn datos_de(&mut self, manija: u16, parte: u16, d: &[u8], ahora: f64) {
        let Some(i) = self.por_manija(manija) else { return };
        let c = &mut self.conexiones[i];
        if parte == 1 {
            if c.a_medias.is_empty() {
                return;
            }
        } else {
            c.a_medias.clear();
        }
        c.a_medias.extend_from_slice(d);
        if c.a_medias.len() < 4 {
            return;
        }
        let largo = u16_en(&c.a_medias, 0) as usize + 4;
        if largo > 4096 {
            c.a_medias.clear();
        } else if c.a_medias.len() >= largo {
            let mut m = std::mem::take(&mut c.a_medias);
            m.truncate(largo);
            self.mensaje(i, u16_en(&m, 2), &m[4..], ahora);
        }
    }

    fn mandar(&mut self, i: usize, canal: u16, cuerpo: &[u8]) {
        let Some(manija) = self.conexiones[i].manija else { return };
        let mut m = (cuerpo.len() as u16).to_le_bytes().to_vec();
        m.extend_from_slice(&canal.to_le_bytes());
        m.extend_from_slice(cuerpo);
        for (n, t) in m.chunks(self.tope_de_datos.max(27)).enumerate() {
            // 2: aquí parte un mensaje; 1: aquí sigue.
            let cabeza = manija | if n == 0 { 2 } else { 1 } << 12;
            let mut p = vec![DATOS, cabeza as u8, (cabeza >> 8) as u8, t.len() as u8, (t.len() >> 8) as u8];
            p.extend_from_slice(t);
            self.datos.push_back((manija, p));
        }
    }

    /// Un mensaje del canal 1, donde se habla de los canales.
    fn sena(&mut self, i: usize, codigo: u8, id: u8, d: &[u8]) {
        let mut m = vec![codigo, id, d.len() as u8, (d.len() >> 8) as u8];
        m.extend_from_slice(d);
        self.mandar(i, 1, &m);
    }

    fn sena_nueva(&mut self, i: usize, codigo: u8, d: &[u8]) -> u8 {
        let c = &mut self.conexiones[i];
        c.numero = if c.numero == 255 { 1 } else { c.numero + 1 };
        let id = c.numero;
        self.sena(i, codigo, id, d);
        id
    }

    fn canal_nuevo(&mut self, i: usize, uso: Uso, suyo: u16, nuestro: bool, ahora: f64) -> u16 {
        let usados: Vec<u16> = self.conexiones.iter().flat_map(|c| c.canales.iter().map(|k| k.mio)).collect();
        while usados.contains(&self.canal_siguiente) || self.canal_siguiente < 0x40 {
            self.canal_siguiente = self.canal_siguiente.wrapping_add(1).max(0x40);
        }
        let mio = self.canal_siguiente;
        self.canal_siguiente = self.canal_siguiente.wrapping_add(1).max(0x40);
        // (672 es lo que vale el tope mientras no se diga otra cosa.)
        self.conexiones[i].canales.push(Canal { mio, suyo, uso, nuestro, acuerdos: (false, false), tope: 672, desde: ahora, sobra: false });
        mio
    }

    fn abrir_canal(&mut self, i: usize, uso: Uso, ahora: f64) {
        let puerta = match uso {
            Uso::Ficha => PUERTA_FICHA,
            Uso::Senas | Uso::Musica => PUERTA_SONIDO,
            Uso::Mando => PUERTA_MANDO,
        };
        let mio = self.canal_nuevo(i, uso, 0, true, ahora);
        self.sena_nueva(i, 2, &[puerta.to_le_bytes(), mio.to_le_bytes()].concat());
    }

    /// Propone cómo usar el canal: solo el tope de lo que se recibe.
    fn proponer(&mut self, i: usize, suyo: u16) {
        self.sena_nueva(i, 4, &[&suyo.to_le_bytes()[..], &[0, 0, 1, 2], &MI_TOPE.to_le_bytes()].concat());
    }

    fn cerrar_canal(&mut self, i: usize, k: usize, avisar: bool, ahora: f64) {
        let canal = self.conexiones[i].canales.remove(k);
        if avisar && canal.suyo != 0 {
            self.sena_nueva(i, 6, &[canal.suyo.to_le_bytes(), canal.mio.to_le_bytes()].concat());
        }
        if canal.sobra {
            return;
        }
        match canal.uso {
            Uso::Musica => {
                self.soltar_sonido(i);
                if let Some(s) = self.conexiones[i].sesion.as_mut() {
                    s.canal_cerrado();
                }
            }
            Uso::Senas => {
                let habia = self.conexiones[i].sesion.take().is_some();
                if let Some(m) = self.conexiones[i].canales.iter().position(|c| c.uso == Uso::Musica) {
                    self.cerrar_canal(i, m, true, ahora);
                }
                if !habia {
                    self.sin_sonido(i);
                }
            }
            Uso::Ficha | Uso::Mando => {}
        }
    }

    /// El aparato no tiene por dónde recibir música.
    fn sin_sonido(&mut self, i: usize) {
        let d = self.conexiones[i].direccion;
        self.avisar(d, "se conectó, pero no recibe música".into());
    }

    fn piden_canal(&mut self, i: usize, id: u8, puerta: u16, suyo: u16, ahora: f64) {
        let responder = |p: &mut Pila, mio: u16, resultado: u16, estado: u16| p.sena(i, 3, id, &[mio.to_le_bytes(), suyo.to_le_bytes(), resultado.to_le_bytes(), estado.to_le_bytes()].concat());
        let uso = match puerta {
            PUERTA_FICHA => Uso::Ficha,
            // Todo lo demás espera a que la conexión esté cifrada.
            PUERTA_SONIDO | PUERTA_MANDO if self.conexiones[i].paso != Paso::Lista => {
                if self.conexiones[i].retenidos.len() < 8 {
                    self.conexiones[i].retenidos.push((id, puerta, suyo));
                }
                // 1: en camino; estado 1: falta autenticar.
                return responder(self, 0, 1, 1);
            }
            PUERTA_MANDO => Uso::Mando,
            PUERTA_SONIDO => {
                let c = &self.conexiones[i];
                let abriendo = c.sesion.as_ref().is_some_and(|s| s.estado == Estado::Abriendo);
                if c.canal(Uso::Senas).is_some_and(Canal::abierto) && abriendo { Uso::Musica } else { Uso::Senas }
            }
            // 2: esa puerta no existe.
            _ => return responder(self, 0, 2, 0),
        };
        if suyo < 0x40 || self.conexiones[i].canales.len() >= 12 {
            // 4: no hay lugar.
            return responder(self, 0, 4, 0);
        }
        // Los dos abrieron el mismo a la vez: se usa el suyo.
        if let Some(c) = self.conexiones[i].canales.iter_mut().find(|c| c.uso == uso && uso != Uso::Ficha && !c.sobra) {
            if c.abierto() || !c.nuestro {
                return responder(self, 0, 4, 0);
            }
            c.sobra = true;
        }
        let mio = self.canal_nuevo(i, uso, suyo, false, ahora);
        responder(self, mio, 0, 0);
        self.proponer(i, suyo);
    }

    fn mensaje(&mut self, i: usize, canal: u16, m: &[u8], ahora: f64) {
        if canal == 1 {
            let mut r = m;
            while let [codigo, id, a, b, resto @ ..] = r {
                let largo = u16::from_le_bytes([*a, *b]) as usize;
                if resto.len() < largo {
                    break;
                }
                self.sena_recibida(i, *codigo, *id, &resto[..largo], ahora);
                // Atenderla pudo terminar la conexión.
                r = &resto[largo..];
            }
            return;
        }
        let Some(c) = self.conexiones[i].canales.iter().find(|c| c.mio == canal && !c.sobra) else { return };
        let (uso, suyo, tope) = (c.uso, c.suyo, c.tope as usize);
        match uso {
            Uso::Ficha => {
                if let Some(r) = sdp::contestar(m, tope) {
                    self.mandar(i, suyo, &r);
                }
            }
            Uso::Senas => self.con_la_sesion(i, ahora, |s, t| s.recibir(m, t)),
            Uso::Mando => {
                self.conexiones[i].mando.recibir(m);
                let botones = std::mem::take(&mut self.conexiones[i].mando.botones);
                self.botones.extend(botones);
                self.mandar_del_mando(i);
            }
            // El parlante no manda música.
            Uso::Musica => {}
        }
    }

    fn mandar_del_mando(&mut self, i: usize) {
        let Some(suyo) = self.conexiones[i].canal(Uso::Mando).filter(|c| c.abierto()).map(|c| c.suyo) else { return };
        for m in std::mem::take(&mut self.conexiones[i].mando.por_mandar) {
            self.mandar(i, suyo, &m);
        }
    }

    fn sena_recibida(&mut self, i: usize, codigo: u8, id: u8, d: &[u8], ahora: f64) {
        let canal = |p: &Pila, mio: u16| p.conexiones[i].canales.iter().position(|c| c.mio == mio);
        match (codigo, d.len()) {
            (2, 4..) => self.piden_canal(i, id, u16_en(d, 0), u16_en(d, 2), ahora),
            (3, 8..) => {
                let (suyo, resultado) = (u16_en(d, 0), u16_en(d, 4));
                let Some(k) = canal(self, u16_en(d, 2)) else { return };
                if !self.conexiones[i].canales[k].nuestro || self.conexiones[i].canales[k].suyo != 0 {
                    return;
                }
                match resultado {
                    0 if suyo >= 0x40 => {
                        self.conexiones[i].canales[k].suyo = suyo;
                        if self.conexiones[i].canales[k].sobra {
                            return self.cerrar_canal(i, k, true, ahora);
                        }
                        self.proponer(i, suyo);
                    }
                    // En camino: ya contestará.
                    1 => self.conexiones[i].canales[k].desde = ahora,
                    _ => self.cerrar_canal(i, k, false, ahora),
                }
            }
            (4, 4..) => {
                let Some(k) = canal(self, u16_en(d, 0)) else {
                    // «Ese canal no existe.»
                    return self.sena(i, 1, id, &[2, 0, d[0], d[1], 0, 0]);
                };
                let (suyo, siguen) = (self.conexiones[i].canales[k].suyo, d[2] & 1);
                let mut r = &d[4..];
                let mut raras = Vec::new();
                let mut modo_malo = false;
                while let [tipo, largo, resto @ ..] = r {
                    let largo = *largo as usize;
                    if resto.len() < largo {
                        break;
                    }
                    match (tipo & 0x7F, largo) {
                        (1, 2) => self.conexiones[i].canales[k].tope = u16_en(resto, 0).max(48),
                        // Modo: solo el básico (0).
                        (4, 1..) => modo_malo |= resto[0] != 0,
                        (2 | 3 | 5 | 6, _) => {}
                        // Una opción desconocida, si no es un simple consejo (bit alto), se rechaza.
                        _ if tipo & 0x80 == 0 => raras.push(*tipo),
                        _ => {}
                    }
                    r = &resto[largo..];
                }
                let cabeza = |resultado: u8| [suyo as u8, (suyo >> 8) as u8, siguen, 0, resultado, 0];
                if modo_malo {
                    let mut basico = vec![4, 9, 0];
                    basico.extend_from_slice(&[0; 8]);
                    return self.sena(i, 5, id, &[&cabeza(1)[..], &basico].concat());
                }
                if !raras.is_empty() {
                    return self.sena(i, 5, id, &[&cabeza(3)[..], &raras].concat());
                }
                self.sena(i, 5, id, &cabeza(0));
                if siguen == 0 {
                    self.acordar(i, k, false, ahora);
                }
            }
            (5, 6..) => {
                let Some(k) = canal(self, u16_en(d, 0)) else { return };
                match u16_en(d, 4) {
                    0 if d[2] & 1 == 0 => self.acordar(i, k, true, ahora),
                    0 | 4 => {}
                    _ => self.cerrar_canal(i, k, true, ahora),
                }
            }
            (6, 4..) => {
                match canal(self, u16_en(d, 0)) {
                    Some(k) => {
                        self.sena(i, 7, id, &d[..4]);
                        self.cerrar_canal(i, k, false, ahora);
                    }
                    None => self.sena(i, 1, id, &[2, 0, d[0], d[1], d[2], d[3]]),
                };
            }
            // «¿Estás ahí?»
            (8, _) => self.sena(i, 9, id, &d[..d.len().min(200)]),
            (0x0A, 2..) => {
                let r: &[u8] = match u16_en(d, 0) {
                    // Funciones ampliadas: ninguna. Canales fijos: solo este.
                    2 => &[2, 0, 0, 0, 0, 0, 0, 0],
                    3 => &[3, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0],
                    _ => &[d[0], d[1], 1, 0],
                };
                self.sena(i, 0x0B, id, r);
            }
            // Respuestas a lo que no se preguntó, o que no hace falta mirar.
            (1 | 3 | 5 | 7 | 9 | 0x0B, _) => {}
            _ => self.sena(i, 1, id, &[0, 0]),
        }
    }

    /// Uno de los dos acuerdos del canal quedó listo; con los dos, se puede usar.
    fn acordar(&mut self, i: usize, k: usize, el_nuestro: bool, ahora: f64) {
        let c = &mut self.conexiones[i];
        let canal = &mut c.canales[k];
        let antes = canal.abierto();
        if el_nuestro {
            canal.acuerdos.0 = true;
        } else {
            canal.acuerdos.1 = true;
        }
        if antes || !canal.abierto() || canal.sobra {
            return;
        }
        match (canal.uso, canal.nuestro) {
            (Uso::Senas, nuestro) => {
                c.sesion.get_or_insert_default();
                if nuestro {
                    self.con_la_sesion(i, ahora, |s, t| s.empezar(t));
                } else {
                    // Si abrió él, se espera que hable él; si no, se le habla.
                    c.empezar_a = Some(ahora + 2.0);
                }
            }
            (Uso::Musica, _) => {
                c.empezar_a = None;
                c.mando_a = Some(ahora + 1.0);
                self.con_la_sesion(i, ahora, |s, _| s.canal_abierto());
                let c = &mut self.conexiones[i];
                match c.sesion.as_ref().and_then(|s| s.forma) {
                    Some(forma) => {
                        c.codificador = Some(Codificador::nuevo(forma));
                        self.tubo.fijar(Some(forma.frecuencia));
                        self.anotar.push(format!("música: SBC a {} Hz, bitpool {}{}", forma.frecuencia, forma.bitpool, if forma.conjunto { ", canales conjuntos" } else { "" }));
                    }
                    None => self.cerrar_canal(i, k, true, ahora),
                }
            }
            (Uso::Mando, _) => {
                c.mando.sonando = self.sonando;
                c.mando.abrir();
                self.mandar_del_mando(i);
            }
            (Uso::Ficha, _) => {}
        }
    }

    /// Hace algo con la conversación del sonido y despacha lo que resulte.
    fn con_la_sesion(&mut self, i: usize, ahora: f64, hacer: impl FnOnce(&mut Sesion, f64)) {
        let Some(s) = self.conexiones[i].sesion.as_mut() else { return };
        hacer(s, ahora);
        let (mensajes, abrir, falla, suena) = (std::mem::take(&mut s.por_mandar), std::mem::take(&mut s.abrir_canal), s.falla.take(), s.estado == Estado::Sonando);
        if let Some(suyo) = self.conexiones[i].canal(Uso::Senas).filter(|c| c.abierto()).map(|c| c.suyo) {
            for m in mensajes {
                self.mandar(i, suyo, &m);
            }
        }
        if abrir {
            self.abrir_canal(i, Uso::Musica, ahora);
        }
        if let Some(f) = falla {
            let d = self.conexiones[i].direccion;
            self.anotar.push(format!("{}: {f}", self.rotulo(d)));
            self.avisar(d, f);
        }
        let c = &mut self.conexiones[i];
        if suena && c.partio == 0.0 {
            (c.partio, c.van, c.ultima_musica) = (ahora, 0, ahora);
            c.por_despertar = c.codificador.as_ref().map_or(0, |k| (DESPERTAR * k.forma.frecuencia as f64) as usize);
        } else if !suena {
            c.partio = 0.0;
        }
    }

    // ---------- La música ----------

    fn mandar_musica(&mut self, ahora: f64) {
        let Some(i) = self.conexiones.iter().position(|c| c.codificador.is_some()) else { return };
        let Some(estado) = self.conexiones[i].sesion.as_ref().map(|s| s.estado) else { return };
        if estado == Estado::Listo && self.tubo.quedan() > 0 {
            return self.con_la_sesion(i, ahora, |s, t| s.partir(t));
        }
        if estado != Estado::Sonando {
            return;
        }
        let Some((suyo, tope)) = self.conexiones[i].canal(Uso::Musica).filter(|c| c.abierto()).map(|c| (c.suyo, c.tope as usize)) else { return };
        let Some(forma) = self.conexiones[i].codificador.as_ref().map(|c| c.forma) else { return };
        let tope = tope.min(self.tope_de_datos.saturating_sub(4).max(200));
        let caben = ((tope - avdtp::cabecera_de_musica(0, 0, 0).len()) / forma.largo()).clamp(1, 15);
        // Con la radio atascada no se acumula: la canción espera en el tubo.
        while self.datos.len() < 4 {
            let c = &mut self.conexiones[i];
            let adelanto = c.van as f64 / forma.frecuencia as f64 - (ahora - c.partio);
            if adelanto > ADELANTO {
                break;
            }
            if adelanto < -0.15 {
                // Hubo un hueco (una pausa, un atasco): el ritmo se cuenta desde aquí.
                (c.partio, c.van) = (ahora, 0);
            }
            let mut tramas = caben;
            let mut muestras = vec![0i16; tramas * forma.muestras() * 2];
            if c.por_despertar > 0 {
                c.por_despertar = c.por_despertar.saturating_sub(muestras.len() / 2);
            } else if !self.tubo.sacar(&mut muestras) {
                let quedan = self.tubo.quedan();
                if quedan > 0 && ahora - c.ultima_musica > 0.1 {
                    // El final de una canción no llena el paquete: se completa con silencio.
                    tramas = quedan.div_ceil(forma.muestras()).min(caben);
                    muestras.truncate(tramas * forma.muestras() * 2);
                    let hay = (quedan * 2).min(muestras.len());
                    self.tubo.sacar(&mut muestras[..hay]);
                } else {
                    if ahora - c.ultima_musica > 3.0 {
                        self.con_la_sesion(i, ahora, |s, t| s.pausar(t));
                    }
                    break;
                }
            }
            let mut paquete = avdtp::cabecera_de_musica(c.paquete, c.momento, tramas as u8).to_vec();
            if let Some(codificador) = c.codificador.as_mut() {
                for t in muestras.chunks_exact(forma.muestras() * 2) {
                    codificador.trama(t, &mut paquete);
                }
            }
            let cuadros = tramas * forma.muestras();
            c.paquete = c.paquete.wrapping_add(1);
            c.momento = c.momento.wrapping_add(cuadros as u32);
            c.van += cuadros as u64;
            c.ultima_musica = ahora;
            self.mandar(i, suyo, &paquete);
        }
    }

    // ---------- Para la pantalla ----------

    pub fn vista(&self) -> Vista {
        let enlace = |d: Direccion| self.por_direccion(d).map(|i| self.conexiones[i].enlace()).unwrap_or(Enlace::Suelto);
        let aviso = |d: Direccion| self.avisos.iter().find(|(a, _)| *a == d).map(|(_, t)| t.clone());
        let mut aparatos: Vec<Aparato> = self
            .guardados
            .iter()
            .map(|g| Aparato { direccion: g.direccion, nombre: self.nombre_de(g.direccion), clase: g.clase, guardado: true, enlace: enlace(g.direccion), aviso: aviso(g.direccion) })
            .collect();
        for h in &self.hallados {
            // Sin nombre no hay cómo reconocerlo: aparece cuando lo diga, o cuando se sepa que no.
            if sirve(h.clase) && self.guardado(h.direccion).is_none() && (h.nombre.is_some() || h.sin_nombre && es_de_sonido(h.clase)) {
                aparatos.push(Aparato { direccion: h.direccion, nombre: self.nombre_de(h.direccion), clase: h.clase, guardado: false, enlace: enlace(h.direccion), aviso: aviso(h.direccion) });
            }
        }
        Vista {
            encendido: match (&self.rota, self.lista) {
                (Some(t), _) => Encendido::Falla(t.clone()),
                (None, true) => Encendido::Listo,
                (None, false) => Encendido::Encendiendo,
            },
            buscando: self.buscando || self.pidiendo_nombre.is_some(),
            aparatos,
            pregunta: self.pregunta.clone(),
            volumen: self.conexiones.iter().find(|c| c.enlace() == Enlace::Sonido).filter(|c| c.canal(Uso::Mando).is_some_and(|k| k.abierto())).and_then(|c| c.mando.volumen),
        }
    }
}
