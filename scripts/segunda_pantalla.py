#!/usr/bin/env python3
"""La tablet con Óxido OS como otro monitor de este computador, por el cable USB.

Agrega una pantalla más al escritorio (en una salida de video que no tenga nada enchufado),
la captura, la comprime y se la manda a la tablet por el puerto de diagnóstico (el de `adb`).
Los toques sobre la tablet vuelven y mueven el puntero: un dedo es el botón izquierdo, dos
dedos desplazan, y un toque corto con dos dedos es el botón derecho.

    scripts/segunda_pantalla.py                 # 1280×800, a la derecha de la pantalla principal
    scripts/segunda_pantalla.py --nitida        # 1920×1200: un punto del PC por punto de la tablet
    scripts/segunda_pantalla.py --lado izquierda
    scripts/segunda_pantalla.py --espejo        # sin pantalla nueva: repite la principal

Se termina con Ctrl+C aquí, o en la tablet (tres dedos y «Salir»). Al terminar, la pantalla
agregada se quita y las ventanas vuelven a la principal.

Para empezar desde la tablet, tocando su app «Segunda pantalla», este programa tiene que estar
atento en el computador:

    scripts/segunda_pantalla.py --esperar       # se queda esperando el pedido de la tablet
    scripts/segunda_pantalla.py --instalar      # eso mismo, solo, en cada inicio de sesión
    scripts/segunda_pantalla.py --desinstalar

Necesita: una sesión X11 (no Wayland), `xrandr`, `ffmpeg` con libx264, `adb` con la tablet a
la vista (`adb devices`) y, para los toques, python3-xlib. La forma de lo que viaja está
descrita en `src/segunda.rs`.
"""

import argparse
import collections
import fcntl
import os
import re
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import threading
import time


def decir(*partes):
    print("segunda pantalla:", *partes, file=sys.stderr, flush=True)


def correr(*orden, revisar=True):
    r = subprocess.run(orden, capture_output=True, text=True)
    if revisar and r.returncode != 0:
        raise RuntimeError(f"{' '.join(orden)}: {r.stderr.strip() or r.stdout.strip()}")
    return r.stdout


# ---------- La pantalla agregada (xrandr) ----------


class Pantallas:
    """Lo que dice `xrandr` de las salidas de video."""

    def __init__(self):
        self.salidas = []  # (nombre, enchufada, geometria o None, principal)
        for linea in correr("xrandr", "--query").splitlines():
            m = re.match(r"^(\S+) (connected|disconnected)( primary)?(?: (\d+)x(\d+)\+(\d+)\+(\d+))?", linea)
            if m:
                geo = tuple(int(v) for v in m.group(4, 5, 6, 7)) if m.group(4) else None
                self.salidas.append((m.group(1), m.group(2) == "connected", geo, bool(m.group(3))))

    def principal(self):
        activas = [s for s in self.salidas if s[1] and s[2]]
        for s in activas:
            if s[3]:
                return s
        if not activas:
            raise RuntimeError("xrandr no muestra ninguna pantalla encendida")
        return activas[0]

    def libre(self, pedida=None):
        """Una salida sin nada enchufado y sin usar: ahí se pone la pantalla nueva."""
        for nombre, enchufada, geo, _ in self.salidas:
            if pedida and nombre != pedida:
                continue
            if pedida or (not enchufada and geo is None):
                return nombre
        raise RuntimeError(
            "no hay una salida de video libre para la pantalla nueva"
            + (f" (no existe «{pedida}»)" if pedida else "; con --espejo se repite la pantalla principal")
        )

    def geometria(self, nombre):
        for n, _, geo, _ in self.salidas:
            if n == nombre:
                return geo
        return None


def quitar_las_que_quedaron():
    """Apaga las pantallas agregadas por este programa que hayan quedado puestas (si lo mataron)."""
    texto = correr("xrandr", "--query")
    salida, quitadas = None, 0
    for linea in texto.splitlines():
        m = re.match(r"^(\S+) (connected|disconnected)", linea)
        if m:
            salida = m.group(1)
        m = re.match(r"^\s+(\S+_oxido)\s", linea)
        if m and salida:
            correr("xrandr", "--output", salida, "--off", revisar=False)
            correr("xrandr", "--delmode", salida, m.group(1), revisar=False)
            correr("xrandr", "--rmmode", m.group(1), revisar=False)
            decir(f"quitada la pantalla de la salida {salida}")
            quitadas += 1
    if not quitadas:
        decir("no había ninguna pantalla agregada")


class PantallaAgregada:
    """Una pantalla más en el escritorio, sobre una salida sin monitor. Se quita al terminar."""

    LADOS = {"derecha": "--right-of", "izquierda": "--left-of", "arriba": "--above", "abajo": "--below"}

    def __init__(self, ancho, alto, lado, salida=None):
        pantallas = Pantallas()
        self.salida = pantallas.libre(salida)
        self.modo = f"{ancho}x{alto}_oxido"
        principal = pantallas.principal()[0]
        # Los tiempos del modo los calcula `cvt`, como para un monitor de verdad.
        linea = [l for l in correr("cvt", str(ancho), str(alto), "60").splitlines() if l.startswith("Modeline")]
        if not linea:
            raise RuntimeError("cvt no entregó los tiempos del modo")
        tiempos = linea[0].split()[2:]
        correr("xrandr", "--newmode", self.modo, *tiempos, revisar=False)  # si ya existe, sirve igual
        correr("xrandr", "--addmode", self.salida, self.modo, revisar=False)
        self.puesta = False
        correr("xrandr", "--output", self.salida, "--mode", self.modo, self.LADOS[lado], principal)
        self.puesta = True
        time.sleep(0.5)
        geo = Pantallas().geometria(self.salida)
        if not geo or geo[:2] != (ancho, alto):
            self.quitar()
            raise RuntimeError(f"la salida {self.salida} no quedó en {ancho}×{alto}")
        self.geometria = geo
        decir(f"pantalla agregada en la salida {self.salida}: {ancho}×{alto}, {lado} de {principal}")

    def quitar(self):
        if self.puesta:
            correr("xrandr", "--output", self.salida, "--off", revisar=False)
            self.puesta = False
        correr("xrandr", "--delmode", self.salida, self.modo, revisar=False)
        correr("xrandr", "--rmmode", self.modo, revisar=False)


# ---------- El camino a la tablet (adb) ----------


def buscar_tablet(pedida=None):
    """El nombre con que `adb` ve a la tablet con Óxido OS."""
    equipos = []
    for linea in correr("adb", "devices").splitlines()[1:]:
        partes = linea.split()
        if len(partes) >= 2 and partes[1] == "device":
            equipos.append(partes[0])
    if pedida:
        if pedida not in equipos:
            raise RuntimeError(f"adb no ve el equipo «{pedida}»")
        return pedida
    propios = [e for e in equipos if e.startswith("oxido-")]
    if not propios:
        raise RuntimeError("adb no ve ninguna tablet con Óxido OS (¿cable puesto, puerto de diagnóstico abierto?)")
    return propios[0]


def abrir_servicio(serie, servicio):
    """Abre con la tablet un servicio del puerto de diagnóstico, a través del servidor de adb."""
    s = socket.create_connection(("127.0.0.1", 5037))
    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

    def pedir(texto):
        s.sendall(f"{len(texto):04x}{texto}".encode())
        estado = leer_justo(s, 4)
        if estado != b"OKAY":
            largo = int(leer_justo(s, 4), 16) if estado == b"FAIL" else 0
            motivo = leer_justo(s, largo).decode(errors="replace") if largo else "sin respuesta"
            raise RuntimeError(f"adb no aceptó «{texto}»: {motivo}")

    try:
        pedir(f"host:transport:{serie}")
        pedir(servicio)
    except Exception:
        s.close()
        raise
    return s


def abrir_canal(serie, ancho, alto):
    """Abre con la tablet el canal de la segunda pantalla."""
    try:
        return abrir_servicio(serie, f"pantalla:{ancho}x{alto}")
    except RuntimeError:
        raise RuntimeError(
            "la tablet no abrió la segunda pantalla: puede estar bloqueada con PIN, o tener un Óxido OS anterior a esta función"
        ) from None


def leer_justo(s, n):
    datos = b""
    while len(datos) < n:
        trozo = s.recv(n - len(datos))
        if not trozo:
            raise ConnectionError("se cortó la conexión con la tablet")
        datos += trozo
    return datos


def trama(tipo, datos=b""):
    return tipo + struct.pack("<I", len(datos)) + datos


# ---------- La captura (ffmpeg) ----------


def orden_de_ffmpeg(geo, tamano, cuadros, codificador, megabits):
    ancho, alto, x, y = geo
    entrada = [
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-nostdin",
        "-probesize", "32", "-analyzeduration", "0", "-fflags", "nobuffer",
        "-f", "x11grab", "-framerate", str(cuadros), "-draw_mouse", "1",
        "-video_size", f"{ancho}x{alto}", "-i", f"{os.environ.get('DISPLAY', ':0')}+{x},{y}",
    ]
    filtros = []
    if (ancho, alto) != tamano:
        filtros.append(f"scale={tamano[0]}:{tamano[1]}")
    clave = str(cuadros * 5)  # una imagen completa cada cinco segundos
    tope = ["-maxrate", f"{megabits}M", "-bufsize", f"{max(1, megabits // 4)}M"]
    if codificador == "x264":
        # Sin imágenes que dependan de las siguientes y sin juntar imágenes antes de comprimir:
        # cada una sale apenas se captura.
        salida = ["-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-pix_fmt", "yuv420p", "-crf", "21", *tope, "-g", clave]
        if os.environ.get("OXIDO_X264"):  # para experimentar: opciones de x264 separadas por dos puntos
            salida += ["-x264-params", os.environ["OXIDO_X264"]]
    elif codificador == "vaapi":
        # El compresor de la tarjeta de video (Intel, AMD): casi no gasta procesador.
        filtros += ["format=nv12", "hwupload"]
        entrada = entrada[:5] + ["-vaapi_device", tarjeta_vaapi()] + entrada[5:]
        salida = ["-c:v", "h264_vaapi", "-bf", "0", "-g", clave, "-qp", "23"]
    else:
        raise RuntimeError(f"codificador desconocido: {codificador}")
    if filtros:
        salida = ["-vf", ",".join(filtros)] + salida
    # FLV: cada imagen viaja con su largo delante, así se sabe dónde termina sin esperar la siguiente.
    return entrada + salida + ["-f", "flv", "-flvflags", "no_duration_filesize", "-flush_packets", "1", "pipe:1"]


def tarjeta_vaapi():
    """La tarjeta de video que sabe comprimir H.264 (se prueba cada una con una imagen)."""
    import glob

    candidatas = [os.environ["OXIDO_VAAPI"]] if os.environ.get("OXIDO_VAAPI") else sorted(glob.glob("/dev/dri/renderD*"))
    for tarjeta in candidatas:
        prueba = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-nostdin", "-vaapi_device", tarjeta, "-f", "lavfi", "-i", "color=size=320x240:rate=30",
                  "-frames:v", "2", "-vf", "format=nv12,hwupload", "-c:v", "h264_vaapi", "-bf", "0", "-qp", "23", "-f", "null", "-"]
        if subprocess.run(prueba, capture_output=True).returncode == 0:
            return tarjeta
    raise RuntimeError("ninguna tarjeta de video de este computador comprime H.264 por VAAPI: usa --codificador x264")


MARCA = b"\x00\x00\x00\x01"


def imagenes_de_flv(tubo):
    """Va entregando (es_clave, imagen H.264 con separadores) de lo que escribe ffmpeg."""

    def leer(n):
        datos = b""
        while len(datos) < n:
            trozo = tubo.read(n - len(datos))
            if not trozo:
                raise EOFError
            datos += trozo
        return datos

    generales = b""
    largo_de_trozo = 4
    try:
        leer(9 + 4)  # la cabecera del archivo
        while True:
            cabecera = leer(11)
            tipo, largo = cabecera[0], int.from_bytes(cabecera[1:4], "big")
            cuerpo = leer(largo)
            leer(4)
            if tipo != 9 or largo < 5 or cuerpo[0] & 0x0F != 7:
                continue  # solo interesa el video H.264
            clave = cuerpo[0] >> 4 == 1
            if cuerpo[1] == 0:
                # Los datos generales (SPS y PPS): van delante de cada imagen completa.
                d = cuerpo[5:]
                largo_de_trozo = (d[4] & 3) + 1
                generales, pos = b"", 6
                for _ in range(d[5] & 0x1F):
                    n = int.from_bytes(d[pos:pos + 2], "big")
                    generales += MARCA + d[pos + 2:pos + 2 + n]
                    pos += 2 + n
                cuantos = d[pos]
                pos += 1
                for _ in range(cuantos):
                    n = int.from_bytes(d[pos:pos + 2], "big")
                    generales += MARCA + d[pos + 2:pos + 2 + n]
                    pos += 2 + n
            elif cuerpo[1] == 1:
                d, pos, imagen = cuerpo[5:], 0, bytearray(generales if clave else b"")
                while pos + largo_de_trozo <= len(d):
                    n = int.from_bytes(d[pos:pos + largo_de_trozo], "big")
                    pos += largo_de_trozo
                    imagen += MARCA + d[pos:pos + n]
                    pos += n
                yield clave, bytes(imagen)
    except EOFError:
        return


# ---------- Los toques (XTest) ----------


class SalidaX:
    """El puntero del servidor X, movido con XTEST (como lo haría un ratón)."""

    def __init__(self):
        from Xlib import X, display
        from Xlib.ext import xtest

        self.X, self.xtest = X, xtest
        self.d = display.Display()
        if not self.d.query_extension("XTEST"):
            raise RuntimeError("el servidor X no ofrece XTEST")

    def mover(self, x, y):
        self.xtest.fake_input(self.d, self.X.MotionNotify, x=int(x), y=int(y))

    def boton(self, cual, apretar):
        self.xtest.fake_input(self.d, self.X.ButtonPress if apretar else self.X.ButtonRelease, cual)

    def listo(self):
        self.d.flush()


class Puntero:
    """Convierte los dedos sobre la tablet en puntero: un dedo es el botón izquierdo (se
    aprieta recién cuando se sabe que no viene un segundo dedo), dos dedos desplazan, y un
    toque corto con dos dedos es el botón derecho."""

    ESPERA = 0.09  # cuánto se espera un segundo dedo antes de apretar el botón
    PASO = 28  # puntos de pantalla por cada paso de la rueda

    def __init__(self, geo, salida, reloj=time.monotonic):
        self.salida, self.reloj = salida, reloj
        self.ancho, self.alto, self.x0, self.y0 = geo
        self.dedos = {}  # número → (x, y) en la pantalla
        self.estado = "nada"  # nada | espera | arrastre | dos
        self.desde = 0.0
        self.resto = [0.0, 0.0]
        self.desplazo = False

    def _clic(self, cual):
        self.salida.boton(cual, True)
        self.salida.boton(cual, False)

    def dedo(self, numero, fase, x, y):
        px = self.x0 + x * (self.ancho - 1) / 65535
        py = self.y0 + y * (self.alto - 1) / 65535
        ahora = self.reloj()
        if fase == 0:
            self.dedos[numero] = (px, py)
            if len(self.dedos) == 1:
                self.salida.mover(px, py)
                self.estado, self.desde = "espera", ahora
            elif len(self.dedos) == 2:
                if self.estado == "arrastre":
                    self.salida.boton(1, False)
                self.estado, self.desde, self.resto, self.desplazo = "dos", ahora, [0.0, 0.0], False
        elif fase == 1 and numero in self.dedos:
            antes = self.dedos[numero]
            self.dedos[numero] = (px, py)
            if self.estado == "espera":
                self.salida.boton(1, True)
                self.estado = "arrastre"
            if self.estado == "arrastre":
                self.salida.mover(px, py)
            elif self.estado == "dos":
                # Los dos dedos van juntos: cada uno aporta la mitad. El contenido sigue al dedo.
                self.resto[0] += (px - antes[0]) / 2
                self.resto[1] += (py - antes[1]) / 2
                for eje, (menos, mas) in enumerate(((7, 6), (5, 4))):
                    while abs(self.resto[eje]) >= self.PASO:
                        self._clic(mas if self.resto[eje] > 0 else menos)
                        self.resto[eje] -= self.PASO if self.resto[eje] > 0 else -self.PASO
                        self.desplazo = True
        elif fase == 2 and numero in self.dedos:
            del self.dedos[numero]
            if self.estado == "espera":
                self._clic(1)  # un toque
                self.estado = "nada"
            elif self.estado == "arrastre":
                self.salida.mover(px, py)
                self.salida.boton(1, False)
                self.estado = "nada"
            elif self.estado == "dos" and not self.dedos:
                if not self.desplazo and ahora - self.desde < 0.35:
                    self._clic(3)
                self.estado = "nada"
        self.salida.listo()

    def paso_del_tiempo(self):
        """El dedo lleva un rato apoyado y no llegó otro: es el botón izquierdo."""
        if self.estado == "espera" and self.reloj() - self.desde > self.ESPERA:
            self.salida.boton(1, True)
            self.estado = "arrastre"
            self.salida.listo()

    def soltar(self):
        if self.estado == "arrastre":
            self.salida.boton(1, False)
            self.salida.listo()
        self.estado = "nada"
        self.dedos.clear()


# ---------- Todo junto ----------


class Transmision:
    # Cuántas imágenes pueden ir en camino (enviadas y todavía no mostradas). Si la tablet va
    # atrasada, se deja de sacar imágenes de ffmpeg, que entonces deja de capturar: salen menos
    # imágenes por segundo, pero lo que se ve nunca es viejo.
    EN_CAMINO = 3

    def __init__(self, canal, puntero, medir):
        self.en_camino = collections.deque()
        self.hay_lugar = threading.Condition()
        self.canal = canal
        self.puntero = puntero
        self.medir = medir
        self.candado = threading.Lock()
        self.ultimo_envio = 0.0
        self.fin = threading.Event()
        self.motivo = ""
        self.enviadas = self.mostradas = self.bytes = 0
        self.atrasos = []
        self.atraso_ms = 0

    def terminar(self, motivo):
        if not self.fin.is_set():
            self.motivo = motivo
            self.fin.set()

    def enviar(self, datos):
        with self.candado:
            self.canal.sendall(datos)
            self.ultimo_envio = time.monotonic()

    def enviar_video(self, ffmpeg):
        try:
            for _, imagen in imagenes_de_flv(ffmpeg.stdout):
                if self.fin.is_set():
                    return
                with self.hay_lugar:
                    if len(self.en_camino) >= self.EN_CAMINO and not self.hay_lugar.wait_for(lambda: len(self.en_camino) < self.EN_CAMINO or self.fin.is_set(), 0.5):
                        self.en_camino.clear()  # la tablet no confirma nada: se sigue igual
                    marca = time.monotonic_ns() // 1000
                    self.en_camino.append(marca)
                self.enviar(trama(b"V", struct.pack("<q", marca) + imagen))
                self.enviadas += 1
                self.bytes += len(imagen)
            self.terminar("ffmpeg dejó de capturar")
        except OSError as e:
            self.terminar(f"se cortó la conexión con la tablet ({e})")

    def pasos(self):
        """Si no hay video saliendo, igual se le da a la tablet la ocasión de mandar los toques."""
        ultimo_informe = time.monotonic()
        try:
            while not self.fin.wait(0.008):
                ahora = time.monotonic()
                if ahora - ultimo_informe >= 1.0:
                    ultimo_informe = ahora
                    self.informar()
                    self.enviar(trama(b"P", struct.pack("<I", self.atraso_ms)))
                elif ahora - self.ultimo_envio >= 0.008:
                    self.enviar(trama(b"P"))
        except OSError as e:
            self.terminar(f"se cortó la conexión con la tablet ({e})")

    def informar(self):
        if self.atrasos:
            self.atrasos.sort()
            self.atraso_ms = int(self.atrasos[len(self.atrasos) // 2])
            peor = int(self.atrasos[-1])
        else:
            peor = 0
        if self.medir:
            decir(f"{self.enviadas} enviadas/s · {self.mostradas} mostradas/s · {self.bytes * 8 / 1e6:.1f} Mbit/s · atraso {self.atraso_ms} ms (peor {peor})")
        self.enviadas = self.mostradas = self.bytes = 0
        self.atrasos = []

    def recibir(self):
        """Lo que dice la tablet: su saludo, los toques, las imágenes que mostró, su despedida."""
        a_medias = b""
        try:
            while not self.fin.is_set():
                listo, _, _ = select.select([self.canal], [], [], 0.02)
                if self.puntero:
                    self.puntero.paso_del_tiempo()
                if not listo:
                    continue
                trozo = self.canal.recv(65536)
                if not trozo:
                    self.terminar("la tablet cerró la transmisión")
                    return
                a_medias += trozo
                while len(a_medias) >= 5:
                    largo = struct.unpack_from("<I", a_medias, 1)[0]
                    if len(a_medias) < 5 + largo:
                        break
                    tipo, cuerpo, a_medias = a_medias[:1], a_medias[5:5 + largo], a_medias[5 + largo:]
                    if tipo == b"T" and len(cuerpo) == 6 and self.puntero:
                        self.puntero.dedo(cuerpo[0], cuerpo[1], *struct.unpack_from("<HH", cuerpo, 2))
                    elif tipo == b"M" and len(cuerpo) == 8:
                        marca = struct.unpack("<q", cuerpo)[0]
                        self.mostradas += 1
                        self.atrasos.append((time.monotonic_ns() // 1000 - marca) / 1000)
                        # Mostrada esa, las anteriores ya no están en camino (se mostraron o se saltaron).
                        with self.hay_lugar:
                            while self.en_camino and self.en_camino[0] <= marca:
                                self.en_camino.popleft()
                            self.hay_lugar.notify_all()
                    elif tipo == b"H":
                        decir("la tablet contestó:", cuerpo.decode(errors="replace"))
                    elif tipo == b"F":
                        self.terminar("se cerró en la tablet")
                        return
        except OSError as e:
            self.terminar(f"se cortó la conexión con la tablet ({e})")


def transmitir(o, ancho, alto, lado):
    """Una transmisión entera: pone la pantalla, transmite hasta que alguien termine y la quita.
    Devuelve None si alcanzó a empezar, o el motivo por el que no se pudo."""
    agregada = ffmpeg = canal = puntero = None
    motivo = None
    try:
        serie = buscar_tablet(o.equipo)
        if o.espejo:
            geo = Pantallas().principal()[2]
            # La imagen conserva la forma de la pantalla que se repite, dentro de las medidas pedidas.
            escala = min(ancho / geo[0], alto / geo[1])
            ancho, alto = int(geo[0] * escala) & ~1, int(geo[1] * escala) & ~1
        else:
            agregada = PantallaAgregada(ancho, alto, lado, o.salida)
            geo = agregada.geometria
        if not o.sin_toques:
            try:
                puntero = Puntero(geo, SalidaX())
            except Exception as e:  # sin python3-xlib, o sin XTEST: se sigue sin toques
                decir(f"los toques no van a mover el puntero ({e}); para eso hace falta python3-xlib")
        codificador = o.codificador
        if codificador == "auto":
            try:
                tarjeta_vaapi()
                codificador = "vaapi"
            except RuntimeError:
                codificador = "x264"
        canal = abrir_canal(serie, ancho, alto)
        ffmpeg = subprocess.Popen(orden_de_ffmpeg(geo, (ancho, alto), o.cuadros, codificador, o.megabits), stdout=subprocess.PIPE)
        try:
            # Un tubo chico: si la tablet va atrasada, ffmpeg se detiene en vez de juntar imágenes viejas.
            fcntl.fcntl(ffmpeg.stdout, 1031, 4096)  # F_SETPIPE_SZ
        except OSError:
            pass
        t = Transmision(canal, puntero, o.medir)
        for trabajo in (lambda: t.enviar_video(ffmpeg), t.pasos, t.recibir):
            threading.Thread(target=trabajo, daemon=True).start()
        decir(f"transmitiendo a {serie} ({ancho}×{alto}, {o.cuadros} imágenes por segundo, comprimidas con {codificador}).")
        t.fin.wait(o.segundos)
        decir(t.motivo or "tiempo cumplido")
        t.terminar("fin")
    except (RuntimeError, OSError) as e:
        decir(e)
        motivo = str(e)
    finally:
        # Lo que sigue deja el escritorio como estaba: que un Ctrl+C no lo corte a medias.
        anterior = signal.signal(signal.SIGINT, signal.SIG_IGN)
        if puntero:
            puntero.soltar()
        if ffmpeg:
            ffmpeg.terminate()
            try:
                ffmpeg.wait(2)
            except subprocess.TimeoutExpired:
                ffmpeg.kill()
        if canal:
            try:
                canal.settimeout(1)
                canal.sendall(trama(b"F"))
            except OSError:
                pass
            canal.close()
        if agregada:
            agregada.quitar()
            decir("pantalla quitada")
        signal.signal(signal.SIGINT, anterior)
    return motivo


# ---------- Atento a la tablet: la transmisión empieza cuando allá abren la app ----------


def medidas(texto):
    """«1280x800» → (1280, 800), con medidas pares; None si no se entiende o no son razonables."""
    try:
        ancho, alto = (int(v) for v in texto.lower().split("x"))
    except (ValueError, AttributeError):
        return None
    if not (64 <= ancho <= 4096 and 64 <= alto <= 4096):
        return None
    return ancho & ~1, alto & ~1


def leer_pedido(texto, o):
    """Lo que pide la tablet (`tamano=1280x800 lado=derecha`), completado con lo de la línea de órdenes."""
    opciones = dict(par.split("=", 1) for par in texto.split() if "=" in par)
    ancho, alto = medidas(opciones.get("tamano")) or medidas("1920x1200" if o.nitida else o.tamano) or (1280, 800)
    lado = opciones.get("lado") if opciones.get("lado") in PantallaAgregada.LADOS else o.lado
    return ancho, alto, lado


def archivo_de_turno():
    return os.path.join(os.environ.get("XDG_RUNTIME_DIR") or "/tmp", "oxido-segunda-pantalla.turno")


def atender(o):
    """Se queda esperando a que en la tablet abran la app «Segunda pantalla», y entonces transmite.
    Vuelve a esperar cuando la transmisión termina. Sigue ahí si la tablet se desenchufa o se reinicia."""
    # Uno solo a la vez: dos se pelearían por la misma salida de video.
    turno = open(archivo_de_turno(), "a+")
    try:
        fcntl.flock(turno, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        decir("ya hay un programa atento a la tablet en esta sesión")
        return 0
    turno.seek(0)
    turno.truncate()
    turno.write(str(os.getpid()))
    turno.flush()
    decir("atento: cuando en la tablet abran «Segunda pantalla», empieza la transmisión. Ctrl+C para terminar.")
    error = avisado = None
    while True:
        try:
            serie = buscar_tablet(o.equipo)
            canal = abrir_servicio(serie, "pantalla:espera")
        except (RuntimeError, OSError) as e:
            if str(e) != avisado:
                avisado = str(e)
                decir(f"esperando a la tablet ({e})")
            time.sleep(3)
            continue
        avisado = None
        decir(f"{serie}: a la espera de que pidan la pantalla")
        pedido, a_medias = None, b""
        try:
            if error:
                # Lo que salió mal la vez anterior: la app de la tablet lo muestra.
                canal.sendall(trama(b"E", error.encode()[:300]))
                error = None
            while pedido is None:
                canal.sendall(trama(b"P"))  # la ocasión de la tablet para hablar
                listo, _, _ = select.select([canal], [], [], 0.25)
                if not listo:
                    continue
                trozo = canal.recv(4096)
                if not trozo:
                    raise ConnectionError("la tablet cerró el canal")
                a_medias += trozo
                while len(a_medias) >= 5:
                    largo = struct.unpack_from("<I", a_medias, 1)[0]
                    if len(a_medias) < 5 + largo:
                        break
                    tipo, cuerpo, a_medias = a_medias[:1], a_medias[5:5 + largo], a_medias[5 + largo:]
                    if tipo == b"Q":
                        pedido = cuerpo.decode(errors="replace")
        except OSError:
            canal.close()
            time.sleep(1)
            continue
        canal.close()
        ancho, alto, lado = leer_pedido(pedido, o)
        decir(f"la tablet pide ser pantalla: {ancho}×{alto}, {lado} de la principal")
        error = transmitir(o, ancho, alto, lado)


def archivo_de_inicio():
    carpeta = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
    return os.path.join(carpeta, "autostart", "oxido-segunda-pantalla.desktop")


def instalar():
    """Deja el programa atento en cada inicio de sesión, y lo echa a andar ahora."""
    programa = os.path.abspath(__file__)
    archivo = archivo_de_inicio()
    os.makedirs(os.path.dirname(archivo), exist_ok=True)
    with open(archivo, "w") as f:
        f.write(
            "[Desktop Entry]\n"
            "Type=Application\n"
            "Name=Óxido OS: segunda pantalla\n"
            "Comment=Atiende a la tablet con Óxido OS cuando pide ser otro monitor de este computador\n"
            f'Exec=python3 "{programa}" --esperar\n'
            "Terminal=false\n"
            "NoDisplay=true\n"
            "X-GNOME-Autostart-enabled=true\n"
        )
    decir(f"instalado: parte solo en cada inicio de sesión ({archivo})")
    subprocess.Popen([sys.executable, programa, "--esperar"], start_new_session=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    decir("y quedó corriendo desde ahora. En la tablet: abrir la app «Segunda pantalla».")
    return 0


def desinstalar():
    """Quita el inicio automático y detiene el programa atento, si está corriendo."""
    try:
        os.remove(archivo_de_inicio())
        decir("ya no parte solo al iniciar sesión")
    except FileNotFoundError:
        decir("no estaba instalado")
    try:
        with open(archivo_de_turno()) as f:
            pid = int(f.read().strip())
        with open(f"/proc/{pid}/cmdline", "rb") as f:
            es_este = b"segunda_pantalla" in f.read()
        if es_este:
            os.kill(pid, signal.SIGTERM)
            decir("detenido el que estaba corriendo")
    except (OSError, ValueError):
        pass
    return 0


def principal():
    p = argparse.ArgumentParser(description="La tablet con Óxido OS como otro monitor de este computador, por USB.")
    p.add_argument("--tamano", default="1280x800", help="medidas de la pantalla nueva (1280x800)")
    p.add_argument("--nitida", action="store_true", help="1920x1200: un punto del PC por cada punto de la tablet")
    p.add_argument("--lado", default="derecha", choices=list(PantallaAgregada.LADOS), help="dónde queda respecto de la pantalla principal")
    p.add_argument("--salida", help="la salida de video donde poner la pantalla nueva (por omisión, la primera libre)")
    p.add_argument("--espejo", action="store_true", help="no agregar una pantalla: repetir la principal")
    p.add_argument("--cuadros", type=int, default=60, help="imágenes por segundo (60)")
    p.add_argument("--megabits", type=int, default=16, help="tope de datos por segundo, con x264 (16)")
    p.add_argument("--codificador", default="auto", choices=["auto", "x264", "vaapi"],
                   help="con qué se comprime: vaapi (la tarjeta de video: gasta la mitad de procesador), x264 (el procesador) o auto (vaapi si funciona)")
    p.add_argument("--equipo", help="el nombre de la tablet en `adb devices` (por omisión, la que empiece con oxido-)")
    p.add_argument("--sin-toques", action="store_true", help="los toques en la tablet no mueven el puntero")
    p.add_argument("--medir", action="store_true", help="decir cada segundo cuántas imágenes van y con qué atraso")
    p.add_argument("--segundos", type=float, help="terminar solo después de este tiempo (para pruebas)")
    p.add_argument("--quitar", action="store_true", help="solo quitar la pantalla agregada, si quedó puesta de una vez anterior")
    p.add_argument("--esperar", action="store_true",
                   help="quedarse atento: la transmisión empieza cuando en la tablet abren la app «Segunda pantalla» (el tamaño y el lado los dice la app)")
    p.add_argument("--instalar", action="store_true", help="dejar --esperar corriendo en cada inicio de sesión, y desde ahora")
    p.add_argument("--desinstalar", action="store_true", help="quitar lo que hizo --instalar")
    o = p.parse_args()
    if o.quitar:
        quitar_las_que_quedaron()
        return 0
    if o.desinstalar:
        return desinstalar()

    if os.environ.get("XDG_SESSION_TYPE") == "wayland" or not os.environ.get("DISPLAY"):
        sys.exit("segunda pantalla: hace falta una sesión X11 (con Wayland todavía no funciona)")
    for programa in ("xrandr", "cvt", "ffmpeg", "adb"):
        if not shutil.which(programa):
            sys.exit(f"segunda pantalla: falta el programa «{programa}»")
    if o.instalar:
        return instalar()
    tamano = medidas("1920x1200" if o.nitida else o.tamano)
    if not tamano:
        sys.exit("segunda pantalla: --tamano se escribe como 1280x800")
    # Si lo terminan desde fuera (al cerrar la sesión, por ejemplo), igual quita la pantalla.
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
    try:
        if o.esperar:
            return atender(o)
        return 1 if transmitir(o, tamano[0], tamano[1], o.lado) else 0
    except KeyboardInterrupt:
        decir("terminado aquí")
        return 0


# ---------- Autoprueba (sin tablet, sin pantalla): scripts/segunda_pantalla.py autoprueba ----------


def autoprueba():
    import io

    # Un FLV armado a mano: datos generales (SPS y PPS), una imagen completa y una que no.
    def etiqueta(cuerpo):
        return b"\x09" + len(cuerpo).to_bytes(3, "big") + bytes(7) + cuerpo + bytes(4)

    sps, pps = b"\x67\x42\x00\x1f", b"\x68\xce\x3c\x80"
    generales = b"\x17\x00\x00\x00\x00" + b"\x01\x42\x00\x1f\xff\xe1" + len(sps).to_bytes(2, "big") + sps + b"\x01" + len(pps).to_bytes(2, "big") + pps
    trozo = lambda d: len(d).to_bytes(4, "big") + d
    completa = b"\x17\x01\x00\x00\x00" + trozo(b"\x65\xaa") + trozo(b"\x65\xbb")
    otra = b"\x27\x01\x00\x00\x00" + trozo(b"\x41\xcc")
    sonido = b"\x08" + (3).to_bytes(3, "big") + bytes(7) + b"abc" + bytes(4)
    flv = b"FLV\x01\x01\x00\x00\x00\x09" + bytes(4) + etiqueta(generales) + sonido + etiqueta(completa) + etiqueta(otra)

    class DeAPoco(io.BytesIO):  # como un tubo: entrega menos de lo que se le pide
        def read(self, n=-1):
            return super().read(min(n, 5))

    imagenes = list(imagenes_de_flv(DeAPoco(flv)))
    M = MARCA
    assert imagenes == [(True, M + sps + M + pps + M + b"\x65\xaa" + M + b"\x65\xbb"), (False, M + b"\x41\xcc")], imagenes
    assert list(imagenes_de_flv(io.BytesIO(flv[:40]))) == [], "un archivo cortado no falla"
    assert trama(b"V", b"abc") == b"V\x03\x00\x00\x00abc"

    # El puntero, con un servidor X de mentira y un reloj que se mueve a mano.
    class Anota:
        def __init__(self):
            self.hecho = []

        def mover(self, x, y):
            self.hecho.append(("mover", round(x), round(y)))

        def boton(self, cual, apretar):
            self.hecho.append(("aprieta" if apretar else "suelta", cual))

        def listo(self):
            pass

    hora = [100.0]
    x, p = Anota(), None
    p = Puntero((1280, 800, 1920, 0), x, reloj=lambda: hora[0])
    centro, esquina = 32768, 65535
    # Un toque corto: el puntero va al lugar y hace clic al levantar el dedo.
    p.dedo(0, 0, centro, centro)
    p.dedo(0, 2, centro, centro)
    assert x.hecho == [("mover", 2560, 400), ("aprieta", 1), ("suelta", 1)], x.hecho
    # Arrastrar: el botón se aprieta al moverse (o al pasar un rato) y se suelta al final.
    x.hecho.clear()
    p.dedo(0, 0, 0, 0)
    hora[0] += 0.2
    p.paso_del_tiempo()
    p.dedo(0, 1, esquina, esquina)
    p.dedo(0, 2, esquina, esquina)
    assert x.hecho == [("mover", 1920, 0), ("aprieta", 1), ("mover", 3199, 799), ("mover", 3199, 799), ("suelta", 1)], x.hecho
    # Dos dedos que suben: la rueda baja el contenido (botón 5), sin ningún clic.
    x.hecho.clear()
    p.dedo(0, 0, centro, centro)
    p.dedo(1, 0, centro + 3000, centro)
    for paso in range(1, 6):
        p.dedo(0, 1, centro, centro - paso * 2000)
        p.dedo(1, 1, centro + 3000, centro - paso * 2000)
    p.dedo(0, 2, centro, centro - 10000)
    p.dedo(1, 2, centro + 3000, centro - 10000)
    ruedas = [h for h in x.hecho if h[0] == "aprieta"]
    assert ruedas and all(h == ("aprieta", 5) for h in ruedas), x.hecho
    assert len(ruedas) == int(10000 * 799 / 65535 / Puntero.PASO), ruedas
    # Un toque corto con dos dedos: el botón derecho.
    x.hecho.clear()
    p.dedo(0, 0, centro, centro)
    p.dedo(1, 0, centro + 3000, centro)
    hora[0] += 0.1
    p.dedo(1, 2, centro + 3000, centro)
    p.dedo(0, 2, centro, centro)
    assert x.hecho == [("mover", 2560, 400), ("aprieta", 3), ("suelta", 3)], x.hecho
    # Si la transmisión se corta en pleno arrastre, el botón no queda apretado.
    x.hecho.clear()
    p.dedo(0, 0, centro, centro)
    p.dedo(0, 1, centro + 100, centro)
    p.soltar()
    assert x.hecho[-1] == ("suelta", 1) and p.estado == "nada", x.hecho

    # La orden de ffmpeg: captura la zona pedida y la achica solo si hace falta.
    orden = orden_de_ffmpeg((1920, 1080, 0, 0), (1280, 720), 60, "x264", 16)
    assert "scale=1280:720" in orden and "1920x1080" in orden and orden[-1] == "pipe:1", orden
    assert "-vf" not in orden_de_ffmpeg((1280, 800, 1920, 0), (1280, 800), 60, "x264", 16)
    # El pedido de la tablet: lo que dice vale; lo que no dice o dice mal, sale de la línea de órdenes.
    class Opciones:
        nitida, tamano, lado = False, "1280x800", "derecha"

    assert leer_pedido("tamano=1920x1200 lado=izquierda", Opciones) == (1920, 1200, "izquierda")
    assert leer_pedido("", Opciones) == (1280, 800, "derecha")
    assert leer_pedido("tamano=99999x1 lado=adentro otra=cosa suelta", Opciones) == (1280, 800, "derecha")
    assert medidas("1281x801") == (1280, 800) and medidas("axb") is None and medidas(None) is None
    print("segunda_pantalla.py: autoprueba bien")
    return 0


if __name__ == "__main__":
    sys.exit(autoprueba() if sys.argv[1:] == ["autoprueba"] else principal())
