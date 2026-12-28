#!/usr/bin/env bash
# Óxido OS como sistema completo en un emulador del PC (QEMU): un kernel Linux corriente
# arranca y lo único que pone a correr es Óxido OS, como /init. Sirve para probar el
# arranque de verdad (lo que pasaría al encender la tablet) sin tocar la tablet.
#
#   scripts/emulador.sh preparar         compila para el PC y arma el disco de inicio
#   scripts/emulador.sh correr           lo arranca en una ventana (cerrar la ventana = apagar)
#   scripts/emulador.sh prueba [seg]     lo arranca sin ventana, saca una captura y lo apaga
#
# Opciones (variables): TAMANO=1280x800  DENSIDAD=1  EXTRA="oxido.abrir=notas"
#   TARJETA=vga|virtio|simple    la tarjeta de pantalla del emulador (por defecto vga). «simple»
#                                es la pantalla que deja puesta el arranque, sin controlador propio
#   PANTALLA=auto|kms|framebuffer   por cuál camino llega Óxido OS a la pantalla (por defecto auto)
#   BARRAS=1                     mostrar solo las barras de colores (para revisar el orden de colores)
#   PUERTO=1                     abre el puerto de diagnóstico en un puerto serie del emulador, que
#                                queda en 127.0.0.1:5557 (PUERTO_TCP) para hablarle con adb:
#                                adb connect 127.0.0.1:5557 && adb -s 127.0.0.1:5557 shell estado
#   PARLANTE=1                   un canal del emulador hace de chip de Bluetooth, y espera en
#                                127.0.0.1:5558 (PARLANTE_TCP) a que se conecte el chip simulado:
#                                scripts/parlante_virtual.py --conectarse 5558 --sonido oido.sbc
#   WIFI=1                       dos radios Wi-Fi simuladas dentro del emulador (mac80211_hwsim): una
#                                es el Wi-Fi de Óxido OS (wlan0); en la otra (wlan1) se levanta un punto
#                                de acceso WPA2 con el wpa_supplicant y el busybox de este PC, llamado
#                                «oxido-prueba» (clave «clave de prueba 1»), que reparte direcciones
#                                192.168.77.x. Hay que volver a «preparar» al cambiar esta opción.
#   RAIZ=disco                   en vez de un disco de inicio en memoria, el kernel monta un disco
#                                como raíz (solo lectura) y arranca Óxido OS desde ahí: así queda
#                                un equipo con Óxido OS instalado como su sistema (scripts/sistema.sh)
#   TOQUES="x,y;encendido;captura;…"   en «prueba»: toques (fracciones de la pantalla), botón de
#                                encendido y capturas intermedias, uno por segundo
# QEMU y el kernel se bajaron a ~/Android/qemu (sin instalar nada en el sistema).
set -euo pipefail
cd "$(dirname "$0")/.."

Q="$HOME/Android/qemu"
QEMU="$Q/raiz/usr/bin/qemu-system-x86_64"
export LD_LIBRARY_PATH="$Q/raiz/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
# La ventana del emulador es un módulo aparte: hay que decirle dónde quedó.
export QEMU_MODULE_DIR="$Q/raiz/usr/lib/x86_64-linux-gnu/qemu"
KERNEL="$(ls "$Q"/raiz/boot/vmlinuz-* | sort -V | tail -1)"
VERSION="${KERNEL##*/vmlinuz-}"
MODULOS="/lib/modules/$VERSION/kernel"
TAMANO="${TAMANO:-1280x800}"
DENSIDAD="${DENSIDAD:-1}"
ANCHO="${TAMANO%x*}"; ALTO="${TAMANO#*x}"
DISCO_INICIO=dist/emulador-inicio.xz
DISCO_DATOS=dist/emulador-datos.img
DISCO_RAIZ=dist/emulador-raiz.img
# Los controladores del emulador que el kernel no trae dentro: pantallas (bochs para la tarjeta
# VGA, virtio-gpu) y puntero (virtio). Óxido OS los carga al arrancar, en este orden.
CONTROLADORES=(
  "drivers/virtio/virtio_dma_buf.ko.zst=05-virtio_dma_buf.ko.zst"
  "drivers/gpu/drm/tiny/bochs.ko.zst=10-bochs.ko.zst"
  "drivers/gpu/drm/virtio/virtio-gpu.ko.zst=11-virtio-gpu.ko.zst"
  "drivers/virtio/virtio_input.ko.zst=20-virtio_input.ko.zst"
)

# Las radios Wi-Fi simuladas y lo que necesitan (el cifrado CCMP de WPA2 incluido).
CONTROLADORES_WIFI=(
  "lib/crypto/libarc4.ko.zst=30-libarc4.ko.zst"
  "net/wireless/cfg80211.ko.zst=31-cfg80211.ko.zst"
  "net/mac80211/mac80211.ko.zst=32-mac80211.ko.zst"
  "crypto/ccm.ko.zst=33-ccm.ko.zst"
  "crypto/cmac.ko.zst=34-cmac.ko.zst"
  "drivers/net/wireless/virtual/mac80211_hwsim.ko.zst=35-mac80211_hwsim.ko.zst"
)

# El punto de acceso de prueba: programas de este PC que se llevan al emulador tal como están.
# Arma en target/emulador/punto lo que hace falta y deja en PUNTO_EXTRAS los pares para el disco.
punto_de_acceso() {
  local d=target/emulador/punto b
  rm -rf "$d"; mkdir -p "$d/lib"
  cp /usr/bin/busybox "$d/busybox"
  cp /usr/sbin/wpa_supplicant "$d/wpa_supplicant"
  # Las bibliotecas que wpa_supplicant carga al partir, y el cargador.
  for b in $(ldd /usr/sbin/wpa_supplicant | awk '$3 ~ /^\// {print $3} $1 ~ /^\/lib64/ {print $1}'); do cp -L "$b" "$d/lib/"; done
  cat > "$d/punto.conf" <<'CONF'
network={
  ssid="oxido-prueba"
  mode=2
  frequency=2437
  key_mgmt=WPA-PSK
  proto=RSN
  pairwise=CCMP
  group=CCMP
  psk="clave de prueba 1"
}
CONF
  # Direcciones por dos minutos, para que la renovación (a la mitad del plazo) se alcance a ver.
  # (La salida que anuncia no existe: si fuera la del propio punto de acceso, que aquí vive en
  # la misma máquina, el kernel no la aceptaría como salida.)
  cat > "$d/udhcpd.conf" <<'CONF'
start 192.168.77.20
end 192.168.77.40
interface wlan1
lease_file /dev/null
pidfile /dev/null
option subnet 255.255.255.0
option router 192.168.77.254
option dns 192.168.77.1
option lease 120
CONF
  # Espera a que Óxido OS cargue las radios, y levanta el punto de acceso en la segunda.
  cat > "$d/punto.sh" <<'GUION'
B=/punto/busybox
n=0
while [ ! -e /sys/class/net/wlan1 ] && [ $n -lt 600 ]; do $B sleep 0.1; n=$((n + 1)); done
$B ifconfig wlan1 192.168.77.1 netmask 255.255.255.0 up
/punto/lib/ld-linux-x86-64.so.2 --library-path /punto/lib /punto/wpa_supplicant -i wlan1 -D nl80211 -c /punto/punto.conf 2>&1 | $B sed 's/^/punto: /' > /dev/console &
$B udhcpd -f /punto/udhcpd.conf 2>&1 | $B sed 's/^/reparto: /' > /dev/console &
GUION
  # El primer programa: echa a andar lo anterior y le deja el lugar (y el número 1) a Óxido OS.
  cat > "$d/init" <<'GUION'
#!/punto/busybox sh
/punto/busybox sh /punto/punto.sh &
exec /oxido
GUION
  chmod 755 "$d/init" "$d/busybox" "$d/wpa_supplicant" "$d"/lib/*
  PUNTO_EXTRAS=("dist/oxido-directo-x86_64=oxido")
  for b in "$d"/busybox "$d"/wpa_supplicant "$d"/punto.conf "$d"/udhcpd.conf "$d"/punto.sh "$d"/lib/*; do PUNTO_EXTRAS+=("$b=punto/${b#"$d"/}"); done
}

preparar() {
  ARQ=x86_64 scripts/directo.sh compilar
  # El disco de inicio: el programa como /init y los controladores en /modulos.
  local extras=() c
  for c in "${CONTROLADORES[@]}"; do extras+=("$MODULOS/${c%%=*}=modulos/${c##*=}"); done
  if [ -n "${WIFI:-}" ]; then
    for c in "${CONTROLADORES_WIFI[@]}"; do extras+=("$MODULOS/${c%%=*}=modulos/${c##*=}"); done
    punto_de_acceso
    python3 scripts/imagen.py --disco target/emulador/punto/init "$DISCO_INICIO" "${extras[@]}" "${PUNTO_EXTRAS[@]}"
    disco_de_datos
    return
  fi
  python3 scripts/imagen.py --disco dist/oxido-directo-x86_64 "$DISCO_INICIO" "${extras[@]}"
  disco_raiz
  disco_de_datos
}

# Lo mismo como disco: un sistema de archivos ext4 con /init, /modulos, las carpetas vacías
# donde Óxido OS monta lo suyo (en una raíz de solo lectura no las puede crear) y los tres nodos
# de /dev que el programa necesita antes de montar /dev él mismo: sin /dev/null, un programa
# al que el kernel no le abrió consola muere antes de empezar.
disco_raiz() {
  local t c; t="$(mktemp -d)"
  mkdir -p "$t"/{dev,proc,sys,tmp,datos,modulos}
  cp dist/oxido-directo-x86_64 "$t/init"; chmod 755 "$t/init"
  for c in "${CONTROLADORES[@]}"; do cp "$MODULOS/${c%%=*}" "$t/modulos/${c##*=}"; done
  rm -f "$DISCO_RAIZ"
  /usr/sbin/mke2fs -q -t ext4 -d "$t" "$DISCO_RAIZ" 192M
  rm -rf "$t"
  if [ "${SIN_NODOS:-}" != 1 ]; then  # SIN_NODOS=1 los omite, para ver qué pasa sin ellos
    /usr/sbin/debugfs -w "$DISCO_RAIZ" >/dev/null 2>&1 <<'NODOS'
cd dev
mknod console c 5 1
sif console mode 020600
mknod null c 1 3
sif null mode 020666
mknod kmsg c 1 11
sif kmsg mode 020600
NODOS
  fi
  echo "$DISCO_RAIZ: $(stat -c %s "$DISCO_RAIZ") bytes"
}

# Un disco con una partición llamada «cache», como la de la tablet: ahí guarda Óxido OS sus datos.
disco_de_datos() {
  [ -f "$DISCO_DATOS" ] && return
  truncate -s 160M "$DISCO_DATOS"
  printf 'label: gpt\nstart=2048, size=300000, name=cache\n' | /usr/sbin/sfdisk -q "$DISCO_DATOS"
  /usr/sbin/mke2fs -q -t ext4 -F -E offset=$((2048 * 512)) "$DISCO_DATOS" 150000k
}

lanzar() {
  [ -f "$DISCO_INICIO" ] || preparar
  disco_de_datos
  local VIDEO=() KERNEL_EXTRA="" CONSOLA="console=ttyS0"
  case "${TARJETA:-vga}" in
    vga) VIDEO=(-device "VGA,xres=$ANCHO,yres=$ALTO,edid=on") ;;
    virtio) VIDEO=(-device "virtio-gpu-pci,xres=$ANCHO,yres=$ALTO") ;;
    simple)
      # Sin controlador propio: el arranque deja puesto un modo de 1024×768 (vga=0x344) y el
      # kernel lo ofrece tal cual. Así queda un PC cualquiera antes de cargar su controlador.
      VIDEO=(-device VGA); KERNEL_EXTRA="vga=0x344 module_blacklist=bochs" ;;
    *) echo "TARJETA desconocida: $TARJETA (usa vga, virtio o simple)" >&2; exit 64 ;;
  esac
  # De dónde arranca: un disco de inicio en memoria, o un disco que el kernel monta como raíz.
  local ARRANQUE=(-initrd "$DISCO_INICIO")
  if [ "${RAIZ:-}" = disco ]; then
    [ -f "$DISCO_RAIZ" ] || disco_raiz
    # El disco de datos es el primero (vda); la raíz, el segundo (vdb).
    ARRANQUE=(-drive "file=$DISCO_RAIZ,format=raw,if=virtio")
    # Como en la tablet: el kernel no monta /dev por su cuenta (devtmpfs.mount=0) ni le abre al
    # programa una consola (console=ram no existe; lo que el kernel anota sale igual por el
    # puerto serie con earlyprintk). El programa parte con lo que haya en el disco y nada más.
    KERNEL_EXTRA="$KERNEL_EXTRA root=/dev/vdb ro rootwait init=/init devtmpfs.mount=0"
    CONSOLA="console=ram earlyprintk=serial,ttyS0,115200,keep"
  fi
  # El puerto de diagnóstico: el segundo puerto serie del emulador, que desde el PC se alcanza
  # solo por la propia máquina (127.0.0.1).
  local SERIE_DEL_PUERTO=()
  if [ -n "${PUERTO:-}" ]; then
    SERIE_DEL_PUERTO=(-serial "tcp:127.0.0.1:${PUERTO_TCP:-5557},server=on,wait=off")
    KERNEL_EXTRA="$KERNEL_EXTRA oxido.puerto=/dev/ttyS1"
  fi
  # El chip de Bluetooth simulado va por un canal virtio: Óxido OS lo abre como a un chip de verdad,
  # y es más rápido que un puerto serie. Es el primer aparato virtio: por eso su número, 0.
  local CHIP=()
  if [ -n "${PARLANTE:-}" ]; then
    CHIP=(-chardev "socket,id=chip,host=127.0.0.1,port=${PARLANTE_TCP:-5558},server=on,wait=off"
      -device virtio-serial-pci -device virtserialport,chardev=chip,nr=1,name=bluetooth)
    KERNEL_EXTRA="$KERNEL_EXTRA oxido.bluetooth=/dev/vport0p1"
  fi
  [ -z "${WIFI:-}" ] || KERNEL_EXTRA="$KERNEL_EXTRA oxido.wifi=wlan0"
  [ -z "${PANTALLA:-}" ] || KERNEL_EXTRA="$KERNEL_EXTRA oxido.pantalla=$PANTALLA"
  [ -z "${BARRAS:-}" ] || KERNEL_EXTRA="$KERNEL_EXTRA oxido.barras=$BARRAS"
  "$QEMU" -L "$Q/raiz/usr/share/qemu" -L "$Q/raiz/usr/share/seabios" \
    -enable-kvm -cpu host -m 2048 -smp 4 -no-reboot -nic none \
    -kernel "$KERNEL" \
    -append "$CONSOLA loglevel=5 printk.devkmsg=on oxido.densidad=$DENSIDAD $KERNEL_EXTRA ${EXTRA:-}" \
    -vga none "${CHIP[@]}" "${VIDEO[@]}" -device virtio-tablet-pci \
    -drive "file=$DISCO_DATOS,format=raw,if=virtio" "${ARRANQUE[@]}" \
    "$@" "${SERIE_DEL_PUERTO[@]}"
}

case "${1:-}" in
  preparar) preparar ;;
  correr) lanzar -serial stdio -display gtk,zoom-to-fit=on ;;
  prueba)
    SEG="${2:-25}"; mkdir -p target/emulador
    SOCK=target/emulador/qmp.sock; rm -f "$SOCK" target/emulador/pantalla.ppm
    # (Si EXTRA trae su propio oxido.segundos, manda ese: el último gana.)
    EXTRA="oxido.segundos=$((SEG + 15)) ${EXTRA:-}" lanzar -display none -serial file:target/emulador/serie.txt -qmp "unix:$SOCK,server=on,wait=off" &
    PID=$!
    python3 scripts/emulador_qmp.py "$SOCK" "$SEG" target/emulador/pantalla.png "${TOQUES:-}" || true
    wait $PID || true
    grep -a "oxido:" target/emulador/serie.txt | sed 's/^\[[ 0-9.]*\] //' | tail -40
    ;;
  *) sed -n 2,12p "$0" ;;
esac
