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

preparar() {
  ARQ=x86_64 scripts/directo.sh compilar
  # Las pantallas (bochs para la tarjeta VGA, virtio-gpu) y el puntero (virtio) del emulador
  # son módulos del kernel: van dentro del disco de inicio y Óxido OS los carga al arrancar.
  python3 scripts/imagen.py --disco dist/oxido-directo-x86_64 "$DISCO_INICIO" \
    "$MODULOS/drivers/virtio/virtio_dma_buf.ko.zst=modulos/05-virtio_dma_buf.ko.zst" \
    "$MODULOS/drivers/gpu/drm/tiny/bochs.ko.zst=modulos/10-bochs.ko.zst" \
    "$MODULOS/drivers/gpu/drm/virtio/virtio-gpu.ko.zst=modulos/11-virtio-gpu.ko.zst" \
    "$MODULOS/drivers/virtio/virtio_input.ko.zst=modulos/20-virtio_input.ko.zst"
  disco_de_datos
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
  local VIDEO=() KERNEL_EXTRA=""
  case "${TARJETA:-vga}" in
    vga) VIDEO=(-device "VGA,xres=$ANCHO,yres=$ALTO,edid=on") ;;
    virtio) VIDEO=(-device "virtio-gpu-pci,xres=$ANCHO,yres=$ALTO") ;;
    simple)
      # Sin controlador propio: el arranque deja puesto un modo de 1024×768 (vga=0x344) y el
      # kernel lo ofrece tal cual. Así queda un PC cualquiera antes de cargar su controlador.
      VIDEO=(-device VGA); KERNEL_EXTRA="vga=0x344 module_blacklist=bochs" ;;
    *) echo "TARJETA desconocida: $TARJETA (usa vga, virtio o simple)" >&2; exit 64 ;;
  esac
  [ -z "${PANTALLA:-}" ] || KERNEL_EXTRA="$KERNEL_EXTRA oxido.pantalla=$PANTALLA"
  [ -z "${BARRAS:-}" ] || KERNEL_EXTRA="$KERNEL_EXTRA oxido.barras=$BARRAS"
  "$QEMU" -L "$Q/raiz/usr/share/qemu" -L "$Q/raiz/usr/share/seabios" \
    -enable-kvm -cpu host -m 2048 -smp 4 -no-reboot -nic none \
    -kernel "$KERNEL" -initrd "$DISCO_INICIO" \
    -append "console=ttyS0 loglevel=5 printk.devkmsg=on oxido.densidad=$DENSIDAD $KERNEL_EXTRA ${EXTRA:-}" \
    -vga none "${VIDEO[@]}" -device virtio-tablet-pci \
    -drive "file=$DISCO_DATOS,format=raw,if=virtio" \
    "$@"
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
