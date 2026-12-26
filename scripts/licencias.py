#!/usr/bin/env python3
"""Dice bajo qué licencia viene cada biblioteca de la que depende Óxido OS.

    scripts/licencias.py                 resumen, y las que obligan a algo más que conservar su aviso
    scripts/licencias.py --todas         además, una línea por biblioteca
    scripts/licencias.py --manifiesto con-pdfcraft/Cargo.toml

Sirve para dos cosas: comprobar que una dependencia nueva no trae una licencia que obligue a
algo distinto de lo que dice el README, y armar la lista de avisos que debe acompañar al
programa cuando se distribuye ya compilado (un APK, una imagen de arranque).

Termina con error si alguna biblioteca viene sin licencia declarada o con una que haya que
revisar a mano. Solo lee: usa `cargo metadata`.
"""
import json
import re
import subprocess
import sys

# Solo piden conservar su aviso de licencia.
PERMISIVAS = {
    "MIT", "MIT-0", "Apache-2.0", "BSD-1-Clause", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD",
    "Unlicense", "CC0-1.0", "BSL-1.0", "Unicode-3.0", "Unicode-DFS-2016", "CDLA-Permissive-2.0", "IJG",
    # Tipografías (las que egui trae incrustadas): se pueden redistribuir con su aviso.
    "OFL-1.1", "Ubuntu-font-1.0",
}
# Copyleft por archivo: si se modifica ese código, los cambios a esos archivos se publican.
POR_ARCHIVO = {"MPL-2.0"}


def partes(expresion):
    """Separa una expresión SPDX en nombres de licencia, paréntesis y los conectores AND / OR."""
    # «Apache-2.0 WITH LLVM-exception» es Apache con un permiso extra: cuenta como Apache.
    expresion = re.sub(r"\s+WITH\s+[\w.\-]+", "", expresion)
    # La barra es la forma antigua de escribir «OR».
    return re.findall(r"\(|\)|[\w.\-+]+", expresion.replace("/", " OR "))


def clase(expresion):
    """La mejor clase que permite la expresión: «permisiva», «por archivo» o «revisar»."""
    orden = {"permisiva": 0, "por archivo": 1, "revisar": 2}

    def exigencia(c):
        return orden[c]

    fichas = partes(expresion)
    pos = 0

    def termino():
        nonlocal pos
        if pos >= len(fichas):
            return "revisar"
        ficha = fichas[pos]
        pos += 1
        if ficha == "(":
            valor = alternativas()
            pos += 1  # el paréntesis que cierra
            return valor
        if ficha in PERMISIVAS:
            return "permisiva"
        return "por archivo" if ficha in POR_ARCHIVO else "revisar"

    def conjunto():
        # «A AND B»: se cumplen las dos, así que manda la más exigente.
        nonlocal pos
        valor = termino()
        while pos < len(fichas) and fichas[pos] == "AND":
            pos += 1
            valor = max(valor, termino(), key=exigencia)
        return valor

    def alternativas():
        # «A OR B»: se elige una, así que basta la menos exigente.
        nonlocal pos
        valor = conjunto()
        while pos < len(fichas) and fichas[pos] == "OR":
            pos += 1
            valor = min(valor, conjunto(), key=exigencia)
        return valor

    return alternativas() if fichas else "revisar"


def main():
    args = sys.argv[1:]
    todas = "--todas" in args
    manifiesto = args[args.index("--manifiesto") + 1] if "--manifiesto" in args else "Cargo.toml"
    salida = subprocess.run(["cargo", "metadata", "--format-version", "1", "--manifest-path", manifiesto], capture_output=True, text=True)
    if salida.returncode != 0:
        raise SystemExit(salida.stderr.strip() or "cargo metadata falló")
    datos = json.loads(salida.stdout)
    propios = set(datos.get("workspace_members", []))
    por_clase = {"permisiva": [], "por archivo": [], "revisar": []}
    for p in sorted(datos["packages"], key=lambda p: (p["name"], p["version"])):
        if p["id"] in propios:
            continue
        licencia = p.get("license") or ""
        # Las que vienen de una carpeta o de git y no declaran licencia (o la traen en un archivo) se revisan a mano.
        por_clase[clase(licencia) if licencia else "revisar"].append((p["name"], p["version"], licencia or "sin declarar"))

    total = sum(len(v) for v in por_clase.values())
    print(f"{manifiesto}: {total} bibliotecas")
    print(f"  {len(por_clase['permisiva']):4d}  permisivas (solo piden conservar su aviso)")
    print(f"  {len(por_clase['por archivo']):4d}  con copyleft por archivo (los cambios a su código se publican)")
    print(f"  {len(por_clase['revisar']):4d}  por revisar a mano")
    for titulo, nombre in (("Con copyleft por archivo", "por archivo"), ("Por revisar a mano", "revisar")):
        if por_clase[nombre]:
            print(f"\n{titulo}:")
            for n, v, l in por_clase[nombre]:
                print(f"  {n} {v} — {l}")
    if todas:
        print("\nTodas:")
        for nombre in ("permisiva", "por archivo", "revisar"):
            for n, v, l in por_clase[nombre]:
                print(f"  {n} {v} — {l}")
    sys.exit(1 if por_clase["revisar"] else 0)


if __name__ == "__main__":
    main()
