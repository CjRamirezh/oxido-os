#!/usr/bin/env bash
# Rehace las capturas de shots/: cada pantalla del sistema base recién instalado, pintada por
# el propio sistema con su dibujante por software (el que pone los píxeles en la tablet sin
# Android) y con el perfil del equipo de referencia. No hace falta la tablet ni una ventana.
#
#   scripts/capturas.sh              rehace shots/
#   scripts/capturas.sh <carpeta>    las deja en otra carpeta (para comparar antes de reemplazar)
#
# El reloj queda fijo (HORA=2026-12-25T10:30 por defecto): si la interfaz no cambió, las
# imágenes salen idénticas y git no ve diferencias. Qué se captura está en src/tests_capturas.rs.
set -euo pipefail
cd "$(dirname "$0")/.."
DESTINO="${1:-shots}"
mkdir -p "$DESTINO"
OXIDO_SIN_SONIDO=1 OXIDO_HORA_FIJA="${HORA:-2026-12-25T10:30}" OXIDO_CAPTURAS="$(cd "$DESTINO" && pwd)" \
  cargo test --quiet genera_las_capturas -- --ignored --nocapture | grep "^captura:" || { echo "no se generó ninguna captura" >&2; exit 1; }
