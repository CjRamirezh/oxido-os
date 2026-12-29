#!/usr/bin/env bash
# Cambia las imágenes que el cargador muestra al encender (partición «param») por las de
# Óxido OS, o devuelve las del respaldo. Trabaja con la tablet en su recuperación (TWRP).
#
#   kernel/sm-t510/logo.sh estado      qué imágenes hay hoy (solo lee)
#   kernel/sm-t510/logo.sh instalar    ESCRIBE el logo y el aviso de Óxido OS (pide confirmación)
#   kernel/sm-t510/logo.sh restaurar   devuelve los de respaldo/param.img
#
# Es más delicado que cambiar el kernel: esa partición la lee el cargador antes que nada,
# también para la recuperación y el modo descarga. Por eso:
# - Se parte de lo que la partición tiene en ese momento (el cargador guarda ahí datos suyos),
#   no de una copia vieja.
# - Solo se escriben los bloques de las dos imágenes; el resto no se toca.
# - Después se lee la partición entera y se compara con lo que tenía que quedar.
# SERIE=… elige el equipo si adb ve varios.
set -euo pipefail
cd "$(dirname "$0")/../.."
ADB=(adb ${SERIE:+-s "$SERIE"})
PARTICION=/dev/block/by-name/param
RESPALDO=respaldo/param.img
IMAGENES=(logo.jpg svb_orange.jpg)
TRABAJO="$(mktemp -d)"
trap 'rm -rf "$TRABAJO"' EXIT

comprobar() {
  [ "$("${ADB[@]}" get-state 2>/dev/null)" = recovery ] || {
    echo "La tablet tiene que estar en su recuperación (TWRP): scripts/usb.sh recuperacion" >&2; exit 1
  }
  local dice; dice="$("${ADB[@]}" shell -n getprop ro.product.device | tr -d '\r')"
  [ "$dice" = gta3xlwifi ] || { echo "Esto es para la SM-T510 (gta3xlwifi) y el equipo conectado dice ser: $dice." >&2; exit 1; }
  [ -f "$RESPALDO" ] || { echo "Falta $RESPALDO: sin respaldo no se toca la partición." >&2; exit 1; }
}

# Lee la partición entera a un archivo, dos veces, hasta que las dos lecturas coincidan.
leer() {
  "${ADB[@]}" exec-out "cat $PARTICION" > "$1"
  [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$("${ADB[@]}" shell -n "sha256sum $PARTICION" | cut -d' ' -f1)" ] \
    || { echo "La partición llegó distinta de como está en la tablet: no se sigue." >&2; exit 1; }
}

# ¿Las imágenes de la partición leída son las del respaldo?
son_las_del_respaldo() {
  python3 scripts/arranque.py devolver "$1" "$RESPALDO" "$TRABAJO/como-respaldo.img" "${IMAGENES[@]}" >/dev/null
  cmp -s "$1" "$TRABAJO/como-respaldo.img"
}

# escribir <lo que hay> <lo que tiene que quedar>: solo los bloques distintos, y comprueba.
escribir() {
  local hay="$1" queda="$2" tramos primero cuantos
  tramos="$(python3 scripts/arranque.py difiere "$hay" "$queda")"
  [ -n "$tramos" ] || { echo "Ya está así: no hay nada que escribir."; return; }
  "${ADB[@]}" push "$queda" /tmp/oxido-param.tmp >/dev/null
  [ "$("${ADB[@]}" shell -n "sha256sum /tmp/oxido-param.tmp" | cut -d' ' -f1)" = "$(sha256sum "$queda" | cut -d' ' -f1)" ] \
    || { echo "La copia a la tablet llegó dañada; no se escribió nada." >&2; exit 1; }
  while read -r primero cuantos; do
    # (Si un tramo falla se sigue igual: la comprobación de abajo dice cómo quedó.)
    if "${ADB[@]}" shell -n "dd if=/tmp/oxido-param.tmp of=$PARTICION bs=512 skip=$primero seek=$primero count=$cuantos conv=notrunc 2>/dev/null && sync"; then
      echo "  escritos $cuantos bloques desde el $primero"
    else
      echo "  ¡falló la escritura de $cuantos bloques desde el $primero!" >&2
    fi
  done <<<"$tramos"
  "${ADB[@]}" shell -n "sync; rm -f /tmp/oxido-param.tmp" || true
  leer "$TRABAJO/despues.img"
  cmp -s "$TRABAJO/despues.img" "$queda" || {
    echo "¡La partición no quedó como debía! Ejecuta: kernel/sm-t510/logo.sh restaurar" >&2; exit 1
  }
  echo "Escrito y verificado: la partición entera coincide con lo que tenía que quedar."
}

case "${1:-}" in
  estado)
    comprobar; leer "$TRABAJO/hay.img"
    if son_las_del_respaldo "$TRABAJO/hay.img"; then echo "En «param» están las imágenes del respaldo."
    else echo "En «param» hay otras imágenes que las del respaldo (${IMAGENES[*]})."; fi
    cmp -s "$TRABAJO/hay.img" "$RESPALDO" || echo "(Fuera de esas imágenes, el cargador cambió datos suyos desde el respaldo; es lo normal.)"
    ;;
  instalar)
    comprobar; leer "$TRABAJO/hay.img"
    python3 scripts/arranque.py dibujar "$TRABAJO/dibujo" >/dev/null
    python3 scripts/arranque.py armar "$TRABAJO/hay.img" "$TRABAJO/queda.img" \
      logo.jpg="$TRABAJO/dibujo/logo.png" svb_orange.jpg="$TRABAJO/dibujo/aviso.png" | sed '$d'
    echo "Esto cambia el logo y el aviso que el cargador muestra al encender. Lo demás no se toca."
    echo "Se deshace con: kernel/sm-t510/logo.sh restaurar"
    read -r -p "Escribe SI (en mayúsculas) para continuar: " respuesta
    [ "$respuesta" = "SI" ] || { echo "Cancelado."; exit 1; }
    escribir "$TRABAJO/hay.img" "$TRABAJO/queda.img"
    echo "Listo. Se ve al encender: adb reboot"
    ;;
  restaurar)
    comprobar; leer "$TRABAJO/hay.img"
    python3 scripts/arranque.py devolver "$TRABAJO/hay.img" "$RESPALDO" "$TRABAJO/queda.img" "${IMAGENES[@]}" >/dev/null
    escribir "$TRABAJO/hay.img" "$TRABAJO/queda.img"
    ;;
  *)
    sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
    exit 64
    ;;
esac
