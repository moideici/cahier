"""Source du logo de Cahier : écrit les SVG, les PNG, les .ico et la planche.

    python design/logo/generer.py

Demande Playwright (Chromium sans fenêtre) et Pillow.
"""
import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from playwright.sync_api import sync_playwright

ICI = Path(__file__).resolve().parent
NUIT, ROSE, BLANC = "#19325B", "#C13D68", "#FFFFFF"
LISERE = "#5B75A6"  # détache la couverture d'un fond sombre
TAILLES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def svg(vue, corps):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {vue} {vue}">{corps}</svg>\n'


def rect(x, y, l, h, c, r=0):
    return f'<rect x="{x}" y="{y}" width="{l}" height="{h}" rx="{r}" fill="{c}"/>'


def couverture(vue, cadre, r, dos, etiquette, trait):
    """Un cahier fermé : couverture, dos rose, étiquette."""
    x, y, l, h = cadre
    d = trait / 2
    return svg(vue, (
        rect(x, y, l, h, NUIT, r)
        + f'<rect x="{x + d}" y="{y + d}" width="{l - trait}" height="{h - trait}" rx="{r - d}" '
        f'fill="none" stroke="{LISERE}" stroke-width="{trait}"/>'
        + rect(dos[0], y, dos[1], h, ROSE)
        + rect(*etiquette[:4], BLANC, etiquette[4])
    ))


# Les petites tailles sont redessinées sur la grille des pixels.
APPLICATION = {
    16: couverture(16, (2, 1, 12, 14), 2, (4, 2), (8, 4, 4, 3, 0.5), 0.5),
    20: couverture(20, (3, 1, 14, 18), 2, (5, 2), (9, 5, 6, 4, 0.5), 0.6),
    24: couverture(24, (4, 2, 17, 20), 2.5, (6, 2), (11, 6, 7, 4, 0.75), 0.75),
    32: couverture(32, (5, 2, 23, 28), 3, (9, 3), (15, 7, 10, 6, 1), 1),
    256: couverture(256, (36, 16, 184, 224), 24, (68, 20), (108, 56, 92, 56, 8), 5),
}


def feuille(vue, x, y, l, h, pli, bord, marge, lignes):
    """Un document .dpr : une page à coin plié, sa marge rose, trois lignes."""
    d = bord / 2
    a, b, c, e = x + d, y + d, x + l - d, y + h - d
    return svg(vue, (
        f'<path d="M{a} {b}H{c - pli}L{c} {b + pli}V{e}H{a}Z" fill="{BLANC}" '
        f'stroke="#6B7A99" stroke-width="{bord}" stroke-linejoin="round"/>'
        + rect(marge[0], y + bord, marge[1], h - 2 * bord, ROSE)
        + f'<path d="M{c - pli} {b}V{b + pli}H{c}Z" fill="#DBE2EF" '
        f'stroke="#6B7A99" stroke-width="{bord}" stroke-linejoin="round"/>'
        + "".join(rect(px, py, pl, ph, NUIT) for px, py, pl, ph in lignes)
    ))


DOCUMENT = {
    16: feuille(16, 2, 1, 12, 14, 4, 1, (5, 1), [(7, 7, 5, 1), (7, 9, 5, 1), (7, 11, 3, 1)]),
    20: feuille(20, 3, 1, 14, 18, 5, 1, (6, 1), [(9, 8, 6, 1), (9, 11, 6, 1), (9, 14, 4, 1)]),
    24: feuille(24, 4, 2, 16, 20, 5, 1, (7, 2), [(11, 10, 6, 1), (11, 13, 6, 1), (11, 16, 4, 1)]),
    32: feuille(32, 5, 2, 22, 28, 7, 1, (9, 2), [(13, 13, 10, 2), (13, 18, 10, 2), (13, 23, 6, 2)]),
    256: feuille(256, 40, 16, 176, 224, 56, 6, (76, 16),
                 [(112, 104, 76, 16), (112, 144, 76, 16), (112, 184, 48, 16)]),
}

# Sur la barre de titre bleu nuit : la même forme, couleurs inversées.
INVERSE = svg(256, rect(36, 16, 184, 224, BLANC, 24) + rect(68, 16, 20, 224, ROSE)
              + rect(108, 56, 92, 56, NUIT, 8))

TUILE = rect(8, 8, 240, 240, NUIT, 52)
PISTE_MARGE = svg(256, TUILE + rect(64, 8, 16, 240, ROSE) + "".join(
    rect(104, y, l, 16, BLANC, 8) for y, l in ((72, 104), (120, 104), (168, 64))))
PISTE_C = svg(256, TUILE + f'<path d="M172 82A64 64 0 1 0 172 174" fill="none" stroke="{BLANC}" '
              f'stroke-width="34" stroke-linecap="round"/><circle cx="188" cy="128" r="18" fill="{ROSE}"/>')
PISTES = {
    "marge": PISTE_MARGE,
    "monogramme": PISTE_C,
    "marque-page": svg(256, TUILE + rect(56, 40, 144, 176, BLANC, 16)
                       + f'<path d="M128 40h40v104l-20-20-20 20z" fill="{ROSE}"/>'),
    "ouvert": svg(256, TUILE + f'<path d="M36 72q48-16 84 8v112q-36-24-84-8z" fill="{BLANC}"/>'
                  f'<path d="M220 72q-48-16-84 8v112q36-24 84-8z" fill="{BLANC}"/>'
                  + rect(120, 80, 16, 120, ROSE)),
}


def dessin(jeu, taille):
    return jeu[taille] if taille in jeu else jeu[256]


def ico(chemin, images):
    """Écrit un .ico dont chaque entrée est un PNG."""
    blocs = []
    for im in images:
        tampon = io.BytesIO()
        im.save(tampon, "PNG")
        blocs.append((im.width, tampon.getvalue()))
    decalage = 6 + 16 * len(blocs)
    tete, corps = struct.pack("<HHH", 0, 1, len(blocs)), b""
    for cote, data in blocs:
        tete += struct.pack("<BBBBHHII", cote % 256, cote % 256, 0, 0, 1, 32,
                            len(data), decalage + len(corps))
        corps += data
    chemin.write_bytes(tete + corps)


def police(taille, gras=False):
    return ImageFont.truetype(f"C:/Windows/Fonts/{'segoeuib' if gras else 'segoeui'}.ttf", taille)


def planche(rendre):
    im = Image.new("RGB", (1200, 1040), "#FFFFFF")
    d = ImageDraw.Draw(im)
    pistes = [("Retenu", APPLICATION), ("Marge", {256: PISTE_MARGE}), ("Monogramme", {256: PISTE_C})]
    for i, (nom, jeu) in enumerate(pistes):
        y = 40 + i * 260
        d.text((48, y), nom, fill=NUIT, font=police(20, True))
        grand = rendre(dessin(jeu, 256), 200)
        im.paste(grand, (200, y), grand)
        for bx, fond in ((470, "#ECEEF2"), (830, "#1F1F1F")):
            d.rounded_rectangle((bx, y, bx + 322, y + 200), 8, fill=fond)
            x = bx + 24
            for n in (64, 48, 32, 24, 16):
                petit = rendre(dessin(jeu, n), n)
                im.paste(petit, (x, y + 40 + (64 - n)), petit)
                x += n + 22
            # Le 16 px agrandi : ce que l'on voit pixel par pixel.
            zoom = rendre(dessin(jeu, 16), 16).resize((64, 64), Image.NEAREST)
            im.paste(zoom, (bx + 24, y + 120), zoom)
    y = 820
    d.text((48, y), "Document .dpr", fill=NUIT, font=police(20, True))
    grand = rendre(DOCUMENT[256], 200)
    im.paste(grand, (200, y), grand)
    for bx, fond in ((470, "#ECEEF2"), (830, "#1F1F1F")):
        d.rounded_rectangle((bx, y, bx + 322, y + 180), 8, fill=fond)
        x = bx + 24
        for n in (64, 48, 32, 24, 16):
            petit = rendre(dessin(DOCUMENT, n), n)
            im.paste(petit, (x, y + 40 + (64 - n)), petit)
            x += n + 22
        zoom = rendre(DOCUMENT[16], 16).resize((64, 64), Image.NEAREST)
        im.paste(zoom, (bx + 24, y + 110), zoom)
    im.save(ICI / "planche.png")


def main():
    with sync_playwright() as p:
        navigateur = p.chromium.launch()
        page = navigateur.new_page()

        def rendre(source, n):
            page.set_viewport_size({"width": n, "height": n})
            page.set_content("<style>html,body{margin:0}svg{display:block;width:100vw;height:100vh}</style>"
                             + source)
            return Image.open(io.BytesIO(page.screenshot(omit_background=True))).convert("RGBA")

        for nom, jeu, fichier in (("cahier", APPLICATION, "cahier.ico"), ("document", DOCUMENT, "document.ico")):
            (ICI / f"{nom}.svg").write_text(jeu[256], "utf-8")
            for n, source in jeu.items():
                if n != 256:
                    (ICI / f"{nom}-{n}.svg").write_text(source, "utf-8")
            images = [rendre(dessin(jeu, n), n) for n in TAILLES]
            for im in images:
                im.save(ICI / f"{nom}-{im.width}.png")
            ico(ICI / fichier, images)
        (ICI / "cahier-inverse.svg").write_text(INVERSE, "utf-8")
        (ICI / "pistes").mkdir(exist_ok=True)
        for nom, source in PISTES.items():
            (ICI / "pistes" / f"{nom}.svg").write_text(source, "utf-8")
            for n in (16, 32, 48, 256):
                rendre(source, n).save(ICI / "pistes" / f"{nom}-{n}.png")
        planche(rendre)
        navigateur.close()


if __name__ == "__main__":
    main()
