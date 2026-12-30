# Cómo aportar a Óxido OS

> **In English:** this project is written in Spanish: code, comments, commit messages and
> documents. Issues and pull request conversations in English are welcome, and you will get an
> answer in English. Code and commit messages need to be in Spanish to be merged; if that is
> what stops you, open the pull request anyway and say so: we can sort the wording out together.

Gracias por el interés. Esto cuenta qué se recibe, cómo se prepara un cambio y qué reglas sigue
el proyecto. Es largo porque el proyecto tiene algunas costumbres poco comunes; lo esencial está
en «Lo mínimo».

## Qué clase de proyecto es

Óxido OS es un proyecto personal, mantenido por una persona en su tiempo libre. Eso significa:

- No hay plazos prometidos. Un reporte o un cambio puede tardar días o semanas en tener respuesta.
- Quien mantiene el proyecto decide qué entra. Un cambio bien hecho puede quedar fuera si lleva
  al proyecto a donde no quiere ir; por eso conviene conversar antes (ver más abajo).
- Está probado de punta a punta en un solo equipo, la Samsung SM-T510. Lo que hay para otros
  equipos es lo que el código ofrece, no una promesa.

## Lo mínimo

1. Arreglos chicos (una falla, un texto, una prueba que falta): manda el pull request directo.
2. Cambios grandes, apps nuevas, equipos nuevos o dependencias nuevas: abre primero un issue y
   espera una respuesta antes de escribir el código.
3. Todo va en español: nombres, comentarios, mensajes de commit y documentos.
4. `scripts/pruebas.sh` y `scripts/privacidad.py` tienen que pasar.
5. Di qué comprobaste y dónde (PC, emulador o un equipo real), y qué no.

## Maneras de ayudar

No todo es código:

- **Reportar una falla.** Con qué equipo o de qué manera lo corres (simulador, emulador, tablet),
  qué hiciste, qué esperabas y qué pasó. En la tablet, `adb shell registro` trae las últimas
  líneas del registro del sistema.
- **Comprobar lo que nadie ha comprobado.** El README tiene una sección «Qué se ha comprobado y
  qué no». Cada línea de «sin comprobar» es una ayuda concreta: probarlo y contar qué pasó.
- **Probarlo en otro equipo.** [PORTAR.md](PORTAR.md) lleva de la mano, de menor a mayor riesgo.
  El primer paso no arriesga nada: `scripts/kernel.py revisar` dice si el kernel de un equipo
  alcanza. Contar el resultado ya sirve, aunque no sigas.
- **Mejorar un documento.** Si algo no se entiende, eso es una falla del documento.
- **Código.** Lo que sigue.

## Preparar el computador

Para el simulador y las pruebas basta Rust estable (el proyecto se desarrolla con la versión
estable del momento; no se usa la nocturna). En Linux hacen falta además las cabeceras de ALSA
y `pkg-config`; en Debian y Ubuntu:

```sh
sudo apt install libasound2-dev pkg-config     # para compilar
sudo apt install python3 python3-pil           # para los scripts y sus pruebas
```

```sh
git clone <la dirección del repositorio> && cd oxido-os
cargo run                  # el simulador, en una ventana
scripts/pruebas.sh         # todas las pruebas
```

Para la tablet, el emulador y las apps de ArtCraft hace falta más: está en «Requisitos» del
[README](README.md). Nada de eso es necesario para aportar al sistema base. Las apps de ArtCraft
no vienen en el repositorio; sin su código, sus pruebas simplemente no corren, y la revisión
automática tampoco las corre.

## Antes de escribir código

Conversa primero, en un issue, si el cambio:

- agrega una app, una función que se ve o un ajuste nuevo;
- cambia cómo se le habla al hardware o al kernel;
- suma una dependencia, o cambia la versión de una;
- toca muchas partes a la vez, o reordena código sin cambiar lo que hace;
- lleva el sistema a un equipo nuevo.

No es un trámite: es para que no trabajes en algo que después no entre. Un issue de dos párrafos
(qué quieres hacer y por qué) basta.

## Las reglas del código

### Idioma

Todo en español, y en español sencillo: nombres de funciones y variables, comentarios, textos de
la interfaz, mensajes de commit. Los nombres que vienen de fuera se dejan como son (los de Rust,
los de las bibliotecas, los del kernel). La interfaz en pantalla está solo en español. Las órdenes
del puerto de diagnóstico, en cambio, tienen nombre y respuesta en español y en inglés
(`idioma.t("…", "…")`): una orden o un texto nuevo ahí va en los dos.

Los comentarios dicen por qué, no qué: lo que costó averiguar, lo que el hardware hace distinto
de lo que uno esperaría, lo que se rompe si se cambia.

### Estilo

El código no pasa por `rustfmt` (el archivo `rustfmt.toml` lo deja apagado, para que nadie
reordene el repositorio entero sin querer). Sigue el estilo del archivo que tocas y no cambies
el formato de las líneas que no tocas: un cambio se tiene que poder leer.

### Pruebas

- Todo cambio de comportamiento viene con su prueba. Las pruebas de la interfaz tocan y deslizan
  como lo haría una persona (ver `src/tests.rs`).
- Lo que arma o lee datos (paquetes de red, archivos, mensajes para el kernel) se escribe sin
  entrada ni salida adentro, para que se pruebe entero en el PC. Así están hechos el Wi-Fi, el
  Bluetooth y los lectores de video.
- `scripts/pruebas.sh` tiene que pasar entero.
- Si cambia algo que se ve: `scripts/capturas.sh` rehace las imágenes de `shots/`. Míralas antes
  de subirlas.

### Es el primer programa del equipo

En la tablet, Óxido OS es el proceso 1: si se cae, se cae el equipo entero. Por eso:

- Lo que lee datos de fuera (un archivo, la red, el USB, el Bluetooth) no puede caerse con datos
  malos: nada de `unwrap()` ni de índices sin revisar sobre lo que llega. Un archivo cortado o
  mal hecho se rechaza con un mensaje.
- `unsafe` solo donde se le habla al kernel, y con un comentario que diga qué se está suponiendo.
- Lo propio de un equipo va detrás de su perfil (`equipos/<id>.json`). Lo que funciona en los
  equipos ya probados no debe cambiar por sumar otro.

### Dependencias

Pocas, y conversadas antes. El proyecto prefiere escribir lo que necesita cuando es acotado (así
están hechos el Wi-Fi, el Bluetooth, el MTP y los lectores de video). Si igual hace falta una:

- su licencia tiene que ser permisiva; `scripts/licencias.py` avisa si aparece una que obligue a
  algo más;
- se agrega igual en los tres manifiestos (`Cargo.toml`, `con-pdfcraft/Cargo.toml` y
  `con-artcraft/Cargo.toml`); una prueba avisa si dejan de coincidir.

### Código y archivos de otros

- No copies código de otro proyecto si su licencia no es compatible con la de este (MIT o
  Apache 2.0). En particular, no copies código del kernel Linux ni de Android a `src/`: las
  estructuras con que se le habla al kernel se escriben de nuevo, y el archivo dice qué cabecera
  describen. La excepción es la carpeta `kernel/`, que va bajo GPL-2.0.
- Nada de firmware, imágenes de fábrica ni archivos sacados de un equipo.
- Los archivos de prueba (videos, sonidos, imágenes) se generan aquí, con un script que quede en
  el repositorio. Nada con derechos de otros.

### Datos personales

El repositorio es público. Ni en los archivos, ni en los commits, ni en los issues van nombres
de personas, correos, rutas de tu carpeta personal (`/home/…`), números de serie, direcciones
de red o físicas de tus aparatos, ni nombres de redes Wi-Fi o de aparatos Bluetooth (tuyos o de
tus vecinos: las búsquedas los muestran). En los ejemplos se usa `/home/usuario` y datos
inventados.

```sh
scripts/privacidad.py              # revisa los archivos
scripts/privacidad.py --por-subir  # revisa lo que está listo para el próximo commit
```

Avisa de lo más común; no reemplaza mirar lo que subes. Revisa también los registros y las
capturas de pantalla que pegues en un issue.

### La documentación dice la verdad

El README separa lo comprobado en un equipo real, lo comprobado solo en el emulador o en el PC,
y lo que no se ha comprobado, con su fecha. Un cambio sigue esa regla:

- No se escribe «funciona» de algo que nadie vio funcionar. Se escribe qué se probó, dónde y
  qué falta.
- Si tu cambio no se pudo probar en un equipo real, dilo. No es un problema: es información.

## Commits y pull requests

- Un commit por cada parte terminada, con las pruebas pasando.
- El título dice qué cambia, en español y sin punto final («Videos: subtítulos junto al
  archivo»). El cuerpo dice por qué, y qué se comprobó y cómo.
- Un pull request, un tema. Si mezcla un arreglo con un reordenamiento, se pide separarlo.
- La revisión automática corre las pruebas, el revisor de licencias y el de datos personales.
  Tiene que quedar en verde.
- Quien mantiene el proyecto revisa, pide cambios si hacen falta y fusiona. Puede ajustar
  detalles al fusionar (un nombre, un texto) para que calce con el resto.

## Cambios que tocan un equipo de verdad

Lo que escribe en las particiones de un equipo, cambia su arranque o su parte USB puede dejarlo
sin sistema. Un cambio así tiene que decir:

- en qué equipo se probó y cómo se vuelve atrás si falla;
- que no cambia lo que ya funciona en los equipos probados (va detrás del perfil).

Quien mantiene el proyecto lo prueba en la tablet de referencia antes de fusionar, así que estos
cambios tardan más. Los cambios al kernel de un equipo siguen además
[kernel/README.md](kernel/README.md).

## Aportes hechos con ayuda de inteligencia artificial

Buena parte de Óxido OS se escribió con ayuda de un asistente de inteligencia artificial, y el
historial lo dice en cada commit. Los aportes hechos así se aceptan, con tres condiciones:

1. **Dilo** en el pull request.
2. **Entiende y prueba lo que mandas.** Tienes que poder explicar el cambio y haberlo corrido.
   Un cambio que nadie corrió no se revisa.
3. **Respondes tú** por el aporte, incluida su licencia: que no copia código de otros.

Lo mismo vale para los issues: un reporte tiene que venir de algo que viste pasar.

## Licencia de lo que aportas

Salvo que digas expresamente otra cosa, todo aporte que envíes para incluirlo en Óxido OS se
entiende entregado bajo la misma licencia doble del proyecto (MIT o Apache 2.0, a elección de
quien lo use), sin condiciones adicionales. Lo que va en la carpeta `kernel/` se entrega bajo
GPL-2.0. No se pide firmar nada. El detalle está en «Licencia» del [README](README.md).

## Seguridad y trato

- Una falla de seguridad no se reporta en un issue público: ver [SECURITY.md](SECURITY.md).
- El trato entre quienes participan: ver [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
