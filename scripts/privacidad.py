#!/usr/bin/env python3
"""Busca en el repositorio datos que no deben publicarse: rutas de la carpeta personal de
alguien, correos, direcciones físicas (de Wi-Fi o Bluetooth) y direcciones de red que no sean de
ejemplo. No reemplaza mirar lo que uno sube: avisa de lo más común.

    scripts/privacidad.py              revisa los archivos que sigue git
    scripts/privacidad.py --por-subir  revisa solo lo que está listo para el próximo commit
    scripts/privacidad.py --historial  revisa todo lo que se ha agregado alguna vez, y los mensajes
    scripts/privacidad.py autoprueba   comprueba que el propio revisor distingue lo que debe

Si lo que avisa es un dato de mentira (de una prueba o de un ejemplo), se suma a los permitidos.
"""
import re
import subprocess
import sys

# Archivos que no se miran: listas de versiones (parecen direcciones) y textos de licencias.
FUERA = ("Cargo.lock", "LICENSE-APACHE", "LICENSE-MIT", "kernel/LICENSE", "scripts/privacidad.py")

RUTA = re.compile(r"/home/([A-Za-z0-9._-]+)")
RUTAS_PERMITIDAS = {"usuario", "user", "tablet"}

CORREO = re.compile(r"[A-Za-z0-9._%+-]+@((?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,})\b")
# Dominios reservados para ejemplos, y las direcciones «sin respuesta» de los servicios.
CORREOS_PERMITIDOS = re.compile(r"^(example\.(com|org|net)|ejemplo\.(cl|com|org)|users\.noreply\.github\.com|noreply\.[a-z.]+)$|^noreply@", re.I)

FISICA = re.compile(r"(?<![0-9A-Fa-f:])(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}(?![0-9A-Fa-f:])")
# Las inventadas para las pruebas, y las que por norma no son de ningún aparato.
FISICAS_PERMITIDAS = re.compile(
    r"^(AB:CD:EF:12:34:56|C0:DE:00:00:00:0\d|FF:FF:FF:FF:FF:FF|00:00:00:00:00:00|FE:11:22:33:44:55"
    r"|12:34:56:78:9A:BC|11:22:33:44:55:66|0[0-3]:11:22:33:44:55|02:00:00:00:[0-9A-F:]+)$"
)

RED = re.compile(r"(?<![0-9.])(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?![0-9.])")
# Las privadas, las reservadas para documentación, y tres servidores de nombres públicos.
REDES_PERMITIDAS = re.compile(
    r"^(0\.|10\.|127\.|169\.254\.|172\.(1[6-9]|2\d|3[01])\.|192\.168\.|192\.0\.2\.|198\.51\.100\.|203\.0\.113\."
    r"|22[4-9]\.|23\d\.|255\.)|^(1\.1\.1\.1|8\.8\.8\.8|8\.8\.4\.4|9\.9\.9\.9)$"
)
# Un número de versión de cuatro partes no es una dirección.
PARECE_VERSION = re.compile(r"(versi[oó]n|version|\bv)\s*$", re.I)


def avisos(linea):
    """Lo que hay en una línea que no debería publicarse: pares (qué es, el dato)."""
    hallados = []
    for m in RUTA.finditer(linea):
        if m.group(1) not in RUTAS_PERMITIDAS:
            hallados.append(("ruta de una carpeta personal", m.group(0)))
    for m in CORREO.finditer(linea):
        if not (CORREOS_PERMITIDOS.search(m.group(1)) or CORREOS_PERMITIDOS.search(m.group(0))):
            hallados.append(("correo", m.group(0)))
    for m in FISICA.finditer(linea):
        if not FISICAS_PERMITIDAS.match(m.group(0).upper()):
            hallados.append(("dirección física", m.group(0)))
    for m in RED.finditer(linea):
        if not REDES_PERMITIDAS.match(m.group(0)) and not PARECE_VERSION.search(linea[: m.start()]):
            hallados.append(("dirección de red", m.group(0)))
    return hallados


def git(*partes):
    return subprocess.run(["git", *partes], capture_output=True, text=True, errors="replace", check=True).stdout


def de_los_archivos():
    """(dónde, línea) de cada línea de texto de los archivos que sigue git."""
    for nombre in git("ls-files").splitlines():
        if nombre.endswith(FUERA):
            continue
        try:
            with open(nombre, encoding="utf-8") as archivo:
                for numero, linea in enumerate(archivo, 1):
                    yield f"{nombre}:{numero}", linea.rstrip("\n")
        except (UnicodeDecodeError, OSError):
            continue  # un archivo que no es de texto


def de_un_parche(texto, nombre_del_lugar):
    """(dónde, línea) de cada línea agregada en la salida de `git diff` o `git log -p`."""
    archivo, lugar = "", nombre_del_lugar
    for linea in texto.splitlines():
        if linea.startswith("commit "):
            lugar = linea[7:16]
        elif linea.startswith("+++ "):
            archivo = linea[6:] if linea.startswith("+++ b/") else ""
        elif linea.startswith("+") and archivo and not archivo.endswith(FUERA):
            yield f"{lugar} {archivo}", linea[1:]
        elif linea.startswith("    ") and not archivo:
            yield f"{lugar} (mensaje)", linea.strip()
        if linea.startswith("diff --git"):
            archivo = ""
        if linea.startswith("commit "):
            archivo = ""


def autoprueba():
    malos = [
        "let ruta = \"/home/maria/Documentos\";",
        "escribir a maria@correo.cl si falla",
        "el parlante es 4C:87:5D:01:02:03",
        "el router contestó desde 181.43.20.7",
    ]
    buenos = [
        "cd /home/usuario/oxido-os",
        "Co-Authored-By: Alguien <noreply@anthropic.com>",
        "persona@example.com, 12345+alguien@users.noreply.github.com",
        "\"AB:CD:EF:12:34:56\".parse().unwrap(), ff:ff:ff:ff:ff:ff, 02:00:00:00:01:00",
        "192.168.1.23 con máscara 255.255.255.0, nombres por 9.9.9.9; documentación: 192.0.2.7",
        "funciona desde la versión 4.4.302.1 del kernel; hora 12:34:56",
        "usuario@sm-t510:~$ ayuda",
    ]
    for linea in malos:
        assert avisos(linea), f"debió avisar: {linea}"
    for linea in buenos:
        assert not avisos(linea), f"no debió avisar: {linea} -> {avisos(linea)}"
    print("privacidad: la autoprueba pasa")


def main():
    modo = sys.argv[1] if len(sys.argv) > 1 else ""
    if modo == "autoprueba":
        return autoprueba()
    if modo == "--por-subir":
        lineas, donde = de_un_parche(git("diff", "--cached", "-U0", "--no-color"), "por subir"), "lo que está por subir"
    elif modo == "--historial":
        lineas, donde = de_un_parche(git("log", "--all", "-p", "-U0", "--no-color", "--format=commit %H%n    %an <%ae>%n    %cn <%ce>%n%w(0,4,4)%B"), ""), "el historial"
    elif modo == "":
        lineas, donde = de_los_archivos(), "los archivos del repositorio"
    else:
        sys.exit(__doc__)
    cuantos = 0
    for lugar, linea in lineas:
        for que, dato in avisos(linea):
            print(f"{lugar}: {que}: {dato}")
            cuantos += 1
    if cuantos:
        print(f"\nprivacidad: {cuantos} cosas que revisar en {donde}. Si alguna es un dato de mentira,")
        print("se suma a los permitidos de scripts/privacidad.py.")
        sys.exit(1)
    print(f"privacidad: nada que avisar en {donde}")


if __name__ == "__main__":
    main()
