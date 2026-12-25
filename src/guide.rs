//! Contenido de la app "Guía tablet": los pasos para llevar el OS a la SM-T510 real.

pub struct Step {
    pub title: &'static str,
    pub body: &'static str,
    pub code: Option<&'static str>,
    pub warning: Option<&'static str>,
}

pub const STEPS: [Step; 10] = [
    Step {
        title: "Conoce tu tablet",
        body: "Tu Galaxy Tab A 10.1 (2019) solo Wi-Fi es el modelo SM-T510. Su nombre clave interno es \
'gta3xlwifi'. Lleva un procesador Samsung Exynos 7904 con 8 núcleos ARM de 64 bits \
(2 × Cortex-A73 a 1,8 GHz y 6 × Cortex-A53 a 1,6 GHz), GPU Mali-G71 MP2, 2 o 3 GB de RAM, \
pantalla de 10,1\" a 1920 × 1200 y batería de 6150 mAh.\n\n\
Para Rust esto significa compilar para la arquitectura aarch64 (ARMv8-A). Este simulador usa la \
misma proporción de pantalla: 1280 × 800 puntos equivalen a 1920 × 1200 píxeles a densidad 1,5.",
        code: Some("Arquitectura:  aarch64 (ARMv8-A, 64 bits)\nObjetivo Rust: aarch64-unknown-none"),
        warning: None,
    },
    Step {
        title: "Guarda tu LineageOS",
        body: "Tu tablet ya lleva LineageOS. Antes de probar un kernel propio, guarda una copia de la partición de \
arranque (boot) de LineageOS: si tu OS no arranca, volver a escribir esa copia te devuelve a LineageOS en un \
minuto, sin perder tus datos.\n\nHazlo desde el recovery (TWRP: Copia de seguridad › Boot) o, si tienes root \
activado en LineageOS, desde el PC con adb. Guarda también el .zip de LineageOS que instalaste.",
        code: Some("# con root (Opciones de desarrollador › depuración como root)\nadb root\nadb shell dd if=/dev/block/by-name/boot of=/sdcard/boot-lineage.img\nadb pull /sdcard/boot-lineage.img"),
        warning: Some("Comprueba que la copia está en tu PC antes de escribir nada en la tablet."),
    },
    Step {
        title: "Activa el desbloqueo OEM",
        body: "En Android: Ajustes › Acerca de la tablet › Información de software. Toca 7 veces 'Número de \
compilación' hasta que aparezca 'Modo desarrollador activado'.\n\nLuego ve a Ajustes › Opciones de \
desarrollador y activa 'Desbloqueo OEM'.\n\nYa hecho en tu tablet: para instalar LineageOS hizo falta este paso. \
En LineageOS, activa igualmente las Opciones de desarrollador (Ajustes › Acerca de la tablet › Número de \
compilación) y la 'Depuración USB', que usarás con adb.",
        code: None,
        warning: None,
    },
    Step {
        title: "Desbloquea el bootloader",
        body: "Apaga la tablet. Mantén pulsados Volumen arriba y Volumen abajo a la vez y conecta el cable USB \
al PC: entrarás en el modo descarga (pantalla azul de advertencia). Mantén pulsado Volumen arriba para \
entrar en la opción de desbloqueo y confirma.\n\nLa tablet se borrará y reiniciará. Repasa el asistente \
inicial, vuelve a Opciones de desarrollador y comprueba que 'Desbloqueo OEM' sigue activo y en gris.\n\nYa hecho \
en tu tablet: está desbloqueada y arranca LineageOS, así que el cargador ya acepta imágenes de arranque que no son \
de Samsung. Ese es justo el requisito para probar tu propio kernel.",
        code: None,
        warning: None,
    },
    Step {
        title: "Instala la herramienta para flashear",
        body: "Samsung no usa fastboot. Para escribir particiones necesitas Heimdall (código abierto, funciona en \
Linux, macOS y Windows) u Odin (solo Windows, no oficial). Con la tablet en modo descarga, comprueba que el PC \
la detecta.",
        code: Some("# Linux (Debian/Ubuntu)\nsudo apt install heimdall-flash\nheimdall detect\nheimdall print-pit --no-reboot"),
        warning: None,
    },
    Step {
        title: "Prepara Rust para ARM",
        body: "Instala el objetivo sin sistema operativo de Rust. Un kernel propio no usa la biblioteca estándar: \
empieza con #![no_std] y #![no_main], un pequeño punto de entrada en ensamblador que prepara la pila, y un \
script de enlace que coloca el código donde el cargador lo espera.",
        code: Some("rustup target add aarch64-unknown-none\ncargo new oxido-kernel\n# en src/main.rs:\n#![no_std]\n#![no_main]\n\ncargo build --release --target aarch64-unknown-none"),
        warning: None,
    },
    Step {
        title: "Empaqueta el kernel como boot.img",
        body: "El cargador de Samsung arranca imágenes de tipo Android boot image. Tu kernel debe llevar la \
cabecera de imagen arm64 de Linux (para que el cargador lo acepte) y empaquetarse con mkbootimg junto con el \
árbol de dispositivos (DTB) del modelo. Después se escribe en la partición BOOT.",
        code: Some("aarch64-linux-gnu-objcopy -O binary kernel.elf Image\nmkbootimg --kernel Image --dtb sm-t510.dtb -o boot.img\nheimdall flash --BOOT boot.img"),
        warning: Some("Esto sustituye el arranque de LineageOS: la tablet no entrará en LineageOS hasta que restaures la copia del paso 2. Comprueba antes con 'heimdall print-pit' el nombre exacto de la partición."),
    },
    Step {
        title: "Tu primer píxel",
        body: "El cargador deja la pantalla encendida. Si tu kernel conoce la dirección del framebuffer (aparece en \
el árbol de dispositivos o en las fuentes del kernel de Samsung para este modelo), basta con escribir colores \
en esa memoria para ver tu OS en la pantalla real. Al no tener consola serie fácil, la pantalla será tu forma \
de depurar: pinta colores distintos en cada etapa del arranque.",
        code: Some("let fb = 0x_DIRECCION_FB as *mut u32; // del device tree\nfor i in 0..(1920 * 1200) {\n    unsafe { fb.add(i).write_volatile(0x1E1E2E); }\n}"),
        warning: None,
    },
    Step {
        title: "Elige el camino realista",
        body: "Escribir drivers para el táctil, el Wi-Fi y la GPU desde cero es un proyecto de años. Como ya tienes \
LineageOS, el primer paso sin riesgo es compilar este mismo escritorio en Rust como app de Android (eframe también \
funciona en Android) y elegirlo como pantalla de inicio: la tablet arrancará directamente en Óxido OS sobre los \
drivers de LineageOS, sin tocar el arranque.\n\nMás adelante, el siguiente paso es arrancar un Linux mínimo para esta tablet (busca 'gta3xlwifi' en la wiki de postmarketOS para ver \
el estado del soporte) y ejecutar encima tu escritorio en Rust, como este simulador, directamente sobre la pantalla. Así aprovechas los \
drivers que ya existen y tu OS se ve y se comporta como el que has diseñado aquí.",
        code: None,
        warning: None,
    },
    Step {
        title: "Cómo volver a LineageOS",
        body: "Si tu kernel no arranca, entra en modo descarga (con la tablet apagada, Volumen arriba + Volumen abajo \
y conectar el USB) y escribe la copia del paso 2. LineageOS volverá con tus datos.\n\nSi algo más se rompe, \
reinstala el .zip de LineageOS desde el recovery (adb sideload) o, como último recurso, el firmware original de \
Samsung con Odin o Heimdall. Mientras el modo descarga funcione, la tablet se puede recuperar.",
        code: Some("heimdall flash --BOOT boot-lineage.img\n# o desde el recovery:\nadb sideload lineage-<versión>-gta3xlwifi.zip"),
        warning: None,
    },
];
