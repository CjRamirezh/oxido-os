#!/usr/bin/env bash
# La imagen de arranque de Óxido OS para la partición de recuperación de la SM-T510.
#
#   scripts/imagen.sh construir    compila (optimizado) y arma dist/oxido-recuperacion.img
#   scripts/imagen.sh instalar     ESCRIBE la imagen en la partición de recuperación de la tablet
#                                  (reemplaza TWRP; pide confirmación; verifica antes y después)
#   scripts/imagen.sh restaurar    devuelve la recuperación original desde respaldo/recovery.img
#   scripts/imagen.sh estado       dice qué hay ahora en la partición de recuperación
#
# LineageOS no se toca: vive en la partición de arranque normal. Con Óxido OS instalado,
# «adb reboot recovery» (o Volumen arriba + Encendido al encender) arranca Óxido OS.
set -euo pipefail
cd "$(dirname "$0")/.."
ADB=(adb ${SERIE:+-s "$SERIE"})
IMAGEN=dist/oxido-recuperacion.img
RESPALDO=respaldo/recovery.img
PARTICION=/dev/block/by-name/recovery

suma_local() { sha256sum "$1" | cut -d' ' -f1; }
# La partición es más grande que la imagen: se compara solo el tramo que la imagen ocupa.
suma_tablet() { "${ADB[@]}" shell -n "head -c $1 $PARTICION | sha256sum" | cut -d' ' -f1; }

comprobar_tablet() {
  "${ADB[@]}" get-state >/dev/null 2>&1 || { echo "No veo la tablet por adb." >&2; exit 1; }
  [ "$("${ADB[@]}" shell -n id -u | tr -d '\r')" = 0 ] || { echo "Hace falta root: adb root" >&2; exit 1; }
  # Sirve desde Android (con root) y desde TWRP, que la llama por su nombre de fábrica.
  local modelo equipo
  modelo="$("${ADB[@]}" shell -n getprop ro.product.vendor.model | tr -d '\r')"
  equipo="$("${ADB[@]}" shell -n getprop ro.product.device | tr -d '\r')"
  [ "$modelo" = "SM-T510" ] || [ "$equipo" = "gta3xlwifi" ] || { echo "Esto es solo para la SM-T510 (conectada: $modelo $equipo)." >&2; exit 1; }
}

escribir() {  # escribir <archivo local>
  local archivo="$1" tam; tam=$(stat -c %s "$archivo")
  local tam_particion; tam_particion="$("${ADB[@]}" shell -n blockdev --getsize64 $PARTICION | tr -d '\r')"
  [ "$tam" -le "$tam_particion" ] || { echo "El archivo ($tam bytes) no cabe en la partición ($tam_particion)." >&2; exit 1; }
  "${ADB[@]}" push "$archivo" /data/local/tmp/oxido-imagen.tmp >/dev/null
  [ "$("${ADB[@]}" shell -n "sha256sum /data/local/tmp/oxido-imagen.tmp" | cut -d' ' -f1)" = "$(suma_local "$archivo")" ] \
    || { echo "La copia a la tablet llegó dañada; no se escribió nada." >&2; exit 1; }
  "${ADB[@]}" shell -n "dd if=/data/local/tmp/oxido-imagen.tmp of=$PARTICION bs=1M && sync && rm /data/local/tmp/oxido-imagen.tmp"
  [ "$(suma_tablet "$tam")" = "$(suma_local "$archivo")" ] || { echo "¡La partición no quedó igual al archivo! Ejecuta: scripts/imagen.sh restaurar" >&2; exit 1; }
  echo "Escrito y verificado ($tam bytes)."
}

case "${1:-}" in
  construir)
    [ -f "$RESPALDO" ] || { echo "Falta $RESPALDO (el respaldo de la recuperación; de ahí sale el kernel)." >&2; exit 1; }
    scripts/directo.sh compilar
    python3 scripts/imagen.py "$RESPALDO" dist/oxido-directo "$IMAGEN"
    ;;
  instalar)
    [ -f "$IMAGEN" ] || { echo "Falta $IMAGEN: scripts/imagen.sh construir" >&2; exit 1; }
    [ -f "$RESPALDO" ] || { echo "Falta $RESPALDO: sin respaldo no se instala." >&2; exit 1; }
    comprobar_tablet
    # El respaldo debe ser de verdad lo que hay hoy en la tablet (o ya estar Óxido OS instalado).
    ahora="$(suma_tablet "$(stat -c %s "$RESPALDO")")"
    if [ "$ahora" != "$(suma_local "$RESPALDO")" ] && [ "$(suma_tablet "$(stat -c %s "$IMAGEN")")" != "$(suma_local "$IMAGEN")" ]; then
      echo "La recuperación de la tablet no coincide con $RESPALDO. Haz un respaldo nuevo antes de seguir." >&2; exit 1
    fi
    echo "Esto reemplaza la recuperación (TWRP) de la tablet por Óxido OS."
    echo "LineageOS no se toca. Se deshace con: scripts/imagen.sh restaurar"
    read -r -p "Escribe SI (en mayúsculas) para continuar: " respuesta
    [ "$respuesta" = "SI" ] || { echo "Cancelado."; exit 1; }
    escribir "$IMAGEN"
    echo "Listo. Para arrancar Óxido OS: adb reboot recovery"
    ;;
  restaurar)
    [ -f "$RESPALDO" ] || { echo "Falta $RESPALDO." >&2; exit 1; }
    comprobar_tablet
    read -r -p "Devolver la recuperación original (TWRP). Escribe SI para continuar: " respuesta
    [ "$respuesta" = "SI" ] || { echo "Cancelado."; exit 1; }
    escribir "$RESPALDO"
    ;;
  estado)
    comprobar_tablet
    if [ -f "$RESPALDO" ] && [ "$(suma_tablet "$(stat -c %s "$RESPALDO")")" = "$(suma_local "$RESPALDO")" ]; then
      echo "En la partición de recuperación está la original (TWRP), igual al respaldo."
    elif [ -f "$IMAGEN" ] && [ "$(suma_tablet "$(stat -c %s "$IMAGEN")")" = "$(suma_local "$IMAGEN")" ]; then
      echo "En la partición de recuperación está Óxido OS ($IMAGEN)."
    else
      echo "En la partición de recuperación hay otra cosa (ni el respaldo ni la imagen actual)."
    fi
    ;;
  *) sed -n 2,11p "$0" ;;
esac
