# Proyectos parecidos y referencias

Lo que se encontró el 28-12-2026 buscando si ya existía algo como Óxido OS. Fue una búsqueda corta:
puede haber otros. De cada uno se anota lo que dice su propia página; ninguno se probó aquí.

No apareció ninguno que funcione en la SM-T510, ni uno que haga lo mismo: un solo programa en Rust que
sea el sistema completo (pantalla, táctil, sonido, USB y Bluetooth) directo sobre el kernel del equipo.

## Los más cercanos

| Proyecto | Qué es | En qué se parece | En qué es distinto | Licencia |
|---|---|---|---|---|
| [Cheip OS](https://github.com/cheipstudio-cmyk/cheip-os) | Sistema para teléfonos y tablets que dejaron de recibir actualizaciones | Interfaz y apps en Rust; revive equipos viejos; PIN; Música | Va sobre postmarketOS y el kernel oficial de Linux; interfaz con Slint y chip gráfico; apps de Android por Waydroid; más de veinte equipos en su lista | GPL-3.0 |
| [TabTop](https://github.com/tonluong/tabtop) | Escritorio Linux para tablets Android viejas | Reemplaza Android y conserva el kernel del fabricante; Bluetooth sin ayuda del kernel | Va sobre Alpine Linux y Xorg; el escritorio es en C y las apps en Rust con Slint; se arranca desde un PC; de Bluetooth, por ahora solo busca | MIT |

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
