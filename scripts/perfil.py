#!/usr/bin/env python3
"""Lee un dato del perfil de un equipo (equipos/<id>.json), para los scripts.

    scripts/perfil.py sm-t510 arranque.particion      ->  recovery
    scripts/perfil.py sm-t510 deteccion.modelos        ->  SM-T510   (una línea por elemento)
    scripts/perfil.py sm-t510 arranque.no_existe ''    ->  (vacío: el segundo valor es el de reserva)
    scripts/perfil.py                                  ->  los equipos que hay

Sin valor de reserva, pedir un dato que el perfil no trae es un error: mejor detenerse que
escribir en una tablet con un dato inventado.
"""
import json
import pathlib
import sys

CARPETA = pathlib.Path(__file__).resolve().parent.parent / "equipos"


def main():
    if len(sys.argv) < 3:
        equipos = sorted(p.stem for p in CARPETA.glob("*.json"))
        print("\n".join(equipos))
        return 0 if len(sys.argv) == 1 else 2
    equipo, ruta = sys.argv[1], sys.argv[2]
    reserva = sys.argv[3] if len(sys.argv) > 3 else None
    archivo = CARPETA / f"{equipo}.json"
    if not archivo.is_file():
        hay = ", ".join(sorted(p.stem for p in CARPETA.glob("*.json")))
        print(f"No hay perfil para el equipo «{equipo}» en equipos/ (hay: {hay}).", file=sys.stderr)
        return 1
    dato = json.loads(archivo.read_text(encoding="utf-8"))
    for parte in ruta.split("."):
        if isinstance(dato, dict) and parte in dato and dato[parte] is not None:
            dato = dato[parte]
        elif reserva is not None:
            print(reserva)
            return 0
        else:
            print(f"El perfil «{equipo}» no trae «{ruta}» (ver equipos/README.md).", file=sys.stderr)
            return 1
    if isinstance(dato, list):
        print("\n".join(str(x) for x in dato))
    elif isinstance(dato, (dict,)):
        print(json.dumps(dato, ensure_ascii=False))
    else:
        print(dato)
    return 0


if __name__ == "__main__":
    sys.exit(main())
