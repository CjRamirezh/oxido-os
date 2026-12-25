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
        android_logger::Config::default().with_max_level(log::LevelFilter::Warn).with_tag("OxidoOS-lib"),
    );
    logcat("arrancando Óxido OS");

    // Los datos del sistema (apps instaladas, documentos, música) van en la carpeta privada de la app.
    let datos = app
        .internal_data_path()
        .unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp/oxido-datos"))
        .join("oxido-datos");
    logcat(&format!("datos en {}", datos.display()));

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
