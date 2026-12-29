#!/usr/bin/env bash
# Repite, por el puerto de diagnóstico, la tabla de comprobaciones de un kernel de la SM-T510:
# arranque, pantalla, sensor de movimiento, sonido, documentos por USB (con copias canceladas),
# video y el registro del kernel. No necesita a nadie mirando; lo que pide ojos, manos u oídos
# (cómo se ve el panel, el táctil con el dedo, los audífonos) queda fuera.
#
#   kernel/sm-t510/comprobar.sh                 comprueba el kernel que está corriendo
#   kernel/sm-t510/comprobar.sh <boot.img>      instala esa imagen desde la recuperación (ESCRIBE
#                                               en «boot», sin preguntar), la arranca 5 minutos
#                                               con el seguro de scripts/sistema.sh probar,
#                                               comprueba, y deja la tablet en la recuperación
#
#   WIFI=1          además enciende el Wi-Fi unos segundos, espera que se una a la red guardada
#                   con su cortafuegos, y lo apaga
#   VIDEO=archivo   además decodifica ese H.264 crudo con el chip de video
#   SIN_SONIDO=1    no toca el tono de prueba
#
# Hace falta en el PC: adb, gio (para ver la tablet como la ve un administrador de archivos) y
# python3 con numpy y Pillow. Los registros quedan en la carpeta que diga REGISTROS (si no, en
# una temporal que se borra). SERIE elige el equipo si adb ve varios (por defecto oxido-sm-t510).
set -uo pipefail
cd "$(dirname "$0")/../.."
SERIE="${SERIE:-oxido-sm-t510}"
# Una orden por el puerto. Si el puerto se pierde un momento (pasa al soltar la tablet en el
# PC, y se vio una vez sin causa conocida), se espera a que vuelva y se repite la orden.
orden() {
  local salida
  if salida="$(adb -s "$SERIE" shell -n "$@" 2>&1)" && ! grep -qE "^(adb: |error: )" <<<"$salida"; then
    printf '%s\n' "$salida"; return 0
  fi
  if grep -qE "not found|offline|closed|no devices" <<<"$salida"; then
    echo "(el puerto se perdió un momento; se espera y se repite: $*)" >&2
    timeout 40 adb -s "$SERIE" wait-for-device; sleep 2
    adb -s "$SERIE" shell -n "$@"
  else
    printf '%s\n' "$salida"; return 1
  fi
}
A=(orden)
MTP="mtp://Samsung_Oxido_OS_%C2%B7_SM-T510_$SERIE"
IMAGEN="${1:-}"
if [ -n "${REGISTROS:-}" ]; then T="$REGISTROS"; mkdir -p "$T"; else T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT; fi

desmontar() {
  # Soltar la tablet en el PC hace desaparecer el puerto unos segundos: se espera a que vuelva.
  if gio mount -l 2>/dev/null | grep -q "SM-T510"; then
    gio mount -u "$MTP/" 2>/dev/null; sleep 3; timeout 30 adb -s "$SERIE" wait-for-device
  fi
}

if [ -n "$IMAGEN" ]; then
  [ -f "$IMAGEN" ] || { echo "No existe $IMAGEN" >&2; exit 1; }
  if [ "$(adb -s "$SERIE" get-state 2>/dev/null)" = device ]; then
    desmontar
    SERIE="$SERIE" scripts/usb.sh recuperacion
  fi
  timeout 150 adb wait-for-recovery || { echo "NO LLEGÓ A LA RECUPERACIÓN"; exit 1; }
  sleep 6
  echo SI | kernel/sm-t510/instalar.sh instalar "$IMAGEN" | tail -2 || exit 1
  (scripts/sistema.sh probar 300 > "$T/probar.log" 2>&1 &)
  sleep 15
  for _ in $(seq 1 40); do sleep 3; [ "$(adb -s "$SERIE" get-state 2>/dev/null)" = device ] && break; done
  sleep 3
fi
if [ "$(adb -s "$SERIE" get-state 2>/dev/null)" != device ]; then
  echo "NO ARRANCÓ, o no abrió el puerto: $(adb devices | awk 'NR>1 && NF{print $2}')"; exit 2
fi

echo "== versión: $("${A[@]}" ver /proc/version | sed 's/(.*@.*) //')"
"${A[@]}" estado | grep -E "memoria"
"${A[@]}" ver /proc/meminfo | grep -E "MemTotal|MemAvailable"
"${A[@]}" registro 400 | grep -E "primer fotograma|pantalla: usando|bluetooth: listo|firmware: «|sensor de movimiento|FALLO|no se pudo"

echo "== pantalla y sensor de movimiento"
"${A[@]}" despertar >/dev/null
# (Con pocas repeticiones: pasado el primer minuto la tablet corre a la mitad, y la medida
# larga se demora más de lo que el puerto espera una respuesta.)
echo "copia a pantalla, a los $("${A[@]}" estado | grep encendido | sed 's/encendido: //') de encendida:"
"${A[@]}" medir copia 5 | tail -4
"${A[@]}" movimiento | sed -n 4p

if [ -z "${SIN_SONIDO:-}" ]; then
  echo "== sonido (un tono por los parlantes, oído por el micrófono)"
  ("${A[@]}" sonido tono 3 >/dev/null 2>&1 &); sleep 0.4; "${A[@]}" sonido oir 1 >/dev/null; sleep 3
  adb -s "$SERIE" exec-out leer oido.wav > "$T/oido.wav"
  python3 - "$T/oido.wav" <<'PY'
import sys, wave
import numpy as np
try:
    w = wave.open(sys.argv[1]); n, r, c = w.getnframes(), w.getframerate(), w.getnchannels()
    d = np.frombuffer(w.readframes(n), dtype=np.int16).reshape(-1, c)[:, 0].astype(float)
    f = np.abs(np.fft.rfft(d * np.hanning(len(d)))); fr = np.fft.rfftfreq(len(d), 1 / r)
    k = fr > 100; m = np.flatnonzero(k)[f[k].argmax()]
    print(f"micrófono: la nota más fuerte está en {fr[m]:.0f} Hz (el tono es de 880), {f[m] / np.median(f[k]):.0f} veces sobre el fondo")
except Exception as e:
    print("micrófono: NO SE PUDO LEER LA GRABACIÓN:", e)
PY
  "${A[@]}" borrar oido.wav >/dev/null
fi

if [ -n "${WIFI:-}" ]; then
  echo "== wifi"
  "${A[@]}" wifi encender >/dev/null; sleep 12
  # (Sin el nombre de la red ni las direcciones: esto se copia a documentos.)
  "${A[@]}" wifi | sed -n 2p | sed -E 's/([0-9]{1,3}\.){3}[0-9]{1,3}/<ip>/g; s/«[^»]*»/«…»/g'
  "${A[@]}" registro 60 | grep -i "cortafuegos" | tail -1
  "${A[@]}" wifi apagar >/dev/null; sleep 3
  echo "wifi al terminar: $("${A[@]}" wifi | head -1)"
fi

echo "== documentos por USB"
"${A[@]}" desbloquear >/dev/null; sleep 1
(gio mount "$MTP/" 2>&1 | grep -v "already mounted" | head -2) &
sleep 4
# Si el permiso es «preguntar», a esta altura hay una pregunta en pantalla: se contesta
# «Permitir» tocando su botón, que se reconoce por su color.
adb -s "$SERIE" exec-out captura > "$T/pregunta.png"
if python3 -c "
import sys
from PIL import Image
sys.exit(0 if Image.open('$T/pregunta.png').convert('RGB').getpixel((1146, 717)) == (255, 122, 69) else 1)" 2>/dev/null; then
  "${A[@]}" tocar 1146 717 >/dev/null
fi
wait; sleep 2
echo "lo que ve el PC: $(gio list "$MTP/" 2>&1 | tr '\n' ' ')"
head -c 300000000 /dev/urandom > "$T/grande.bin"
for _ in 1 2; do timeout -s INT 2 gio copy "$T/grande.bin" "$MTP/Documentos/prueba-cancelar.bin" 2>&1; done
echo "dos copias de 300 MB cortadas a los 2 s"
echo hola > "$T/chico.txt"
gio copy "$T/chico.txt" "$MTP/Documentos/prueba-chico.txt" && echo "copia chica, leída de vuelta: $(gio cat "$MTP/Documentos/prueba-chico.txt")"
gio remove "$MTP/Documentos/prueba-chico.txt"
rm -f "$T/grande.bin"
desmontar
echo "sigue en pie: $(adb -s "$SERIE" get-state 2>&1) · $("${A[@]}" estado | grep encendido)"

if [ -n "${VIDEO:-}" ]; then
  echo "== video"
  SERIE="$SERIE" scripts/usb.sh llevar "$VIDEO" Documentos/prueba.h264 >/dev/null
  "${A[@]}" video Documentos/prueba.h264 >/dev/null; sleep 3
  "${A[@]}" registro 30 | grep "video:.*imágenes en" | tail -1
  "${A[@]}" borrar Documentos/prueba.h264 >/dev/null
fi

echo "== registro del kernel"
"${A[@]}" kernel 8000 > "$T/kernel.log"
echo "$(wc -l < "$T/kernel.log") líneas; avisos y fallos:"
grep -E "WARNING: |Oops|BUG: |Unable to handle|lockup detected|Internal error" "$T/kernel.log" | cut -c1-150
echo "restos de la prueba en la tablet (no debería haber):"
"${A[@]}" archivos | grep -E "leer-cancelar|depurar|archivos-usb|prueba|oido"
"${A[@]}" archivos Documentos | grep prueba
"${A[@]}" dormir >/dev/null

if [ -n "$IMAGEN" ]; then
  echo "== esperando la vuelta a la recuperación"
  if timeout 330 adb wait-for-recovery; then echo "de vuelta en la recuperación"; else echo "NO VOLVIÓ A LA RECUPERACIÓN"; fi
fi
