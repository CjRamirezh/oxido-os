# Se incluye desde los scripts que corren en la tablet (como root).
#
# En esta ROM (LineageOS GSI sobre el kernel 4.4 de Samsung) la orden «stop» no alcanza:
# init anota los servicios como detenidos pero no logra matar sus procesos, y Android
# sigue dibujando y recibiendo los toques. Aquí se detiene de verdad: «stop» para que
# init no los reinicie, y después se terminan a mano el motor de apps (zygote) con todas
# sus apps y el compositor de pantalla (surfaceflinger).

android_vivo() {
  [ -n "$(pidof zygote)$(pidof system_server)$(pidof surfaceflinger)" ]
}

detener_android() {
  stop
  sleep 1
  if android_vivo; then
    Z="$(pidof zygote) $(pidof webview_zygote)"
    HIJOS=""
    for z in $Z; do
      HIJOS="$HIJOS $(ps -A -o PID,PPID | awk -v z="$z" '$2 == z { print $1 }')"
    done
    # Primero el motor de apps (para que no cree más), después sus apps y el compositor.
    kill -9 $Z 2>/dev/null
    kill -9 $HIJOS 2>/dev/null
    kill -9 $(pidof surfaceflinger) 2>/dev/null
    sleep 1
    # Las apps que quedaran huérfanas (creadas en el último instante).
    kill -9 $(pidof system_server) 2>/dev/null
  fi
  sleep 1
  if android_vivo; then
    echo "no se pudo detener Android (siguen: zygote=$(pidof zygote) system_server=$(pidof system_server) surfaceflinger=$(pidof surfaceflinger))"
    return 1
  fi
  echo "Android detenido de verdad (sin zygote, system_server ni surfaceflinger)"
  return 0
}
