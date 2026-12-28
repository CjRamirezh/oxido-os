#!/usr/bin/env bash
# Compila el kernel de la SM-T510 con la configuración del que ya funciona en la tablet y arma
# la imagen para su partición «boot». No escribe nada en la tablet.
#
#   kernel/sm-t510/compilar.sh <árbol del kernel> <carpeta del compilador> [carpeta de trabajo]
#
#   árbol        el código (ver README.md, «La receta»); no se modifica: todo sale en la carpeta
#                de trabajo (por defecto, «salida-oxido» al lado del árbol)
#   compilador   la carpeta con aarch64-linux-android-gcc y compañía (GCC 4.9 de Android)
#
# OXIDO=1 suma los cambios de oxido.config; sin eso, la configuración queda igual a la del
# kernel del respaldo, que es lo que conviene probar primero.
#
# Deja dist/kernel-sm-t510.Image y dist/boot-sm-t510.img (con OXIDO=1: …-oxido.Image y
# …-oxido.img, para no pisar los otros).
set -euo pipefail
[ $# -ge 2 ] || { sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 1; }
AQUI="$(cd "$(dirname "$0")" && pwd)"
RAIZ="$(cd "$AQUI/../.." && pwd)"
ARBOL="$(cd "$1" && pwd)"
COMPILADOR="$(cd "$2" && pwd)"
SALIDA="${3:-$ARBOL/../salida-oxido}"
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

# Dos archivos del fabricante que el árbol busca con la ruta relativa a la carpeta de trabajo.
for archivo in init/uh.elf firmware/exynos7885_acpm_fvp.fw; do
  mkdir -p "$SALIDA/$(dirname "$archivo")"
  ln -sf "$ARBOL/$archivo" "$SALIDA/$archivo"
done

# La configuración: la del kernel que funciona, y encima (si se pide) lo de oxido.config.
python3 "$RAIZ/scripts/kernel.py" config "$RESPALDO" > "$SALIDA/.config"
if [ "${OXIDO:-0}" = 1 ]; then
  grep -E '^(CONFIG_|# CONFIG_)' "$AQUI/oxido.config" >> "$SALIDA/.config"
fi
make -C "$ARBOL" O="$SALIDA" olddefconfig > "$SALIDA/configurar.log" 2>&1 || { cat "$SALIDA/configurar.log" >&2; exit 1; }

echo "Compilando (el registro queda en $SALIDA/compilar.log)…"
make -C "$ARBOL" O="$SALIDA" -j"$(nproc)" Image > "$SALIDA/compilar.log" 2>&1 || {
  grep -n "Error\|error:" "$SALIDA/compilar.log" | head -20 >&2
  echo "No compiló: ver $SALIDA/compilar.log" >&2; exit 1
}

[ "${OXIDO:-0}" = 1 ] && SUFIJO=-oxido || SUFIJO=
mkdir -p "$RAIZ/dist"
cp "$SALIDA/arch/arm64/boot/Image" "$RAIZ/dist/kernel-sm-t510$SUFIJO.Image"
cd "$RAIZ"
python3 scripts/imagen.py --kernel "dist/kernel-sm-t510$SUFIJO.Image" "$RESPALDO" "dist/boot-sm-t510$SUFIJO.img"
python3 scripts/kernel.py comparar "$RESPALDO" "dist/kernel-sm-t510$SUFIJO.Image"
