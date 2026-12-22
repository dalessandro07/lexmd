#!/usr/bin/env python3
"""Genera PDFs de prueba para validar lexmd.

- codigo_civil.pdf: 3 páginas con capa de texto real (títulos, artículos, palabras cortadas).
- escaneado.pdf: 2 páginas que son IMÁGENES (sin texto): una derecha y otra girada 90°.
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from fpdf import FPDF

SALIDA = Path(sys.argv[1] if len(sys.argv) > 1 else ".")


def pdf_texto() -> Path:
    pdf = FPDF(format="A4")
    pdf.set_auto_page_break(auto=True, margin=15)
    pdf.add_page()
    pdf.set_font("Helvetica", "B", 16)
    pdf.cell(0, 10, "CODIGO CIVIL PERUANO", new_x="LMARGIN", new_y="NEXT")
    pdf.ln(4)
    pdf.set_font("Helvetica", "B", 13)
    pdf.cell(0, 8, "CAPITULO II", new_x="LMARGIN", new_y="NEXT")
    pdf.set_font("Helvetica", "", 11)
    pdf.multi_cell(
        0,
        6,
        "Artículo 42.- Toda persona tiene capacidad para ejercer sus derechos civiles. "
        "La capacidad se presume y solo puede ser limitada por declaración judicial conforme a ley.",
    )
    pdf.ln(3)
    # Artículo con palabra cortada al final de línea (para probar la unión).
    for linea in [
        "Artículo 43.- Es incapaz el que no puede dar testimonio de su voluntad",
        "de la mane-",
        "ra señalada en la ley.",
    ]:
        pdf.cell(0, 6, linea, new_x="LMARGIN", new_y="NEXT")
    pdf.ln(6)
    pdf.set_font("Helvetica", "B", 13)
    pdf.cell(0, 8, "SECCION CUARTA", new_x="LMARGIN", new_y="NEXT")
    pdf.set_font("Helvetica", "", 11)
    pdf.multi_cell(
        0,
        6,
        "Artículo 44.- La incapacidad absoluta de ejercicio corresponde a los menores de edad "
        "y a los declarados incapaces por sentencia.",
    )

    pdf.add_page()
    pdf.set_font("Helvetica", "B", 13)
    pdf.cell(0, 8, "RESPONSABILIDAD CIVIL", new_x="LMARGIN", new_y="NEXT")
    pdf.set_font("Helvetica", "", 11)
    pdf.multi_cell(
        0,
        6,
        "Artículo 1969.- Aquel que por dolo o culpa causa un daño a otro está obligado a indemnizarlo. "
        "El descargo por falta de dolo o culpa corresponde a su autor.",
    )
    pdf.ln(3)
    pdf.multi_cell(
        0,
        6,
        "Artículo 1970.- Aquel que mediante un bien riesgoso o peligroso, o por el ejercicio de una actividad "
        "riesgosa o peligrosa, causa un daño a otro, está obligado a repararlo.",
    )

    pdf.add_page()
    pdf.set_font("Helvetica", "", 11)
    pdf.multi_cell(
        0,
        6,
        "Artículo 1971.- Si la víctima pudo haber evitado el daño actuando con la diligencia ordinaria, "
        "la indemnización será reducida o excluida según las circunstancias del caso.",
    )
    pdf.ln(3)
    pdf.multi_cell(
        0,
        6,
        "Artículo 1972.- Si la víctima o el causante son inimputables, la indemnización se fija "
        "equitativamente tomando en cuenta la situación económica de las partes.",
    )
    ruta = SALIDA / "codigo_civil.pdf"
    pdf.output(str(ruta))
    return ruta


def pagina_imagen(texto: list[str], wtxt: int = 90) -> Image.Image:
    img = Image.new("L", (1700, 2200), color=255)
    d = ImageDraw.Draw(img)
    try:
        font = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf", 44)
    except OSError:
        font = ImageFont.load_default()
    y = 150
    for linea in texto:
        d.text((150, y), linea, fill=0, font=font)
        y += wtxt
    return img


def pdf_escaneado() -> Path:
    paginas = [
        [
            "RESPONSABILIDAD CIVIL EXTRACONTRACTUAL",
            "",
            "Artículo 1969.- Aquel que por dolo o culpa causa un daño a",
            "otro está obligado a indemnizarlo. El descargo por falta de",
            "dolo o culpa corresponde a su autor.",
        ],
        [
            "Artículo 1970.- Aquel que mediante un bien riesgoso o",
            "peligroso causa un daño a otro, está obligado a repararlo.",
        ],
    ]
    pdf = FPDF(format="A4")
    for i, texto in enumerate(paginas):
        img = pagina_imagen(texto)
        if i == 1:
            img = img.rotate(90, expand=True)  # página volteada a propósito
        tmp = SALIDA / f"_pagina_{i}.png"
        img.save(tmp)
        pdf.add_page()
        pdf.image(str(tmp), x=0, y=0, w=210)
        tmp.unlink()
    ruta = SALIDA / "escaneado.pdf"
    pdf.output(str(ruta))
    return ruta


if __name__ == "__main__":
    SALIDA.mkdir(parents=True, exist_ok=True)
    print(pdf_texto())
    print(pdf_escaneado())
