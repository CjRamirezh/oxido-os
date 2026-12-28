//! El panel táctil y los botones físicos, leídos directo del kernel (`/dev/input/event*`).
//! Cada dispositivo entrega una fila de avisos «tipo, código, valor»; aquí se arman
//! los dedos (protocolo multitáctil B de Linux) y las teclas.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const EV_SW: u16 = 5;
/// Fin de un paquete, y «se perdieron avisos» (nadie los leyó a tiempo).
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
/// El enchufe de los audífonos. Hay controladores que con unos audífonos con micrófono avisan
/// solo lo segundo (el de la SM-T510 lo hace): cualquiera de los dos quiere decir «puestos».
pub const SW_HEADPHONE_INSERT: u16 = 2;
pub const SW_MICROPHONE_INSERT: u16 = 4;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const BTN_TOUCH: u16 = 0x14a;
const BTN_LEFT: u16 = 0x110;
pub const KEY_VOLUMEDOWN: u16 = 114;
pub const KEY_VOLUMEUP: u16 = 115;
pub const KEY_POWER: u16 = 116;
// Los botones de música: los del cable de unos audífonos, o los de un teclado.
pub const KEY_NEXTSONG: u16 = 163;
pub const KEY_PLAYPAUSE: u16 = 164;
pub const KEY_PREVIOUSSONG: u16 = 165;
pub const KEY_MEDIA: u16 = 226;
// Lo que avisa un panel táctil en bajo consumo cuando le dan dos toques: los controladores de
// Samsung usan una de estas dos (la de «inicio», o una propia para gestos con la pantalla apagada).
pub const KEY_HOMEPAGE: u16 = 172;
pub const KEY_GESTO_DORMIDA: u16 = 0x1c7;

/// Lo que pasó en el panel o los botones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aviso {
    /// Un dedo tocó, se movió o se levantó. `x`, `y` van de 0 a 1 sobre el panel.
    Dedo { id: u64, fase: Fase, x: f32, y: f32 },
    /// Un botón físico (encendido, volumen, música).
    Tecla { codigo: u16, pulsada: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fase {
    Toca,
    Mueve,
    Suelta,
}

#[derive(Clone, Copy, Default)]
struct Dedo {
    /// Identificador del kernel; -1 = no hay dedo en esta ranura.
    id: i32,
    x: i32,
    y: i32,
    /// Lo que ya se le contó al sistema.
    activo: bool,
    cambio: bool,
}

/// `struct input_absinfo` del kernel.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

/// Número de la orden EVIOCGABS(eje): leer el rango de un eje.
fn eviocgabs(eje: u16) -> libc::c_ulong {
    // _IOR('E', 0x40 + eje, struct input_absinfo): dirección lectura (2), tamaño 24.
    ((2u64 << 30) | (24u64 << 16) | ((b'E' as u64) << 8) | (0x40 + eje as u64)) as libc::c_ulong
}

fn eviocgbit(tipo: u16, largo: usize) -> libc::c_ulong {
    ((2u64 << 30) | ((largo as u64) << 16) | ((b'E' as u64) << 8) | (0x20 + tipo as u64)) as libc::c_ulong
}

fn eviocgname(largo: usize) -> libc::c_ulong {
    ((2u64 << 30) | ((largo as u64) << 16) | ((b'E' as u64) << 8) | 0x06) as libc::c_ulong
}

/// Número de la orden EVIOCGSW: leer cómo están los interruptores.
fn eviocgsw(largo: usize) -> libc::c_ulong {
    ((2u64 << 30) | ((largo as u64) << 16) | ((b'E' as u64) << 8) | 0x1b) as libc::c_ulong
}

pub struct Dispositivo {
    archivo: File,
    pub nombre: String,
    /// Tiene el enchufe de los audífonos.
    enchufe: bool,
    /// Cómo están sus interruptores, un bit por cada uno (SW_*).
    interruptores: u32,
    /// Es un panel táctil (tiene posición multitáctil) o un puntero absoluto.
    pub tactil: bool,
    multitactil: bool,
    rango_x: (i32, i32),
    rango_y: (i32, i32),
    dedos: Vec<Dedo>,
    ranura: usize,
    resto: Vec<u8>,
    // Puntero absoluto simple (ratón/tableta de un emulador).
    simple: Dedo,
    simple_pulsado: bool,
    /// Archivo del kernel que enciende o apaga el dispositivo (los kernel de Samsung lo traen:
    /// con un 0 ahí el panel táctil queda en bajo consumo y no entrega toques).
    interruptor: Option<PathBuf>,
}

impl Dispositivo {
    pub fn abrir(ruta: &str) -> io::Result<Dispositivo> {
        let interruptor = Path::new(ruta)
            .file_name()
            .map(|n| Path::new("/sys/class/input").join(n).join("device/enabled"))
            .filter(|p| p.exists());
        let archivo = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(ruta)?;
        let fd = archivo.as_raw_fd();
        let mut nombre = [0u8; 80];
        unsafe { libc::ioctl(fd, eviocgname(nombre.len()) as _, nombre.as_mut_ptr()) };
        let nombre = String::from_utf8_lossy(&nombre).trim_end_matches('\0').to_string();

        let mut ejes = [0u8; 8];
        unsafe { libc::ioctl(fd, eviocgbit(EV_ABS, ejes.len()) as _, ejes.as_mut_ptr()) };
        let tiene = |eje: u16| ejes[(eje / 8) as usize] & (1 << (eje % 8)) != 0;
        let multitactil = tiene(ABS_MT_POSITION_X) && tiene(ABS_MT_POSITION_Y);
        let absoluto = tiene(ABS_X) && tiene(ABS_Y);
        let rango = |eje: u16| -> (i32, i32) {
            let mut info = AbsInfo::default();
            unsafe { libc::ioctl(fd, eviocgabs(eje) as _, &mut info) };
            (info.minimum, info.maximum)
        };
        let (rango_x, rango_y) = if multitactil {
            (rango(ABS_MT_POSITION_X), rango(ABS_MT_POSITION_Y))
        } else if absoluto {
            (rango(ABS_X), rango(ABS_Y))
        } else {
            ((0, 0), (0, 0))
        };
        let mut palancas = [0u8; 4];
        unsafe { libc::ioctl(fd, eviocgbit(EV_SW, palancas.len()) as _, palancas.as_mut_ptr()) };
        let enchufe = u32::from_le_bytes(palancas) & DE_AUDIFONOS != 0;
        let mut dispositivo = Dispositivo {
            archivo,
            nombre,
            enchufe,
            interruptores: 0,
            tactil: multitactil || absoluto,
            multitactil,
            rango_x,
            rango_y,
            dedos: vec![Dedo { id: -1, ..Default::default() }; 10],
            ranura: 0,
            resto: Vec::new(),
            simple: Dedo { id: -1, ..Default::default() },
            simple_pulsado: false,
            interruptor,
        };
        dispositivo.mirar_interruptores();
        Ok(dispositivo)
    }

    /// Le pregunta al kernel cómo están los interruptores ahora. Los avisos solo cuentan los
    /// cambios: sin esto, unos audífonos puestos desde antes de encender no se notarían.
    fn mirar_interruptores(&mut self) {
        let mut estado = [0u8; 4];
        if self.enchufe && unsafe { libc::ioctl(self.fd(), eviocgsw(estado.len()) as _, estado.as_mut_ptr()) } >= 0 {
            self.interruptores = u32::from_le_bytes(estado);
        }
    }

    /// ¿Hay audífonos puestos? `None` si este dispositivo no es el del enchufe.
    pub fn audifonos(&self) -> Option<bool> {
        self.enchufe.then_some(self.interruptores & DE_AUDIFONOS != 0)
    }

    pub fn fd(&self) -> i32 {
        self.archivo.as_raw_fd()
    }

    /// ¿Está encendido el dispositivo? `None` si el kernel no ofrece ese interruptor.
    pub fn encendido(&self) -> Option<bool> {
        leer_interruptor(self.interruptor.as_deref()?)
    }

    /// Enciende o apaga el dispositivo. Devuelve `true` si hubo que cambiarlo.
    ///
    /// Hace falta en la tablet: cuando Android se va, el panel táctil queda apagado (en bajo
    /// consumo, esperando un doble toque) y abrirlo no basta para que vuelva a entregar toques.
    pub fn encender(&self, si: bool) -> bool {
        match &self.interruptor {
            Some(ruta) => poner_interruptor(ruta, si),
            None => false,
        }
    }

    /// Pide el dispositivo en exclusiva: mientras esté abierto, ningún otro programa recibe
    /// sus toques o teclas (si quedara un Android a medio detener, no «vería» los dedos).
    pub fn en_exclusiva(&self) -> bool {
        // EVIOCGRAB = _IOW('E', 0x90, int)
        const EVIOCGRAB: libc::c_ulong = (1 << 30) | (4 << 16) | ((b'E' as libc::c_ulong) << 8) | 0x90;
        unsafe { libc::ioctl(self.fd(), EVIOCGRAB as _, 1 as libc::c_int) == 0 }
    }

    pub fn descripcion(&self) -> String {
        if self.tactil {
            format!("{} (táctil, x {}..{}, y {}..{})", self.nombre, self.rango_x.0, self.rango_x.1, self.rango_y.0, self.rango_y.1)
        } else {
            self.nombre.clone()
        }
    }

    fn escala(&self, x: i32, y: i32) -> (f32, f32) {
        let n = |v: i32, (min, max): (i32, i32)| if max > min { ((v - min) as f32 / (max - min) as f32).clamp(0.0, 1.0) } else { 0.0 };
        (n(x, self.rango_x), n(y, self.rango_y))
    }

    /// Lee todo lo pendiente del dispositivo y lo agrega a `avisos`.
    pub fn leer(&mut self, avisos: &mut Vec<Aviso>) {
        let tam = std::mem::size_of::<libc::input_event>();
        let mut buf = [0u8; 4096];
        loop {
            match self.archivo.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => self.resto.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let completos = self.resto.len() / tam * tam;
        let datos: Vec<u8> = self.resto.drain(..completos).collect();
        for trozo in datos.chunks_exact(tam) {
            let ev: libc::input_event = unsafe { std::ptr::read_unaligned(trozo.as_ptr() as *const _) };
            self.procesar(ev.type_, ev.code, ev.value, avisos);
        }
    }

    /// Un aviso «tipo, código, valor» del kernel. (Público para las pruebas.)
    pub fn procesar(&mut self, tipo: u16, codigo: u16, valor: i32, avisos: &mut Vec<Aviso>) {
        match (tipo, codigo) {
            (EV_ABS, ABS_MT_SLOT) => self.ranura = (valor.max(0) as usize).min(self.dedos.len() - 1),
            (EV_ABS, ABS_MT_TRACKING_ID) => {
                let d = &mut self.dedos[self.ranura];
                d.id = valor;
                d.cambio = true;
            }
            (EV_ABS, ABS_MT_POSITION_X) => {
                let d = &mut self.dedos[self.ranura];
                d.x = valor;
                d.cambio = true;
            }
            (EV_ABS, ABS_MT_POSITION_Y) => {
                let d = &mut self.dedos[self.ranura];
                d.y = valor;
                d.cambio = true;
            }
            (EV_ABS, ABS_X) if !self.multitactil => {
                self.simple.x = valor;
                self.simple.cambio = true;
            }
            (EV_ABS, ABS_Y) if !self.multitactil => {
                self.simple.y = valor;
                self.simple.cambio = true;
            }
            (EV_KEY, BTN_TOUCH | BTN_LEFT) if !self.multitactil => {
                self.simple_pulsado = valor != 0;
                self.simple.cambio = true;
            }
            (EV_SW, c) if c < 32 => {
                self.interruptores = self.interruptores & !(1 << c) | ((valor != 0) as u32) << c;
            }
            // Se perdieron avisos: entre ellos pudo ir el del enchufe.
            (EV_SYN, SYN_DROPPED) => self.mirar_interruptores(),
            (EV_KEY, KEY_POWER | KEY_VOLUMEUP | KEY_VOLUMEDOWN | KEY_MEDIA | KEY_PLAYPAUSE | KEY_NEXTSONG | KEY_PREVIOUSSONG | KEY_HOMEPAGE | KEY_GESTO_DORMIDA) => {
                let c = codigo;
                if valor != 2 {
                    avisos.push(Aviso::Tecla { codigo: c, pulsada: valor == 1 });
                }
            }
            (EV_SYN, SYN_REPORT) => self.cerrar_paquete(avisos),
            _ => {}
        }
    }

    /// Fin de un paquete del kernel: cuenta lo que cambió en cada dedo.
    fn cerrar_paquete(&mut self, avisos: &mut Vec<Aviso>) {
        if self.multitactil {
            for i in 0..self.dedos.len() {
                let d = self.dedos[i];
                if !d.cambio {
                    continue;
                }
                let (x, y) = self.escala(d.x, d.y);
                let fase = match (d.activo, d.id >= 0) {
                    (false, true) => Some(Fase::Toca),
                    (true, true) => Some(Fase::Mueve),
                    (true, false) => Some(Fase::Suelta),
                    (false, false) => None,
                };
                if let Some(fase) = fase {
                    avisos.push(Aviso::Dedo { id: i as u64, fase, x, y });
                }
                self.dedos[i].activo = d.id >= 0;
                self.dedos[i].cambio = false;
            }
        } else if self.simple.cambio {
            let (x, y) = self.escala(self.simple.x, self.simple.y);
            let fase = match (self.simple.activo, self.simple_pulsado) {
                (false, true) => Some(Fase::Toca),
                (true, true) => Some(Fase::Mueve),
                (true, false) => Some(Fase::Suelta),
                (false, false) => None,
            };
            if let Some(fase) = fase {
                avisos.push(Aviso::Dedo { id: 0, fase, x, y });
            }
            self.simple.activo = self.simple_pulsado;
            self.simple.cambio = false;
        }
    }

    /// Un dispositivo de mentira con el rango del panel de la SM-T510 (para las pruebas).
    #[cfg(test)]
    pub fn de_prueba(max_x: i32, max_y: i32) -> Dispositivo {
        Dispositivo {
            archivo: File::open("/dev/null").unwrap(),
            nombre: "prueba".into(),
            enchufe: false,
            interruptores: 0,
            tactil: true,
            multitactil: true,
            rango_x: (0, max_x),
            rango_y: (0, max_y),
            dedos: vec![Dedo { id: -1, ..Default::default() }; 10],
            ranura: 0,
            resto: Vec::new(),
            simple: Dedo { id: -1, ..Default::default() },
            simple_pulsado: false,
            interruptor: None,
        }
    }

    /// Uno que tiene el enchufe de los audífonos (para las pruebas).
    #[cfg(test)]
    pub fn de_prueba_con_enchufe() -> Dispositivo {
        Dispositivo { enchufe: true, tactil: false, multitactil: false, ..Dispositivo::de_prueba(0, 0) }
    }

    /// Lo mismo, con un interruptor de encendido en el archivo dado (para las pruebas).
    #[cfg(test)]
    pub fn de_prueba_con_interruptor(ruta: &Path) -> Dispositivo {
        Dispositivo { interruptor: Some(ruta.to_path_buf()), ..Dispositivo::de_prueba(1199, 1919) }
    }
}

/// Los interruptores que quieren decir «hay audífonos puestos».
const DE_AUDIFONOS: u32 = 1 << SW_HEADPHONE_INSERT | 1 << SW_MICROPHONE_INSERT;

/// ¿Hay audífonos puestos en alguno de los dispositivos? `None` si ninguno tiene enchufe.
pub fn audifonos_puestos(dispositivos: &[Dispositivo]) -> Option<bool> {
    dispositivos.iter().filter_map(|d| d.audifonos()).reduce(|a, b| a || b)
}

/// Lee un interruptor del kernel: «1» encendido, «0» apagado.
fn leer_interruptor(ruta: &Path) -> Option<bool> {
    match std::fs::read_to_string(ruta).ok()?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Deja el interruptor como se pide. `true` si estaba distinto y se pudo cambiar.
fn poner_interruptor(ruta: &Path, si: bool) -> bool {
    if leer_interruptor(ruta) == Some(si) {
        return false;
    }
    std::fs::write(ruta, if si { "1" } else { "0" }).is_ok() && leer_interruptor(ruta) == Some(si)
}

/// Le pide al panel táctil que despierte (o no) al equipo con dos toques cuando esté dormido:
/// escribe la orden en el archivo del controlador. Devuelve lo que el controlador contestó, si
/// deja leerlo (los de Samsung lo dejan en `cmd_result`, al lado).
pub fn pedir_doble_toque(archivo: &str, orden: &str) -> io::Result<String> {
    std::fs::write(archivo, orden)?;
    let respuesta = Path::new(archivo).with_file_name("cmd_result");
    Ok(std::fs::read_to_string(respuesta).map(|t| t.trim().to_string()).unwrap_or_default())
}

/// Cuántos dispositivos de entrada conoce el kernel ahora (para notar cuando aparece uno nuevo).
pub fn cuantos_hay() -> usize {
    std::fs::read_dir("/dev/input").map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("event")).count()).unwrap_or(0)
}

/// Abre todos los dispositivos de entrada que sirven: paneles táctiles, botones y el enchufe
/// de los audífonos.
pub fn abrir_todos() -> Vec<Dispositivo> {
    let mut lista = Vec::new();
    let Ok(dir) = std::fs::read_dir("/dev/input") else { return lista };
    let mut rutas: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event"))).collect();
    rutas.sort();
    for r in rutas {
        if let Ok(d) = Dispositivo::abrir(&r.to_string_lossy()) {
            let fd = d.fd();
            let mut teclas = [0u8; 32];
            unsafe { libc::ioctl(fd, eviocgbit(EV_KEY, teclas.len()) as _, teclas.as_mut_ptr()) };
            let tiene_tecla = |c: u16| teclas[(c / 8) as usize] & (1 << (c % 8)) != 0;
            if d.tactil || d.enchufe || tiene_tecla(KEY_POWER) || tiene_tecla(KEY_VOLUMEUP) {
                d.en_exclusiva();
                lista.push(d);
            }
        }
    }
    lista
}

/// Espera hasta que algún dispositivo tenga algo o pase `espera_ms`. `ademas` es otro
/// descriptor por el que también se despierta (el aviso del puerto de diagnóstico).
pub fn esperar(dispositivos: &[Dispositivo], espera_ms: i32, ademas: &[i32]) {
    let mut fds: Vec<libc::pollfd> = dispositivos.iter().map(|d| d.fd()).chain(ademas.iter().copied()).map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    if fds.is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(espera_ms.max(0) as u64));
        return;
    }
    unsafe {
        libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, espera_ms);
    }
}
