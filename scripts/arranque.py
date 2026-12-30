#!/usr/bin/env python3
"""Las imágenes que el cargador de un Samsung muestra al encender.

En la SM-T510 el cargador (S-Boot) las lee de la partición «param»: un archivo tar, sin firma,
con imágenes JPEG que busca por nombre («logo.jpg», «svb_orange.jpg»…). Después del tar, en la
misma partición, el cargador guarda datos suyos. Esto cambia imágenes sin tocar nada más:

  scripts/arranque.py ver <param.img>                 qué trae la partición
  scripts/arranque.py dibujar <carpeta>               dibuja el logo y el aviso de Óxido OS
  scripts/arranque.py armar <param.img> <salida.img> nombre.jpg=imagen.png [...]
                                                      una copia de la partición con esas
                                                      imágenes cambiadas, y nada más
  scripts/arranque.py devolver <param.img> <respaldo.img> <salida.img> nombre.jpg [...]
                                                      lo mismo, pero trayendo esas imágenes
                                                      tal cual de otra copia de la partición
  scripts/arranque.py difiere <a.img> <b.img>         en qué tramos difieren dos copias
                                                      (primer bloque de 512 y cuántos)
  scripts/arranque.py autoprueba

Ninguna orden escribe en un equipo: dejan archivos (escribe kernel/sm-t510/logo.sh). Cada imagen nueva queda con las medidas,
el tipo de JPEG y el tamaño en bytes exactos de la que reemplaza, de modo que el tar no cambia
ni en un byte fuera de los datos de esas imágenes.

Hace falta Pillow (python3-pil).
"""
import io
import struct
import sys

AYUDA = (__doc__ or "").strip()
BLOQUE = 512


# ---------- El tar de la partición ----------

def archivos(datos):
    """Los archivos del tar: (nombre, dónde empiezan sus datos, cuántos bytes). Se detiene en
    el primer bloque vacío, como el tar; lo que haya después no es del tar."""
    lista, o = [], 0
    while o + BLOQUE <= len(datos):
        cabecera = datos[o:o + BLOQUE]
        if cabecera == bytes(BLOQUE):
            break
        nombre = cabecera[:100].rstrip(b"\0").decode("utf-8", "replace")
        try:
            largo = int(cabecera[124:136].rstrip(b"\0 ").decode() or "0", 8)
            suma = int(cabecera[148:156].rstrip(b"\0 ").decode(), 8)
        except ValueError:
            raise SystemExit(f"esto no parece un tar: cabecera rara en el byte {o}")
        if suma != sum(cabecera[:148]) + 8 * 32 + sum(cabecera[156:]):
            raise SystemExit(f"la cabecera de «{nombre}» tiene mal su suma: no se toca nada")
        lista.append((nombre, o + BLOQUE, largo))
        o += BLOQUE + (largo + BLOQUE - 1) // BLOQUE * BLOQUE
    return lista, o


# ---------- Los JPEG ----------

def partes(jpeg):
    """Un JPEG de un solo barrido, por partes: [(marca, contenido)] hasta el barrido, y el
    barrido con sus datos (desde su marca hasta el final)."""
    if jpeg[:2] != b"\xff\xd8":
        raise SystemExit("no es un JPEG")
    o, segmentos = 2, []
    while True:
        if jpeg[o] != 0xFF:
            raise SystemExit("JPEG con una marca rara")
        marca = jpeg[o + 1]
        largo = struct.unpack(">H", jpeg[o + 2:o + 4])[0]
        if marca == 0xDA:
            return segmentos, jpeg[o:]
        segmentos.append((marca, jpeg[o + 4:o + 2 + largo]))
        o += 2 + largo


def forma(jpeg):
    """Lo que tiene que calzar entre dos JPEG para que el cargador los lea igual: tipo,
    medidas, muestreo de cada componente y la lista de marcas."""
    segmentos, barrido = partes(jpeg)
    marcas = [m for m, _ in segmentos]
    sof = [c for m, c in segmentos if m in (0xC0, 0xC1, 0xC2)]
    if len(sof) != 1:
        raise SystemExit("JPEG sin sus medidas, o con más de una")
    tipo = [m for m in marcas if m in (0xC0, 0xC1, 0xC2)][0]
    precision, alto, ancho, cuantos = struct.unpack(">BHHB", sof[0][:6])
    componentes = [tuple(sof[0][6 + 3 * i:9 + 3 * i]) for i in range(cuantos)]
    # (El segmento de relleno, un APP1 de más, no cuenta: los originales también lo traen a veces.)
    return {"tipo": tipo, "medidas": (ancho, alto), "precision": precision, "componentes": componentes,
            "marcas": [m for m in marcas if m != 0xE1], "barrido": barrido[4:4 + struct.unpack(">H", barrido[2:4])[0] - 2]}


def segmento(marca, contenido):
    return bytes([0xFF, marca]) + struct.pack(">H", len(contenido) + 2) + contenido


RELLENO = b"http://ns.adobe.com/xap/1.0/\0"


def como_el_original(imagen, original, calidad):
    """«imagen» (Pillow, RGB) codificada con la misma forma que el JPEG «original»: sus mismos
    segmentos de cabecera, una sola tabla de cuantización y una sola de Huffman, sin
    submuestreo. Sin relleno todavía."""
    crudo = io.BytesIO()
    imagen.save(crudo, "JPEG", quality=calidad, subsampling=0, optimize=True, progressive=False)
    nuevos, barrido = partes(crudo.getvalue())
    cabecera = [(m, c) for m, c in partes(original)[0] if m in (0xE1, 0xEC, 0xEE) and not c.startswith(RELLENO)]
    cuantizacion = b"".join(c for m, c in nuevos if m == 0xDB)
    huffman = sorted((c for m, c in nuevos if m == 0xC4), key=lambda c: (c[0] >> 4, c[0] & 15))
    medidas = [c for m, c in nuevos if m == 0xC0]
    if len(medidas) != 1 or any(len(c) < 17 for c in huffman):
        raise SystemExit("Pillow entregó un JPEG que no se esperaba")
    antes = b"".join(segmento(m, c) for m, c in cabecera if m != 0xEE)
    adobe = b"".join(segmento(m, c) for m, c in cabecera if m == 0xEE)
    resto = segmento(0xDB, cuantizacion) + segmento(0xC0, medidas[0]) + segmento(0xC4, b"".join(huffman)) + barrido
    return antes, adobe + resto


def a_la_medida(imagen, original):
    """El JPEG de «imagen» con la forma y el tamaño exacto, en bytes, de «original». Se busca
    la mejor calidad que quepa y lo que sobra se rellena con un segmento de espacios, como los
    que ya traen algunas imágenes del fabricante."""
    if imagen.size != forma(original)["medidas"]:
        raise SystemExit(f"la imagen mide {imagen.size} y la original {forma(original)['medidas']}")
    for calidad in range(95, 20, -3):
        antes, despues = como_el_original(imagen, original, calidad)
        falta = len(original) - 2 - len(antes) - len(despues)
        # El relleno es un segmento entero (4 bytes de marca y largo, más su nombre), o ninguno.
        if falta == 0:
            return b"\xff\xd8" + antes + despues, calidad
        minimo = 4 + len(RELLENO)
        if falta >= minimo:
            relleno = b""
            while falta > 0:
                # Si lo que queda no alcanza para dos segmentos, va todo en uno.
                trozo = falta if falta <= 65537 else (65537 if falta - 65537 >= minimo else falta - minimo)
                relleno += segmento(0xE1, RELLENO + b" " * (trozo - minimo))
                falta -= trozo
            return b"\xff\xd8" + antes + relleno + despues, calidad
    raise SystemExit("la imagen no cabe en el tamaño de la original ni con la calidad más baja")


# ---------- Armar ----------

def armar(datos, cambios):
    """La partición con las imágenes de «cambios» ({nombre: imagen Pillow}) reemplazadas en su
    lugar. Devuelve los datos nuevos y un informe."""
    from PIL import Image
    lista, _ = archivos(datos)
    nuevo, informe = bytearray(datos), []
    for nombre, imagen in cambios.items():
        donde = [(o, largo) for n, o, largo in lista if n == nombre]
        if len(donde) != 1:
            raise SystemExit(f"«{nombre}» no está en la partición (o está más de una vez)")
        o, largo = donde[0]
        original = bytes(datos[o:o + largo])
        jpeg, calidad = a_la_medida(imagen.convert("RGB"), original)
        if len(jpeg) != largo or forma(jpeg) != forma(original):
            raise SystemExit(f"«{nombre}»: la imagen nueva no quedó con la forma de la original")
        vuelta = Image.open(io.BytesIO(jpeg))
        vuelta.load()
        if vuelta.size != imagen.size:
            raise SystemExit(f"«{nombre}»: la imagen nueva no se deja leer")
        nuevo[o:o + largo] = jpeg
        informe.append(f"{nombre}: {largo} bytes, igual que la original (calidad {calidad})")
    # Fuera de los datos de esas imágenes no puede haber cambiado ni un byte.
    tocado = sorted((o, o + largo) for n, o, largo in lista if n in cambios)
    i = 0
    for a, b in tocado + [(len(datos), len(datos))]:
        if nuevo[i:a] != datos[i:a]:
            raise SystemExit("cambió algo fuera de las imágenes: no se entrega nada")
        i = b
    if len(nuevo) != len(datos) or archivos(bytes(nuevo)) != archivos(datos):
        raise SystemExit("el tar no quedó igual: no se entrega nada")
    return bytes(nuevo), informe


def devolver(datos, respaldo, nombres):
    """La partición «datos» con las imágenes «nombres» tal como están en «respaldo» (otra
    copia de la misma partición, con el mismo tar). Lo demás queda como en «datos»."""
    aqui, alla = archivos(datos), archivos(respaldo)
    if aqui != alla or len(datos) != len(respaldo):
        raise SystemExit("las dos copias no tienen el mismo tar: no se mezclan")
    nuevo = bytearray(datos)
    for nombre in nombres:
        donde = [(o, largo) for n, o, largo in aqui[0] if n == nombre]
        if len(donde) != 1:
            raise SystemExit(f"«{nombre}» no está en la partición")
        o, largo = donde[0]
        nuevo[o:o + largo] = respaldo[o:o + largo]
    return bytes(nuevo)


def tramos_distintos(a, b):
    """Dónde difieren dos copias del mismo tamaño: [(primer bloque de 512, cuántos)]."""
    if len(a) != len(b) or len(a) % BLOQUE:
        raise SystemExit("las dos copias no miden lo mismo")
    tramos, i, n = [], 0, len(a) // BLOQUE
    while i < n:
        if a[i * BLOQUE:(i + 1) * BLOQUE] != b[i * BLOQUE:(i + 1) * BLOQUE]:
            j = i
            while j < n and a[j * BLOQUE:(j + 1) * BLOQUE] != b[j * BLOQUE:(j + 1) * BLOQUE]:
                j += 1
            tramos.append((i, j - i))
            i = j
        else:
            i += 1
    return tramos


# ---------- El dibujo ----------

NARANJA = (255, 122, 69)
VINO = (176, 58, 104)
LETRAS = ["/usr/share/fonts/truetype/ubuntu/Ubuntu-L.ttf", "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf"]


def dibujar(aviso, letra=None, giro=90, sin_letra_vale=False):
    """El logo de Óxido OS sobre negro, para un panel de 1200×1920 que se usa acostado (como
    Óxido OS con giro 90°). Con «aviso», además, las dos líneas que reemplazan la advertencia
    del cargador desbloqueado. El logo queda en el mismo lugar en las dos."""
    from PIL import Image, ImageDraw, ImageFont
    ancho, alto, k = 1920, 1200, 3   # se dibuja al triple y se achica: bordes suaves
    lienzo = Image.new("RGB", (ancho * k, alto * k), (0, 0, 0))
    cx, cy, radio, grosor = ancho // 2, 500, 96, 27

    # El anillo: una «O» que va del naranja del sistema al vino de su fondo.
    degradado = Image.new("RGB", (ancho * k, alto * k))
    pinta = ImageDraw.Draw(degradado)
    y0, y1 = (cy - radio - 62 - grosor) * k, (cy + radio) * k   # de la punta de la tilde al pie del anillo
    for y in range(y0, y1 + 1):
        t = (y - y0) / (y1 - y0)
        r, g, b = (round(a + (c - a) * t) for a, c in zip(NARANJA, VINO))
        pinta.line([(0, y), (ancho * k, y)], fill=(r, g, b))
    mascara = Image.new("L", (ancho * k, alto * k), 0)
    m = ImageDraw.Draw(mascara)
    m.ellipse([(cx - radio) * k, (cy - radio) * k, (cx + radio) * k, (cy + radio) * k], fill=255)
    m.ellipse([(cx - radio + grosor) * k, (cy - radio + grosor) * k, (cx + radio - grosor) * k, (cy + radio - grosor) * k], fill=0)
    # La tilde: un trazo corto y redondeado sobre el anillo.
    ax0, ay0, ax1, ay1 = cx + 6, cy - radio - 22, cx + 50, cy - radio - 62
    m.line([(ax0 * k, ay0 * k), (ax1 * k, ay1 * k)], fill=255, width=grosor * k)
    for x, y in ((ax0, ay0), (ax1, ay1)):
        m.ellipse([(x - grosor / 2) * k, (y - grosor / 2) * k, (x + grosor / 2) * k, (y + grosor / 2) * k], fill=255)
    lienzo.paste(degradado, (0, 0), mascara)

    def fuente(tam):
        for ruta in ([letra] if letra else []) + LETRAS:
            try:
                return ImageFont.truetype(ruta, tam * k)
            except OSError:
                pass
        if sin_letra_vale:
            # Para la autoprueba, que mide la imagen y no la mira: la letra que trae Pillow.
            try:
                return ImageFont.load_default(tam * k)
            except TypeError:  # un Pillow anterior al 10.1 no deja elegir el tamaño
                return ImageFont.load_default()
        raise SystemExit("no encuentro la letra Ubuntu: pásala con --letra archivo.ttf")

    d = ImageDraw.Draw(lienzo)
    d.text((cx * k, 716 * k), "Óxido OS", font=fuente(92), fill=(238, 238, 238), anchor="mm")
    if aviso:
        d.text((cx * k, 968 * k), "El cargador de arranque está desbloqueado", font=fuente(34), fill=(170, 170, 170), anchor="mm")
        d.text((cx * k, 1022 * k), "Presiona Encendido para continuar", font=fuente(34), fill=(120, 120, 120), anchor="mm")
    acostada = lienzo.resize((ancho, alto), Image.LANCZOS)
    # En el panel: lo de arriba de la imagen acostada queda en el borde derecho del panel
    # (giro 90° de Óxido OS); con 270, en el izquierdo; con 0, de pie.
    if giro == 0:
        raise SystemExit("de pie hay que dibujarlo con otras medidas: no está hecho")
    return acostada, acostada.transpose(Image.ROTATE_270 if giro == 90 else Image.ROTATE_90)


# ---------- Órdenes ----------

def autoprueba():
    from PIL import Image

    def tar_de(entradas):
        salida = b""
        for nombre, contenido in entradas:
            c = bytearray(BLOQUE)
            c[:len(nombre)] = nombre.encode()
            c[100:108], c[124:136], c[156:157], c[257:263] = b"0000644\0", b"%011o\0" % len(contenido), b"0", b"ustar "
            c[148:156] = b" " * 8
            c[148:156] = b"%06o\0 " % sum(c)
            salida += bytes(c) + contenido + bytes(-len(contenido) % BLOQUE)
        return salida

    def jpeg_de_fabrica(imagen, calidad):
        # Con la forma de los del cargador: cabeceras de Adobe y una tabla de cada tipo.
        base = b"\xff\xd8" + segmento(0xE1, b"Exif\0\0II*\0\x08" + bytes(12)) + segmento(0xEC, b"Ducky\0\x01\0\x04\0\0\0<\0\0") + segmento(0xEE, b"Adobe\0d\xc0\0\0\0\x01")
        antes, despues = como_el_original(imagen, base + b"\xff\xda\0\x02", calidad)
        return b"\xff\xd8" + antes + despues

    ruido = Image.effect_noise((120, 200), 60).convert("RGB")
    logo, otro = jpeg_de_fabrica(ruido, 90), jpeg_de_fabrica(ruido.transpose(Image.FLIP_LEFT_RIGHT), 80)
    particion = tar_de([("env.img", b"\1" * 700), ("logo.jpg", logo), ("otro.jpg", otro)]) + bytes(4096) + b"datos del cargador" + bytes(1000)
    particion += bytes(-len(particion) % BLOQUE)
    lista, fin = archivos(particion)
    assert [n for n, _, _ in lista] == ["env.img", "logo.jpg", "otro.jpg"] and particion[fin:fin + BLOQUE] == bytes(BLOQUE)

    liso = Image.new("RGB", (120, 200), (200, 80, 40))
    nueva, informe = armar(particion, {"logo.jpg": liso})
    assert len(nueva) == len(particion) and archivos(nueva) == archivos(particion) and len(informe) == 1
    o, largo = [(o, largo) for n, o, largo in lista if n == "logo.jpg"][0]
    assert nueva[:o] == particion[:o] and nueva[o + largo:] == particion[o + largo:], "cambió algo fuera de la imagen"
    leida = Image.open(io.BytesIO(nueva[o:o + largo])).convert("RGB")
    assert leida.size == (120, 200) and all(abs(a - b) < 12 for a, b in zip(leida.getpixel((60, 100)), (200, 80, 40))), "la imagen nueva no se lee bien"
    assert forma(nueva[o:o + largo]) == forma(logo)

    # Lo que no calza se rechaza: otras medidas, un nombre que no está, una imagen que no cabe.
    for cambios in ({"logo.jpg": Image.new("RGB", (100, 200))}, {"nada.jpg": liso}):
        try:
            armar(particion, cambios)
            raise AssertionError("tenía que rechazarse")
        except SystemExit:
            pass
    chico = tar_de([("logo.jpg", jpeg_de_fabrica(liso, 30))])
    try:
        armar(chico, {"logo.jpg": Image.effect_noise((120, 200), 90).convert("RGB")})
        raise AssertionError("una imagen que no cabe tenía que rechazarse")
    except SystemExit:
        pass
    # Un tar con una cabecera dañada no se toca.
    roto = bytearray(particion)
    roto[130] ^= 1
    try:
        archivos(bytes(roto))
        raise AssertionError("una cabecera dañada tenía que rechazarse")
    except SystemExit:
        pass
    # Los tramos que cambian son los de la imagen, y devolverla deja todo como estaba.
    tramos = tramos_distintos(particion, nueva)
    assert tramos and all(o // BLOQUE <= t and t + c <= (o + largo + BLOQUE - 1) // BLOQUE for t, c in tramos), tramos
    assert devolver(nueva, particion, ["logo.jpg"]) == particion and tramos_distintos(particion, particion) == []
    # Si el cargador escribió algo suyo entretanto, devolver la imagen no se lo pisa.
    con_datos = bytearray(nueva)
    con_datos[-600] = 7
    vuelta = devolver(bytes(con_datos), particion, ["logo.jpg"])
    assert vuelta[-600] == 7 and vuelta[o:o + largo] == particion[o:o + largo]
    acostada, de_panel = dibujar(True, sin_letra_vale=True)
    assert acostada.size == (1920, 1200) and de_panel.size == (1200, 1920)
    # Con giro 90°, la esquina de arriba a la izquierda de la imagen acostada cae arriba a la derecha del panel.
    marca = acostada.copy()
    marca.putpixel((3, 5), (255, 255, 255))
    from PIL import Image as I
    assert marca.transpose(I.ROTATE_270).getpixel((1199 - 5, 3)) == (255, 255, 255)
    print("autoprueba: bien")


def principal(a):
    if not a or a[0] in ("-h", "--help", "ayuda"):
        print(AYUDA)
        return
    if a[0] == "autoprueba":
        return autoprueba()
    from PIL import Image
    if a[0] == "ver" and len(a) == 2:
        datos = open(a[1], "rb").read()
        lista, fin = archivos(datos)
        for nombre, o, largo in lista:
            detalle = ""
            if nombre.endswith(".jpg"):
                f = forma(datos[o:o + largo])
                detalle = f"  {f['medidas'][0]}×{f['medidas'][1]}"
            print(f"{largo:>8}  {nombre}{detalle}")
        despues = sum(1 for b in datos[fin:] if b)
        print(f"{len(lista)} archivos; el tar termina en el byte {fin} de {len(datos)}; después hay {despues} bytes con datos (del cargador)")
    elif a[0] == "dibujar" and len(a) >= 2:
        import os
        letra = a[a.index("--letra") + 1] if "--letra" in a else None
        os.makedirs(a[1], exist_ok=True)
        for nombre, aviso in (("logo", False), ("aviso", True)):
            acostada, de_panel = dibujar(aviso, letra)
            acostada.save(os.path.join(a[1], f"{nombre}-como-se-ve.png"))
            de_panel.save(os.path.join(a[1], f"{nombre}.png"))
        print(f"En {a[1]}: logo.png y aviso.png (como van en el panel) y …-como-se-ve.png (con la tablet acostada)")
    elif a[0] == "armar" and len(a) >= 4:
        datos = open(a[1], "rb").read()
        cambios = {}
        for par in a[3:]:
            nombre, _, ruta = par.partition("=")
            cambios[nombre] = Image.open(ruta)
        nueva, informe = armar(datos, cambios)
        open(a[2], "wb").write(nueva)
        print("\n".join(informe))
        print(f"{a[2]}: {len(nueva)} bytes; fuera de esas imágenes es idéntica a {a[1]}")
    elif a[0] == "devolver" and len(a) >= 5:
        nueva = devolver(open(a[1], "rb").read(), open(a[2], "rb").read(), a[4:])
        open(a[3], "wb").write(nueva)
        print(f"{a[3]}: {len(nueva)} bytes; {', '.join(a[4:])} como en {a[2]}")
    elif a[0] == "difiere" and len(a) == 3:
        for primero, cuantos in tramos_distintos(open(a[1], "rb").read(), open(a[2], "rb").read()):
            print(primero, cuantos)
    else:
        raise SystemExit(AYUDA)


if __name__ == "__main__":
    principal(sys.argv[1:])
