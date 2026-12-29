# El kernel

Óxido OS no trae kernel propio: corre sobre el kernel Linux que ya tiene cada equipo. Esta
carpeta es la puerta para trabajar en esa otra mitad: saber si el kernel de un equipo sirve,
dejar escrito cómo se rehace y juntar lo que haya que cambiarle.

Es un trabajo paralelo al de Óxido OS y con sus propias reglas, porque el kernel es de otros:

- **Licencia.** Lo que hay en esta carpeta va bajo **GPL-2.0** (`LICENSE`, aquí mismo), la del
  kernel Linux, porque los parches y las configuraciones derivan de él. El resto del repositorio
  sigue con su licencia doble MIT o Apache-2.0.
- **Los árboles del kernel no van aquí.** Pesan cientos de megabytes y tienen su propia
  historia. Cada uno va en su repositorio; aquí queda la receta que lo señala.
- **Lo cerrado no se puede traer.** El firmware y los controladores sin código fuente de cada
  fabricante (el del Wi-Fi, por ejemplo) no se redistribuyen: se usan los que el equipo ya tiene.
- **Quien reparte un kernel compilado ofrece su código.** Es lo que pide la GPL; con la receta y
  el repositorio del árbol queda cumplido.

## ¿Sirve el kernel de mi equipo?

`scripts/kernel.py` lo revisa leyendo su configuración, que casi todos los kernels de Android
llevan dentro:

```sh
scripts/kernel.py revisar boot.img       # una imagen de arranque (también recovery.img, Image, .config)
scripts/kernel.py revisar                # el equipo conectado por adb: Android, una recuperación u Óxido OS
scripts/kernel.py comparar a.img b.img   # qué cambia en la configuración de un kernel a otro
adb shell zcat /proc/config.gz | scripts/kernel.py revisar -
```

Dice qué tiene, qué le falta y para qué alcanza: correr Óxido OS sin Android, arrancar solo desde
un disco de inicio, ser el sistema del equipo y abrir el puerto de diagnóstico por USB. También
avisa si su serie ya no recibe parches y qué protecciones trae encendidas.

Es un primer filtro: mira lo que el kernel dice ofrecer. Que la pantalla y el táctil funcionen
de verdad se comprueba en el equipo, como cuenta [PORTAR.md](../PORTAR.md).

## Qué pide Óxido OS

La lista completa, con el nombre de cada opción, está en `scripts/kernel.py`. En resumen:

| Para | Hace falta |
|---|---|
| Lo básico | 64 bits (ARM o PC), `/dev`, `/proc`, `/sys`, `/tmp` en memoria, entradas por evdev y ext4 |
| La pantalla | Un camino: DRM/KMS, el framebuffer clásico o, en Samsung Exynos, ION + DECON |
| Arrancar desde un disco de inicio | Disco de inicio comprimido con xz |
| Ser el sistema del equipo | ext4 y el almacenamiento dentro del kernel, no como módulos |
| El puerto de diagnóstico y los archivos por USB | USB como dispositivo, con FunctionFS |
| El Wi-Fi | El controlador del chip, el Wi-Fi corriente del kernel (`cfg80211`), enchufes de paquetes y la red IPv4 |
| El sonido | ALSA y, si los chips piden firmware, que el kernel sepa pedírselo a un programa cuando no lo encuentra solo |

## Equipos

| Equipo | Kernel que usa | Receta | Estado |
|---|---|---|---|
| Samsung SM-T510 | Linux 4.4.302: el del fabricante con los parches de su serie, compilado aquí (traía el 4.4.177) | [sm-t510/](sm-t510/README.md) | La tablet corre el 4.4.302 compilado aquí, con tres parches propios (uno corrige un defecto del USB) y sin lo que solo le servía a Android: 124 opciones apagadas en su `oxido.config` (comprobado) |

## Sumar un equipo

Una carpeta `kernel/<id>/` (el mismo `id` de su perfil en `equipos/`) con:

1. **`README.md`**: qué kernel trae hoy, de dónde sale su código, qué se le cambia y por qué,
   cómo se compila, cómo se instala y cómo se vuelve atrás. Y, sobre todo, qué de eso está
   comprobado en el equipo y qué no.
2. **`oxido.config`**: las opciones que Óxido OS quiere distintas, y nada más. La configuración
   completa no hace falta: se saca del kernel que ya funciona (`scripts/kernel.py config`).
3. **Parches**, si los hay, como archivos `.patch` numerados.

El árbol completo del kernel, en un repositorio aparte, enlazado desde el `README.md`.

Antes de proponer un cambio al kernel de un equipo: tener respaldo de sus particiones de
arranque y una forma de rescate probada. Un kernel que no arranca deja al equipo sin sistema
hasta rescatarlo.
