#!/usr/bin/env python3
"""Draws Cera's icons (DESIGN.md, "The icon"): one dot of wax in three roles, Cera being Latin for wax. On Mail it is
the seal at the flap's point, on Calendar it is today among the days, on Contacts it is the person's head. Flat and
geometric: soft gradients and one soft shadow under what lies on the ground, no texture, and nothing pressed into the
dot (a letter in it read as the copyright sign). Approved by the maintainer on 2026-12-29.

Each launcher, Mail, Calendar and Contacts, is drawn on three grounds (Ivory, the default and the only one used for
branding; Ink; Red), its dot in red wax or violet (Red's dot is ivory), in two frames: GNOME's, each its own object with
a lower edge (a landscape letter, a page, a portrait card), and the Mac's, all three in Apple's rounded square. All are
offered under App Icon on Linux; the Mac has its rounded square only. The Dev build's dot is blue on the same drawings.
And the one-colour icon for the top bar, the menu bar and notifications: a solid letter with its flap cut as one line.
On the family's pattern (Vox Nubis's draw.py, Verso's app-icon.py): SVG written as text on the 128 grid, no fonts, the
symbolic icon one path.

    linux/packaging/icons/draw.py [OUT_DIR]          (default: this folder)
    linux/packaging/icons/draw.py --sheet FILE.png [mail|calendar|contacts ...]   every look of the launchers named
                                                     (all three by default) side by side, at 128, 48 and 16 pixels and
                                                     16 to 48 enlarged, and the top bar icon's states, for looking at
                                                     a change
    linux/packaging/icons/draw.py --meet-sheet FILE.png   Meet's icon concepts beside the three launchers, to choose

writes:
    dev.hviid.Cera.svg                 the Linux app icon: Ivory, its dot red, in GNOME's frame (the landscape letter)
    dev.hviid.Cera-<look>.svg          the other looks: the ground (ivory, ink, red), -violet for the violet dot,
                                       -rounded for the Mac's frame (ink, ivory-violet, ink-violet-rounded, red, ...)
    dev.hviid.Cera.Calendar.svg, dev.hviid.Cera.Calendar-<look>.svg, and .Contacts the same: Calendar's page of days
                                       and Contacts' card, in every look
    dev.hviid.Cera.Dev[.Calendar|.Contacts][-<ground>][-rounded].svg   the Dev build's: the same drawings with a blue
                                       dot, which marks a build run from the checkout
    picture/dev.hviid.Cera[.Calendar|.Contacts][-rounded].svg   the pictures: Ivory, its dot red, the same drawing as
                                       the icon, for where it is shown as a picture (the website, the release page, a
                                       listing); -rounded is the rounded square. Never installed as an icon
    dev.hviid.Cera-symbolic.svg        the letter, solid, its flap one cut line, 16 by 16
    dev.hviid.Cera-{unread,sign-in,offline}-symbolic.svg   the tray's states: a red dot at the upper right, the letter
                                       cut away round it; an amber disc with an exclamation mark (both in the
                                       desktop's own colours); the whole icon faded
    cera-archive-symbolic.svg, cera-tag-symbolic.svg   Mail's Archive (a lidded box, an arrow down into it) and Label As
                                       (a tag), in Adwaita's ink on the 16 pixel grid
    dev.hviid.Cera-tray.svg, dev.hviid.Cera-tray-{unread,sign-in,offline}.svg   the same in colour, for Preferences,
                                       General: Colour Icon: Mail's Ivory letter with its red seal, a red dot, an amber
                                       disc with an exclamation mark, faded

The Mac's app icon is Ivory in the rounded square (`-ivory-rounded`), in the light and the dark appearance alike
(maintainer, 2026-12-29); the Mac's assets are made from these drawings by `mac/make-icons.py` into `mac/Icons/`
(DESIGN.md, "The icon").

Contacts' other body, the whole person in the dot's wax (`icon(..., body="wax")`), is kept here, as the maintainer asked
(2026-12-29), and drawn on the sheet; it is written to no file and not offered under App Icon.

Needs shapely (the symbolic icon), and Pillow and resvg-py for the sheet, in a virtual environment
(`pip install shapely pillow resvg-py`).
"""
import math
import sys
from pathlib import Path

NOTE = ("Cera's icon: one dot of wax (DESIGN.md, \"The icon\"). Drawn for Cera, under its license. "
        "Never Proton's shapes.")

# --------------------------------------------------------------------------------------------- the grounds and the wax

IVORY = "#fbf3e6"

# The dot's wax, light and dark (its gradient runs from the upper left). Red is sealing wax's; violet is Proton's
# (`#6d4aff`, its colour on the dot only and never a violet ground, as a violet envelope is Proton Mail's shape); blue
# is the Dev build's (a build run from the checkout, `dev.hviid.Cera.Dev`), so it is never taken for the release beside
# it and nothing is added to the drawing. Blue is not offered under App Icon: the Dev build shows it on every ground.
WAX = {"red": ("#ff7a5c", "#c62a26"), "violet": ("#9a82ff", "#6d4aff"), "dev": ("#6cbcf5", "#1c74c4")}
OFFERED_WAXES = ("red", "violet")

# Each ground: its top and bottom; the fold (Mail's flap, Calendar's band) top and bottom; Contacts' body top and
# bottom; the dot's own colour (None: the wax's); Calendar's other days and their opacity; GNOME's lower edge; the line
# that holds the ground on a background of its own colour, and its opacity.
GROUNDS = {
    "ivory": ("#fdf6e9", "#ebdcc1", "#ffffff", "#faf2e3", "#dac7a4", "#c8b28b", None, "#b3a180", 0.8, "#c7b592",
              "#b5a280", 0.6),
    "ink": ("#322d3a", "#17151b", "#4c4658", "#363141", "#70697d", "#58516a", None, "#8f889b", 0.65, "#0c0b0e",
            "#ffffff", 0.13),
    "red": ("#f4604a", "#b3241f", "#ff9a82", "#f56a52", "#ff9a82", "#f56a52", IVORY, IVORY, 0.5, "#7d1612",
            "#ffffff", 0.0),
}
GROUND_ORDER = ("ivory", "ink", "red")
GLYPHS = ("mail", "calendar", "contacts")

# GNOME's frame: each launcher's object, x, y, width and height on the 128 grid, drawn to fill the square with no empty
# margin round it (maintainer, 2026-12-29 and 2026-12-30): the icons beside Cera's in a dash or an app grid (Proton's,
# Claude's, Discord's) fill theirs, and GNOME's margin made Cera's sit small among them. Mail's letter spans the whole
# width, Calendar's page and Contacts' card, with their lower edge, the whole height, each kept in the proportions
# approved (the letter about 1.45 to 1, the page square, the card 0.92 to 1). The lower edge is EDGE_DEPTH more, and no
# shadow falls outside the square.
OBJECTS = {"mail": (0, 17, 128, 88), "calendar": (3, 0, 122, 122), "contacts": (8, 0, 112, 122)}
EDGE_DEPTH = 6
CORNER = 16

# The top bar's colour icon keeps the letter as first drawn, on GNOME's grid, as its badges are placed round it.
TRAY_LETTER = ((8, 24, 112, 80), 5, 13)

# Linux's rounded square (the -rounded looks under App Icon): the whole square, as the launchers beside it fill theirs.
FULL_SQUARE = (64.0, 64.0, 64.0)

# The Mac's frame: Apple's rounded square, its centre and half its side on the 128 grid (Apple's grid: 824 on 1024 is
# 103 here, drawn a touch larger so its edges fall on whole pixels at 32).
APPLE = (64.0, 64.0, 52.0)

# Every look offered: a ground and its dot's wax. Red's dot is ivory whatever wax is chosen.
LOOKS = [("ivory", "red"), ("ivory", "violet"), ("ink", "red"), ("ink", "violet"), ("red", "red")]
FRAMES = ("gnome", "mac")
DEFAULT = ("ivory", "red", "gnome")  # the maintainer's choice, 2026-12-29, on Linux in the light and dark styles

# The three launchers (DESIGN.md, "Calendar and Contacts have launchers of their own"): what each holds, and its icon's
# name, every look's file named from it.
APPS = {"mail": "dev.hviid.Cera", "calendar": "dev.hviid.Cera.Calendar", "contacts": "dev.hviid.Cera.Contacts"}


def picture(glyph, frame="gnome"):
    """Ivory's launcher, its dot red: the icon itself, which fills its square, for where it is shown as a picture."""
    return icon(glyph, "ivory", "red", frame)


def squircle(cx, cy, half, n=5.0, steps=128):
    """Apple's rounded square, a superellipse of degree five (its corners a continuous curve, not a circle's arc), as
    SVG path data."""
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


def svg(body, defs):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">\n'
            f'  <!-- {NOTE} -->\n  <defs>{defs}</defs>\n  {body}\n</svg>\n')


def drawing(glyph, ground, wax="red", frame="gnome", body="tone", extra="", square=APPLE, letter=None):
    """The body and the definitions of a launcher's look; `extra` is drawn over it (the tray's badges). The Mac's frame
    is `square` (Apple's grid and its shadow by default, as `mac/make-icons.py` draws it; Linux's launchers pass
    FULL_SQUARE); `letter` is another object for Mail (the tray's), with its lower edge and corner. Only Apple's grid
    has the soft shadow round the ground: the other frames reach the square's edge, where it would be cut."""
    edge_depth, corner = EDGE_DEPTH, CORNER
    t0, t1, f0, f1, b0, b1, seal, minor, mop, edge, line, lop = GROUNDS[ground]
    defs = grad("g", t0, t1) + grad("f", f0, f1) + grad("b", b0, b1)
    if seal is None or wax == "dev":
        defs += grad("w", *WAX[wax], 0.2, 0, 0.8, 1)
        seal = "url(#w)"
    if frame == "mac":
        cx0, cy0, half = square
        x, y, w, h = cx0 - half, cy0 - half, 2 * half, 2 * half
        shape = squircle(cx0, cy0, half)
        under = ""
    else:
        if letter:
            (x, y, w, h), edge_depth, corner = letter
        else:
            x, y, w, h = OBJECTS[glyph]
        shape = rrect(x, y, w, h, corner)
        under = f'<path d="{rrect(x, y + edge_depth, w, h, corner)}" fill="{edge}"/>'
    shadow = ' filter="url(#ts)"' if frame == "mac" and square == APPLE or letter else ""
    cx = x + w / 2
    defs += (f'<clipPath id="c"><path d="{shape}"/></clipPath>'
             '<filter id="ts" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="2" '
             'stdDeviation="2.2" flood-color="#000" flood-opacity="0.26"/></filter>'
             '<filter id="ms" x="-30%" y="-30%" width="160%" height="170%"><feDropShadow dx="0" dy="1.6" '
             'stdDeviation="1.7" flood-color="#000" flood-opacity="0.28"/></filter>')
    b = f'<g{shadow}>{under}<path d="{shape}" fill="url(#g)"/></g>'
    if lop:
        # Half a unit inside the ground's edge, so the line does not widen the outline by half a pixel.
        inner = squircle(*square[:2], square[2] - 0.5) if frame == "mac" else rrect(x + 0.5, y + 0.5, w - 1, h - 1, corner - 0.5)
        b += f'<path d="{inner}" fill="none" stroke="{line}" stroke-opacity="{lop}" stroke-width="1"/>'
    r = 0.135 * min(w, h) + 1
    if glyph == "mail":
        py = y + h * 0.56
        b += (f'<g clip-path="url(#c)"><path d="M{x - 8},{y - 2} H{x + w + 8} V{y + h * 0.10:.2f} L{cx + 6.5},{py - 1:.2f} '
              f'Q{cx},{py + 4.5:.2f} {cx - 6.5},{py - 1:.2f} L{x - 8},{y + h * 0.10:.2f} Z" fill="url(#f)" '
              f'filter="url(#ms)"/></g>')
        b += f'<circle cx="{cx}" cy="{py:.2f}" r="{r:.2f}" fill="{seal}" filter="url(#ms)"/>'
    elif glyph == "calendar":
        bh = h * 0.27
        b += (f'<g clip-path="url(#c)"><rect x="{x - 8}" y="{y - 8}" width="{w + 16}" height="{bh + 8:.2f}" '
              f'fill="url(#f)" filter="url(#ms)"/></g>')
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
        b += (f'<g clip-path="url(#c)"><path d="M{cx - sw:.2f},{y + h + 12} V{sy + sw * 0.9:.2f} Q{cx - sw:.2f},{sy:.2f} '
              f'{cx},{sy:.2f} Q{cx + sw:.2f},{sy:.2f} {cx + sw:.2f},{sy + sw * 0.9:.2f} V{y + h + 12} Z" fill="{fill}" '
              f'filter="url(#ms)"/></g>')
        b += f'<circle cx="{cx}" cy="{hy:.2f}" r="{r:.2f}" fill="{seal}" filter="url(#ms)"/>'
    return b + extra, defs


def icon(glyph, ground, wax="red", frame="gnome", body="tone", square=FULL_SQUARE):
    """A launcher's look as SVG. `body` is Contacts': "tone" (a tone of the ground, approved) or "wax" (the whole
    person in the dot's wax, kept and not offered). `square` is the rounded square's: Linux's whole square by default;
    `mac/make-icons.py` passes APPLE, Apple's grid with its shadow."""
    return svg(*drawing(glyph, ground, wax, frame, body, square=square))


def look_name(ground, wax, frame):
    """A look's name after the launcher's: the ground, -violet for a violet dot (not on Red, whose dot is ivory), and
    -rounded for the Mac's frame."""
    violet = wax == "violet" and ground != "red"
    return ground + ("-violet" if violet else "") + ("-rounded" if frame == "mac" else "")


def file_name(ground, wax, frame, what="mail"):
    """The file of a look, named from its launcher's icon (`dev.hviid.Cera.Calendar-ink-violet.svg`); the default look
    is the launcher's own name. The Dev build's (`dev.hviid.Cera.Dev`, `dev.hviid.Cera.Dev.Calendar`) are named for it,
    its wax being its own."""
    if wax == "dev":
        app = APPS[what].replace("dev.hviid.Cera", "dev.hviid.Cera.Dev", 1)
        name = look_name(ground, "red", frame)
        return f"{app}.svg" if name == "ivory" else f"{app}-{name}.svg"
    name = look_name(ground, wax, frame)
    return f"{APPS[what]}.svg" if name == "ivory" else f"{APPS[what]}-{name}.svg"


# Every file: each look in each frame for each launcher, and the Dev build's, each ground in each frame.
FILES = [(ground, wax, frame, what) for what in APPS for ground, wax in LOOKS for frame in FRAMES]
DEV_FILES = [(ground, "dev", frame, what) for what in APPS for ground in GROUND_ORDER for frame in FRAMES]


# ------------------------------------------------------------------------------------------------- the symbolic icon
#
# A solid letter, its flap cut as one line (candidate 1 of the round 3 sheet, approved 2026-12-29): read as mail at 16
# pixels in the bar's own colour, with no seal in it, as a dot in a letter at 16 pixels is read as the copyright sign or
# a camera. One evenodd path, as GTK draws symbolic icons with a renderer that ignores masks; KDE's stylesheet, so
# Plasma's tray draws it in its text colour (DESIGN.md, "The tray and the menu bar item"). The letter's top and bottom
# edges are on whole pixels (3 and 14), its sides one pixel in.

def path_of(shape):
    """A shapely shape as SVG path data, its holes as sub-paths (for `fill-rule="evenodd"`)."""
    polygons = list(shape.geoms) if hasattr(shape, "geoms") else [shape]

    def ring(coordinates):
        return "M " + " L ".join(f"{px:.2f} {py:.2f}" for px, py in list(coordinates)[:-1]) + " Z"

    rings = []
    for polygon in polygons:
        rings.append(ring(polygon.exterior.coords))
        rings.extend(ring(hole.coords) for hole in polygon.interiors)
    return " ".join(rings)


BADGES = ("unread", "sign-in", "offline")


def letter_shape():
    """The letter, 14 by 11 with corners of 2.5, less its flap's line, 1.5 wide, from beyond its left edge down to a
    point at the middle and up beyond its right."""
    from shapely.geometry import LineString, box

    letter = box(3.5, 5.5, 12.5, 11.5).buffer(2.5, quad_segs=12)  # 1..15 by 3..14
    flap = LineString([(0.5, 3.7), (8, 9.7), (15.5, 3.7)]).buffer(0.75, quad_segs=8, join_style="round")
    return letter.difference(flap)


def symbolic_icon(badge=None):
    """`badge` is the tray's state (DESIGN.md, "The tray and the menu bar item"): a dot at the top right for unread
    mail that notifies, the letter cut away round it; the family's exclamation mark in a disc at the bottom right while
    an account must sign in again; the whole icon faded while Proton cannot be reached."""
    from shapely.geometry import Point, box

    shape = letter_shape()
    fill = "fill:currentColor"
    # The badge is a path of its own in the desktop's own red or amber, the letter in the bar's colour: GNOME's
    # symbolic recolouring fills `.error` and `.warning` with the shell's error and warning colours, Plasma's
    # `current-color-scheme` stylesheet fills `ColorScheme-NegativeText` and `NeutralText` with its scheme's. So new
    # mail is a red dot on the one-colour icon too, seen at a glance (DESIGN.md, "The tray and the menu bar item").
    badge_path = ""
    if badge == "unread":
        spot = Point(12.5, 3.5)
        shape = shape.difference(spot.buffer(3.6, quad_segs=12))
        dot = spot.buffer(2.6, quad_segs=12).simplify(0.01)
        badge_path = f'\n  <path class="ColorScheme-NegativeText error" style="{fill}" d="{path_of(dot)}"/>'
    elif badge == "sign-in":
        spot = Point(12.5, 12.5)
        mark = box(11.9, 10.4, 13.1, 12.9).union(box(11.9, 13.6, 13.1, 14.8))
        shape = shape.difference(spot.buffer(4.2, quad_segs=12))
        disc = spot.buffer(3.2, quad_segs=12).difference(mark).simplify(0.01)
        badge_path = f'\n  <path class="ColorScheme-NeutralText warning" style="{fill}" fill-rule="evenodd" d="{path_of(disc)}"/>'
    elif badge == "offline":
        fill += ";fill-opacity:0.45"
    shape = shape.simplify(0.01)
    sheet = ".ColorScheme-Text { color:#2e3436; } .ColorScheme-NegativeText { color:#da4453; } .ColorScheme-NeutralText { color:#f67400; }"
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16">
  <style type="text/css" id="current-color-scheme">{sheet}</style>
  <path class="ColorScheme-Text" style="{fill}" fill-rule="evenodd" d="{path_of(shape)}"/>{badge_path}
</svg>
'''


# ------------------------------------------------------------------------------------------------- Mail's action icons
#
# Cera's own symbolic icons for two Mail actions the icon themes draw badly or not at all (DESIGN.md, "Icons"): Archive,
# a lidded box with a downward arrow as Proton, Gmail, Apple Mail and Thunderbird show it (Adwaita's own reads as a grid
# or a calendar, Breeze has none that is not a package), and Label As, a tag as Proton's own icon for labels is (Adwaita
# has none, and its bookmark reads as "save for later"). Drawn for the 16 pixel grid GNOME's and Breeze's symbolic icons
# share: lines on whole pixels (Archive's two pixels), one evenodd path in Adwaita's #2e3436, which GTK recolours.

ADWAITA_INK = "#2e3436"


def symbolic_svg(shape):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16">\n'
            f'  <path fill="{ADWAITA_INK}" fill-rule="evenodd" d="{path_of(shape.simplify(0.01))}"/>\n</svg>\n')


def archive_icon():
    """A solid lid over a box with a pixel between them, an arrow pointing down into it; the lid is wider than the box by
    a pixel each side. The lines are two pixels, on whole pixels, so the icon is crisp at 16."""
    from shapely.geometry import box, Polygon

    lid = box(2, 3, 14, 4).buffer(1, quad_segs=6)  # 1..15 by 2..5, corners rounded
    drawer = box(2, 6, 14, 14).difference(box(4, 6, 12, 12))  # walls and floor two pixels thick, on whole pixels
    arrow = box(7, 7, 9, 9).union(Polygon([(5, 9), (11, 9), (8, 11.6)]))
    return symbolic_svg(lid.union(drawer).union(arrow))


def tag_icon():
    """A tag, its point at the top left and a hole beside it, as Proton draws a label."""
    from shapely.affinity import rotate, translate
    from shapely.geometry import Point, Polygon

    body = Polygon([(0, 0), (3.6, -3.6), (13.2, -3.6), (13.2, 3.6), (3.6, 3.6)]).buffer(-0.5, join_style=1).buffer(0.5, quad_segs=8)
    tag = body.difference(Point(4.3, 0).buffer(1.15, quad_segs=12))
    tag = rotate(tag, 45, origin=(0, 0))
    left, bottom, right, top = tag.bounds
    tag = translate(tag, 8 - (left + right) / 2, 8 - (bottom + top) / 2)
    return symbolic_svg(tag)


def tray_colour_icon(badge=None):
    """The top bar icon in colour (Preferences, General: Colour Icon): Mail's Ivory letter with its red seal, as the app
    icon has it; the tray's states as the symbolic icon has them, a badge cut clear of the paper by a ring in the bar's
    dark: a red dot at the top right for unread mail that notifies (brighter than the seal's wax, so it is not taken for
    it), an amber disc with an exclamation mark at the bottom right while an account must sign in again, the whole icon
    faded while Proton cannot be reached."""
    extra = ""
    if badge == "unread":
        extra = ('<circle cx="108" cy="30" r="19" fill="#1e1e1e" fill-opacity="0.55"/>'
                 '<circle cx="108" cy="30" r="15" fill="#e5242b"/>')
    elif badge == "sign-in":
        extra = ('<circle cx="104" cy="92" r="26" fill="#1e1e1e" fill-opacity="0.55"/>'
                 '<circle cx="104" cy="92" r="22" fill="#f5a30a"/>'
                 '<rect x="99.5" y="77" width="9" height="19" rx="4.5" fill="#ffffff"/>'
                 '<circle cx="104" cy="105" r="5" fill="#ffffff"/>')
    body, defs = drawing("mail", "ivory", "red", "gnome", extra=extra, letter=TRAY_LETTER)
    if badge == "offline":
        body = f'<g opacity="0.45">{body}</g>'
    return svg(body, defs)


# -------------------------------------------------------------------------------------- Meet's icon, concepts to choose
#
# Meet's own launcher (the maintainer, 2027-01-01, D-0097): in Cera's family, the one dot of wax in a meeting's role,
# never Proton's camera. These are the concepts the maintainer chooses from (`--meet-sheet FILE.png`); none is written
# as an icon file until one is chosen. Each is drawn as the launchers are: on the three grounds, in GNOME's frame (its
# own object with a lower edge) and the Mac's rounded square, the dot the only wax.
#   tiles   a screen of four people, the dot the head of the one in the upper left: a meeting's grid, you in it
#   table   people round a table, the dot the one speaking among them: as Calendar's today among the days
#   two     two people side by side on a screen, the dot the head of one: a meeting of two
#   voice   the dot on a screen with the sound going out either side: the dot speaking
#   bubble  a speech bubble, the dot in it: the dot speaking, the bubble the object

MEET_CONCEPTS = ("tiles", "table", "two", "voice", "bubble")
MEET_NAMES = {"tiles": "A, tiles: you in a meeting's grid", "table": "B, table: the one speaking among the others",
              "two": "C, two: a meeting of two", "voice": "D, voice: the dot speaking",
              "bubble": "E, bubble: the dot speaking in a bubble"}
# GNOME's frame for each: a landscape screen (the letter's width, a little taller), a round table's square, a bubble.
MEET_OBJECTS = {"tiles": (0, 12, 128, 96), "table": (3, 0, 122, 122), "two": (0, 12, 128, 96), "voice": (0, 12, 128, 96),
                "bubble": (0, 4, 128, 100)}


def bubble_path(x, y, w, h, r, tail=22):
    """A rounded rectangle with a tail down from its lower left: the speech bubble's outline."""
    tx = x + w * 0.24
    return (f"M{x + r},{y} H{x + w - r} Q{x + w},{y} {x + w},{y + r} V{y + h - r} Q{x + w},{y + h} {x + w - r},{y + h} "
            f"H{tx + tail * 0.9:.2f} L{tx - tail * 0.35:.2f},{y + h + tail * 0.8:.2f} L{tx:.2f},{y + h} "
            f"H{x + r} Q{x},{y + h} {x},{y + h - r} V{y + r} Q{x},{y} {x + r},{y}Z")


def meet_concept(concept, ground, wax="red", frame="gnome", square=FULL_SQUARE):
    """A concept of Meet's launcher as SVG, in the launchers' grounds and frames."""
    t0, t1, f0, f1, b0, b1, seal, minor, mop, edge, line, lop = GROUNDS[ground]
    defs = grad("g", t0, t1) + grad("f", f0, f1) + grad("b", b0, b1)
    if seal is None or wax == "dev":
        defs += grad("w", *WAX[wax], 0.2, 0, 0.8, 1)
        seal = "url(#w)"
    if frame == "mac":
        cx0, cy0, half = square
        x, y, w, h = cx0 - half, cy0 - half, 2 * half, 2 * half
        shape = squircle(cx0, cy0, half)
        under = ""
    else:
        x, y, w, h = MEET_OBJECTS[concept]
        shape = bubble_path(x, y, w, h, CORNER) if concept == "bubble" else rrect(x, y, w, h, CORNER)
        under = f'<path d="{shape}" fill="{edge}" transform="translate(0,{EDGE_DEPTH})"/>'
    shadow = ' filter="url(#ts)"' if frame == "mac" and square == APPLE else ""
    defs += (f'<clipPath id="c"><path d="{shape}"/></clipPath>'
             '<filter id="ts" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="2" '
             'stdDeviation="2.2" flood-color="#000" flood-opacity="0.26"/></filter>'
             '<filter id="ms" x="-30%" y="-30%" width="160%" height="170%"><feDropShadow dx="0" dy="1.6" '
             'stdDeviation="1.7" flood-color="#000" flood-opacity="0.28"/></filter>')
    b = f'<g{shadow}>{under}<path d="{shape}" fill="url(#g)"/></g>'
    if lop:
        inner = (squircle(*square[:2], square[2] - 0.5) if frame == "mac"
                 else shape if concept == "bubble" else rrect(x + 0.5, y + 0.5, w - 1, h - 1, CORNER - 0.5))
        b += f'<path d="{inner}" fill="none" stroke="{line}" stroke-opacity="{lop}" stroke-width="1"/>'
    if frame == "mac":  # inside Apple's square, the drawing sits in a landscape area as on GNOME's screen
        x, y, w, h = x + w * 0.06, y + h * 0.14, w * 0.88, h * 0.72
    cx, cy = x + w / 2, y + h / 2
    r = 0.135 * min(w, h) + 1

    def person(px, py, size, head, body_fill, clip=True):
        """A head and shoulders, as on Contacts' card: `py` is the head's centre, `size` its radius."""
        sy = py + size + size * 0.45
        sw = size * 1.75
        bottom = py + size * 4.2
        out = (f'<path d="M{px - sw:.2f},{bottom:.2f} V{sy + sw * 0.9:.2f} Q{px - sw:.2f},{sy:.2f} {px:.2f},{sy:.2f} '
               f'Q{px + sw:.2f},{sy:.2f} {px + sw:.2f},{sy + sw * 0.9:.2f} V{bottom:.2f} Z" fill="{body_fill}" '
               f'filter="url(#ms)"/>')
        out += f'<circle cx="{px:.2f}" cy="{py:.2f}" r="{size:.2f}" fill="{head}" filter="url(#ms)"/>'
        return out

    if concept == "tiles":
        gap = w * 0.045
        tw, th = (w - 3 * gap) / 2, (h - 3 * gap) / 2
        for row in range(2):
            for col in range(2):
                tx, ty = x + gap + col * (tw + gap), y + gap + row * (th + gap)
                b += f'<path d="{rrect(tx, ty, tw, th, 6)}" fill="url(#f)"/>'
                b += f'<clipPath id="t{row}{col}"><path d="{rrect(tx, ty, tw, th, 6)}"/></clipPath>'
                you = (row, col) == (0, 0)
                head = seal if you else minor
                b += (f'<g clip-path="url(#t{row}{col})"{"" if you else f" opacity=\"{mop}\""}>'
                      f'{person(tx + tw / 2, ty + th * 0.42, th * (0.2 if you else 0.17), head, "url(#b)" if you else minor)}</g>')
    elif concept == "table":
        ring = min(w, h) * 0.30
        for i in range(6):
            a = -math.pi / 2 + i * math.pi / 3
            px, py = cx + ring * math.cos(a), cy + ring * math.sin(a)
            if i == 0:
                continue
            b += f'<circle cx="{px:.2f}" cy="{py:.2f}" r="{r * 0.46:.2f}" fill="{minor}" fill-opacity="{mop}"/>'
        b += f'<circle cx="{cx:.2f}" cy="{cy - ring:.2f}" r="{r * 0.72:.2f}" fill="{seal}" filter="url(#ms)"/>'
    elif concept == "two":
        b += f'<g clip-path="url(#c)">'
        b += person(cx - w * 0.2, cy - h * 0.08, r * 0.95, seal, "url(#b)")
        b += f'<g opacity="{max(mop, 0.75)}">{person(cx + w * 0.2, cy - h * 0.08, r * 0.8, minor, minor)}</g>'
        b += '</g>'
    elif concept == "voice":
        b += f'<circle cx="{cx:.2f}" cy="{cy:.2f}" r="{r:.2f}" fill="{seal}" filter="url(#ms)"/>'
        for k, (rad, width) in enumerate(((r * 1.75, r * 0.34), (r * 2.55, r * 0.34))):
            for side in (-1, 1):
                a0, a1 = math.radians(-40), math.radians(40)
                sx, sy = cx + side * rad * math.cos(a0), cy + rad * math.sin(a0)
                ex, ey = cx + side * rad * math.cos(a1), cy + rad * math.sin(a1)
                b += (f'<path d="M{sx:.2f},{sy:.2f} A{rad:.2f},{rad:.2f} 0 0 {1 if side > 0 else 0} {ex:.2f},{ey:.2f}" '
                      f'fill="none" stroke="{minor}" stroke-opacity="{mop if k else min(1, mop + 0.15)}" '
                      f'stroke-width="{width:.2f}" stroke-linecap="round"/>')
    else:  # bubble
        b += f'<circle cx="{cx:.2f}" cy="{cy:.2f}" r="{r * 1.05:.2f}" fill="{seal}" filter="url(#ms)"/>'
    return svg(b, defs)


def meet_sheet(target: Path):
    """Meet's concepts, each beside Cera's three launchers, on GNOME's light and dark backgrounds: Ivory at 128, 48 and
    16 pixels and 16 and 32 enlarged, then in Ink and Red, and in the Mac's rounded square, at 48 and 16."""
    from PIL import Image, ImageDraw, ImageFont

    font = ImageFont.load_default(size=18)
    cell, zoom = 138, 80
    width = 10 + 4 * cell + 16 + 4 * 56 + 16 + 2 * (zoom + 8) + 16 + 6 * 60 + 10
    block = 36 + 2 * 150
    page = Image.new("RGBA", (width, 40 + len(MEET_CONCEPTS) * block), "#c9c9c9")
    draw = ImageDraw.Draw(page)
    draw.text((14, 10), "Meet's own icon: five concepts beside Mail, Calendar and Contacts. Right: in Ink and Red, "
              "then the Mac's square (Ivory, Ink, Red)", fill="#111", font=font)
    top = 40
    for concept in MEET_CONCEPTS:
        draw.text((14, top + 8), MEET_NAMES[concept], fill="#111", font=font)
        for row, background in enumerate(BACKGROUNDS):
            y0 = top + 36 + row * 150
            draw.rectangle((0, y0, width, y0 + 146), fill=background)
            sources = [icon(what, "ivory") for what in GLYPHS] + [meet_concept(concept, "ivory")]
            for i, source in enumerate(sources):
                page.alpha_composite(render(source, 128), (10 + i * cell, y0 + 9))
                x = 10 + 4 * cell + 16 + i * 56
                page.alpha_composite(render(source, 48), (x, y0 + 20))
                page.alpha_composite(render(source, 16), (x + 16, y0 + 100))
            x = 10 + 4 * cell + 16 + 4 * 56 + 16
            for k, side in enumerate((16, 32)):
                page.alpha_composite(render(sources[3], side).resize((zoom, zoom), Image.NEAREST),
                                     (x + k * (zoom + 8), y0 + 30))
            x += 2 * (zoom + 8) + 16
            others = [("ink", "gnome"), ("red", "gnome"), ("ivory", "mac"), ("ink", "mac"), ("red", "mac")]
            for k, (ground, frame) in enumerate(others):
                source = meet_concept(concept, ground, "red", frame)
                page.alpha_composite(render(source, 48), (x + k * 60, y0 + 20))
                page.alpha_composite(render(source, 16), (x + k * 60 + 16, y0 + 100))
        top += block
    target.parent.mkdir(parents=True, exist_ok=True)
    page.convert("RGB").save(target)
    print(f"wrote {target}")


# ------------------------------------------------------------------------------------------------------------ the sheet

BACKGROUNDS = ("#fafafb", "#222226")


def render(source, side):
    import io

    import resvg_py
    from PIL import Image
    return Image.open(io.BytesIO(bytes(resvg_py.svg_to_bytes(svg_string=source, width=side, height=side)))).convert("RGBA")


def sheet(target: Path, apps=GLYPHS):
    """Every look of the launchers named (Mail, Calendar and Contacts by default), a row for each look and frame, on
    GNOME's light and dark backgrounds: at 128 and 48 and 16 pixels, and at 16, 24, 32 and 48 enlarged pixel for pixel;
    then Contacts' two bodies, and, with Mail, the top bar icon's states, symbolic and in colour."""
    from PIL import Image, ImageDraw, ImageFont

    font = ImageFont.load_default(size=17)
    zoom = 96  # each enlarged size drawn 96 wide
    cell = 134
    width = 10 + len(apps) * cell + 20 + len(apps) * 58 + 20 + 4 * (zoom + 8) * len(apps) + 10
    rows = [(ground, wax, frame) for ground, wax in LOOKS for frame in FRAMES]
    looks_height = len(rows) * (34 + 2 * 150)
    extra = 300 + (320 if "mail" in apps else 0)
    page = Image.new("RGBA", (width, looks_height + extra), "#c9c9c9")
    draw = ImageDraw.Draw(page)
    top = 0
    for ground, wax, frame in rows:
        title = f"{ground.title()}{', violet dot' if look_name(ground, wax, frame).count('violet') else ''}: " \
                f"{'the Mac' if frame == 'mac' else 'GNOME'} ({look_name(ground, wax, frame)})"
        draw.text((14, top + 8), title, fill="#111", font=font)
        for row, background in enumerate(BACKGROUNDS):
            y0 = top + 34 + row * 150
            draw.rectangle((0, y0, width, y0 + 146), fill=background)
            for i, what in enumerate(apps):
                source = icon(what, ground, wax, frame)
                page.alpha_composite(render(source, 128), (10 + i * cell, y0 + 9))
                x = 10 + len(apps) * cell + 20 + i * 58
                page.alpha_composite(render(source, 48), (x, y0 + 20))
                page.alpha_composite(render(source, 16), (x + 16, y0 + 100))
                for k, side in enumerate((16, 24, 32, 48)):
                    x = 10 + len(apps) * cell + 20 + len(apps) * 58 + 20 + (i * 4 + k) * (zoom + 8)
                    page.alpha_composite(render(source, side).resize((zoom, zoom), Image.NEAREST), (x, y0 + 25))
        top += 34 + 2 * 150
    draw.text((14, top + 8), "Contacts' body: a tone of the ground (approved), or the whole person in wax (kept, not offered)",
              fill="#111", font=font)
    for col, background in enumerate(BACKGROUNDS):
        x0 = 10 + col * (width // 2)
        draw.rectangle((x0, top + 34, x0 + width // 2 - 20, top + 290), fill=background)
        for i, (ground, frame, body) in enumerate((("ivory", "gnome", "tone"), ("ivory", "gnome", "wax"), ("ink", "mac", "tone"), ("ink", "mac", "wax"))):
            source = icon("contacts", ground, "red", frame, body)
            page.alpha_composite(render(source, 128), (x0 + 10 + i * 150, top + 44))
            page.alpha_composite(render(source, 48), (x0 + 30 + i * 150, top + 190))
            page.alpha_composite(render(source, 16), (x0 + 90 + i * 150, top + 206))
    top += 300
    if "mail" in apps:
        draw.text((14, top + 8), "The top bar: the symbolic icon and its states (none, unread, sign in again, offline) at 16 and 32, "
                  "16 enlarged; and in colour (Colour Icon)", fill="#111", font=font)
        for col, (background, ink) in enumerate((("#f0f0f0", "#2e3436"), ("#131313", "#ffffff"))):
            x0 = 10 + col * (width // 2)
            draw.rectangle((x0, top + 34, x0 + width // 2 - 20, top + 310), fill=background)
            for i, badge in enumerate((None, *BADGES)):
                x = x0 + 14 + i * 140
                symbolic = symbolic_icon(badge).replace("#2e3436", ink)
                page.alpha_composite(render(symbolic, 16), (x, top + 50))
                page.alpha_composite(render(symbolic, 32), (x + 28, top + 42))
                page.alpha_composite(render(symbolic, 16).resize((96, 96), Image.NEAREST), (x, top + 84))
                colour = tray_colour_icon(badge)
                page.alpha_composite(render(colour, 16), (x, top + 200))
                page.alpha_composite(render(colour, 24), (x + 24, top + 196))
                page.alpha_composite(render(colour, 16).resize((64, 64), Image.NEAREST), (x + 56, top + 200))
    target.parent.mkdir(parents=True, exist_ok=True)
    page.convert("RGB").save(target)
    print(f"wrote {target}")


def main():
    here = Path(__file__).resolve().parent
    if sys.argv[1:2] == ["--meet-sheet"] and len(sys.argv) == 3:
        meet_sheet(Path(sys.argv[2]).resolve())
        return
    if sys.argv[1:2] == ["--sheet"] and len(sys.argv) >= 3 and all(app in APPS for app in sys.argv[3:]):
        sheet(Path(sys.argv[2]).resolve(), tuple(sys.argv[3:]) or GLYPHS)
        return
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else here
    out.mkdir(parents=True, exist_ok=True)
    for ground, wax, frame, what in FILES + DEV_FILES:
        (out / file_name(ground, wax, frame, what)).write_text(icon(what, ground, wax, frame))
    pictures = out / "picture"
    pictures.mkdir(exist_ok=True)
    for what in APPS:
        for frame in FRAMES:
            name = file_name("ivory", "red", frame, what).replace("-ivory", "")  # Cera.svg, Cera-rounded.svg
            (pictures / name).write_text(picture(what, frame))
    (out / "dev.hviid.Cera-symbolic.svg").write_text(symbolic_icon())
    for badge in BADGES:
        (out / f"dev.hviid.Cera-{badge}-symbolic.svg").write_text(symbolic_icon(badge))
    (out / "cera-archive-symbolic.svg").write_text(archive_icon())
    (out / "cera-tag-symbolic.svg").write_text(tag_icon())
    (out / "dev.hviid.Cera-tray.svg").write_text(tray_colour_icon())
    for badge in BADGES:
        (out / f"dev.hviid.Cera-tray-{badge}.svg").write_text(tray_colour_icon(badge))
    print(f"wrote {len(FILES)} looks for Mail, Calendar and Contacts, {len(DEV_FILES)} in the Dev build's wax, and the symbolic icon, with its {len(BADGES)} tray states in one colour and in colour, into {out}")


if __name__ == "__main__":
    main()
