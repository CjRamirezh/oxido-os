#!/usr/bin/env bash
# Deja en externos/tipografias las tipografías de oficina que Óxido OS incrusta en el programa
# cuando trae WordCraft y DeckCraft: Carlito (de las medidas de Calibri), Liberation Sans, Serif
# y Mono (de las de Arial, Times New Roman y Courier New) y Caladea (de las de Cambria).
#
# La tablet no tiene tipografías instaladas. Sin estas, los documentos se ven con las que traen
# los motores, que tienen otras medidas: los renglones y las páginas cortan en otro lugar que en
# el programa donde se escribió el documento.
#
#   scripts/tipografias.sh            las copia desde las del sistema de este computador
#   scripts/tipografias.sh /carpeta   las copia desde esa carpeta
#
# En Debian y Ubuntu vienen en los paquetes fonts-crosextra-carlito, fonts-crosextra-caladea y
# fonts-liberation. Son libres (licencia SIL OFL 1.1; Caladea, Apache 2.0): se pueden
# distribuir dentro del programa conservando su aviso de licencia. No van en este repositorio.
set -euo pipefail
cd "$(dirname "$0")/.."

NOMBRES=(
  Carlito-Regular Carlito-Bold Carlito-Italic Carlito-BoldItalic
  LiberationSans-Regular LiberationSans-Bold LiberationSans-Italic LiberationSans-BoldItalic
  LiberationSerif-Regular LiberationSerif-Bold LiberationSerif-Italic LiberationSerif-BoldItalic
  LiberationMono-Regular LiberationMono-Bold
  Caladea-Regular Caladea-Bold
)
DONDE=("$@")
[ ${#DONDE[@]} -gt 0 ] || DONDE=(/usr/share/fonts /usr/local/share/fonts "$HOME/.local/share/fonts" "$HOME/.fonts")

mkdir -p externos/tipografias
faltan=0
for n in "${NOMBRES[@]}"; do
  hallada="$(find "${DONDE[@]}" -name "$n.ttf" -print -quit 2>/dev/null || true)"
  if [ -n "$hallada" ]; then
    cp "$hallada" "externos/tipografias/$n.ttf"
  else
    echo "falta $n.ttf" >&2
    faltan=$((faltan + 1))
  fi
done
if [ "$faltan" -gt 0 ]; then
  echo "Faltan $faltan tipografías: no se incrustará ninguna (se compila sin el rasgo «tipografias»)." >&2
  echo "En Debian o Ubuntu: sudo apt install fonts-crosextra-carlito fonts-crosextra-caladea fonts-liberation" >&2
  # Con la lista incompleta el programa no compilaría con el rasgo: se retira la que lo activa.
  rm -f externos/tipografias/Carlito-Regular.ttf
  exit 1
fi
du -ch externos/tipografias/*.ttf | tail -1
echo "Listas en externos/tipografias: los scripts de compilación las incrustan desde ahora."
