#!/usr/bin/env bash
# Manejar desde el PC un equipo que está corriendo Óxido OS, por su puerto de diagnóstico,
# con adb. El puerto lo abre la persona en el equipo: Ajustes › Conexiones.
#
#   scripts/usb.sh                   las órdenes que entiende el equipo
#   scripts/usb.sh estado            cómo está (pantalla, app, batería, memoria)
#   scripts/usb.sh foto [archivo]    captura de la pantalla (captura.png)
#   scripts/usb.sh registro [n]      lo último que anotó el sistema · kernel [n]: lo del kernel
#   scripts/usb.sh tocar X Y         un toque, en píxeles de la captura (y cualquier otra orden
#                                    del equipo va tal cual: deslizar, texto, abrir, inicio…)
#   scripts/usb.sh traer <archivo del equipo> [destino]
#   scripts/usb.sh llevar <archivo> [destino en el equipo]
#   scripts/usb.sh actualizar [programa]   instala el programa (dist/oxido-directo) como sistema
#                                    del equipo, reinicia y espera a que vuelva
#   scripts/usb.sh recuperacion      reinicia en la recuperación del equipo
#
# Todo tiene también nombre en inglés: status, screenshot, log, tap, pull, push, update,
# recovery… (las órdenes del equipo: scripts/usb.sh help).
# SERIE=… elige el equipo si hay varios (el emulador: SERIE=127.0.0.1:5557).
set -euo pipefail
cd "$(dirname "$0")/.."
ADB=(adb ${SERIE:+-s "$SERIE"})

# Tiene que ser Óxido OS: estas órdenes no son para un Android ni para una recuperación.
comprobar() {
  [ "$("${ADB[@]}" get-state 2>/dev/null)" = device ] || {
    echo "No veo un equipo con Óxido OS por adb. ¿Está abierto el puerto de diagnóstico (Ajustes › Conexiones)?" >&2
    echo "Si adb lo muestra como «unauthorized», falta aceptarlo en la pantalla del equipo." >&2
    exit 1
  }
  [ "$("${ADB[@]}" shell -n getprop ro.product.name 2>/dev/null | tr -d '\r')" = oxido ] || {
    echo "El equipo conectado no es Óxido OS (¿Android o la recuperación?)." >&2; exit 1
  }
}

# Tamaño y suma de un archivo, como las da el equipo con «suma».
suma() { python3 -c 'import sys, zlib; d = open(sys.argv[1], "rb").read(); print("%d %08x" % (len(d), zlib.crc32(d)))' "$1"; }

case "${1:-ayuda}" in
  foto | screenshot | photo)
    comprobar
    DESTINO="${2:-captura.png}"
    "${ADB[@]}" exec-out captura > "$DESTINO.parcial"
    # exec-out no dice si la orden resultó: si no llegó un PNG, lo que llegó es la explicación.
    [ "$(head -c 4 "$DESTINO.parcial" | tail -c 3)" = PNG ] || { cat "$DESTINO.parcial" >&2; echo >&2; rm -f "$DESTINO.parcial"; exit 1; }
    mv "$DESTINO.parcial" "$DESTINO"
    echo "captura guardada en $DESTINO"
    ;;
  traer | pull)
    comprobar
    [ -n "${2:-}" ] || { echo "traer <archivo del equipo> [destino]  ·  pull <file on the device> [destination]" >&2; exit 64; }
    DESTINO="${3:-$(basename "$2")}"
    "${ADB[@]}" exec-out leer "$2" > "$DESTINO.parcial"
    read -r BYTES CRC <<<"$(suma "$DESTINO.parcial")"
    # Lo que dice el equipo de su archivo tiene que calzar con lo que llegó.
    [ "$("${ADB[@]}" shell -n suma "$2" | tr -d '\r')" = "$BYTES bytes · crc32 $CRC" ] || { echo "$2: llegó distinto de como está en el equipo" >&2; rm -f "$DESTINO.parcial"; exit 1; }
    mv "$DESTINO.parcial" "$DESTINO"
    echo "$2 → $DESTINO ($BYTES bytes, verificado)"
    ;;
  llevar | push)
    comprobar
    [ -f "${2:-}" ] || { echo "llevar <archivo> [destino en el equipo]  ·  push <file> [destination on the device]" >&2; exit 64; }
    DESTINO="${3:-Documentos/$(basename "$2")}"
    read -r BYTES CRC <<<"$(suma "$2")"
    RESPUESTA="$("${ADB[@]}" shell -T escribir "$DESTINO" < "$2" | tr -d '\r')"
    [ "$RESPUESTA" = "$DESTINO: $BYTES bytes · crc32 $CRC" ] || { echo "no llegó bien: $RESPUESTA" >&2; exit 1; }
    echo "$2 → $DESTINO ($BYTES bytes, verificado)"
    ;;
  actualizar | update)
    comprobar
    PROGRAMA="${2:-dist/oxido-directo}"
    [ -f "$PROGRAMA" ] || { echo "Falta $PROGRAMA: scripts/directo.sh compilar" >&2; exit 1; }
    read -r BYTES CRC <<<"$(suma "$PROGRAMA")"
    VERSION="Oxido OS · $(git rev-parse --short HEAD 2>/dev/null || echo sin-git)$(git diff --quiet 2>/dev/null || echo +cambios) · $(date +%Y-%m-%d) · $(sha256sum "$PROGRAMA" | cut -c1-16)"
    echo "Enviando $PROGRAMA ($BYTES bytes)…"
    "${ADB[@]}" shell -T actualizar "$BYTES" "$CRC" "$VERSION" < "$PROGRAMA"
    echo "Reiniciando…"
    "${ADB[@]}" reboot
    sleep 8
    # Vuelve a ser visible cuando el sistema nuevo abre el puerto. Si el programa nuevo no
    # arranca tres veces seguidas, el equipo aparece en su recuperación.
    if timeout "${ESPERA:-120}" "${ADB[@]}" wait-for-device; then
      sleep 2
      "${ADB[@]}" shell -n estado
    else
      echo "El equipo no volvió en ${ESPERA:-120} s. Mira su pantalla; si quedó en la recuperación: adb devices" >&2
      exit 1
    fi
    ;;
  recuperacion | recovery)
    comprobar
    "${ADB[@]}" reboot recovery
    ;;
  ayuda | -h | --help)
    sed -n 2,21p "$0"
    echo
    "${ADB[@]}" get-state >/dev/null 2>&1 && "${ADB[@]}" shell -n ayuda || true
    ;;
  help)
    sed -n 2,21p "$0"
    echo
    "${ADB[@]}" get-state >/dev/null 2>&1 && "${ADB[@]}" shell -n help || true
    ;;
  *)
    comprobar
    "${ADB[@]}" shell -n "$@"
    ;;
esac
