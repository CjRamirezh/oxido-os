//! Cómo se acuerda la música con un parlante (AVDTP) y cómo viaja.
//!
//! La conversación va por un canal de señas: se le pregunta al parlante qué salidas tiene, qué
//! entiende cada una, se le dice cómo le va a llegar el sonido y se abre. Recién ahí se abre un
//! segundo canal, el de la música. A veces la conversación la parte el parlante (cuando se
//! enciende y vuelve solo): este lado sabe contestar las mismas preguntas.

use super::sbc::Forma;

const AVERIGUAR: u8 = 1;
const QUE_ENTIENDE: u8 = 2;
const ACORDAR: u8 = 3;
const QUE_SE_ACORDO: u8 = 4;
const ABRIR: u8 = 6;
const PARTIR: u8 = 7;
const CERRAR: u8 = 8;
const PAUSAR: u8 = 9;
const ABORTAR: u8 = 10;
const QUE_ENTIENDE_TODO: u8 = 12;

const PREGUNTA: u8 = 0;
const NO_ENTIENDO: u8 = 1;
const ACEPTO: u8 = 2;
const RECHAZO: u8 = 3;

/// La única salida que ofrece este equipo: música en SBC.
const MI_SALIDA: u8 = 1;
/// El mejor sonido que recomienda la especificación.
const BITPOOL: u8 = 53;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    /// Todavía no se acuerda nada.
    Conversando,
    Acordado,
    /// Aceptado «abrir»: falta el canal de la música.
    Abriendo,
    /// Todo listo; en silencio.
    Listo,
    Partiendo,
    Sonando,
    Pausando,
    /// No hay caso.
    Fallido,
}

/// Lo que este equipo entiende, en los cuatro bytes de SBC.
const MIS_FORMAS: [u8; 4] = [0x20 | 0x10 | 0x02 | 0x01, 0xF0 | 0x04 | 0x01, 2, BITPOOL];

pub struct Sesion {
    pub estado: Estado,
    pub forma: Option<Forma>,
    etiqueta: u8,
    /// La pregunta que espera respuesta, y hasta cuándo.
    pendiente: Option<(u8, u8, f64)>,
    por_mirar: Vec<u8>,
    /// La salida del parlante que se está mirando o que se acordó.
    suya: u8,
    acordado: [u8; 4],
    /// Un mensaje que venía en varios paquetes.
    a_medias: Vec<u8>,
    /// Mensajes por mandar por el canal de señas.
    pub por_mandar: Vec<Vec<u8>>,
    /// Se aceptó «abrir» habiéndolo pedido nosotros: toca abrir el canal de la música.
    pub abrir_canal: bool,
    pub falla: Option<String>,
}

impl Default for Sesion {
    fn default() -> Self {
        Sesion { estado: Estado::Conversando, forma: None, etiqueta: 0, pendiente: None, por_mirar: Vec::new(), suya: 0, acordado: [0; 4], a_medias: Vec::new(), por_mandar: Vec::new(), abrir_canal: false, falla: None }
    }
}

/// De los cuatro bytes de SBC a cómo comprimir. `None` si pide algo que aquí no se hace.
fn forma_de(b: &[u8]) -> Option<Forma> {
    let [a, c, minimo, maximo] = *b else { return None };
    let frecuencia = match a & 0xF0 {
        0x20 => 44100,
        0x10 => 48000,
        _ => return None,
    };
    let conjunto = match a & 0x0F {
        0x01 => true,
        0x02 => false,
        _ => return None,
    };
    let bloques = match c & 0xF0 {
        0x80 => 4,
        0x40 => 8,
        0x20 => 12,
        0x10 => 16,
        _ => return None,
    };
    if c & 0x0C != 0x04 || c & 0x03 != 0x01 || minimo > maximo || maximo < 2 {
        return None;
    }
    Some(Forma { frecuencia, bloques, conjunto, bitpool: maximo.min(BITPOOL).max(minimo).max(2) })
}

/// Elige, de lo que el parlante entiende, lo mejor que este equipo sabe hacer.
fn elegir(suyo: &[u8]) -> Option<[u8; 4]> {
    let [a, c, minimo, maximo] = *suyo else { return None };
    let uno = |opciones: &[u8], hay: u8| opciones.iter().copied().find(|o| hay & o != 0);
    // La mayor parte de la música está a 44,1 kHz: así no hay que convertirla.
    let frecuencia = uno(&[0x20, 0x10], a)?;
    let canales = uno(&[0x01, 0x02], a)?;
    let bloques = uno(&[0x10, 0x20, 0x40, 0x80], c)?;
    if c & 0x04 == 0 || c & 0x01 == 0 || minimo > BITPOOL || maximo < minimo.max(2) {
        return None;
    }
    Some([frecuencia | canales, bloques | 0x04 | 0x01, minimo.max(2), maximo.min(BITPOOL)])
}

/// Busca en una lista de «servicios» lo que dice de SBC.
fn sbc_en(mut servicios: &[u8]) -> Option<&[u8]> {
    while let [categoria, largo, resto @ ..] = servicios {
        let largo = *largo as usize;
        if resto.len() < largo {
            return None;
        }
        // Categoría 7 = formato; sonido (0) en SBC (0).
        if *categoria == 7 && largo >= 6 && resto[0] >> 4 == 0 && resto[1] == 0 {
            return Some(&resto[2..6]);
        }
        servicios = &resto[largo..];
    }
    None
}

impl Sesion {
    fn preguntar(&mut self, que: u8, datos: &[u8], ahora: f64) {
        self.etiqueta = (self.etiqueta + 1) & 15;
        let mut m = vec![self.etiqueta << 4 | PREGUNTA, que];
        m.extend_from_slice(datos);
        self.por_mandar.push(m);
        self.pendiente = Some((self.etiqueta, que, ahora + 6.0));
    }

    fn contestar(&mut self, etiqueta: u8, como: u8, que: u8, datos: &[u8]) {
        let mut m = vec![etiqueta << 4 | como, que];
        m.extend_from_slice(datos);
        self.por_mandar.push(m);
    }

    fn fallar(&mut self, texto: &str) {
        self.estado = Estado::Fallido;
        self.falla = Some(texto.to_string());
    }

    /// Parte la conversación (este equipo fue el que llamó).
    pub fn empezar(&mut self, ahora: f64) {
        if self.estado == Estado::Conversando && self.pendiente.is_none() {
            self.preguntar(AVERIGUAR, &[], ahora);
        }
    }

    /// Hay música que mandar.
    pub fn partir(&mut self, ahora: f64) {
        if self.estado == Estado::Listo && self.pendiente.is_none() {
            self.estado = Estado::Partiendo;
            self.preguntar(PARTIR, &[self.suya << 2], ahora);
        }
    }

    /// Ya no hay música: el parlante puede descansar.
    pub fn pausar(&mut self, ahora: f64) {
        if self.estado == Estado::Sonando && self.pendiente.is_none() {
            self.estado = Estado::Pausando;
            self.preguntar(PAUSAR, &[self.suya << 2], ahora);
        }
    }

    /// El canal de la música quedó abierto.
    pub fn canal_abierto(&mut self) {
        if matches!(self.estado, Estado::Abriendo | Estado::Acordado) {
            self.estado = Estado::Listo;
        }
    }

    /// El canal de la música se cerró.
    pub fn canal_cerrado(&mut self) {
        if self.estado != Estado::Fallido {
            self.estado = Estado::Conversando;
            self.forma = None;
        }
    }

    pub fn pulso(&mut self, ahora: f64) {
        if self.pendiente.is_some_and(|(_, _, hasta)| ahora > hasta) {
            self.pendiente = None;
            self.fallar("no contestó cómo recibir el sonido");
        }
    }

    /// Pregunta por la salida siguiente que falte mirar.
    fn mirar_otra(&mut self, ahora: f64) {
        match self.por_mirar.pop() {
            Some(s) => {
                self.suya = s;
                self.preguntar(QUE_ENTIENDE, &[s << 2], ahora);
            }
            None => self.fallar("no tiene una salida de sonido que esta tablet entienda"),
        }
    }

    /// Un mensaje del canal de señas.
    pub fn recibir(&mut self, m: &[u8], ahora: f64) {
        // Tipo de paquete: 0 entero, 1 principio, 2 siguiente, 3 final.
        let Some(&cabeza) = m.first() else { return };
        match cabeza >> 2 & 3 {
            0 => {
                let m = m.to_vec();
                self.a_medias.clear();
                self.entero(&m, ahora);
            }
            1 if m.len() >= 3 => {
                self.a_medias = vec![cabeza & 0xF3, m[2]];
                self.a_medias.extend_from_slice(&m[3..]);
            }
            t @ (2 | 3) if !self.a_medias.is_empty() && self.a_medias.len() < 4096 => {
                self.a_medias.extend_from_slice(&m[1..]);
                if t == 3 {
                    let m = std::mem::take(&mut self.a_medias);
                    self.entero(&m, ahora);
                }
            }
            _ => {}
        }
    }

    fn entero(&mut self, m: &[u8], ahora: f64) {
        let [cabeza, que, datos @ ..] = m else { return };
        let (etiqueta, como, que) = (cabeza >> 4, cabeza & 3, que & 0x3F);
        if como == PREGUNTA {
            self.pregunta(etiqueta, que, datos);
            return;
        }
        // Una respuesta solo vale si se estaba esperando.
        if self.pendiente.is_none_or(|(e, q, _)| (e, q) != (etiqueta, que)) {
            return;
        }
        self.pendiente = None;
        let acepto = como == ACEPTO;
        match que {
            AVERIGUAR if acepto => {
                // Dos bytes por salida: su número y si está ocupada; qué es (0 = sonido) y si recibe.
                self.por_mirar = datos.chunks_exact(2).filter(|s| s[0] & 2 == 0 && s[1] >> 4 == 0 && s[1] & 8 != 0).map(|s| s[0] >> 2).rev().collect();
                self.mirar_otra(ahora);
            }
            QUE_ENTIENDE => match sbc_en(datos).filter(|_| acepto).and_then(elegir) {
                Some(formas) => {
                    self.acordado = formas;
                    let mut d = vec![self.suya << 2, MI_SALIDA << 2, 1, 0, 7, 6, 0, 0];
                    d.extend_from_slice(&formas);
                    self.preguntar(ACORDAR, &d, ahora);
                }
                None => self.mirar_otra(ahora),
            },
            ACORDAR if acepto => {
                self.forma = forma_de(&self.acordado);
                self.estado = Estado::Acordado;
                self.preguntar(ABRIR, &[self.suya << 2], ahora);
            }
            ABRIR if acepto => {
                self.estado = Estado::Abriendo;
                self.abrir_canal = true;
            }
            PARTIR if self.estado == Estado::Partiendo => self.estado = if acepto { Estado::Sonando } else { Estado::Listo },
            PAUSAR if self.estado == Estado::Pausando => self.estado = Estado::Listo,
            PARTIR | PAUSAR => {}
            _ => self.fallar("no aceptó el sonido de esta tablet"),
        }
    }

    /// El parlante pregunta.
    fn pregunta(&mut self, e: u8, que: u8, datos: &[u8]) {
        // Casi todas nombran una salida nuestra, y hay una sola.
        let para_mi = datos.first().is_some_and(|b| b >> 2 == MI_SALIDA);
        let libre = self.estado == Estado::Conversando;
        match que {
            AVERIGUAR => self.contestar(e, ACEPTO, que, &[MI_SALIDA << 2 | if libre { 0 } else { 2 }, 0]),
            QUE_ENTIENDE | QUE_ENTIENDE_TODO if para_mi => {
                let mut d = vec![1, 0, 7, 6, 0, 0];
                d.extend_from_slice(&MIS_FORMAS);
                self.contestar(e, ACEPTO, que, &d);
            }
            ACORDAR if datos.len() >= 2 && para_mi => {
                if !libre {
                    // 0x13: esa salida está ocupada.
                    return self.contestar(e, RECHAZO, que, &[0, 0x13]);
                }
                match sbc_en(&datos[2..]).and_then(|f| Some((forma_de(f)?, f))) {
                    Some((forma, f)) => {
                        self.acordado.copy_from_slice(f);
                        (self.forma, self.suya, self.estado) = (Some(forma), datos[1] >> 2, Estado::Acordado);
                        // Ya partió el otro: lo que estuviéramos preguntando no importa.
                        self.pendiente = None;
                        self.contestar(e, ACEPTO, que, &[]);
                    }
                    // 0x29: formato que no se hace aquí.
                    None => self.contestar(e, RECHAZO, que, &[7, 0x29]),
                }
            }
            QUE_SE_ACORDO if para_mi && self.forma.is_some() => {
                let mut d = vec![1, 0, 7, 6, 0, 0];
                d.extend_from_slice(&self.acordado);
                self.contestar(e, ACEPTO, que, &d);
            }
            ABRIR if para_mi && self.estado == Estado::Acordado => {
                self.estado = Estado::Abriendo;
                self.contestar(e, ACEPTO, que, &[]);
            }
            PARTIR if para_mi && matches!(self.estado, Estado::Listo | Estado::Partiendo) => {
                self.estado = Estado::Sonando;
                self.contestar(e, ACEPTO, que, &[]);
            }
            PAUSAR if para_mi && matches!(self.estado, Estado::Sonando | Estado::Pausando) => {
                self.estado = Estado::Listo;
                self.contestar(e, ACEPTO, que, &[]);
            }
            CERRAR | ABORTAR if para_mi => {
                self.contestar(e, ACEPTO, que, &[]);
                self.canal_cerrado();
            }
            // Una seña conocida en mal momento (0x31) o con otra salida (0x12); lo demás no se entiende.
            PARTIR | PAUSAR => self.contestar(e, RECHAZO, que, &[datos.first().copied().unwrap_or(0) & 0xFC, if para_mi { 0x31 } else { 0x12 }]),
            ACORDAR => self.contestar(e, RECHAZO, que, &[0, 0x12]),
            QUE_ENTIENDE | QUE_ENTIENDE_TODO | QUE_SE_ACORDO | ABRIR | CERRAR => self.contestar(e, RECHAZO, que, &[if para_mi { 0x31 } else { 0x12 }]),
            // (El aviso de cuánto se demora el parlante en sonar no hace falta contestarlo distinto.)
            13 => self.contestar(e, ACEPTO, que, &[]),
            _ => self.contestar(e, NO_ENTIENDO, que, &[]),
        }
    }
}

/// La cabecera de un paquete de música: quién sigue, en qué momento suena y cuántas tramas trae.
pub fn cabecera_de_musica(numero: u16, momento: u32, tramas: u8) -> [u8; 13] {
    let (n, m) = (numero.to_be_bytes(), momento.to_be_bytes());
    [0x80, 96, n[0], n[1], m[0], m[1], m[2], m[3], 0, 0, 0, 1, tramas]
}
