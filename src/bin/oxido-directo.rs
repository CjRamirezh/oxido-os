//! Óxido OS directo sobre el kernel Linux: sin Android y sin servidor gráfico.
//! Todo el sistema vive en la biblioteca; aquí solo se leen las opciones.

fn main() {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // Arrancado por el kernel como primer programa: no hay línea de órdenes que valga
        // (el kernel pasa restos de la suya), así que se usan las opciones de fábrica.
        if oxido_os::directo::inicio::somos_init() {
            let o = oxido_os::directo::Opciones { inicio: true, ..Default::default() };
            // `principal` no vuelve cuando todo anda bien (reinicia o apaga él mismo): si
            // vuelve, algo falló.
            oxido_os::directo::principal(o);
            oxido_os::directo::inicio::rendirse();
        }
        let args: Vec<String> = std::env::args().collect();
        match oxido_os::directo::Opciones::de_argumentos(&args) {
            Ok(o) => std::process::exit(oxido_os::directo::principal(o)),
            Err(texto) => {
                eprintln!("{texto}");
                std::process::exit(64);
            }
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    eprintln!("El modo directo solo existe sobre el kernel Linux.");
}
