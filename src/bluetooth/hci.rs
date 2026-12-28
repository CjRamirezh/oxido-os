//! El idioma del chip de Bluetooth (HCI, sobre el transporte «H4»): cada paquete parte con un
//! byte que dice qué es —orden, datos o aviso— y trae su largo en la cabecera.

pub const ORDEN: u8 = 1;
pub const DATOS: u8 = 2;
/// Voz de una llamada; no se usa, pero hay que saber saltarla.
pub const VOZ: u8 = 3;
pub const AVISO: u8 = 4;

// Órdenes.
pub const BUSCAR: u16 = 0x0401;
pub const DEJAR_DE_BUSCAR: u16 = 0x0402;
pub const LLAMAR: u16 = 0x0405;
pub const COLGAR: u16 = 0x0406;
pub const DEJAR_DE_LLAMAR: u16 = 0x0408;
pub const ACEPTAR_LLAMADA: u16 = 0x0409;
pub const RECHAZAR_LLAMADA: u16 = 0x040A;
pub const DAR_CLAVE: u16 = 0x040B;
pub const NO_HAY_CLAVE: u16 = 0x040C;
pub const DAR_PIN: u16 = 0x040D;
pub const NO_HAY_PIN: u16 = 0x040E;
pub const AUTENTICAR: u16 = 0x0411;
pub const CIFRAR: u16 = 0x0413;
pub const PEDIR_NOMBRE: u16 = 0x0419;
pub const DEJAR_EL_NOMBRE: u16 = 0x041A;
pub const DAR_CAPACIDADES: u16 = 0x042B;
pub const CONFIRMAR: u16 = 0x042C;
pub const NO_CONFIRMAR: u16 = 0x042D;
pub const NO_HAY_CODIGO: u16 = 0x042F;
pub const NEGAR_CAPACIDADES: u16 = 0x0434;
pub const POLITICA: u16 = 0x080F;
pub const QUE_AVISOS: u16 = 0x0C01;
pub const REINICIAR: u16 = 0x0C03;
pub const PONER_NOMBRE: u16 = 0x0C13;
pub const ESPERA_AL_LLAMAR: u16 = 0x0C18;
pub const ESCUCHAR: u16 = 0x0C1A;
pub const PONER_CLASE: u16 = 0x0C24;
pub const MODO_DE_BUSQUEDA: u16 = 0x0C45;
pub const EMPAREJAR_SIMPLE: u16 = 0x0C56;
pub const VERSION: u16 = 0x1001;
pub const TAMANOS: u16 = 0x1005;
pub const MI_DIRECCION: u16 = 0x1009;
pub const LARGO_DE_LA_CLAVE: u16 = 0x1408;

// Avisos.
pub const FIN_DE_BUSQUEDA: u8 = 0x01;
pub const HALLADO: u8 = 0x02;
pub const CONECTADO: u8 = 0x03;
pub const LLAMAN: u8 = 0x04;
pub const DESCONECTADO: u8 = 0x05;
pub const AUTENTICADO: u8 = 0x06;
pub const NOMBRE: u8 = 0x07;
pub const CIFRADO: u8 = 0x08;
pub const ORDEN_CUMPLIDA: u8 = 0x0E;
pub const ORDEN_EN_CURSO: u8 = 0x0F;
pub const FALLA_DEL_CHIP: u8 = 0x10;
pub const ENTREGADOS: u8 = 0x13;
pub const PIDEN_PIN: u8 = 0x16;
pub const PIDEN_CLAVE: u8 = 0x17;
pub const CLAVE_NUEVA: u8 = 0x18;
pub const HALLADO_CON_SENAL: u8 = 0x22;
pub const HALLADO_CON_NOMBRE: u8 = 0x2F;
pub const PIDEN_CAPACIDADES: u8 = 0x31;
pub const SUS_CAPACIDADES: u8 = 0x32;
pub const PIDEN_CONFIRMAR: u8 = 0x33;
pub const PIDEN_CODIGO: u8 = 0x34;
pub const EMPAREJADO: u8 = 0x36;
pub const MOSTRAR_CODIGO: u8 = 0x3B;

/// Arma una orden, lista para mandar.
pub fn orden(codigo: u16, datos: &[u8]) -> Vec<u8> {
    let mut p = vec![ORDEN, codigo as u8, (codigo >> 8) as u8, datos.len() as u8];
    p.extend_from_slice(datos);
    p
}

/// Separa los paquetes de lo que va llegando, que puede venir cortado en cualquier parte.
#[derive(Default)]
pub struct Separador {
    resto: Vec<u8>,
}

impl Separador {
    pub fn agregar(&mut self, bytes: &[u8]) {
        self.resto.extend_from_slice(bytes);
    }

    /// El paquete completo siguiente. `Err` si lo que llega no tiene sentido: desde ahí no hay
    /// cómo volver a encontrar dónde parte un paquete.
    pub fn siguiente(&mut self) -> Result<Option<Vec<u8>>, String> {
        let r = &self.resto;
        let Some(&tipo) = r.first() else { return Ok(None) };
        let largo = match tipo {
            AVISO if r.len() >= 3 => 3 + r[2] as usize,
            DATOS if r.len() >= 5 => 5 + u16::from_le_bytes([r[3], r[4]]) as usize,
            VOZ if r.len() >= 4 => 4 + r[3] as usize,
            AVISO | DATOS | VOZ => return Ok(None),
            otro => return Err(format!("el chip mandó algo que no se entiende (0x{otro:02x})")),
        };
        if r.len() < largo {
            return Ok(None);
        }
        Ok(Some(self.resto.drain(..largo).collect()))
    }
}

/// Por qué falló algo, dicho para la persona.
pub fn motivo(codigo: u8) -> String {
    match codigo {
        0x04 => "no contesta: ¿está encendido y cerca?".into(),
        0x05 | 0x06 | 0x18 => "ya no reconoce a esta tablet. Olvídalo y emparéjalo de nuevo".into(),
        0x08 => "se perdió la señal".into(),
        0x09 | 0x0A | 0x0D => "no acepta más conexiones".into(),
        0x0E | 0x0F => "no aceptó la conexión".into(),
        0x0C => "el chip está ocupado. Prueba de nuevo en un momento".into(),
        0x10 | 0x22 => "tardó demasiado en contestar".into(),
        0x13..=0x15 => "se desconectó".into(),
        0x16 => "se desconectó desde aquí".into(),
        0x37 => "está ocupado emparejándose con otro".into(),
        otro => format!("no se pudo (código 0x{otro:02x})"),
    }
}

/// Qué clase de aparato dice ser.
pub fn tipo(clase: u32) -> &'static str {
    match (clase >> 8 & 0x1F, clase >> 2 & 0x3F) {
        (1, _) => "Computador",
        (2, _) => "Teléfono",
        (4, 1 | 2 | 6) => "Audífonos",
        (4, 5 | 7 | 10) => "Parlante",
        (4, _) => "Sonido",
        (5, m) if m & 0x30 == 0x10 => "Teclado",
        (5, m) if m & 0x30 == 0x20 => "Ratón",
        (5, _) => "Control",
        (6, _) => "Impresora o cámara",
        (7, _) => "Reloj",
        _ => "Aparato",
    }
}

/// ¿Dice ser algo que recibe sonido?
pub fn es_de_sonido(clase: u32) -> bool {
    clase >> 8 & 0x1F == 4
}

/// El nombre que viene en la presentación de un aparato, si viene.
pub fn nombre_en(presentacion: &[u8]) -> Option<String> {
    let mut r = presentacion;
    let mut corto = None;
    while let [largo, resto @ ..] = r {
        let largo = *largo as usize;
        if largo == 0 || resto.len() < largo {
            break;
        }
        let texto = || limpio(&resto[1..largo]);
        match resto[0] {
            0x09 => return texto(),
            0x08 => corto = texto(),
            _ => {}
        }
        r = &resto[largo..];
    }
    corto
}

/// Un nombre que viene de afuera, listo para mostrarse: sin caracteres de control y sin
/// alargarse más de la cuenta.
pub fn limpio(bytes: &[u8]) -> Option<String> {
    let hasta = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let texto: String = String::from_utf8_lossy(&bytes[..hasta]).chars().filter(|c| !c.is_control() && !('\u{202A}'..='\u{202E}').contains(c) && !('\u{2066}'..='\u{2069}').contains(c)).take(60).collect();
    let texto = texto.trim().to_string();
    (!texto.is_empty()).then_some(texto)
}
