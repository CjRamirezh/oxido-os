#!/system/bin/sh
# Corre en la tablet (como root): detiene Android, deja a Óxido OS dueño de la pantalla
# durante $1 segundos y vuelve a encender Android pase lo que pase.
SEG=${1:-60}; shift
D=/data/local/tmp/oxido
. $D/detener-android.sh
echo "$(date) deteniendo Android" > $D/registro.txt
if ! detener_android >> $D/registro.txt 2>&1; then
  start
  exit 1
fi
# «timeout» es la segunda red de seguridad: si el programa se cuelga, lo mata.
timeout -s KILL $((SEG + 20)) $D/oxido-directo --datos $D/datos --control $D/control --segundos $SEG "$@" >> $D/registro.txt 2>&1
echo "$(date) programa terminó con código $?; encendiendo Android" >> $D/registro.txt
# Para revisar después: lo último que anotó el controlador de pantalla.
tail -40 /sys/kernel/debug/decon/event0 > $D/decon-eventos.txt 2>/dev/null
dmesg | grep -iE "decon|dpp|sysmmu|ion" | tail -40 > $D/decon-kernel.txt 2>/dev/null
start
