# Proyectos parecidos y referencias

Lo que se encontró el 28-12-2026 buscando si ya existía algo como Óxido OS. Fue una búsqueda corta:
puede haber otros. De cada uno se anota lo que dice su propia página; ninguno se probó aquí.

No apareció ninguno que haga lo mismo: un solo programa en Rust que sea el sistema completo (pantalla,
táctil, sonido, USB y Bluetooth) directo sobre el kernel del equipo. En la SM-T510 sí hay otros
sistemas, y sobre todo otros kernels: ver «Para la SM-T510», más abajo (hallados después, al trabajar en
el kernel).

## Los más cercanos

| Proyecto | Qué es | En qué se parece | En qué es distinto | Licencia |
|---|---|---|---|---|
| [Cheip OS](https://github.com/cheipstudio-cmyk/cheip-os) | Sistema para teléfonos y tablets que dejaron de recibir actualizaciones | Interfaz y apps en Rust; revive equipos viejos; PIN; Música | Va sobre postmarketOS y el kernel oficial de Linux; interfaz con Slint y chip gráfico; apps de Android por Waydroid; más de veinte equipos en su lista | GPL-3.0 |
| [TabTop](https://github.com/tonluong/tabtop) | Escritorio Linux para tablets Android viejas | Reemplaza Android y conserva el kernel del fabricante; Bluetooth sin ayuda del kernel | Va sobre Alpine Linux y Xorg; el escritorio es en C y las apps en Rust con Slint; se arranca desde un PC; de Bluetooth, por ahora solo busca | MIT |

## Para la SM-T510

Hallados el 28-12-2026 buscando el código del kernel de la tablet. De cada uno, lo que dice su página.

- [sm-t510-ubuntu](https://github.com/chelovechishee/sm-t510-ubuntu): Ubuntu con GNOME en esta misma
  tablet, sobre **un kernel Linux actual** (7.3 más sus parches) en vez del 4.4 del fabricante. Dice
  tener andando pantalla (por KMS), chip gráfico (Panfrost), táctil, Wi-Fi y Bluetooth (los
  controladores de Samsung, llevados al kernel nuevo), sonido, cámaras, batería y USB-C en los dos
  papeles. Arranca desde el cargador de Samsung con un programa intermedio propio. Probado por su autor
  en una tablet, con el mismo cargador que la de este proyecto (T510XXU5CWA1). Sus parches al kernel van
  bajo GPL-2.0. Es el dato que cambia lo que se creía posible: hasta ahora este proyecto daba por hecho
  que este procesador no tenía soporte útil en un kernel actual.
- [android_kernel_gta3xlwifi](https://github.com/gta3xlwifi-dev/android_kernel_gta3xlwifi) y
  [la copia documentada de oddhap](https://github.com/oddhap/android_kernel_samsung_gta3xlwifi): el
  kernel 4.4 de Samsung para la SM-T510 **con los parches de la serie hasta la 4.4.302**, la última.
  Lo usan para LineageOS en la tablet.
- [T510-R-u5](https://github.com/physwizz/T510-R-u5): el kernel 4.4.177 de la SM-T510 (Android 11), con
  agregados para tener permisos de administrador en Android.

## Otros sistemas

- [Redox OS](https://www.redox-os.org): sistema completo en Rust, con kernel propio (no es Linux). En un
  teléfono [llegó a la pantalla de inicio de sesión](https://hackaday.com/2025/09/24/who-wants-a-rusty-old-smartphone),
  sin controlador para el táctil.
- [Fuchsia](https://fuchsia.googlesource.com/fuchsia/+/HEAD/src/connectivity/bluetooth/profiles/bt-a2dp/),
  de Google: kernel propio. Tiene audio por Bluetooth (A2DP) con bibliotecas en Rust.
- [Xous](https://github.com/betrusted-io/xous-core): micronúcleo en Rust para equipos pensados para la
  seguridad, como el Precursor.
- [postmarketOS](https://postmarketos.org): Linux para teléfonos y tablets. No se encontró la SM-T510; su
  `samsung-gt510` es otra tablet, de 2015.
- [CrimsonOS](https://dev.to/chad_wiley_9633c3427c2b25/crimsonos-building-a-mobile-os-from-the-firmware-up-5082):
  sistema móvil que dibuja directo en la pantalla, sin compositor; en pruebas en una Raspberry Pi 5.
- [ZubrOS](https://www.linuxtoday.com/blog/zubros-app-manifests-and-native-service-boundaries-in-an-experimental-linux-phone-environment/):
  entorno experimental sobre postmarketOS, con un servicio en Rust para el equipo. Sin código publicado.

## Programas que hacen de interfaz en un equipo

- [Plato](https://github.com/baskerville/plato): lector de documentos para los Kobo, sobre su firmware.
- [Oxide](https://github.com/Eeems-Org/oxide): entorno de escritorio para las tablets reMarkable.

## Piezas que pueden servir

- [Bumble](https://github.com/google/bumble): pila de Bluetooth en Python. Con ella se prueba la nuestra
  (`scripts/parlante_virtual.py`).
- [TrouBLE](https://github.com/embassy-rs/trouble): pila de Bluetooth de bajo consumo en Rust. No cubre
  audífonos y parlantes clásicos.
- [Slint sin escritorio](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_linuxkms/):
  cómo dibuja Slint directo sobre DRM/KMS, para comparar con `src/directo/kms.rs`.

## Dos cuidados

- **Licencias.** Mirar ideas no obliga a nada; copiar código sí. El de Cheip OS es GPL-3.0: usarlo aquí
  obligaría a publicar Óxido OS con esas mismas condiciones. Antes de copiar algo de cualquiera de estos
  proyectos, revisar su licencia.
- **El nombre.** Ya existen [OxidOS Automotive](https://oxidos.io),
  una empresa con un sistema en Rust para autos, y varios proyectos de aprendizaje llamados OxidOS. Conviene
  pensarlo antes de hacer público el proyecto.
