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

#[cfg(feature = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use crate::{OsApp, Phase};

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
    let resultado = eframe::run_native(
        "Óxido OS",
        options,
        Box::new(move |cc| {
            crate::apply_style(&cc.egui_ctx);
            let mut os = OsApp::create_in(None, datos);
            os.equipo = super::Equipo::con_puente(Box::new(PuenteAndroid { app: app_puente }));
            // `setprop debug.oxido.abrir <app>` abre una app al empezar (para pruebas desde el PC).
            if let Some(id) = propiedad("debug.oxido.abrir").as_deref().and_then(crate::AppId::from_name) {
                os.phase = Phase::Desktop;
                os.open_app(id);
            }
            Ok(Box::new(os))
        }),
    );
    if let Err(e) = resultado {
        logcat(&format!("eframe terminó con error: {e}"));
    }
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
#[cfg(feature = "android")]
struct PuenteAndroid {
    app: winit::platform::android::activity::AndroidApp,
}

#[cfg(feature = "android")]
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

#[cfg(feature = "android")]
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
