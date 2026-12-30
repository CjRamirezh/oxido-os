//! Contenido de la app "Guía tablet": los pasos para llevar el OS a la SM-T510 real,
//! tal como se recorrieron con la tablet de la persona (diciembre de 2026).

pub struct Step {
    pub title: &'static str,
    pub body: &'static str,
    pub code: Option<&'static str>,
    pub warning: Option<&'static str>,
}

pub const STEPS: [Step; 11] = [
    Step {
        title: "Conoce tu tablet",
        body: "Tu Galaxy Tab A 10.1 (2019) solo Wi-Fi es el modelo SM-T510, nombre clave 'gta3xlwifi'. Medido en tu \
propia tablet: procesador Samsung Exynos 7904 de 8 núcleos (2 × Cortex-A73 a 1,8 GHz y 6 × Cortex-A53 a 1,6 GHz), \
gráficos Mali-G71, 2 GB de memoria (1909 MiB utilizables), panel de 1200 × 1920 píxeles (está montado en vertical) \
y batería de 6150 mAh.\n\n\
Un detalle que importa: el kernel es de 64 bits, pero tu LineageOS es de 32 bits. Por eso la app de Android de \
Óxido OS se compila para 32 bits, y el Óxido OS que corre sin Android es un programa estático de 64 bits, que no \
necesita nada de Android.",
        code: Some("Kernel:            Linux 4.4.177 (64 bits)\nLineageOS 21:      Android 14, sistema de 32 bits\nApp de Android:    armv7-linux-androideabi\nSin Android:       aarch64-linux-android, enlazado estático"),
        warning: None,
    },
    Step {
        title: "Guarda tu LineageOS",
        body: "Antes de escribir nada en la tablet, guarda una copia de las particiones de arranque. Con ellas en el PC, \
cualquier prueba se puede deshacer.\n\nYa hay una copia hecha el 25 de diciembre de 2026 en la carpeta respaldo/ del \
proyecto: boot, recovery (tu TWRP), dtb, dtbo y vbmeta, con sus sumas de comprobación. Si cambias de ROM o de \
recuperación, vuelve a hacerla.",
        code: Some("adb root\nfor p in boot recovery dtb dtbo vbmeta; do\n  adb exec-out \"dd if=/dev/block/by-name/$p bs=1M\" > respaldo/$p.img\ndone\nsha256sum respaldo/*.img"),
        warning: Some("Comprueba que la copia está en tu PC (y que las sumas calzan) antes de escribir nada en la tablet."),
    },
    Step {
        title: "Activa el desbloqueo OEM",
        body: "En Android: Ajustes › Acerca de la tablet › Información de software. Toca 7 veces 'Número de \
compilación' hasta que aparezca 'Modo desarrollador activado'. Luego, en Opciones de desarrollador, activa \
'Desbloqueo OEM'.\n\nYa hecho en tu tablet: para instalar LineageOS hizo falta este paso. Lo que sí necesitas a \
mano son las Opciones de desarrollador con 'Depuración USB' y 'Depuración como root' activadas: es como el PC habla \
con la tablet. Ojo: en tu tablet la depuración se apaga al reiniciar y hay que volver a activarla.",
        code: None,
        warning: None,
    },
    Step {
        title: "Desbloquea el bootloader",
        body: "Con la tablet apagada, Volumen arriba y Volumen abajo a la vez mientras conectas el cable USB: entras al \
modo descarga, y manteniendo Volumen arriba se desbloquea el cargador de arranque (borra la tablet).\n\nYa hecho en \
tu tablet: está desbloqueada y con la verificación de arranque desactivada, así que acepta imágenes que no son de \
Samsung. Ese es justo el requisito para arrancar tu propio sistema.",
        code: None,
        warning: None,
    },
    Step {
        title: "Óxido OS sobre Android",
        body: "El primer paso, sin riesgo: este mismo sistema compilado como app de Android y elegido como pantalla de \
inicio. La tablet enciende y muestra Óxido OS; por debajo, LineageOS pone los controladores (pantalla, táctil, \
sonido, Wi-Fi). La batería, la memoria y el brillo que ves son los reales, Música suena por los parlantes y desde \
el Gestor de apps se abren las apps de Android.\n\nPara deshacerlo: Ajustes de Android › Apps › Apps \
predeterminadas › App de inicio.",
        code: Some("scripts/android.sh instalar\nadb shell cmd package set-home-activity io.github.cjramirezh.oxido/.OxidoActivity"),
        warning: None,
    },
    Step {
        title: "Óxido OS sin Android (sin reiniciar)",
        body: "El segundo paso: Óxido OS como único programa en pantalla, hablando directo con el kernel. Se detiene \
Android (sin reiniciar), y un programa estático en Rust toma la pantalla y el táctil: cada píxel lo calcula el \
procesador, sin el chip gráfico. Al terminar, Android vuelve solo.\n\nEn esta tablet la pantalla no se maneja \
como en un PC: hay que pedirle memoria al kernel (ION) y entregársela al controlador de pantalla de Samsung, igual \
que hace Android. Para salir a mano: Volumen + y Volumen − juntos dos segundos, o 'Volver a Android' en el panel rápido.",
        code: Some("scripts/directo.sh compilar\nscripts/directo.sh subir\nscripts/directo.sh correr 120     # dos minutos sin Android"),
        warning: None,
    },
    Step {
        title: "Ensaya el arranque en el emulador",
        body: "Antes de tocar el arranque de la tablet, se ensaya en el PC: un emulador (QEMU) enciende un kernel Linux \
corriente y lo primero y único que pone a correr es Óxido OS. Así se prueba lo que solo pasa al arrancar de verdad: \
montar /dev, /proc y /sys, encontrar el disco de datos, y reiniciar o apagar al terminar.\n\nEl mismo ensayo se \
puede hacer en la tablet sin tocar su arranque, encerrando el programa en una carpeta vacía.",
        code: Some("scripts/emulador.sh preparar\nscripts/emulador.sh correr            # en una ventana\nscripts/directo.sh ensayo-inicio 60   # en la tablet, sin flashear"),
        warning: None,
    },
    Step {
        title: "Arma la imagen de arranque",
        body: "La tablet arranca imágenes 'Android boot image'. La de Óxido OS lleva el mismo kernel que ya usa tu \
tablet (sale del respaldo) y, como disco de inicio, un solo programa: Óxido OS con el nombre /init.\n\nVa en la \
partición de recuperación, no en la de arranque: el arranque normal de esta tablet ignora el disco de inicio, y \
además así LineageOS queda intacto. Encender normal = LineageOS; encender en modo recuperación = Óxido OS.\n\nEl disco de inicio va comprimido con xz porque el cargador de arranque de esta tablet solo le deja unos 16 MB: con 19 MB llegó cortado y la tablet quedó reiniciándose sin parar.",
        code: Some("scripts/imagen.sh construir    # compila y arma dist/oxido-recuperacion.img"),
        warning: None,
    },
    Step {
        title: "Instálala y arranca en Óxido OS",
        body: "Este paso sí escribe en la tablet: reemplaza TWRP por Óxido OS en la partición de recuperación. Hazlo \
mirando la pantalla, con el respaldo del paso 2 en el PC. Después, con el cable USB conectado al PC, mantén \
Encendido + Volumen arriba hasta que aparezca el logo: arranca Óxido OS sin Android.\n\nDentro de Óxido OS, el \
panel rápido tiene 'Reiniciar en Android' y 'Apagar tablet'. Si la pantalla táctil no respondiera, Volumen + y \
Volumen − juntos dos segundos reinician hacia Android.\n\nProbado en esta tablet el 25-12-2026: Óxido OS partió \
como primer programa a los 4 segundos de arrancar el kernel.",
        code: Some("scripts/imagen.sh instalar     # pide confirmación; verifica antes y después\n# luego, en la tablet: Encendido + Volumen arriba"),
        warning: Some("Pierdes TWRP mientras Óxido OS esté en esa partición (se restaura con el paso siguiente). 'adb reboot recovery' también arranca Óxido OS, pero deja guardada la orden de entrar a recuperación: con una imagen que no arranca, la tablet queda reiniciándose sin parar hasta rescatarla por el modo descarga."),
    },
    Step {
        title: "Déjalo como el sistema de la tablet",
        body: "Hasta aquí Óxido OS convive con Android y se entra a él con las teclas. Este paso lo deja como el \
sistema: encender la tablet abre Óxido OS. El arranque normal de esta tablet no usa un disco de inicio: el kernel \
monta la partición 'system' y corre su /init. Basta con que ahí esté Óxido OS. No se toca el kernel y no hay tope \
de tamaño.\n\nSe hace desde TWRP, que debe estar de vuelta en la partición de recuperación: es el resguardo. \
Primero se copia 'system' entera al PC; después se instala y se prueba: la tablet arranca Óxido OS un minuto y \
vuelve sola a TWRP, donde se lee lo que anotó. Si tres arranques seguidos fallan, el cuarto vuelve solo a TWRP. \
Desde Óxido OS, la orden 'recuperacion' en la Terminal reinicia en TWRP.\n\nProbado en esta tablet el 26-12-2026: \
Óxido OS partió como primer programa a 1,8 segundos de arrancar el kernel. El primer intento quedó reiniciándose: \
faltaban tres archivos de dispositivo en /dev (console, null, kmsg), que este kernel no pone por su cuenta.",
        code: Some("scripts/imagen.sh restaurar      # TWRP de vuelta en la recuperación\nadb reboot recovery\nscripts/sistema.sh respaldar     # copia 'system' al PC\nscripts/sistema.sh instalar      # BORRA 'system' y deja Óxido OS\nscripts/sistema.sh probar 60     # un minuto de prueba y vuelve a TWRP"),
        warning: Some("Este paso borra Android de la tablet. Se deshace con 'scripts/sistema.sh restaurar', que devuelve la partición desde la copia del PC."),
    },
    Step {
        title: "Cómo volver atrás",
        body: "Mientras Óxido OS vive en la partición de recuperación, LineageOS no se toca: arranca con un encendido \
normal, y TWRP se recupera escribiendo de vuelta su respaldo. Si Óxido OS es el sistema de la tablet, Android \
vuelve restaurando la partición 'system' desde TWRP.\n\nSi la tablet quedara reiniciándose sin parar: con el cable \
USB puesto, Encendido + Volumen arriba entra a TWRP. Y si la recuperación tampoco arranca, el modo descarga: \
Encendido + Volumen abajo hasta que la pantalla se apague, ahí Volumen arriba + Volumen abajo, y Volumen arriba \
para continuar; desde el PC, Heimdall escribe la recuperación original. Así se rescató esta tablet el 25-12-2026. \
Mientras el modo descarga funcione, la tablet se puede recuperar.",
        code: Some("scripts/sistema.sh restaurar   # devuelve Android a 'system' (desde TWRP)\nscripts/imagen.sh restaurar    # devuelve TWRP desde respaldo/recovery.img\nscripts/imagen.sh rescatar     # lo mismo, con la tablet en modo descarga"),
        warning: None,
    },
];
