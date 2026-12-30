#!/usr/bin/env bash
# Arma de nuevo el video de ejemplo que trae la app Videos (src/video/ejemplo.mp4): doce segundos
# con el engranaje de Óxido OS, la primera canción de ejemplo y, abajo, un punto que llega a su
# marca justo cuando suena un clic (para ver si la imagen y el sonido van juntos en un equipo).
#
# Las imágenes las pinta el propio dibujante de Óxido OS (src/tests_video.rs); comprimirlas es
# trabajo de ffmpeg, que hace falta tener instalado, con libx264. El archivo va en el
# repositorio: esto se corre solo si se quiere cambiar el video.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v ffmpeg >/dev/null || { echo "hace falta ffmpeg" >&2; exit 1; }
OXIDO_SIN_SONIDO=1 OXIDO_VIDEO_DE_EJEMPLO="$PWD/src/video/ejemplo.mp4" \
  cargo test --quiet --lib hacer_el_video_de_ejemplo -- --ignored --nocapture | grep "^video de ejemplo:" || { echo "no se armó el video" >&2; exit 1; }
