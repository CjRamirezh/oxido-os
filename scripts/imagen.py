#!/usr/bin/env python3
"""Arma la imagen de arranque de Óxido OS para la partición de recuperación de la SM-T510.

La imagen lleva el mismo kernel que ya usa la tablet (se saca del respaldo de su partición
de recuperación) y, como único contenido del disco de inicio, el programa de Óxido OS con
el nombre /init: lo primero y lo único que el kernel pone a correr.

    scripts/imagen.py [--cabecera N] [--disco-max BYTES] <respaldo/recovery.img> <dist/oxido-directo> <dist/oxido-recuperacion.img>

Con --kernel cambia además el kernel por uno recién compilado (el archivo Image del árbol del
kernel). Sin programa, deja el disco de inicio que traía el respaldo: así se rehace la imagen
de la partición «boot», que en la SM-T510 lleva solo el kernel.

    scripts/imagen.py --kernel <arch/arm64/boot/Image> <respaldo/boot.img> <dist/boot-nuevo.img>
    scripts/imagen.py --kernel <Image> <respaldo/recovery.img> <dist/oxido-directo> <dist/oxido-recuperacion.img>

--cabecera y --disco-max vienen del perfil del equipo (equipos/): la versión de cabecera que
se espera encontrar en el respaldo y el disco de inicio más grande que su cargador acepta.
Sin --disco-max, el tope es el tamaño del disco de inicio del propio respaldo.

No escribe nada en la tablet: solo arma el archivo.
"""
import hashlib
import io
import lzma
import struct
import os
import sys

PAGINA_ESPERADA = 2048


def paginas(n, pagina):
    return (n + pagina - 1) // pagina * pagina


def leer_imagen(datos):
    """Separa una imagen de arranque de Android (cabecera versión 1) en sus partes."""
    if datos[:8] != b"ANDROID!":
        raise SystemExit("el respaldo no es una imagen de arranque de Android")
    (kernel_n, kernel_dir, ramdisk_n, ramdisk_dir, segundo_n, segundo_dir, tags_dir, pagina, version, os_version) = struct.unpack("<10I", datos[8:48])
    if version != 1:
        raise SystemExit(f"cabecera versión {version}: este script solo conoce la versión 1 (la de la SM-T510)")
    if segundo_n != 0:
        raise SystemExit("la imagen trae una «segunda etapa»: no se esperaba en esta tablet")
    dtbo_n, dtbo_pos, cabecera_n = struct.unpack("<IQI", datos[1632:1648])
    pos = pagina
    kernel = datos[pos:pos + kernel_n]
    pos += paginas(kernel_n, pagina)
    ramdisk = datos[pos:pos + ramdisk_n]
    pos += paginas(ramdisk_n, pagina) + paginas(segundo_n, pagina)
    dtbo = datos[pos:pos + dtbo_n]
    if dtbo_n and dtbo_pos != pos:
        raise SystemExit("el dtbo de recuperación no está donde dice la cabecera")
    return {
        "cabecera": bytearray(datos[:pagina]),
        "kernel": kernel,
        "ramdisk": ramdisk,
        "dtbo": dtbo,
        "pagina": pagina,
        "cabecera_n": cabecera_n,
    }


def cpio(archivos):
    """Un archivo cpio «newc» (el formato del disco de inicio de Linux) con carpetas y archivos."""
    salida = io.BytesIO()
    inodo = 300000

    def entrada(nombre, modo, contenido=b"", nodo=(0, 0)):
        nonlocal inodo
        inodo += 1
        nombre_b = nombre.encode() + b"\0"
        campos = [inodo, modo, 0, 0, 1, 0, len(contenido), 0, 0, nodo[0], nodo[1], len(nombre_b), 0]
        salida.write(b"070701" + b"".join(b"%08X" % c for c in campos))
        salida.write(nombre_b)
        salida.write(b"\0" * (-salida.tell() % 4))
        salida.write(contenido)
        salida.write(b"\0" * (-salida.tell() % 4))

    for nombre, modo, contenido, *resto in archivos:
        entrada(nombre, modo, contenido, resto[0] if resto else (0, 0))
    entrada("TRAILER!!!", 0)
    salida.write(b"\0" * (-salida.tell() % 512))
    return salida.getvalue()


def disco_de_inicio(programa, extras=()):
    """El disco de inicio (comprimido): carpetas vacías, tres nodos de dispositivo y /init.

    Los nodos hacen falta antes de que /init monte /dev: el kernel le abre /dev/console como
    entrada y salida, y si eso falla, el propio programa necesita /dev/null para no quedarse
    sin ellas (sin una de las dos cosas, terminaría antes de empezar y el kernel entraría en pánico).
    """
    carpeta = 0o040755
    archivo = 0o100755
    caracter = 0o020600
    disco = cpio(
        [
            ("dev", carpeta, b""),
            ("dev/console", caracter, b"", (5, 1)),
            ("dev/null", 0o020666, b"", (1, 3)),
            ("dev/kmsg", caracter, b"", (1, 11)),
            ("proc", carpeta, b""),
            ("sys", carpeta, b""),
            ("tmp", carpeta, b""),
            ("datos", carpeta, b""),
            ("init", archivo, programa),
            *extras,
        ]
    )
    return comprimir(disco)


def comprimir(datos):
    """Comprime con xz, como lo entiende el kernel al arrancar.

    Con gzip el disco de inicio pesaba 19 MB y la tablet no arrancaba: su cargador de arranque
    deja unos 16 MB para el disco de inicio (lo pone en 0x89000000 y lo que sigue queda encima),
    así que llegaba cortado y el kernel se caía al segundo de partir. Con xz pesa 12 MB.
    El kernel solo acepta la comprobación CRC32; el diccionario de 8 MiB es memoria que pide al descomprimir.
    """
    filtros = [{"id": lzma.FILTER_LZMA2, "preset": 9 | lzma.PRESET_EXTREME, "dict_size": 8 << 20}]
    return lzma.compress(datos, format=lzma.FORMAT_XZ, check=lzma.CHECK_CRC32, filters=filtros)


def es_kernel_arm64(datos):
    """¿Es un kernel de Linux para ARM de 64 bits sin comprimir (el archivo Image)? Lleva su marca en el byte 56."""
    return len(datos) > 64 and datos[56:60] == b"ARM\x64"


def armar(respaldo, programa=None, kernel=None):
    """La imagen del respaldo con otro disco de inicio (el programa como /init), otro kernel, o los dos."""
    partes = leer_imagen(respaldo)
    pagina = partes["pagina"]
    ramdisk = disco_de_inicio(programa) if programa is not None else partes["ramdisk"]

    cab = partes["cabecera"]
    kernel, dtbo = (kernel if kernel is not None else partes["kernel"]), partes["dtbo"]
    struct.pack_into("<I", cab, 8, len(kernel))
    struct.pack_into("<I", cab, 16, len(ramdisk))
    dtbo_pos = pagina + paginas(len(kernel), pagina) + paginas(len(ramdisk), pagina)
    struct.pack_into("<IQI", cab, 1632, len(dtbo), dtbo_pos if dtbo else 0, partes["cabecera_n"])
    # Huella de las partes, como la calcula mkbootimg (el cargador de Samsung no la exige, pero así queda bien formada).
    h = hashlib.sha1()
    for parte in (kernel, ramdisk, b""):
        h.update(parte)
        h.update(struct.pack("<I", len(parte)))
    h.update(dtbo)
    h.update(struct.pack("<I", len(dtbo)))
    cab[576:608] = h.digest().ljust(32, b"\0")

    imagen = io.BytesIO()
    for parte in (bytes(cab), kernel, ramdisk, dtbo):
        imagen.write(parte)
        imagen.write(b"\0" * (-imagen.tell() % pagina))
    return imagen.getvalue(), len(ramdisk)


def main():
    if len(sys.argv) >= 4 and sys.argv[1] == "--disco":
        # Solo el disco de inicio (para el emulador): --disco <programa> <salida> [archivo-extra=ruta-dentro …]
        extras = []
        carpetas = set()
        for par in sys.argv[4:]:
            origen, destino = par.split("=", 1)
            partes = destino.strip("/").split("/")
            for i in range(1, len(partes)):
                c = "/".join(partes[:i])
                if c not in carpetas:
                    carpetas.add(c)
                    extras.append((c, 0o040755, b""))
            # Un extra que en el PC es un programa, queda como programa.
            modo = 0o100755 if os.access(origen, os.X_OK) else 0o100644
            extras.append(("/".join(partes), modo, open(origen, "rb").read()))
        datos = disco_de_inicio(open(sys.argv[2], "rb").read(), extras)
        open(sys.argv[3], "wb").write(datos)
        print(f"{sys.argv[3]}: {len(datos)} bytes")
        return
    args = sys.argv[1:]
    cabecera_esperada, disco_max, kernel = None, 0, None
    while args and args[0] in ("--cabecera", "--disco-max", "--kernel"):
        if len(args) < 2:
            raise SystemExit(__doc__)
        if args[0] == "--cabecera":
            cabecera_esperada = int(args[1])
        elif args[0] == "--kernel":
            kernel = open(args[1], "rb").read()
            if not es_kernel_arm64(kernel):
                raise SystemExit(f"{args[1]} no es un kernel de Linux para ARM de 64 bits sin comprimir (el archivo Image)")
        else:
            disco_max = int(args[1])
        args = args[2:]
    # Con kernel nuevo, el programa es opcional: sin él se conserva el disco de inicio del respaldo.
    if len(args) != 3 and not (kernel is not None and len(args) == 2):
        raise SystemExit(__doc__)
    respaldo = open(args[0], "rb").read()
    programa = open(args[1], "rb").read() if len(args) == 3 else None
    salida = args[-1]
    version = struct.unpack("<I", respaldo[40:44])[0] if respaldo[:8] == b"ANDROID!" else None
    if cabecera_esperada is not None and version != cabecera_esperada:
        raise SystemExit(f"el respaldo trae una cabecera versión {version} y el perfil del equipo dice {cabecera_esperada}: ¿es el respaldo de este equipo?")
    if programa is not None and (programa[:4] != b"\x7fELF" or programa[18:20] != b"\xb7\x00"):
        raise SystemExit("el programa no es un ejecutable de 64 bits para ARM (aarch64)")
    imagen, ramdisk_n = armar(respaldo, programa, kernel)
    particion = len(respaldo)
    # El disco de inicio más grande que se sabe que el cargador acepta lo dice el perfil del
    # equipo; si no, es el de la recuperación original. En la SM-T510: 15,2 MB arranca; 19,2 MB no.
    probado = disco_max or len(leer_imagen(respaldo)["ramdisk"])
    if programa is not None and ramdisk_n > probado:
        raise SystemExit(
            f"el disco de inicio pesa {ramdisk_n} bytes y el más grande que se sabe que arranca pesa {probado}: "
            "la tablet quedaría reiniciándose sin parar. Hay que achicar el programa."
        )
    if len(imagen) > particion:
        raise SystemExit(f"la imagen ({len(imagen)} bytes) no cabe en la partición ({particion} bytes): hay que achicar el kernel o el programa")
    # Comprobación: al volver a leer la imagen deben salir el kernel que se quiso poner, el mismo
    # dtbo del respaldo y el disco de inicio que corresponde.
    de_vuelta, original = leer_imagen(imagen), leer_imagen(respaldo)
    assert de_vuelta["kernel"] == (kernel if kernel is not None else original["kernel"]) and de_vuelta["dtbo"] == original["dtbo"]
    if programa is not None:
        assert lzma.decompress(de_vuelta["ramdisk"]).count(programa) == 1
    else:
        assert de_vuelta["ramdisk"] == original["ramdisk"]
    open(salida, "wb").write(imagen)
    print(f"{salida}: {len(imagen)} bytes (disco de inicio {ramdisk_n} bytes; quedan {particion - len(imagen)} libres en la partición)")
    print("sha256:", hashlib.sha256(imagen).hexdigest())


if __name__ == "__main__":
    main()
