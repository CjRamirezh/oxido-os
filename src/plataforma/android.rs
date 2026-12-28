//! Óxido OS como app nativa de Android/LineageOS (NativeActivity).
//! Android carga `liboxido_os.so` y llama a `android_main`.

use std::ffi::CString;
use std::os::raw::{c_char, c_int};

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// Una línea en `logcat` con la etiqueta `OxidoOS`.
pub fn logcat(texto: &str) {
    const INFO: c_int = 4;
    let tag = CString::new("OxidoOS").unwrap();
    let limpio: String = texto.chars().filter(|c| *c != '\0').collect();
    if let Ok(msg) = CString::new(limpio) {
        unsafe {
            __android_log_write(INFO, tag.as_ptr(), msg.as_ptr());
        }
    }
}

#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use crate::{OsApp, Phase};

    // Android puede destruir la actividad y volver a crearla dentro del mismo proceso (pasa al
    // elegir Óxido OS como pantalla de inicio). La biblioteca de ventanas solo admite arrancar
    // una vez por proceso: la segunda vez se termina el proceso y Android lo abre de nuevo, limpio.
    static YA_ARRANCO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if YA_ARRANCO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        logcat("la actividad se recreó en el mismo proceso: reinicio limpio");
        std::process::exit(0);
    }
    super::registrar_fallos();
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Error).with_tag("OxidoOS-lib"),
    );
    logcat("arrancando Óxido OS");

    // Los datos del sistema (apps instaladas, documentos, música) van en la carpeta privada de la app.
    let datos = app
        .internal_data_path()
        .unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp/oxido-datos"))
        .join("oxido-datos");
    logcat(&format!("datos en {}", datos.display()));

    let app_puente = app.clone();
    let mut options = eframe::NativeOptions::default();
    options.android_app = Some(app);
    // El chip gráfico de la tablet (Mali-G71) admite menos que los límites normales de wgpu:
    // se piden los mínimos, con la resolución que el chip sí soporta.
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(nuevo) = &mut options.wgpu_options.wgpu_setup {
        nuevo.device_descriptor = std::sync::Arc::new(|adapter| {
            let info = adapter.get_info();
            logcat(&format!("gráficos: {} ({:?}, {})", info.name, info.backend, info.driver_info));
            eframe::wgpu::DeviceDescriptor {
                label: Some("oxido"),
                required_limits: eframe::wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                ..Default::default()
            }
        });
    }
    // Qué equipo es este: Android dice su modelo y su nombre clave, y con eso se busca su perfil
    // (equipos/). Si no hay perfil para él, se describe con lo que el propio equipo informa.
    // `setprop debug.oxido.equipo <id>` impone uno, para probar.
    let dice = |nombres: &[&str]| -> Vec<String> { nombres.iter().filter_map(|n| propiedad(n)).collect() };
    let senas = dice(&["ro.product.vendor.model", "ro.product.vendor.device", "ro.product.model", "ro.product.device"]);
    let nombre = dice(&["ro.product.vendor.manufacturer", "ro.product.vendor.model"]).join(" ");
    let impuesto = propiedad("debug.oxido.equipo").and_then(|id| crate::perfil::por_id(&id).cloned());
    let equipo = impuesto.unwrap_or_else(|| crate::perfil::de_android(&senas, &nombre));
    logcat(&format!("equipo: {} (perfil «{}»)", equipo.linea_modelo(), equipo.id));
    crate::perfil::fijar(equipo);

    let resultado = eframe::run_native(
        "Óxido OS",
        options,
        Box::new(move |cc| {
            crate::apply_style(&cc.egui_ctx);
            let mut os = OsApp::create_in(None, datos);
            os.equipo = super::Equipo::con_puente(Box::new(PuenteAndroid { app: app_puente }));
            // `setprop debug.oxido.abrir <app>` abre una app al empezar (para pruebas desde el PC).
            if let Some(id) = propiedad("debug.oxido.abrir").as_deref().and_then(crate::AppId::from_name) {
                if os.entrar() {
                    os.open_app(id);
                }
            }
            Ok(Box::new(os))
        }),
    );
    if let Err(e) = resultado {
        logcat(&format!("eframe terminó con error: {e}"));
    }
    // Cuando la ventana se cierra no queda nada que hacer: fuera el proceso, para que la
    // próxima vez Android empiece uno nuevo.
    logcat("Óxido OS terminó");
    std::process::exit(0);
}

/// Lee una propiedad del sistema Android (`getprop`). Vacía o inexistente → `None`.
pub fn propiedad(nombre: &str) -> Option<String> {
    extern "C" {
        fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
    }
    let nombre = CString::new(nombre).ok()?;
    let mut buf = [0u8; 128];
    let n = unsafe { __system_property_get(nombre.as_ptr(), buf.as_mut_ptr() as *mut c_char) };
    if n <= 0 {
        return None;
    }
    Some(String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// Batería, Wi-Fi y brillo reales, preguntándole a Android por JNI (métodos de `OxidoActivity`).
struct PuenteAndroid {
    app: winit::platform::android::activity::AndroidApp,
}

impl PuenteAndroid {
    /// Ejecuta `f` con el entorno Java y la actividad. `None` si algo falla (queda en logcat).
    fn con_java<T>(&self, f: impl FnOnce(&mut jni::JNIEnv, &jni::objects::JObject) -> jni::errors::Result<T>) -> Option<T> {
        let vm = unsafe { jni::JavaVM::from_raw(self.app.vm_as_ptr() as *mut _) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let actividad = unsafe { jni::objects::JObject::from_raw(self.app.activity_as_ptr() as jni::sys::jobject) };
        match f(&mut env, &actividad) {
            Ok(v) => Some(v),
            Err(e) => {
                let _ = env.exception_clear();
                logcat(&format!("llamada a Android falló: {e}"));
                None
            }
        }
    }
}

impl super::Puente for PuenteAndroid {
    fn nombre(&self) -> &'static str {
        "Android"
    }

    fn leer(&mut self) -> super::Lectura {
        let mut l = super::Lectura::default();
        if let Some((total, usada)) = super::leer_meminfo() {
            l.mem_total_mib = Some(total);
            l.mem_usada_mib = Some(usada);
        }
        let texto = self.con_java(|env, act| {
            let s = env.call_method(act, "estado", "()Ljava/lang/String;", &[])?.l()?;
            let s: String = env.get_string(&jni::objects::JString::from(s))?.into();
            Ok(s)
        });
        if let Some(texto) = texto {
            leer_estado(&texto, &mut l);
        }
        l
    }

    fn brillo(&mut self, nivel: f32) -> bool {
        self.con_java(|env, act| {
            env.call_method(act, "brillo", "(F)V", &[jni::objects::JValue::Float(nivel)])?;
            Ok(())
        })
        .is_some()
    }

    fn apps_externas(&mut self) -> Option<Vec<super::AppExterna>> {
        let texto = self.con_java(|env, act| {
            let s = env.call_method(act, "apps", "()Ljava/lang/String;", &[])?.l()?;
            let s: String = env.get_string(&jni::objects::JString::from(s))?.into();
            Ok(s)
        })?;
        Some(leer_apps(&texto))
    }

    fn abrir_externa(&mut self, id: &str) -> bool {
        self.con_java(|env, act| {
            let paquete = env.new_string(id)?;
            env.call_method(act, "abrir", "(Ljava/lang/String;)Z", &[jni::objects::JValue::Object(&paquete)])?.z()
        })
        .unwrap_or(false)
    }

    fn acciones(&self) -> Vec<(&'static str, &'static str)> {
        vec![("ajustes-android", "Ajustes de Android")]
    }

    fn accion(&mut self, id: &str) -> bool {
        if id != "ajustes-android" {
            return false;
        }
        self.con_java(|env, act| {
            env.call_method(act, "ajustes", "()V", &[])?;
            Ok(())
        });
        true
    }
}

/// Interpreta el texto de `OxidoActivity.apps()`: una app por línea, «nombre<TAB>paquete».
pub fn leer_apps(texto: &str) -> Vec<super::AppExterna> {
    texto
        .lines()
        .filter_map(|l| {
            let (nombre, id) = l.split_once('\t')?;
            (!nombre.trim().is_empty() && !id.trim().is_empty()).then(|| super::AppExterna { nombre: nombre.trim().to_string(), id: id.trim().to_string() })
        })
        .collect()
}

/// Interpreta el texto de `OxidoActivity.estado()`: `bateria=66;cargando=1;wifi=1`.
pub fn leer_estado(texto: &str, l: &mut super::Lectura) {
    for par in texto.split(';') {
        let Some((k, v)) = par.split_once('=') else { continue };
        match k {
            "bateria" => l.bateria = v.parse().ok().filter(|b: &f32| (0.0..=100.0).contains(b)),
            "cargando" => l.cargando = Some(v == "1"),
            "wifi" => l.wifi = Some(v == "1"),
            "red" if !v.is_empty() => l.red = Some(v.to_string()),
            _ => {}
        }
    }
}
