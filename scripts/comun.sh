# Lo que comparten los scripts de compilación. Se carga con «. scripts/comun.sh» desde la raíz.
#
# Con las apps de ArtCraft o sin ellas. Son proyectos aparte: su código va (carpeta o enlace) en
# externos/. Según lo que haya, se compila con uno de tres manifiestos sobre las mismas fuentes:
#   - están PDFCraft, GridCraft, WordCraft y DeckCraft: con-artcraft/Cargo.toml (el sistema completo);
#   - está solo PDFCraft: con-pdfcraft/Cargo.toml;
#   - no hay ninguno: el de la raíz (el sistema base).
# Para forzar: ARTCRAFT=0 deja fuera las tres apps nuevas; PDFCRAFT=0, todas; con =1 se exige.
esta() { [ -f "externos/$1/Cargo.toml" ]; }
RASGOS_APPS=
if [ "${PDFCRAFT:-}" != 0 ] && [ "${ARTCRAFT:-}" != 0 ] && esta pdfcraft && esta gridcraft && esta wordcraft && esta deckcraft; then
  MANIFIESTO=con-artcraft/Cargo.toml
  SALIDA_CARGO=con-artcraft/target
  RASGOS_APPS=pdfcraft,gridcraft,wordcraft,deckcraft
  # La copia de epaint con su arreglo (ver scripts/parches.sh).
  scripts/parches.sh
  # Las tipografías de oficina se incrustan si scripts/tipografias.sh ya las dejó en externos/.
  if [ "${TIPOGRAFIAS:-}" != 0 ] && [ -f externos/tipografias/Carlito-Regular.ttf ]; then
    RASGOS_APPS="$RASGOS_APPS,tipografias"
  fi
elif [ "${ARTCRAFT:-}" = 1 ]; then
  echo "Se pidieron las apps de ArtCraft pero falta el código de alguna en externos/ (ver README)." >&2
  exit 1
elif [ "${PDFCRAFT:-}" != 0 ] && esta pdfcraft; then
  MANIFIESTO=con-pdfcraft/Cargo.toml
  SALIDA_CARGO=con-pdfcraft/target
  RASGOS_APPS=pdfcraft
else
  if [ "${PDFCRAFT:-}" = 1 ]; then
    echo "Se pidió PDFCraft pero su código no está en externos/pdfcraft (ver README)." >&2
    exit 1
  fi
  MANIFIESTO=Cargo.toml
  SALIDA_CARGO=target
fi

# Para qué equipo. Lo propio de cada equipo (arquitectura, particiones, panel) está en su perfil,
# equipos/<id>.json; los scripts lo consultan con «perfil <dato>». Por defecto, la tablet de
# referencia; otro equipo: EQUIPO=mi-equipo adelante de cualquier script.
EQUIPO="${EQUIPO:-sm-t510}"
perfil() { python3 scripts/perfil.py "$EQUIPO" "$@"; }
perfil id >/dev/null || exit 1
