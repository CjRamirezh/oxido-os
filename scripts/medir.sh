#!/usr/bin/env bash
# Mide el equipo conectado —con Óxido OS (por su puerto de diagnóstico) o con Android— para
# comparar los dos sistemas en la misma máquina y con el mismo kernel.
#
#   scripts/medir.sh tomar     mide el sistema que esté corriendo ahora (unos 3 minutos) y deja
#                              los datos en target/comparacion/<oxido|android>/
#   scripts/medir.sh tabla     arma la tabla con lo medido en los dos
#
# Qué mide: cuánto tarda en haber algo que usar desde que parte el kernel, la memoria ocupada
# en reposo, cuántos programas corren, cuánto trabaja el procesador sin que nadie toque nada, y
# cuánto tarda el mismo programa en hacer el mismo dibujo (60 fotogramas completos de la
# pantalla de Óxido OS, en memoria: bajo Android lo corre dist/oxido-directo; en Óxido OS, la
# orden «medir»).
#
# Conviene tomar cada medida con el equipo recién reiniciado y sin tocarlo.
set -euo pipefail
cd "$(dirname "$0")/.."
ADB=(adb ${SERIE:+-s "$SERIE"})
REPOSO="${REPOSO:-60}"

en() { "${ADB[@]}" shell -n "$@" | tr -d '\r'; }

tomar() {
  [ "$("${ADB[@]}" get-state 2>/dev/null)" = device ] || { echo "No hay un equipo con Óxido OS o Android por adb." >&2; exit 1; }
  local SIS=android
  [ "$(en getprop ro.product.name)" = oxido ] && SIS=oxido
  local D="target/comparacion/$SIS"
  rm -rf "$D"; mkdir -p "$D"
  # Un archivo de los que el kernel entrega sobre sí mismo.
  kernel() { if [ "$SIS" = oxido ]; then en ver "$1"; else en cat "$1"; fi; }
  echo "Midiendo $SIS…"

  # Cuándo hubo algo que usar, contado desde que partió el kernel.
  if [ "$SIS" = oxido ]; then
    en registro 2000 | grep -m1 "primer fotograma en pantalla" > "$D/arranque.txt" || true
    en kernel 6000 | grep -a -E "Freeing unused kernel memory|Mounted root" > "$D/kernel.txt" || true
  else
    # Android anota sus hitos de arranque en milisegundos; el último es «pantalla habilitada».
    en logcat -b events -d | grep -a "boot_progress" > "$D/arranque.txt" || true
    en dmesg 2>/dev/null | grep -a -E "Freeing unused kernel memory|Mounted root" > "$D/kernel.txt" || true
  fi

  kernel /proc/meminfo > "$D/meminfo.txt"
  kernel /proc/loadavg > "$D/loadavg.txt"
  if [ "$SIS" = oxido ]; then
    en procesos > "$D/procesos.txt"
  else
    # Lo mismo que cuenta la orden «procesos» de Óxido OS: los que tienen memoria propia son
    # programas; los demás, hilos del kernel.
    en 'p=0; k=0; h=0; for s in /proc/[0-9]*/status; do t=$(grep -m1 Threads: $s 2>/dev/null | tr -dc 0-9); [ -n "$t" ] || continue; h=$((h+t)); if grep -q VmRSS: $s 2>/dev/null; then p=$((p+1)); else k=$((k+1)); fi; done; echo "$p programas · $k hilos del kernel · $h hilos en total"' > "$D/procesos.txt"
  fi

  # El procesador en reposo: dos lecturas separadas por un rato sin tocar nada.
  kernel /proc/stat | head -1 > "$D/stat-0.txt"
  sleep "$REPOSO"
  kernel /proc/stat | head -1 > "$D/stat-1.txt"
  for f in capacity status current_now voltage_now temp; do
    echo "$f=$(kernel /sys/class/power_supply/battery/$f 2>/dev/null | head -1)"
  done > "$D/bateria.txt"

  # El mismo dibujo, tres veces.
  : > "$D/dibujo.txt"
  for _ in 1 2 3; do
    if [ "$SIS" = oxido ]; then
      en medir 60 >> "$D/dibujo.txt"
    else
      # Con datos de fábrica cada vez, igual que la orden «medir» de Óxido OS.
      en "cd /data/local/tmp/oxido && rm -rf medir && OXIDO_TODO=1 ./oxido-directo --png medir/dibujo.png --medir 60 --datos medir 2>&1 | grep 'por fotograma'" | sed 's/^.* · \([0-9]* fotogramas\)/\1/' >> "$D/dibujo.txt"
    fi
  done

  # Solo en Android: cuánto tarda en abrir una app desde cero (en Óxido OS las apps son parte
  # del mismo programa: abrir una es dibujar el fotograma siguiente).
  if [ "$SIS" = android ]; then
    : > "$D/abrir.txt"
    for _ in 1 2 3; do
      en am force-stop com.android.settings
      sleep 1
      en am start -W -n com.android.settings/.Settings | grep -a -E "TotalTime|WaitTime" >> "$D/abrir.txt" || true
      sleep 2
    done
    en input keyevent KEYCODE_HOME
    en df -k / /vendor /product /data > "$D/disco.txt" 2>/dev/null || true
  fi
  kernel /proc/uptime > "$D/uptime.txt"
  echo "Listo: $D/"
  ls "$D"
}

tabla() {
  python3 - <<'PY'
import os, re
base = 'target/comparacion'
def leer(sis, nombre):
    try:
        return open(os.path.join(base, sis, nombre), encoding='utf-8', errors='replace').read()
    except OSError:
        return ''
def mem(sis):
    d = {m.group(1): int(m.group(2)) for m in re.finditer(r'^(\w+):\s+(\d+) kB', leer(sis, 'meminfo.txt'), re.M)}
    if not d:
        return None
    return {'total': d['MemTotal'] / 1024, 'usada': (d['MemTotal'] - d.get('MemAvailable', d['MemFree'])) / 1024, 'libre': d.get('MemAvailable', d['MemFree']) / 1024, 'intercambio': (d.get('SwapTotal', 0) - d.get('SwapFree', 0)) / 1024}
def reposo(sis):
    a, b = leer(sis, 'stat-0.txt').split(), leer(sis, 'stat-1.txt').split()
    if len(a) < 6 or len(b) < 6:
        return None
    a, b = [int(x) for x in a[1:9]], [int(x) for x in b[1:9]]
    total = sum(b) - sum(a)
    ocioso = (b[3] + b[4]) - (a[3] + a[4])
    return 100.0 * (total - ocioso) / total if total else None
def dibujo(sis):
    v = [float(x.replace(',', '.')) for x in re.findall(r'([\d.]+) ms por fotograma', leer(sis, 'dibujo.txt'))]
    return v
def procesos(sis):
    m = re.search(r'(\d+) programas · (\d+) hilos del kernel · (\d+) hilos en total', leer(sis, 'procesos.txt'))
    return tuple(int(x) for x in m.groups()) if m else None
def arranque(sis):
    t = leer(sis, 'arranque.txt')
    if sis == 'oxido':
        m = re.search(r'a los ([\d.]+) s de partir el kernel', t)
        return float(m.group(1)) if m else None
    m = re.findall(r'boot_progress_enable_screen: (\d+)', t)
    return int(m[-1]) / 1000 if m else None
def abrir():
    v = [int(x) for x in re.findall(r'TotalTime: (\d+)', leer('android', 'abrir.txt'))]
    return v
def n(v, fmt='{:.0f}', nada='sin dato'):
    return nada if v is None else fmt.format(v)
filas = []
a, o = arranque('android'), arranque('oxido')
filas.append(('Del kernel a algo que usar', n(a, '{:.1f} s'), n(o, '{:.2f} s')))
ma, mo = mem('android'), mem('oxido')
filas.append(('Memoria ocupada en reposo', n(ma and ma['usada'], '{:.0f} MiB'), n(mo and mo['usada'], '{:.0f} MiB')))
filas.append(('Memoria libre para apps', n(ma and ma['libre'], '{:.0f} MiB'), n(mo and mo['libre'], '{:.0f} MiB')))
filas.append(('Memoria mandada a intercambio', n(ma and ma['intercambio'], '{:.0f} MiB'), n(mo and mo['intercambio'], '{:.0f} MiB')))
pa, po = procesos('android'), procesos('oxido')
filas.append(('Programas corriendo', n(pa and pa[0], '{}'), n(po and po[0], '{}')))
filas.append(('Hilos en total (con los del kernel)', n(pa and pa[2], '{}'), n(po and po[2], '{}')))
filas.append(('Procesador ocupado en reposo', n(reposo('android'), '{:.1f} %'), n(reposo('oxido'), '{:.1f} %')))
da, do = dibujo('android'), dibujo('oxido')
filas.append(('El mismo dibujo (ms por fotograma, 3 corridas)', ' · '.join(f'{x:.1f}' for x in da) or 'sin dato', ' · '.join(f'{x:.1f}' for x in do) or 'sin dato'))
ab = abrir()
filas.append(('Abrir una app', (' · '.join(f'{x} ms' for x in ab) + ' (Ajustes, desde cero)') if ab else 'sin dato', 'el fotograma siguiente'))
print('| Qué | Android | Óxido OS |')
print('|---|---|---|')
for f in filas:
    print('| ' + ' | '.join(f) + ' |')
PY
}

case "${1:-}" in
  tomar) tomar ;;
  tabla) tabla ;;
  *) sed -n 2,16p "$0" ;;
esac
