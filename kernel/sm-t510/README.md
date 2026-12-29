# Kernel de la Samsung Galaxy Tab A 10.1 (2019), SM-T510

**Estado: la tablet corre un kernel compilado aquí, con tres parches y sin lo que solo le
servía a Android** (29-12-2026): Linux 4.4.302, con los controladores del que traía (4.4.177)
que Óxido OS usa, el parche que corrige el defecto que botaba el equipo por USB y los cambios
de [`oxido.config`](oxido.config): dos opciones encendidas y 124 apagadas (ver «Lo que se le
quitó»). Se presenta como `4.4.302-g669b9584-oxido3`. Todo está comprobado en la tablet por
el puerto de diagnóstico.

Hay además otro camino que esta receta no contemplaba: un kernel Linux actual para esta misma
tablet (ver «Los dos caminos»).

## El kernel que traía, y el de ahora

El que traía se lee con `scripts/kernel.py revisar respaldo/boot.img`; el que corre, con la
tablet conectada (`scripts/kernel.py revisar`). La tabla que sigue es del que traía; el de
ahora es el mismo código con los parches de la serie hasta la 4.4.302 (ver «La receta»), menos
lo que se le quitó.

| | |
|---|---|
| Versión | Linux 4.4.177, compilado el 3 de abril de 2023 con GCC 4.9 |
| Origen | El de la ROM instalada: código del fabricante, compilado por terceros |
| Corresponde a | Android 11, nivel de parches de diciembre de 2022 (lo declara la imagen) |
| Configuración | 1628 opciones encendidas; casi todo va dentro del kernel (2 módulos) |
| Parches | La serie 4.4 dejó de recibirlos en febrero de 2022 |

Alcanza para todo lo que Óxido OS hace hoy en la tablet, y está comprobado en ella: correr sin
Android, ser el sistema del equipo, el puerto de diagnóstico, los documentos por USB, el
sonido, el Wi-Fi y el Bluetooth.

Lo que Óxido OS usa de él:

- **Pantalla**: controlador DECON de Exynos con memoria ION (`CONFIG_EXYNOS_DECON_FB`).
- **Táctil y botones**: por evdev (`CONFIG_TOUCHSCREEN_FTS1BA90A`, `CONFIG_KEYBOARD_GPIO`).
- **Almacenamiento**: eMMC dentro del kernel (`CONFIG_MMC_DW`).
- **USB como dispositivo**, con FunctionFS: el puerto de diagnóstico y los archivos por USB.
- **Sonido**: la tarjeta de ALSA del procesador de sonido (ABOX) con los dos amplificadores
  de los parlantes (TFA9896). Los dos piden firmware al arrancar, y el kernel sabe pedírselo
  a un programa (`CONFIG_FW_LOADER_USER_HELPER_FALLBACK`): se lo entrega Óxido OS desde la
  partición `vendor`, que por eso hay que dejar como está.
- **Wi-Fi y Bluetooth**: el controlador SCSC, con el firmware cerrado del fabricante, que
  también sale de `vendor`. Y el cortafuegos del kernel (netfilter) para el Wi-Fi.
- **Sensor de movimiento** (acelerómetro LIS2DS) y **decodificador de video** (MFC).
- **Batería, brillo y reloj.**

Lo que trae y Óxido OS todavía no usa: las cámaras, el receptor de GPS, suspender el equipo,
cifrado de disco (dm-crypt y cifrado de ext4, con AES del procesador) y aislamiento de
programas (seccomp).

Cómo arranca:

- La imagen de arranque (`boot`, 32 MiB) lleva cabecera versión 1 y **solo el kernel**, sin
  comprimir: 26 MiB el que traía y 22 MiB el de ahora. No trae disco de inicio, y a la
  partición le sobran 10 MiB.
- El árbol de dispositivos va en particiones aparte (`dtb` y `dtbo`).
- En el arranque normal el cargador le pide al kernel ignorar el disco de inicio, montar la
  partición `system` y correr su `/init`. Así arranca hoy Óxido OS.

## El cargador y lo que muestra al encender

Antes del kernel corre el cargador de Samsung (S-Boot). Lo que se sabe de él sale de su propio
registro, que queda al final de `adb shell kernel anterior`, y de leer sus particiones desde
la recuperación (29-12-2026). Lo que se ve al encender, en orden: el logo de Samsung, la
advertencia de cargador desbloqueado (desde ese día, con el logo de Óxido OS), el logo de
Samsung otra vez, y Óxido OS.

- **El cargador no se puede cambiar.** Está firmado por el fabricante y el procesador
  comprueba la firma al encender. Está desbloqueado: arranca un kernel sin firma, y lo avisa.
- **Tarda 14,2 s en entregarle al kernel**, y 10 de ellos son la advertencia de «cargador
  desbloqueado», que espera con la imagen puesta (del segundo 3,4 al 13,5 de su registro).
  Apretar Encendido durante la advertencia la salta (comprobado: apretándolo, el cargador
  entregó a los 11,4 s). Sumando lo de Óxido OS, del botón al primer fotograma van unos 16 s
  sin tocar nada.
- **El logo de Samsung va dentro del propio cargador**, no en una partición aparte: leyendo
  el cargador (`mmcblk0boot0`, 4 MiB) aparece un JPEG de 1200×1920 con ese logo, y su registro
  lo decodifica sin leer ningún archivo. Como el cargador está firmado, ese logo no se puede
  cambiar. Se ve dos veces: al encender (unos 2 s) y entre la advertencia y el primer
  fotograma de Óxido OS (unos 2,5 s, casi todo lo que tarda el kernel en arrancar).
- **Sus otras imágenes están en la partición `param`** (8 MiB): un tar sin firma con 35 imágenes
  JPEG que busca por nombre, y un archivo con su ambiente (`adv-env.img`). Después del tar, en
  la misma partición, guarda datos suyos. `up_param` está vacía. En cada arranque lee
  `booting_warning.jpg` (580×315) y `svb_orange.jpg` (1200×1920, la advertencia). Las demás
  son del modo descarga, de la carga con el equipo apagado y de las pantallas de error. Hay
  también un `logo.jpg`, que el cargador nombra pero que en el arranque normal no usa: cambiarlo
  no cambió nada de lo que se ve (no se sabe en qué caso lo lee).
- **Esta tablet ya traía tres imágenes cambiadas** por alguien antes: `logo.jpg` no era el de
  Samsung (y por lo dicho arriba, nunca se vio), y `booting_warning.jpg` es un rectángulo
  negro. Esos archivos tienen en el tar otra fecha y otro dueño que el resto.
- **Para cambiarlas** está `scripts/arranque.py`: `ver` muestra lo que trae la partición,
  `dibujar` hace el logo de Óxido OS y el aviso (acostados, como se usa la tablet), y `armar`
  deja una copia de la partición con esas imágenes y nada más distinto. Cada imagen nueva
  queda con las medidas, el tipo de JPEG y el tamaño en bytes exactos de la que reemplaza:
  fuera de los datos de esas imágenes no cambia ni un byte, tampoco las cabeceras del tar.

  ```sh
  scripts/arranque.py dibujar dist/arranque
  scripts/arranque.py armar respaldo/param.img dist/param-sm-t510-oxido.img \
      logo.jpg=dist/arranque/logo.png svb_orange.jpg=dist/arranque/aviso.png
  ```

  Comprobado en el PC: las dos imágenes nuevas se leen con dos decodificadores distintos, y la
  lista del tar, sus tamaños y sus fechas quedan iguales.
- **Para escribirlas** está `kernel/sm-t510/logo.sh` (`estado`, `instalar`, `restaurar`), con
  la tablet en la recuperación. Es más delicado que cambiar el kernel, porque esa partición la
  lee el cargador antes que nada, también para la recuperación y el modo descarga. Por eso
  parte de lo que la partición tiene en ese momento (el cargador había cambiado datos suyos
  desde el respaldo), escribe solo los bloques de las dos imágenes (168 de 512 bytes) y
  después lee la partición entera y la compara. El camino de vuelta es `logo.sh restaurar`,
  que devuelve las dos imágenes de `respaldo/param.img`.
- **Escrito en la tablet el 29-12-2026.** El arranque siguiente fue normal: el registro del
  cargador muestra que leyó las dos imágenes nuevas y las decodificó en el mismo tiempo que
  las anteriores (unos 90 ms cada una), sin un reclamo, y entregó al kernel a los 14,2 s como
  siempre. Mirado en el panel: la advertencia nueva se ve bien y al derecho con la tablet
  acostada; el logo de Samsung sigue saliendo antes y después, porque no viene de `param`.
- **No se sabe** si cambiar la imagen de la advertencia quita la espera de 10 s. En otros
  equipos de Samsung la espera está en el cargador y se queda.

## En qué se le va el tiempo al kernel al arrancar

Medido el 29-12-2026 con un kernel de diagnóstico: el mismo, con la anotación de tiempos del
propio kernel encendida de fábrica (`initcall_debug`, que normalmente se pide por la línea de
órdenes, y aquí la línea de órdenes la pone el cargador). Se arrancó una vez y se devolvió el
kernel normal. Desde que parte el kernel hasta que parte Óxido OS van 1,75 s, y el primer
fotograma sale a los 1,9 s. Los pasos que más pesan:

| Paso | Cuánto | Cuándo empieza |
|---|---|---|
| Iniciar los buses I²C (`i2c_adap_s3c_init`) | 445 ms | 0,26 s |
| El medidor de batería (`s2mu005_fuelgauge_init`) | 194 ms | 1,07 s |
| El sonido (`exynos7885_audio_driver_init`) | 173 ms | 1,36 s |
| El panel táctil (`fts_driver_init`) | 167 ms | 0,81 s |
| La batería (`sec_battery_init`) | 155 ms | 1,61 s |
| El bus del regulador (`exynos_speedy_init`) | 106 ms | 0,15 s |
| La pantalla (`dsim_init` y `exynos_decon_register`) | 47 ms | 1,54 s |

- Los 445 ms del primero son una pausa sin mensajes mientras se presenta el chip de carga de
  la batería (`s2mu005`) en su bus. No se sabe qué espera ahí: leyendo el código no aparece.
- La pantalla es de lo último que se inicia, aunque lo que necesita está listo desde antes.
  Mientras tanto se sigue viendo lo último que dejó el cargador: el logo de Samsung.

## Defectos conocidos

- **Leer por el control de FunctionFS un dato corto que manda el computador puede botar el
  equipo. Corregido con un parche.** Se vio el 26-12-2026 con los documentos por USB: el computador cancela una copia y
  manda el pedido de control «cancelar», que trae 6 bytes; cuando Óxido OS los leía, el equipo
  dejaba de responder y se reiniciaba. El kernel no alcanza a escribir nada: su registro del
  arranque anterior termina en los mensajes de rutina de antes, y el cargador anota un
  reinicio por perro guardián (`WDT_RST`). Está en los dos kernels tal como vienen, el 4.4.177
  y el 4.4.302.

  **La causa** (28-12-2026) está en el controlador USB, `drivers/usb/dwc3`. Un pedido de
  control con datos hacia el equipo, cuyo largo no es múltiplo del paquete, pasa por un búfer
  intermedio. El código de Samsung solo prepara para el chip («mapea») la memoria del pedido
  cuando no cabe en ese búfer (más de 512 bytes), pero al terminar la suelta («desmapea»)
  siempre. Con un pedido chico suelta una dirección que quedó de un uso anterior, o cero si el
  pedido es nuevo. Con cero es cuando el equipo muere (la dirección no existe); con una vieja
  sigue andando, pero le borra la caché a memoria que ya es de otro. Que el código hace eso
  está leído; que eso es lo que mata al equipo se deduce de la prueba que sigue, porque el
  kernel no deja dicho dónde murió.

  **Comprobado en la tablet**, con el kernel 4.4.302 y una lectura de prueba de un solo uso:

  | Kernel | Antes del «cancelar» | Al leer sus 6 bytes |
  |---|---|---|
  | Sin el parche | Ningún dato había salido hacia el computador por ese control (3 veces) | El equipo se reinicia |
  | Sin el parche | Se contestó un «¿cómo estás?» (4 bytes hacia el computador, que sí se mapean) (1 vez) | Se leen bien; el equipo sigue en pie |
  | Con el parche | Ningún dato había salido: recién arrancado, el «cancelar» es el primer pedido (3 veces) | Se leen bien; el equipo sigue en pie |

  Lo de la «copia a medio recibir», que era como se describía antes, resultó no ser la
  condición: lo que importa es si por ese control ya había salido algún dato.

  **El arreglo** es [`parches/0001-…`](parches/): lo que cabe en el búfer no se desmapea nunca,
  y lo que no cabe, una sola vez. **Está en la tablet y comprobado** (28-12-2026): la última
  fila de la tabla y, además, con Óxido OS aceptando ya el pedido, doce «cancelar» en un mismo
  arranque, cortando copias de 300 MB en los dos sentidos; después de cada uno el computador
  siguió viendo los documentos y pudo copiar. El registro del kernel no mostró nada nuevo.

  Óxido OS (`src/directo/archivos_usb/`) mira la versión del kernel. Si termina en `-oxido` y
  un número, lleva el parche: lee el dato y acepta el pedido, como manda el protocolo. Con
  cualquier otro kernel lo esquiva: no lee el dato y rechaza el pedido.

  **Para reproducirlo en un kernel sin el parche** (bota el equipo: vuelve solo en medio
  minuto): dejar en la carpeta de datos un archivo `leer-cancelar`
  (`echo 1 | adb shell -T escribir leer-cancelar`), reiniciar, y cancelar desde el computador
  una copia hacia la tablet. El archivo vale una vez: se borra antes de leer. Con
  `depurar-archivos-usb` al lado queda una bitácora en `archivos-usb.log`.

- **Qué queda de un arranque que terminó mal.** `adb shell kernel anterior` muestra lo que el
  kernel guardó del arranque anterior. En esta tablet es `/proc/last_kmsg` (2 MiB): el
  registro entero del kernel y, al final, lo que anotó el cargador, con la causa del reinicio
  (`SW_RST` en un reinicio pedido, `WDT_RST` cuando lo bota el perro guardián). Comprobado con
  un reinicio normal y con una caída provocada. La otra reserva (pstore) quedó vacía las dos
  veces: solo se llena si el kernel alcanza a anotar su caída, y en estas no alcanzó.

- **Un aviso al arrancar el 4.4.302**: `WARNING` en `drivers/cpufreq/cpufreq_stats.c:88`, una
  vez, a los 0,03 s. Es una cuenta de consumo por proceso que corre antes de que exista la
  tabla de frecuencias; no se le vio consecuencia. No se sabe si el 4.4.177 también lo da.

## Qué le cambiaríamos

Por orden de provecho:

1. **El defecto del USB**: hecho. Encontrado, con parche, y el parche comprobado en la tablet.
2. **Los parches de la serie 4.4 que le faltaban** (de la 4.4.177 a la 4.4.302, la última):
   hecho, con un árbol que ya los traía juntados. Después de la 4.4.302 no hay más.
3. **La configuración** de [`oxido.config`](oxido.config): que monte `/dev` solo y que proteja su
   propia memoria contra escritura. Hecho: la tablet arranca y funciona con las dos opciones
   (ver el paso 6 de la receta). Que la protección de memoria esté activa se sabe por la
   configuración del kernel que corre; no se intentó escribir ahí para verla negarse.
4. **Quitar lo que solo sirve a Android**, de a poco y midiendo: cada controlador que no se usa
   es código que corre con todos los permisos. Hecho en cinco grupos (ver «Lo que se le
   quitó»); queda una lista de candidatas sin decidir.

## Lo que se le quitó

Todo lo que sigue estaba en el kernel y Óxido OS no lo usa. Se apagó en
[`oxido.config`](oxido.config) por grupos, del más seguro al más delicado, y después de cada
grupo se instaló el kernel y se repitió la tabla entera del paso 6 de la receta
(29-12-2026). Los cinco pasaron.

| Grupo | Qué se va | Imagen |
|---|---|---|
| Base | (el 4.4.302 con el parche del USB y las dos opciones encendidas) | 25,22 MB |
| 1 | Las interfaces para el sistema Android: binder, ashmem, su matador de procesos, alarmas, vibrador, cuentas de consumo y de red por aplicación, sus VPN, sdcardfs, las teclas de reinicio, el arranque verificado | 24,85 MB |
| 2 | La seguridad de Android y de Knox: SELinux y la auditoría, TIMA, ICCC, DSMS, la protección de datos sobre eCryptfs, los controladores del sistema seguro (Trustonic), pruebas de fábrica y ayudantes de Samsung | 24,17 MB |
| 3 | Las maneras de presentarse por USB hechas en el kernel: adb, MTP, PTP, sonido, MIDI, módem, red (RNDIS), diagnóstico, SideSync | 24,04 MB |
| 4 | El controlador del chip gráfico (Mali), la vigilancia de red de Knox (NCM) y el protocolo Phonet | 23,45 MB |
| 5 | El hipervisor de Knox: un programa cerrado de 214 KB que el kernel cargaba por debajo de sí mismo al arrancar | 23,24 MB |

Lo medido entre la base y el final:

| | Base | Final |
|---|---|---|
| Imagen de arranque | 25,22 MB | 23,24 MB (2,0 MB menos) |
| Código del kernel | 12000 KiB | 11040 KiB |
| Datos constantes y variables sin valor inicial | 5528 y 3017 KiB | 5132 y 1969 KiB |
| Memoria que el kernel deja disponible al arrancar | 1 619 872 KiB | 1 624 908 KiB (4,9 MiB más) |
| Opciones encendidas | 1630 | 1507 |
| Primer fotograma en pantalla | 1,85 a 1,95 s | 1,90 a 1,94 s (igual) |

Que cada cosa se fue de verdad se miró en la tabla de símbolos del kernel final, compilado
desde cero: no queda ninguna función de binder, ashmem, SELinux, auditoría, Mali, Phonet,
Trustonic, TIMA, Knox NCM, sdcardfs, MTP ni del hipervisor.

Lo que costó, y conviene saber:

- **Tres piezas no se dejan quitar** porque otro código de Samsung las llama sin preguntar si
  están: la función USB de accesorios (`F_ACC`, la llama el controlador `dwc3`), la de red por
  el cable (NCM, la llaman `configfs.c` y `usb_notifier.c`) y el registro de SELinux de
  Samsung (`SEC_AVC_LOG`: el registro del panel táctil está escrito dentro de su `#ifdef`).
  Quitarlas pide parches.
- **Dos sí pidieron parche**, y van en [`parches/`](parches/): `0002`, para que el código de
  red compile sin la vigilancia de Knox, y `0003`, para que el árbol compile sin el
  controlador del chip gráfico.
- **Compilar sobre lo ya compilado puede enlazar código viejo.** Con el controlador gráfico
  apagado, su carpeta dejaba de escribir su archivo de enlace, y el kernel salía con el
  controlador entero adentro, tomado de la compilación anterior, sin un solo aviso. Se notó
  porque faltaba un símbolo. `compilar.sh` ahora borra esos archivos antes de compilar, y
  avisa si una opción pedida en `oxido.config` no quedó como se pidió.
- **Sin el controlador gráfico, el sensor de temperatura del chip gráfico reclama una vez** al
  arrancar («Level is invalid»): su tabla de frecuencias para enfriar queda vacía. La
  temperatura se sigue leyendo (27 °C con la tablet en reposo) y el chip queda sin uso.
- **Sin el hipervisor el kernel arranca igual**, en el mismo nivel del procesador (EL1), y la
  memoria que se le reservaba (2 MiB) vuelve al sistema.

Candidatas que quedan (están anotadas al final de `oxido.config`):

- **Las cámaras: se conservan por ahora** (decidido el 29-12-2026), por si Óxido OS llega a
  usarlas. No es algo de Android, pero su controlador carga una biblioteca cerrada del
  fabricante dentro del kernel; quitarlo sería renunciar a ellas en este kernel.
- Sin decidir: **restos de teléfono** en una tablet sin teléfono (la comunicación con el módem y su parte
  del receptor de GPS), **la radio FM** y **la protección de contenido** para video con
  derechos.
- Sin decidir: las tres que piden parche, de arriba.

## Los dos caminos

**Seguir en el 4.4 del fabricante, al día.** Ya hay quien juntó el código de Samsung para la
SM-T510 con toda la rama estable `linux-4.4.y`, hasta la 4.4.302 (lo que aquí figuraba como el
trabajo más largo): [gta3xlwifi-dev/android_kernel_gta3xlwifi](https://github.com/gta3xlwifi-dev/android_kernel_gta3xlwifi),
y la copia de [oddhap](https://github.com/oddhap/android_kernel_samsung_gta3xlwifi), que anota de
dónde salió cada cosa y qué siete cambios propios lleva. Son los mismos controladores que Óxido
OS ya usa, así que nada de lo hecho debería cambiar. El límite es el de siempre: después de la
4.4.302 (febrero de 2022) esa serie no recibe más parches.

**Pasar a un kernel actual.** El proyecto [sm-t510-ubuntu](https://github.com/chelovechishee/sm-t510-ubuntu)
corre Linux 7.3 en esta tablet, con sus parches (GPL-2.0): pantalla por KMS, chip gráfico, táctil,
Wi-Fi, Bluetooth, sonido, batería, USB-C. Es un kernel que sí recibe parches, y abre el chip
gráfico. Pero para Óxido OS es otro equipo: cambia el camino de pantalla (KMS, que hoy está
comprobado solo en el emulador), los controles del sonido, cómo se llega al Bluetooth y al sensor
de movimiento, el decodificador de video y la forma de arrancar. No se ha probado aquí.

No se excluyen: lo primero es corto y no rompe nada; lo segundo es un porte.

## La receta

1. **El código.** Para el primer camino, el árbol de arriba (rama `lineage-21.0` de la copia de
   oddhap). Bajado el 28-12-2026 a una carpeta fuera de este repositorio: 1,1 GB.
   Samsung publica además el original de cada modelo y versión en su centro de código abierto
   (opensource.samsung.com, buscando SM-T510); ese no se ha bajado.
2. **El compilador.** El que pide este kernel: GCC 4.9 de Android para ARM de 64 bits, el mismo
   con que está hecho el actual. Sale del repositorio de Android
   (`platform/prebuilts/gcc/linux-x86/aarch64/aarch64-linux-android-4.9`, en una versión que
   todavía lo traiga: la etiqueta `android-9.0.0_r61` sirve; pesa 30 MB). Su
   `aarch64-linux-android-gcc` es un programa en Python 2 que solo llama al de verdad
   (`real-aarch64-linux-android-gcc`); en un PC sin Python 2 basta una carpeta con enlaces a los
   programas de `bin/`, donde `aarch64-linux-android-gcc` apunte a ese. Comprobado: corre en un
   Ubuntu actual y se presenta igual que el del kernel de la tablet («4.9.x 20150123»).
3. **Compilar y empaquetar.** Lo hace un script; no escribe nada en la tablet:

   ```sh
   kernel/sm-t510/compilar.sh <árbol> <carpeta del compilador>
   ```

   Compila en una copia del árbol, sin modificar el original (con 8 núcleos, unos 3 minutos), y deja
   `dist/kernel-sm-t510.Image` y `dist/boot-sm-t510.img`. Lo que hace, y lo que costó saber:

   - **La configuración** no hace falta encontrarla: es la del kernel que funciona, sacada del
     respaldo (`scripts/kernel.py config respaldo/boot.img`). Con `OXIDO=1` se le suma
     [`oxido.config`](oxido.config), y las salidas se llaman `…-oxido.Image` y `…-oxido.img`
     (se instala con `kernel/sm-t510/instalar.sh instalar dist/boot-sm-t510-oxido.img`).
   - **El árbol espera la versión de Android en el ambiente**, y por dos lados. Para la
     configuración, `ANDROID_VERSION=110000`: sin ella se pierden en silencio la protección de
     pila y una opción de la pantalla (`CONFIG_DPU_20`). Para el código C,
     `KCFLAGS=-DANDROID_VERSION=110000`: sin ella no compila. Además,
     `PLATFORM_VERSION=11 ANDROID_MAJOR_VERSION=r`.
   - **Dos archivos del fabricante** (`init/uh.elf` y `firmware/exynos7885_acpm_fvp.fw`) se
     buscan con la ruta relativa a donde se compila. (El primero es el hipervisor de Knox:
     con `OXIDO=1` ya no entra en el kernel.)
   - **La imagen** es la cabecera de `respaldo/boot.img` con el kernel nuevo en lugar del viejo
     (`scripts/imagen.py --kernel`). Comprobado con el kernel del propio respaldo: sale la imagen
     original, byte por byte. El kernel no puede pasar de lo que cabe en la partición (32 MiB).
   - **Se compila dentro de una copia del árbol**, como lo hace el fabricante. Compilando en
     carpeta aparte (`O=…`) el kernel queda con la ruta completa de cada archivo escrita en sus
     mensajes, o sea con la carpeta personal de quien lo compiló; y los dos archivos de arriba
     no se encuentran.
   - **Los parches** de [`parches/`](parches/) se aplican sobre la copia, en orden. Con
     parches, la versión del kernel termina en `-oxido` y cuántos lleva (`PARCHES=0` compila el
     árbol tal cual). Hoy son tres: el del USB y los dos que dejan quitar piezas.
   - **Compilar desde cero** (en una carpeta de trabajo nueva) tarda unos 4 minutos; sobre una
     compilación anterior, menos.
   - El kernel sale firmado «oxido@oxido», no con el nombre de quien lo compiló.
4. **Revisar** lo que salió. El script termina comparando el kernel nuevo con el del respaldo
   (`scripts/kernel.py comparar`). Lo que dio el 28-12-2026:

   | | Actual | Nuevo |
   |---|---|---|
   | Versión | 4.4.177 | 4.4.302 |
   | Configuración | 1628 opciones encendidas | las mismas 1628, ninguna distinta |
   | Tamaño | 27,3 MB | 25,3 MB |

   Los 2 MB de menos están repartidos parejo por todo el código, no en un lugar: lo más
   probable es que el actual esté compilado con `-O3` (su configuración lo pide, con
   `CONFIG_CC_OPTIMIZE_FOR_PERFORMANCE_O3_OFAST_SUB_OPTIONS`) y este árbol compila siempre con
   `-O2`, que es lo corriente en el kernel. Los controladores que Óxido OS usa están todos
   (se buscaron sus nombres en las dos imágenes: pantalla, táctil, sensor de movimiento, sonido,
   Wi-Fi, Bluetooth, USB, decodificador de video, cortafuegos).
5. **Instalar.** En la partición `boot`, con la tablet en su recuperación:

   ```sh
   scripts/usb.sh recuperacion              # la tablet reinicia en TWRP
   kernel/sm-t510/instalar.sh instalar      # comprueba que lo que hay es el respaldo; pide confirmación
   scripts/sistema.sh probar 300            # arranca 5 minutos y vuelve sola a la recuperación
   ```

   La recuperación (TWRP) no se toca: es el camino de vuelta. Antes esta receta decía probar
   primero en la partición de recuperación; es peor idea, porque ahí el kernel nuevo reemplaza
   a TWRP, y Óxido OS no sabe escribir particiones para devolverlo. El primer arranque conviene
   hacerlo con `sistema.sh probar`: si el kernel arranca pero el USB no, la tablet vuelve sola
   a la recuperación. Si el kernel no arranca del todo, hacen falta las teclas (paso 7).
6. **Comprobar.** Lo que se probó el 28-12-2026 con el 4.4.302, todo por el puerto de
   diagnóstico:

   | | |
   |---|---|
   | Arranque | Primer fotograma a los 1,9 s de partir el kernel; el firmware del sonido, entregado |
   | Pantalla | El sistema dibuja, duerme y despierta sin que el kernel reclame; copiar un fotograma cuesta lo mismo que antes |
   | Puerto de diagnóstico y documentos por USB | Andan; se copió y se canceló una copia |
   | Sonido | Un tono de 880 Hz por los parlantes, grabado por el micrófono: se oye |
   | Wi-Fi | Se unió sola a la red guardada, con cortafuegos; el router contesta en 17 ms |
   | Bluetooth | El chip abre y queda listo (no había parlante encendido para oír) |
   | Sensor de movimiento | Da la gravedad y el lado correcto |
   | Decodificador de video | 120 de 120 imágenes de 720p, a 219 por segundo (se contaron; no se compararon) |
   | Batería | Se lee |

   Sin comprobar, porque piden ojos, manos u oídos: que la imagen se vea bien en el panel
   (nadie lo miró; se sabe por lo que el sistema dibujó), el panel táctil y los botones con el
   dedo, el despertar con dos toques, los audífonos, una canción entera por Bluetooth. Tampoco el uso
   largo: lleva minutos, no días.

   El kernel con el parche (el que quedó puesto) cambia una sola función del USB. Con él se
   repitió el arranque (primer fotograma a los 1,95 s), la copia a pantalla, el sensor de
   movimiento, el chip Bluetooth, el puerto y los documentos por USB (una copia entera de
   300 MB en 17 s), y el registro del kernel. El sonido, el Wi-Fi y el decodificador de video
   no se repitieron con él.

   El kernel con el parche y `oxido.config` (29-12-2026, el que quedó puesto) pasó la tabla
   entera otra vez: primer fotograma a los 1,85 s; copia a pantalla igual; el tono de 880 Hz
   oído por el micrófono; el Wi-Fi unido a la red guardada; el chip Bluetooth; el sensor de
   movimiento; 120 de 120 imágenes de video; el puerto y los documentos por USB, con dos
   copias canceladas. El kernel monta `/dev` antes de partir Óxido OS, que le pone después
   sus restricciones. El registro del kernel no mostró nada nuevo.

   El kernel final (29-12-2026, el que quedó puesto: los tres parches y todo `oxido.config`,
   compilado desde cero) pasó la tabla entera, igual que cada uno de los cinco grupos
   intermedios: primer fotograma a los 1,9 s; copia a pantalla igual; el tono de 880 Hz oído
   por el micrófono; el Wi-Fi unido a la red guardada con su cortafuegos; el chip Bluetooth;
   el sensor de movimiento; 120 de 120 imágenes de video; el puerto y los documentos por USB,
   con dos copias canceladas. En el registro del kernel, de nuevo solo el reclamo del sensor
   de temperatura del chip gráfico.

   Todo esto lo repite `kernel/sm-t510/comprobar.sh`: sin argumentos comprueba el kernel que
   está corriendo, y con una imagen la instala primero y la arranca con el seguro. Es el guion
   con que se probaron los grupos, pasado en limpio después; así, en limpio, se corrió sobre
   el kernel ya instalado, no instalando uno.

   Un cuidado al comparar la copia a pantalla entre dos kernels: hay que medirla a la misma
   distancia del encendido. En el primer minuto la tablet corre al doble (ver «Rendimiento»
   en el README del repositorio), y todas las medidas de esta receta son de ese primer minuto.
7. **Volver atrás.** Si el kernel nuevo no arranca: Encendido + Volumen arriba con el cable
   puesto entra a TWRP, y `kernel/sm-t510/instalar.sh restaurar` devuelve `respaldo/boot.img`.
   Si tampoco eso, el modo descarga con Heimdall (ver el README del repositorio).

## Lo que no se sabe todavía

- Cómo se porta el 4.4.302 con el uso de días: lleva minutos.
- Por qué la tablet corre al doble durante el primer minuto y después baja, y si conviene que
  Óxido OS empuje los procesadores al tocar la pantalla.
- Si algo de lo quitado hacía falta para suspender el equipo o para un accesorio por USB
  (teclado, memoria, audífonos USB): Óxido OS todavía no usa nada de eso, y no se probó.
- Cuánto cuesta llevar Óxido OS al kernel actual del otro camino.
