#!/usr/bin/env bash
# Deja en externos/epaint la biblioteca epaint (la parte de egui que dibuja las letras) con un
# arreglo que hace falta solo cuando Óxido OS se compila con WordCraft y DeckCraft.
#
# Esas dos apps encienden el uso de hilos en el dibujante vectorial que comparten con epaint
# (vello_cpu, rasgo «multithreading»). Con él encendido, epaint 0.37.0 arma un grupo de hilos por
# cada letra que dibuja y falla al primer texto. El arreglo (parches/epaint-0.37.0-un-hilo.patch)
# le hace pedir un solo hilo, como venía haciendo. El manifiesto con-artcraft/Cargo.toml usa esta
# copia; los otros dos usan la biblioteca tal como se publica, que sin esas apps no tiene el problema.
#
#   scripts/parches.sh     arma externos/epaint (lo hacen solos los scripts de compilación)
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=0.37.0
PARCHE="parches/epaint-$VERSION-un-hilo.patch"
SELLO="externos/epaint/.parchado"

# Ya está, y con este mismo parche: nada que hacer.
if [ -f "$SELLO" ] && cmp -s "$SELLO" "$PARCHE"; then
  exit 0
fi

# La biblioteca original, de donde Cargo guarda lo que baja.
buscar() { ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/epaint-$VERSION 2>/dev/null | head -1; }
ORIGEN="$(buscar)"
if [ -z "$ORIGEN" ]; then
  cargo fetch --manifest-path Cargo.toml >/dev/null
  ORIGEN="$(buscar)"
fi
[ -n "$ORIGEN" ] || { echo "No encuentro epaint $VERSION entre las bibliotecas que bajó Cargo." >&2; exit 1; }

rm -rf externos/epaint
mkdir -p externos
cp -r "$ORIGEN" externos/epaint
patch -s -p1 -d externos/epaint < "$PARCHE"
cp "$PARCHE" "$SELLO"
echo "externos/epaint: epaint $VERSION con el arreglo de un hilo por letra"
