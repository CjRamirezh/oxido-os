//! ALSA sin biblioteca: lo justo del trato con el kernel (órdenes `ioctl` sobre `/dev/snd`)
//! para fijar los controles del mezclador y escribir sonido por una salida.
//!
//! Son dos archivos por tarjeta. `controlC<n>` es el mezclador: una lista de controles con
//! nombre («ABOX SPUS OUT7», «Headphone Volume»…), cada uno un número, un interruptor o una
//! opción de una lista; con ellos se arma el camino del sonido dentro del equipo. `pcmC<n>D<m>p`
//! es una salida: se le dice el formato (frecuencia, canales) y se le escriben las muestras.
//!
//! Las estructuras son las de `sound/asound.h` del kernel, para procesadores de 64 bits. Sus
//! tamaños se comprueban al compilar: de ellos sale el número de cada orden.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;

const fn orden(sentido: u32, tipo: u8, numero: u8, tamano: usize) -> u32 {
    (sentido << 30) | ((tamano as u32) << 16) | ((tipo as u32) << 8) | numero as u32
}
const IDA_Y_VUELTA: u32 = 3;
const VUELTA: u32 = 2;

fn pedir<T>(archivo: &File, numero: u32, dato: &mut T) -> io::Result<()> {
    if unsafe { libc::ioctl(archivo.as_raw_fd(), numero as _, dato as *mut T) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// ---------- El mezclador ----------

#[repr(C)]
#[derive(Clone, Copy)]
struct Id {
    numero: u32,
    interfaz: i32,
    dispositivo: u32,
    subdispositivo: u32,
    nombre: [u8; 44],
    indice: u32,
}

#[repr(C)]
struct Lista {
    desde: u32,
    espacio: u32,
    usados: u32,
    cuenta: u32,
    ids: *mut Id,
    reservado: [u8; 50],
}

#[repr(C)]
struct Info {
    id: Id,
    tipo: i32,
    acceso: u32,
    cuenta: u32,
    dueno: i32,
    /// Según el tipo: mínimo, máximo y paso (tres enteros de 64 bits), o cuántas opciones hay,
    /// cuál se pregunta y su nombre.
    valor: [u64; 16],
    dimensiones: u64,
    reservado: [u8; 56],
}

#[repr(C)]
struct Valor {
    id: Id,
    indirecto: u32,
    /// Enteros de 64 bits (números e interruptores); una opción ocupa los 32 bits bajos.
    valor: [i64; 128],
    hora: [i64; 2],
    reservado: [u8; 112],
}

// Estas medidas son las de un programa de 64 bits, que es como corre Óxido OS cuando habla
// él mismo con la tarjeta de sonido. (Como app de Android de 32 bits el sonido va por otro
// camino y esto no se usa: ahí las estructuras miden distinto y no hay nada que comprobar.)
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Id>() == 64 && std::mem::size_of::<Lista>() == 80 && std::mem::size_of::<Info>() == 272 && std::mem::size_of::<Valor>() == 1224);

const CTL_LISTA: u32 = orden(IDA_Y_VUELTA, b'U', 0x10, 80);
const CTL_INFO: u32 = orden(IDA_Y_VUELTA, b'U', 0x11, 272);
const CTL_LEER: u32 = orden(IDA_Y_VUELTA, b'U', 0x12, 1224);
const CTL_ESCRIBIR: u32 = orden(IDA_Y_VUELTA, b'U', 0x13, 1224);
const _: () = assert!(CTL_LISTA == 0xC050_5510 && CTL_INFO == 0xC110_5511 && CTL_LEER == 0xC4C8_5512 && CTL_ESCRIBIR == 0xC4C8_5513);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Interruptor,
    Numero,
    Opcion,
    Otro,
}

/// Un control del mezclador.
#[derive(Clone, Debug)]
pub struct Control {
    id: IdDeControl,
    pub nombre: String,
    pub tipo: Tipo,
    /// Cuántos valores lleva (dos, por ejemplo, si es izquierda y derecha).
    pub cuenta: usize,
    pub minimo: i64,
    pub maximo: i64,
    /// Cuántas opciones tiene, si es de elegir una.
    pub opciones: u32,
}

#[derive(Clone, Copy)]
struct IdDeControl(Id);

impl std::fmt::Debug for IdDeControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}", self.0.numero)
    }
}

fn texto_de(bytes: &[u8]) -> String {
    let fin = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..fin]).into_owned()
}

pub struct Mezclador {
    archivo: File,
    controles: Vec<Control>,
}

impl Mezclador {
    /// Abre el mezclador de una tarjeta y lee qué controles tiene.
    pub fn abrir(tarjeta: u32) -> io::Result<Mezclador> {
        let ruta = format!("/dev/snd/controlC{tarjeta}");
        let archivo = OpenOptions::new().read(true).write(true).open(&ruta).map_err(|e| io::Error::new(e.kind(), format!("{ruta}: {e}")))?;
        // Primero cuántos hay; después, sus identificadores.
        let mut lista: Lista = unsafe { std::mem::zeroed() };
        pedir(&archivo, CTL_LISTA, &mut lista)?;
        let cuenta = lista.cuenta as usize;
        let mut ids: Vec<Id> = vec![unsafe { std::mem::zeroed() }; cuenta];
        let mut lista: Lista = unsafe { std::mem::zeroed() };
        lista.espacio = cuenta as u32;
        lista.ids = ids.as_mut_ptr();
        pedir(&archivo, CTL_LISTA, &mut lista)?;
        ids.truncate(lista.usados as usize);
        let mut controles = Vec::with_capacity(ids.len());
        for id in ids {
            let mut info: Info = unsafe { std::mem::zeroed() };
            info.id = id;
            if pedir(&archivo, CTL_INFO, &mut info).is_err() {
                continue;
            }
            let tipo = match info.tipo {
                1 => Tipo::Interruptor,
                2 => Tipo::Numero,
                3 => Tipo::Opcion,
                _ => Tipo::Otro,
            };
            controles.push(Control {
                id: IdDeControl(info.id),
                nombre: texto_de(&info.id.nombre),
                tipo,
                cuenta: (info.cuenta as usize).min(128),
                minimo: if tipo == Tipo::Numero { info.valor[0] as i64 } else { 0 },
                maximo: if tipo == Tipo::Numero { info.valor[1] as i64 } else { 1 },
                opciones: if tipo == Tipo::Opcion { info.valor[0] as u32 } else { 0 },
            });
        }
        Ok(Mezclador { archivo, controles })
    }

    pub fn controles(&self) -> &[Control] {
        &self.controles
    }

    fn buscar(&self, nombre: &str) -> io::Result<&Control> {
        self.controles.iter().find(|c| c.nombre == nombre).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("el mezclador no tiene un control «{nombre}»")))
    }

    /// Los nombres de las opciones de un control de elegir.
    pub fn opciones(&self, control: &Control) -> Vec<String> {
        (0..control.opciones)
            .map(|i| {
                let mut info: Info = unsafe { std::mem::zeroed() };
                info.id = control.id.0;
                info.valor[0] = (i as u64) << 32; // «cuál se pregunta» va en los 32 bits altos de la primera palabra
                match pedir(&self.archivo, CTL_INFO, &mut info) {
                    Ok(()) => {
                        let bytes: Vec<u8> = info.valor[1..9].iter().flat_map(|p| p.to_le_bytes()).collect();
                        texto_de(&bytes)
                    }
                    Err(_) => format!("opción {i}"),
                }
            })
            .collect()
    }

    fn leer_valores(&self, control: &Control) -> io::Result<Vec<i64>> {
        let mut valor: Valor = unsafe { std::mem::zeroed() };
        valor.id = control.id.0;
        pedir(&self.archivo, CTL_LEER, &mut valor)?;
        Ok((0..control.cuenta)
            .map(|i| match control.tipo {
                // Las opciones son números de 32 bits, apretados de a dos por palabra.
                Tipo::Opcion => ((valor.valor[i / 2] as u64 >> (32 * (i % 2))) & 0xFFFF_FFFF) as i64,
                _ => valor.valor[i],
            })
            .collect())
    }

    /// El valor de un control, dicho en palabras: el número, «On» u «Off», o el nombre de la opción.
    pub fn leer(&self, nombre: &str) -> io::Result<String> {
        let control = self.buscar(nombre)?;
        self.leer_control(control)
    }

    pub fn leer_control(&self, control: &Control) -> io::Result<String> {
        let valores = self.leer_valores(control)?;
        let opciones = if control.tipo == Tipo::Opcion { self.opciones(control) } else { Vec::new() };
        let textos: Vec<String> = valores
            .iter()
            .map(|v| match control.tipo {
                Tipo::Interruptor => if *v != 0 { "On" } else { "Off" }.to_string(),
                Tipo::Opcion => opciones.get(*v as usize).cloned().unwrap_or_else(|| v.to_string()),
                _ => v.to_string(),
            })
            .collect();
        // Si todos los valores son iguales, se dice una vez.
        Ok(if textos.windows(2).all(|p| p[0] == p[1]) { textos.first().cloned().unwrap_or_default() } else { textos.join(", ") })
    }

    /// Fija un control. `valor` es un número, «On»/«Off», o el nombre de una opción; va a todos
    /// los valores del control (izquierda y derecha, por ejemplo).
    pub fn fijar(&self, nombre: &str, valor: &str) -> io::Result<()> {
        let control = self.buscar(nombre)?;
        let malo = || io::Error::new(io::ErrorKind::InvalidInput, format!("«{valor}» no es un valor para «{nombre}»"));
        let numero: i64 = match control.tipo {
            Tipo::Opcion => match self.opciones(control).iter().position(|o| o == valor) {
                Some(i) => i as i64,
                None => valor.parse::<i64>().ok().filter(|n| (0..control.opciones as i64).contains(n)).ok_or_else(malo)?,
            },
            Tipo::Interruptor => match valor {
                "On" | "on" | "1" => 1,
                "Off" | "off" | "0" => 0,
                _ => return Err(malo()),
            },
            Tipo::Numero => valor.parse::<i64>().ok().filter(|n| (control.minimo..=control.maximo).contains(n)).ok_or_else(malo)?,
            Tipo::Otro => return Err(io::Error::new(io::ErrorKind::Unsupported, format!("«{nombre}» no es un control que se fije con un valor"))),
        };
        let mut dato: Valor = unsafe { std::mem::zeroed() };
        dato.id = control.id.0;
        for i in 0..control.cuenta {
            match control.tipo {
                Tipo::Opcion => dato.valor[i / 2] |= (numero & 0xFFFF_FFFF) << (32 * (i % 2)),
                _ => dato.valor[i] = numero,
            }
        }
        pedir(&self.archivo, CTL_ESCRIBIR, &mut dato).map_err(|e| io::Error::new(e.kind(), format!("«{nombre}» = «{valor}»: {e}")))
    }
}

// ---------- Una salida ----------

/// Los parámetros de una salida, como los entiende el kernel: tres «máscaras» (de qué manera
/// se escribe, en qué formato) y doce «intervalos» (frecuencia, canales, tamaños).
#[repr(C)]
struct Parametros {
    banderas: u32,
    mascaras: [[u32; 8]; 3],
    mascaras_reservadas: [[u32; 8]; 5],
    intervalos: [Intervalo; 12],
    intervalos_reservados: [Intervalo; 9],
    pedidos: u32,
    cambiados: u32,
    info: u32,
    bits_utiles: u32,
    frecuencia_num: u32,
    frecuencia_den: u32,
    cola: u64,
    reservado: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Intervalo {
    minimo: u32,
    maximo: u32,
    /// Bit 2: el valor es entero.
    banderas: u32,
}

#[repr(C)]
struct Umbrales {
    marca_de_tiempo: i32,
    paso: u32,
    dormir: u32,
    aviso_minimo: u64,
    alineacion: u64,
    para_partir: u64,
    para_parar: u64,
    silencio_umbral: u64,
    silencio_tamano: u64,
    limite: u64,
    protocolo: u32,
    tipo_de_marca: u32,
    reservado: [u8; 56],
}

const _: () = assert!(std::mem::size_of::<Parametros>() == 608 && std::mem::size_of::<Umbrales>() == 136);

const PCM_PARAMETROS: u32 = orden(IDA_Y_VUELTA, b'A', 0x11, 608);
const PCM_UMBRALES: u32 = orden(IDA_Y_VUELTA, b'A', 0x13, 136);
const PCM_ATRASO: u32 = orden(VUELTA, b'A', 0x21, 8);
const PCM_PREPARAR: u32 = orden(0, b'A', 0x40, 0);
const PCM_BOTAR: u32 = orden(0, b'A', 0x43, 0);
const PCM_VACIAR: u32 = orden(0, b'A', 0x44, 0);
const _: () = assert!(PCM_PARAMETROS == 0xC260_4111 && PCM_UMBRALES == 0xC088_4113 && PCM_ATRASO == 0x8008_4121 && PCM_PREPARAR == 0x4140);

// Los intervalos se numeran desde 8 en el kernel; aquí, desde cero.
const BITS_POR_MUESTRA: usize = 0;
const BITS_POR_CUADRO: usize = 1;
const CANALES: usize = 2;
const FRECUENCIA: usize = 3;
const TAMANO_DE_PERIODO: usize = 5;
const PERIODOS: usize = 7;

/// Una entrada de sonido abierta (un micrófono): muestras de 16 bits, canales intercalados.
pub struct Entrada {
    archivo: File,
    pub frecuencia: u32,
    pub canales: u32,
}

impl Entrada {
    pub fn abrir(tarjeta: u32, dispositivo: u32, frecuencia: u32, canales: u32) -> io::Result<Entrada> {
        let ruta = format!("/dev/snd/pcmC{tarjeta}D{dispositivo}c");
        let archivo = OpenOptions::new().read(true).write(true).open(&ruta).map_err(|e| io::Error::new(e.kind(), format!("{ruta}: {e}")))?;
        configurar(&archivo, &ruta, frecuencia, canales, Modo::Entrada)?;
        Ok(Entrada { archivo, frecuencia, canales })
    }

    /// Llena `muestras` con lo que va llegando (espera a que llegue).
    pub fn leer(&mut self, muestras: &mut [i16]) -> io::Result<()> {
        use std::io::Read;
        let bytes: &mut [u8] = unsafe { std::slice::from_raw_parts_mut(muestras.as_mut_ptr() as *mut u8, std::mem::size_of_val(muestras)) };
        (&self.archivo).read_exact(bytes)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Modo {
    Salida,
    Entrada,
}

/// Le dice al kernel el formato (16 bits, tantos canales, tal frecuencia) y los umbrales de una
/// salida o entrada, y la deja preparada. Devuelve cuántos cuadros caben en su cola.
fn configurar(archivo: &File, ruta: &str, frecuencia: u32, canales: u32, modo: Modo) -> io::Result<u64> {
    let (periodo, periodos) = (1024u32, 4u32);
    // Se parte de «cualquier cosa» y se va diciendo lo que se quiere.
    let mut p: Parametros = unsafe { std::mem::zeroed() };
    for m in p.mascaras.iter_mut() {
        m[0] = !0;
        m[1] = !0;
    }
    for i in p.intervalos.iter_mut() {
        *i = Intervalo { minimo: 0, maximo: !0, banderas: 0 };
    }
    p.pedidos = !0;
    p.info = !0;
    let una = |bit: u32| {
        let mut m = [0u32; 8];
        m[(bit >> 5) as usize] = 1 << (bit & 31);
        m
    };
    p.mascaras[0] = una(3); // canales intercalados
    p.mascaras[1] = una(2); // 16 bits con signo, el byte chico primero
    p.mascaras[2] = una(0); // formato corriente
    let justo = |v: u32| Intervalo { minimo: v, maximo: v, banderas: 4 };
    p.intervalos[BITS_POR_MUESTRA] = justo(16);
    p.intervalos[BITS_POR_CUADRO] = justo(16 * canales);
    p.intervalos[CANALES] = justo(canales);
    p.intervalos[FRECUENCIA] = justo(frecuencia);
    p.intervalos[TAMANO_DE_PERIODO].minimo = periodo;
    p.intervalos[PERIODOS] = justo(periodos);
    pedir(archivo, PCM_PARAMETROS, &mut p).map_err(|e| io::Error::new(e.kind(), format!("{ruta} no aceptó {frecuencia} Hz con {canales} canales: {e}")))?;
    // Lo que el kernel concedió.
    let periodo = p.intervalos[TAMANO_DE_PERIODO].maximo.max(1);
    let periodos = p.intervalos[PERIODOS].maximo.max(2);
    let cola = (periodo * periodos) as u64;
    let mut limite = cola;
    while limite * 2 <= i32::MAX as u64 - cola {
        limite *= 2;
    }
    let mut u = Umbrales {
        marca_de_tiempo: 1,
        paso: 1,
        dormir: 0,
        aviso_minimo: periodo as u64,
        alineacion: (periodo / 2) as u64,
        // Una salida empieza a sonar cuando hay media cola escrita; una entrada, apenas se le pide.
        para_partir: if modo == Modo::Entrada { 1 } else { cola / 2 },
        // Y se detiene si la cola se vacía (o se llena, en una entrada).
        para_parar: cola,
        silencio_umbral: 0,
        silencio_tamano: 0,
        limite,
        protocolo: 0,
        tipo_de_marca: 0,
        reservado: [0; 56],
    };
    pedir(archivo, PCM_UMBRALES, &mut u)?;
    let mut nada = 0u64;
    pedir(archivo, PCM_PREPARAR, &mut nada)?;
    Ok(cola)
}

/// Una salida de sonido abierta: muestras de 16 bits, canales intercalados.
pub struct Salida {
    archivo: File,
    pub frecuencia: u32,
    pub canales: u32,
    /// Cuántos cuadros (una muestra por canal) caben en lo que la salida tiene por delante.
    pub cuadros_de_cola: u32,
}

impl Salida {
    pub fn abrir(tarjeta: u32, dispositivo: u32, frecuencia: u32, canales: u32) -> io::Result<Salida> {
        let ruta = format!("/dev/snd/pcmC{tarjeta}D{dispositivo}p");
        let archivo = OpenOptions::new().read(true).write(true).open(&ruta).map_err(|e| io::Error::new(e.kind(), format!("{ruta}: {e}")))?;
        let cola = configurar(&archivo, &ruta, frecuencia, canales, Modo::Salida)?;
        Ok(Salida { archivo, frecuencia, canales, cuadros_de_cola: cola as u32 })
    }

    /// Escribe muestras (intercaladas). Espera lo que haga falta a que la salida las reciba: si
    /// la cola está llena, es el ritmo de la música. Si la salida se había quedado sin nada
    /// que tocar, se la prepara de nuevo y se sigue.
    pub fn escribir(&mut self, muestras: &[i16]) -> io::Result<()> {
        let bytes: &[u8] = unsafe { std::slice::from_raw_parts(muestras.as_ptr() as *const u8, std::mem::size_of_val(muestras)) };
        let mut escrito = 0;
        let mut reintentos = 0;
        while escrito < bytes.len() {
            match (&self.archivo).write(&bytes[escrito..]) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "la salida no recibe sonido")),
                Ok(n) => escrito += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // «Tubería rota» es la manera que tiene ALSA de decir que se quedó sin sonido; y
                // «descriptor en mal estado», que la salida está detenida. En los dos casos se
                // la prepara de nuevo y se sigue.
                Err(e) if matches!(e.raw_os_error(), Some(libc::EPIPE) | Some(libc::EBADFD)) && reintentos < 3 => {
                    reintentos += 1;
                    self.preparar()?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn preparar(&mut self) -> io::Result<()> {
        let mut nada = 0u64;
        pedir(&self.archivo, PCM_PREPARAR, &mut nada)
    }

    /// Bota lo que quedaba por sonar (para pausar o cambiar de canción al tiro) y deja la
    /// salida lista para recibir de nuevo.
    pub fn botar(&mut self) {
        let mut nada = 0u64;
        let _ = pedir(&self.archivo, PCM_BOTAR, &mut nada);
        let _ = self.preparar();
    }

    /// Espera a que termine de sonar lo escrito.
    pub fn vaciar(&mut self) {
        let mut nada = 0u64;
        let _ = pedir(&self.archivo, PCM_VACIAR, &mut nada);
    }

    /// Cuántos cuadros escritos faltan por sonar.
    pub fn atraso(&self) -> i64 {
        let mut cuadros = 0i64;
        match pedir(&self.archivo, PCM_ATRASO, &mut cuadros) {
            Ok(()) => cuadros.max(0),
            Err(_) => 0,
        }
    }
}
