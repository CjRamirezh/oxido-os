# Kernel de la Samsung Galaxy Tab A 10.1 (2019), SM-T510

**Estado: código y compilador conseguidos; sin compilar ni probar todavía** (28-12-2026). Lo de
«El kernel que trae hoy» está leído de la imagen de arranque y del equipo (26-12-2026). De la
receta está hecho: encontrar el código (con los parches de la serie ya juntados), bajar el
compilador y comprobar que corre, y la herramienta que arma la imagen de arranque con un kernel
nuevo. Falta compilarlo, compararlo con el actual y probarlo en la tablet.

Hay además otro camino que esta receta no contemplaba: un kernel Linux actual para esta misma
tablet (ver «Los dos caminos»).

## El kernel que trae hoy

Se lee con `scripts/kernel.py revisar respaldo/boot.img`, o con la tablet conectada.

| | |
|---|---|
| Versión | Linux 4.4.177, compilado el 3 de abril de 2023 con GCC 4.9 |
| Origen | El de la ROM instalada: código del fabricante, compilado por terceros |
| Corresponde a | Android 11, nivel de parches de diciembre de 2022 (lo declara la imagen) |
| Configuración | 1628 opciones encendidas; casi todo va dentro del kernel (2 módulos) |
| Parches | La serie 4.4 dejó de recibirlos en febrero de 2022 |

Alcanza para todo lo que Óxido OS hace hoy en la tablet, y está comprobado en ella: correr sin
Android, arrancar desde un disco de inicio, ser el sistema del equipo y el puerto de diagnóstico.

Lo que Óxido OS usa de él:

- **Pantalla**: controlador DECON de Exynos con memoria ION (`CONFIG_EXYNOS_DECON_FB`).
- **Táctil y botones**: por evdev (`CONFIG_TOUCHSCREEN_FTS1BA90A`, `CONFIG_KEYBOARD_GPIO`).
- **Almacenamiento**: eMMC dentro del kernel (`CONFIG_MMC_DW`).
- **USB como dispositivo**, con FunctionFS: el puerto de diagnóstico y los archivos por USB.
- **Sonido**: la tarjeta de ALSA del procesador de sonido (ABOX) con los dos amplificadores
  de los parlantes (TFA9896). Los dos piden firmware al arrancar, y el kernel sabe pedírselo
  a un programa (`CONFIG_FW_LOADER_USER_HELPER_FALLBACK`): se lo entrega Óxido OS desde la
  partición `vendor`, que por eso hay que dejar como está.
- **Batería, brillo y reloj.**

Lo que trae y Óxido OS todavía no usa: el Wi-Fi y el Bluetooth (controlador SCSC, que necesita
el firmware cerrado del fabricante), suspender el equipo, cifrado de disco (dm-crypt y cifrado
de ext4, con AES del procesador), aislamiento de programas (seccomp) y cortafuegos (netfilter).

Cómo arranca:

- La imagen de arranque (`boot`, 32 MiB) lleva cabecera versión 1 y **solo el kernel**, sin
  comprimir: 26 MiB. No trae disco de inicio, y a la partición le sobran 6 MiB.
- El árbol de dispositivos va en particiones aparte (`dtb` y `dtbo`).
- En el arranque normal el cargador le pide al kernel ignorar el disco de inicio, montar la
  partición `system` y correr su `/init`. Así arranca hoy Óxido OS.

## Defectos conocidos

- **Leer el dato de un pedido de control con una transferencia a medio recibir cuelga el
  kernel.** Visto el 26-12-2026 con los documentos por USB: el computador cancela una copia
  hacia la tablet y manda el pedido de control «cancelar», que trae 6 bytes; cuando Óxido OS
  lee esos 6 bytes (una lectura corriente por el control de FunctionFS) con la copia a medias,
  el equipo deja de responder y lo reinicia el perro guardián. El cargador lo anota como
  «Safe Kernel PANIC» con `WDT_RST`, y el registro del kernel no alcanza a decir nada. El mismo
  pedido, sin una copia a medias, no hace nada malo (probado); tampoco contestar, en reposo, un
  pedido de control que lleva datos hacia el computador. No se sabe en qué parte del kernel está: la del controlador USB
  (`dwc3`) o la de FunctionFS.

  Óxido OS lo esquiva sin tocar el kernel: no lee ese dato y rechaza el pedido
  (`src/directo/archivos_usb/`). Con un kernel corregido podría aceptarlo, y cancelar sería más
  limpio. Para reproducirlo hace falta el código de antes de esa corrección; cómo se dio con él
  está en el README, en «Los documentos por USB».

## Qué le cambiaríamos

Por orden de provecho:

1. **El defecto de arriba**, si aparece dónde está: es de los que botan el equipo entero.
2. **Los parches de la serie 4.4 que le faltan** (de la 4.4.177 a la 4.4.302, la última). Es
   juntar el código del fabricante con la rama estable `linux-4.4.y`; donde el fabricante tocó
   lo mismo habrá que resolver a mano. Después de la 4.4.302 no hay más: esta serie no se
   mantiene, y el chip no tiene soporte útil en un kernel actual.
3. **La configuración** de [`oxido.config`](oxido.config): que monte `/dev` solo y que proteja su
   propia memoria contra escritura.
4. **Quitar lo que solo sirve a Android**, de a poco y midiendo: cada controlador que no se usa
   es código que corre con todos los permisos.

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
2. **La configuración.** No hace falta encontrar la original: se usa la del kernel que funciona.

   ```sh
   scripts/kernel.py config respaldo/boot.img > <árbol>/.config
   cd <árbol>
   scripts/kconfig/merge_config.sh -m .config <óxido>/kernel/sm-t510/oxido.config
   make ARCH=arm64 olddefconfig
   ```

3. **Compilar**, con el compilador que pide este kernel (GCC 4.9 de Android para ARM de 64 bits,
   el mismo con que está hecho el actual):

   ```sh
   export PLATFORM_VERSION=11 ANDROID_MAJOR_VERSION=r
   make ARCH=arm64 CROSS_COMPILE=aarch64-linux-android- -j"$(nproc)" Image
   ```

   El compilador sale del repositorio de Android
   (`platform/prebuilts/gcc/linux-x86/aarch64/aarch64-linux-android-4.9`, en una versión que
   todavía lo traiga: la etiqueta `android-9.0.0_r61` sirve; pesa 30 MB). Su
   `aarch64-linux-android-gcc` es un programa en Python 2 que solo llama al de verdad
   (`real-aarch64-linux-android-gcc`); en un PC sin Python 2 basta con apuntar a ese. Comprobado:
   corre en un Ubuntu actual y se presenta igual que el del kernel de la tablet
   («4.9.x 20150123»).

4. **Revisar** lo que salió: `scripts/kernel.py revisar arch/arm64/boot/Image`.
5. **Empaquetar.** La imagen es la cabecera de `respaldo/boot.img` con el kernel nuevo en lugar
   del viejo:

   ```sh
   scripts/imagen.py --kernel <árbol>/arch/arm64/boot/Image respaldo/boot.img dist/boot-nuevo.img
   ```

   Comprobado con el kernel del propio respaldo: sale la imagen original, byte por byte. El
   kernel no puede pasar de lo que cabe en la partición (32 MiB; el actual pesa 26).
6. **Probar sin arriesgar el arranque normal.** Primero en la partición de **recuperación**,
   junto al disco de inicio de Óxido OS, entrando con las teclas: si el kernel nuevo no
   arranca, encender normal sigue funcionando. Recién después, en `boot`.
7. **Volver atrás.** `respaldo/boot.img` y `respaldo/recovery.img`, desde TWRP o, si nada
   arranca, desde el modo descarga con Heimdall (ver el README del repositorio).

## Lo que no se sabe todavía

- Si el árbol con los parches compila con esta configuración sin cambios.
- Si un kernel rehecho arranca. Con el cargador desbloqueado la tablet ya arranca un kernel
  compilado por terceros, así que debería; no está probado aquí.
- Si el kernel con los parches se porta igual que el actual en todo lo que Óxido OS usa (pantalla,
  sonido, Wi-Fi, Bluetooth, USB, decodificador de video): son los mismos controladores, pero no
  es el mismo código.
- Cuánto cuesta llevar Óxido OS al kernel actual del otro camino.
