# Óxido OS

Un sistema operativo de escritorio escrito en Rust para la Samsung Galaxy Tab A 10.1 (2019),
modelo SM-T510. El mismo código corre de cuatro maneras:

| Dónde | Qué es | Cómo |
|---|---|---|
| PC, en una ventana | Simulador (datos del equipo simulados) | `cargo run` |
| Tablet, sobre Android | App y pantalla de inicio de LineageOS, con datos reales | `scripts/android.sh instalar` |
| Tablet, sin Android | Único programa en pantalla, directo sobre el kernel | `scripts/directo.sh correr` |
| Emulador o tablet, como `/init` | Primer y único programa del sistema | `scripts/emulador.sh correr` · `scripts/imagen.sh` |

Las apps (Ajustes, Notas, Terminal, Dibujo, Calculadora, Archivos, Monitor, Guía tablet,
PDFCraft, Música y Gestor de apps) son las mismas en los cuatro casos.

## Qué se ha comprobado y qué no

Comprobado en la tablet real (25-12-2026, SM-T510 con LineageOS 21 de 32 bits):

- La app de Android: pantalla completa con el chip gráfico (Mali-G71, Vulkan), táctil, PDFCraft
  abriendo y dibujando PDF, Música sonando, batería/memoria/brillo reales, lista y apertura de
  las apps de Android, y vuelta con el botón Inicio. Está puesta como pantalla de inicio.
- Sin Android (detenido de verdad: sin su motor de apps, su servidor de sistema ni su compositor
  de pantalla): el kernel aceptó y envió al panel las imágenes de Óxido OS; toques por el
  dispositivo táctil del kernel, capturas del propio programa, la app Monitor mostrando el uso
  real de cada núcleo y los programas vivos, apagar y encender el panel, y la hora local correcta.
  Con Monitor animando: 8,7 ms por fotograma. Al terminar, Android vuelve a levantarse solo.
- El ensayo «como init» encerrado en una carpeta vacía: monta `/dev`, `/proc`, `/sys` y su disco
  de datos (la partición `cache`) y guarda ahí su estado.

No comprobado:

- **Nadie ha mirado la pantalla física en el modo sin Android.** Todo lo anterior se verificó por
  capturas del programa y por el registro del kernel. El orden de los colores se confirmó por dos
  fuentes (el formato que usa Android y el que usa TWRP en este panel), pero falta el ojo humano:
  `scripts/directo.sh correr 15 --prueba-pantalla` muestra barras que deben verse, de izquierda a
  derecha: blanco, amarillo, celeste, verde, magenta, rojo, azul, negro.
- **La imagen de arranque no se ha instalado ni arrancado en la tablet.** Está armada
  (`dist/oxido-recuperacion.img`) y su arranque se ensayó en el emulador, pero no en el equipo.
- En el modo sin Android no hay sonido ni manejo del Wi-Fi (se ve si hay conexión, nada más).

## Requisitos (ya instalados en este PC, en la carpeta personal)

- Rust con los objetivos `armv7-linux-androideabi`, `aarch64-linux-android` y `x86_64-linux-android`.
- SDK y NDK de Android en `~/Android/Sdk`, y un JDK (solo para la única clase Java de la app).
- QEMU y un kernel para el emulador en `~/Android/qemu`.
- El código de PDFCraft en `externos/pdfcraft` (carpeta o enlace). Es un proyecto aparte que no viene en este
  repositorio; de ahí salen el motor y el dibujante de PDF.

## En el PC

```sh
cargo run                      # el simulador
OXIDO_SIN_SONIDO=1 cargo test  # las pruebas (tocan y deslizan como una persona)
cargo run --bin oxido-directo --no-default-features -- --png foto.png --abrir pdf
                               # el dibujante por software, sin pantalla: guarda una imagen
```

## En la tablet, sobre Android

```sh
scripts/android.sh instalar    # compila para 32 bits, arma el APK (sin Gradle) e instala
scripts/tablet.sh foto a.png   # captura · tocar X Y · deslizar · registro
```

Para dejarla (o quitarla) como pantalla de inicio:

```sh
adb shell cmd package set-home-activity cl.oxido.os/.OxidoActivity
adb shell cmd package set-home-activity com.android.launcher3/.uioverrides.QuickstepLauncher
```

## En la tablet, sin Android (sin reiniciar)

Necesita `adb root`. Android se detiene, Óxido OS toma la pantalla y el táctil, y al terminar
Android vuelve solo (aunque el PC se desconecte).

```sh
scripts/directo.sh compilar && scripts/directo.sh subir
scripts/directo.sh info            # qué pantalla y entradas ve (no detiene Android)
scripts/directo.sh correr 120      # dos minutos de Óxido OS sin Android
scripts/directo.sh foto a.png      # captura · tocar X Y · salir · registro
scripts/directo.sh ensayo-inicio 60   # lo mismo, pero como primer programa del sistema
```

Para salir a mano: Volumen + y Volumen − juntos dos segundos, o «Volver a Android» en el panel
rápido (se abre tocando la barra de arriba). El botón de encendido apaga y enciende la pantalla.

## Como sistema completo: emulador e imagen de arranque

```sh
scripts/emulador.sh preparar       # compila para el PC y arma el disco de inicio
scripts/emulador.sh correr         # Óxido OS arrancando solo, en una ventana
scripts/emulador.sh prueba 25      # sin ventana: arranca, captura la pantalla y apaga

scripts/imagen.sh construir        # arma dist/oxido-recuperacion.img
scripts/imagen.sh estado           # qué hay hoy en la partición de recuperación (solo lee)
scripts/imagen.sh instalar         # ESCRIBE en la tablet (pide confirmación)
scripts/imagen.sh restaurar        # devuelve TWRP desde respaldo/recovery.img
```

La imagen va en la partición de **recuperación**, no en la de arranque, por dos razones: el
arranque normal de esta tablet ignora el disco de inicio (`skip_initramfs`), y así LineageOS queda
intacto. Encender normal = LineageOS; `adb reboot recovery` = Óxido OS. Dentro, el panel rápido
ofrece «Reiniciar en Android» y «Apagar tablet».

El respaldo de las particiones de arranque está en `respaldo/` (no va en git), con sus sumas en
`respaldo/SHA256SUMS`.

## Cómo está hecho

```
src/lib.rs          el sistema: arranque, bloqueo, escritorio, barras, panel rápido
src/apps.rs …       las apps (pdfapp.rs, music.rs, store.rs, shell.rs, keyboard.rs, guide.rs)
src/memoria.rs      lo que el sistema recuerda entre encendidos (estado.json)
src/plataforma/     el equipo real: batería, memoria, brillo, apps de Android (por JNI)
src/raster.rs       dibujante por software: triángulos de egui → píxeles, por baldosas
src/directo/        sin Android: pantalla (ION + DECON de Samsung, o framebuffer), táctil
                    (evdev), bucle principal e inicio.rs (ser el /init del sistema)
android/            el manifiesto y la única clase Java (oculta las barras, responde a Rust)
scripts/            compilar, empaquetar, probar en la tablet, emulador e imagen
```

Tres cosas de esta tablet que costó descubrir y conviene saber:

- **La orden `stop` no detiene Android en esta ROM.** El sistema la acepta, pero los procesos
  siguen vivos, dibujando y recibiendo los toques. `scripts/detener-android.sh` los termina de
  verdad (y Óxido OS además pide el panel táctil en exclusiva).

- **La pantalla no se maneja por el framebuffer.** El kernel libera esa memoria apenas Android
  dibuja. Hay que pedir memoria al asignador ION y entregarla al controlador de pantalla con la
  orden `S3CFB_WIN_CONFIG`, como hace Android (`src/directo/pantalla.rs`).
- **Reiniciar la tablet apaga la depuración USB e inalámbrica** en esta ROM: hay que volver a
  activarla a mano en Opciones de desarrollador.

## Rendimiento sin Android

Sin chip gráfico, cada píxel lo calcula el procesador. Para que alcance, `raster.rs` divide la
pantalla en baldosas de 64 px, repinta solo las que cambiaron y se salta lo que queda tapado por
fondos opacos. En la SM-T510, con Android detenido: una pantalla quieta cuesta 2–5 ms por fotograma;
con la app Monitor animando, cada fotograma tarda 8,7 ms en calcularse (unos 40 por segundo en
pantalla); repintar la pantalla entera, entre 17 y 29 ms (medido con Android aún corriendo).
