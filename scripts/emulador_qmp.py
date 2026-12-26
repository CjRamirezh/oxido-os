#!/usr/bin/env python3
"""Maneja el emulador desde fuera: espera, toca la pantalla, saca una captura y lo apaga.

    emulador_qmp.py <zócalo QMP> <segundos de espera> <captura.png> ["x,y;encendido;captura;…"]

Los pasos van uno por segundo, antes de la captura final:
    x,y        un toque, en fracciones de la pantalla (0 a 1)
    encendido  apretar el botón de encendido (duerme o despierta la pantalla)
    captura    una captura intermedia (captura-1.png, captura-2.png… junto a la final)
"""
import json
import socket
import sys
import time


def main():
    ruta, espera, salida = sys.argv[1], float(sys.argv[2]), sys.argv[3]
    pasos = [t.strip() for t in sys.argv[4].split(";") if t.strip()] if len(sys.argv) > 4 else []
    s = socket.socket(socket.AF_UNIX)
    for _ in range(100):
        try:
            s.connect(ruta)
            break
        except OSError:
            time.sleep(0.1)
    f = s.makefile("rw")

    def orden(nombre, **argumentos):
        f.write(json.dumps({"execute": nombre, "arguments": argumentos}) + "\n")
        f.flush()
        while True:
            r = json.loads(f.readline())
            if "return" in r or "error" in r:
                return r

    f.readline()  # saludo de QEMU
    orden("qmp_capabilities")
    def capturar(destino):
        ppm = destino.rsplit(".", 1)[0] + ".ppm"
        print("captura:", orden("screendump", filename=ppm))
        time.sleep(0.5)
        try:
            from PIL import Image

            Image.open(ppm).save(destino)
            print("guardada en", destino)
        except Exception as e:  # noqa: BLE001
            print("no se pudo convertir la captura:", e)

    time.sleep(max(0.0, espera - len(pasos)))
    intermedias = 0
    for paso in pasos:
        if paso == "encendido":
            orden("system_powerdown")
            time.sleep(1.0)
            continue
        if paso == "captura":
            intermedias += 1
            capturar(salida.rsplit(".", 1)[0].rsplit("/", 1)[0] + f"/captura-{intermedias}.png")
            time.sleep(0.5)
            continue
        x, y = (float(v) for v in paso.split(","))
        # El puntero del emulador informa posiciones absolutas de 0 a 32767.
        pos = [{"type": "abs", "data": {"axis": "x", "value": int(x * 32767)}}, {"type": "abs", "data": {"axis": "y", "value": int(y * 32767)}}]
        orden("input-send-event", events=pos)
        orden("input-send-event", events=[{"type": "btn", "data": {"down": True, "button": "left"}}])
        time.sleep(0.12)
        orden("input-send-event", events=[{"type": "btn", "data": {"down": False, "button": "left"}}])
        time.sleep(0.9)
    capturar(salida)
    orden("quit")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError):
        # El emulador se cerró solo (Óxido OS terminó y apagó la máquina) antes de la captura.
        print("el emulador terminó antes de la captura")
