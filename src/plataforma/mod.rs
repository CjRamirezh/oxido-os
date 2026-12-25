//! Lo que cambia según dónde corre Óxido OS: el PC (simulador), Android/LineageOS
//! (app nativa) o la tablet sin Android (directo sobre la pantalla).

// Solo la app de Android (APK) habla con Android; el modo directo es un programa
// estático que no depende de ninguna biblioteca del sistema.
#[cfg(all(target_os = "android", feature = "android"))]
pub mod android;

/// Escribe una línea en el registro del sistema: `logcat` en la app de Android, la salida de error en el resto.
pub fn registrar(texto: &str) {
    #[cfg(all(target_os = "android", feature = "android"))]
    android::logcat(texto);
    #[cfg(not(all(target_os = "android", feature = "android")))]
    eprintln!("{texto}");
}

/// Hace que un fallo grave (panic) quede escrito en el registro antes de cerrar el programa.
pub fn registrar_fallos() {
    let anterior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        registrar(&format!("FALLO: {info}"));
        anterior(info);
    }));
}

/// Memoria de la SM-T510 de la persona, en MiB (la versión de 32 GB trae 2 GB de RAM;
/// el kernel deja 1909 MiB utilizables). El simulador usa este valor.
pub const MEMORIA_TABLET_MIB: u32 = 1909;

/// Lo que el equipo real informa en un momento dado. `None` = no se sabe (se simula).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lectura {
    /// Batería de 0 a 100.
    pub bateria: Option<f32>,
    pub cargando: Option<bool>,
    pub mem_total_mib: Option<u32>,
    pub mem_usada_mib: Option<u32>,
    /// Hay conexión Wi-Fi.
    pub wifi: Option<bool>,
    /// Nombre de la red, si el sistema lo deja ver.
    pub red: Option<String>,
}

/// El puente con el equipo real: cada plataforma pone el suyo.
pub trait Puente {
    /// De dónde salen los datos ("Android", "kernel Linux"…).
    fn nombre(&self) -> &'static str;
    fn leer(&mut self) -> Lectura;
    /// Pone el brillo real de la pantalla (0 a 1). `false` si esta plataforma no puede.
    fn brillo(&mut self, _nivel: f32) -> bool {
        false
    }
}

/// El equipo donde corre el sistema: datos reales si hay puente, simulados si no.
pub struct Equipo {
    puente: Option<Box<dyn Puente>>,
    pub lectura: Lectura,
    proxima: f64,
    brillo_puesto: Option<f32>,
    /// El brillo de la pantalla se cambia de verdad (no hace falta oscurecer el dibujo).
    pub brillo_real: bool,
}

impl Equipo {
    /// Sin equipo real: todo simulado (el PC y las pruebas).
    pub fn simulado() -> Self {
        Equipo { puente: None, lectura: Lectura::default(), proxima: 0.0, brillo_puesto: None, brillo_real: false }
    }

    pub fn con_puente(puente: Box<dyn Puente>) -> Self {
        Equipo { puente: Some(puente), ..Self::simulado() }
    }

    pub fn es_real(&self) -> bool {
        self.puente.is_some()
    }

    /// De dónde salen los datos del equipo.
    pub fn origen(&self) -> &'static str {
        self.puente.as_ref().map(|p| p.nombre()).unwrap_or("simulador")
    }

    /// Lee el equipo cada dos segundos. Devuelve `true` si hubo lectura nueva.
    pub fn actualizar(&mut self, ahora: f64) -> bool {
        let Some(p) = self.puente.as_mut() else { return false };
        if ahora < self.proxima {
            return false;
        }
        self.proxima = ahora + 2.0;
        self.lectura = p.leer();
        true
    }

    /// Aplica el brillo elegido en Ajustes a la pantalla real, si se puede.
    pub fn poner_brillo(&mut self, nivel: f32) {
        let Some(p) = self.puente.as_mut() else { return };
        if self.brillo_puesto.is_some_and(|b| (b - nivel).abs() < 0.004) {
            return;
        }
        self.brillo_puesto = Some(nivel);
        self.brillo_real = p.brillo(nivel);
    }
}

/// Memoria total y usada (MiB) según `/proc/meminfo`. Sirve en Linux y en Android.
pub fn leer_meminfo() -> Option<(u32, u32)> {
    memoria_de(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

/// Interpreta el texto de `/proc/meminfo`: (total, usada) en MiB.
pub fn memoria_de(texto: &str) -> Option<(u32, u32)> {
    let campo = |nombre: &str| -> Option<u64> {
        texto.lines().find_map(|l| l.strip_prefix(nombre)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok())
    };
    let total = campo("MemTotal")?;
    let libre = campo("MemAvailable").or_else(|| campo("MemFree"))?;
    Some(((total / 1024) as u32, (total.saturating_sub(libre) / 1024) as u32))
}
