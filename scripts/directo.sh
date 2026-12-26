#!/usr/bin/env bash
# Óxido OS directo sobre el kernel de la tablet (sin Android): compilar y probar.
#
#   scripts/directo.sh compilar          programa estático de 64 bits para la tablet
#   scripts/directo.sh subir             lo copia a la tablet (/data/local/tmp/oxido)
#   scripts/directo.sh info              qué pantalla y entradas ve (no detiene Android)
#   scripts/directo.sh correr [seg] [opciones…]
#                                        detiene Android, corre Óxido OS «seg» segundos
#                                        (60 por defecto) y vuelve a encender Android
#   scripts/directo.sh ensayo-inicio [seg]
#                                        lo mismo, pero como primer programa del sistema
#                                        (monta /dev, /proc, /sys y su disco él solo)
#   scripts/directo.sh foto <archivo>    captura lo que Óxido OS está mostrando
#                                        (en un ensayo como init: CONTROL=raiz/control)
#   scripts/directo.sh tocar X Y         un toque (píxeles del panel; 1200×1920 en la SM-T510)
#   scripts/directo.sh salir             termina antes de tiempo y vuelve a Android
#   scripts/directo.sh registro          lo que escribió el programa
#
# Necesita la tablet por adb con permisos de root (adb root).
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/comun.sh

SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
BIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
# ARQ=x86_64 compila el mismo programa para el emulador del PC (scripts/emulador.sh).
ARQ="${ARQ:-aarch64}"
TRIPLE="$ARQ-linux-android"
ADB=(adb ${SERIE:+-s "$SERIE"})
D=/data/local/tmp/oxido

case "${1:-}" in
  compilar)
    MAYUS="$(echo "$ARQ" | tr 'a-z' 'A-Z')"
    export "CARGO_TARGET_${MAYUS}_LINUX_ANDROID_LINKER=$BIN/${TRIPLE}26-clang"
    export "CC_${ARQ}_linux_android=$BIN/${TRIPLE}26-clang"
    export "CXX_${ARQ}_linux_android=$BIN/${TRIPLE}26-clang++"
    export "AR_${ARQ}_linux_android=$BIN/llvm-ar"
    # Estático: el programa no depende de ninguna biblioteca de Android.
    export "CARGO_TARGET_${MAYUS}_LINUX_ANDROID_RUSTFLAGS=-C target-feature=+crt-static"
    # PERFIL=imagen compila más lento pero deja el programa más chico (para la imagen de arranque).
    PERFIL="${PERFIL:-release}"
    cargo build --manifest-path "$MANIFIESTO" --profile "$PERFIL" --no-default-features \
      ${RASGO_PDFCRAFT:+--features "$RASGO_PDFCRAFT"} --bin oxido-directo --target "$TRIPLE"
    mkdir -p dist
    SALIDA=dist/oxido-directo; [ "$ARQ" = aarch64 ] || SALIDA="dist/oxido-directo-$ARQ"
    cp "$SALIDA_CARGO/$TRIPLE/$PERFIL/oxido-directo" "$SALIDA"
    "$BIN/llvm-strip" "$SALIDA"
    ls -lh "$SALIDA"
    ;;
  subir)
    "${ADB[@]}" shell "mkdir -p $D/control $D/datos"
    "${ADB[@]}" push dist/oxido-directo "$D/oxido-directo" >/dev/null
    "${ADB[@]}" push scripts/correr-en-tablet.sh "$D/correr.sh" >/dev/null
    "${ADB[@]}" push scripts/inicio-en-tablet.sh "$D/inicio.sh" >/dev/null
    "${ADB[@]}" push scripts/detener-android.sh "$D/detener-android.sh" >/dev/null
    "${ADB[@]}" shell "chmod 755 $D/oxido-directo $D/correr.sh $D/inicio.sh"
    echo "copiado a $D"
    ;;
  info)
    "${ADB[@]}" shell "$D/oxido-directo --info"
    ;;
  correr)
    SEG="${2:-60}"; shift; shift || true
    # Se lanza suelto de adb: si el PC se desconecta, igual termina y devuelve Android.
    "${ADB[@]}" shell "rm -f $D/control/*; nohup sh $D/correr.sh $SEG $* >/dev/null 2>&1 &"
    echo "Óxido OS directo por $SEG s (Android vuelve solo al terminar)"
    ;;
  ensayo-inicio)
    # Ensayo de Óxido OS «como init» (encerrado en una carpeta vacía), sin tocar el arranque.
    SEG="${2:-40}"; shift; shift || true
    "${ADB[@]}" shell "nohup sh $D/inicio.sh $SEG $* >/dev/null 2>&1 &"
    echo "ensayo como init por $SEG s (Android vuelve solo al terminar)"
    ;;
  foto)
    # CONTROL=raiz/control scripts/directo.sh foto …  durante un ensayo como init.
    D="$D${CONTROL:+/../oxido/$CONTROL/..}"
    "${ADB[@]}" shell "rm -f $D/control/captura.png; touch $D/control/captura"
    for _ in $(seq 1 40); do
      sleep 0.25
      if "${ADB[@]}" shell "[ -s $D/control/captura.png ] && ! [ -e $D/control/captura ]" 2>/dev/null; then break; fi
    done
    sleep 0.3
    "${ADB[@]}" pull "$D/control/captura.png" "$2" >/dev/null
    python3 -c "
from PIL import Image; import sys
im=Image.open(sys.argv[1]); im.resize((im.width//2, im.height//2)).save(sys.argv[1].replace('.png','-m.png'))" "$2"
    ;;
  tocar)
    # Un toque con el protocolo multitáctil del kernel, escrito directo en el panel.
    X="$2"; Y="$3"; DEV="${TACTIL:-$(perfil sin_android.tactil_de_pruebas /dev/input/event1)}"
    # El tamaño del panel sale del perfil del equipo; el panel informa en su propia escala
    # (ver «info») y se convierte desde píxeles.
    ANCHO=$(( $(perfil pantalla.ancho) - 1 )); ALTO=$(( $(perfil pantalla.alto) - 1 ))
    "${ADB[@]}" shell "MX=\$(cat $D/control/max_x 2>/dev/null || echo $ANCHO); MY=\$(cat $D/control/max_y 2>/dev/null || echo $ALTO);
      PX=\$(( $X * MX / $ANCHO )); PY=\$(( $Y * MY / $ALTO ));
      sendevent $DEV 3 47 0; sendevent $DEV 3 57 4242; sendevent $DEV 3 53 \$PX; sendevent $DEV 3 54 \$PY; sendevent $DEV 1 330 1; sendevent $DEV 0 0 0;
      sleep 0.08;
      sendevent $DEV 3 47 0; sendevent $DEV 3 57 -1; sendevent $DEV 1 330 0; sendevent $DEV 0 0 0"
    ;;
  salir) "${ADB[@]}" shell "touch $D/control/salir" ;;
  registro) "${ADB[@]}" shell "cat $D/registro.txt 2>/dev/null" ;;
  *) sed -n 2,16p "$0" ;;
esac
