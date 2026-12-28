#!/usr/bin/env python3
"""Revisa si el kernel de un equipo sirve para Óxido OS, mirando su configuración.

    scripts/kernel.py revisar [archivo]    dice qué tiene y qué le falta
    scripts/kernel.py config  [archivo]    muestra la configuración tal cual (para guardarla)
    scripts/kernel.py comparar <a> <b>     qué cambia en la configuración de b respecto de a
    scripts/kernel.py autoprueba           se revisa a sí mismo con kernels de mentira

El archivo puede ser una imagen de arranque de Android (boot.img, recovery.img), un kernel
suelto (Image, Image.gz) o una configuración (.config, config.gz). Casi todos los kernels de
Android llevan su configuración dentro; de ahí se saca.

Sin archivo, se le pregunta al equipo conectado por adb: con Android o una recuperación, lee
/proc/config.gz; con Óxido OS, lo pide por su puerto de diagnóstico.

El revisor mira lo que el kernel dice ofrecer. Que la pantalla y el táctil funcionen de verdad
se comprueba en el equipo: PORTAR.md cuenta cómo, de menor a mayor riesgo.
"""
import gzip
import io
import re
import struct
import subprocess
import sys
import zlib

# ---------- Sacar la configuración ----------


def kernel_de_imagen(datos):
    """El kernel que va dentro de una imagen de arranque de Android (cualquier versión de cabecera)."""
    version = struct.unpack_from("<I", datos, 40)[0]
    if version >= 3:
        # Desde la versión 3 la cabecera mide 4096 bytes y el tamaño del kernel va primero.
        tamano, pagina = struct.unpack_from("<I", datos, 8)[0], 4096
    else:
        tamano, pagina = struct.unpack_from("<I", datos, 8)[0], struct.unpack_from("<I", datos, 36)[0]
    if tamano == 0 or pagina == 0 or pagina + tamano > len(datos):
        raise SystemExit("la imagen de arranque no trae un kernel entero (¿es una imagen que solo lleva disco de inicio?)")
    return datos[pagina : pagina + tamano], version


def descomprimir(datos):
    """Si viene comprimido con algo que Python trae, lo abre; si no, lo devuelve como está."""
    if datos[:2] == b"\x1f\x8b":
        try:
            return zlib.decompress(datos, 16 + zlib.MAX_WBITS)
        except zlib.error:
            # Un kernel con gzip y cosas pegadas detrás (el árbol de dispositivos): se abre igual.
            return zlib.decompressobj(16 + zlib.MAX_WBITS).decompress(datos)
    if datos[:6] == b"\xfd7zXZ\x00":
        import lzma

        return lzma.decompress(datos)
    if datos[:3] == b"BZh":
        import bz2

        return bz2.decompress(datos)
    return datos


def configuracion_de(datos):
    """De cualquier archivo aceptado saca (texto de la configuración, lo que se supo del kernel)."""
    notas = []
    if datos[:8] == b"ANDROID!":
        datos, version = kernel_de_imagen(datos)
        notas.append(f"imagen de arranque de Android, cabecera versión {version}")
    if datos[:4] in (b"\x02\x21\x4c\x18", b"\x04\x22\x4d\x18"):
        raise SystemExit("el kernel viene comprimido con lz4, que este script no abre: descomprímelo antes (lz4 -d) o saca la configuración del equipo (zcat /proc/config.gz)")
    datos = descomprimir(datos)
    if es_configuracion(datos):
        return datos.decode(errors="replace"), notas
    # Un kernel: «Linux version …» y, entre dos marcas, su configuración comprimida.
    m = re.search(rb"Linux version [^\n\0]{10,200}", datos)
    if m:
        notas.append(m.group(0).decode(errors="replace"))
    a, b = datos.find(b"IKCFG_ST"), datos.find(b"IKCFG_ED")
    if a == -1 or b == -1:
        raise SystemExit(
            "este kernel no lleva su configuración dentro (CONFIG_IKCONFIG apagado) o viene comprimido de otra forma.\n"
            "Sácala del equipo (adb shell zcat /proc/config.gz) o del código fuente (.config)."
        )
    return zlib.decompress(datos[a + 8 : b], 16 + zlib.MAX_WBITS).decode(errors="replace"), notas


def es_configuracion(datos):
    return datos.count(b"\nCONFIG_") > 20 and b"\0" not in datos[:4096]


def del_equipo():
    """La configuración del kernel que está corriendo en el equipo conectado por adb."""

    def adb(*args):
        return subprocess.run(["adb", *args], capture_output=True)

    estado = adb("get-state").stdout.decode().strip()
    if estado not in ("device", "recovery"):
        raise SystemExit("no hay un equipo por adb (ni un archivo que revisar): scripts/kernel.py revisar <boot.img | Image | .config>")
    oxido = adb("shell", "-n", "getprop", "ro.product.name").stdout.decode().strip() == "oxido"
    comprimida = adb("exec-out", *(["ver", "/proc/config.gz"] if oxido else ["cat", "/proc/config.gz"])).stdout
    if comprimida[:2] != b"\x1f\x8b":
        raise SystemExit("el equipo no entrega /proc/config.gz (su kernel no la trae, o hace falta root)")
    version = adb("exec-out", *(["ver", "/proc/version"] if oxido else ["cat", "/proc/version"])).stdout.decode(errors="replace").strip()
    donde = "Óxido OS, por su puerto de diagnóstico" if oxido else ("la recuperación" if estado == "recovery" else "Android")
    return gzip.decompress(comprimida).decode(errors="replace"), [f"leída del equipo conectado ({donde})", version]


def leer(argumentos):
    if not argumentos:
        return del_equipo()
    ruta = argumentos[0]
    datos = sys.stdin.buffer.read() if ruta == "-" else open(ruta, "rb").read()
    return configuracion_de(datos)


# ---------- Qué pide Óxido OS ----------


def opciones(texto):
    """Las opciones encendidas: nombre → «y», «m» o su valor."""
    return {m.group(1): m.group(2) for m in re.finditer(r"^(CONFIG_\w+)=(.*)$", texto, re.M)}


class Pide:
    """Algo que Óxido OS necesita o aprovecha. `caminos` son alternativas: basta que una tenga
    todas sus opciones dentro del kernel."""

    def __init__(self, que, *caminos):
        self.que, self.caminos = que, [c.split() for c in caminos]

    def mirar(self, o):
        """(¿está?, cómo: las opciones que lo dan, o las que faltan, y si alguna va como módulo)"""
        encendida = lambda op: op in o and o[op] not in ("n", "")
        # Primero un camino que esté entero dentro del kernel; si no hay, uno con módulos.
        for camino in self.caminos:
            if all(encendida(op) and o[op] != "m" for op in camino):
                return True, camino, []
        for camino in self.caminos:
            if all(encendida(op) for op in camino):
                return True, camino, [op for op in camino if o[op] == "m"]
        return False, self.caminos[0], []


BASICO = [
    Pide("Procesador de 64 bits (ARM o PC): para esos se compila el programa", "CONFIG_ARM64", "CONFIG_X86_64"),
    Pide("Montar /dev (devtmpfs)", "CONFIG_DEVTMPFS"),
    Pide("/proc y /sys: de ahí lee batería, memoria y qué equipo es", "CONFIG_PROC_FS CONFIG_SYSFS"),
    Pide("/tmp en memoria", "CONFIG_TMPFS"),
    Pide("Panel táctil y botones (evdev)", "CONFIG_INPUT_EVDEV"),
    Pide("Disco de datos en ext4", "CONFIG_EXT4_FS"),
]

PANTALLA = [
    Pide("DRM/KMS, el camino de los kernels actuales", "CONFIG_DRM"),
    Pide("Samsung Exynos: ION + DECON", "CONFIG_ION CONFIG_EXYNOS_DECON_FB", "CONFIG_ION CONFIG_EXYNOS_DPU20", "CONFIG_ION CONFIG_EXYNOS_DPU30"),
    Pide("Framebuffer clásico", "CONFIG_FB"),
]

# Cada forma de usar Óxido OS sin Android y lo que pide además de lo básico y una pantalla.
MODOS = [
    ("Arrancar solo desde un disco de inicio (la imagen de recuperación)", [Pide("Disco de inicio comprimido con xz", "CONFIG_BLK_DEV_INITRD CONFIG_RD_XZ")]),
    (
        "Ser el sistema del equipo (el kernel monta la raíz y corre /init)",
        [
            Pide("ext4 dentro del kernel, no como módulo", "CONFIG_EXT4_FS"),
            Pide("El almacenamiento dentro del kernel", "CONFIG_MMC_BLOCK", "CONFIG_SCSI_UFSHCD CONFIG_BLK_DEV_SD", "CONFIG_BLK_DEV_NVME", "CONFIG_VIRTIO_BLK", "CONFIG_ATA CONFIG_BLK_DEV_SD"),
        ],
    ),
    ("Puerto de diagnóstico por USB (manejarlo con adb)", [Pide("USB como dispositivo, con FunctionFS", "CONFIG_USB_GADGET CONFIG_USB_CONFIGFS CONFIG_USB_CONFIGFS_F_FS")]),
]

CONVIENE = [
    Pide("Monta /dev por su cuenta (si no, la raíz instalada necesita los nodos: los crea scripts/sistema.sh)", "CONFIG_DEVTMPFS_MOUNT"),
    Pide("Nivel de batería", "CONFIG_POWER_SUPPLY"),
    Pide("Brillo de la pantalla", "CONFIG_BACKLIGHT_CLASS_DEVICE"),
    Pide("Pone la hora al arrancar (reloj del equipo)", "CONFIG_RTC_HCTOSYS"),
    Pide("Lleva su configuración dentro, legible en /proc/config.gz", "CONFIG_IKCONFIG CONFIG_IKCONFIG_PROC"),
    Pide("Suspender el equipo (para cuando Óxido OS duerma de verdad)", "CONFIG_SUSPEND"),
    Pide("Sonido: tarjetas y salidas de ALSA", "CONFIG_SND CONFIG_SND_PCM"),
    Pide("Wi-Fi: el del kernel (cfg80211), enchufes de paquetes y red IPv4 (además del controlador del chip)", "CONFIG_CFG80211 CONFIG_PACKET CONFIG_INET"),
    Pide("Cortafuegos: botar lo que llega por la red sin haberlo pedido", "CONFIG_IP_NF_IPTABLES CONFIG_IP_NF_FILTER CONFIG_NF_CONNTRACK_IPV4 CONFIG_NETFILTER_XT_MATCH_STATE", "CONFIG_IP_NF_IPTABLES CONFIG_IP_NF_FILTER CONFIG_NF_CONNTRACK CONFIG_NETFILTER_XT_MATCH_STATE"),
    Pide("Pedirle el firmware de los chips a un programa, si no lo encuentra solo (así se lo entrega Óxido OS)", "CONFIG_FW_LOADER_USER_HELPER_FALLBACK", "CONFIG_FW_LOADER_USER_HELPER"),
]

SEGURIDAD = [
    Pide("Direcciones del kernel al azar en cada arranque", "CONFIG_RANDOMIZE_BASE"),
    Pide("Memoria del kernel protegida contra escritura", "CONFIG_STRICT_KERNEL_RWX", "CONFIG_DEBUG_RODATA"),
    Pide("Protección de pila reforzada", "CONFIG_STACKPROTECTOR_STRONG", "CONFIG_CC_STACKPROTECTOR_STRONG"),
    Pide("Copias entre el kernel y los programas, vigiladas", "CONFIG_HARDENED_USERCOPY"),
    Pide("Aislar programas (seccomp): para sacar del proceso principal lo que lee archivos ajenos", "CONFIG_SECCOMP"),
]

# Series que ya no reciben parches (kernel.org). Para las demás hay que mirar allá: cambia.
SIN_PARCHES = {"4.4": "febrero de 2022", "4.9": "enero de 2023", "4.14": "enero de 2024", "4.19": "diciembre de 2024", "5.4": "diciembre de 2025"}


def informe(texto, notas):
    """El informe en palabras y si el kernel alcanza para correr Óxido OS sin Android."""
    o = opciones(texto)
    lineas = []
    version = next((m.group(1) for n in notas for m in [re.search(r"Linux version (\d+\.\d+)(?:\.\d+)?", n)] if m), None)
    if version is None:
        m = re.search(r"Linux/\w+ (\d+\.\d+)(?:\.\d+)? Kernel Configuration", texto)
        version = m.group(1) if m else None
    lineas.append("Kernel revisado")
    for n in notas:
        lineas.append(f"  {n}")
    dentro, modulos = sum(1 for v in o.values() if v == "y"), sum(1 for v in o.values() if v == "m")
    lineas.append(f"  {len(o)} opciones encendidas: {dentro} dentro del kernel, {modulos} como módulo")
    if version:
        serie = version if not version.startswith(("2.", "3.")) else version.split(".")[0] + ".x"
        if version in SIN_PARCHES:
            lineas.append(f"  Serie {version}: dejó de recibir parches en {SIN_PARCHES[version]}.")
        elif version.startswith(("2.", "3.")) or version in ("4.0", "4.1", "4.2", "4.3"):
            lineas.append(f"  Serie {serie}: hace años que no recibe parches.")
        else:
            lineas.append(f"  Serie {version}: en kernel.org se ve si sigue recibiendo parches.")

    def seccion(titulo, pedidos, falta="✗"):
        lineas.append("")
        lineas.append(titulo)
        todo = True
        for p in pedidos:
            esta, camino, como_modulo = p.mirar(o)
            marca = "✓" if esta else falta
            detalle = " ".join(camino)
            aviso = f" · como módulo: {' '.join(como_modulo)} (hay que cargarlo desde /modulos)" if como_modulo else ""
            lineas.append(f"  {marca} {p.que}  [{detalle}]{aviso}")
            todo = todo and esta
        return todo

    basico = seccion("Lo básico (hace falta todo)", BASICO)
    lineas.append("")
    lineas.append("Pantalla (basta un camino)")
    caminos = []
    for p in PANTALLA:
        esta, camino, _ = p.mirar(o)
        lineas.append(f"  {'✓' if esta else '·'} {p.que}  [{' '.join(camino)}]")
        caminos.append(esta)
    pantalla = any(caminos)
    alcanza = basico and pantalla

    lineas.append("")
    lineas.append("Para qué alcanza")
    lineas.append(f"  {'✓' if alcanza else '✗'} Correr Óxido OS sin Android")
    for nombre, pedidos in MODOS:
        faltan = []
        for p in pedidos:
            esta, camino, como_modulo = p.mirar(o)
            # Para ser el sistema del equipo, lo que va como módulo no sirve: no hay de dónde cargarlo.
            if not esta or (como_modulo and "sistema del equipo" in nombre):
                faltan.append(f"{p.que} [{' '.join(camino)}]")
        sirve = alcanza and not faltan
        lineas.append(f"  {'✓' if sirve else '✗'} {nombre}" + ("" if sirve or not faltan else f" · falta: {'; '.join(faltan)}"))

    seccion("Conviene", CONVIENE, falta="·")
    seccion("Protecciones del kernel", SEGURIDAD, falta="·")
    lineas.append("")
    lineas.append("✓ lo tiene · ✗ le falta y hace falta · · no lo tiene (no impide nada)")
    lineas.append("Esto es lo que el kernel dice ofrecer. Que funcione se comprueba en el equipo: ver PORTAR.md.")
    return "\n".join(lineas), alcanza


# ---------- Comparar dos kernels ----------


def diferencias(antes, despues):
    """Lo que cambia entre dos configuraciones: (opción, valor antes, valor después), con None
    donde la opción no está encendida."""
    a, b = opciones(antes), opciones(despues)
    return [(op, a.get(op), b.get(op)) for op in sorted(set(a) | set(b)) if a.get(op) != b.get(op)]


def comparacion(antes, notas_antes, despues, notas_despues):
    def version(notas):
        return next((n for n in notas if "Linux version" in n), "versión desconocida")

    lineas = [f"Antes:   {version(notas_antes)}", f"Después: {version(notas_despues)}"]
    cambios = diferencias(antes, despues)
    if not cambios:
        lineas.append(f"La misma configuración: {len(opciones(antes))} opciones encendidas, ninguna distinta.")
    for op, a, b in cambios:
        if a is None:
            lineas.append(f"  + {op}={b}")
        elif b is None:
            lineas.append(f"  - {op} (antes: {a})")
        else:
            lineas.append(f"  ~ {op}: {a} → {b}")
    if cambios:
        lineas.append(f"{len(cambios)} opciones distintas: + se enciende · - se apaga · ~ cambia de valor")
    return "\n".join(lineas)


# ---------- Autoprueba ----------


def autoprueba():
    def config(*encendidas, modulo=()):
        lineas = ["# Linux/arm64 4.4.177 Kernel Configuration"] + [f"{op}=y" for op in encendidas] + [f"{op}=m" for op in modulo]
        return "\n".join(lineas + [f"CONFIG_RELLENO_{i}=y" for i in range(30)]) + "\n"

    base = ["CONFIG_ARM64", "CONFIG_DEVTMPFS", "CONFIG_PROC_FS", "CONFIG_SYSFS", "CONFIG_TMPFS", "CONFIG_INPUT_EVDEV", "CONFIG_EXT4_FS"]
    # Lo básico con una pantalla alcanza; sin pantalla, o sin evdev, no.
    assert informe(config(*base, "CONFIG_FB"), [])[1]
    assert not informe(config(*base), [])[1]
    assert not informe(config(*[b for b in base if b != "CONFIG_INPUT_EVDEV"], "CONFIG_DRM"), [])[1]
    # Los modos: cada uno pide lo suyo.
    texto, _ = informe(config(*base, "CONFIG_DRM", "CONFIG_BLK_DEV_INITRD", "CONFIG_RD_XZ", "CONFIG_MMC_BLOCK"), [])
    assert "✓ Arrancar solo desde un disco de inicio" in texto and "✓ Ser el sistema del equipo" in texto and "✗ Puerto de diagnóstico por USB" in texto, texto
    texto, _ = informe(config(*base, "CONFIG_DRM", "CONFIG_BLK_DEV_INITRD", "CONFIG_RD_GZIP"), [])
    assert "✗ Arrancar solo desde un disco de inicio" in texto and "✗ Ser el sistema del equipo" in texto
    # ext4 como módulo sirve para el disco de datos, pero no para montar la raíz.
    texto, alcanza = informe(config(*[b for b in base if b != "CONFIG_EXT4_FS"], "CONFIG_FB", "CONFIG_MMC_BLOCK", modulo=["CONFIG_EXT4_FS"]), [])
    assert alcanza and "✗ Ser el sistema del equipo" in texto and "como módulo: CONFIG_EXT4_FS" in texto, texto
    # Si un camino va como módulo y otro va dentro del kernel, vale el de dentro (un PC: la
    # tarjeta SD como módulo, el disco virtual dentro).
    texto, _ = informe(config(*base, "CONFIG_DRM", "CONFIG_VIRTIO_BLK", modulo=["CONFIG_MMC_BLOCK"]), [])
    assert "✓ Ser el sistema del equipo" in texto, texto
    # La serie sin parches se avisa.
    assert "dejó de recibir parches en febrero de 2022" in informe(config(*base, "CONFIG_FB"), [])[0]

    # Una imagen de arranque de mentira, con un «kernel» que lleva su configuración dentro.
    comprimida = io.BytesIO()
    with gzip.GzipFile(fileobj=comprimida, mode="wb") as f:
        f.write(config(*base, "CONFIG_FB", "CONFIG_ION", "CONFIG_EXYNOS_DECON_FB").encode())
    kernel = b"\0" * 300 + b"Linux version 4.4.177 (alguien@algo) #1 SMP\n\0" + b"IKCFG_ST" + comprimida.getvalue() + b"IKCFG_ED" + b"\0" * 100
    for version in (1, 4):
        pagina = 2048 if version < 3 else 4096
        cabecera = bytearray(pagina)
        cabecera[:8] = b"ANDROID!"
        struct.pack_into("<I", cabecera, 8, len(kernel))
        struct.pack_into("<I", cabecera, 36, pagina if version < 3 else 0)
        struct.pack_into("<I", cabecera, 40, version)
        texto, notas = configuracion_de(bytes(cabecera) + kernel + b"\0" * 5000)
        assert "CONFIG_EXYNOS_DECON_FB=y" in texto and any("Linux version 4.4.177" in n for n in notas), notas
        assert "✓ Samsung Exynos: ION + DECON" in informe(texto, notas)[0]
    # Un kernel suelto, y uno comprimido con gzip.
    assert "CONFIG_FB=y" in configuracion_de(kernel)[0]
    assert "CONFIG_FB=y" in configuracion_de(gzip.compress(kernel))[0]
    # Una configuración en texto, y la misma comprimida.
    assert configuracion_de(config(*base).encode())[0].startswith("# Linux/arm64")
    assert "CONFIG_ARM64=y" in configuracion_de(gzip.compress(config(*base).encode()))[0]
    # Comparar: lo que se enciende, lo que se apaga y lo que cambia de valor.
    assert diferencias(config("CONFIG_A", "CONFIG_B", modulo=["CONFIG_C"]), config("CONFIG_B", "CONFIG_C", "CONFIG_D")) == [
        ("CONFIG_A", "y", None), ("CONFIG_C", "m", "y"), ("CONFIG_D", None, "y")]
    texto = comparacion(config("CONFIG_A"), ["Linux version 1 (a@b)"], config("CONFIG_A"), ["Linux version 2 (a@b)"])
    assert "Antes:   Linux version 1" in texto and "Después: Linux version 2" in texto and "ninguna distinta" in texto, texto
    assert "- CONFIG_A (antes: y)" in comparacion(config("CONFIG_A"), [], config(), [])
    print("autoprueba: bien")


def main():
    orden, resto = (sys.argv[1] if len(sys.argv) > 1 else ""), sys.argv[2:]
    if orden == "revisar":
        texto, notas = leer(resto)
        salida, alcanza = informe(texto, notas)
        print(salida)
        sys.exit(0 if alcanza else 1)
    if orden == "config":
        sys.stdout.write(leer(resto)[0])
        return
    if orden == "comparar" and len(resto) == 2:
        (antes, notas_antes), (despues, notas_despues) = leer(resto[:1]), leer(resto[1:])
        print(comparacion(antes, notas_antes, despues, notas_despues))
        return
    if orden == "autoprueba":
        autoprueba()
        return
    print((__doc__ or "").strip())
    sys.exit(64)


if __name__ == "__main__":
    main()
