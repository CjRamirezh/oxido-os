#!/usr/bin/env bash
# Compila el kernel de la SM-T510 con la configuración del que ya funciona en la tablet y arma
# la imagen para su partición «boot». No escribe nada en la tablet.
#
#   kernel/sm-t510/compilar.sh <árbol del kernel> <carpeta del compilador> [carpeta de trabajo]
#
#   árbol        el código (ver README.md, «La receta»); no se modifica: se compila en una
#                copia, en la carpeta de trabajo (por defecto, «copia-oxido» al lado del árbol)
#   compilador   la carpeta con aarch64-linux-android-gcc y compañía (GCC 4.9 de Android)
#
# OXIDO=1 suma los cambios de oxido.config (así es el kernel que corre la tablet); sin eso, la
# configuración queda igual a la del kernel del respaldo, que es lo que conviene probar primero.
# Los parches de parches/ se aplican siempre, en orden; PARCHES=0 compila el árbol tal cual.
#
# Deja dist/kernel-sm-t510.Image y dist/boot-sm-t510.img (con OXIDO=1: …-oxido.Image y
# …-oxido.img, para no pisar los otros).
set -euo pipefail
[ $# -ge 2 ] || { sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 1; }
AQUI="$(cd "$(dirname "$0")" && pwd)"
RAIZ="$(cd "$AQUI/../.." && pwd)"
ARBOL="$(cd "$1" && pwd)"
COMPILADOR="$(cd "$2" && pwd)"
SALIDA="${3:-$ARBOL/../copia-oxido}"
RESPALDO="$RAIZ/respaldo/boot.img"

[ -f "$ARBOL/Makefile" ] || { echo "No veo un kernel en $ARBOL." >&2; exit 1; }
[ -x "$COMPILADOR/aarch64-linux-android-gcc" ] || { echo "No veo aarch64-linux-android-gcc en $COMPILADOR." >&2; exit 1; }
[ -f "$RESPALDO" ] || { echo "Falta respaldo/boot.img: de ahí salen la configuración y la cabecera de la imagen." >&2; exit 1; }
mkdir -p "$SALIDA"
SALIDA="$(cd "$SALIDA" && pwd)"

export PATH="$COMPILADOR:$PATH"
export ARCH=arm64 CROSS_COMPILE=aarch64-linux-android-
# El árbol del fabricante decide cosas según la versión de Android para la que se compila, y la
# espera en el ambiente: en la configuración (ANDROID_VERSION) y en el código C (KCFLAGS). Sin
# la primera, la configuración pierde la protección de pila; sin la segunda, no compila.
export PLATFORM_VERSION=11 ANDROID_MAJOR_VERSION=r ANDROID_VERSION=110000
export KCFLAGS=-DANDROID_VERSION=110000
# Que el kernel no lleve escrito el nombre de quien lo compiló ni el de su computador.
export KBUILD_BUILD_USER="${KBUILD_BUILD_USER:-oxido}" KBUILD_BUILD_HOST="${KBUILD_BUILD_HOST:-oxido}"

# Se compila en una copia del árbol y dentro de ella, como lo hace el fabricante. Compilando en
# carpeta aparte (O=…) el kernel queda con la ruta completa de cada archivo de código escrita
# en sus mensajes, o sea con el nombre de la carpeta personal de quien lo compiló; además, dos
# archivos del fabricante (init/uh.elf y un firmware) solo se encuentran compilando adentro.
rsync -a --exclude .git "$ARBOL/" "$SALIDA/"
APLICADOS=0
if [ "${PARCHES:-1}" = 1 ]; then
  for parche in "$AQUI"/parches/*.patch; do
    [ -f "$parche" ] || continue
    echo "Parche: $(basename "$parche")"
    patch -d "$SALIDA" -p1 --forward --silent < "$parche" || { echo "No se pudo aplicar $(basename "$parche")." >&2; exit 1; }
    APLICADOS=$((APLICADOS + 1))
  done
fi
# La copia va sin la historia de git: el nombre del commit, que el kernel lleva en su versión,
# se le pasa a mano. Con parches, la versión termina en «-oxido» y cuántos lleva, para saber
# desde el equipo qué kernel está corriendo.
LOCALVERSION=
if COMMIT="$(git -C "$ARBOL" rev-parse --short=8 HEAD 2>/dev/null)"; then LOCALVERSION="-g$COMMIT"; fi
[ "$APLICADOS" = 0 ] || LOCALVERSION="$LOCALVERSION-oxido$APLICADOS"
export LOCALVERSION

# La configuración: la del kernel que funciona, y encima (si se pide) lo de oxido.config.
python3 "$RAIZ/scripts/kernel.py" config "$RESPALDO" > "$SALIDA/.config"
if [ "${OXIDO:-0}" = 1 ]; then
  grep -E '^(CONFIG_[A-Za-z0-9_]+=|# CONFIG_[A-Za-z0-9_]+ is not set$)' "$AQUI/oxido.config" >> "$SALIDA/.config"
fi
make -C "$SALIDA" olddefconfig > "$SALIDA/configurar.log" 2>&1 || { cat "$SALIDA/configurar.log" >&2; exit 1; }
# Lo pedido en oxido.config tiene que haber quedado así: el kernel vuelve a encender por su
# cuenta una opción que otra exige, y apaga la que depende de algo que falta.
if [ "${OXIDO:-0}" = 1 ]; then
  grep -E '^(CONFIG_[A-Za-z0-9_]+=|# CONFIG_[A-Za-z0-9_]+ is not set$)' "$AQUI/oxido.config" | while read -r LINEA; do
    case "$LINEA" in
      "# CONFIG_"*" is not set")
        OPCION="${LINEA#\# }"; OPCION="${OPCION% is not set}"
        if grep -q "^$OPCION=" "$SALIDA/.config"; then echo "AVISO: $OPCION no quedó apagada (otra opción la exige)"; fi ;;
      *)
        if ! grep -qxF "$LINEA" "$SALIDA/.config"; then echo "AVISO: no quedó $LINEA (le falta algo de lo que depende)"; fi ;;
    esac
  done
fi

# La copia guarda lo compilado la vez anterior, para no rehacerlo todo. Pero una carpeta que
# con la configuración nueva ya no compila nada puede conservar su built-in.o viejo, y el
# kernel lo enlazaría igual. Se borran todos: rehacerlos es solo volver a juntar.
find "$SALIDA" -name built-in.o -delete

echo "Compilando (el registro queda en $SALIDA/compilar.log)…"
make -C "$SALIDA" -j"$(nproc)" Image > "$SALIDA/compilar.log" 2>&1 || {
  grep -n "Error\|error:" "$SALIDA/compilar.log" | head -20 >&2
  echo "No compiló: ver $SALIDA/compilar.log" >&2; exit 1
}

[ "${OXIDO:-0}" = 1 ] && SUFIJO=-oxido || SUFIJO=
mkdir -p "$RAIZ/dist"
cp "$SALIDA/arch/arm64/boot/Image" "$RAIZ/dist/kernel-sm-t510$SUFIJO.Image"
cd "$RAIZ"
python3 scripts/imagen.py --kernel "dist/kernel-sm-t510$SUFIJO.Image" "$RESPALDO" "dist/boot-sm-t510$SUFIJO.img"
python3 scripts/kernel.py comparar "$RESPALDO" "dist/kernel-sm-t510$SUFIJO.Image"
