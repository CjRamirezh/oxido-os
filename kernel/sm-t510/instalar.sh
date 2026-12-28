#!/usr/bin/env bash
# Pone en la tablet el kernel recién compilado, o devuelve el del respaldo. Trabaja con la
# tablet en su recuperación (TWRP), que no se toca y es el camino de vuelta.
#
#   kernel/sm-t510/instalar.sh estado      qué kernel hay en la partición «boot» (solo lee)
#   kernel/sm-t510/instalar.sh instalar [imagen]
#                                          ESCRIBE la imagen en «boot» (pide confirmación); sin
#                                          nombre, dist/boot-sm-t510.img
#   kernel/sm-t510/instalar.sh restaurar   devuelve respaldo/boot.img
#
# Para llegar a la recuperación: scripts/usb.sh recuperacion, o Encendido + Volumen arriba con
# el cable puesto. Si el kernel nuevo no arranca, se entra con las teclas y se restaura.
# SERIE=… elige el equipo si adb ve varios.
set -euo pipefail
cd "$(dirname "$0")/../.."
ADB=(adb ${SERIE:+-s "$SERIE"})
IMAGEN="${2:-dist/boot-sm-t510.img}"
RESPALDO=respaldo/boot.img
PARTICION=/dev/block/by-name/boot

suma_local() { sha256sum "$1" | cut -d' ' -f1; }
# La partición puede ser más grande que el archivo: se compara solo el tramo que ocupa.
suma_tablet() { "${ADB[@]}" shell -n "head -c $1 $PARTICION | sha256sum" | cut -d' ' -f1; }

comprobar() {
  [ "$("${ADB[@]}" get-state 2>/dev/null)" = recovery ] || {
    echo "La tablet tiene que estar en su recuperación (TWRP): scripts/usb.sh recuperacion" >&2; exit 1
  }
  local dice; dice="$("${ADB[@]}" shell -n getprop ro.product.device | tr -d '\r')"
  [ "$dice" = gta3xlwifi ] || { echo "Esto es para la SM-T510 (gta3xlwifi) y el equipo conectado dice ser: $dice." >&2; exit 1; }
}

cual() {  # qué hay hoy en «boot»: «respaldo», el nombre de una de las imágenes de dist/ u «otro»
  local imagen
  if [ "$(suma_tablet "$(stat -c %s "$RESPALDO")")" = "$(suma_local "$RESPALDO")" ]; then echo respaldo; return; fi
  for imagen in dist/boot-sm-t510*.img; do
    [ -f "$imagen" ] || continue
    if [ "$(suma_tablet "$(stat -c %s "$imagen")")" = "$(suma_local "$imagen")" ]; then echo "$imagen"; return; fi
  done
  echo otro
}

escribir() {  # escribir <archivo local>
  local archivo="$1" tam tam_particion
  tam=$(stat -c %s "$archivo")
  tam_particion="$("${ADB[@]}" shell -n blockdev --getsize64 $PARTICION | tr -d '\r')"
  [ "$tam" -le "$tam_particion" ] || { echo "El archivo ($tam bytes) no cabe en la partición ($tam_particion)." >&2; exit 1; }
  "${ADB[@]}" push "$archivo" /tmp/oxido-boot.tmp >/dev/null
  [ "$("${ADB[@]}" shell -n "sha256sum /tmp/oxido-boot.tmp" | cut -d' ' -f1)" = "$(suma_local "$archivo")" ] \
    || { echo "La copia a la tablet llegó dañada; no se escribió nada." >&2; exit 1; }
  "${ADB[@]}" shell -n "cat /tmp/oxido-boot.tmp > $PARTICION && sync && rm /tmp/oxido-boot.tmp"
  [ "$(suma_tablet "$tam")" = "$(suma_local "$archivo")" ] \
    || { echo "¡La partición no quedó igual al archivo! Ejecuta: kernel/sm-t510/instalar.sh restaurar" >&2; exit 1; }
  echo "Escrito y verificado ($tam bytes)."
}

[ -f "$RESPALDO" ] || { echo "Falta $RESPALDO: sin respaldo no se toca la partición." >&2; exit 1; }
case "${1:-}" in
  estado)
    comprobar
    hay="$(cual)"
    case "$hay" in
      respaldo) echo "En «boot» está el kernel del respaldo." ;;
      otro) echo "En «boot» hay otra cosa (ni el respaldo ni una de las imágenes de dist/)." ;;
      *) echo "En «boot» está un kernel nuevo ($hay)." ;;
    esac
    ;;
  instalar)
    [ -f "$IMAGEN" ] || { echo "Falta $IMAGEN: kernel/sm-t510/compilar.sh" >&2; exit 1; }
    comprobar
    # El respaldo tiene que ser de verdad lo que hay hoy (o ya estar puesto un kernel de estos).
    [ "$(cual)" != otro ] || { echo "Lo que hay en «boot» no coincide con $RESPALDO. Haz un respaldo nuevo antes de seguir." >&2; exit 1; }
    echo "Esto reemplaza el kernel de la tablet. La recuperación (TWRP) no se toca."
    echo "Se deshace con: kernel/sm-t510/instalar.sh restaurar"
    read -r -p "Escribe SI (en mayúsculas) para continuar: " respuesta
    [ "$respuesta" = "SI" ] || { echo "Cancelado."; exit 1; }
    escribir "$IMAGEN"
    echo "Listo. Para arrancar con él: adb reboot"
    ;;
  restaurar)
    comprobar
    read -r -p "Devolver el kernel del respaldo. Escribe SI para continuar: " respuesta
    [ "$respuesta" = "SI" ] || { echo "Cancelado."; exit 1; }
    escribir "$RESPALDO"
    ;;
  *) sed -n 2,13p "$0" | sed 's/^# \{0,1\}//' ;;
esac
