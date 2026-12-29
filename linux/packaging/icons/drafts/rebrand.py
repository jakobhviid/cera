#!/usr/bin/env python3
"""Drafts for a new Cera icon (the rebranding the maintainer opened, 2026-12-29). Not the app's drawings: those are
draw.py's until the maintainer settles a design.

The idea: one dot of wax in three roles. On Mail it is the seal at the flap's point, on Calendar it is today among
the days, on Contacts it is the person's head. No letter in the seal, so nothing reads as the copyright sign. On the
Mac all three stand in the same rounded square; on GNOME each is its own object with a lower edge (a letter, a page,
a card).

Looks at the first checkpoint: Ivory (the default), Ink and Red, and a violet seal on Ivory and on Ink as the nod to
Proton (its colour on the seal only, never a violet envelope, which is Proton Mail's shape).

    rebrand.py OUT_DIR     writes the SVGs and sheet.png

Needs Pillow and resvg-py (`pip install pillow resvg-py`).
"""
import io
import math
import sys
from pathlib import Path

import resvg_py
from PIL import Image, ImageDraw, ImageFont

INK = "#1b1920"
IVORY = "#fbf3e6"
WAX = {"red": ("#ff7a5c", "#c62a26"), "violet": ("#9a82ff", "#6d4aff")}

# ground top and bottom, fold (flap, band) top and bottom, body top and bottom, seal (None: the wax), the days'
# colour and opacity, GNOME's lower edge, the outline and its opacity
GROUNDS = {
    "ivory": ("#fdf6e9", "#ebdcc1", "#ffffff", "#faf2e3", "#dac7a4", "#c8b28b", None, "#b3a180", 0.8, "#c7b592",
              "#b5a280", 0.6),
    "ink": ("#322d3a", "#17151b", "#4c4658", "#363141", "#70697d", "#58516a", None, "#8f889b", 0.65, "#0c0b0e",
            "#ffffff", 0.13),
    "red": ("#f4604a", "#b3241f", "#ff9a82", "#f56a52", "#ff9a82", "#f56a52", IVORY, IVORY, 0.5, "#7d1612",
            "#ffffff", 0.0),
}
LOOKS = [  # name, ground, wax
    ("Ivory (default)", "ivory", "red"),
    ("Ink", "ink", "red"),
    ("Red", "red", "red"),
    ("Ivory, violet seal", "ivory", "violet"),
    ("Ink, violet seal", "ink", "violet"),
]
GLYPHS = ("mail", "calendar", "contacts")


def squircle(cx, cy, half, n=5.0, steps=96):
    pts = []
    for i in range(steps):
        t = 2 * math.pi * i / steps
        c, s = math.cos(t), math.sin(t)
        pts.append(f"{cx + half * math.copysign(abs(c) ** (2 / n), c):.2f},"
                   f"{cy + half * math.copysign(abs(s) ** (2 / n), s):.2f}")
    return "M" + " L".join(pts) + "Z"


def rrect(x, y, w, h, r):
    return (f"M{x + r},{y} H{x + w - r} Q{x + w},{y} {x + w},{y + r} V{y + h - r} Q{x + w},{y + h} {x + w - r},{y + h} "
            f"H{x + r} Q{x},{y + h} {x},{y + h - r} V{y + r} Q{x},{y} {x + r},{y}Z")


def grad(id_, a, b, x1=0, y1=0, x2=0, y2=1):
    return (f'<linearGradient id="{id_}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">'
            f'<stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>')


def icon(glyph, ground, wax="red", frame="mac", body="tone"):
    """body: "tone" (a tone of the ground) or "wax" (the whole person in the seal's colour)."""
    t0, t1, f0, f1, b0, b1, seal, minor, mop, edge, line, lop = GROUNDS[ground]
    defs = grad("g", t0, t1) + grad("f", f0, f1) + grad("b", b0, b1) + grad("w", *WAX[wax], 0.2, 0, 0.8, 1)
    seal = seal or "url(#w)"
    if frame == "mac":
        x, y, w, h = 12, 12, 104, 104
        shape = squircle(64, 64, 52)
        under = ""
    else:
        w, h = {"mail": (108, 80), "calendar": (92, 98), "contacts": (88, 100)}[glyph]
        x, y = (128 - w) / 2, (128 - h) / 2 - 2
        shape = rrect(x, y, w, h, 13)
        under = f'<path d="{rrect(x, y + 5, w, h, 13)}" fill="{edge}"/>'
    cx = x + w / 2
    defs += (f'<clipPath id="c"><path d="{shape}"/></clipPath>'
             '<filter id="ts" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="2" '
             'stdDeviation="2.2" flood-color="#000" flood-opacity="0.26"/></filter>'
             '<filter id="ms" x="-30%" y="-30%" width="160%" height="170%"><feDropShadow dx="0" dy="1.6" '
             'stdDeviation="1.7" flood-color="#000" flood-opacity="0.28"/></filter>')
    b = f'<g filter="url(#ts)">{under}<path d="{shape}" fill="url(#g)"/></g>'
    if lop:
        b += f'<path d="{shape}" fill="none" stroke="{line}" stroke-opacity="{lop}" stroke-width="1"/>'
    r = 0.135 * min(w, h) + 1
    if glyph == "mail":
        py = y + h * 0.56
        b += (f'<g clip-path="url(#c)"><path d="M{x - 8},{y - 2} H{x + w + 8} V{y + h * 0.10} L{cx + 6.5},{py - 1} '
              f'Q{cx},{py + 4.5} {cx - 6.5},{py - 1} L{x - 8},{y + h * 0.10} Z" fill="url(#f)" filter="url(#ms)"/></g>')
        b += f'<circle cx="{cx}" cy="{py}" r="{r}" fill="{seal}" filter="url(#ms)"/>'
    elif glyph == "calendar":
        bh = h * 0.27
        b += (f'<g clip-path="url(#c)"><rect x="{x - 8}" y="{y - 8}" width="{w + 16}" height="{bh + 8}" fill="url(#f)" '
              f'filter="url(#ms)"/></g>')
        gx, gy = w * 0.235, (h - bh) * 0.30
        y0 = y + bh + (h - bh) * 0.34
        today = (1, 2)
        for row in range(2):
            for col in range(3):
                if (row, col) != today:
                    b += (f'<circle cx="{cx + (col - 1) * gx:.2f}" cy="{y0 + row * gy:.2f}" r="{r * 0.42:.2f}" '
                          f'fill="{minor}" fill-opacity="{mop}"/>')
        b += (f'<circle cx="{cx + (today[1] - 1) * gx:.2f}" cy="{y0 + today[0] * gy:.2f}" r="{r * 0.72:.2f}" '
              f'fill="{seal}" filter="url(#ms)"/>')
    else:
        hy = y + h * 0.40
        sy = hy + r + h * 0.075
        sw = w * 0.31
        fill = seal if body == "wax" else "url(#b)"
        b += (f'<g clip-path="url(#c)"><path d="M{cx - sw},{y + h + 12} V{sy + sw * 0.9} Q{cx - sw},{sy} {cx},{sy} '
              f'Q{cx + sw},{sy} {cx + sw},{sy + sw * 0.9} V{y + h + 12} Z" fill="{fill}" filter="url(#ms)"/></g>')
        b += f'<circle cx="{cx}" cy="{hy}" r="{r}" fill="{seal}" filter="url(#ms)"/>'
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128">'
            f'<defs>{defs}</defs>{b}</svg>')


# ------------------------------------------------------------------------------------------- the top bar, 16 grid
def sym(kind, fg, unread=False):
    letter = f'<rect x="1" y="2.5" width="14" height="11" rx="2.5" fill="{fg}" mask="url(#m)"/>'
    white = '<rect width="16" height="16" fill="#fff"/>'
    badge_cut = '<circle cx="13.2" cy="3.4" r="3.6" fill="#000"/>' if unread else ""
    if kind == "today":  # today's: an outline, the flap and the folds, the seal
        b = (f'<rect x="1.75" y="3.25" width="12.5" height="9.5" rx="1.5" fill="none" stroke="{fg}" stroke-width="1.5"/>'
             f'<path d="M2,3.6 L8,8.4 L14,3.6 M2,12.4 L6,9 M14,12.4 L10,9" fill="none" stroke="{fg}" stroke-width="1.2"/>'
             f'<circle cx="8" cy="9" r="2.3" fill="{fg}"/>')
    elif kind == "flap":  # a solid letter, the flap one cut line
        b = (f'<mask id="m">{white}<path d="M0.5,3.2 L8,9.2 L15.5,3.2" fill="none" stroke="#000" stroke-width="1.5" '
             f'stroke-linejoin="round"/>{badge_cut}</mask>{letter}')
    elif kind == "flap-seal":  # the flap cut, and the seal a hole at its point: the app icon in one colour
        b = (f'<mask id="m">{white}<path d="M0.5,2.6 L8,8.2 L15.5,2.6" fill="none" stroke="#000" stroke-width="1.3" '
             f'stroke-linejoin="round"/><circle cx="8" cy="8.6" r="2.4" fill="#000"/>{badge_cut}</mask>{letter}')
    elif kind == "outline":  # the desktop's own mail outline, rounder
        b = (f'<mask id="m">{white}{badge_cut}</mask><g mask="url(#m)">'
             f'<rect x="1.75" y="3.25" width="12.5" height="9.5" rx="2.2" fill="none" stroke="{fg}" stroke-width="1.5"/>'
             f'<path d="M2.4,4.2 L8,8.7 L13.6,4.2" fill="none" stroke="{fg}" stroke-width="1.5" stroke-linejoin="round"/></g>')
    elif kind == "outline-seal":  # an outline letter, nothing in it but the seal
        b = (f'<mask id="m">{white}{badge_cut}</mask><g mask="url(#m)">'
             f'<rect x="1.75" y="3.25" width="12.5" height="9.5" rx="2.2" fill="none" stroke="{fg}" stroke-width="1.5"/>'
             f'<circle cx="8" cy="8" r="2.4" fill="{fg}"/></g>')
    else:  # "notch": a solid letter, the flap a wedge cut from its top edge
        b = (f'<mask id="m">{white}<path d="M3.4,2 L8,6.4 L12.6,2 Z" fill="#000" stroke="#000" stroke-width="0.6" '
             f'stroke-linejoin="round"/>{badge_cut}</mask>{letter}')
    if unread:
        b += '<circle cx="13.2" cy="3.4" r="2.6" fill="#e01b24"/>'
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16">{b}</svg>'


SYMS = [("today", "today's"), ("flap", "1 flap cut"), ("flap-seal", "2 flap and seal cut"), ("notch", "3 flap notched"),
        ("outline", "4 outline"), ("outline-seal", "5 outline, seal")]


# ---------------------------------------------------------------------------------------------------------- the sheet
def render(s, side):
    return Image.open(io.BytesIO(bytes(resvg_py.svg_to_bytes(svg_string=s, width=side, height=side)))).convert("RGBA")


BGS = ("#fafafa", "#242424")


def trio(ground, wax, frame, body="tone"):
    W, H = 600, 170
    im = Image.new("RGBA", (W, 2 * H), "#c9c9c9")
    d = ImageDraw.Draw(im)
    for row, bg in enumerate(BGS):
        y0 = row * H
        d.rectangle((0, y0, W, y0 + H - 4), fill=bg)
        for i, g in enumerate(GLYPHS):
            s = icon(g, ground, wax, frame, body)
            im.alpha_composite(render(s, 128), (10 + i * 134, y0 + 19))
            im.alpha_composite(render(s, 48), (420 + i * 58, y0 + 30))
            im.alpha_composite(render(s, 16), (436 + i * 58, y0 + 110))
    return im


def main(out):
    out.mkdir(parents=True, exist_ok=True)
    font = ImageFont.load_default(size=18)
    rows = []
    for name, ground, wax in LOOKS:
        for frame, fname in (("mac", "the Mac"), ("gnome", "GNOME")):
            rows.append((f"{name}: {fname}", trio(ground, wax, frame)))
            for g in GLYPHS:
                (out / f"{ground}-{wax}-{frame}-{g}.svg").write_text(icon(g, ground, wax, frame))
            # Contacts' other body, the whole person in wax: kept beside the approved one (maintainer, 2026-12-29)
            (out / f"{ground}-{wax}-{frame}-contacts-wax.svg").write_text(icon("contacts", ground, wax, frame, "wax"))
    for k, _ in SYMS:
        (out / f"top-bar-{k}.svg").write_text(sym(k, "#2e3436"))
        (out / f"top-bar-{k}-unread.svg").write_text(sym(k, "#2e3436", True))
    cw, ch = rows[0][1].size
    n = len(LOOKS)
    sheet = Image.new("RGBA", (2 * (cw + 10) + 10, n * (ch + 36) + 250 + 330), "#c9c9c9")
    d = ImageDraw.Draw(sheet)
    for i, (label, im) in enumerate(rows):
        x, y = 10 + (i % 2) * (cw + 10), 6 + (i // 2) * (ch + 36)
        d.text((x, y), label, fill="#111", font=font)
        sheet.alpha_composite(im, (x, y + 26))

    # Contacts, the body's two ways, large
    y = n * (ch + 36) + 10
    d.text((10, y), "Contacts' body: a tone of the ground (left of each pair), or the whole person in wax (right)",
           fill="#111", font=font)
    for col, bg in enumerate(BGS):
        x0 = 10 + col * 610
        d.rectangle((x0, y + 28, x0 + 600, y + 230), fill=bg)
        for i, (ground, body) in enumerate((("ivory", "tone"), ("ivory", "wax"), ("ink", "tone"), ("ink", "wax"))):
            s = icon("contacts", ground, "red", "mac", body)
            sheet.alpha_composite(render(s, 112), (x0 + 8 + i * 148, y + 36))
            sheet.alpha_composite(render(s, 48), (x0 + 24 + i * 148, y + 160))
            sheet.alpha_composite(render(s, 16), (x0 + 84 + i * 148, y + 176))

    # the top bar: each candidate in a bar among neighbours, at 16 and 32, then enlarged, then with new mail
    y += 250
    d.text((10, y), "Top bar: " + ", ".join(label for _, label in SYMS) + " (16 and 32 pixels, enlarged, with new mail)",
           fill="#111", font=font)
    for col, (bg, fg) in enumerate((("#f0f0f0", "#2e3436"), ("#131313", "#ffffff"))):
        x0 = 10 + col * 610
        d.rectangle((x0, y + 28, x0 + 600, y + 300), fill=bg)
        for i, (k, _) in enumerate(SYMS):
            cx = x0 + 14 + i * 98
            sheet.alpha_composite(render(sym(k, fg), 16), (cx + 8, y + 44))
            sheet.alpha_composite(render(sym(k, fg), 32), (cx + 36, y + 36))
            sheet.alpha_composite(render(sym(k, fg), 16).resize((80, 80), Image.NEAREST), (cx, y + 84))
            sheet.alpha_composite(render(sym(k, fg, True), 16), (cx + 8, y + 184))
            sheet.alpha_composite(render(sym(k, fg, True), 32), (cx + 36, y + 176))
            sheet.alpha_composite(render(sym(k, fg, True), 16).resize((80, 80), Image.NEAREST), (cx, y + 214))
    sheet.save(out / "sheet.png")
    print(sheet.size)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
