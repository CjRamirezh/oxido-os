# Óxido OS

Un sistema operativo de escritorio escrito en Rust. Nació para la Samsung Galaxy Tab A 10.1
(2019), modelo SM-T510, que es su equipo de referencia y el único donde está probado de punta
a punta; lo propio de cada equipo vive en su perfil (ver «Otros equipos»). El mismo código
corre de cinco maneras:

| Dónde | Qué es | Cómo |
|---|---|---|
| PC, en una ventana | Simulador (datos del equipo simulados) | `cargo run` |
| Tablet, sobre Android | App y pantalla de inicio de LineageOS, con datos reales | `scripts/android.sh instalar` |
| Tablet, sin Android | Único programa en pantalla, directo sobre el kernel | `scripts/directo.sh correr` |
| Emulador o tablet, como `/init` | Primer y único programa del sistema, junto a Android (se elige con las teclas) | `scripts/emulador.sh correr` · `scripts/imagen.sh` |
| Tablet, como su sistema | Lo que el kernel arranca al encender; Android ya no está | `scripts/sistema.sh` |

Las apps (Ajustes, Notas, Terminal, Dibujo, Calculadora, Archivos, Monitor, Guía tablet,
Música, Videos, Fotos, Segunda pantalla, Gestor de apps y, si está su código, las de ArtCraft: PDFCraft, GridCraft,
WordCraft y DeckCraft) son las mismas en los cinco casos.

Sin Android el sistema hace él mismo lo que normalmente hace Android: pone los píxeles, lee el
táctil, **saca el sonido** (le entrega su firmware a los chips de audio y le habla directo a
la tarjeta de sonido del kernel), **gira la pantalla** cuando la persona gira la tablet,
leyendo su sensor de movimiento, y **se conecta al Wi-Fi** (enciende el chip, acuerda las claves
con la red y pide su dirección).

Sin Android, además, la tablet se conecta a un computador por el cable USB de dos maneras, las
dos hechas aquí y las dos cerradas mientras la persona no las abra: aparece en el administrador
de archivos para **copiarle documentos, música, videos y fotos**, y ofrece un **puerto de diagnóstico** para
verla y manejarla con `adb`.

| | |
|---|---|
| ![El escritorio](shots/escritorio.png) | ![Ajustes: acerca de la tablet](shots/ajustes.png) |
| ![Monitor](shots/monitor.png) | ![La terminal con el teclado en pantalla](shots/teclado.png) |

Hay más en `shots/`. Las pinta el propio sistema con su dibujante por software, el mismo que pone
los píxeles en la tablet sin Android; `scripts/capturas.sh` las rehace cuando cambia la interfaz.

> **Antes de instalarlo en un equipo.** El simulador y el emulador no arriesgan nada. Instalar
> Óxido OS en una tablet sí: hay que desbloquear su cargador de arranque (eso borra sus datos y
> suele dejarla sin garantía) y escribir en sus particiones, y un error puede dejarla sin sistema.
> Está probado en un solo equipo, y se entrega tal cual, sin garantía de ningún tipo (ver
> «Licencia»). Lo que hagas con tu equipo es responsabilidad tuya: guarda un respaldo y ten
> probada la manera de rescatarlo antes de escribir nada. [PORTAR.md](PORTAR.md) va de menor a
> mayor riesgo y dice qué se arriesga en cada paso.

> **In English.** Óxido OS is a tablet operating system written in Rust: a desktop-like shell
> with its own apps and its own software renderer. It runs as a simulator on a PC (`cargo run`),
> as an Android app, or as the only program on top of a Linux kernel with no Android at all,
> where it does display, touch, sound, Bluetooth, Wi-Fi and USB by itself. It is tested end to
> end on one device, the Samsung Galaxy Tab A 10.1 (2019), SM-T510. It is a one-person hobby
> project and everything in it (code, comments, documents) is written in Spanish; issues in
> English are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). Installing it on a real device
> can brick it: there is no warranty.

**Para participar:** [cómo aportar](CONTRIBUTING.md) · [código de conducta](CODE_OF_CONDUCT.md) ·
[avisar de una falla de seguridad](SECURITY.md).

## Qué se ha comprobado y qué no

Comprobado en la tablet real (SM-T510; el 25-12-2026 con LineageOS 21 de 32 bits, el 26 ya sin Android):

- **La segunda pantalla** (31-12-2026): la tablet como otro monitor de un computador con Linux,
  por el cable USB. El computador agrega una pantalla a su escritorio y la tablet la muestra: a
  1280×800, unas 55 imágenes por segundo con 32 milésimas de atraso entre que el computador
  termina de comprimir una imagen y la tablet avisa que la mostró; a 1920×1200, 58 por segundo
  con 50 milésimas. Un toque en la tablet deja el puntero del computador en el punto justo
  (probado en tres puntos), la imagen se acomoda si la tablet se gira, y al dormir la tablet o
  tocar «Salir» el computador quita la pantalla. Se puede empezar desde el computador o desde
  la tablet: con el programa del computador atento, tocar el icono «Segunda pantalla» la deja
  transmitiendo en un par de segundos, con el tamaño y el lado elegidos en la app, y si el
  computador no puede, la app dice por qué. Medido por el puerto de diagnóstico y visto en
  capturas; falta lo que solo dice una persona. Ver «La segunda pantalla».
- **Las apps de ArtCraft** (29-12-2026): con GridCraft, WordCraft y DeckCraft además de PDFCraft,
  el sistema arranca igual (primer fotograma a los 1,9 segundos de partir el kernel) y cada app
  abre su archivo de ejemplo con el motor de su proyecto: GridCraft calcula los totales de un
  libro xlsx, dibuja su gráfico y acepta una fórmula escrita con el teclado en pantalla; WordCraft pagina y dibuja
  un docx; DeckCraft muestra un pptx con sus notas y lo presenta a pantalla completa hasta el
  final, con los renglones que entran de a uno. Un documento de 100 páginas abre en 2,8
  segundos, sin detener la pantalla, y sus páginas se dibujan en menos de 0,3 cada una; una
  presentación de 13 diapositivas con fotos, lo mismo. Manejado por el puerto de diagnóstico y
  visto en capturas de la pantalla; falta el uso con el dedo de una persona y con documentos
  propios. Ver «Las apps de ArtCraft».
- **El sonido sin Android** (26-12-2026): la app Música suena por los parlantes de la tablet.
  Comprobado con el micrófono de la propia tablet, no de oído: se graba mientras suena una
  canción de notas conocidas y las notas aparecen en la grabación, a su altura y con su
  duración. Ver «El sonido».
- **Los archivos por USB** (26-12-2026): la tablet aparece en el administrador de archivos de
  un PC con Linux, con sus carpetas Documentos y Música, y se le copian, sacan, renombran,
  mueven y borran archivos y carpetas; un archivo de 4,5 GB de ida y vuelta, idéntico; los tres
  permisos (no compartir, preguntar, compartir siempre) y que bloqueada no muestre nada. Ver
  «Los archivos por USB».
- **Los datos en la partición grande** (26-12-2026): `userdata` (25 GB) formateada desde TWRP
  con `scripts/sistema.sh datos formatear`, con lo que había en la chica traído y comprobado
  archivo por archivo. El arranque la monta y recuerda todo.
- **El puerto de diagnóstico por USB** (26-12-2026): con Óxido OS como sistema, `adb` ve la
  tablet y la maneja con las órdenes propias de Óxido OS; incluye actualizar el programa del
  sistema sin pasar por la recuperación. La orden `recuperacion` de la Terminal también quedó
  comprobada, y una sesión de 78 minutos como sistema de la tablet, sin fallas.
- **La comparación con Android** (26-12-2026), en la misma tablet y con el mismo kernel: ver
  «Rendimiento». Para medir Android se restauró desde el respaldo y después se reinstaló Óxido
  OS, todo desde el PC.
- **Óxido OS como el sistema de la tablet** (26-12-2026): instalado en la partición `system`, el
  arranque normal lo pone a correr como proceso 1 a los 1,8 segundos de partir el kernel, con
  pantalla, táctil y su disco de datos. La prueba de un minuto reinició sola en TWRP y dejó su
  registro; consta en el registro del kernel y en el del sistema. El primer intento quedó
  reiniciándose sin parar: faltaban tres archivos de dispositivo en `/dev` (ver más abajo).
- **Óxido OS arrancando solo, sin Android**, desde la partición de recuperación: el kernel lo pone
  a correr como proceso 1 a los 4,4 segundos de partir. En la primera sesión corrió 8 minutos con
  uso real (táctil, apps), sin errores en el registro del kernel, y «Reiniciar en Android» devolvió
  LineageOS. Lo vio una persona en la pantalla y quedó en el registro del kernel y en el del sistema.
- La app de Android: pantalla completa con el chip gráfico (Mali-G71, Vulkan), táctil, PDFCraft
  abriendo y dibujando PDF, Música sonando, batería/memoria/brillo reales, lista y apertura de
  las apps de Android, y vuelta con el botón Inicio. Está puesta como pantalla de inicio.
- Sin Android y sin reiniciar (Android detenido de verdad): pantalla, táctil con el dedo, botones,
  la app Monitor con el uso real de cada núcleo, dormir y despertar el panel, y la hora local.
  Los colores se comprobaron a ojo con `--prueba-pantalla`. Con Monitor animando: 8,7 ms por
  fotograma. Al terminar, Android vuelve a levantarse solo.
- El ensayo «como init» encerrado en una carpeta vacía, tanto bajo Android como dentro de TWRP
  (donde Android nunca corrió): monta `/dev`, `/proc`, `/sys` y su disco de datos (la partición
  `cache`), guarda ahí su estado y deja su registro en `registro.txt`.

- **El PIN de bloqueo y el apagado de la pantalla** (28-12-2026): rechaza el PIN equivocado, acepta
  el bueno en unos 0,2 segundos, bloqueada cierra el puerto de diagnóstico, y `pin quitar` desde
  la recuperación lo saca. Bloqueada, la pantalla se apagó sola al minuto.
- **El Bluetooth, con un parlante de verdad** (28-12-2026, un Harman Kardon Onyx Studio 6): la
  tablet lo encontró, lo emparejó y lo conectó en unos tres segundos, y al reiniciarse se volvió a
  conectar sola a los 2,8 segundos de partir. Medido con el micrófono de la tablet, con tonos de
  prueba de dos y tres segundos: suenan sin cortes y desde el comienzo. Con un disco completo, una
  persona lo oyó bien, también desde lejos (sin medir la distancia). La tablet lee el volumen del
  parlante y se lo cambia: bajado al 80 %, el parlante informó 79 % al reconectarse.

- **El giro automático** (28-12-2026): con la tablet apaisada, el borde derecho arriba, la
  pantalla giró sola al arrancar; puesta en vertical, con el puerto USB abajo, volvió sola. Una
  persona la vio derecha las dos veces, y las lecturas del sensor calzan con cada posición. En el
  registro del kernel consta que el sensor se apaga al dormirse la pantalla y se enciende al
  despertar. Ver «El giro automático».

- **El Wi-Fi, con una red de verdad** (28-12-2026, un router doméstico, WPA2, en 5 GHz): el chip
  enciende en 0,2 a 0,4 segundos con una dirección física propia en vez de la de fábrica, encuentra
  las redes de las dos bandas, entra con la clave, completa los cuatro mensajes del acuerdo (consta
  en el registro del kernel) y recibe dirección, todo en menos de medio segundo. El router contesta
  el eco en unos 15 ms y un servidor público en 44. Con una clave falsa, la pantalla dice «La clave
  no es correcta». Vuelve sola a la red guardada al encender el equipo y al apagar y encender el
  Wi-Fi, y sigue conectada con la pantalla dormida. Ver «El Wi-Fi».
- **El decodificador de video por hardware** (28-12-2026): decodifica H.264 de 720p y 1080p, todos
  los cuadros; en 720p, lo que entrega coincide con lo que decodifica un PC. Ver «El video».
- **El reproductor de video** (30-12-2026), manejado por el puerto de diagnóstico: el chip de
  video entrega las imágenes de a una y con su momento (H.264 de 720p y 1080p, y HEVC), el sonido
  lleva el reloj y la imagen que está a la vista es la que toca. La imagen la pone el hardware:
  el escalador la deja del tamaño justo y girada, y la pantalla la muestra en una capa por debajo
  de la interfaz. Así un video de 30 cuadros por segundo muestra casi todos (de 1 a 9 saltados de
  cada 200); pintándolo con el procesador se saltaba la mitad. Ver «El video».
- **Lo que se ve de la tablet desde la red** (28-12-2026), revisado con `nmap` desde otro equipo de
  la misma red: sin cortafuegos, los 65 535 puertos TCP cerrados y sin respuesta al eco; con el
  cortafuegos, ninguna respuesta a nada (300 puertos probados), mientras la tablet sigue pudiendo
  salir.

Comprobado solo en el emulador (26-12-2026, QEMU con un kernel Linux 7.0):

- **La pantalla por DRM/KMS**, el camino de los kernels actuales, con tres controladores
  distintos: la tarjeta VGA del emulador (`bochs`), `virtio-gpu` y la pantalla que deja puesta el
  arranque sin controlador propio (`simpledrm`). En los tres: colores exactos (las barras de
  `--prueba-pantalla`, comparadas píxel a píxel en la captura), el sistema completo con toques,
  dormir y despertar con el botón de encendido, y apagado limpio. También el reemplazo para
  controladores que no cambian de imagen en el refresco y el de un formato de píxel rechazado.
- **El Bluetooth completo** (28-12-2026), con un chip y un parlante simulados con una pila ajena
  ([Bumble](https://github.com/google/bumble)): buscar, emparejar, tocar una canción, los botones
  del parlante, que se vaya a mitad de un tema y que vuelva solo. Ver «El Bluetooth».
- **El Wi-Fi completo** (28-12-2026), con dos radios simuladas por el kernel y, del otro lado, un
  punto de acceso WPA2 y un servidor de direcciones que no se escribieron aquí (`wpa_supplicant` y
  `busybox`): buscar, rechazar una clave equivocada, entrar con la correcta, recibir dirección y
  ruta de salida, volver sola a la red guardada tras apagar y encender, renovar la dirección y
  olvidar la red. Son los 25 pasos de `scripts/prueba_wifi.sh`. Ver «El Wi-Fi».
- En un PC real solo se comprobó la parte que mira —qué salidas y resoluciones hay—, sin tomar
  la pantalla.

No comprobado:

- **Ningún equipo real ha mostrado imagen por DRM/KMS**: ni un PC arrancando Óxido OS, ni un
  teléfono o tablet con ese tipo de kernel.
- **Del Wi-Fi en la tablet**: se probó con un solo router. Sin comprobar: redes abiertas, redes
  mixtas con cifrado antiguo, que el router cambie la clave del grupo, que el chip cambie solo de
  punto de acceso, renovar la dirección (en el emulador sí), sesiones largas, alcance y consumo.
  Lo que se ve desde la red se revisó por TCP y con eco, no por UDP. Lo único que usa la red es
  la hora, probada una sola vez con una red de verdad.
- **De la segunda pantalla**: que una persona diga cómo se ve y cómo se siente el atraso, los
  gestos con dedos de verdad (los toques se mandaron por el puerto de diagnóstico: arrastrar,
  desplazar con dos dedos y el botón derecho solo están probados en el computador, con un
  servidor X de mentira, y el gesto de tres dedos, en las pruebas del sistema), otro computador
  que no sea el de desarrollo (uno solo: tarjeta Intel, Cinnamon sobre X11), varias horas
  seguidas, y video o juegos en esa pantalla. Con Wayland no funciona. Del programa atento:
  que parta solo al iniciar sesión (`--instalar` escribe el archivo; no se ha cerrado y abierto
  una sesión para verlo), y qué pasa al desenchufar y volver a enchufar la tablet con él corriendo
(reiniciar la tablet sí se probó: se vuelve a conectar solo).
- **Del reproductor de video**: nadie lo ha mirado todavía en la pantalla de la tablet. Lo que
  hay son cuentas y capturas (ver «El video»): falta que una persona diga si se ve derecho y
  parejo, si los controles quedan bien encima y si el sonido va junto con la imagen (para eso
  está el clic del video de ejemplo). Tampoco se ha visto la carpeta Videos desde un computador,
  ni se han probado videos de verdad (de un teléfono, bajados) ni largos.
- **Los audífonos** (escrito el 28-12-2026): nadie los ha enchufado todavía a la tablet con
  Óxido OS. Probado solo en el PC: la detección, con los avisos que manda ese controlador; y el
  cambio de salida a mitad de una canción, contra una tarjeta de sonido real, pero de PC.
- **Del Bluetooth**: que los botones de volumen de un aparato real muevan el control de la tablet
  (probado contra un parlante simulado), sus botones de pausa y siguiente, el alcance en metros,
  cuánta batería gasta y otros modelos: se probó uno solo.
- **Despertar con dos toques** (escrito el 28-12-2026): nadie ha dado todavía los dos toques con
  un dedo. Consta en el registro del kernel que el panel acepta la orden, que al dormirse la
  pantalla queda en bajo consumo atento al gesto, y que al despertar con el botón sale bien de ahí.
- **Del giro automático**: las otras dos posiciones (cabeza abajo, y apaisada hacia el otro lado),
  que acostada en una mesa se quede como estaba, que no gire al sacudirla y desactivarlo en
  Ajustes. Las reglas están probadas en el PC con lecturas inventadas, no con la tablet en la mano.
- Del sonido: qué tan fuerte y limpio suena para una persona (se midió con el micrófono de la
  tablet, que dice que suena y a qué altura, no cómo), y sesiones largas de música.
- «Apagar tablet» desde Óxido OS, y que Óxido OS borre la orden de arranque que deja
  `adb reboot recovery` (está hecho y probado en el emulador, no en la tablet).
- Del puerto de diagnóstico en la tablet: el modo «Preguntar cada vez» (en el emulador sí) y
  cerrar el puerto desde Ajustes.
- De los archivos por USB: computadores con Windows o con macOS, y el administrador de
  archivos de KDE; arrastrar en la ventana misma (se probó el motor que usan los de GNOME,
  Cinnamon y XFCE, por línea de órdenes); desenchufar el cable a mitad de una copia; y elegir
  el permiso tocando en Ajustes (se eligió por el puerto de diagnóstico; la pregunta en
  pantalla sí se contestó tocando).
- Con Óxido OS como sistema: que el rescate tras tres arranques fallidos funcione en la tablet
  (en el emulador sí), la carga de la batería con Óxido OS andando, y qué hace la tablet apagada
  al enchufarle el cargador.
- Sesiones largas: consumo de batería, temperatura y memoria con el sistema corriendo por horas.

## Requisitos

Para el simulador y las pruebas basta Rust: `cargo run` y `cargo test` funcionan con solo clonar.
Lo demás hace falta según a dónde se quiera llegar:

- Para la tablet: los objetivos de Rust `armv7-linux-androideabi`, `aarch64-linux-android` y
  `x86_64-linux-android`, el SDK y NDK de Android (se buscan en `~/Android/Sdk`) y un JDK (solo
  para la única clase Java de la app).
- Para el emulador: QEMU y un kernel (se buscan en `~/Android/qemu`).
- Para rescatar la tablet por el modo descarga: Heimdall.

### Las apps de ArtCraft son opcionales

PDFCraft (PDF), GridCraft (hojas de cálculo), WordCraft (documentos de texto) y DeckCraft
(presentaciones) son proyectos aparte, de código abierto, de la suite ArtCraft
([github.com/storytold](https://github.com/storytold)), y su código no viene en este
repositorio. Sin ellos, Óxido OS es el mismo sistema con menos apps, y bastante más liviano: el
programa que arranca solo pesa 7 MB; con PDFCraft, 47; con las cuatro, 106.

Para incluirlas, el código de cada una va (carpeta o enlace) en `externos/`:

```sh
for app in pdfcraft gridcraft wordcraft deckcraft; do
  git clone https://github.com/storytold/$app externos/$app
done
# Las revisiones con que está probado:
git -C externos/pdfcraft  checkout b4486f9fa    # 13-12-2026
git -C externos/gridcraft checkout 5f6154dd     # 10-12-2026
git -C externos/wordcraft checkout bdc7fc614    # 10-12-2026
git -C externos/deckcraft checkout a198beff     # 09-12-2026
scripts/tipografias.sh                          # opcional: las tipografías de oficina (ver abajo)
```

Esos proyectos cambian a diario: con una revisión más nueva puede hacer falta ajustar lo que los
conecta (`src/pdfapp.rs`, `src/gridapp.rs`, `src/wordapp.rs`, `src/deckapp.rs`).
Con el código en su lugar:

- los scripts (`scripts/*.sh`) las incluyen solos: con las cuatro, el sistema completo; con solo
  PDFCraft, el sistema con PDFCraft. `ARTCRAFT=0` adelante de cualquiera deja fuera las tres
  nuevas, y `PDFCRAFT=0`, todas;
- a mano, se usan los otros manifiestos: `cargo run --manifest-path con-artcraft/Cargo.toml`
  (las cuatro; antes, una vez, `scripts/parches.sh`) o `--manifest-path con-pdfcraft/Cargo.toml`.

Son tres manifiestos sobre las mismas fuentes porque Cargo exige que una dependencia local
exista aunque sea opcional. Una prueba avisa si dejan de coincidir en todo lo que no son esas apps.

## Otros equipos

Lo que Óxido OS sabe de un equipo y no puede medir está en un archivo por equipo, en
`equipos/` (cómo se llama, su panel, qué camino de pantalla usar sin Android, dónde guardar,
cómo es su imagen de arranque). El programa y los scripts leen los mismos archivos;
`equipos/README.md` explica cada campo y cómo agregar un equipo.

- **El programa reconoce el equipo solo**, por cómo se presenta ante Android o ante el kernel.
  Se le puede imponer uno: `--equipo <id>`, la variable `OXIDO_EQUIPO` o, al arrancar sin
  Android, `oxido.equipo=<id>` en la línea de órdenes del kernel.
- **Un equipo sin perfil funciona igual.** Se describe con lo que él mismo informa (nombre,
  procesador, núcleos, memoria, tamaño del panel) y elige la densidad según el panel. Así
  arranca el emulador, que no tiene perfil.
- **Los scripts** trabajan para el equipo de `EQUIPO` (por defecto, `sm-t510`):
  `EQUIPO=mi-equipo scripts/android.sh`.

Qué esperar en un equipo que no sea la SM-T510:

| Camino | Qué hace falta |
|---|---|
| Simulador en el PC | Nada. `cargo run -- --equipo <id>` simula otro equipo. |
| App de Android | Android 8 o posterior. Sin root. La arquitectura sale del perfil (o `ABI=arm64-v8a`). |
| Sin Android | Root, y que el kernel ofrezca alguno de los tres caminos de pantalla (ver abajo). |
| Arranque solo | Además: cargador de arranque desbloqueado, un respaldo de su partición y su bloque `arranque` en el perfil. Hoy solo se arman imágenes con cabecera versión 1. |

Sin Android y arrancando solo, cada equipo es un caso: fuera de la SM-T510 nada de eso está
probado. El orden que sirvió aquí, de menor a mayor riesgo: `scripts/directo.sh info` (solo
mira), `--prueba-pantalla` (barras de colores), el ensayo como primer programa, y recién
entonces escribir una imagen. **[PORTAR.md](PORTAR.md) es la guía paso a paso**: qué hacer en
cada uno, qué cambia de un equipo a otro, y qué hacer cuando algo no resulta.

### Los tres caminos de pantalla sin Android

| Camino | Dónde | Estado |
|---|---|---|
| `kms` — DRM/KMS (`/dev/dri/card0`) | Los kernels actuales: PC, placas como la Raspberry Pi, teléfonos y tablets con kernel reciente. | Comprobado en el emulador con tres controladores; en ningún equipo real. |
| `framebuffer` — el clásico (`/dev/fb0`, `/dev/graphics/fb0`) | Kernels antiguos de Android y equipos sencillos. | Comprobado en el emulador. |
| `decon` — ION + DECON | Samsung Exynos con kernel 4.x. | Comprobado en la SM-T510. |

El perfil del equipo dice cuál usar (`sin_android.pantalla`). Con `auto` —lo que usa un equipo sin
perfil— Óxido OS decide solo: el de Samsung si la pantalla la maneja ese controlador; si no,
DRM/KMS; y si tampoco, el framebuffer clásico. Se puede imponer con `--pantalla <camino>` o, al
arrancar solo, con `oxido.pantalla=<camino>` en la línea de órdenes del kernel.

Por DRM/KMS se usa la parte más simple y extendida de esa interfaz: dos imágenes en memoria
corriente («dumb buffers») que se alternan en cada refresco, sin el chip gráfico. Elige sola la
tarjeta, la salida (prefiere la pantalla propia del equipo a un monitor enchufado), la resolución
propia del panel y el formato de píxel. `oxido-directo --info` muestra lo que encontró sin cambiar
nada. Si un equipo mostrara los colores cambiados, `--formato` (u `oxido.formato=`) pone otro
formato primero; `--fb /dev/dri/card1` elige otra tarjeta.

Lo que se sabe que falta para un equipo real por este camino:

- Mientras otro programa tenga el mando de la pantalla (el compositor de un escritorio, el de
  Android), Óxido OS no puede tomarla: lo dice en el registro y no dibuja. Arrancando solo no
  hay nadie más.
- No lee cómo está montado el panel (hay equipos con el panel girado): la orientación se elige
  con `--giro` u `oxido.giro=`.
- Solo formatos de 32 bits por píxel.

## En el PC

```sh
cargo run                      # el simulador (sistema base)
scripts/simulador.sh           # el simulador, con las apps de ArtCraft cuyo código esté
scripts/pruebas.sh             # todas las pruebas (tocan y deslizan como una persona)
scripts/privacidad.py          # avisa si en los archivos hay datos que no deben publicarse
scripts/capturas.sh            # rehace las capturas de shots/ (y las de las apps de ArtCraft, si están)
cargo run --bin oxido-directo --no-default-features -- --png foto.png --abrir monitor
                               # el dibujante por software, sin pantalla: guarda una imagen
```

## En la tablet, sobre Android

```sh
scripts/android.sh instalar    # compila para 32 bits, arma el APK (sin Gradle) e instala
scripts/tablet.sh foto a.png   # captura · tocar X Y · deslizar · registro
```

Para dejarla (o quitarla) como pantalla de inicio:

```sh
adb shell cmd package set-home-activity io.github.cjramirezh.oxido/.OxidoActivity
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
RAIZ=disco scripts/emulador.sh prueba        # arrancando desde un disco, como sistema instalado
TARJETA=virtio scripts/emulador.sh prueba    # con otra tarjeta de pantalla: vga, virtio o simple
PANTALLA=framebuffer scripts/emulador.sh prueba   # por otro camino de pantalla: auto, kms, framebuffer
BARRAS=1 scripts/emulador.sh prueba 8        # solo las barras de colores

scripts/imagen.sh construir        # arma dist/oxido-recuperacion.img
scripts/imagen.sh estado           # qué hay hoy en la partición de recuperación (solo lee)
scripts/imagen.sh instalar         # ESCRIBE en la tablet (pide confirmación)
scripts/imagen.sh restaurar        # devuelve TWRP desde respaldo/recovery.img
scripts/imagen.sh rescatar         # lo mismo con la tablet en modo descarga (si no arranca nada)
```

La imagen va en la partición de **recuperación**, no en la de arranque, por dos razones: el
arranque normal de esta tablet ignora el disco de inicio (`skip_initramfs`), y así LineageOS queda
intacto. Encender normal = LineageOS; encender en modo recuperación = Óxido OS. Dentro, el panel
rápido ofrece «Reiniciar en Android» y «Apagar tablet».

Para arrancar Óxido OS, con el cable USB conectado al PC, se mantiene **Encendido + Volumen
arriba** hasta que aparezca el logo. Así no queda nada guardado: si la imagen fallara, el siguiente
encendido va a LineageOS. `adb reboot recovery` también sirve, pero deja en la partición `misc` la
orden de arrancar en recuperación; Óxido OS la borra al partir, pero si la imagen no llega a
arrancar, la tablet queda reiniciándose sin parar (aviso de cargador desbloqueado, logo, y de nuevo).

Dos cosas que costó aprender (ver el historial de git del 25-12-2026):

- **El disco de inicio no puede pasar de unos 16 MB.** El cargador de arranque lo pone en
  `0x89000000` y lo que sigue queda encima. Con 19 MB llegó cortado: el kernel anotó
  «uncompression error» y se cayó al segundo. Por eso va comprimido con xz (12 MB) y
  `scripts/imagen.py` se niega a armar uno más grande que el de la recuperación original.
- **Del ciclo de reinicios se sale por el modo descarga**: Encendido + Volumen abajo hasta que la
  pantalla se apague, ahí Volumen arriba + Volumen abajo, y Volumen arriba para continuar. Con la
  tablet en ese modo, `scripts/imagen.sh rescatar` devuelve la recuperación original (TWRP) con
  Heimdall. El registro del kernel de los arranques fallidos queda en `/proc/last_kmsg`.

El respaldo de las particiones de arranque está en `respaldo/` (no va en git), con sus sumas en
`respaldo/SHA256SUMS`.

### Óxido OS como el sistema de la tablet

La imagen de recuperación convive con Android. El paso siguiente es que encender la tablet abra
Óxido OS, y para eso no hace falta tocar el kernel: el arranque normal de esta tablet no usa
disco de inicio, sino que monta la partición `system` (solo lectura) y corre su `/init`. Basta con
que `/init` sea Óxido OS. Tampoco hay tope de tamaño: el programa va entero, sin comprimir.

```sh
scripts/imagen.sh restaurar      # antes: TWRP de vuelta en la partición de recuperación
adb reboot recovery              # lo que sigue se hace desde TWRP
scripts/sistema.sh estado        # qué hay hoy en «system» (solo lee)
scripts/sistema.sh respaldar     # la copia entera al PC, verificada (3 GB)
scripts/sistema.sh instalar      # BORRA «system» y deja Óxido OS (pide confirmación)
scripts/sistema.sh probar 60     # arranca Óxido OS un minuto y vuelve solo a TWRP
scripts/sistema.sh actualizar    # más adelante: cambia solo el programa
scripts/sistema.sh restaurar     # devuelve Android a «system» desde el respaldo
```

Sin Android no hay adb, así que TWRP queda en la partición de recuperación como taller, y hay
tres formas de llegar a él: la orden `recuperacion` en la Terminal de Óxido OS, las teclas
(Encendido + Volumen arriba, con el cable puesto) y, sin que nadie haga nada, el cuarto arranque
después de tres seguidos que no llegaron a funcionar.

Lo que costó aprender: **la raíz necesita tres archivos de dispositivo en `/dev`** (`console`,
`null` y `kmsg`). Este kernel no le abre una consola a su primer programa ni monta `/dev` por su
cuenta; sin `/dev/null`, el programa muere antes de empezar («Attempted to kill init…
exitcode=0x00007f00» en el registro del kernel) y la tablet queda reiniciándose. El disco de
inicio de la imagen de recuperación ya los llevaba; `scripts/sistema.sh` ahora los crea, y el
emulador (`RAIZ=disco scripts/emulador.sh prueba`) arranca en esas mismas condiciones para que
no vuelva a pasar inadvertido.

**Los datos** (los ajustes y las carpetas Documentos, Música, Videos y Fotos) van en otra partición, la que
nombra el perfil. Conviene la grande del equipo, que viene con el formato y los datos de
Android; se deja lista una vez, también desde TWRP:

```sh
scripts/sistema.sh datos              # qué hay en la partición de datos del perfil (solo lee)
scripts/sistema.sh datos formatear    # la BORRA y la deja en ext4 (pide confirmación)
scripts/sistema.sh datos traer cache  # copia lo que Óxido OS tenía en otra partición
```

Si esa partición no se puede montar (no se formateó todavía), Óxido OS usa la de reserva del
perfil y sigue recordando sus ajustes; ahí cabe poco.

En la tablet de referencia quedó así desde el 26-12-2026: `system` con Óxido OS, sus datos en
`userdata` (25 GB, con `cache` de reserva), la recuperación con TWRP, la partición de arranque
sin cambios, y Android respaldado en el PC (su sistema; los datos de Android se borraron al
formatear `userdata`).

## La pantalla de bloqueo y el PIN

Sin PIN, la pantalla de bloqueo solo evita toques por accidente: se abre deslizando. En Ajustes ›
Seguridad se le pone un **PIN de 4 a 12 números**. Viene sin PIN.

![El teclado del PIN](shots/pin.png)

- **Qué protege**: que quien tome la tablet entre por la pantalla, o por el cable. Bloqueada con
  PIN, el puerto de diagnóstico solo deja hacer lo mismo que puede hacer con el dedo quien la
  tiene en la mano: ver la pantalla de bloqueo, tocarla, dormirla, reiniciarla. Leer o escribir
  archivos, el registro, abrir apps o cambiar el programa del sistema esperan a que la
  desbloqueen. Mientras alguien escribe el PIN, el puerto no entrega la imagen de la pantalla
  (se vería qué tecla se toca). Tampoco se puede contestar «¿Dejar pasar a este computador?» sin saber el PIN.
- **Qué no protege**: los datos no van cifrados. Quien arranque la tablet en su recuperación
  puede leerlos, y puede quitar el PIN. Y un computador al que ya se le dejó ver los documentos
  los sigue viendo hasta que se saque el cable.
- **Los errores cuestan**: tras cinco seguidos hay que esperar 30 segundos, y cada error más
  alarga la espera, hasta una hora. Cada intento se anota en el disco antes de comprobarlo, y al
  encender la espera parte de nuevo: apagar la tablet no sirve para saltársela.
- **Cómo se guarda**: no se guarda el PIN, sino el resultado de una cuenta lenta (Argon2id, con
  19 MiB de memoria) y una sal al azar, en `bloqueo.json`. Un PIN corto igual se puede adivinar
  con ese archivo en la mano; lo que defiende la pantalla es la espera. El puerto de diagnóstico
  no entrega ese archivo ni con la tablet desbloqueada.
- **Si el archivo se daña**, la tablet no se abre sola: queda bloqueada.
- **Si se olvida**, se quita desde la recuperación, sin perder nada más:
  `scripts/sistema.sh pin quitar`.

La pantalla **se apaga sola** a los 5 minutos sin uso, y al apagarse se bloquea. Un momento antes
baja la luz, y un toque la devuelve. El rato se elige en Ajustes › Pantalla (de 1 a 30 minutos, o
nunca); en la pantalla de bloqueo es de un minuto como mucho. La música sigue sonando. Las
órdenes del puerto de diagnóstico cuentan como uso, salvo `estado`.

**Despertar con dos toques.** Apagada, la pantalla se enciende con el botón de encendido o con dos
toques seguidos en ella (se desactiva en Ajustes › Pantalla). El panel táctil de la tablet trae el
gesto: se le pide por un archivo de su controlador (`aot_enable`, que apareció en la lista de
órdenes que el propio controlador publica en `/sys/class/sec/tsp/cmd_list`), y al dormirse la
pantalla queda en bajo consumo, atento solo a eso; cuando lo ve, lo avisa como una tecla. Va en el
perfil del equipo (`sin_android.doble_toque`).

## El puerto de diagnóstico: manejar el equipo por USB

Sin Android no hay adb: un equipo corriendo Óxido OS se ve desde el PC igual que uno apagado. El
puerto de diagnóstico lo resuelve. Óxido OS se presenta por el cable como un dispositivo que la
herramienta `adb` reconoce, y habla su protocolo él mismo, sin Android ni TWRP. No es un
intérprete de Unix: entiende sus propias órdenes y nada más.

| Para | Orden |
|---|---|
| Saber cómo está | `adb shell estado` |
| Leer lo que anotó el sistema, o el kernel | `adb shell registro` · `adb shell kernel` · `adb shell kernel anterior` (lo que el kernel guardó del arranque anterior, si guarda algo: sirve cuando el equipo se reinició solo) |
| Ver qué lee el sensor de movimiento | `adb shell movimiento` · `adb shell movimiento 2` |
| Manejar el Wi-Fi | `adb shell wifi` · `adb shell wifi buscar` · `adb shell "wifi conectar casa = la clave"` |
| Ver la pantalla | `adb exec-out captura > foto.png` |
| Tocarla | `adb shell tocar 600 960` · `adb shell deslizar 600 1500 600 400` |
| Escribir | `adb shell texto hola` · `adb shell intro` |
| Abrir una app, volver al inicio, bloquear | `adb shell abrir terminal` · `inicio` · `atras` · `bloquear` |
| Copiar archivos de su carpeta de datos | `scripts/usb.sh llevar a.txt` · `scripts/usb.sh traer registro.txt` |
| Cambiar el programa del sistema | `scripts/usb.sh actualizar` |
| Usar la tablet como otro monitor | `scripts/segunda_pantalla.py` (ver «La segunda pantalla») · `adb shell pantalla` dice cómo va |
| Reiniciar | `adb reboot` · `adb reboot recovery` |

`adb shell ayuda` las lista todas, y `scripts/usb.sh` envuelve las más usadas y verifica las
copias (`suma` llega hasta archivos de 256 MiB: sumar uno más grande tarda más de los 5
segundos que `adb` espera sin que lo atiendan). Los puntos de `tocar` y `deslizar` son píxeles
de la captura. Cada orden devuelve su
código de salida (0 = resultó), así que sirven en scripts.

**Cada orden tiene nombre en español y en inglés**, y contesta en el idioma en que se pidió:
`estado` o `status`, `captura` o `screenshot`, `tocar` o `tap`, `deslizar` o `swipe`, `abrir` o
`open`, `leer` o `read`… `adb shell help` las lista en inglés. Lo mismo vale para los nombres de
las apps (`abrir notas`, `open notes`), para `scripts/usb.sh` y para los comandos de la Terminal
del sistema.

**Es una puerta, y viene cerrada.** Un PC conectado puede ver la pantalla, manejar el equipo,
leer y cambiar sus datos y hasta reemplazar el programa del sistema. Por eso se abre en el
equipo, en Ajustes › Conexiones, y tiene tres posiciones:

- **Cerrado**: el equipo ni siquiera se anuncia por el cable.
- **Preguntar cada vez**: `adb` lo ve como «unauthorized» hasta que la persona acepta en la
  pantalla del equipo. No se recuerdan los PC aceptados: pregunta en cada conexión.
- **Siempre abierto**: para desarrollar.

Con PIN y la tablet bloqueada, ninguna de las tres deja pasar (ver «La pantalla de bloqueo y el
PIN»): `adb` conecta, pero las órdenes contestan que hay que desbloquearla.

Mientras hay un PC conectado, la barra de estado y la pantalla de bloqueo lo dicen.

Lo que no hace: `adb push` y `adb pull` (para copiar están `llevar` y `traer`), `adb logcat`,
`adb install`, ni una sesión interactiva (`adb shell` a secas). Y vive dentro de Óxido OS: si el
sistema no llega a arrancar, no hay puerto; para eso sigue estando la recuperación.

Un defecto conocido (visto el 29-12-2026, dos veces de dos): una orden que se demora unos 5
segundos en contestar vuelve vacía, y la conexión de `adb` se corta y se rearma sola unos
segundos después. Se vio con `medir copia`, que pasado el primer minuto de encendida tarda más
que eso; con menos repeticiones (`medir copia 5`) contesta bien. No se sabe de dónde salen esos
5 segundos: la espera que el puerto le da al sistema es de 10. Una sospecha, sin comprobar
(31-12-2026): la herramienta `adb` del computador le da 5 segundos al equipo para recibir cada
envío, y mientras el hilo del puerto espera la respuesta de una orden no recibe nada; si en ese
rato el computador quiere mandar algo más, se cansa y corta. Se vio lo mismo al escribir la
segunda pantalla, cada vez que el puerto se quedaba esperando al decodificador.

Comprobado en la tablet real el 26-12-2026: `adb devices` la muestra como `oxido-sm-t510`;
estado, capturas y manejo de la pantalla; archivos de varios megabytes de ida y vuelta con suma
verificada (unos 20 MB por segundo); y `scripts/usb.sh actualizar`, que reemplazó el programa
del sistema (46 MB), reinició y dejó la tablet respondiendo a los 34 segundos, sin pasar por la
recuperación. Lo que costó: por USB, `adb` manda un envío vacío detrás de cada envío cuyo largo
es múltiplo exacto de 512 bytes, y tomarlo por un corte dejaba colgada la conversación al copiar
archivos grandes. En el emulador no aparece, porque ahí el puerto va por un puerto serie.

Por dentro: el kernel ofrece la parte «dispositivo» de USB (FunctionFS, lo mismo que usan
Android y TWRP). `src/directo/puerto/canal.rs` describe una interfaz ADB con dos tuberías,
`adb.rs` habla el protocolo y `ordenes.rs` tiene las órdenes. Un hilo aparte atiende al PC; lo
que necesita la pantalla se lo pide al bucle principal entre un fotograma y otro. En el
emulador va por un puerto serie:

```sh
PUERTO=1 scripts/emulador.sh correr
adb connect 127.0.0.1:5557 && SERIE=127.0.0.1:5557 scripts/usb.sh estado
```

## Los archivos por USB: la tablet en el administrador de archivos

Con el cable puesto, la tablet aparece en el administrador de archivos del computador, como
aparece un teléfono, y se le copian y sacan documentos, música y videos arrastrando o con copiar y
pegar. No hace falta ningún programa en el computador ni saber de `adb`.

**Qué ve el computador:** cuatro carpetas de la tablet, Documentos, Música, Videos y Fotos, y
nada más. Ni el sistema, ni sus ajustes. (Las de Videos y Fotos se agregaron el 30-12-2026 y
todavía no se han visto desde un computador: las otras dos, sí.) Son las mismas que muestra la app Archivos (Tablet ›
home › usuario) y las que usan PDFCraft, Música y Videos: lo que llega por el cable aparece ahí, con un aviso en pantalla
(«Llegó «contrato.pdf» a Documentos»), y lo que se guarda ahí se puede sacar. Una canción
copiada a Música aparece en la app Música, también si va dentro de una carpeta: un disco completo
queda junto y en su orden.

**Es otra puerta, distinta del puerto de diagnóstico, y también viene cerrada.** Se abre en
Ajustes › Conexiones › Archivos por USB:

- **No compartir**: la tablet no ofrece sus archivos por el cable.
- **Preguntar cada vez**: al conectarse un computador, la tablet pregunta en pantalla si se le
  muestran los documentos. Vale hasta que se desenchufa.
- **Compartir siempre**: cualquier computador que se enchufe los ve.

En los dos últimos la tablet tiene que estar **desbloqueada** en el momento en que el computador
entra: enchufar una tablet bloqueada muestra un dispositivo vacío, y las carpetas aparecen al
desbloquearla. Una vez adentro, el computador sigue viéndolas aunque la pantalla se bloquee (si
no, una copia larga se cortaría); mientras tanto la barra de estado dice «USB: un computador
viendo tus archivos». Desde el puerto de diagnóstico es `adb shell compartir preguntar`, y
desde la recuperación, `scripts/sistema.sh documentos preguntar`.

Por qué así y no como un pendrive: un pendrive le entrega el disco entero al computador, que ve
todo lo que hay en él y, mientras lo usa, la tablet no puede. Con el protocolo de los teléfonos
(MTP) la tablet sigue siendo la dueña: el computador pide «muéstrame esta carpeta», «toma este
archivo», y la tablet decide qué muestra. Además, el kernel de la SM-T510 ni siquiera trae la
función de pendrive (lo dice `scripts/kernel.py`).

Lo que se cuida, y está en las pruebas (`src/tests_archivos_usb.rs`, contra un computador de
mentira que imita cómo viajan los paquetes USB):

- **Nada sale de las carpetas compartidas.** Los nombres que manda el computador se aceptan solo
  si son un nombre suelto (sin `/` ni `..`), y nunca se sigue un enlace simbólico.
- **Un archivo a medio llegar no aparece.** Se recibe en una carpeta aparte y se pone en su
  lugar cuando llegó entero. Si se corta el cable o se cancela la copia, no queda nada.
- **No se pisa lo que existe**, y el computador no puede llenar el disco: siempre queda una
  reserva para el sistema.
- **Los archivos no pasan por la memoria**: van por trozos del cable al disco. Copiar 40 MB no
  le cambia la memoria al sistema.
- **Lo que manda el computador no es de fiar.** Un dato mal formado se rechaza; y si aun así
  algo fallara de forma imprevista, se anota y se sigue atendiendo, sin botar el sistema.

Comprobado en la tablet real el 26-12-2026, desde un PC con Linux, con el motor de archivos que
usan los administradores de GNOME, Cinnamon y XFCE (gvfs), manejado por línea de órdenes: la
tablet aparece sola como «Oxido OS · SM T510»;
bloqueada no muestra nada y al desbloquearla aparecen Documentos y Música; archivos de 0 bytes
a 40 MB de ida y de vuelta con suma verificada, incluidos los tamaños que calzan justo en
paquetes de USB (40 MB en 1,5 segundos, unos 25 MB por segundo); uno de 4,5 GB, también
idéntico en los dos sentidos (unos 20 MB por segundo sostenidos, lo que escribe el disco de la
tablet, sin que la memoria del sistema cambie); carpetas dentro de carpetas, nombres con
tildes, espacios y otros alfabetos; renombrar, mover, reemplazar, borrar; guardar directo en la
tablet y leer sin copiar; cancelar una copia a la mitad en los dos sentidos; un archivo que no
cabe (se rechaza antes de empezar); los tres permisos, y la pregunta contestada con «Permitir»
y con «No permitir». En la tablet: el aviso de llegada, la app Archivos mostrando lo copiado,
un PDF abierto en PDFCraft desde ahí y una canción copiada a Música apareciendo en la app.

Lo que costó, y conviene saber:

- **El kernel de la SM-T510, tal como viene, puede caerse si se lee el dato del pedido de
  cancelar**: el equipo entero deja de responder y se reinicia, sin que el kernel alcance a
  anotar nada. Costó cuatro reinicios dar con ello; lo mostró una bitácora grabada a disco
  línea por línea. La causa se encontró después, en el controlador USB del kernel, y se
  corrigió con un parche: ver [kernel/sm-t510](kernel/sm-t510/README.md), «Defectos
  conocidos». Con un kernel que lleva el parche (el que corre hoy la tablet), Óxido OS acepta
  el pedido como manda el protocolo. Con cualquier otro no lee ese dato: rechaza el pedido,
  toma nota de que el computador quiso cancelar y deja la copia a medias cuando llega su orden
  siguiente.
- **Un envío que calza justo en paquetes completos se cierra con un paquete vacío**, y el
  computador no escucha la respuesta mientras no se lo reciban. Contestar sin leerlo deja a los
  dos esperándose un minuto.
- **El largo que anuncia un archivo de 4 GB o más no es de fiar.** No cabe en los 32 bits que
  tiene para decirlo, y el computador con Linux lo manda recortado: 4,5 GB se anunciaban como
  205 MB. Creerle era quedarse con el comienzo del archivo y botar el resto. Lo que vale es
  dónde termina de verdad el envío.

Lo que le falta:

- **Lo que cambia en la tablet mientras el computador mira** (un archivo borrado desde la app
  Archivos) no se le avisa: lo ve al volver a entrar.
- **Las fechas.** Se conservan si el computador las manda; el de Linux no las manda, y el
  archivo queda con la hora en que llegó.
- Al cancelar una copia que sale de la tablet, a veces la tablet se desenchufa y se enchufa
  sola del cable (es la manera sana de soltar lo que quedó a medio mandar en este kernel).

Por dentro: `src/directo/usb.rs` arma el dispositivo USB, que ahora puede llevar una o dos
interfaces (los documentos y el puerto de diagnóstico; el computador las ve como un solo
equipo). `src/directo/archivos_usb/mtp.rs` es el protocolo, sin nada de USB, y `mod.rs` lo
conecta con el cable y con la regla de quién pasa. Si algo anda mal con el cable en otro
equipo, dejar un archivo `depurar-archivos-usb` en su carpeta de datos enciende una bitácora
(`archivos-usb.log`) que se graba línea por línea y sobrevive a una caída.

## El sonido

Sin Android no hay servicio de sonido, ni la capa del fabricante, ni sus archivos de rutas.
Óxido OS hace él mismo las cuatro cosas que hacen falta para que la app Música suene:

1. **Entregar el firmware.** El amplificador de los parlantes y el procesador de sonido de la
   SM-T510 no funcionan sin un programa propio que el kernel les carga al arrancar. El kernel
   no lo trae: lo busca en el disco y, si no lo encuentra, se lo pide a un programa del sistema
   y lo espera un minuto. En Android ese programa es `ueventd`; aquí es Óxido OS
   (`src/directo/firmware.rs`), que monta solo para leer la partición donde el fabricante lo
   dejó (`vendor`) y atiende los pedidos. El firmware no se copia ni se reparte: se usa el que
   el equipo ya tiene. Por eso **la partición `vendor` no se toca**.
2. **Armar el camino.** Dentro del equipo el sonido puede ir a muchos lados. Se elige fijando
   controles del mezclador; cuáles, lo dice el perfil del equipo (`sonido` en
   `equipos/sm-t510.json`). Los ajustes de partida son los de Android en esa tablet; el camino
   al parlante no: el de Android pasa por una salida que alimenta un servicio del fabricante, y
   aquí la salida principal va directo al amplificador con tres controles.
3. **Decodificar** el archivo a muestras, con Symphonia: WAV, MP3, FLAC, Ogg Vorbis y AAC
   (M4A), entre otros. Si la canción viene a una frecuencia que la salida no acepta (en esta
   tablet, las de 22 050 Hz no sonaban), se convierte en el propio sistema
   (`src/sonido/remuestreo.rs`).
4. **Escribir las muestras** a la salida al ritmo en que suenan, hablándole al kernel
   directamente (`src/sonido/alsa.rs`: ALSA sin biblioteca, solo sus órdenes). Lo hace un hilo
   aparte, para que la música no dependa de lo que esté dibujando la pantalla; por eso sigue
   sonando, y pasa sola a la canción siguiente, con la pantalla dormida.

**Los audífonos** (sin comprobar todavía en la tablet). El kernel avisa cuando se enchufan, por
el mismo camino que los botones (`src/directo/tactil.rs`). Al ponerlos, la canción sigue por
ellos; al sacarlos se pausa, para que no se ponga a sonar por los parlantes sin que nadie lo
pida. Tienen su propio volumen, que parte más bajo (40 %), y su tope es el que usaba Android en
esa tablet. El botón del cable pausa y sigue, también con la pantalla dormida. Para cambiar de
salida se cierra la que estaba, se deshace su camino en el mezclador y se arma el otro (`pasos`
en `src/sonido/mod.rs`); en el cambio se pierde menos de una décima de segundo de música.

El volumen es el de la app y los botones de la tablet. La música llega copiándola a la carpeta
Música desde un computador (ver «Los archivos por USB»).

**Cómo se comprobó que suena, sin nadie escuchando.** El puerto de diagnóstico tiene órdenes de
sonido, y dos de ellas se complementan: `sonido tono` toca una nota por el parlante y `sonido
oir` graba con el micrófono de la tablet. Se graba mientras suena y se busca la nota en la
grabación:

```sh
adb shell sonido                 # tarjeta, salidas, firmware entregado, último tono
adb shell sonido controles spk   # los controles del mezclador que tengan «spk» en el nombre
adb shell "sonido fijar ABOX SIFS1 = SPUS OUT0"
adb shell sonido oir 4 ; adb shell sonido tono 2 ; sleep 5
adb exec-out leer oido.wav > oido.wav      # y a mirar qué notas trae
```

Con eso, el 26-12-2026 en la tablet: el tono de 880 Hz aparece en la grabación justo los dos
segundos que dura, dos mil veces sobre el ruido de fondo; una canción de prueba de tres notas
(660, 990 y 1320 Hz, tres segundos cada una) tocada desde la app Música sale con sus tres notas
y su duración, en WAV, MP3, FLAC, Ogg y M4A, a 48 000, 44 100 y 22 050 Hz, en uno y dos canales;
bajar el volumen con los botones baja la intensidad medida, la pausa deja silencio y retoma
donde iba, y con la pantalla dormida la lista sigue avanzando. `adb shell estado` dice qué
canción suena y por dónde va.

Así se dio con el camino, además: los ajustes de Android copiados tal cual encendían los
amplificadores pero la grabación seguía en silencio; probando controles con `sonido fijar` y
grabando cada intento apareció el que suena.

Lo que falta: comprobar los audífonos en la tablet, sonidos del sistema, y una app que use el
micrófono (el de los audífonos tampoco se usa).
El volumen se baja en las muestras, no en el amplificador. Y que alguien lo escuche: el
micrófono dice que suena y a qué altura, no qué tan bien.

## El Bluetooth

Audífonos y parlantes, sin Android y sin ayuda del kernel: el de la tablet no trae Bluetooth, solo
una puerta para hablarle al chip (`/dev/scsc_h4_0`). Todo lo demás —buscar, emparejar, cifrar,
comprimir la música y mandarla a su ritmo— lo hace Óxido OS, en Rust, en `src/bluetooth/`.

Se maneja en Ajustes › Conexiones, y el interruptor también está en el panel rápido. Con un audífono
conectado, la música sale por ahí, con su propio volumen; si se desconecta, queda en pausa en vez de
seguir por el parlante. Los botones del audífono (tocar, pausar, siguiente, anterior, volumen)
manejan la app Música. El último usado se vuelve a conectar solo.

Por el puerto de diagnóstico: `adb shell bluetooth` dice cómo está, y `bluetooth encender`,
`apagar`, `buscar`, `conectar`, `desconectar`, `olvidar` y `tono` hacen lo mismo que Ajustes.

**Seguridad.** Viene apagado. Encendido:

- La tablet nunca aparece cuando otros buscan, y solo atiende a los aparatos ya emparejados.
- Nada se empareja sin que la persona lo haya pedido. Si el otro aparato muestra un número, hay que
  compararlo; un audífono, que no tiene pantalla, se acepta sin número, como en cualquier teléfono.
- Sin cifrado no pasa nada, y se rechazan las claves de menos de 7 bytes (el ataque KNOB) y las de
  prueba.
- Si un aparato deja de reconocer a la tablet se avisa, en vez de emparejarlo otra vez por su cuenta.
- Las claves quedan en `bluetooth.json`, que el puerto de diagnóstico no entrega ni deja cambiar.
- Si el equipo se reinicia justo al encender el chip, la próxima vez no lo enciende solo.

**Lo que no hace.** Teclados y ratones, el micrófono de los audífonos, llamadas, mandar archivos, los
aparatos que solo hablan Bluetooth de bajo consumo, y códecs que no sean SBC (el que todos entienden).

**El volumen.** Si el aparato lo permite, hay uno solo: sus botones mueven el de la tablet y el de la
tablet mueve el suyo. Al conectarse manda el del aparato. Si no lo permite, cada uno lleva el suyo.

**El comienzo de las canciones.** Un parlante en reposo tarda en despertar y se traga lo primero que
le llega: el que se probó perdía entre 0,5 y 0,8 segundos. Por eso, al empezar a sonar se mandan 0,8
segundos de silencio antes de la música.

**Probarlo sin radio.** `scripts/parlante_virtual.py` simula el chip y un parlante. Con él,
`PARLANTE=1 PUERTO=1 scripts/emulador.sh correr` arranca el sistema completo con un parlante cerca.

## El Wi-Fi

Sin Android, Óxido OS enciende el chip, busca redes, entra a la que la persona elija y pide su
dirección de internet. El kernel trae el controlador del chip y sabe cifrar; lo demás —lo que en
otros Linux hacen `wpa_supplicant` y un cliente de DHCP— está hecho aquí, en Rust, en `src/wifi/`.

Se maneja en Ajustes › Conexiones, y el interruptor también está en el panel rápido. Al tocar una
red con clave aparece el campo para escribirla; después queda guardada y la tablet vuelve a entrar
sola cuando la tenga al alcance. El modo avión apaga el Wi-Fi y el Bluetooth sin cambiar lo que
estaba elegido. En la barra de arriba, las barras dicen con cuánta fuerza llega la red.

Por el puerto de diagnóstico: `adb shell wifi` dice cómo está, y `wifi encender`, `apagar`,
`buscar`, `conectar <red> [= <clave>]`, `desconectar` y `olvidar <red>` hacen lo mismo que Ajustes.
`wifi probar` manda un eco («ping») a la salida de la red, o a la dirección que se le diga, y dice
cuánto tardó en volver.

**Qué redes.** Las de clave compartida WPA2, que son las de las casas (también las mixtas con WPA3
o con la primera WPA), y las abiertas. No las que solo aceptan WPA3, ni las de empresa (usuario y
clave por persona), ni las ocultas. Tampoco WEP ni la primera WPA sola: ya no protegen nada.

**Seguridad y privacidad.** Viene apagado. Encendido:

- **La tablet no se presenta con su dirección física de fábrica**, que la identifica para siempre
  y sale por el aire en cada búsqueda. Usa una al azar que elige la primera vez (queda en
  `wifi-direccion`, en la carpeta de datos: borrándola, pasa a ser otro equipo).
- **No se guarda la clave que se escribe**, sino la clave maestra que sale de ella y del nombre de
  la red: sirve para esa red y ninguna otra. Queda en `wifi.json`, que el puerto de diagnóstico no
  entrega ni deja cambiar.
- **A una red abierta no se vuelve a entrar sola**: cualquiera puede levantar una con el mismo
  nombre. Y en la lista se avisa que lo que viaja por ella no va cifrado.
- Al acordar las claves, la red repite qué seguridad ofrece: si no es lo mismo que anunciaba
  cuando se la encontró (alguien tratando de rebajarla), no se sigue. Un mensaje repetido no hace
  poner de nuevo una clave ya puesta (el ataque KRACK), y uno sin firma a mitad de conexión no bota
  las claves vigentes.
- Al pedir dirección la tablet dice lo mínimo: su dirección física y nada más. No manda su nombre
  ni qué sistema es.
- Solo IPv4: el kernel armaría solo direcciones IPv6 con la dirección física adentro, y por ahora
  se le dice que no.
- **Desde la red, la tablet no dice nada.** Ningún programa de Óxido OS escucha en la red, así que
  lo único que se alcanza desde afuera es el kernel. Antes de encender el Wi-Fi se le pone un
  cortafuegos (`src/wifi/cortafuegos.rs`): lo que llega sin que la tablet lo haya pedido se bota
  sin contestar, y solo pasan las respuestas a lo que ella mandó. Además se le dice al kernel que
  no conteste el eco, que no acepte que otro equipo le cambie la ruta y que descarte lo que llegue
  con remitente falso. Si el kernel de un equipo no trae cortafuegos, queda lo demás y se anota.

**Lo que esto no cubre.** El kernel de la tablet es un Linux 4.4 que su fabricante dejó de
mantener: los errores que tenga en lo que sí mira de cada paquete (y los del firmware del chip,
que oye todo lo que hay en el aire) siguen ahí, igual que cuando la tablet tenía Android. Lo que
cambia es que arriba del kernel no hay casi nada que atacar: ni servicios, ni navegador, ni
programas que abran lo que llega por la red.

**Cómo se averiguó**, en la SM-T510. El kernel ofrece la interfaz `wlan0`, apagada. Lo que hacía
Android para encenderla está en programas cerrados del fabricante, pero el controlador (`scsc`, de
Samsung) es código abierto, y leyéndolo:

- Encender la interfaz basta para que el chip parta: el controlador le carga sus ajustes él mismo.
  Los busca en rutas fijas pensadas para Android (`/vendor/etc/wifi/…`) y las resuelve para el
  programa que da la orden, así que se da desde un hilo que por un instante ve la partición del
  fabricante como `/vendor`. Es el mismo arreglo que ya usaba el Bluetooth: es el mismo chip.
- La dirección física la saca de tres lugares, en orden: un archivo del kernel
  (`/sys/wifi/mac_addr`), un archivo de fábrica (`/efs/wifi/.mac.info`) y, si no hay ninguno, una
  que arma con el número de serie del procesador. Android usaba el segundo. Óxido OS escribe en el
  primero la suya; sin eso, saldrían por el aire tres bytes del número de serie.
- De ahí en adelante es el Wi-Fi corriente del kernel (`nl80211`), el mismo de cualquier Linux. Lo
  que el chip no hace es acordar las claves: le pasa los mensajes al sistema y espera que le
  entreguen el resultado.

- Al presentarse a la red, el chip no manda letra por letra los datos de seguridad que se le
  piden: les cambia algo. Y al acordar las claves hay que repetir exactamente lo que se mandó, o
  el router rechaza la firma como si la clave estuviera mala. Costó una conexión fallida con la
  clave correcta. El kernel cuenta qué mandó el chip: se usa eso (lo mismo que hace
  `wpa_supplicant`). En el emulador no aparece, porque ese otro controlador no cambia nada.

Lo que anota el kernel al conectarse (`adb shell kernel`) dice qué mensaje de claves llegó y cuál
salió: así se vio que el chip transmite los que arma Óxido OS.

**Probarlo sin red.** `scripts/prueba_wifi.sh` arranca el emulador con dos radios simuladas
(`mac80211_hwsim`): una es el Wi-Fi de Óxido OS, y en la otra se levanta un punto de acceso WPA2 con
el `wpa_supplicant` y el `busybox` del PC, que no comparten una línea con este código. Después
maneja a Óxido OS por su puerto de diagnóstico y revisa cada paso. `WIFI=1 PUERTO=1
scripts/emulador.sh correr` deja lo mismo andando para probar a mano (red «oxido-prueba», clave
«clave de prueba 1»).

**La hora por la red.** Es lo primero que usa la conexión (`src/wifi/hora.rs`). Sin Android
nadie más pone el reloj: el equipo arranca con la hora de su reloj de respaldo, que se corre con
los días. Con el Wi-Fi conectado, el sistema le pregunta la hora a un servidor público
(`pool.ntp.org`) al conectarse y después una vez al día, y corrige el reloj si está corrido en
más de medio segundo; deja además esa hora en el reloj de respaldo, para el próximo arranque. Son
dos preguntas cortas hechas aquí: una al servidor de nombres que entregó la red (el sistema no
tenía hasta ahora cómo buscar un nombre) y otra al servidor de hora. En la pregunta no va la
hora del equipo sino un número al azar; la respuesta no viene firmada, así que una hora que no
puede ser se descarta, y nada del sistema depende de la hora para decidir en qué confiar. Se
apaga en Ajustes › Conexiones («Poner la hora por la red»), donde también se ve lo último que
pasó; viene encendido. Probado en el PC contra un servidor de nombres y uno de hora de mentira,
y una vez en la tablet con una red de verdad (30-12-2026): a los pocos segundos de conectarse
anotó que el reloj iba 1,3 s adelantado y lo corrigió. Sin comprobar: que el reloj de respaldo
conserve esa hora tras apagar, la consulta diaria, y qué pasa en una red que no deja salir.

**Lo que falta.** Darle más uso: conectarse es la base, y lo único que usa la red por ahora es
la hora. Tampoco hay WPA3, redes ocultas ni IPv6, y la dirección física es una por equipo, no una
por red.

## El video

La app **Videos** muestra los videos de la carpeta Videos (la que se ve por USB, junto a
Documentos y Música) y los reproduce: pausa, una barra para ir a cualquier momento, diez segundos
atrás o adelante, pantalla completa, y al volver a abrir un video sigue donde quedó (también
después de apagar la tablet). Abre las dos clases de archivo corrientes: MP4 (también `.m4v` y
`.mov`, y los MP4 «en pedazos» que dejan las transmisiones) y Matroska (`.mkv`), con video H.264
o HEVC, que es como graban los teléfonos y como viene casi todo lo que se baja. El sonido se oye
si viene en AAC, MP3, Vorbis o FLAC; muchas películas en `.mkv` lo traen en AC-3 o DTS, y esas
se ven sin sonido. Un video grabado con el teléfono de costado o parado se muestra derecho.
Si junto al video hay un archivo de subtítulos con su mismo nombre (`pelicula.srt`, o
`pelicula.es.srt`; también `.vtt`), se muestran sobre la imagen, con un botón para esconderlos. Archivos también los abre ahí («Abrir en Videos»).

| | |
|---|---|
| ![La lista de videos](shots/videos.png) | ![Un video con sus controles](shots/video.png) |

**Cómo está hecho.** Son cuatro piezas, cada una reemplazable (`src/video/`):

1. **Leer el archivo** (hecho aquí; `contenedor.rs` reconoce la clase por sus primeros bytes). Un
   MP4 (`mp4.rs`) guarda las imágenes comprimidas en cualquier orden y trae aparte unas tablas que
   dicen dónde está cada una, cuándo se muestra y desde cuáles se puede empezar a mirar; uno «en
   pedazos» trae una tabla chica delante de cada pedazo. Un Matroska (`mkv.rs`) no trae tablas:
   las imágenes vienen en tandas, intercaladas con el sonido, y se van encontrando al leer; para
   saltar trae un índice, y si no lo trae se busca la tanda mirando el comienzo de cada una. Como
   los archivos vienen de fuera, nada de lo que dicen se cree sin revisarlo: unas pruebas les
   cambian bytes al azar miles de veces y los lectores nunca se caen ni se quedan pegados.
2. **Decodificar**. En la tablet lo hace el chip de video, sin gastar procesador (más abajo). En el
   simulador del PC lo hace el programa `ffmpeg`, si está instalado: sirve para probar todo lo
   demás sin la tablet. Un equipo sin ninguna de las dos cosas guarda los videos y dice que no
   puede reproducirlos.
3. **Tenerlas listas**. Un hilo aparte lee y decodifica por adelantado, pocas imágenes (cuatro:
   cada una pesa 1,4 MB en 720p), y quien dibuja saca la que toca según el reloj. Si una llega
   tarde, se salta.
4. **El reloj lo lleva el sonido.** El sonido de un video lo toca el mismo motor de la app Música,
   que ya entendía estos archivos; la imagen lo sigue. Es así y no al revés porque un cuadro que
   se salta no se nota, y un corte en el sonido se oye siempre. Por eso mismo, la salida de sonido
   es una sola: poner un video detiene la música, y poner una canción deja el video en pausa.

**Quién pone la imagen en la pantalla.** El decodificador entrega las imágenes como viaja el
video: una hoja con el brillo de cada punto y otra, de la mitad del tamaño, con el color (NV12).
Hay que pasarlas a rojo, verde y azul, llevarlas al tamaño de la pantalla y, con la tablet
acostada, girarlas. Hay dos caminos:

- **Con el hardware del equipo** (en la tablet). Un chip, el escalador, hace las tres cosas de una
  vez y deja la imagen lista en una memoria; el controlador de pantalla la muestra en una capa
  propia, por debajo de la interfaz, sin que nadie la copie. El dibujante deja en ese lugar un
  hueco transparente, y lo que va encima (los controles) se mezcla en la pantalla misma. Con el
  video corriendo y los controles escondidos, el dibujante no tiene nada que hacer. Detalles en
  «El escalador y la capa de video».
- **Con el procesador** (el simulador del PC, un equipo sin escalador, o si el escalador falla:
  el sistema cambia solo de camino). El dibujante (`src/raster.rs`) pinta la imagen directo desde
  el formato del video: en una pasada pasa a colores, cambia el tamaño mezclando los puntos
  vecinos y gira. Lo que queda debajo del video no se pinta.

Las capturas (`adb exec-out captura`) no ven la capa del equipo: para que igual muestren el
video, lo pintan aparte con el procesador y le ponen la interfaz encima.

**Otras cosas que hace:** cada video de la lista lleva una miniatura, una imagen suya de un poco
más allá del comienzo, que saca otro hilo sin detener la pantalla; con un video corriendo la
pantalla no se apaga sola; si se apaga con el
botón, si se sale de la app o si se sacan los audífonos, el video queda en pausa; los botones del
cable de los audífonos y los de un parlante Bluetooth pausan y saltan diez segundos.

**Qué está comprobado.** En el PC, con 36 pruebas que corren solas: los lectores contra videos
hechos con `ffmpeg` (un MP4 con imágenes fuera de orden y sonido, el mismo «en pedazos», en
Matroska con y sin índice, otro en HEVC y otro cuyo sonido dura más que la imagen); los
subtítulos; el reproductor entregando cada imagen a su hora, saltar, el final, las
miniaturas, el hueco del dibujante, la app entera manejada a toques y el sistema pintado como en
la tablet, con `ffmpeg` decodificando de verdad.

En la tablet (30-12-2026), por el puerto de diagnóstico, con el video de ejemplo y videos de
prueba de ocho segundos:

| Video | El chip, sin mostrar | Mostrado: imágenes saltadas |
|---|---|---|
| H.264 1280×720 a 30 | 239 por segundo | de 1 a 6 de unas 220 |
| H.264 1920×1080 a 30 | 109 por segundo | de 1 a 7 de unas 230 |
| HEVC 1280×720 a 30 | 273 por segundo | de 5 a 9 de unas 230 |
| H.264 1280×720 a 60 | | de 10 a 88 de unas 450 |
| H.264 1280×720 a 60, girado un cuarto | | de 3 a 42 de unas 450 |

El chip entregó siempre todas las imágenes, en orden y con su momento. Lo que se salta es al
mostrar: a 30 por segundo, casi nada; a 60 todavía es disparejo de una pasada a otra, y parte de
esas pasadas fue con el sonido saliendo por un parlante Bluetooth, que también ocupa procesador.
Pintando con el procesador, el mismo video de 30 por segundo se saltaba 199 de 360: pintar un
cuadro toma 20 ms y llevarlo a la pantalla girada otros 21, y hay 33 para cada uno. Subirles la
frecuencia a los procesadores no cambió eso.

Un `.mkv` y un MP4 «en pedazos» (los dos sin sonido, 720p a 30) también se reprodujeron ahí:
16 y 2 imágenes saltadas de unas 160, el primero con sus subtítulos a la vista.

**Nadie lo ha visto todavía en la pantalla**: todo lo anterior son cuentas del propio sistema,
la imagen que deja el escalador traída al PC (colores, tamaño y giro correctos) y capturas.

Para repetirlo: `adb shell reproducir Videos/<archivo>` lo abre, `adb shell reproducir` dice
cómo va (por dónde, qué imagen está a la vista, cuántas se saltaron), `adb shell video
Videos/<archivo>` lo decodifica entero sin mostrarlo y anota el ritmo, `adb shell medir video`
dice cuánto tarda el procesador en pintar una imagen, `adb shell reproducir capa no` (o `si`)
cambia de camino para comparar, y `adb shell reproducir capa foto` guarda como `capa.png` la
próxima imagen que deje el escalador. El video de ejemplo que trae la app sirve para lo que
ninguna orden puede medir: un punto recorre una línea y llega a su marca justo cuando suena un
clic, una vez por segundo.

**Lo que falta.** Que una persona lo mire y lo oiga; que a 60 cuadros por segundo sea parejo;
el sonido en AC-3 y DTS, y los videos en VP9 (los `.webm`); los subtítulos que vienen dentro
del propio archivo (hoy solo los de un archivo aparte); elegir entre varias pistas de sonido; y descontar el atraso de un parlante Bluetooth, que suena
un poco después de lo que la tablet cree. La imagen todavía se copia una vez, del decodificador
a la memoria del escalador: los dos chips podrían compartirla.

### El escalador y la capa de video

Son dos piezas del equipo que Android usa juntas, y que aquí se manejan sin él:

- **El escalador** (`src/directo/escalador.rs`). El kernel lo ofrece como otro dispositivo de
  video de Linux (`exynos5-scaler:m2m`), de los que convierten de memoria a memoria: entra la
  imagen del decodificador y sale en colores, del tamaño pedido y girada. Tres cosas de su
  controlador que no son evidentes, leídas en su código: el cambio de tamaño lo calcula una sola
  vez, al pedirle lugar para sus colas, así que todo (tamaños, recorte, giro) tiene que estar
  dicho antes; el tamaño de salida es el final, ya girado; y la cuenta de colores viene puesta en
  la de la televisión de siempre, no en la de alta definición.
- **La capa** (`src/directo/pantalla.rs`). El controlador de pantalla de Samsung compone hasta
  cuatro ventanas, apiladas por su número. La interfaz va en la de más arriba, ahora mezclada
  según la transparencia de cada píxel; el video, en la de abajo, por un canal que no cambia el
  tamaño (por eso el escalador entrega el tamaño exacto). Cada entrega a la pantalla describe la
  escena entera, así que cada imagen nueva del video se entrega junto con la interfaz que ya
  estaba. Y el sistema ya no se queda esperando el refresco de la pantalla después de cada
  entrega: espera recién cuando necesita escribir de nuevo.

Qué chip es el escalador lo dice el perfil del equipo (`sin_android.escalador_de_video`).

### El chip de video

El procesador de la tablet trae un chip que decodifica video sin gastar procesador. Óxido OS lo
usa sin Android (`src/directo/video.rs`). El kernel lo ofrece como un dispositivo de video
corriente de Linux (`s5p-mfc-dec0`, V4L2), y en principio bastaría con las órdenes de siempre. No
bastó, por cuatro cosas de este kernel que salieron leyendo su controlador y probando:

- **Samsung cambió una constante de la interfaz de video de Linux** (el máximo de hojas por
  imagen, de 8 a 17). Con eso cambia el tamaño de la estructura con que se dice el formato, y el
  número de la orden lleva ese tamaño adentro: las órdenes de formato corrientes contestan «orden
  inapropiada».
- Para las imágenes no acepta memoria suya: hay que traérsela, de la que el kernel reparte para
  compartir entre chips (ION, la misma de la pantalla), una por hoja.
- No dice de la manera corriente si una memoria que devuelve trae imagen: hay que preguntárselo
  aparte, con una pregunta propia.
- El final del video se le avisa con una marca propia en el último trozo, y ese trozo no puede ir
  vacío: lleva la marca de fin del propio H.264. (Vacío, el chip decodificaba otra vez los restos
  de un cuadro anterior y entregaba un cuadro de más.)

El firmware del chip lo carga el kernel desde la partición del fabricante, igual que los del sonido.
El momento de cada imagen viaja en el campo de la hora, que este controlador copia de lo
comprimido a lo decodificado (así está en su código; en la tablet falta verlo). Si no fuera
así, el reproductor se arregla igual: las imágenes salen en orden, y les reparte los momentos.

Medido en la SM-T510 el 28-12-2026, con la prueba que le pasa un archivo H.264 crudo entero
(`adb shell video <archivo.h264> [n]`), con videos de 120 cuadros (con cuadros intermedios):

| Video | Cuadros que salen | Ritmo |
|---|---|---|
| 1280×720 | 120 de 120 | 227 por segundo |
| 1920×1080 | 120 de 120 | 133 por segundo |

Para saber si lo que sale está bien, el video de 720p se decodificó también en un PC por software
y se compararon cuadros sueltos (el primero, varios del medio y los dos últimos): coinciden, salvo
el redondeo al pasar a colores (48 dB). Del de 1080p solo se contaron los cuadros.

## La segunda pantalla: la tablet como otro monitor

Con la tablet conectada por el cable USB y el puerto de diagnóstico abierto, hay dos maneras de
empezar.

**Desde la tablet**, tocando el icono **Segunda pantalla**. Para eso el computador tiene que
tener corriendo el programa que la atiende:

```sh
scripts/segunda_pantalla.py --esperar      # se queda atento al pedido de la tablet
scripts/segunda_pantalla.py --instalar     # eso mismo, solo, en cada inicio de sesión (y desde ahora)
scripts/segunda_pantalla.py --desinstalar  # lo quita y lo detiene
```

Con el programa atento, abrir la app es pedir: en un par de segundos la tablet pasa a ser una
pantalla del computador. La app deja elegir el tamaño (cómoda, 1280×800, o nítida, 1920×1200)
y a qué lado de la pantalla principal queda la tablet, y lo recuerda. Si no hay ningún
computador atento, o si el computador no pudo (no tiene una salida de video libre, por
ejemplo), la app lo dice. Al salir se vuelve a la app, y «Conectar» lo pide de nuevo. Un
pedido vale 15 segundos: si en ese rato nadie lo toma, se olvida. El programa atento sigue ahí
si la tablet se desenchufa o se reinicia, y no deja que haya dos a la vez. `--instalar` deja un
archivo en la carpeta de inicio automático del escritorio (`~/.config/autostart`); no toca nada más.

**Desde el computador**, sin nada instalado:

```sh
scripts/segunda_pantalla.py                  # 1280×800, a la derecha de la pantalla principal
scripts/segunda_pantalla.py --nitida         # 1920×1200: un punto del PC por cada punto de la tablet
scripts/segunda_pantalla.py --lado izquierda # o arriba, o abajo
scripts/segunda_pantalla.py --espejo         # sin pantalla nueva: repite la principal
scripts/segunda_pantalla.py --medir          # dice cada segundo cuántas imágenes van y con qué atraso
```

El escritorio del computador gana una pantalla, y esa pantalla es la tablet: se le arrastran
ventanas como a cualquier monitor. La tablet se despierta sola y la muestra entera, sin barras
ni nada de Óxido OS encima. **Los toques mueven el puntero del computador**: un dedo es el
botón izquierdo (tocar, arrastrar), dos dedos desplazan, y un toque corto con dos dedos es el
botón derecho. **Para volver a Óxido OS**, tocar con tres dedos: aparece un letrero con el botón
«Salir» (también sale los primeros segundos). Se termina igual con Ctrl+C en el computador,
durmiendo la tablet o desenchufando el cable; en todos los casos el computador quita la pantalla
y sus ventanas vuelven a la principal. Si al programa lo matan y la pantalla queda puesta:
`scripts/segunda_pantalla.py --quitar`.

Con 1280×800 las letras y las ventanas se ven de un tamaño parecido al de un notebook (la
tablet agranda la imagen a toda su pantalla); con `--nitida` todo se ve más chico y más nítido,
y pesa más. Si la tablet se gira a vertical, la imagen se acomoda con franjas arriba y abajo.

**Qué necesita el computador:** una sesión X11 (con Wayland no funciona), `xrandr`, `ffmpeg`,
`adb` y, para los toques, `python3-xlib`. Y una salida de video sin nada enchufado (un HDMI
libre, por ejemplo): la pantalla nueva se «enciende» sobre esa salida, sin monitor. Eso lo
aceptan las tarjetas Intel con el controlador corriente de Linux; con otras tarjetas puede que
no, y entonces queda `--espejo`. Comprimir gasta procesador del computador: a 60 imágenes por
segundo, medio procesador con la tarjeta de video (VAAPI, lo que se elige solo si funciona) y
uno entero con `--codificador x264`; con `--cuadros 30`, la mitad.

**Es una puerta más del puerto de diagnóstico**, con sus mismas llaves: hay que tenerlo abierto
(y aceptar al computador, si está en «Preguntar cada vez»), y con la tablet bloqueada con PIN no
se abre. Mientras dura, la tablet no se apaga sola; si se bloquea, termina. Lo que el computador
puede hacer por aquí es mostrar una imagen y recibir toques, que es menos de lo que ya puede
hacer por el puerto.

### Qué se midió (31-12-2026, en la SM-T510)

| | 1280×800 | 1920×1200 (`--nitida`) |
|---|---|---|
| Imágenes mostradas por segundo (de 60 enviadas) | 54 a 56 | 57 a 58 |
| Atraso, del compresor del PC a la pantalla de la tablet | 32 ms (peor: 60) | 50 ms (peor: 60) |
| Lo que tarda la tablet en decodificar cada imagen | 9 ms | 17 ms |

El atraso es el que mide el propio programa: desde que una imagen sale del compresor hasta que
vuelve el aviso de la tablet de que ya está en su pantalla. No incluye capturar y comprimir en
el computador (más o menos una imagen: 17 ms), y nadie lo ha medido con una cámara. Con la
pantalla quieta viajan unos 0,3 megabits por segundo; el cable da para cientos.

Lo demás que se comprobó ese día está en «Qué se ha comprobado y qué no», arriba. `adb shell
pantalla` dice cómo va una transmisión, y al terminar queda una línea en el registro con las
cuentas (recibidas, decodificadas, mostradas, cuánto tardó el decodificador).

### Cómo está hecho

En el computador, `scripts/segunda_pantalla.py`: `xrandr` pone la pantalla, `ffmpeg` la captura
y la comprime en H.264 sin imágenes que dependan de las siguientes, y el programa le habla al
servidor de `adb` para abrir en la tablet un servicio propio, `pantalla:<ancho>x<alto>`. Los
toques los convierte en puntero con XTEST. Si la tablet va atrasada, deja de sacarle imágenes a
`ffmpeg` (nunca hay más de tres en camino): salen menos por segundo, pero lo que se ve no es viejo.

El programa atento abre otro servicio, `pantalla:espera`, por el que solo viaja el pedido de la
tablet (y de vuelta, si algo salió mal, el motivo). No pasa por el bucle del sistema ni cuenta
como uso: tenerlo atento no impide que la tablet se duerma.

En la tablet, `src/segunda.rs` y un agregado al protocolo del puerto (`adb.rs`): hasta ahora
cada canal era una orden con su respuesta; este queda abierto, con datos en los dos sentidos.
La tablet le habla al computador cuando este le da la ocasión (por eso, sin video, el programa
manda un paso vacío cada 8 milésimas: así los toques no esperan). Un hilo decodifica con el chip
de video y deja siempre la última imagen; mostrarla es el mismo camino del reproductor de video:
el escalador la agranda y la gira, y la pantalla la pone en una capa propia, bajo la interfaz.
La tabla de lo que viaja está al comienzo de `src/segunda.rs`.

Dos cosas del chip de video que costó saber, las dos leídas en el código de su controlador:

- Por omisión retiene cada imagen hasta que llega la siguiente, por si el video trae imágenes
  fuera de orden. Para video en vivo se le pide que no (`sin_retener`, un control propio de este chip).
- No avisa cuando hay una imagen lista: quien espera ese aviso se queda esperando. Lo único que
  avisa es que terminó con un trozo comprimido, que es casi el mismo momento. Antes de saberlo,
  cada imagen esperaba 40 milésimas y la transmisión iba a 24 por segundo, acumulando atraso.
  (El reproductor de video esperaba igual; como decodifica por adelantado, no se notaba.)

Probar sin la tablet: `cargo test --lib segunda` (el protocolo, el hilo con un decodificador de
mentira, la imagen en pantalla, los toques y el pedido desde la app) y
`scripts/segunda_pantalla.py autoprueba` (el lector de lo que escribe `ffmpeg`, los gestos del
puntero y cómo se lee el pedido).

Sin hacer: que funcione por Wi-Fi, que el teclado en pantalla de la tablet escriba en el
computador, toques de verdad en el computador (hoy son puntero: no hay pellizco para agrandar),
el sonido, y que el decodificador y el escalador compartan la memoria (hoy cada imagen se copia
dos veces, y es lo que más pesa a 1920×1200).

## Las fotos

La app **Fotos** muestra las imágenes de la carpeta Fotos (la cuarta que se ve por USB): JPEG,
PNG, GIF, WebP y BMP, en una cuadrícula de miniaturas, también las que estén en carpetas adentro.
Al tocar una se ve en grande: se pasa a la de al lado deslizando o con las flechas, se acerca con
dos dedos, con dos toques o con los botones, se gira y se ve a pantalla completa. Las fotos de
cámara salen derechas (las cámaras guardan la foto siempre acostada y anotan cómo estaba tomado
el aparato). Archivos también las abre ahí («Abrir en Fotos»).

| | |
|---|---|
| ![La cuadrícula de fotos](shots/fotos.png) | ![Una foto en grande](shots/foto.png) |

Abrir una foto de cámara es trabajo de verdad (doce millones de puntos), así que nada de eso se
hace en el hilo que dibuja: las miniaturas las saca un hilo aparte, con poca prisa, y la foto que
se abre se lee en otro. Las miniaturas quedan además guardadas en el disco (`cache/fotos` en la
carpeta de datos, fuera de lo que se ve por USB), para no sacarlas de nuevo en cada encendido;
como el nombre con que se guardan sale del tamaño y la fecha del archivo, si la foto cambia su
miniatura vieja deja de valer sola. Para mostrarla, una foto se achica a 2560 puntos de lado
mayor: entera ocuparía 48 MB de memoria, y la pantalla tiene dos millones de puntos.

Leer los formatos es trabajo de la biblioteca `image`, con un tope de memoria para que un archivo
dañado, o hecho para eso, no pueda pedir más de la cuenta. La primera vez la carpeta trae dos
imágenes de ejemplo, pintadas por el propio programa.

Comprobado en el PC, con pruebas que corren solas: cada formato, una foto de cámara de pie, una
grande, una con transparencia, archivos que no son imágenes, las miniaturas y su guardado, y la
app manejada a toques. En la tablet (30-12-2026), por el puerto de diagnóstico: la cuadrícula
con sus miniaturas y una imagen de 4000×3000 abierta en grande; la miniatura tardó 0,8 s y
abrirla, 1,9 s. Falta que una persona la use con el dedo, con fotos de cámara de verdad, y ver
cómo se siente acercar y correr la imagen, que hoy pinta el procesador. No hay todavía borrar,
compartir ni presentación de diapositivas, y un GIF animado se ve quieto.

## El giro automático

La pantalla gira sola cuando se gira la tablet. Sin Android, eso es leer el sensor de movimiento
(un acelerómetro) directo del kernel y decidir qué borde de la pantalla quedó hacia arriba.

Se desactiva en Ajustes › Pantalla («Rotación automática») o en el panel rápido. El botón «Girar»
sigue sirviendo: lo que se gira a mano se respeta hasta que la tablet se gire de verdad.

Para que no moleste, no decide de inmediato:

- Acostada en una mesa (a menos de 24° de la horizontal) se queda como estaba.
- En diagonal también: para cambiar hay que pasar de los 60° hacia el lado nuevo.
- La posición nueva tiene que mantenerse medio segundo, y mientras se mueve o se sacude no cuenta.

Con la pantalla apagada o el giro desactivado, el sensor queda apagado. Al despertar se decide de
nuevo: si la tablet se giró mientras dormía, la pantalla aparece como estaba y gira en menos de un
segundo.

**Cómo se averiguó.** El kernel de la tablet presenta el sensor como un dispositivo de entrada más
(`accelerometer_sensor`), pero apagado y sin decir cómo se usa. Lo que hacía Android con él está
en una biblioteca cerrada del fabricante; no hizo falta abrirla:

- El kernel es código abierto, y el controlador del sensor (`lis2ds`, para el chip LIS2DS de
  STMicroelectronics), tal como está publicado para esta familia de procesadores, muestra que se enciende escribiendo un 1 en su archivo `enable`, que el
  ritmo va en `poll_delay` en nanosegundos (200 ms como máximo), y que cada lectura llega como
  tres movimientos relativos (X, Y, Z) más la hora en otros dos códigos.
- El mismo código fija la escala en ±4 g, que según la hoja de datos del chip son unas 8197
  unidades por g. Medido con la tablet quieta: entre 8130 y 8160.
- Los ejes no se pueden deducir: dependen de cómo está soldado el chip. Se averiguaron poniendo la
  tablet en dos posiciones conocidas y leyendo qué eje marcaba. En esta tablet coinciden con los
  de la pantalla: X hacia el borde derecho, Y hacia el de arriba y Z hacia quien la mira.

Todo eso quedó en el perfil del equipo (sección `movimiento`). `adb shell movimiento` muestra el
sensor, su última lectura y qué borde da por puesto arriba; `adb shell movimiento 2` lo enciende
dos segundos y lista cada lectura, que es lo que hace falta para llenar esa sección en otro
equipo (ver [PORTAR.md](PORTAR.md)).

Por dentro: `src/movimiento.rs` tiene las reglas, sin leer ni escribir nada, y
`src/directo/acelerometro.rs` abre el sensor en un hilo aparte que despierta al sistema solo
cuando la decisión cambia.

Lo que no usa: el mismo chip cuenta pasos y detecta inclinación y movimiento por su cuenta, y el
kernel los ofrece como otros dispositivos de entrada. Tampoco se usa la calibración de fábrica
(el controlador la busca en una partición que Óxido OS no monta); para saber qué borde está arriba
no hace falta.

## Las apps de ArtCraft

Cuatro apps de Óxido OS son en realidad la interfaz de tablet de cuatro programas de la suite
ArtCraft: la pantalla está hecha aquí (para el dedo y las 10,1 pulgadas), y el trabajo con los
archivos lo hace el código de cada proyecto, compilado dentro del mismo programa. No corren
como programas aparte ni necesitan red.

| App | Para qué | Qué usa del proyecto | Abre | Escribe |
|---|---|---|---|---|
| PDFCraft | leer, buscar y organizar PDF | su motor y su dibujante de páginas | pdf | pdf |
| GridCraft | hojas de cálculo | su motor entero: abrir, calcular, editar, deshacer, guardar | xlsx, xlsm, xls, xlsb, ods, csv, tsv | xlsx |
| WordCraft | leer documentos de texto | sus lectores de formatos, su paginador y su dibujante | docx, doc, odt, rtf, Markdown, html, txt | (solo lee) |
| DeckCraft | ver y presentar diapositivas | sus lectores, su dibujante y su control de la presentación | pptx, ppsx, ppt, pps, deckcraft | (solo lee) |

| | | |
|---|---|---|
| ![GridCraft](shots/gridcraft.png) | ![WordCraft](shots/wordcraft.png) | ![DeckCraft](shots/deckcraft.png) |

Las cuatro miran la carpeta Documentos, la misma que se ofrece por USB: un archivo copiado desde
un computador aparece en la biblioteca de su app. Desde la app Archivos, un archivo de esos
tipos ofrece «Abrir en…» la app que corresponde. Cada app deja un archivo de ejemplo la primera
vez; los de GridCraft y WordCraft los escribe la tablet con el propio motor, y el de DeckCraft
viene hecho (`src/ejemplos/`, con las órdenes de DeckCraft que lo arman).

**GridCraft.** La cuadrícula y los gráficos se dibujan aquí; cada cambio es una orden del motor (`cell.set`,
`edit.undo`, `file.saveAs`…). Se toca una celda, se escribe arriba y se acepta; con Intro se
sigue en la celda de abajo. Las fórmulas se pueden escribir a la española (`=SUMA(B4:B9)`,
argumentos con punto y coma, coma decimal) o como las guarda el motor (`=SUM(B4:B9)`), y «12,5»
se entiende como número. Guarda en xlsx; un libro que vino de xls, ods o csv se guarda como un
xlsx nuevo, sin tocar el original.

**WordCraft** es un lector: el documento se pagina entero al abrirlo y cada página se dibuja
cuando aparece, con miniaturas, esquema de títulos, búsqueda y zoom.

**DeckCraft** muestra las diapositivas con sus notas y las presenta a pantalla completa, tapando
las barras del sistema: tocar la derecha avanza, la izquierda vuelve, y la equis termina. Respeta
los pasos de cada diapositiva (lo que «entra» con un clic) y salta las ocultas.

Lo que hay que saber:

- **Los números se muestran a la inglesa** (punto decimal, coma de miles): el motor de GridCraft
  todavía no sabe mostrarlos de otra manera. Las funciones en español que traduce son las más
  usadas (SUMA, PROMEDIO, SI, CONTAR, BUSCARV y otras diez); el resto, con su nombre en inglés.
- **Lo que GridCraft muestra de un libro**: los datos, las fórmulas, los colores de fondo, la
  negrita, los bordes de las celdas, las celdas combinadas y los gráficos (el motor decide qué
  formas van, con los datos del momento; aquí se pintan). Lo que todavía no: los paneles
  inmovilizados, el formato condicional, los estilos de tabla, las imágenes, y crear o cambiar
  un gráfico.
- **WordCraft y DeckCraft no editan ni exportan.** No se trae el motor entero de esos proyectos
  porque sus exportadores a PDF piden versiones distintas de una misma biblioteca y no pueden
  compilarse juntos. Tampoco abren archivos con contraseña.
- **DeckCraft no anima**: lo que entra, aparece de una vez, y entre diapositivas no hay
  transición. Los videos de una presentación se ven como su imagen de portada, y no suenan.
- **Las tipografías.** La tablet no tiene tipografías instaladas. Los motores traen algunas, y
  `scripts/tipografias.sh` deja en `externos/tipografias` las de oficina (de las mismas medidas
  que Calibri, Arial, Times New Roman, Courier New y Cambria) para incrustarlas en el programa;
  sin ellas todo se ve, pero los renglones y las páginas cortan en otro lugar que en el programa
  donde se escribió el documento. Otras se pueden dejar en la carpeta `Tipografías` de los datos
  del sistema. Un documento que use una tipografía que no está se ve con una parecida.
- **Abrir no detiene la pantalla; dibujar, sí.** WordCraft y DeckCraft leen y paginan el archivo
  en un hilo aparte, con un aviso de «Abriendo…» (Atrás lo deja de esperar). Cada página o
  diapositiva se dibuja en el hilo de la pantalla cuando aparece: en la tablet, menos de 0,3
  segundos con los archivos probados; una muy pesada detendría la pantalla ese rato. Lo que
  tarde 0,3 segundos o más queda anotado en el registro (`adb shell registro`), sin el nombre
  del archivo. GridCraft abre en el hilo de la pantalla (los libros probados, en centésimas).
- **Una falla de un motor no bota el sistema.** Óxido OS es el único programa del equipo: si se
  cae, el equipo se reinicia. Abrir, dibujar y avanzar una presentación van protegidos, en las
  cuatro apps: una falla interna del motor queda en el registro y en pantalla sale un aviso. No está protegido
  lo que la cuadrícula de GridCraft le pregunta al motor mientras se dibuja.
- **Un arreglo a una biblioteca.** WordCraft y DeckCraft encienden el uso de hilos en el
  dibujante vectorial que comparten con egui, y con eso egui 0.37.0 falla al dibujar la primera
  letra. `parches/` tiene el arreglo (una línea, en dos lugares) y `scripts/parches.sh` arma la
  copia de la biblioteca que usa `con-artcraft/Cargo.toml`.

Comprobado: las pruebas (`scripts/pruebas.sh`) abren, calculan, escriben, guardan, buscan y
presentan con los motores de verdad, y desde Archivos abren cada tipo en su app; en el emulador,
el sistema completo arranca con ellas; y en la tablet, lo que dice «Qué se ha comprobado y qué
no». Con las tres apps abiertas el sistema ocupa 241 MiB de memoria (200 recién encendido); con
un documento de 100 páginas abierto, 325.

Además se pasó en el PC un barrido de resistencia (`barrido_de_archivos`, en
`src/tests_capturas_artcraft.rs`) por 189 archivos: las plantillas y ejemplos de LibreOffice
convertidos a docx, doc, rtf, xlsx, xls, csv, pptx y ppt, y los 30 docx con que el propio
WordCraft calibra su revisor, casi todos dañados a propósito. Ninguno botó el programa: 187 abrieron y se dibujaron, y 2 (uno que no es un
zip y uno con el XML roto) se rechazaron con su mensaje. Que abran no dice que se vean iguales
que en el programa de origen: eso no se comparó.

No comprobado: documentos grandes o complejos de otras personas, el uso con el dedo y las
animaciones de una presentación hecha en PowerPoint (solo la de ejemplo, hecha con DeckCraft).
La variante que corre como app de Android no se probó con estas apps. Estuvo un tiempo sin
compilar (el código del sonido y del Wi-Fi sin Android suponía 64 bits, y esa variante es de 32);
desde el 30-12-2026 compila de nuevo, pero no se ha vuelto a instalar en ningún equipo.

## El kernel

Óxido OS corre sobre el kernel Linux que ya tiene cada equipo. La carpeta [`kernel/`](kernel/README.md)
es la puerta para trabajar en esa otra mitad: qué le pide Óxido OS a un kernel, la receta para
rehacer el de cada equipo y lo que haya que cambiarle. Para saber en un minuto si un equipo sirve:

```sh
scripts/kernel.py revisar boot.img     # o recovery.img, un kernel suelto, una configuración
scripts/kernel.py revisar              # el equipo conectado por adb
```

Lee la configuración que el kernel lleva dentro y dice qué tiene, qué le falta y para qué
alcanza. Los árboles del kernel van en repositorios aparte; aquí quedan las recetas.

En la SM-T510 ese trabajo ya está hecho y probado: la tablet corre un kernel compilado con la
[receta de aquí](kernel/sm-t510/README.md), al día con su serie, con un defecto del USB
corregido y sin lo que solo le servía a Android.

## Cómo está hecho

```
src/lib.rs          el sistema: arranque, bloqueo, escritorio, barras, panel rápido
src/apps.rs …       las apps (music.rs, videoapp.rs, fotosapp.rs, store.rs, shell.rs, keyboard.rs,
                    guide.rs)
src/pdfapp.rs …     las apps de ArtCraft: pdfapp.rs, gridapp.rs, wordapp.rs y deckapp.rs conectan
                    cada una con el motor de su proyecto; artcraft.rs, lo que comparten las tres
                    últimas (la biblioteca de archivos, los botones, las tipografías)
src/bloqueo.rs      el PIN: cómo se guarda y cuánto se espera tras un error; pin.rs, su teclado
src/memoria.rs      lo que el sistema recuerda entre encendidos (estado.json)
src/movimiento.rs   el giro automático: de las lecturas del sensor al borde que quedó arriba
src/perfil.rs       el perfil del equipo: lee equipos/*.json y reconoce en cuál corre
src/plataforma/     el equipo real: batería, memoria, brillo, apps de Android (por JNI)
src/raster.rs       dibujante por software: triángulos de egui → píxeles, por baldosas
src/directo/        sin Android: pantalla (pantalla.rs elige entre DRM/KMS —kms.rs—, el
                    framebuffer clásico e ION + DECON de Samsung), táctil (evdev), bucle
                    principal, inicio.rs (ser el /init del sistema), usb.rs (el equipo como
                    dispositivo USB), puerto/ (el puerto de diagnóstico: el protocolo de adb),
                    archivos_usb/ (los archivos por USB: el protocolo MTP), firmware.rs
                    (entregarles su firmware a los chips que lo piden), acelerometro.rs (el
                    sensor de movimiento), video.rs (el chip que decodifica video), escalador.rs (el
                    chip que lo deja del tamaño de la pantalla) y empuje.rs (subirles la frecuencia
                    a los procesadores, de diagnóstico)
src/video/          el reproductor de video: contenedor.rs, mp4.rs y mkv.rs (leer el archivo),
                    subtitulos.rs, programa.rs (decodificar con ffmpeg, en el PC) y el hilo que
                    tiene las imágenes listas a su hora
src/sonido/         el sonido sin Android: alsa.rs (mezclador, salidas y entradas, hablándole al
                    kernel), remuestreo.rs (cambiar de frecuencia) y el hilo que decodifica y toca
src/wifi/           el Wi-Fi: netlink.rs y nl80211.rs (hablarle al Wi-Fi del kernel), wpa.rs
                    (acordar las claves con la red), dhcp.rs (pedir dirección), cortafuegos.rs
                    (botar lo que llega sin pedirlo), eco.rs (el «ping»), hora.rs (la hora por la red), interfaz.rs, radio.rs
                    y paquetes.rs (los enchufes) y hilo.rs (el hilo que lo une)
src/bluetooth/      el Bluetooth: hci.rs (hablarle al chip), pila.rs (conexiones, emparejar y
                    cifrar), avdtp.rs (la música), mando.rs (los botones), sdp.rs (la ficha con que
                    se presenta), sbc.rs (comprimir) y hilo.rs (el hilo que lo atiende)
android/            el manifiesto y la única clase Java (oculta las barras, responde a Rust)
equipos/            un archivo por equipo (los leen el programa y los scripts)
PORTAR.md           la guía para llevarlo a otro equipo
REFERENCIAS.md      proyectos parecidos, en qué se distinguen, y piezas que pueden servir
kernel/             la otra mitad: revisar el kernel de un equipo, recetas y parches (GPL-2.0)
scripts/            compilar, empaquetar, probar en la tablet, emulador e imagen
con-pdfcraft/       el segundo manifiesto: las mismas fuentes, más PDFCraft
con-artcraft/       el tercero: las mismas fuentes, más PDFCraft, GridCraft, WordCraft y DeckCraft
parches/            el arreglo a una biblioteca que hace falta con esas apps (scripts/parches.sh)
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

## Rendimiento

### Óxido OS y Android, en la misma tablet

Medido el 26-12-2026 en la SM-T510 con `scripts/medir.sh`: los dos sistemas sobre el mismo
kernel (4.4.177), recién reiniciados, en reposo, con la pantalla encendida y enchufados. Android
es LineageOS 21 con su pantalla de inicio de fábrica.

| Qué | Android | Óxido OS |
|---|---|---|
| Del arranque del kernel a algo que usar | 36,1 s | 1,9 s |
| Memoria ocupada en reposo | 1154 MiB | 200 MiB |
| Memoria libre para apps | 755 MiB | 1710 MiB |
| Programas corriendo | 127 | 1 |
| Hilos, contando los del kernel | 1814 | 197 |
| Procesador ocupado en reposo | 0,5 % | 0,5 % |
| El mismo dibujo, por fotograma | 31,2 ms | 31,4 ms |
| Abrir una app | 1,4 a 1,6 s (Ajustes, desde cero) | el fotograma siguiente |
| El sistema en disco | 1,6 GB, más 0,2 GB del fabricante | 47 MB |

Cómo leerla:

- **El kernel es el mismo, así que calcular cuesta lo mismo.** La fila del dibujo es el control:
  el mismo programa haciendo el mismo trabajo (60 fotogramas completos de la pantalla de Óxido
  OS, en memoria) tarda igual en los dos. Lo que cambia es todo lo que rodea al kernel.
- **El arranque** se cuenta desde que parte el kernel: en Android, hasta que habilita la pantalla
  (lo anota él mismo); en Óxido OS, hasta el primer fotograma. Lo que tarda antes el cargador de
  arranque es igual para los dos y no está medido.
- **La memoria** es la que el kernel da por ocupada (total menos disponible). En Óxido OS el
  programa entero ocupa 21 MiB; el resto es del kernel.
- **Abrir una app** no es comparable del todo: en Android es lanzar otro programa; en Óxido OS
  las apps son parte del mismo, y abrir una es dibujar el fotograma siguiente.

Lo que la tabla no muestra, y donde Android gana:

- **Gráficos.** Android compone con el chip gráfico. Óxido OS sin Android calcula cada píxel con
  el procesador: repintar la pantalla entera cuesta 31 ms (unos 32 fotogramas por segundo en el
  peor caso). No se midió la fluidez de Android para compararla.
- **Batería.** Android suspende el procesador cuando la pantalla se apaga; Óxido OS todavía no.
  No está medido: hacen falta horas con el cable desenchufado.
- **Todo lo que Óxido OS aún no tiene sin Android:** programas que usen la red y las apps de Android.

Se repite con `scripts/medir.sh tomar` en cada sistema (en Óxido OS, por el puerto de
diagnóstico) y `scripts/medir.sh tabla`. El disco se midió aparte, con `df`.

### El dibujo sin chip gráfico

Sin chip gráfico, cada píxel lo calcula el procesador. Para que alcance, `raster.rs` divide la
pantalla en baldosas de 64 px, repinta solo las que cambiaron y se salta lo que queda tapado por
fondos opacos. En la SM-T510, con Óxido OS como sistema: una pantalla quieta cuesta 1 a 3 ms por
fotograma; con la app Monitor animando, unos 20 ms; y repintar la pantalla entera (1200×1920),
31 ms, de los que 28 son pintar píxeles.

Lo pintado hay que llevarlo además a la memoria de la pantalla, girado si la tablet está apaisada.
Girada un cuarto de vuelta, cada fila de la pantalla sale de una columna de lo pintado, y leer una
columna de punta a punta es saltar por toda la memoria: llevar así la pantalla entera tomaba 51 ms,
más que pintarla. Ahora se copia de a baldosas de 32 píxeles, que le caben al procesador en su
memoria más rápida, y solo el rectángulo que cambió (antes, apaisada, un cambio angosto a lo ancho
obligaba a copiar todo). Medido en la SM-T510 (`adb shell medir copia`), la pantalla entera:

| Giro | Antes | Ahora |
|---|---|---|
| Vertical (0° y 180°) | 9,8 ms | 2,9 a 3,9 ms |
| Apaisada (90° y 270°) | 51 a 52 ms | 10 ms |

**Esas cifras son del primer minuto después de encender.** Medido el 29-12-2026: a los 7 y a
los 33 s de encendida, la copia apaisada da 51 → 9 ms; a los 74 s y a los 135 s, la misma
medida da 94 → 18 ms. La mejora entre «antes» y «ahora» se mantiene, pero las dos columnas
valen el doble pasado ese primer minuto. Lo más probable es que el kernel de Samsung empuje los
procesadores mientras arranca y después los deje en su frecuencia más baja, que una ráfaga
corta no alcanza a subir (Android los empuja al tocar la pantalla; Óxido OS todavía no). No
está comprobado, y es lo primero que mirar si la tablet se siente lenta al salir del reposo.

Lo que no se usó: el procesador de la tablet trae un escalador y un motor 2D por hardware
(`m2m1shot_scaler0`, `fimg2d`) que también saben girar. Con la copia en 10 ms dejaron de ser lo
que más pesa; siguen ahí para cuando haga falta (video, por ejemplo).

## Licencia

Óxido OS se publica bajo licencia doble, a elección de quien lo use:

- Apache 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), o
- MIT ([LICENSE-MIT](LICENSE-MIT)).

Cubre todo lo que está en este repositorio: el código, los scripts, los perfiles de equipo y la
documentación, **menos la carpeta `kernel/`**, que va bajo GPL-2.0 (la licencia del kernel
Linux, de donde derivan sus parches y configuraciones). Lo que no cubre:

- **Las apps de ArtCraft** (PDFCraft, GridCraft, WordCraft, DeckCraft) son proyectos aparte y su
  código no viene aquí: para cada una vale su propia licencia. Lo que sí está aquí —los archivos
  `src/*app.rs`, `con-pdfcraft/` y `con-artcraft/`, que las conectan— va bajo la de Óxido OS.
  La presentación de ejemplo (`src/ejemplos/`) se hizo aquí con DeckCraft y va bajo la de Óxido OS.
- **Las tipografías de oficina** que `scripts/tipografias.sh` trae para incrustarlas (Carlito y
  Liberation, bajo SIL OFL 1.1; Caladea, bajo Apache 2.0) no vienen en el repositorio. Un
  programa compilado con ellas debe ir acompañado de sus avisos de licencia.
- **Las bibliotecas de las que depende** siguen cada una con la suya. Todas son permisivas (MIT,
  Apache 2.0, BSD y parecidas: solo piden conservar su aviso), con dos cosas que conviene saber:
  el decodificador de audio Symphonia es MPL-2.0 (quien modifique ese código debe publicar sus
  cambios a esos archivos), y egui trae incrustadas tipografías con licencias propias (OFL 1.1 y
  Ubuntu Font Licence 1.0). `scripts/licencias.py` las lista y avisa si aparece alguna que
  obligue a algo más.
- Quien distribuya Óxido OS **ya compilado** (un APK, una imagen de arranque) debe acompañarlo
  de los avisos de licencia de esas bibliotecas.

Las estructuras con que el programa le habla al kernel (framebuffer, DRM/KMS, ION, DECON,
entradas) describen interfaces del kernel Linux: se escribieron de nuevo en Rust siguiendo sus
cabeceras, y cada archivo dice cuáles.

### Marcas

Óxido OS es un proyecto independiente. No está afiliado a Samsung, Google ni a ninguna de las
empresas cuyos productos nombra, ni cuenta con su respaldo. Samsung, Galaxy y Exynos son marcas
de Samsung Electronics; Android es una marca de Google; Linux, de Linus Torvalds; Bluetooth, de
Bluetooth SIG; Wi-Fi, de Wi-Fi Alliance. Se nombran solo para decir con qué equipos y con qué
normas funciona el sistema. Tampoco tiene relación con OxidOS, un sistema para automóviles de
nombre parecido (ver [REFERENCIAS.md](REFERENCIAS.md)).

### Aportes

Salvo que digas expresamente otra cosa, todo aporte que envíes para incluirlo en Óxido OS (en el
sentido de la licencia Apache 2.0) se entiende entregado bajo la misma licencia doble, sin
condiciones adicionales; lo que vaya en la carpeta `kernel/`, bajo GPL-2.0. No se pide firmar
nada. Cómo preparar un cambio y qué reglas sigue el proyecto: [CONTRIBUTING.md](CONTRIBUTING.md).
