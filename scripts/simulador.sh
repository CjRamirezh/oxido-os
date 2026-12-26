#!/usr/bin/env bash
# El simulador de Óxido OS en el PC. Con el código de PDFCraft en externos/pdfcraft lo incluye;
# sin él, es lo mismo que «cargo run» (ver scripts/comun.sh). Los argumentos pasan al programa:
#
#   scripts/simulador.sh
#   scripts/simulador.sh --abrir monitor
#   scripts/simulador.sh --screenshot captura.png
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/comun.sh
exec cargo run --manifest-path "$MANIFIESTO" -- "$@"
