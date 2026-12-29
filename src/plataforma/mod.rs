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
    {
        use std::io::Write;
        // En el registro del kernel se mezcla con todo lo demás: la etiqueta permite encontrarlo.
        // Va en una sola escritura: el kernel guarda cada escritura como una línea aparte.
        let etiqueta = if AL_KERNEL.load(std::sync::atomic::Ordering::Relaxed) { "oxido: " } else { "" };
        let linea = format!("{etiqueta}{texto}\n");
        let _ = std::io::stderr().write_all(linea.as_bytes());
        COPIA.lock().unwrap_or_else(|e| e.into_inner()).anotar(texto);
    }
}

/// Copia del registro en un archivo del disco de datos. Como init, lo que se registra va al
/// registro del kernel, que se pierde al reiniciar: con la copia queda escrito qué pasó en el
/// último arranque aunque la pantalla no haya mostrado nada.
struct Copia {
    archivo: Option<std::fs::File>,
    /// Lo registrado antes de tener disco (se escribe apenas hay archivo).
    pendientes: Vec<String>,
    desde: Option<std::time::Instant>,
}

static COPIA: std::sync::Mutex<Copia> = std::sync::Mutex::new(Copia { archivo: None, pendientes: Vec::new(), desde: None });

impl Copia {
    #[cfg_attr(all(target_os = "android", feature = "android"), allow(dead_code))]
    fn anotar(&mut self, texto: &str) {
        use std::io::Write;
        let desde = *self.desde.get_or_insert_with(std::time::Instant::now);
        let linea = format!("[{:8.2} s] {texto}\n", desde.elapsed().as_secs_f64());
        match &mut self.archivo {
            Some(f) => {
                // Cada línea se asegura en el disco: si el sistema se cae justo después, igual queda.
                let _ = f.write_all(linea.as_bytes());
                let _ = f.sync_data();
            }
            None if self.pendientes.len() < 200 => self.pendientes.push(linea),
            None => {}
        }
    }
}

/// Desde ahora el registro se copia también en `carpeta/registro.txt`
/// (el del arranque anterior queda como `registro-anterior.txt`).
pub fn copiar_registro_en(carpeta: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;
    let ruta = carpeta.join("registro.txt");
    let _ = std::fs::rename(&ruta, carpeta.join("registro-anterior.txt"));
    let mut f = std::fs::File::create(&ruta)?;
    let mut c = COPIA.lock().unwrap_or_else(|e| e.into_inner());
    for linea in c.pendientes.drain(..) {
        f.write_all(linea.as_bytes())?;
    }
    f.sync_all()?;
    c.archivo = Some(f);
    Ok(())
}

/// Cierra la copia del registro (antes de desmontar el disco donde vive).
pub fn cerrar_copia_del_registro() {
    COPIA.lock().unwrap_or_else(|e| e.into_inner()).archivo = None;
}

/// La salida va al registro del kernel (Óxido OS como init): cada línea lleva la etiqueta «oxido:».
pub static AL_KERNEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hace que un fallo grave (panic) quede escrito en el registro antes de cerrar el programa.
pub fn registrar_fallos() {
    let anterior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        registrar(&format!("FALLO: {info}"));
        anterior(info);
    }));
}

/// Corre un trabajo de un motor de ArtCraft (abrir un archivo, dibujar una página) de modo que
/// una falla interna suya no bote el sistema: Óxido OS es el único programa del equipo, y si se
/// cae, el equipo se reinicia. La falla queda anotada en el registro y aquí vuelve como error.
pub fn protegido<T>(que: &str, trabajo: impl FnOnce() -> T) -> Result<T, String> {
    let partida = std::time::Instant::now();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(trabajo)) {
        Ok(v) => {
            // Lo que detiene la pantalla un rato largo queda anotado (sin el nombre del archivo).
            let tardo = partida.elapsed().as_secs_f64();
            if tardo >= 0.3 {
                registrar(&format!("motor: {que} tardó {tardo:.2} s"));
            }
            Ok(v)
        }
        Err(causa) => {
            let detalle = causa.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| causa.downcast_ref::<String>().cloned()).unwrap_or_default();
            registrar(&format!("motor: falla interna al {que}: {detalle}"));
            Err(format!("Hubo una falla interna al {que}. El archivo puede estar dañado o usar algo que esta app todavía no entiende."))
        }
    }
}

/// La versión del kernel en que corre el programa («Linux 4.4.177»); si no se puede leer,
/// la que anota el perfil del equipo.
pub fn version_del_kernel() -> String {
    let leida = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok().and_then(|t| {
        let numeros: String = t.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        (!numeros.is_empty()).then(|| format!("Linux {}", numeros.trim_end_matches('.')))
    });
    let del_perfil = &crate::perfil::actual().kernel;
    leida.unwrap_or_else(|| if del_perfil.is_empty() { "Linux".to_string() } else { del_perfil.clone() })
}

/// A quién se le abre el puerto de diagnóstico (USB): la puerta por la que un PC puede ver y
/// manejar Óxido OS. Viene cerrada.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PermisoUsb {
    /// A nadie: el equipo ni siquiera se anuncia por el cable.
    #[default]
    Cerrado,
    /// A quien la persona acepte en la pantalla del equipo, cada vez que un PC se conecta.
    Preguntar,
    /// A cualquier PC que se enchufe (para desarrollar).
    Siempre,
}

impl PermisoUsb {
    pub const TODOS: [PermisoUsb; 3] = [PermisoUsb::Cerrado, PermisoUsb::Preguntar, PermisoUsb::Siempre];

    pub fn nombre(self) -> &'static str {
        match self {
            PermisoUsb::Cerrado => "cerrado",
            PermisoUsb::Preguntar => "preguntar",
            PermisoUsb::Siempre => "siempre",
        }
    }

    pub fn desde(texto: &str) -> Option<PermisoUsb> {
        PermisoUsb::TODOS.into_iter().find(|p| p.nombre() == texto.trim())
    }
}

/// Por dónde sale el sonido.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destino {
    #[default]
    Parlante,
    /// Los audífonos del enchufe.
    Audifonos,
    /// Un audífono o un parlante por Bluetooth.
    Bluetooth,
}

/// Lo que la interfaz sabe de una de las dos puertas que el equipo puede abrir por el cable
/// USB: el puerto de diagnóstico o los archivos de la persona. Las atiende el modo directo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PuertoUsb {
    /// ¿Existe esta puerta en esta forma de correr? (Solo cuando Óxido OS corre sin Android.)
    pub disponible: bool,
    pub permiso: PermisoUsb,
    /// Hay un PC conectado y aceptado.
    pub conectado: bool,
    /// Un PC pide pasar: hay que preguntarle a la persona. La respuesta va en `respuesta`.
    pub pregunta: bool,
    pub respuesta: Option<bool>,
    /// La puerta está abierta en los ajustes, pero el kernel no aceptó ofrecerla por el cable.
    pub falla: bool,
}

impl PuertoUsb {
    /// Pone de acuerdo lo que se ve en pantalla con lo que la puerta necesita. `pendiente`: la
    /// puerta espera que la persona conteste. Devuelve lo que la persona contestó (si contestó)
    /// y si la pregunta acaba de aparecer.
    ///
    /// Primero va la respuesta. Al revés, la pregunta —que para la puerta sigue pendiente hasta
    /// que se le entregue la respuesta— se pondría de nuevo encima y la respuesta se perdería.
    pub fn poner_al_dia_la_pregunta(&mut self, pendiente: bool) -> (Option<bool>, bool) {
        if let Some(si) = self.respuesta.take() {
            self.pregunta = false;
            return (Some(si), false);
        }
        let aparece = pendiente && !self.pregunta;
        self.pregunta = pendiente;
        (None, aparece)
    }
}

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

/// Una app del sistema anfitrión (Android) que Óxido OS puede abrir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppExterna {
    pub nombre: String,
    /// Identificador para abrirla (en Android, el nombre del paquete).
    pub id: String,
}

/// Un programa corriendo en el equipo, para la app Monitor.
#[derive(Clone, Debug, PartialEq)]
pub struct Proceso {
    pub pid: u32,
    pub nombre: String,
    pub mem_mib: f32,
}

/// Lo que la app Monitor muestra cuando el equipo deja medirlo de verdad.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actividad {
    /// Uso de cada núcleo, de 0 a 1.
    pub nucleos: Vec<f32>,
    /// Los programas que más memoria usan, de mayor a menor.
    pub procesos: Vec<Proceso>,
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
    /// Apps del anfitrión que se pueden abrir desde Óxido OS. `None` = esta plataforma no tiene.
    fn apps_externas(&mut self) -> Option<Vec<AppExterna>> {
        None
    }
    fn abrir_externa(&mut self, _id: &str) -> bool {
        false
    }
    /// Acciones propias del equipo para el panel rápido: (identificador, texto del botón).
    fn acciones(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new()
    }
    /// Ejecuta una acción. `false` = no es mía (la atiende quien dibuja el sistema).
    fn accion(&mut self, _id: &str) -> bool {
        false
    }
    /// Uso real del procesador y programas corriendo. `None` = esta plataforma no deja medirlo.
    fn actividad(&mut self) -> Option<Actividad> {
        None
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
    /// Apps del anfitrión, leídas una vez (se vuelven a leer con `actualizar_apps`).
    externas: Option<Vec<AppExterna>>,
    externas_leidas: bool,
}

impl Equipo {
    /// Sin equipo real: todo simulado (el PC y las pruebas).
    pub fn simulado() -> Self {
        Equipo { puente: None, lectura: Lectura::default(), proxima: 0.0, brillo_puesto: None, brillo_real: false, externas: None, externas_leidas: false }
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

    /// Las apps del anfitrión (Android), ordenadas por nombre. `None` si la plataforma no tiene.
    pub fn apps_externas(&mut self) -> Option<&[AppExterna]> {
        if !self.externas_leidas {
            self.externas_leidas = true;
            self.externas = self.puente.as_mut().and_then(|p| p.apps_externas()).map(|mut l| {
                l.sort_by_key(|a| a.nombre.to_lowercase());
                l.dedup();
                l
            });
        }
        self.externas.as_deref()
    }

    /// Vuelve a preguntar por las apps del anfitrión la próxima vez.
    pub fn actualizar_apps(&mut self) {
        self.externas_leidas = false;
    }

    pub fn abrir_externa(&mut self, id: &str) -> bool {
        self.puente.as_mut().is_some_and(|p| p.abrir_externa(id))
    }

    pub fn acciones(&self) -> Vec<(&'static str, &'static str)> {
        self.puente.as_ref().map(|p| p.acciones()).unwrap_or_default()
    }

    pub fn accion(&mut self, id: &str) -> bool {
        self.puente.as_mut().is_some_and(|p| p.accion(id))
    }

    /// Uso real del procesador y programas corriendo, si el equipo deja medirlo.
    pub fn actividad(&mut self) -> Option<Actividad> {
        self.puente.as_mut().and_then(|p| p.actividad())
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

/// Tiempos de cada núcleo según `/proc/stat`: (ocupado, total) en «tics» desde el encendido.
pub fn tiempos_de_nucleos(texto: &str) -> Vec<(u64, u64)> {
    texto
        .lines()
        .filter(|l| l.starts_with("cpu") && l.as_bytes().get(3).is_some_and(|c| c.is_ascii_digit()))
        .map(|l| {
            let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            let total: u64 = v.iter().take(8).sum();
            // Reposo = columnas «idle» e «iowait».
            let reposo = v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0);
            (total.saturating_sub(reposo), total)
        })
        .collect()
}

/// Uso de cada núcleo (0 a 1) entre dos lecturas de `tiempos_de_nucleos`.
pub fn uso_entre(antes: &[(u64, u64)], ahora: &[(u64, u64)]) -> Vec<f32> {
    ahora
        .iter()
        .enumerate()
        .map(|(i, (ocupado, total))| match antes.get(i) {
            Some((o0, t0)) if total > t0 => ((ocupado.saturating_sub(*o0)) as f32 / (total - t0) as f32).clamp(0.0, 1.0),
            _ => 0.0,
        })
        .collect()
}
