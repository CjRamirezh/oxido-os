//! Lo que cambia según dónde corre Óxido OS: el PC (simulador), Android/LineageOS
//! (app nativa) o la tablet sin Android (directo sobre la pantalla).

#[cfg(target_os = "android")]
pub mod android;

/// Escribe una línea en el registro del sistema: `logcat` en Android, la salida de error en el resto.
pub fn registrar(texto: &str) {
    #[cfg(target_os = "android")]
    android::logcat(texto);
    #[cfg(not(target_os = "android"))]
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
