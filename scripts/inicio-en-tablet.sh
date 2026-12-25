#!/system/bin/sh
# Corre en la tablet (como root): ensaya Óxido OS «como init» sin tocar el arranque.
# El programa queda encerrado en una carpeta vacía (chroot) con su propia vista de los
# montajes, igual que cuando el kernel lo arranca como primer programa: tiene que montar
# /dev, /proc, /sys y su disco de datos él solo. Android se detiene y vuelve al terminar.
SEG=${1:-40}; shift
D=/data/local/tmp/oxido
R=$D/raiz
# Nunca borrar si quedó algo montado dentro (sería borrar lo montado, no la carpeta).
if grep -q " $R" /proc/mounts; then
  echo "hay montajes bajo $R: no se toca nada" > $D/registro.txt
  exit 1
fi
rm -rf $R; mkdir -p $R/control
echo "$(date) ensayo como init: deteniendo Android" > $D/registro.txt
dmesg -c > /dev/null 2>&1
. $D/detener-android.sh
if ! detener_android >> $D/registro.txt 2>&1; then
  start
  exit 1
fi
timeout -s KILL $((SEG + 20)) $D/oxido-directo --ensayo-inicio $R --control /control --segundos $SEG "$@" >> $D/registro.txt 2>&1
echo "$(date) programa terminó con código $?; encendiendo Android" >> $D/registro.txt
dmesg | grep -E "oxido:|decon_blank|decon.*enabled|EXT4-fs" | tail -60 >> $D/registro.txt 2>/dev/null
start
