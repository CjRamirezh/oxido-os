#!/usr/bin/env bash
# Corre todas las pruebas: las del sistema base y, si el código de PDFCraft está en
# externos/pdfcraft, también las del sistema con PDFCraft. Sin sonido, para no molestar.
set -euo pipefail
cd "$(dirname "$0")/.."
echo "== El revisor de kernels"
python3 scripts/kernel.py autoprueba
echo "== Las imágenes del cargador"
if python3 -c "import PIL" 2>/dev/null; then
  python3 scripts/arranque.py autoprueba
else
  echo "(sin Pillow, python3-pil: su prueba no se corre)"
fi
echo "== Sistema base (sin PDFCraft)"
OXIDO_SIN_SONIDO=1 cargo test "$@"
if [ -f externos/pdfcraft/Cargo.toml ]; then
  echo "== Con PDFCraft"
  OXIDO_SIN_SONIDO=1 cargo test --manifest-path con-pdfcraft/Cargo.toml "$@"
else
  echo "== (sin el código de PDFCraft en externos/pdfcraft: sus pruebas no se corren)"
fi
