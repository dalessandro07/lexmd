#!/usr/bin/env python3
"""Genera el icono de lexmd (assets/icon.png + assets/icon.ico).

Dibuja a 4x y reduce con LANCZOS: el icono se ve nítido en 16 px y en 1024 px.
Marca: rojo #8A0314 (#B0152C->#6E020F en degradado), tinta #241F1E, crema #F7F7F7.
"""
from __future__ import annotations

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROJO_CLARO = (176, 21, 44)
ROJO = (138, 3, 20)
ROJO_OSCURO = (110, 2, 15)
TINTA = (36, 31, 30)
CREMA = (247, 247, 247)
GRIS = (90, 83, 80)


def fondo_redondeado(lado: int, radio: int) -> Image.Image:
    """Cuadrado redondeado con degradado radial rojo (esquina superior izq. clara)."""
    yy, xx = np.mgrid[0:lado, 0:lado].astype(np.float32)
    cx, cy = lado * 0.16, lado * 0.06
    dist = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2) / (lado * 0.95)
    t = np.clip(dist, 0.0, 1.0)[..., None]
    claro = np.array(ROJO_CLARO, dtype=np.float32)
    oscuro = np.array(ROJO_OSCURO, dtype=np.float32)
    rgb = claro * (1 - t) + oscuro * t
    rgb = np.clip(rgb, 0, 255).astype(np.uint8)

    alfa = Image.new("L", (lado, lado), 0)
    ImageDraw.Draw(alfa).rounded_rectangle([0, 0, lado - 1, lado - 1], radius=radio, fill=255)
    img = Image.fromarray(rgb, "RGB").convert("RGBA")
    img.putalpha(alfa)
    return img


def hoja(lado: int) -> Image.Image:
    """Página blanca con esquina doblada y líneas de texto."""
    capa = Image.new("RGBA", (lado, lado), (0, 0, 0, 0))
    d = ImageDraw.Draw(capa)

    x0, y0 = lado * 0.26, lado * 0.17
    x1, y1 = lado * 0.745, lado * 0.80
    doblado = lado * 0.115
    radio = lado * 0.045

    # Cuerpo de la página, con la esquina superior derecha cortada.
    puntos = [
        (x0 + radio, y0),
        (x1 - doblado, y0),
        (x1, y0 + doblado),
        (x1, y1 - radio),
        (x1 - radio, y1),
        (x0 + radio, y1),
        (x0, y1 - radio),
        (x0, y0 + radio),
    ]
    d.polygon(puntos, fill=CREMA + (255,))

    # Solapa de la esquina doblada.
    d.polygon(
        [(x1 - doblado, y0), (x1, y0 + doblado), (x1 - doblado, y0 + doblado)],
        fill=(226, 219, 216, 255),
    )

    # Líneas de texto: dos renglones "título" en rojo y dos de cuerpo en gris.
    alto = lado * 0.035
    izq = x0 + lado * 0.075
    der = x1 - lado * 0.075
    renglones = [
        (0.335, 0.82, ROJO),
        (0.435, 0.62, GRIS),
        (0.525, 0.74, GRIS),
        (0.615, 0.50, GRIS),
    ]
    for rel, ancho, color in renglones:
        y = lado * rel
        d.rounded_rectangle(
            [izq, y, izq + (der - izq) * ancho, y + alto],
            radius=alto / 2,
            fill=color + (255,),
        )
    return capa


def insignia(lado: int) -> Image.Image:
    """Círculo oscuro con flecha hacia abajo (convertir / descargar)."""
    capa = Image.new("RGBA", (lado, lado), (0, 0, 0, 0))
    d = ImageDraw.Draw(capa)
    cx, cy = lado * 0.735, lado * 0.735
    r = lado * 0.185
    # Aro crema para despegar la insignia de la hoja.
    d.ellipse([cx - r * 1.16, cy - r * 1.16, cx + r * 1.16, cy + r * 1.16], fill=CREMA + (255,))
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=TINTA + (255,))

    # Flecha: asta + punta.
    asta_ancho = r * 0.30
    d.rounded_rectangle(
        [cx - asta_ancho / 2, cy - r * 0.60, cx + asta_ancho / 2, cy + r * 0.16],
        radius=asta_ancho / 2,
        fill=CREMA + (255,),
    )
    d.polygon(
        [
            (cx - r * 0.52, cy + r * 0.02),
            (cx + r * 0.52, cy + r * 0.02),
            (cx, cy + r * 0.62),
        ],
        fill=CREMA + (255,),
    )
    return capa


def construir(lado: int = 1024, escala: int = 4) -> Image.Image:
    work = lado * escala
    img = fondo_redondeado(work, radio=int(work * 0.225))

    hoja_capa = hoja(work)
    # Sombra suave de la hoja para dar profundidad.
    sombra = Image.new("RGBA", (work, work), (0, 0, 0, 0))
    sombra.paste((0, 0, 0, 120), (0, int(work * 0.012)), hoja_capa.split()[3])
    sombra = sombra.filter(ImageFilter.GaussianBlur(work * 0.018))
    img = Image.alpha_composite(img, sombra)
    img = Image.alpha_composite(img, hoja_capa)

    ins = insignia(work)
    sombra_ins = Image.new("RGBA", (work, work), (0, 0, 0, 0))
    sombra_ins.paste((0, 0, 0, 110), (0, int(work * 0.010)), ins.split()[3])
    sombra_ins = sombra_ins.filter(ImageFilter.GaussianBlur(work * 0.014))
    img = Image.alpha_composite(img, sombra_ins)
    img = Image.alpha_composite(img, ins)

    return img.resize((lado, lado), Image.LANCZOS)


def main() -> int:
    destino = Path(sys.argv[1] if len(sys.argv) > 1 else "assets")
    destino.mkdir(parents=True, exist_ok=True)
    icono = construir(1024)
    png = destino / "icon.png"
    icono.save(png)

    # Versiones sueltas para el README y para el icono de ventana en Linux.
    for tam in (256, 512):
        icono.resize((tam, tam), Image.LANCZOS).save(destino / f"icon-{tam}.png")

    ico = destino / "icon.ico"
    icono.save(ico, format="ICO", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    print(png)
    print(ico)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
