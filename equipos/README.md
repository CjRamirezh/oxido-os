# Perfiles de equipo

Cada archivo de esta carpeta describe un equipo: lo que Óxido OS no puede medir por sí mismo
(cómo se llama, cuántas pulgadas tiene) y lo que necesita saber antes de medir (qué camino de
pantalla usar sin Android, en qué partición guardar, cómo es su imagen de arranque).

El programa y los scripts leen los mismos archivos: el programa los lleva dentro
(`src/perfil.rs`) y los scripts los consultan con `scripts/perfil.py`.

Un equipo **sin perfil funciona igual**: Óxido OS usa `generico.json` y lo completa con lo que
informen el kernel o Android (nombre, procesador, memoria, tamaño del panel). El perfil hace falta
para lo que no se puede adivinar, sobre todo el arranque sin Android.

## Equipos probados

Lo que se vio funcionar en el equipo real, no lo que debería funcionar.

| Equipo | Perfil | App de Android | Sin Android, sin reiniciar | Arranque solo | Como sistema del equipo | Notas |
|---|---|---|---|---|---|---|
| Samsung Galaxy Tab A 10.1 (2019), SM-T510 | `sm-t510` | Sí | Sí | Sí, desde la partición de recuperación | Sí, en la partición `system` | Pantalla por ION + DECON. Sin Android: sonido por los parlantes (audífonos con cable, sin comprobar), Bluetooth para parlantes y audífonos, giro automático con el sensor de movimiento, archivos y diagnóstico por USB. Wi-Fi con WPA2, comprobado con un router. Decodificador de video por hardware (H.264), comprobado; sin reproductor todavía. |

El camino completo para un equipo nuevo está en [PORTAR.md](../PORTAR.md).

## Agregar un equipo

1. Copia `sm-t510.json` con el nombre corto del equipo (`mi-equipo.json`) y cambia sus datos.
2. Súmalo a la lista `ARCHIVOS` de `src/perfil.rs` (una línea).
3. `scripts/pruebas.sh`: una prueba revisa que todos los perfiles estén bien escritos.

Para los scripts, el equipo se elige con `EQUIPO=mi-equipo` (por defecto, `sm-t510`). El programa
reconoce el equipo solo, con las señas de `deteccion`; se le puede imponer uno con
`--equipo mi-equipo`, con la variable `OXIDO_EQUIPO` o, al arrancar sin Android, con
`oxido.equipo=mi-equipo` en la línea de órdenes del kernel.

## Los campos

| Campo | Qué es |
|---|---|
| `id` | Nombre corto, sin espacios: el del archivo. Aparece en la terminal (`usuario@sm-t510`). |
| `nombre`, `nombre_corto` | Nombre comercial; el corto va en la pantalla de arranque (si falta, se usa el largo). |
| `fabricante`, `modelo`, `variante`, `nombre_clave` | Como los nombra el fabricante. `variante` y `nombre_clave` pueden faltar. |
| `procesador.nombre` | El chip. |
| `procesador.nucleos` | Grupos de núcleos **en el orden en que los numera el kernel** (CPU0 primero): cantidad, nombre y GHz. |
| `graficos`, `bateria_mah`, `kernel`, `estado` | Solo informativos (Ajustes › Acerca de). Pueden faltar. |
| `memoria.nominal`, `memoria.mib` | Lo que dice la caja («2 GB») y lo que el kernel deja utilizable. En un equipo real se mide; esto es para el simulador. |
| `almacenamiento_gb` | Almacenamiento interno. |
| `pantalla.ancho`, `pantalla.alto` | Píxeles del panel **como lo ve el kernel** (en una tablet, normalmente en vertical). |
| `pantalla.densidad` | Píxeles por punto: con qué tamaño se dibuja. 1,5 en un panel de 224 ppp. |
| `pantalla.pulgadas`, `pantalla.ppp`, `pantalla.tipo` | Solo informativos. |
| `deteccion.modelos`, `deteccion.nombres_clave` | Con cuáles nombres exactos se presenta el equipo (Android: `ro.product.vendor.model`; kernel: `androidboot.em.model`). |
| `deteccion.contiene` | Trozos que aparecen en el nombre que da el kernel (`/proc/device-tree/model`, o el nombre de producto en un PC). |
| `sin_android.pantalla` | Camino de pantalla sin Android: `kms` (DRM/KMS, el de los kernels actuales), `framebuffer` (el clásico de Linux), `decon` (Samsung Exynos) o `auto` (decidir según lo que ofrezca el kernel). |
| `sin_android.particion_datos` | Nombre de la partición donde Óxido OS guarda sus datos al arrancar solo: los ajustes y las carpetas de la persona (Documentos, Música). Tiene que estar en ext4; `scripts/sistema.sh datos formatear` la deja así. Conviene la grande del equipo (`userdata`). |
| `sin_android.particion_datos_de_reserva` | Otra partición, para cuando la anterior no se puede montar (por ejemplo, porque todavía tiene el formato que le dejó Android). Sin ella, en ese caso el sistema arranca pero no recuerda nada. |
| `sin_android.tactil_de_pruebas` | Dispositivo táctil al que los scripts de prueba inyectan toques. |
| `sin_android.decodificador_de_video` | El nombre con que el kernel presenta el decodificador de video por hardware (`adb shell ver /sys/class/video4linux/video6/name`, probando números): `s5p-mfc-dec0` en los Exynos. Con él, la app Videos decodifica con ese chip; sin él, el equipo guarda los videos pero no los reproduce. Tiene que ser un decodificador de los que hablan como los de Samsung (ver «El video» en el README): otro tipo de chip pide escribir su parte. |
| `sin_android.escalador_de_video` | El nombre con que el kernel presenta el escalador, el chip que cambia de tamaño, gira y pasa a colores una imagen de video: `exynos5-scaler:m2m` en los Exynos. Con él, y con la pantalla por el camino de Samsung (que sabe mostrar capas), el video no lo pinta el procesador. Sin él, lo pinta: funciona, pero en la SM-T510 no alcanza para 30 cuadros por segundo. |
| `sin_android.doble_toque` | Cómo se le pide al panel táctil que despierte la pantalla con dos toques: el `archivo` de su controlador donde recibe órdenes y qué escribir para `activar` y `desactivar` (en los paneles de Samsung: `/sys/class/sec/tsp/cmd`, `aot_enable,1` y `aot_enable,0`; `adb shell ver /sys/class/sec/tsp/cmd_list` dice qué órdenes entiende). El panel tiene que avisar el gesto como la tecla 172 o la 0x1c7. Si falta, la pantalla despierta solo con el botón. |
| `sonido.tarjeta`, `sonido.salida` | Qué tarjeta de sonido y qué salida se usan sin Android (`adb shell sonido` las lista). Sin la sección `sonido`, el equipo no suena y Música avanza en silencio. |
| `sonido.frecuencias` | Frecuencias de muestreo con que la salida suena bien, la preferida primero (`[48000, 44100]`). Una canción a otra frecuencia se convierte a la preferida. Si falta: solo 48 000. |
| `sonido.firmware` | De dónde sale el firmware que piden los chips de sonido: `particion` y `carpetas`. Óxido OS lo entrega al arrancar. No se copia: se usa el del equipo. |
| `sonido.inicial`, `sonido.parlante` | Controles del mezclador, como pares nombre y valor: los de partida (los de Android en ese equipo) y los que arman el camino al parlante. |
| `sonido.audifonos` | Los controles que arman el camino a los audífonos. Al cambiar de salida, lo que tocó el camino anterior vuelve antes a su valor de `sonido.inicial`. Si falta, el sonido sigue por el parlante aunque se enchufen. |
| `bluetooth.dispositivo` | El dispositivo del kernel por el que se le habla al chip de Bluetooth (HCI sobre H4). Sin la sección `bluetooth`, el equipo no lo ofrece. |
| `bluetooth.firmware` | Partición y carpeta donde el controlador del chip busca su firmware, si lo lee él mismo desde `/vendor`. La misma partición que `sonido.firmware`: se monta una sola vez. |
| `wifi.interfaz` | La interfaz de red con que el kernel presenta el Wi-Fi (`adb shell ver /proc/net/dev`): `wlan0`. Sin la sección `wifi`, el equipo no lo ofrece. |
| `wifi.firmware` | Partición y carpeta donde el controlador busca el firmware y los ajustes del chip, si los lee él mismo desde `/vendor` al encender la interfaz. La misma partición que las otras secciones. |
| `wifi.direccion_en` | El archivo del kernel donde el controlador recibe la dirección física que debe usar, si tiene uno (`/sys/wifi/mac_addr` en los de Samsung). Si falta, Óxido OS se la cambia a la interfaz con la orden corriente de Linux. |
| `movimiento.entrada` | El nombre con que el kernel presenta el sensor de movimiento entre sus dispositivos de entrada (`adb shell ver /proc/bus/input/devices`): `accelerometer_sensor` en los kernel de Samsung. Sin la sección `movimiento`, la pantalla se gira solo a mano. |
| `movimiento.por_g` | Cuánto marca el sensor por cada g: el «en total» de `adb shell movimiento 2` con el equipo quieto. |
| `movimiento.ejes` | De cuál eje del sensor sale cada eje del panel, en este orden: hacia su borde derecho, hacia su borde de arriba y hacia afuera de la pantalla; con un `-` delante si va al revés (`["-y", "x", "z"]`). Si falta: `["x", "y", "z"]`. |
| `sonido.entrada`, `sonido.microfono` | Por qué entrada se graba y qué controles arman el camino desde el micrófono. Hoy sirven para comprobar el parlante (`sonido oir`). |
| `sin_android.usb_archivos` | Lo mismo para cuando el equipo ofrece sus documentos por USB, con o sin el puerto de diagnóstico (`04e8:6860`). Si falta, van los genéricos `18d1:4ee1` (solo documentos) y `18d1:4ee2` (documentos y puerto). |
| `sin_android.usb` | Números de fabricante y producto con que el equipo se presenta por USB en el puerto de diagnóstico (`04e8:685d`). Conviene usar los que ya usa su recuperación: el PC ya les da permiso. Si falta, van los genéricos `18d1:4ee7`. |
| `android.abi` | Para qué arquitectura se compila la app de Android (`armeabi-v7a`, `arm64-v8a`, `x86_64`). |
| `arranque.particion` | Partición donde va la imagen de Óxido OS. |
| `arranque.cabecera` | Versión de la cabecera de su imagen de arranque de Android. |
| `arranque.disco_de_inicio_max` | El disco de inicio más grande (en bytes) que se sabe que su cargador acepta. |
| `arranque.entrar` | Cómo se entra a esa partición con las teclas. |
| `arranque.raiz` | La partición que el kernel monta como raíz en el arranque normal (y de la que corre `/init`). Con ella, `scripts/sistema.sh` instala Óxido OS como el sistema del equipo. Puede faltar. |

El bloque `arranque` solo hace falta si se va a armar una imagen para ese equipo; sin él,
`scripts/imagen.sh` se niega a escribir nada.
