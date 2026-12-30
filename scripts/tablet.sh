#!/usr/bin/env bash
# Ayudas para probar en la tablet conectada por adb.
#   scripts/tablet.sh foto <archivo.png>   captura la pantalla (y una copia a mitad de tamaño)
#   scripts/tablet.sh tocar X Y            un toque en píxeles de pantalla
#   scripts/tablet.sh deslizar X1 Y1 X2 Y2 [ms]
#   scripts/tablet.sh abrir                abre Óxido OS
#   scripts/tablet.sh registro             lo que Óxido OS escribió en logcat
set -euo pipefail
# El nombre del paquete se escribe en un solo lugar: el manifiesto.
PAQUETE="$(sed -n 's/.*package="\([^"]*\)".*/\1/p' "$(dirname "$0")/../android/AndroidManifest.xml")"
ADB=(adb ${SERIE:+-s "$SERIE"})
case "${1:-}" in
  foto)
    "${ADB[@]}" exec-out screencap -p > "$2"
    python3 -c "
from PIL import Image; import sys
im=Image.open(sys.argv[1]); im.resize((im.width//2, im.height//2)).save(sys.argv[1].replace('.png','-m.png'))" "$2" ;;
  tocar) "${ADB[@]}" shell input tap "$2" "$3" ;;
  deslizar) "${ADB[@]}" shell input swipe "$2" "$3" "$4" "$5" "${6:-300}" ;;
  abrir) "${ADB[@]}" shell am start -n "$PAQUETE/.OxidoActivity" ;;
  registro) "${ADB[@]}" logcat -d -s OxidoOS:V OxidoOS-lib:V AndroidRuntime:E DEBUG:F ;;
  *) sed -n 2,8p "$0" ;;
esac
