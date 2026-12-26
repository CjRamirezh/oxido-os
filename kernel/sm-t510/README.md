# Kernel de la Samsung Galaxy Tab A 10.1 (2019), SM-T510

**Estado: receta escrita, sin ejecutar.** Lo de «El kernel que trae hoy» está leído de la
imagen de arranque y del equipo (26-12-2026). Los pasos para rehacerlo no se han corrido: falta
bajar el código, compilarlo y probarlo en la tablet.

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
- **USB como dispositivo**, con FunctionFS: el puerto de diagnóstico.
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

## Qué le cambiaríamos

Por orden de provecho:

1. **Los parches de la serie 4.4 que le faltan** (de la 4.4.177 a la 4.4.302, la última). Es
   juntar el código del fabricante con la rama estable `linux-4.4.y`; donde el fabricante tocó
   lo mismo habrá que resolver a mano. Después de la 4.4.302 no hay más: esta serie no se
   mantiene, y el chip no tiene soporte útil en un kernel actual.
2. **La configuración** de [`oxido.config`](oxido.config): que monte `/dev` solo y que proteja su
   propia memoria contra escritura.
3. **Quitar lo que solo sirve a Android**, de a poco y midiendo: cada controlador que no se usa
   es código que corre con todos los permisos.

## La receta

1. **El código.** Samsung publica el de cada modelo y versión en su centro de código abierto
   (opensource.samsung.com, buscando SM-T510). No se ha bajado aquí.
   Los árboles públicos del mismo chip en GitHub (`samsungexynos7885` y derivados) traen
   teléfonos con Exynos 7885, pero no la configuración de esta tablet (revisado el 26-12-2026).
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
   make ARCH=arm64 CROSS_COMPILE=aarch64-linux-android- -j"$(nproc)" Image
   ```

4. **Revisar** lo que salió: `scripts/kernel.py revisar arch/arm64/boot/Image`.
5. **Empaquetar.** La imagen es la cabecera de `respaldo/boot.img` con el kernel nuevo en lugar
   del viejo. Falta esa herramienta: `scripts/imagen.py` hoy conserva el kernel del respaldo y
   solo cambia el disco de inicio. El kernel no puede pasar de lo que cabe en la partición
   (32 MiB).
6. **Probar sin arriesgar el arranque normal.** Primero en la partición de **recuperación**,
   junto al disco de inicio de Óxido OS, entrando con las teclas: si el kernel nuevo no
   arranca, encender normal sigue funcionando. Recién después, en `boot`.
7. **Volver atrás.** `respaldo/boot.img` y `respaldo/recovery.img`, desde TWRP o, si nada
   arranca, desde el modo descarga con Heimdall (ver el README del repositorio).

## Lo que no se sabe todavía

- Si el código publicado por Samsung compila con esta configuración sin cambios.
- Si un kernel rehecho arranca. Con el cargador desbloqueado la tablet ya arranca un kernel
  compilado por terceros, así que debería; no está probado aquí.
- Cuánto cuesta juntar los parches de la 4.4.302 con los cambios del fabricante.
