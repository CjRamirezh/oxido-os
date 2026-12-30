//! El perfil del equipo: lo que Óxido OS sabe de la máquina en que corre y no puede medir
//! (cómo se llama, cuántas pulgadas tiene) o necesita saber antes de medir (qué camino de
//! pantalla usar sin Android, en qué partición guardar sus datos).
//!
//! Hay un archivo por equipo en `equipos/` (ver `equipos/README.md`). Agregar un equipo es
//! escribir su archivo y sumarlo a `ARCHIVOS`. Los scripts leen esos mismos archivos.
//!
//! Un equipo sin perfil funciona igual: se usa el genérico, completado con lo que informen
//! el kernel o Android (nombre, procesador, memoria, tamaño del panel).

use serde::Deserialize;
use std::sync::OnceLock;

/// Los perfiles que lleva el programa. El primero es el equipo de referencia: el que
/// simula el PC cuando no se pide otro.
const ARCHIVOS: &[&str] = &[include_str!("../equipos/sm-t510.json"), include_str!("../equipos/generico.json")];

/// El perfil de un equipo que nadie describió.
pub const GENERICO: &str = "generico";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Perfil {
    /// Nombre corto, sin espacios (el del archivo): `sm-t510`.
    pub id: String,
    pub nombre: String,
    #[serde(default)]
    pub nombre_corto: String,
    #[serde(default)]
    pub fabricante: String,
    #[serde(default)]
    pub modelo: String,
    #[serde(default)]
    pub variante: String,
    #[serde(default)]
    pub nombre_clave: String,
    pub procesador: Procesador,
    #[serde(default)]
    pub graficos: String,
    pub memoria: Memoria,
    #[serde(default)]
    pub almacenamiento_gb: f32,
    pub pantalla: Panel,
    #[serde(default)]
    pub bateria_mah: u32,
    #[serde(default)]
    pub kernel: String,
    /// Qué tiene instalado hoy ese equipo (solo informativo).
    #[serde(default)]
    pub estado: String,
    #[serde(default)]
    pub deteccion: Deteccion,
    pub sin_android: SinAndroid,
    /// Cómo se saca sonido sin Android. Sin esto, el equipo no suena.
    #[serde(default)]
    pub sonido: Option<Sonido>,
    /// El chip de Bluetooth, sin Android. Sin esto, el equipo no ofrece Bluetooth.
    #[serde(default)]
    pub bluetooth: Option<ChipBluetooth>,
    /// El Wi-Fi, sin Android. Sin esto, el equipo no lo ofrece.
    #[serde(default)]
    pub wifi: Option<ChipWifi>,
    /// El sensor de movimiento, sin Android. Sin esto, la pantalla se gira solo a mano.
    #[serde(default)]
    pub movimiento: Option<Movimiento>,
    #[serde(default)]
    pub android: Android,
    /// Solo si se arma una imagen de arranque para este equipo.
    #[serde(default)]
    pub arranque: Option<Arranque>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Procesador {
    pub nombre: String,
    /// Grupos de núcleos en el orden en que los numera el kernel (CPU0 primero).
    #[serde(default)]
    pub nucleos: Vec<Nucleos>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nucleos {
    pub cantidad: u32,
    /// «Cortex-A53». Vacío si no se sabe.
    #[serde(default)]
    pub nombre: String,
    /// Velocidad máxima; 0 si no se sabe.
    #[serde(default)]
    pub ghz: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Memoria {
    /// Lo que dice la caja: «2 GB».
    #[serde(default)]
    pub nominal: String,
    /// Lo que el kernel deja utilizable (en un equipo real se mide; esto es para el simulador).
    #[serde(default)]
    pub mib: u32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    /// Píxeles, como ve el panel el kernel (en una tablet, normalmente en vertical). 0 = no se sabe.
    pub ancho: u32,
    pub alto: u32,
    /// Píxeles por punto: con qué tamaño se dibuja. 0 = elegirla según el panel.
    #[serde(default)]
    pub densidad: f32,
    #[serde(default)]
    pub pulgadas: f32,
    #[serde(default)]
    pub ppp: u32,
    #[serde(default)]
    pub tipo: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deteccion {
    /// Nombres exactos con que se presenta el equipo.
    #[serde(default)]
    pub modelos: Vec<String>,
    #[serde(default)]
    pub nombres_clave: Vec<String>,
    /// Trozos que aparecen en el nombre que da el kernel.
    #[serde(default)]
    pub contiene: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SinAndroid {
    /// Camino de pantalla: `decon` (Samsung Exynos), `framebuffer` (el clásico de Linux) o `auto`.
    pub pantalla: String,
    /// Nombre de la partición donde se guardan los datos al arrancar sin Android.
    pub particion_datos: String,
    /// Otra partición, para cuando la anterior no se puede montar (no está, o todavía tiene el
    /// formato que le dejó Android): el sistema arranca igual y recuerda sus ajustes.
    #[serde(default)]
    pub particion_datos_de_reserva: String,
    /// Dispositivo al que los scripts de prueba inyectan toques (el programa no lo usa).
    #[serde(default)]
    pub tactil_de_pruebas: String,
    /// El nombre con que el kernel presenta el decodificador de video por hardware entre sus
    /// dispositivos de video (`/sys/class/video4linux/*/name`): «s5p-mfc-dec0» en los Exynos.
    #[serde(default)]
    pub decodificador_de_video: String,
    /// El nombre con que el kernel presenta el escalador, el chip que cambia de tamaño, gira y
    /// pasa a colores una imagen de video: «exynos5-scaler:m2m» en los Exynos. Con él (y con una
    /// pantalla que sepa mostrar capas), el video no lo pinta el procesador.
    #[serde(default)]
    pub escalador_de_video: String,
    /// Cómo se le pide al panel táctil que, dormido, despierte al equipo con dos toques.
    /// Sin esto, la pantalla se despierta solo con el botón de encendido.
    #[serde(default)]
    pub doble_toque: Option<DobleToque>,
    /// Con qué números de fabricante y producto se presenta el equipo por USB en el puerto de
    /// diagnóstico: «04e8:685d». Vacío = los genéricos de un equipo en depuración (18d1:4ee7).
    #[serde(default)]
    pub usb: String,
    /// Con qué números se presenta cuando ofrece sus archivos por USB, con o sin el puerto de
    /// diagnóstico: «04e8:6860». Vacío = los genéricos (18d1:4ee1 solo archivos, 18d1:4ee2
    /// archivos y puerto).
    #[serde(default)]
    pub usb_archivos: String,
}

/// Despertar con dos toques: el archivo del kernel donde el controlador del panel táctil recibe
/// órdenes, y qué escribir ahí para activarlo y desactivarlo. Con esto activado, al dormirse la
/// pantalla el panel queda en bajo consumo, atento solo a ese gesto, y lo avisa como una tecla.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DobleToque {
    /// `/sys/class/sec/tsp/cmd` en los paneles de Samsung.
    pub archivo: String,
    /// `aot_enable,1`
    pub activar: String,
    /// `aot_enable,0`
    pub desactivar: String,
}

fn par_usb(texto: &str) -> Option<(u16, u16)> {
    let leer = |t: &str| u16::from_str_radix(t.trim(), 16).ok();
    texto.split_once(':').and_then(|(v, p)| Some((leer(v)?, leer(p)?)))
}

impl SinAndroid {
    /// Las particiones donde se buscan los datos, en orden de preferencia.
    pub fn particiones_de_datos(&self) -> Vec<&str> {
        [self.particion_datos.as_str(), self.particion_datos_de_reserva.as_str()].into_iter().filter(|p| !p.is_empty()).collect()
    }

    /// Los números de fabricante y producto para el puerto de diagnóstico.
    pub fn numeros_usb(&self) -> (u16, u16) {
        par_usb(&self.usb).unwrap_or((0x18d1, 0x4ee7))
    }

    /// Los números para cuando se ofrecen los archivos, solos o junto al puerto de diagnóstico.
    pub fn numeros_usb_archivos(&self, con_puerto: bool) -> (u16, u16) {
        par_usb(&self.usb_archivos).unwrap_or((0x18d1, if con_puerto { 0x4ee2 } else { 0x4ee1 }))
    }
}

/// El sonido sin Android: qué tarjeta y qué salida, y cómo se arma el camino al parlante con
/// los controles del mezclador. El punto de partida es lo que Android usa en ese mismo equipo
/// (su archivo `mixer_paths.xml`): los ajustes con que parte y los de la ruta del parlante.
/// No siempre sirve tal cual: en la SM-T510 la ruta de Android pasa por una salida que
/// alimenta un servicio del fabricante; aquí la salida principal va directo al amplificador.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sonido {
    /// Número de la tarjeta de sonido (`/proc/asound/cards`).
    #[serde(default)]
    pub tarjeta: u32,
    /// Número de la salida por la que se escribe el sonido (`/proc/asound/pcm`).
    pub salida: u32,
    /// Las frecuencias de muestreo con que la salida suena bien, la preferida primero. Una
    /// canción grabada a otra se convierte a la preferida antes de tocarla.
    #[serde(default = "frecuencias_corrientes")]
    pub frecuencias: Vec<u32>,
    /// De dónde sale el firmware que piden los chips de sonido, si lo piden.
    #[serde(default)]
    pub firmware: Option<Firmware>,
    /// Controles del mezclador con que parte el equipo: nombre y valor.
    #[serde(default)]
    pub inicial: Vec<(String, String)>,
    /// Los que arman el camino al parlante.
    #[serde(default)]
    pub parlante: Vec<(String, String)>,
    /// Los que arman el camino a los audífonos. Sin ellos, enchufarlos no cambia nada: el
    /// sonido sigue por el parlante. Al pasar de un camino a otro, lo que tocó el anterior
    /// vuelve primero a su valor de `inicial`: cada lista dice solo lo suyo.
    #[serde(default)]
    pub audifonos: Vec<(String, String)>,
    /// Número de la entrada por la que se graba (el micrófono), si se sabe.
    #[serde(default)]
    pub entrada: Option<u32>,
    /// Los que arman el camino desde el micrófono.
    #[serde(default)]
    pub microfono: Vec<(String, String)>,
}

fn frecuencias_corrientes() -> Vec<u32> {
    vec![48000]
}

/// Cómo se llega al chip de Bluetooth cuando no hay Android.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChipBluetooth {
    /// El dispositivo del kernel por el que se habla con el chip (HCI sobre H4).
    pub dispositivo: String,
    /// De dónde lee el controlador el firmware del chip, si lo busca él mismo en `/vendor`. La
    /// partición tiene que ser la misma que la del sonido, si el sonido también usa una.
    #[serde(default)]
    pub firmware: Option<Firmware>,
}

/// El Wi-Fi cuando no hay Android.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChipWifi {
    /// La interfaz de red con que el kernel lo presenta (`adb shell ver /proc/net/dev`): «wlan0».
    pub interfaz: String,
    /// De dónde lee el controlador el firmware y los ajustes del chip, si los busca él mismo en
    /// `/vendor` al encender la interfaz. La misma partición que las demás secciones.
    #[serde(default)]
    pub firmware: Option<Firmware>,
    /// El archivo del kernel donde el controlador recibe la dirección física que debe usar, si
    /// tiene uno (`/sys/wifi/mac_addr` en los de Samsung). Sin esto, se le cambia a la interfaz
    /// con la orden corriente de Linux.
    #[serde(default)]
    pub direccion_en: String,
}

/// El sensor de movimiento (acelerómetro) cuando no hay Android: con él la pantalla gira sola.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Movimiento {
    /// El nombre con que el kernel lo presenta entre sus dispositivos de entrada
    /// (`/proc/bus/input/devices`): «accelerometer_sensor» en los kernel de Samsung.
    pub entrada: String,
    /// Cuánto marca por cada g (lo que marca en total con el equipo quieto).
    pub por_g: f32,
    /// De cuál eje del sensor sale cada eje del panel, en este orden: hacia el borde derecho,
    /// hacia el borde de arriba y hacia afuera de la pantalla. Con un «-» delante si va al
    /// revés: `["-y", "x", "z"]`. El panel se mira como lo numera el kernel.
    #[serde(default = "ejes_derechos")]
    pub ejes: Vec<String>,
}

fn ejes_derechos() -> Vec<String> {
    vec!["x".into(), "y".into(), "z".into()]
}

impl Movimiento {
    /// Los ejes, ya entendidos (al leer el perfil se comprobó que están bien escritos).
    pub fn ejes(&self) -> crate::movimiento::Ejes {
        crate::movimiento::Ejes::desde(&self.ejes).unwrap_or_default()
    }
}

/// Dónde dejó el fabricante el firmware de sus chips: en qué partición y en qué carpetas.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firmware {
    pub particion: String,
    pub carpetas: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Android {
    /// Para qué arquitectura se compila la app (lo usan los scripts).
    pub abi: String,
}

impl Default for Android {
    fn default() -> Self {
        Android { abi: "arm64-v8a".into() }
    }
}

/// Cómo es la imagen de arranque del equipo (lo usan los scripts).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arranque {
    pub particion: String,
    pub cabecera: u32,
    /// El disco de inicio más grande (bytes) que se sabe que su cargador acepta.
    #[serde(default)]
    pub disco_de_inicio_max: u64,
    #[serde(default)]
    pub entrar: String,
    /// La partición que el kernel monta como raíz en el arranque normal y de la que corre
    /// `/init`. Con ella, `scripts/sistema.sh` instala Óxido OS como sistema del equipo.
    #[serde(default)]
    pub raiz: String,
}

/// Qué camino de pantalla usar sin Android.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaminoDePantalla {
    /// El de Samsung Exynos: memoria ION entregada al controlador DECON.
    Decon,
    /// El framebuffer clásico de Linux (`/dev/fb0`).
    Framebuffer,
    /// DRM/KMS, el de los kernels actuales (`/dev/dri/card0`).
    Kms,
    /// Mirar qué ofrece el kernel y decidir: DECON si lo maneja ese controlador; si no,
    /// DRM/KMS; si no, el framebuffer clásico.
    Auto,
}

impl CaminoDePantalla {
    /// Los nombres con que se escribe en un perfil o en una opción.
    pub const NOMBRES: [&'static str; 4] = ["auto", "kms", "framebuffer", "decon"];

    pub fn desde(texto: &str) -> Option<CaminoDePantalla> {
        Some(match texto {
            "auto" => CaminoDePantalla::Auto,
            "kms" | "drm" => CaminoDePantalla::Kms,
            "framebuffer" | "fb" => CaminoDePantalla::Framebuffer,
            "decon" => CaminoDePantalla::Decon,
            _ => return None,
        })
    }
}

/// Un número con coma decimal, como se escribe en español: 10,1.
fn coma(x: f32) -> String {
    format!("{x:.1}").replace('.', ",")
}

impl Perfil {
    /// Lee un perfil escrito en JSON.
    pub fn desde_json(texto: &str) -> Result<Perfil, String> {
        let p: Perfil = serde_json::from_str(texto).map_err(|e| e.to_string())?;
        if p.id.is_empty() || p.id.contains(char::is_whitespace) {
            return Err("el id debe ser un nombre corto sin espacios".into());
        }
        // El firmware se monta una vez: los dos chips tienen que sacarlo de la misma partición.
        if let (Some(a), Some(b)) = (p.sonido.as_ref().and_then(|s| s.firmware.as_ref()), p.bluetooth.as_ref().and_then(|b| b.firmware.as_ref())) {
            if a.particion != b.particion {
                return Err(format!("sonido.firmware y bluetooth.firmware deben usar la misma partición (dicen «{}» y «{}»)", a.particion, b.particion));
            }
        }
        if let (Some(a), Some(b)) = (p.sonido.as_ref().and_then(|s| s.firmware.as_ref()).or(p.bluetooth.as_ref().and_then(|b| b.firmware.as_ref())), p.wifi.as_ref().and_then(|w| w.firmware.as_ref())) {
            if a.particion != b.particion {
                return Err(format!("wifi.firmware debe usar la misma partición que las otras secciones (dicen «{}» y «{}»)", b.particion, a.particion));
            }
        }
        if p.wifi.as_ref().is_some_and(|w| w.interfaz.is_empty()) {
            return Err("wifi: hace falta el nombre de la interfaz (interfaz)".into());
        }
        if let Some(m) = &p.movimiento {
            crate::movimiento::Ejes::desde(&m.ejes).map_err(|e| format!("movimiento.ejes: {e}"))?;
            if m.entrada.is_empty() || !(m.por_g > 0.0) {
                return Err("movimiento: hace falta el nombre del sensor (entrada) y cuánto marca por cada g (por_g, mayor que 0)".into());
            }
        }
        if !CaminoDePantalla::NOMBRES.contains(&p.sin_android.pantalla.as_str()) {
            return Err(format!("sin_android.pantalla debe ser {} (dice «{}»)", CaminoDePantalla::NOMBRES.join(", "), p.sin_android.pantalla));
        }
        if p.pantalla.densidad != 0.0 && !(0.5..=4.0).contains(&p.pantalla.densidad) {
            return Err("pantalla.densidad debe estar entre 0,5 y 4 (o ser 0 para elegirla según el panel)".into());
        }
        Ok(p)
    }

    pub fn es_generico(&self) -> bool {
        self.id == GENERICO
    }

    /// El nombre para títulos: el corto si lo hay.
    pub fn nombre_breve(&self) -> &str {
        if self.nombre_corto.is_empty() {
            &self.nombre
        } else {
            &self.nombre_corto
        }
    }

    /// «Galaxy Tab A 10.1 (2019) · SM-T510 (solo Wi-Fi)».
    pub fn linea_modelo(&self) -> String {
        let mut s = self.nombre.clone();
        if !self.modelo.is_empty() {
            s.push_str(&format!(" · {}", self.modelo));
        }
        if !self.variante.is_empty() {
            s.push_str(&format!(" ({})", self.variante));
        }
        s
    }

    /// «Galaxy Tab A 10.1 · SM-T510» (pantalla de arranque).
    pub fn linea_breve(&self) -> String {
        if self.modelo.is_empty() {
            self.nombre_breve().to_string()
        } else {
            format!("{} · {}", self.nombre_breve(), self.modelo)
        }
    }

    /// «Galaxy Tab A 10.1 (2019) SM-T510» (terminal).
    pub fn nombre_y_modelo(&self) -> String {
        format!("{} {}", self.nombre, self.modelo).trim().to_string()
    }

    /// «Samsung Galaxy Tab A 10.1 (2019), modelo SM-T510».
    pub fn presentacion(&self) -> String {
        let nombre = format!("{} {}", self.fabricante, self.nombre).trim().to_string();
        if self.modelo.is_empty() {
            nombre
        } else {
            format!("{nombre}, modelo {}", self.modelo)
        }
    }

    pub fn total_nucleos(&self) -> u32 {
        self.procesador.nucleos.iter().map(|g| g.cantidad).sum()
    }

    /// Los grupos de núcleos con los más rápidos primero (así se anuncian).
    fn grupos_por_velocidad(&self) -> Vec<&Nucleos> {
        let mut g: Vec<&Nucleos> = self.procesador.nucleos.iter().collect();
        g.sort_by(|a, b| b.ghz.partial_cmp(&a.ghz).unwrap_or(std::cmp::Ordering::Equal));
        g
    }

    /// «Exynos 7904 · 2× Cortex-A73 1,8 GHz + 6× Cortex-A53 1,6 GHz».
    pub fn linea_procesador(&self) -> String {
        let grupos: Vec<String> = self
            .grupos_por_velocidad()
            .iter()
            .map(|g| {
                let que = if g.nombre.is_empty() { if g.cantidad == 1 { "núcleo" } else { "núcleos" } } else { g.nombre.as_str() };
                let por = if g.nombre.is_empty() { " " } else { "× " };
                let ghz = if g.ghz > 0.0 { format!(" {} GHz", coma(g.ghz)) } else { String::new() };
                format!("{}{por}{que}{ghz}", g.cantidad)
            })
            .collect();
        if grupos.is_empty() {
            self.procesador.nombre.clone()
        } else {
            format!("{} · {}", self.procesador.nombre, grupos.join(" + "))
        }
    }

    /// «2x Cortex-A73 1.8GHz + 6x Cortex-A53 1.6GHz» (archivo de la terminal, sin tildes ni signos).
    fn nucleos_en_ascii(&self, cortos: bool) -> String {
        self.grupos_por_velocidad()
            .iter()
            .map(|g| {
                let nombre = if cortos { g.nombre.trim_start_matches("Cortex-") } else { g.nombre.as_str() };
                let nombre = if nombre.is_empty() { "nucleos" } else { nombre };
                if cortos || g.ghz <= 0.0 {
                    format!("{}x {nombre}", g.cantidad)
                } else {
                    format!("{}x {nombre} {:.1}GHz", g.cantidad, g.ghz)
                }
            })
            .collect::<Vec<_>>()
            .join(" + ")
    }

    /// «Exynos 7904 (2x A73 + 6x A53)».
    pub fn cpu_corta(&self) -> String {
        let n = self.nucleos_en_ascii(true);
        if n.is_empty() {
            self.procesador.nombre.clone()
        } else {
            format!("{} ({n})", self.procesador.nombre)
        }
    }

    /// El tipo del núcleo número `i` del kernel, en corto: «A53». Vacío si no se sabe.
    pub fn nucleo_corto(&self, i: usize) -> &str {
        let mut desde = 0usize;
        for g in &self.procesador.nucleos {
            let hasta = desde + g.cantidad as usize;
            if i < hasta {
                return g.nombre.trim_start_matches("Cortex-");
            }
            desde = hasta;
        }
        ""
    }

    /// «CPU0-5: Cortex-A53 @ 1.6 GHz · CPU6-7: Cortex-A73 @ 1.8 GHz» (registro de arranque).
    pub fn linea_nucleos_del_arranque(&self) -> String {
        let mut partes = Vec::new();
        let mut desde = 0u32;
        for g in &self.procesador.nucleos {
            if g.cantidad == 0 {
                continue;
            }
            let hasta = desde + g.cantidad - 1;
            let rango = if hasta == desde { format!("CPU{desde}") } else { format!("CPU{desde}-{hasta}") };
            let nombre = if g.nombre.is_empty() { "núcleo" } else { g.nombre.as_str() };
            let ghz = if g.ghz > 0.0 { format!(" @ {:.1} GHz", g.ghz) } else { String::new() };
            partes.push(format!("{rango}: {nombre}{ghz}"));
            desde = hasta + 1;
        }
        if partes.is_empty() {
            format!("CPU: {}", self.procesador.nombre)
        } else {
            partes.join(" · ")
        }
    }

    /// El lado largo y el corto del panel, en píxeles.
    pub fn lados(&self) -> (u32, u32) {
        (self.pantalla.ancho.max(self.pantalla.alto), self.pantalla.ancho.min(self.pantalla.alto))
    }

    /// El tamaño en puntos con el equipo en horizontal: 1280 × 800 en la SM-T510.
    pub fn puntos(&self) -> (f32, f32) {
        let (largo, corto) = self.lados();
        let d = self.densidad();
        ((largo as f32 / d).round(), (corto as f32 / d).round())
    }

    /// Píxeles por punto: la del perfil o, si no dice, la que le acomoda al panel.
    pub fn densidad(&self) -> f32 {
        if self.pantalla.densidad > 0.0 {
            self.pantalla.densidad
        } else {
            densidad_para(self.pantalla.ancho, self.pantalla.alto)
        }
    }

    /// «10,1" TFT · 1920 × 1200».
    pub fn linea_pantalla(&self) -> String {
        let (largo, corto) = self.lados();
        let mut partes = Vec::new();
        let mut fisico = String::new();
        if self.pantalla.pulgadas > 0.0 {
            fisico.push_str(&format!("{}\"", coma(self.pantalla.pulgadas)));
        }
        if !self.pantalla.tipo.is_empty() {
            fisico.push_str(&format!(" {}", self.pantalla.tipo));
        }
        if !fisico.trim().is_empty() {
            partes.push(fisico.trim().to_string());
        }
        if largo > 0 {
            partes.push(format!("{largo} × {corto}"));
        }
        if partes.is_empty() {
            "No informada".to_string()
        } else {
            partes.join(" · ")
        }
    }

    /// «1920 × 1200 px · 10,1" · 224 ppp · se dibuja a 1280 × 800 puntos».
    pub fn linea_resolucion(&self) -> String {
        let (largo, corto) = self.lados();
        if largo == 0 {
            return "El panel no informa su tamaño".to_string();
        }
        let mut partes = vec![format!("{largo} × {corto} px")];
        if self.pantalla.pulgadas > 0.0 {
            partes.push(format!("{}\"", coma(self.pantalla.pulgadas)));
        }
        if self.pantalla.ppp > 0 {
            partes.push(format!("{} ppp", self.pantalla.ppp));
        }
        let (pw, ph) = self.puntos();
        partes.push(format!("se dibuja a {pw:.0} × {ph:.0} puntos"));
        partes.join(" · ")
    }

    /// El archivo `/sistema/dispositivo` de la terminal.
    pub fn texto_dispositivo(&self) -> String {
        let (largo, corto) = self.lados();
        let mut l = vec![format!("modelo={}", if self.modelo.is_empty() { &self.nombre } else { &self.modelo })];
        if !self.nombre_clave.is_empty() {
            l.push(format!("nombre_clave={}", self.nombre_clave));
        }
        l.push(format!("soc={}", self.procesador.nombre));
        let cpu = self.nucleos_en_ascii(false);
        if !cpu.is_empty() {
            l.push(format!("cpu={cpu}"));
        }
        if !self.graficos.is_empty() {
            l.push(format!("gpu={}", self.graficos));
        }
        if largo > 0 {
            let pulgadas = if self.pantalla.pulgadas > 0.0 { format!(" {:.1}\"", self.pantalla.pulgadas) } else { String::new() };
            l.push(format!("pantalla={largo}x{corto}{pulgadas}"));
        }
        if self.bateria_mah > 0 {
            l.push(format!("bateria={} mAh", self.bateria_mah));
        }
        l.join("\n")
    }

    pub fn camino_de_pantalla(&self) -> CaminoDePantalla {
        CaminoDePantalla::desde(&self.sin_android.pantalla).unwrap_or(CaminoDePantalla::Auto)
    }

    /// Si el perfil no dice cómo es el panel (un equipo sin perfil), anota lo que resultó ser.
    pub fn completar_panel(&mut self, ancho: u32, alto: u32) {
        if self.pantalla.ancho == 0 || self.pantalla.alto == 0 {
            self.pantalla.ancho = ancho;
            self.pantalla.alto = alto;
        }
    }
}

impl Deteccion {
    /// ¿Alguna de las señas con que se presenta el equipo corresponde a este perfil?
    pub fn calza(&self, senas: &[String]) -> bool {
        senas.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).any(|s| {
            let exacta = self.modelos.iter().chain(&self.nombres_clave).any(|m| m.eq_ignore_ascii_case(s));
            let minus = s.to_lowercase();
            exacta || self.contiene.iter().any(|c| !c.is_empty() && minus.contains(&c.to_lowercase()))
        })
    }
}

/// La densidad que le acomoda a un panel del que solo se sabe el tamaño: que el lado corto
/// quede en unos 800 puntos, como en la tablet de referencia. De a cuartos, entre 1 y 4.
pub fn densidad_para(ancho: u32, alto: u32) -> f32 {
    let corto = ancho.min(alto) as f32;
    if corto <= 0.0 {
        return 1.0;
    }
    ((corto / 800.0 * 4.0).round() / 4.0).clamp(1.0, 4.0)
}

/// Todos los perfiles que lleva el programa.
pub fn todos() -> &'static [Perfil] {
    static TODOS: OnceLock<Vec<Perfil>> = OnceLock::new();
    TODOS.get_or_init(|| {
        ARCHIVOS
            .iter()
            .map(|t| Perfil::desde_json(t).unwrap_or_else(|e| panic!("perfil de equipo mal escrito: {e}\n{t}")))
            .collect()
    })
}

pub fn por_id(id: &str) -> Option<&'static Perfil> {
    todos().iter().find(|p| p.id.eq_ignore_ascii_case(id.trim()))
}

/// El equipo de referencia: el que simula el PC si no se pide otro.
pub fn de_referencia() -> &'static Perfil {
    &todos()[0]
}

/// El perfil de un equipo que se presenta con estas señas (modelo, nombre clave, nombre que da el kernel).
pub fn buscar(senas: &[String]) -> Option<&'static Perfil> {
    todos().iter().filter(|p| !p.es_generico()).find(|p| p.deteccion.calza(senas))
}

/// El perfil pedido a mano por su id. Si es el genérico, va descrito con lo que informe la
/// máquina en que corre el programa (su nombre, su procesador, su memoria).
pub fn por_pedido(id: &str) -> Option<Perfil> {
    let p = por_id(id)?;
    Some(if p.es_generico() { generico_de_esta_maquina() } else { p.clone() })
}

/// El perfil pedido a mano con la variable `OXIDO_EQUIPO`, si hay.
pub fn pedido() -> Option<Perfil> {
    std::env::var("OXIDO_EQUIPO").ok().and_then(|id| por_pedido(&id))
}

static ACTUAL: OnceLock<Perfil> = OnceLock::new();

/// El perfil del equipo en que corre el programa. Lo fija cada punto de entrada al reconocer
/// el equipo; si nadie lo fijó (el simulador, las pruebas) es el pedido o el de referencia.
pub fn actual() -> &'static Perfil {
    ACTUAL.get_or_init(|| pedido().unwrap_or_else(|| de_referencia().clone()))
}

/// Fija el perfil del equipo. Solo vale la primera vez (antes de que alguien lo consulte).
pub fn fijar(perfil: Perfil) -> bool {
    ACTUAL.set(perfil).is_ok()
}

/// Los núcleos ARM por su número de parte (lo que dice `/proc/cpuinfo`).
fn nucleo_arm(parte: &str) -> &'static str {
    match parte.trim().to_lowercase().as_str() {
        "0xd03" => "Cortex-A53",
        "0xd04" => "Cortex-A35",
        "0xd05" => "Cortex-A55",
        "0xd07" => "Cortex-A57",
        "0xd08" => "Cortex-A72",
        "0xd09" => "Cortex-A73",
        "0xd0a" => "Cortex-A75",
        "0xd0b" => "Cortex-A76",
        "0xd0d" => "Cortex-A77",
        "0xd41" => "Cortex-A78",
        "0xd44" => "Cortex-X1",
        "0xd46" => "Cortex-A510",
        "0xd47" => "Cortex-A710",
        "0xd48" => "Cortex-X2",
        _ => "",
    }
}

/// Las señas con que se presenta un equipo ante el kernel: el modelo que el cargador de
/// arranque pasa en la línea de órdenes, el nombre del árbol de dispositivos y, en un PC,
/// el nombre del producto.
pub fn senas_de(linea_del_kernel: &str, arbol: &str, producto: &str) -> Vec<String> {
    let mut senas: Vec<String> = linea_del_kernel
        .split_whitespace()
        .filter_map(|p| p.strip_prefix("androidboot.em.model=").or_else(|| p.strip_prefix("androidboot.product.model=")))
        .map(String::from)
        .collect();
    for texto in [arbol, producto] {
        let t = texto.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        if !t.is_empty() {
            senas.push(t.to_string());
        }
    }
    senas
}

/// El perfil de un equipo que nadie describió, hecho con lo que el propio equipo informa.
/// `cpuinfo` es el texto de `/proc/cpuinfo`.
pub fn generico_descrito(nombre: Option<&str>, cpuinfo: &str, mem_mib: Option<u32>) -> Perfil {
    let mut p = por_id(GENERICO).cloned().expect("falta equipos/generico.json");
    if let Some(n) = nombre.map(str::trim).filter(|n| !n.is_empty()) {
        p.nombre = n.to_string();
    }
    let campo = |clave: &str| -> Option<String> {
        cpuinfo
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(clave))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    if let Some(n) = campo("Hardware").or_else(|| campo("model name")) {
        p.procesador.nombre = n;
    }
    // Un grupo por cada tramo seguido de núcleos del mismo tipo, en el orden del kernel.
    let mut grupos: Vec<Nucleos> = Vec::new();
    let mut hay_nucleo = false;
    let mut tipo = String::new();
    let mut cerrar = |hay: &mut bool, tipo: &mut String| {
        if *hay {
            match grupos.last_mut() {
                Some(g) if g.nombre == *tipo => g.cantidad += 1,
                _ => grupos.push(Nucleos { cantidad: 1, nombre: tipo.clone(), ghz: 0.0 }),
            }
        }
        *hay = false;
        tipo.clear();
    };
    for linea in cpuinfo.lines() {
        let Some((k, v)) = linea.split_once(':') else { continue };
        match k.trim() {
            "processor" => {
                cerrar(&mut hay_nucleo, &mut tipo);
                hay_nucleo = true;
            }
            "CPU part" => tipo = nucleo_arm(v).to_string(),
            _ => {}
        }
    }
    cerrar(&mut hay_nucleo, &mut tipo);
    p.procesador.nucleos = grupos;
    if let Some(mib) = mem_mib.filter(|m| *m > 0) {
        p.memoria.mib = mib;
        p.memoria.nominal = format!("{} GB", (mib as f32 / 1024.0).ceil() as u32);
    }
    p
}

/// Las señas con que esta máquina se presenta ante el kernel.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn senas_de_esta_maquina() -> Vec<String> {
    let leer = |ruta: &str| std::fs::read_to_string(ruta).unwrap_or_default();
    senas_de(&leer("/proc/cmdline"), &leer("/proc/device-tree/model"), &leer("/sys/class/dmi/id/product_name"))
}

/// Reconoce el equipo preguntándole al kernel (Óxido OS sin Android, o en un PC con Linux).
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn del_kernel() -> Perfil {
    match buscar(&senas_de_esta_maquina()) {
        Some(p) => p.clone(),
        None => generico_de_esta_maquina(),
    }
}

/// El perfil genérico, descrito con lo que informa la máquina en que corre el programa.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn generico_de_esta_maquina() -> Perfil {
    // El nombre: el del árbol de dispositivos o, en un PC, el del producto.
    let nombre = senas_de("", &std::fs::read_to_string("/proc/device-tree/model").unwrap_or_default(), "")
        .pop()
        .or_else(|| senas_de("", "", &std::fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_default()).pop());
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    con_velocidades(generico_descrito(nombre.as_deref(), &cpuinfo, crate::plataforma::leer_meminfo().map(|(total, _)| total)))
}

/// Fuera de Linux no hay a quién preguntarle: el genérico tal cual.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn generico_de_esta_maquina() -> Perfil {
    generico_descrito(None, "", None)
}

/// Reconoce el equipo por lo que dice Android (`senas`: modelo y nombre clave) o, si no hay
/// perfil para él, lo describe con el nombre que Android le da.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn de_android(senas: &[String], nombre: &str) -> Perfil {
    if let Some(p) = buscar(senas) {
        return p.clone();
    }
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    con_velocidades(generico_descrito(Some(nombre), &cpuinfo, crate::plataforma::leer_meminfo().map(|(total, _)| total)))
}

/// Anota la velocidad máxima de cada grupo de núcleos, que el kernel informa aparte.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn con_velocidades(mut p: Perfil) -> Perfil {
    let mut primero = 0u32;
    for g in p.procesador.nucleos.iter_mut() {
        let ruta = format!("/sys/devices/system/cpu/cpu{primero}/cpufreq/cpuinfo_max_freq");
        if let Some(khz) = std::fs::read_to_string(ruta).ok().and_then(|t| t.trim().parse::<f32>().ok()) {
            g.ghz = (khz / 100_000.0).round() / 10.0;
        }
        primero += g.cantidad;
    }
    p
}
