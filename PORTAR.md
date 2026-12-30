# Llevar Óxido OS a otro equipo

Esta guía cuenta el camino que sirvió con la tablet de referencia (Samsung SM-T510) y dice qué
cambiaría en otro equipo. **Solo ese equipo se ha hecho completo.** Lo que aquí no está marcado
como comprobado es lo que el código ofrece y lo que se aprendió en el camino, no una promesa.

El orden va de menor a mayor riesgo, y cada paso responde una pregunta antes de pasar al
siguiente. No hace falta llegar al final: cada paso deja algo que ya sirve.

| Paso | Qué responde | Qué se arriesga | Qué hace falta |
|---|---|---|---|
| 1. Perfil y simulador | ¿Cómo se ve en un panel como el mío? | Nada | El PC |
| 2. App de Android | ¿Corre en mi equipo? | Nada: se desinstala | Android 8 o posterior y depuración USB |
| 3. Sin Android, sin reiniciar | ¿Llega al panel y al táctil hablando solo con el kernel? | Poco: un reinicio lo deshace | Root |
| 4. Ensayo como primer programa | ¿Se las arregla sin nada más corriendo? | Poco | Root |
| 5. Arranque solo | ¿Arranca Óxido OS sin Android, eligiéndolo con las teclas? | El equipo puede quedar sin arrancar hasta rescatarlo | Cargador de arranque desbloqueado, respaldo y una forma de rescate |
| 6. Como sistema del equipo | ¿Enciende directo en Óxido OS? | Se borra Android del equipo | Lo anterior, y una recuperación con adb (TWRP) |

Para un PC o una placa sin Android, ver [Un PC o una placa](#un-pc-o-una-placa).

## Antes de empezar

En el PC hace falta lo que dice el README en «Requisitos». Del equipo conviene anotar:

```sh
adb shell getprop ro.product.vendor.model     # el modelo, como lo nombra el fabricante
adb shell getprop ro.product.vendor.device    # su nombre clave
adb shell getprop ro.product.cpu.abi          # arquitectura del sistema Android
adb shell uname -m                            # arquitectura del kernel (puede ser distinta)
adb shell wm size; adb shell wm density       # panel y densidad que usa Android
adb shell ls /dev/block/by-name               # nombres de sus particiones (pide root en algunos)
```

En la SM-T510 el sistema Android es de 32 bits y el kernel de 64: la app se compila para 32 y
el programa que corre sin Android, para 64.

Y antes que nada, una mirada al kernel, que no arriesga nada:

```sh
scripts/kernel.py revisar       # con el equipo conectado por adb; o con su boot.img
```

Dice si alcanza para correr Óxido OS sin Android, para arrancar solo, para ser el sistema del
equipo y para el puerto de diagnóstico. Es lo que el kernel dice ofrecer; los pasos que siguen
comprueban que funcione. Lo demás del kernel está en [kernel/](kernel/README.md).

## 1. El perfil del equipo

Lo propio de cada equipo va en un archivo, `equipos/<id>.json`. Cada campo está explicado en
[equipos/README.md](equipos/README.md).

1. Copia `equipos/sm-t510.json` con el nombre corto del equipo y cambia sus datos.
2. Deja `"pantalla": "auto"` en `sin_android` y **quita el bloque `arranque`**: sin él, los
   scripts se niegan a escribir en el equipo. Se agrega recién en el paso 5.
3. Suma el archivo a la lista `ARCHIVOS` de `src/perfil.rs` (una línea).
4. `scripts/pruebas.sh`: una prueba revisa que todos los perfiles estén bien escritos.
5. `cargo run -- --equipo <id>` abre el simulador con el panel y los datos de ese equipo.

Dos campos que conviene pensar:

- **`pantalla.densidad`** decide de qué tamaño se dibuja todo. Un buen punto de partida es la
  densidad de Android dividida por 160 (240 → 1,5). Con 0, Óxido OS la elige para que el lado
  corto del panel quede en unos 800 puntos.
- **`deteccion`** son las señas con que el programa reconoce el equipo, para no tener que
  decírselo. Como app las saca de Android (`ro.product.vendor.model`, `ro.product.vendor.device`,
  `ro.product.model`, `ro.product.device`). Sin Android, del kernel: `androidboot.em.model=` o
  `androidboot.product.model=` en su línea de órdenes, `/proc/device-tree/model` y, en un PC,
  el nombre del producto. Si no reconoce el equipo, funciona igual como «equipo sin perfil».

## 2. Como app de Android

```sh
EQUIPO=<id> scripts/android.sh instalar
scripts/tablet.sh registro        # debe decir «equipo: … (perfil «<id>»)»
```

Es el mismo sistema, dibujado con el chip gráfico. La arquitectura sale de `android.abi` en el
perfil. Para dejarlo como pantalla de inicio:

```sh
adb shell cmd package set-home-activity io.github.cjramirezh.oxido/.OxidoActivity
```

Se deshace eligiendo otra app de inicio en los ajustes de Android, o con
`adb uninstall io.github.cjramirezh.oxido`.

En la SM-T510 dibuja por Vulkan. No se ha probado en un equipo sin Vulkan.

## 3. Sin Android, sin reiniciar

Aquí Óxido OS deja de usar Android: un solo programa que dibuja cada píxel y lee el panel táctil
directo del kernel. Hace falta root. Los scripts suponen que `adb root` funciona (una ROM de
desarrollo); con root por `su` habría que adaptarlos.

```sh
EQUIPO=<id> scripts/directo.sh compilar    # un programa estático de 64 bits
scripts/directo.sh subir
scripts/directo.sh info                    # solo mira: no detiene Android ni cambia nada
```

El programa no depende de ninguna biblioteca de Android, así que corre sobre cualquier kernel
Linux de esa arquitectura. Hoy se compila para ARM de 64 bits y, con `ARQ=x86_64`, para PC; un
equipo con kernel de 32 bits no está cubierto. Con `PDFCRAFT=0` adelante sale el sistema base,
mucho más chico.

`info` dice lo que importa antes de arriesgar nada:

- **Por qué camino llega al panel** («camino: DRM/KMS», «framebuffer» o «ION + DECON (Samsung)»)
  y de qué tamaño lo ve. Los tres caminos están descritos en el README. Si dice «no se pudo
  abrir la pantalla», ese kernel no ofrece ninguno de los tres y hasta aquí se llega.
- **Qué entradas ve**: el panel táctil con su rango, y los botones.
- **Qué equipo cree que es** («perfil «<id>»» o «generico»).

Después, las barras de colores, que ya detienen Android:

```sh
scripts/directo.sh correr 10 --prueba-pantalla
```

Deben verse, de izquierda a derecha: blanco, amarillo, celeste, verde, magenta, rojo, azul y
negro; y arriba, una franja que va de negro (a la izquierda) a rojo. Android vuelve solo al
terminar. Con las barras bien, el sistema completo:

```sh
scripts/directo.sh correr 120       # dos minutos; Android vuelve solo
scripts/directo.sh foto foto.png    # lo que Óxido OS está dibujando (no lo que muestra el panel)
scripts/directo.sh registro         # lo que fue anotando
scripts/directo.sh salir            # terminar antes
```

En el equipo se sale manteniendo Volumen + y Volumen − dos segundos, o con «Volver a Android» en
el panel rápido.

Lo que se aprendió aquí y puede repetirse en otro equipo:

- **La orden `stop` puede no detener Android.** En la ROM de la SM-T510 los procesos seguían
  vivos, dibujando y recibiendo los toques. `scripts/detener-android.sh` los termina de verdad.
- **Por DRM/KMS, quien tenga el mando de la pantalla la retiene.** Si el registro dice «otro
  programa tiene el mando de la pantalla», queda vivo algún servicio de pantalla de Android (el
  compositor de su capa de hardware) y hay que detenerlo también. No está hecho ni probado: la
  SM-T510 no usa ese camino.
- **Al detener Android con la pantalla dormida, el táctil queda en bajo consumo y la luz de
  fondo en cero.** Óxido OS enciende el táctil si el kernel ofrece su interruptor
  (`/sys/class/input/…/device/enabled`) y la luz por la primera entrada de
  `/sys/class/backlight`. Un equipo que los ofrezca en otro lugar necesita código nuevo.
- **El panel táctil** se lee con el protocolo multitáctil B de Linux (el de casi todos los
  paneles actuales) o como puntero absoluto simple. El protocolo A, más antiguo, no está.
- **La batería** se busca como `battery`, `BAT0` o `BAT1` en `/sys/class/power_supply`.

## 4. Ensayo como primer programa

```sh
scripts/directo.sh ensayo-inicio 40
scripts/directo.sh registro
```

El programa queda encerrado en una carpeta vacía, con su propia vista de los montajes, igual que
cuando el kernel lo arranca como primer programa: tiene que montar `/dev`, `/proc` y `/sys`,
reconocer el equipo solo con lo que dice el kernel y encontrar su disco de datos. No toca el
arranque.

El **disco de datos** es la partición que nombra `sin_android.particion_datos`. Tiene que existir
y estar en ext4: Óxido OS no da formato a nada, crea ahí una carpeta `oxido/` (sus ajustes y las
carpetas Documentos, Música, Videos y Fotos) y deja también su registro (`registro.txt`). Si no la puede
montar, prueba con `sin_android.particion_datos_de_reserva`; si tampoco, anota «sin disco de
datos» y funciona en memoria, sin recordar nada entre encendidos.

Para empezar sirve una partición chica que Android casi no usa y ya está en ext4 (`cache`, en la
SM-T510: 150 MB). Para quedarse, la de datos de usuario, que es la grande: viene con los datos
de Android y a veces cifrada, así que hay que darle formato una vez, desde la recuperación, con
`scripts/sistema.sh datos formatear` (borra lo que tenga). La SM-T510 quedó así: `userdata`
para los datos y `cache` de reserva.

El mismo arranque se puede ver en el PC, sin equipo: `scripts/emulador.sh correr` enciende un
kernel Linux corriente cuyo único programa es Óxido OS.

## 5. Arranque solo

Este paso escribe en el equipo. Antes:

1. **Un respaldo de las particiones de arranque, en el PC, con sus sumas.** Los nombres cambian
   de un equipo a otro; en la SM-T510 fueron estos:

   ```sh
   adb root
   mkdir -p respaldo
   for p in boot recovery dtb dtbo vbmeta; do
     adb exec-out "dd if=/dev/block/by-name/$p bs=1M" > respaldo/$p.img
   done
   sha256sum respaldo/*.img > respaldo/SHA256SUMS
   ```

2. **Una forma de rescate que no dependa del sistema instalado**, y saber entrar a ella con las
   teclas. En un Samsung es el modo descarga (con Heimdall u Odin); en casi todos los demás,
   fastboot. Lo prudente es usarla una vez antes —reescribir con ella la misma recuperación
   original— para saber que funciona.

### Cómo se arma la imagen

`scripts/imagen.py` toma el respaldo de la partición de recuperación del propio equipo, conserva
su kernel y cambia el disco de inicio por uno que lleva un solo archivo: Óxido OS con el nombre
`/init`. De ahí salen las condiciones:

- **El formato de la imagen.** Hoy solo se arman imágenes de arranque de Android con cabecera
  versión 1. Los equipos más nuevos usan las versiones 3 y 4, con el arranque repartido en varias
  particiones: eso no está hecho. El script lo dice al leer el respaldo.
- **Qué partición.** Tiene que ser una cuyo disco de inicio el kernel use de verdad. En la SM-T510
  el arranque normal lo ignora (`adb shell cat /proc/cmdline` muestra `skip_initramfs`), así que
  la imagen va en la de recuperación. Eso además deja intacto el arranque normal: encender como
  siempre abre Android. Muchos equipos nuevos no tienen partición de recuperación.
- **El kernel debe traer dentro los controladores** de pantalla y táctil, y saber descomprimir
  xz (`CONFIG_RD_XZ`): así va comprimido el disco de inicio. La imagen para un equipo no lleva
  módulos del kernel; cargarlos está hecho solo para el emulador, en orden alfabético y sin
  resolver dependencias.
- **El tamaño del disco de inicio tiene un tope que pone el cargador de arranque.** En la SM-T510
  son unos 16 MB: con 19 llegó cortado, el kernel anotó «uncompression error» y se cayó al
  segundo. La regla que se usa es no pasar del tamaño del disco de inicio de la recuperación
  original; va en `arranque.disco_de_inicio_max` y el script se niega a superarlo. El sistema
  base comprimido pesa unos 2 MB.
- **El arranque verificado.** Con el cargador desbloqueado, la SM-T510 no revisa la partición de
  recuperación. Otros equipos sí revisan sus particiones y hay que averiguar cómo se desactiva
  en cada uno. No se ha probado.

Con eso, el bloque `arranque` del perfil (`particion`, `cabecera`, `disco_de_inicio_max`,
`entrar`) y:

```sh
EQUIPO=<id> scripts/imagen.sh construir    # arma dist/oxido-recuperacion.img; no escribe nada
EQUIPO=<id> scripts/imagen.sh estado       # qué hay hoy en esa partición (solo lee)
EQUIPO=<id> scripts/imagen.sh instalar     # ESCRIBE (pide confirmación)
EQUIPO=<id> scripts/imagen.sh restaurar    # devuelve la original desde el respaldo
```

`instalar` revisa antes que el equipo conectado sea el del perfil, que el respaldo sea igual a lo
que hay en el equipo y que la imagen quepa; después lee lo escrito y lo compara. `rescatar` usa
Heimdall, así que sirve solo para Samsung.

Si la recuperación del equipo da acceso por adb (TWRP lo da), ahí se puede repetir el ensayo del
paso 4 antes de escribir: es un sistema donde Android nunca corrió. En la SM-T510 mostró las
barras y corrió el ensayo completo, pausando antes el programa de la recuperación.

Si el cargador de arranque del equipo acepta `fastboot boot <imagen>`, esa orden arranca la
imagen sin escribirla: sería la forma más segura de probarla. No se ha probado aquí (Samsung no
tiene fastboot).

### El primer arranque

- **Entra con las teclas, no con `adb reboot recovery`.** Esa orden deja guardado en la partición
  `misc` que hay que arrancar en recuperación. Óxido OS la borra al partir, pero si la imagen no
  llega a arrancar, el equipo queda reiniciándose sin parar. Entrando con las teclas no queda
  nada guardado: si falla, el siguiente encendido va a Android.
- **Sin Android no hay adb**, salvo que el puerto de diagnóstico de Óxido OS esté abierto.
  Con el puerto cerrado, o si el sistema no llegó a arrancar, desde el PC el equipo se ve
  igual que uno apagado: hay que mirar la pantalla.
- **Para volver**: «Reiniciar en Android» o «Apagar tablet» en el panel rápido, o Volumen + y
  Volumen − dos segundos.
- **Qué pasó en un arranque fallido** queda en el registro del kernel anterior: `/proc/last_kmsg`
  en kernels antiguos como el de la SM-T510; en los más nuevos suele estar en `/sys/fs/pstore`.
  Se lee desde Android o desde la recuperación. Si Óxido OS alcanzó a montar su disco, también
  está su `registro.txt`.

## 6. Como sistema del equipo

Hasta el paso 5, Óxido OS convive con Android: se entra a él con las teclas. Este paso lo deja
como **el** sistema: encender el equipo abre Óxido OS. Se borra la partición donde vive Android.

En muchos equipos Android el arranque normal no usa un disco de inicio: el cargador le dice al
kernel qué partición montar como raíz y qué programa correr. En la SM-T510 se ve así
(`cat /proc/cmdline` con Android andando):

```
skip_initramfs rootwait ro init=/init root=/dev/mmcblk0p25
```

Es decir: monta la partición `system`, de solo lectura, y corre su `/init`. Basta entonces con
que esa partición tenga un sistema de archivos con Óxido OS llamado `/init`. No se toca el
kernel ni la partición de arranque, y **no hay tope de tamaño**: el programa va entero, sin
comprimir. Si en la línea aparece `dm=` o `root=/dev/dm-…`, la raíz pasa por una verificación
que este camino no contempla.

El perfil dice cuál es esa partición (`arranque.raiz`), y `scripts/sistema.sh` hace el resto con
el equipo **en su recuperación** (TWRP, que da adb con root):

```sh
scripts/sistema.sh estado        # qué hay hoy en la partición (solo lee)
scripts/sistema.sh respaldar     # la copia entera al PC, verificada
scripts/sistema.sh instalar      # BORRA la partición y deja Óxido OS (pide confirmación)
scripts/sistema.sh probar 60     # arranca Óxido OS 60 s y vuelve solo a la recuperación
scripts/sistema.sh actualizar    # más adelante: cambia solo el programa
scripts/sistema.sh restaurar     # devuelve la partición desde el respaldo
```

`instalar` le pide a la propia recuperación que cree el sistema de archivos (así es uno que ese
kernel entiende), copia el programa, comprueba que llegó entero y que el equipo lo ejecuta, y
deja creado lo que Óxido OS necesita encontrar en una raíz de solo lectura: las carpetas donde
monta lo suyo y tres archivos de dispositivo en `/dev` (`console`, `null`, `kmsg`).

Esos tres archivos fueron la lección de la SM-T510. Su kernel no le abre una consola al primer
programa ni monta `/dev` por su cuenta; sin `/dev/null`, el programa muere antes de empezar y el
equipo queda reiniciándose. Un kernel de PC sí hace las dos cosas, y por eso el emulador no lo
mostró hasta pedirle que no las hiciera (`RAIZ=disco scripts/emulador.sh prueba` ahora arranca
así).

Comprobado en la SM-T510: Óxido OS parte como primer programa a los 1,8 segundos del kernel, y
la prueba de un minuto vuelve sola a TWRP.

Sin Android no hay adb de Android. Con el sistema andando está el puerto de diagnóstico (el
README lo explica: Óxido OS habla el protocolo de `adb` él mismo, si la persona abre esa
puerta). Para cuando el sistema no llega a arrancar hay tres resguardos:

- **`probar`** deja un pedido de una sola vez: Óxido OS corre el tiempo indicado, reinicia en la
  recuperación y el script muestra lo que anotó. Si algo falla, se sabe antes de dejarlo así.
- **Tres arranques seguidos que no llegan a funcionar** (se caen antes de 30 segundos) hacen que
  el cuarto reinicie solo en la recuperación, en vez de quedar en un ciclo.
- **La orden `recuperacion`** en la terminal de Óxido OS reinicia en la recuperación, para
  actualizarlo o revisarlo desde el PC.

Para que esos resguardos sirvan, la partición de recuperación tiene que tener una recuperación
de verdad (no Óxido OS), y conviene haber comprobado antes que se entra a ella con las teclas.

## Un PC o una placa

Nada de esto se ha hecho en un equipo real: lo que hay es el emulador, que arranca un kernel
Linux corriente con Óxido OS como único programa, por DRM/KMS.

- **Mirar sin cambiar nada** sí está comprobado en un PC real:

  ```sh
  ARQ=x86_64 scripts/directo.sh compilar
  dist/oxido-directo-x86_64 --info        # tarjetas, salidas y resoluciones que ve
  ```

- **Dibujar** necesita que nadie más tenga la pantalla: con un escritorio abierto, Óxido OS avisa
  y no dibuja (comprobado). Desde una consola de texto, como root, debería poder; no se ha
  probado. Si se intenta, conviene partir por `--prueba-pantalla --segundos 10`: sin botones de
  volumen, lo que asegura la salida es `--segundos`.
- **Hace falta una pantalla táctil.** Óxido OS lee paneles táctiles y punteros de posición
  absoluta (como el del emulador); no lee ratones ni teclados físicos.
- **Arrancar solo**: la receta es la del emulador. `scripts/emulador.sh preparar` arma un disco
  de inicio con el programa como `/init` (y, en `/modulos`, los controladores que el kernel no
  traiga dentro), y el kernel lo recibe junto con su línea de órdenes. Un cargador de arranque
  que le entregue lo mismo a un kernel real debería bastar; nadie lo ha hecho todavía.
- **El disco de datos** es una partición ext4 que se llame `cache` (el nombre de la partición
  en la tabla GPT), como la del emulador.

Cuando se puede escribir la línea de órdenes del kernel, estas opciones ajustan el arranque:
`oxido.pantalla=`, `oxido.fb=`, `oxido.formato=`, `oxido.giro=`, `oxido.densidad=`,
`oxido.equipo=`, `oxido.zona=`, `oxido.abrir=`, `oxido.segundos=` y `oxido.barras=1`. Hacen lo
mismo que las opciones del mismo nombre de `oxido-directo --ayuda` (`oxido.barras=1` es
`--prueba-pantalla`).

## Cuando algo no resulta

| Lo que se ve | Causa probable | Qué hacer |
|---|---|---|
| Las barras no se ven: pantalla negra | La luz de fondo quedó en cero al detener Android | La prueba la enciende si está en `/sys/class/backlight`; si no, hay que encontrar dónde la ofrece ese kernel |
| El rojo y el azul están cambiados | El formato de píxel | Por DRM/KMS, `--formato XBGR8888` |
| La imagen sale de lado o cabeza abajo | El panel está montado girado | `--giro 90`, `180` o `270` (queda recordado) |
| Todo muy chico o muy grande | La densidad | `pantalla.densidad` en el perfil, o `--densidad` |
| Los botones responden y el dedo no | El táctil quedó en bajo consumo, o usa otro protocolo | Ver qué dice `info` del panel táctil |
| «otro programa tiene el mando de la pantalla» | Un compositor sigue vivo | Detenerlo antes |
| Android sigue dibujando encima | `stop` no lo detuvo | `scripts/detener-android.sh` |
| «sin disco de datos» y no recuerda nada | No encontró la partición, o no es ext4 | `sin_android.particion_datos`; `scripts/sistema.sh datos` dice cómo está |
| Caben muy pocos archivos | Los datos están en la partición de reserva, la chica | `scripts/sistema.sh datos formatear` deja lista la grande |
| Tras `adb reboot recovery`, se reinicia sin parar | Quedó la orden guardada y la imagen no arranca | El modo de rescate; después, entrar con las teclas |
| «uncompression error» en el registro del kernel | El disco de inicio pasó el tope del cargador | Achicarlo (`PDFCRAFT=0`) |
| «Attempted to kill init… exitcode=0x00007f00» apenas monta la raíz | Faltan `/dev/null` y `/dev/console` en la raíz instalada | `scripts/sistema.sh actualizar` los crea |
| Desde el PC parece apagado | Sin Android no hay adb, y el puerto de diagnóstico está cerrado | Mirar la pantalla; abrir el puerto en Ajustes › Conexiones |
| `adb devices` lo muestra «unauthorized» | El puerto está en «Preguntar cada vez» | Aceptar en la pantalla del equipo |
| `adb` conecta, pero las órdenes dicen que está bloqueado con PIN | Tiene PIN y está bloqueado | Desbloquearlo en su pantalla; si se olvidó, `scripts/sistema.sh pin quitar` desde la recuperación |
| En el administrador de archivos aparece, pero vacío | Está bloqueado, o espera que acepten en su pantalla | Desbloquearlo; aceptar la pregunta |
| Música avanza pero no se oye nada | El perfil no describe el sonido, o el camino al parlante no es ese | `adb shell sonido`; ver «El sonido en otro equipo» |
| Una canción no suena o va lenta y las demás sí | Está grabada a una frecuencia que la salida no acepta | Sacar esa frecuencia de `sonido.frecuencias`: el sistema la convierte |
| El Wi-Fi no parte | El controlador no encontró su firmware o sus ajustes | `adb shell kernel` dice qué archivo buscó; ver «El Wi-Fi sin Android» |
| «La clave no es correcta» con la clave buena | La red usa una seguridad que Óxido OS no habla bien | `adb shell registro` y `adb shell kernel` dicen en qué mensaje quedó |
| La pantalla no gira sola | El perfil no anota el sensor de movimiento, o el kernel lo llama de otra forma | `adb shell movimiento`; ver «El sensor de movimiento en otro equipo» |
| Gira sola, pero queda de lado o cabeza abajo | Los ejes del sensor no son los del panel | Corregir `movimiento.ejes` con las dos posiciones de esa sección |
| «Archivos por USB» dice que el kernel no lo aceptó | Al kernel le falta FunctionFS, o no admite dos interfaces a la vez | `scripts/kernel.py revisar`; el motivo queda en `adb shell registro` |
| El equipo se reinicia solo al copiar o cancelar por el cable | Un defecto del kernel en su parte USB (en la SM-T510 hubo uno) | Dejar un archivo `depurar-archivos-usb` en la carpeta de datos, repetir y leer `archivos-usb.log`: muestra lo último que hizo antes de caer |

## El sonido en otro equipo

El sonido es lo más propio de cada equipo: qué chips trae, si piden firmware y, sobre todo, qué
controles del mezclador arman el camino al parlante. Va en la sección `sonido` del perfil. Cómo
llenarla, con el equipo corriendo Óxido OS y el puerto de diagnóstico abierto:

1. **¿Hay tarjeta de sonido?** `adb shell sonido` muestra las tarjetas y salidas que ofrece el
   kernel. Si no hay ninguna, mirar `adb shell kernel | grep -i firmware`: puede ser que un
   chip esté esperando su firmware.
2. **El firmware.** Si el kernel lo pide («Falling back to user helper», «firmware … failed»),
   hay que decirle al perfil en qué partición y carpeta lo dejó el fabricante
   (`sonido.firmware`; en Android suele ser `vendor`, carpeta `firmware`). Óxido OS lo entrega
   al arrancar y `adb shell sonido` lista lo entregado. No se copia al repositorio: es del
   fabricante.
3. **Los ajustes de partida.** El archivo `mixer_paths.xml` de Android en ese equipo (en
   `vendor/etc`) trae los controles con que parte el mezclador y los de cada ruta. Los de
   partida van a `sonido.inicial`.
4. **El camino al parlante.** Probar con la ruta del parlante de ese archivo
   (`media-speaker`), fijando control por control con `adb shell "sonido fijar <control> =
   <valor>"`, y tocando `adb shell sonido tono` por cada salida candidata. `adb shell sonido`
   dice cómo salió el último tono: si se escribió a ritmo real, el camino existe.
5. **¿Suena?** `adb shell sonido oir 4`, `adb shell sonido tono 2`, y traer `oido.wav`: si el
   tono está en la grabación, suena. Para eso hay que armar también el micrófono
   (`sonido.entrada` y `sonido.microfono`, de las rutas de grabación del mismo archivo).
6. **Los audífonos.** Si el kernel tiene un dispositivo de entrada para el enchufe, Óxido OS lo
   usa solo: al enchufarlos, `adb shell registro` lo dice. Falta decirle el camino, en
   `sonido.audifonos`: la ruta `media-headset` del mismo archivo y sus ganancias
   (`gain-media-headset`, en `mixer_gains.xml`). No subir esas ganancias: es lo que va al oído.
   `adb shell sonido ruta audifonos` lo arma sin enchufar nada, para probar los controles.
7. **Las frecuencias.** Probar canciones a 44 100, 48 000 y 22 050 Hz: las que suenan bien
   van en `sonido.frecuencias`; las demás las convierte el sistema.

En la SM-T510 la ruta de Android no sirvió tal cual (pasa por una salida «de tiempo real» que
alimenta un servicio del fabricante) y hubo que encontrar otra con el paso 4 y 5.

## El Bluetooth sin Android

Óxido OS trae su propia pila; del equipo solo necesita un dispositivo por el que hablarle al chip en
HCI sobre H4 (un byte de tipo y el paquete). En `adb shell ver /proc/devices` se ven los candidatos.
Se anota en el perfil, en `bluetooth.dispositivo`, y se prueba con `adb shell bluetooth encender`:
si el registro dice «chip con HCI …», el chip contesta.

Si el controlador del kernel lee él mismo el firmware desde `/vendor`, como el de Samsung (`scsc`),
la partición va en `bluetooth.firmware`: Óxido OS abre el chip desde una carpeta donde `/vendor` es
esa partición. Un kernel con Bluetooth propio (`CONFIG_BT`) puede quedarse con el chip: ahí el
dispositivo no estará libre.

## El Wi-Fi sin Android

Óxido OS trae lo que hace falta para conectarse (acordar las claves, pedir dirección); del equipo
necesita que el kernel tenga el controlador del chip y el Wi-Fi corriente de Linux (`cfg80211`), con
enchufes de paquetes (`scripts/kernel.py revisar` lo dice).

1. **¿Cómo se llama la interfaz?** `adb shell ver /proc/net/dev`: casi siempre `wlan0`. Va en
   `wifi.interfaz`.
2. **¿Enciende?** `adb shell wifi encender` y, si no parte, `adb shell kernel`: ahí el controlador
   dice qué archivo buscó y no encontró. Si lee el firmware o sus ajustes desde `/vendor`, como el
   de Samsung, la partición va en `wifi.firmware`: Óxido OS enciende la interfaz desde una carpeta
   donde `/vendor` es esa partición.
3. **¿Busca?** `adb shell wifi buscar` y `adb shell wifi`.
4. **La dirección física.** `adb shell wifi` y `adb shell ver /sys/class/net/wlan0/address`: tiene
   que ser la que Óxido OS eligió (empieza con un número cuyo segundo dígito es 2, 6, a o e), no la
   de fábrica. Si el controlador no deja cambiarla con la orden corriente, o si cambiarla así lo
   descompone, hay que ver en su código de dónde la lee: el de Samsung tiene un archivo para eso,
   que va en `wifi.direccion_en`.
5. **¿Conecta?** `adb shell "wifi conectar <red> = <clave>"`. Si falla al acordar las claves,
   `adb shell registro` dice en qué paso. `adb shell wifi probar` manda un eco al router.
6. **¿Qué se ve desde afuera?** `adb shell registro` tiene que decir «cortafuegos puesto». Desde
   otro equipo de la misma red, `nmap -Pn <dirección>` no debería obtener ninguna respuesta. Si el
   kernel no trae cortafuegos (`CONFIG_IP_NF_IPTABLES` y el seguimiento de conexiones), el equipo
   igual no tiene puertos abiertos, pero contesta «cerrado» a quien pregunte.

## El sensor de movimiento en otro equipo

Con él la pantalla gira sola. Va en la sección `movimiento` del perfil; sin ella, se gira a mano.

1. **¿Cómo se llama?** `adb shell ver /proc/bus/input/devices` lista los dispositivos de entrada.
   En los kernel de Samsung es `accelerometer_sensor`. Ese nombre va en `movimiento.entrada`, con
   `por_g` en 1 mientras tanto.
2. **¿Entrega lecturas?** `adb shell movimiento 2` lo enciende dos segundos y lista lo que llega.
   Óxido OS lo enciende escribiendo en sus archivos `enable` y `poll_delay`, como piden los kernel
   de Samsung; si el del equipo no los tiene, lo lee tal cual. Si no llega nada, hay que mirar en
   el código de su controlador cómo se enciende.
3. **¿Cuánto marca por g?** Con el equipo quieto, el «en total» de cada lectura: va en `por_g`.
4. **¿Cómo van los ejes?** Con el equipo parado en vertical (como lo numera el kernel: `--giro 0`
   se ve derecho), el eje que marca casi todo es el «arriba» del panel; si marca negativo, lleva
   un `-`. Girado un cuarto de vuelta, de modo que su borde derecho quede arriba, el eje que marca
   es el «derecha». Acostado con la pantalla hacia el techo, el que marca es el «afuera». Los tres,
   en ese orden (derecha, arriba, afuera), van en `movimiento.ejes`.
5. **Probar**: girarlo hacia sus cuatro lados. `adb shell movimiento` dice qué borde da por puesto
   arriba, y `adb shell registro` anota cada giro.

Solo entiende sensores que el kernel entrega como dispositivo de entrada. Los kernels actuales
suelen ofrecerlos por otro camino (`/sys/bus/iio`), que Óxido OS todavía no lee.

## Lo que falta

- El sensor de movimiento por `/sys/bus/iio`, que es donde lo dejan los kernels actuales.
- El Wi-Fi está probado en un solo equipo, con un solo router. No entiende WPA3, redes de empresa
  ni redes ocultas, y solo usa IPv4. Los audífonos con cable están
  escritos, sin comprobar en un equipo real. El Bluetooth está probado en un solo equipo, con un solo parlante.
- El Bluetooth de los chips que piden su firmware por el mismo canal (la mayoría de los Broadcom,
  Qualcomm y Realtek en un puerto serie): Óxido OS todavía no sabe cargárselo.
- Imágenes de arranque con cabecera distinta de la versión 1, y equipos con el arranque
  repartido en varias particiones.
- Kernels cuyos controladores de pantalla o táctil son módulos con dependencias.
- El programa sin Android para kernels de 32 bits.
- Por DRM/KMS: leer cómo está montado el panel, y formatos que no sean de 32 bits por píxel.
- Batería, luz de fondo e interruptor del táctil cuando el kernel los ofrece en otro lugar.
- El protocolo táctil A, y ratones y teclados físicos.
- Si un equipo trae un vigilante de hardware que reinicia cuando nadie le responde: Óxido OS no
  le responde. La SM-T510 no lo necesita.
- La interfaz está solo en español, y la zona horaria por defecto es la de Chile continental
  (`--zona`, que queda recordada).

## Compartir el porte

Un porte es, como mínimo, el perfil del equipo y decir hasta qué paso se llegó:

1. `equipos/<id>.json` y su línea en `ARCHIVOS`.
2. Una fila en la tabla «Equipos probados» de [equipos/README.md](equipos/README.md), con lo
   que se vio en el equipo real y lo que no.
3. Si hizo falta código nuevo (otro camino de pantalla, otra forma de encender el táctil), que
   quede detrás del perfil: lo que funciona en los equipos ya probados no debe cambiar.

Los registros que se peguen no deben llevar números de serie ni otros datos de la persona.
