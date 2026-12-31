#!/usr/bin/env bash
# Corre todas las pruebas: las del sistema base y, si su código está en externos/, también las
# del sistema con PDFCraft y las del sistema con todas las apps de ArtCraft. Sin sonido, para
# no molestar.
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
echo "== El revisor de datos personales"
python3 scripts/privacidad.py autoprueba
echo "== La segunda pantalla, del lado del computador"
python3 scripts/segunda_pantalla.py autoprueba
echo "== Sistema base (sin las apps de ArtCraft)"
OXIDO_SIN_SONIDO=1 cargo test "$@"
esta() { [ -f "externos/$1/Cargo.toml" ]; }
if esta pdfcraft && esta gridcraft && esta wordcraft && esta deckcraft; then
  # Este manifiesto trae también PDFCraft: sus pruebas corren aquí y no hace falta repetirlas.
  echo "== Con las apps de ArtCraft (PDFCraft, GridCraft, WordCraft y DeckCraft)"
  scripts/parches.sh
  OXIDO_SIN_SONIDO=1 cargo test --manifest-path con-artcraft/Cargo.toml "$@"
elif esta pdfcraft; then
  echo "== Con PDFCraft"
  OXIDO_SIN_SONIDO=1 cargo test --manifest-path con-pdfcraft/Cargo.toml "$@"
  echo "== (falta el código de GridCraft, WordCraft o DeckCraft en externos/: sus pruebas no se corren)"
else
  echo "== (sin el código de las apps de ArtCraft en externos/: sus pruebas no se corren)"
fi
