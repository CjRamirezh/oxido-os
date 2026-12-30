# Seguridad

> **In English:** please do not report security problems in a public issue. Use «Report a
> vulnerability» in the Security tab of this repository (GitHub's private form). English is
> fine. This is a one-person project: expect an answer within about two weeks, not hours.

## Cómo avisar de una falla de seguridad

**No abras un issue público.** Usa el formulario privado de GitHub: en la pestaña «Security»
del repositorio, «Report a vulnerability». Lo ve solo quien mantiene el proyecto.

Sirve que cuentes:

- qué se puede hacer que no debería poderse (leer archivos con la tablet bloqueada, entrar por
  la red, botar el sistema con un archivo);
- cómo repetirlo, paso a paso, y de qué manera corrías Óxido OS (tablet, emulador, simulador);
- qué versión: el commit, o lo que dice `adb shell estado`.

No mandes datos personales tuyos ni de otros en el reporte.

## Qué esperar

Óxido OS lo mantiene una persona en su tiempo libre. No hay recompensas ni plazos garantizados.
Lo que sí:

- una respuesta de que el aviso llegó, normalmente dentro de dos semanas;
- si se confirma, un arreglo en la rama `main` y una nota pública que cuenta la falla, con tu
  nombre si quieres que aparezca;
- se te pide no publicar los detalles hasta que el arreglo esté, o hasta 90 días después del
  aviso, lo que pase primero.

## Qué versión se arregla

Solo la rama `main`. No hay versiones publicadas con mantenimiento aparte: quien instala Óxido
OS lo compila desde el código, y un arreglo llega actualizando y volviendo a instalar.

## Qué cuenta como falla de seguridad

Óxido OS dice proteger algunas cosas. Una manera de saltárselas es una falla de seguridad:

- **La pantalla de bloqueo con PIN:** abrir la tablet sin el PIN, saltarse la espera tras los
  errores, o sacar el PIN por el puerto de diagnóstico.
- **Las dos puertas del USB** (el puerto de diagnóstico y los archivos por USB): usarlas sin
  que la persona las haya abierto, o con la tablet bloqueada hacer más de lo que el README dice
  que se puede.
- **La red:** que el equipo conteste o acepte desde la red algo que no pidió, con el cortafuegos
  puesto; fallas al acordar las claves del Wi-Fi; que una respuesta falsa de la red (de
  direcciones, de nombres, de la hora) logre algo más que lo que se espera de una red hostil.
- **El Bluetooth:** emparejarse o conectarse sin que la persona lo acepte; leer memoria o botar
  el sistema con mensajes mal hechos.
- **Los archivos que el sistema abre** (videos, fotos, música, documentos, subtítulos): que un
  archivo hecho a propósito ejecute código, lea lo que no debe o bote el sistema. En la tablet
  Óxido OS es el primer programa: si se cae, se cae el equipo.

## Lo que ya se sabe y no es una falla

Son límites conocidos del diseño, no secretos: se pueden conversar en un issue público.

- **Los datos no van cifrados.** Quien arranque la tablet en su recuperación puede leerlos y
  quitar el PIN. El PIN protege de quien tiene la tablet encendida en la mano, no de eso.
- **El cargador de arranque queda desbloqueado**: quien tenga la tablet y un cable puede
  cambiarle el sistema.
- **Un computador al que ya se le dejó pasar** sigue viendo lo que se le permitió hasta que se
  saque el cable.
- **El programa del sistema no va firmado**: se cambia por el puerto de diagnóstico, una vez
  que la persona lo abrió.
- **La hora por la red no viene firmada.** Una red hostil puede dar una hora falsa (dentro de
  lo creíble); nada del sistema decide en qué confiar según la hora.
- **No hay WPA3**, y a una red abierta lo que viaja no va cifrado.
- **Las apps no están aisladas entre sí**: son parte de un mismo programa.

Si crees que alguna de estas debería cambiar, es una idea bienvenida, no un secreto.

## Fallas en lo que el proyecto usa

- De una biblioteca de Rust de la que depende: avísale a ese proyecto. Si afecta a Óxido OS de
  una manera particular, avisa aquí también.
- De las apps de ArtCraft (PDFCraft, GridCraft, WordCraft, DeckCraft): son proyectos aparte, con
  sus propios repositorios. Lo que las conecta (`src/*app.rs`) sí es de aquí.
- Del kernel o del firmware de un equipo: a su fabricante. Si el arreglo es un parche que este
  proyecto puede llevar en `kernel/`, cuenta aquí.
