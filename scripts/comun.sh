# Lo que comparten los scripts de compilación. Se carga con «. scripts/comun.sh» desde la raíz.
#
# Con PDFCraft o sin él. PDFCraft es un proyecto aparte: si su código está en externos/pdfcraft
# (carpeta o enlace), se compila el sistema completo con el manifiesto con-pdfcraft/Cargo.toml;
# si no, el sistema base con el de la raíz. Para forzar: PDFCRAFT=0 (sin) o PDFCRAFT=1 (con).
if [ "${PDFCRAFT:-}" != 0 ] && [ -f externos/pdfcraft/Cargo.toml ]; then
  MANIFIESTO=con-pdfcraft/Cargo.toml
  SALIDA_CARGO=con-pdfcraft/target
  RASGO_PDFCRAFT=pdfcraft
else
  if [ "${PDFCRAFT:-}" = 1 ]; then
    echo "Se pidió PDFCraft pero su código no está en externos/pdfcraft (ver README)." >&2
    exit 1
  fi
  MANIFIESTO=Cargo.toml
  SALIDA_CARGO=target
  RASGO_PDFCRAFT=
fi

# Para qué equipo. Lo propio de cada equipo (arquitectura, particiones, panel) está en su perfil,
# equipos/<id>.json; los scripts lo consultan con «perfil <dato>». Por defecto, la tablet de
# referencia; otro equipo: EQUIPO=mi-equipo adelante de cualquier script.
EQUIPO="${EQUIPO:-sm-t510}"
perfil() { python3 scripts/perfil.py "$EQUIPO" "$@"; }
perfil id >/dev/null || exit 1
