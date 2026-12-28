#!/usr/bin/env bash
# Óxido OS como EL sistema del equipo: instalado en la partición que el kernel monta como raíz
# en el arranque normal (en la SM-T510, «system»), de modo que encender el equipo abre Óxido OS.
# No lleva disco de inicio, así que no hay tope de tamaño: el programa va completo.
#
# Se usa con el equipo en su RECUPERACIÓN (TWRP), que da adb con permisos de root:
#
#   scripts/sistema.sh estado        qué hay hoy en esa partición (solo lee)
#   scripts/sistema.sh respaldar     copia la partición entera al PC (respaldo/<partición>.img)
#   scripts/sistema.sh instalar      BORRA la partición y deja ahí Óxido OS (pide confirmación)
#   scripts/sistema.sh actualizar    cambia solo el programa por el de dist/oxido-directo
#   scripts/sistema.sh probar [seg]  reinicia en Óxido OS por «seg» segundos (60) y vuelve solo a la
#                                    recuperación; al volver muestra lo que anotó
#   scripts/sistema.sh puerto <cerrado|preguntar|siempre>
#                                    deja dicho, para el próximo arranque, a quién se le abre el
#                                    puerto de diagnóstico por USB (después se cambia en Ajustes)
#   scripts/sistema.sh documentos <cerrado|preguntar|siempre>
#                                    lo mismo para los documentos por USB (la tablet en el
#                                    administrador de archivos de un computador)
#   scripts/sistema.sh pin quitar    saca el PIN de la pantalla de bloqueo, para quien lo olvidó
#   scripts/sistema.sh datos         qué hay en la partición de datos de Óxido OS (solo lee)
#   scripts/sistema.sh datos formatear
#                                    BORRA la partición de datos del perfil y la deja en ext4, lista
#                                    para Óxido OS (pide confirmación). Hace falta una vez, cuando
#                                    la partición todavía tiene el formato que le dejó Android
#   scripts/sistema.sh datos traer <partición>
#                                    copia a la partición de datos lo que Óxido OS guardó en otra
#                                    (sus ajustes, Documentos, Música); no borra el origen
#   scripts/sistema.sh restaurar     devuelve la partición desde el respaldo (pide confirmación)
#
# Qué partición es sale del perfil del equipo (arranque.raiz); otro equipo: EQUIPO=mi-equipo.
# Para volver a la recuperación desde Óxido OS: la orden «recuperacion» en su terminal, o las
# teclas del equipo. Si tres arranques seguidos fallan, Óxido OS vuelve solo a la recuperación.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/comun.sh
ADB=(adb ${SERIE:+-s "$SERIE"})
RAIZ="$(perfil arranque.raiz '')"
[ -n "$RAIZ" ] || { echo "El perfil «$EQUIPO» no dice qué partición es la raíz del arranque normal (arranque.raiz)." >&2; exit 1; }
PARTICION="/dev/block/by-name/$RAIZ"
DATOS="/dev/block/by-name/$(perfil sin_android.particion_datos)"
RESPALDO="respaldo/$RAIZ.img"
PROGRAMA=dist/oxido-directo
# Dónde se montan, dentro de la recuperación, la raíz y el disco de datos de Óxido OS.
M=/mnt/oxido-raiz
MD=/mnt/oxido-datos

en() { "${ADB[@]}" shell -n "$@"; }

comprobar() {
  [ "$("${ADB[@]}" get-state 2>/dev/null)" = recovery ] || {
    echo "El equipo tiene que estar en su recuperación (TWRP), conectado por USB." >&2
    echo "Desde Android: adb reboot recovery. Desde Óxido OS: la orden «recuperacion» en la terminal." >&2
    exit 1
  }
  [ "$(en id -u | tr -d '\r')" = 0 ] || { echo "La recuperación no dio permisos de root por adb." >&2; exit 1; }
  # El equipo conectado tiene que ser el del perfil.
  local dice senas calza=no
  senas="$(perfil deteccion.modelos ''; perfil deteccion.nombres_clave '')"
  for dice in "$(en getprop ro.product.device | tr -d '\r')" "$(en getprop ro.product.model | tr -d '\r')" "$(en getprop ro.product.vendor.model | tr -d '\r')"; do
    [ -n "$dice" ] && grep -q -x -F -- "$dice" <<<"$senas" && calza=si
  done
  [ "$calza" = si ] || { echo "Esto es para el equipo «$EQUIPO» y el conectado no se presenta como tal." >&2; exit 1; }
  en "[ -b \$(readlink -f $PARTICION) ]" || { echo "El equipo no tiene la partición «$RAIZ»." >&2; exit 1; }
}

desmontar() { en "umount $M 2>/dev/null; umount $MD 2>/dev/null; true"; }

# Suelta la partición si la recuperación la tiene montada en alguna parte.
soltar() {
  desmontar
  en "for d in \$(grep \"^\$(readlink -f $PARTICION) \" /proc/mounts | cut -d' ' -f2); do umount \$d; done; ! grep -q \"^\$(readlink -f $PARTICION) \" /proc/mounts" \
    || { echo "No se pudo desmontar «$RAIZ»: algo la está usando." >&2; exit 1; }
}

montar() {  # montar ro|rw
  en "mkdir -p $M && mount -t ext4 -o $1 $PARTICION $M" || { echo "No se pudo montar «$RAIZ»." >&2; return 1; }
}

suma_local() { sha256sum "$1" | cut -d' ' -f1; }

# Copia el programa a la raíz montada y comprueba que llegó entero y que el equipo lo ejecuta.
poner_programa() {
  [ -f "$PROGRAMA" ] || { echo "Falta $PROGRAMA: scripts/directo.sh compilar" >&2; exit 1; }
  "${ADB[@]}" push "$PROGRAMA" "$M/init.nuevo" >/dev/null
  [ "$(en "sha256sum $M/init.nuevo" | cut -d' ' -f1)" = "$(suma_local "$PROGRAMA")" ] || { echo "El programa llegó dañado; no se cambió nada." >&2; en "rm -f $M/init.nuevo"; exit 1; }
  en "chmod 755 $M/init.nuevo && $M/init.nuevo --ayuda >/dev/null 2>&1; [ \$? = 64 ]" || { echo "El equipo no pudo ejecutar el programa; no se cambió nada." >&2; en "rm -f $M/init.nuevo"; exit 1; }
  local version; version="Oxido OS · $(git rev-parse --short HEAD 2>/dev/null || echo sin-git)$(git diff --quiet 2>/dev/null || echo +cambios) · $(date +%Y-%m-%d) · $(suma_local "$PROGRAMA" | cut -c1-16)"
  en "mv -f $M/init.nuevo $M/init && echo '$version' > $M/oxido-version && sync"
  echo "Programa instalado: $version"
}

# Lo que Óxido OS necesita encontrar en la raíz además de su programa.
preparar_raiz() {
  # Las carpetas donde monta lo suyo: en una raíz de solo lectura no las puede crear.
  en "mkdir -p $M/dev $M/proc $M/sys $M/tmp $M/datos $M/modulos && chmod 755 $M $M/dev $M/proc $M/sys $M/tmp $M/datos $M/modulos"
  # Y tres nodos en /dev, para antes de que monte /dev él mismo. Este kernel no le abre una
  # consola al primer programa ni monta /dev por su cuenta: sin /dev/null, el programa muere
  # antes de empezar y el equipo queda reiniciándose.
  en "cd $M/dev && rm -f console null kmsg && mknod -m 600 console c 5 1 && mknod -m 666 null c 1 3 && mknod -m 600 kmsg c 1 11" \
    || { echo "No se pudieron crear los nodos de /dev en la raíz." >&2; exit 1; }
  en "[ -c $M/dev/console ] && [ -c $M/dev/null ] && [ -c $M/dev/kmsg ]" || { echo "Los nodos de /dev no quedaron bien." >&2; exit 1; }
}

confirmar() {
  local respuesta
  read -r -p "$1 Escribe SI (en mayúsculas) para continuar: " respuesta
  [ "$respuesta" = "SI" ] || { echo "Cancelado."; exit 1; }
}

case "${1:-}" in
  estado)
    comprobar; soltar
    if ! montar ro 2>/dev/null; then echo "La partición «$RAIZ» no tiene un sistema de archivos ext4 que se pueda montar."; exit 0; fi
    if en "[ -f $M/oxido-version ]"; then echo "En «$RAIZ» está Óxido OS: $(en "cat $M/oxido-version" | tr -d '\r')"
    elif en "[ -f $M/system/build.prop ]"; then echo "En «$RAIZ» está Android ($(en "grep -m1 '^ro.build.display.id=' $M/system/build.prop" | cut -d= -f2 | tr -d '\r'))."
    else echo "En «$RAIZ» hay otra cosa (ni Óxido OS ni Android)."; fi
    desmontar
    ;;
  respaldar)
    comprobar; soltar
    mkdir -p respaldo
    [ ! -f "$RESPALDO" ] || { echo "Ya existe $RESPALDO: muévelo si quieres hacer otro." >&2; exit 1; }
    tam="$(en "blockdev --getsize64 $PARTICION" | tr -d '\r')"
    echo "Copiando «$RAIZ» ($((tam / 1048576)) MiB) a $RESPALDO…"
    "${ADB[@]}" exec-out "dd if=$PARTICION bs=4M 2>/dev/null" > "$RESPALDO.parcial"
    [ "$(stat -c %s "$RESPALDO.parcial")" = "$tam" ] || { echo "La copia quedó incompleta." >&2; exit 1; }
    echo "Comprobando…"
    [ "$(en "sha256sum $PARTICION" | cut -d' ' -f1)" = "$(suma_local "$RESPALDO.parcial")" ] || { echo "La copia no coincide con la partición." >&2; exit 1; }
    mv "$RESPALDO.parcial" "$RESPALDO"
    (cd respaldo && sha256sum "$RAIZ.img" >> SHA256SUMS)
    echo "Respaldo listo y verificado: $RESPALDO"
    ;;
  instalar)
    comprobar
    [ -f "$RESPALDO" ] || [ "${SIN_RESPALDO:-}" = 1 ] || { echo "Falta $RESPALDO: scripts/sistema.sh respaldar (o SIN_RESPALDO=1 si de verdad no hace falta)." >&2; exit 1; }
    [ -f "$PROGRAMA" ] || { echo "Falta $PROGRAMA: scripts/directo.sh compilar" >&2; exit 1; }
    echo "Esto BORRA la partición «$RAIZ» del equipo (ahí vive Android) y deja Óxido OS en su lugar."
    echo "Al encender, el equipo abrirá Óxido OS. Se deshace con: scripts/sistema.sh restaurar"
    confirmar "¿Borrar «$RAIZ» e instalar Óxido OS?"
    soltar
    # El sistema de archivos lo crea la propia recuperación: así es uno que su kernel entiende.
    en "mke2fs -q -F -t ext4 -L oxido $PARTICION" || { echo "La recuperación no pudo dar formato a «$RAIZ»." >&2; exit 1; }
    montar rw
    preparar_raiz
    poner_programa
    desmontar
    # Volver a montar, ya de solo lectura, como lo hará el kernel al encender.
    montar ro && en "ls -la $M/init && cat $M/oxido-version" && desmontar
    echo "Listo. Para probarlo sin quedar a ciegas: scripts/sistema.sh probar"
    ;;
  actualizar)
    comprobar; soltar; montar rw
    en "[ -f $M/oxido-version ]" || { desmontar; echo "En «$RAIZ» no está Óxido OS: primero scripts/sistema.sh instalar" >&2; exit 1; }
    preparar_raiz
    poner_programa
    desmontar
    ;;
  probar)
    SEG="${2:-60}"
    comprobar; soltar
    montar ro && en "[ -x $M/init ] && [ -f $M/oxido-version ] && [ -c $M/dev/null ] && [ -c $M/dev/console ]" \
      || { desmontar; echo "En «$RAIZ» no está Óxido OS completo (programa y nodos de /dev): scripts/sistema.sh actualizar" >&2; exit 1; }
    desmontar
    # El pedido va en el disco de datos de Óxido OS: lo lee y lo borra al partir (vale una vez).
    en "mkdir -p $MD && mount -t ext4 $DATOS $MD && mkdir -p $MD/oxido && echo $SEG > $MD/oxido/prueba-de-arranque && rm -f $MD/oxido/registro.txt && sync && umount $MD" \
      || { echo "No se pudo dejar el pedido en el disco de datos." >&2; exit 1; }
    echo "Reiniciando en Óxido OS por $SEG s. Debe verse en la pantalla del equipo; después vuelve solo a la recuperación."
    "${ADB[@]}" reboot
    sleep 20
    ESPERA=$((SEG + 150))
    if ! timeout "$ESPERA" "${ADB[@]}" wait-for-recovery; then
      echo "El equipo no volvió a la recuperación en $ESPERA s. Mira su pantalla; se entra a la recuperación con las teclas." >&2
      exit 1
    fi
    sleep 5
    echo "De vuelta en la recuperación. Lo que anotó Óxido OS:"
    # (Si la recuperación ya tiene montado ese disco para escribir, pedirlo de solo lectura falla.)
    en "mkdir -p $MD; mount -t ext4 $DATOS $MD 2>/dev/null || mount -t ext4 -o ro $DATOS $MD 2>/dev/null; cat $MD/oxido/registro.txt 2>/dev/null || echo '(no dejó registro: no alcanzó a montar su disco de datos)'; umount $MD 2>/dev/null; true"
    ;;
  puerto)
    case "${2:-}" in cerrado | preguntar | siempre) ;; *) echo "puerto <cerrado|preguntar|siempre>" >&2; exit 64 ;; esac
    comprobar
    # Óxido OS lo lee de su disco de datos al partir, lo guarda como su ajuste y borra el pedido.
    en "mkdir -p $MD && mount -t ext4 $DATOS $MD && mkdir -p $MD/oxido && echo $2 > $MD/oxido/puerto-usb && sync && umount $MD" \
      || { echo "No se pudo dejar el pedido en el disco de datos." >&2; exit 1; }
    echo "En el próximo arranque de Óxido OS el puerto de diagnóstico queda: $2"
    ;;
  documentos)
    case "${2:-}" in cerrado | preguntar | siempre) ;; *) echo "documentos <cerrado|preguntar|siempre>" >&2; exit 64 ;; esac
    comprobar
    en "mkdir -p $MD && mount -t ext4 $DATOS $MD && mkdir -p $MD/oxido && echo $2 > $MD/oxido/archivos-usb && sync && umount $MD" \
      || { echo "No se pudo dejar el pedido en el disco de datos." >&2; exit 1; }
    echo "En el próximo arranque de Óxido OS los documentos por USB quedan: $2"
    ;;
  pin)
    [ "${2:-}" = quitar ] || { echo "pin quitar" >&2; exit 64; }
    comprobar
    en "mkdir -p $MD && mount -t ext4 $DATOS $MD && rm -f $MD/oxido/bloqueo.json && sync && umount $MD" \
      || { echo "No se pudo quitar el PIN del disco de datos." >&2; exit 1; }
    echo "Sin PIN: en el próximo arranque Óxido OS se desbloquea deslizando. Lo demás quedó como estaba."
    ;;
  datos)
    comprobar
    NOMBRE_DATOS="$(perfil sin_android.particion_datos)"
    # Suelta la partición de datos si la recuperación la tiene montada en alguna parte.
    soltar_datos() {
      en "umount $MD 2>/dev/null; for d in \$(grep \"^\$(readlink -f $DATOS) \" /proc/mounts | cut -d' ' -f2); do umount \$d; done; ! grep -q \"^\$(readlink -f $DATOS) \" /proc/mounts" \
        || { echo "No se pudo desmontar «$NOMBRE_DATOS»: algo la está usando." >&2; exit 1; }
    }
    en "[ -b \$(readlink -f $DATOS) ]" || { echo "El equipo no tiene la partición «$NOMBRE_DATOS»." >&2; exit 1; }
    case "${2:-}" in
      "")
        tam="$(en "blockdev --getsize64 $DATOS" | tr -d '\r')"
        echo "Partición de datos del perfil: «$NOMBRE_DATOS», $((tam / 1048576)) MiB."
        soltar_datos
        if en "mkdir -p $MD && mount -t ext4 -o ro $DATOS $MD" 2>/dev/null; then
          if en "[ -d $MD/oxido ]"; then
            echo "Está en ext4 y tiene los datos de Óxido OS:"
            en "ls $MD/oxido | sed 's/^/  /'; df -h $MD | tail -1 | awk '{print \"Usado: \" \$3 \" de \" \$2}'"
          else
            echo "Está en ext4, sin datos de Óxido OS todavía."
          fi
          en "umount $MD"
        else
          echo "No se puede montar como ext4 (tiene otro formato, o está cifrada): scripts/sistema.sh datos formatear"
        fi
        ;;
      formatear)
        tam="$(en "blockdev --getsize64 $DATOS" | tr -d '\r')"
        echo "Esto BORRA la partición «$NOMBRE_DATOS» del equipo ($((tam / 1048576)) MiB) y la deja vacía, en ext4."
        echo "Si ahí están los datos de Android (fotos, apps), se pierden. No se puede deshacer."
        confirmar "¿Borrar «$NOMBRE_DATOS»?"
        soltar_datos
        # El sistema de archivos lo crea la propia recuperación: así es uno que su kernel entiende.
        en "mke2fs -q -F -t ext4 -L oxido-datos $DATOS" || { echo "La recuperación no pudo dar formato a «$NOMBRE_DATOS»." >&2; exit 1; }
        en "mkdir -p $MD && mount -t ext4 $DATOS $MD && mkdir -p $MD/oxido && sync && umount $MD" || { echo "Quedó con formato, pero no se pudo montar." >&2; exit 1; }
        echo "Lista: «$NOMBRE_DATOS» está en ext4 y vacía."
        ;;
      traer)
        ORIGEN="${3:-}"
        [ -n "$ORIGEN" ] && [ "$ORIGEN" != "$NOMBRE_DATOS" ] || { echo "datos traer <partición de donde copiar> (distinta de «$NOMBRE_DATOS»)" >&2; exit 64; }
        MO=/mnt/oxido-origen
        en "[ -b \$(readlink -f /dev/block/by-name/$ORIGEN) ]" || { echo "El equipo no tiene la partición «$ORIGEN»." >&2; exit 1; }
        soltar_datos
        en "mkdir -p $MD $MO && mount -t ext4 $DATOS $MD" || { echo "No se pudo montar «$NOMBRE_DATOS»: scripts/sistema.sh datos formatear" >&2; exit 1; }
        en "umount $MO 2>/dev/null; mount -t ext4 -o ro /dev/block/by-name/$ORIGEN $MO 2>/dev/null || mount -t ext4 /dev/block/by-name/$ORIGEN $MO" || { en "umount $MD"; echo "No se pudo montar «$ORIGEN»." >&2; exit 1; }
        en "[ -d $MO/oxido ]" || { en "umount $MO; umount $MD"; echo "En «$ORIGEN» no hay datos de Óxido OS." >&2; exit 1; }
        en "mkdir -p $MD/oxido && cp -a $MO/oxido/. $MD/oxido/ && sync" || { en "umount $MO; umount $MD"; echo "La copia falló." >&2; exit 1; }
        # Se comprueba archivo por archivo que lo copiado es igual a lo de origen.
        iguales="$(en "cd $MO/oxido && find . -type f | sort | while read f; do [ \"\$(sha256sum < \"\$f\")\" = \"\$(sha256sum < \"$MD/oxido/\$f\" 2>/dev/null)\" ] || echo \"distinto: \$f\"; done" | tr -d '\r')"
        cuantos="$(en "cd $MO/oxido && find . -type f | wc -l" | tr -d '\r')"
        en "umount $MO; umount $MD"
        [ -z "$iguales" ] || { echo "$iguales" >&2; echo "La copia no quedó igual al origen." >&2; exit 1; }
        echo "Copiados y comprobados $cuantos archivos de «$ORIGEN» a «$NOMBRE_DATOS». El origen quedó como estaba."
        ;;
      *) echo "datos [formatear | traer <partición>]" >&2; exit 64 ;;
    esac
    ;;
  restaurar)
    comprobar
    [ -f "$RESPALDO" ] || { echo "Falta $RESPALDO." >&2; exit 1; }
    confirmar "Devolver «$RAIZ» desde $RESPALDO (se pierde lo que haya ahora)."
    soltar
    tam="$(stat -c %s "$RESPALDO")"
    [ "$tam" -le "$(en "blockdev --getsize64 $PARTICION" | tr -d '\r')" ] || { echo "El respaldo no cabe en la partición." >&2; exit 1; }
    echo "Escribiendo $((tam / 1048576)) MiB…"
    # Con «shell -T» adb espera a que el equipo termine de escribir («exec-in» vuelve antes).
    # Se copia con cat: el dd de TWRP falla al leer de adb con bloques grandes («Bad address»).
    "${ADB[@]}" shell -T "cat > $PARTICION && sync" < "$RESPALDO"
    # Se compara la partición con el respaldo. (Con «head -c» no: el de TWRP no cuenta más de 2 GB.)
    BLOQUES=$((tam / 4096))
    [ $((BLOQUES * 4096)) = "$tam" ] || { echo "El respaldo no mide un número entero de bloques: no se puede comprobar." >&2; exit 1; }
    echo "Comprobando…"
    [ "$(en "dd if=$PARTICION bs=4096 count=$BLOQUES 2>/dev/null | sha256sum" | cut -d' ' -f1)" = "$(suma_local "$RESPALDO")" ] || { echo "¡La partición no quedó igual al respaldo!" >&2; exit 1; }
    echo "Restaurado y verificado."
    ;;
  *) sed -n '2,/^set -/{/^#/p}' "$0" ;;
esac
