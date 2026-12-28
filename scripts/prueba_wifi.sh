#!/usr/bin/env bash
# El Wi-Fi de punta a punta, en el emulador: Óxido OS contra un punto de acceso WPA2 y un
# servidor de direcciones que no se escribieron aquí (el wpa_supplicant y el busybox de este PC),
# por dos radios simuladas del kernel (mac80211_hwsim). Maneja a Óxido OS por su puerto de
# diagnóstico, como lo haría una persona con adb.
#
#   scripts/prueba_wifi.sh           arma el disco, arranca el emulador y corre los pasos
#
# Termina con error si algún paso no resulta. Tarda unos tres minutos (espera a ver renovarse
# la dirección, que el punto de acceso entrega por dos minutos).
set -uo pipefail
cd "$(dirname "$0")/.."
E=127.0.0.1:${PUERTO_TCP:-5557}
A=(adb -s "$E")
FALLAS=0

paso() {  # paso <descripción> <texto esperado> <orden…>: la orden tiene que contestar con ese texto
  local que="$1" espera="$2"; shift 2
  local salida; salida="$("${A[@]}" shell "$@" 2>&1)"
  if grep -qF -- "$espera" <<<"$salida"; then echo "  bien   $que"; else echo "  MAL    $que"; echo "$salida" | sed 's/^/           /'; FALLAS=$((FALLAS + 1)); fi
}

hasta() {  # hasta <segundos> <texto> <orden…>: espera a que la orden conteste con ese texto
  local tope="$1" espera="$2"; shift 2
  local i
  for i in $(seq "$tope"); do "${A[@]}" shell "$@" 2>&1 | grep -qF -- "$espera" && return 0; sleep 1; done
  return 1
}

WIFI=1 scripts/emulador.sh preparar >/dev/null 2>&1 || { echo "no se pudo armar el disco del emulador"; exit 1; }
WIFI=1 PUERTO=1 scripts/emulador.sh prueba 200 >/dev/null 2>&1 &
EMULADOR=$!
trap 'kill $EMULADOR 2>/dev/null; pkill -f "qemu-system-x86_64.*emulador-inicio" 2>/dev/null' EXIT
# El emulador tarda unos segundos en arrancar: se insiste hasta que Óxido OS conteste.
LISTO=
for _ in $(seq 60); do
  adb disconnect "$E" >/dev/null 2>&1
  adb connect "$E" >/dev/null 2>&1
  sleep 1
  if "${A[@]}" shell estado 2>/dev/null | grep -q "sistema:"; then LISTO=1; break; fi
done
[ -n "$LISTO" ] || { echo "el emulador no contestó por el puerto de diagnóstico"; exit 1; }

echo "Encender y buscar"
# (El disco de datos del emulador recuerda cómo quedó la vez anterior: se parte de apagado.)
"${A[@]}" shell wifi apagar >/dev/null 2>&1
hasta 10 "apagado" wifi && echo "  bien   parte apagado" || { echo "  MAL    no parte apagado"; FALLAS=$((FALLAS + 1)); }
paso "se enciende" "hecho" wifi encender
hasta 20 "«oxido-prueba» · WPA2" wifi && echo "  bien   encuentra el punto de acceso de prueba" || { echo "  MAL    no encontró el punto de acceso"; FALLAS=$((FALLAS + 1)); }
paso "sin clave no entra a una red nueva" "falta la clave" wifi conectar oxido-prueba
paso "una clave muy corta se rechaza de entrada" "entre 8 y 63" "wifi conectar oxido-prueba = corta"

echo "Clave equivocada"
paso "se pide la conexión" "pedido" "wifi conectar oxido-prueba = clave equivocada"
hasta 25 "La clave no es correcta" wifi && echo "  bien   avisa que la clave no es correcta" || { echo "  MAL    no avisó de la clave equivocada"; "${A[@]}" shell wifi; FALLAS=$((FALLAS + 1)); }
paso "y la red no queda guardada" "«oxido-prueba» · WPA2 · La clave" wifi

echo "Clave correcta"
paso "se pide la conexión" "pedido" "wifi conectar oxido-prueba = clave de prueba 1"
hasta 25 "conectado a «oxido-prueba» · dirección 192.168.77." wifi && echo "  bien   acuerda las claves y recibe dirección" || { echo "  MAL    no se conectó"; "${A[@]}" shell wifi; FALLAS=$((FALLAS + 1)); }
paso "con su salida y su servidor de nombres" "salida por 192.168.77.254 · nombres por 192.168.77.1" wifi
paso "la red queda guardada" "guardada · conectada" wifi
paso "el kernel tiene la ruta de salida" "FE4DA8C0" ver /proc/net/route
paso "las redes guardadas no salen por el puerto" "dentro de la carpeta de datos" leer wifi.json
T_CONEXION=$(date +%s)

echo "Desconectar, apagar y volver"
paso "se desconecta" "pedido" wifi desconectar
sleep 6
paso "y no vuelve a entrar sola a la red que se dejó" "«oxido-prueba» · WPA2 · guardada" wifi
"${A[@]}" shell wifi | grep -q "conectado a" && { echo "  MAL    volvió a conectarse sola tras «desconectar»"; FALLAS=$((FALLAS + 1)); }
paso "se apaga" "hecho" wifi apagar
hasta 10 "apagado" wifi && echo "  bien   queda apagado" || { echo "  MAL    no se apagó"; FALLAS=$((FALLAS + 1)); }
paso "apagado, la interfaz no tiene dirección" "Iface" ver /proc/net/route
"${A[@]}" shell ver /proc/net/route | grep -q "^wlan0" && { echo "  MAL    quedó una ruta por wlan0 con el Wi-Fi apagado"; FALLAS=$((FALLAS + 1)); }
paso "se enciende de nuevo" "hecho" wifi encender
hasta 30 "conectado a «oxido-prueba»" wifi && echo "  bien   entra sola a la red guardada, sin pedir la clave" || { echo "  MAL    no volvió a la red guardada"; "${A[@]}" shell wifi; FALLAS=$((FALLAS + 1)); }

echo "Renovar la dirección (el punto de acceso la entrega por dos minutos)"
hasta 80 "dirección renovada" registro 400 && echo "  bien   la renueva a mitad del plazo" || { echo "  MAL    no renovó la dirección"; "${A[@]}" shell registro 30 | grep wifi; FALLAS=$((FALLAS + 1)); }

echo "Olvidar"
paso "se olvida la red" "olvidada" wifi olvidar oxido-prueba
sleep 3
"${A[@]}" shell wifi | grep -q "guardada\|conectado a" && { echo "  MAL    la red sigue guardada o conectada"; FALLAS=$((FALLAS + 1)); } || echo "  bien   queda sin guardar y sin conexión"

echo
echo "Lo que anotó el sistema:"
"${A[@]}" shell registro 400 | grep "wifi:" | sed 's/^/  /'
echo "Lo que dijo el punto de acceso:"
grep -a "punto: .*\(AP-\|EAPOL\|CTRL-EVENT\)" target/emulador/serie.txt | sed 's/^\[[ 0-9.]*\] /  /' | tail -12
[ "$FALLAS" = 0 ] && echo "Wi-Fi: todo bien" || echo "Wi-Fi: $FALLAS pasos fallaron"
exit "$FALLAS"
