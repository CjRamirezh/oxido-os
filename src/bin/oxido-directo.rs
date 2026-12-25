//! Óxido OS directo sobre el kernel Linux: sin Android y sin servidor gráfico.
//! Todo el sistema vive en la biblioteca; aquí solo se leen las opciones.

fn main() {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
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
