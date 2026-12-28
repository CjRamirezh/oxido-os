//! Los botones del audífono (AVRCP, sobre AVCTP). El audífono es el control remoto; esta tablet,
//! el equipo que obedece. También se le cuenta si la música suena o está en pausa: muchos lo
//! usan para saber qué manda su botón.
//!
//! Y al revés, con el volumen: si el aparato lo permite («volumen absoluto»), la tablet le pregunta
//! el suyo, se entera cuando cambia por sus botones, y se lo fija. Así hay un solo volumen, y no
//! dos que se multiplican.

use super::Boton;

/// AVRCP dentro de AVCTP.
const PERFIL: [u8; 2] = [0x11, 0x0E];
/// La organización Bluetooth, para las órdenes que no son del idioma original.
const BLUETOOTH: [u8; 3] = [0x00, 0x19, 0x58];
/// El aviso «cambió si suena o no».
const SUENA: u8 = 1;
/// El aviso «cambió el volumen».
const VOLUMEN: u8 = 0x0D;

// Tipos de pregunta.
const ORDENAR: u8 = 0x00;
const PREGUNTAR: u8 = 0x01;
const PEDIR_AVISO: u8 = 0x03;

// Tipos de respuesta.
const NO_HECHO: u8 = 0x08;
const ACEPTADO: u8 = 0x09;
const RECHAZADO: u8 = 0x0A;
const ESTABLE: u8 = 0x0C;
const CAMBIO: u8 = 0x0D;
const POR_AHORA: u8 = 0x0F;

#[derive(Default)]
pub struct Mando {
    pub sonando: bool,
    /// El audífono pidió que se le avise cuando cambie, con esta etiqueta.
    avisar: Option<u8>,
    pub por_mandar: Vec<Vec<u8>>,
    pub botones: Vec<Boton>,
    /// El volumen del aparato, de 0 a 127. `None` = no deja manejarlo desde aquí.
    pub volumen: Option<u8>,
    /// La etiqueta de la próxima pregunta que haga este lado.
    etiqueta: u8,
    /// Se le mandó un volumen y no ha contestado: el siguiente espera, para no llenarle la cola
    /// mientras alguien arrastra el control.
    esperando: u8,
    por_fijar: Option<u8>,
}

/// Cuántos volúmenes seguidos se guardan esperando respuesta, antes de mandar otro de todos modos.
const PACIENCIA: u8 = 8;

fn estado(sonando: bool) -> u8 {
    if sonando { 1 } else { 2 }
}

impl Mando {
    fn mandar(&mut self, etiqueta: u8, tipo: u8, cuerpo: &[u8]) {
        // Respuesta, en un solo paquete.
        let mut m = vec![etiqueta << 4 | 2, PERFIL[0], PERFIL[1], tipo];
        m.extend_from_slice(cuerpo);
        self.por_mandar.push(m);
    }

    fn propia(&mut self, etiqueta: u8, tipo: u8, cual: u8, datos: &[u8]) {
        let mut c = vec![0x48, 0x00, BLUETOOTH[0], BLUETOOTH[1], BLUETOOTH[2], cual, 0, (datos.len() >> 8) as u8, datos.len() as u8];
        c.extend_from_slice(datos);
        self.mandar(etiqueta, tipo, &c);
    }

    /// Una pregunta de este lado al aparato.
    fn preguntar(&mut self, tipo: u8, cual: u8, datos: &[u8]) {
        let e = self.etiqueta;
        self.etiqueta = (e + 1) & 15;
        let mut m = vec![e << 4, PERFIL[0], PERFIL[1], tipo, 0x48, 0x00, BLUETOOTH[0], BLUETOOTH[1], BLUETOOTH[2], cual, 0, 0, datos.len() as u8];
        m.extend_from_slice(datos);
        self.por_mandar.push(m);
    }

    /// Se abrió el canal: se le pregunta qué avisos da, por si uno es el del volumen.
    pub fn abrir(&mut self) {
        (self.volumen, self.esperando, self.por_fijar) = (None, 0, None);
        self.preguntar(PREGUNTAR, 0x10, &[3]);
    }

    /// Le fija el volumen (de 0 a 127) al aparato, si se deja.
    pub fn fijar_volumen(&mut self, v: u8) {
        let v = v.min(127);
        if self.volumen.is_none_or(|actual| actual == v) {
            return;
        }
        self.volumen = Some(v);
        if self.esperando > 0 && self.esperando < PACIENCIA {
            self.esperando += 1;
            self.por_fijar = Some(v);
        } else {
            (self.esperando, self.por_fijar) = (1, None);
            self.preguntar(ORDENAR, 0x50, &[v]);
        }
    }

    /// Lo que contesta el aparato a lo que se le preguntó.
    fn respuesta(&mut self, cuerpo: &[u8]) {
        let [tipo, _, 0x00, a, b, c, cual, _, _, _, datos @ ..] = cuerpo else { return };
        if [*a, *b, *c] != BLUETOOTH {
            return;
        }
        match (*cual, *tipo, datos) {
            (0x10, ESTABLE, [3, _, avisos @ ..]) if avisos.contains(&VOLUMEN) => self.preguntar(PEDIR_AVISO, 0x31, &[VOLUMEN, 0, 0, 0, 0]),
            (0x31, POR_AHORA, [VOLUMEN, v, ..]) => {
                // Con un volumen recién mandado, lo que diga ahora puede ser el de antes.
                if self.esperando == 0 {
                    self.volumen = Some(v & 0x7F);
                }
            }
            (0x31, CAMBIO, [VOLUMEN, v, ..]) => {
                if self.esperando == 0 {
                    self.volumen = Some(v & 0x7F);
                }
                // Cada aviso vale por una vez: hay que pedirlo de nuevo.
                self.preguntar(PEDIR_AVISO, 0x31, &[VOLUMEN, 0, 0, 0, 0]);
            }
            (0x50, _, _) => {
                self.esperando = 0;
                if let Some(v) = self.por_fijar.take() {
                    self.esperando = 1;
                    self.preguntar(ORDENAR, 0x50, &[v]);
                }
            }
            _ => {}
        }
    }

    /// Cuenta si la música suena.
    pub fn fijar_sonando(&mut self, si: bool) {
        if self.sonando == si {
            return;
        }
        self.sonando = si;
        if let Some(etiqueta) = self.avisar.take() {
            self.propia(etiqueta, CAMBIO, 0x31, &[SUENA, estado(si)]);
        }
    }

    pub fn recibir(&mut self, m: &[u8]) {
        let [cabeza, p1, p2, cuerpo @ ..] = m else { return };
        let etiqueta = cabeza >> 4;
        // Solo mensajes enteros.
        match cabeza & 0x0F {
            0 => {}
            2 if [*p1, *p2] == PERFIL => return self.respuesta(cuerpo),
            _ => return,
        }
        if [*p1, *p2] != PERFIL {
            // «Ese perfil no está»: la misma cabecera, como respuesta con el bit de error.
            self.por_mandar.push(vec![etiqueta << 4 | 3, *p1, *p2]);
            return;
        }
        let [_tipo, unidad, que, datos @ ..] = cuerpo else { return };
        match (*que, datos) {
            // Un botón: cuál, y si se apretó (0) o se soltó (0x80).
            (0x7C, [boton, resto @ ..]) => {
                let accion = match boton & 0x7F {
                    0x41 => Some(Boton::Subir),
                    0x42 => Some(Boton::Bajar),
                    0x44 => Some(Boton::Tocar),
                    0x45 | 0x46 => Some(Boton::Pausar),
                    0x4B => Some(Boton::Siguiente),
                    0x4C => Some(Boton::Anterior),
                    _ => None,
                };
                if let (Some(b), 0) = (accion, boton & 0x80) {
                    // Hay audífonos que mandan siempre «tocar»: si ya suena, quieren pausar.
                    self.botones.push(if b == Boton::Tocar && self.sonando { Boton::Alternar } else { b });
                }
                let mut c = vec![*unidad, 0x7C, *boton];
                c.extend_from_slice(resto);
                self.mandar(etiqueta, if accion.is_some() { ACEPTADO } else { NO_HECHO }, &c);
            }
            // «¿Quién eres?»: un reproductor (panel), de la organización Bluetooth.
            (0x30, _) => self.mandar(etiqueta, ESTABLE, &[0xFF, 0x30, 0x07, 0x48, BLUETOOTH[0], BLUETOOTH[1], BLUETOOTH[2]]),
            (0x31, _) => self.mandar(etiqueta, ESTABLE, &[0xFF, 0x31, 0x07, 0x48, 0xFF, 0xFF, 0xFF]),
            (0x00, [a, b, c, cual, _, _, _, resto @ ..]) if [*a, *b, *c] == BLUETOOTH => match (*cual, resto) {
                (0x10, [2, ..]) => self.propia(etiqueta, ESTABLE, 0x10, &[2, 1, BLUETOOTH[0], BLUETOOTH[1], BLUETOOTH[2]]),
                (0x10, [3, ..]) => self.propia(etiqueta, ESTABLE, 0x10, &[3, 1, SUENA]),
                (0x30, _) => {
                    // Largo y momento de la canción: no se cuentan (todo unos = no se sabe).
                    let mut d = vec![0xFF; 8];
                    d.push(estado(self.sonando));
                    self.propia(etiqueta, ESTABLE, 0x30, &d);
                }
                (0x31, [SUENA, ..]) => {
                    self.avisar = Some(etiqueta);
                    self.propia(etiqueta, POR_AHORA, 0x31, &[SUENA, estado(self.sonando)]);
                }
                // 0: orden que no se conoce; 1: dato que no vale.
                (otra, _) => self.propia(etiqueta, RECHAZADO, otra, &[if matches!(otra, 0x10 | 0x31) { 1 } else { 0 }]),
            },
            _ => {
                let mut c = vec![*unidad, *que];
                c.extend_from_slice(datos);
                self.mandar(etiqueta, NO_HECHO, &c);
            }
        }
    }
}
