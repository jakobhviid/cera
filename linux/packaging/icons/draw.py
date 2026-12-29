#!/usr/bin/env python3
"""Draws Cera's icons (DESIGN.md, "The icon"): a letter closed with wax, Cera being Latin for wax. Eight designs, four
of a sealed Roman tablet and four of a sealed envelope, each by day and by night and with its seal in red wax or in
violet, and a ninth, Rounded Tablet, the Mac's way on Linux; all offered under App Icon in Settings, each drawn for
Mail, Calendar and Contacts, the three launchers, which follow the one look chosen; and the one-colour icon for the top bar, the menu bar and
notifications. On the family's pattern (Vox Nubis's draw.py, Verso's app-icon.py): SVG written as text on the 128
grid, no fonts, the symbolic icon one path.

    linux/packaging/icons/draw.py [OUT_DIR]          (default: this folder)
    linux/packaging/icons/draw.py --sheet FILE.png [mail|calendar|contacts ...]   every look of the launchers named
                                                     (all three by default) side by side, for looking at a change

writes:
    dev.hviid.Cera.svg                 the Linux app icon: Tablet by day, its seal red (GNOME's way, the object alone)
    dev.hviid.Cera-<look>.svg          the other looks: a design's name, with -night for its night drawing
                                       and -violet for its violet seal (tablet-night, tablet-violet,
                                       tablet-night-violet, tablet-square, ...)
    dev.hviid.Cera.Calendar.svg, dev.hviid.Cera.Calendar-<look>.svg, and .Contacts the same: Calendar's and
                                       Contacts' launchers in every look, a page of days or a person's card on the
                                       tablet's board or rising out of the envelope
    dev.hviid.Cera.Dev[.Calendar|.Contacts][-<design>[-night]].svg   the Dev build's: the same drawings with a blue
                                       seal, which marks a build run from the checkout
    dev.hviid.Cera-symbolic.svg        the envelope's outline with the seal solid at the flap's point, 16 by 16
    dev.hviid.Cera-{unread,sign-in,offline}-symbolic.svg   the tray's states: a red dot, an amber disc with an
                                       exclamation mark (both in the desktop's own colours), faded
    cera-archive-symbolic.svg, cera-tag-symbolic.svg   Mail's Archive (a lidded box, an arrow down into it) and Label As
                                       (a tag), in Adwaita's ink on the 16 pixel grid
    dev.hviid.Cera-tray.svg, dev.hviid.Cera-tray-{unread,sign-in,offline}.svg   the same in colour, for Preferences,
                                       General: Colour Icon: the envelope with its red seal, a red dot, an amber disc
                                       with an exclamation mark, faded

The Mac's app icon is Square Tablet (DESIGNS, MAC_DEFAULT), red, its day and night drawings the light and dark
appearances; the Mac's assets are made from these drawings when the Mac app exists (ROADMAP.md, "Priority: the app
icon").

Needs shapely (the seal's letter and the symbolic icon), and Pillow and resvg-py for the sheet, in a virtual
environment (`pip install shapely pillow resvg-py`).
"""
import math
import sys
from pathlib import Path

NOTE = ("Cera's icon: a letter closed with wax (DESIGN.md, \"The icon\"). Drawn for Cera, under its license. "
        "Never Proton's shapes.")

# ------------------------------------------------------------------------------------------------------------ the seal
#
# A disc of sealing wax that ran a little, and a copperplate C pressed into it: sunk into the wax, its upper left
# inside edge in shadow and its lower right catching the light (the maintainer's choice, 2026-12-26; the same C raised
# was drawn beside it). No ring or pressed face round the letter: a letter centred in a thin circle is read as a sign
# (a C as the copyright sign, a P as the sound recording's), and a first drawing's Roman C in a ring read so. A
# calligraphic C straight in the wax reads as a monogram. Never a P: Proton's mark is one.
#
# Two waxes, each light, base, dark, deepest, glint, and the shadow's colour. Red, the default, is sealing wax's,
# deeper and browner than a badge's red, so it is not taken for an unread count. Violet is Proton's (`#6d4aff`, its
# colour and never its shapes, as Verso takes Immich's colours and Vox Nubis Nextcloud's blue): a nod to the service
# that keeps the letter sealed.
WAXES = {
    "red": ("#e25d4e", "#b8322a", "#7f1b15", "#5a100c", "#f39283", "#2a0806"),
    "violet": ("#9a82ff", "#6d4aff", "#3b2596", "#22145c", "#c9bdff", "#140a33"),
    # The Dev build's wax (a build run from the checkout, `dev.hviid.Cera.Dev`): a third wax, blue, so that it is never
    # taken for the release beside it and nothing is added to the drawing. Not offered under App Icon: the Dev build
    # shows it whichever look is chosen.
    "dev": ("#5fb4f2", "#1e88d4", "#0f548f", "#0a3560", "#b4defa", "#041a30"),
}
OFFERED_WAXES = ("red", "violet")


def blob_points(cx, cy, r, n=64):
    """The wax's outline: a circle with slow waves in it and three bulges where the wax spread."""
    points = []
    for i in range(n):
        t = 2 * math.pi * i / n
        k = 1 + 0.032 * math.sin(3 * t + 0.9) + 0.022 * math.sin(5 * t + 2.3) + 0.014 * math.sin(7 * t + 0.4)

        def bump(at, height, width):
            d = math.atan2(math.sin(t - at), math.cos(t - at))
            return height * math.exp(-((d / width) ** 2))

        k += bump(2.35, 0.075, 0.30) + bump(5.55, 0.045, 0.22) + bump(0.75, 0.03, 0.18)
        points.append((cx + r * k * math.cos(t), cy + r * k * math.sin(t)))
    return points


def smooth_path(points):
    """A closed Catmull-Rom curve through the points, as cubic curves."""
    n = len(points)
    d = [f"M {points[0][0]:.2f} {points[0][1]:.2f}"]
    for i in range(n):
        p0, p1, p2, p3 = points[i - 1], points[i], points[(i + 1) % n], points[(i + 2) % n]
        c1 = (p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6)
        c2 = (p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6)
        d.append(f"C {c1[0]:.2f} {c1[1]:.2f} {c2[0]:.2f} {c2[1]:.2f} {p2[0]:.2f} {p2[1]:.2f}")
    return " ".join(d) + " Z"


def open_curve(points, per=12):
    """An open Catmull-Rom curve through the points, sampled `per` times between each two."""
    out = []
    padded = [points[0]] + points + [points[-1]]
    for i in range(1, len(padded) - 2):
        p0, p1, p2, p3 = padded[i - 1], padded[i], padded[i + 1], padded[i + 2]
        for k in range(per):
            t = k / per
            out.append(tuple(0.5 * (2 * p1[j] + (p2[j] - p0[j]) * t + (2 * p0[j] - 5 * p1[j] + 4 * p2[j] - p3[j]) * t * t
                                    + (3 * p1[j] - p0[j] - 3 * p2[j] + p3[j]) * t ** 3) for j in range(2)))
    out.append(points[-1])
    return out


def pen(points, width, thin, angle, taper):
    """A pen's stroke along the points: an elliptical nib `width` by `thin` held at `angle` degrees, its width scaled
    along the stroke by `taper(t)`, as a shapely shape (the nib stamped at each point, each two joined)."""
    from shapely import affinity
    from shapely.geometry import Polygon
    from shapely.ops import unary_union

    def nib(x, y, w):
        outline = [(x + w / 2 * math.cos(t), y + thin / 2 * math.sin(t)) for t in [i * math.pi / 8 for i in range(16)]]
        return affinity.rotate(Polygon(outline), angle, origin=(x, y))

    n = len(points)
    nibs = [nib(x, y, width * taper(i / (n - 1))) for i, (x, y) in enumerate(points)]
    return unary_union([unary_union([nibs[i], nibs[i + 1]]).convex_hull for i in range(n - 1)])


def copperplate_c(cx, cy, r):
    """The seal's letter: a copperplate C, a curl at its head, swelling in the bowl, ending in a fine upward flick;
    written with a nib at 40 degrees, its weight following the stroke. As SVG path data."""
    through = [(0.16, -0.24), (0.30, -0.36), (0.24, -0.50), (0.06, -0.48), (-0.18, -0.40), (-0.36, -0.20),
               (-0.42, 0.06), (-0.32, 0.30), (-0.10, 0.42), (0.16, 0.38), (0.34, 0.20)]
    line = [(cx + 0.02 * r + x * r, cy + y * r) for x, y in open_curve(through)]

    def taper(t):
        return 0.32 + 0.68 * math.sin(math.pi * min(1.0, max(0.0, (t - 0.04) / 0.92))) ** 0.7

    return path_of(pen(line, 0.27 * r, 0.055 * r, 40, taper).simplify(0.02))


def seal(cx, cy, r, uid, wax="red", glass=False):
    """The seal: the wax, its gloss, and the C pressed in, with a bevel inside the letter's edges drawn in the
    drawing's own units (so it is the same at every size and in every renderer, as SVG's lighting filters are not).
    `glass` is the rounded looks' seal (Apple's depth): raised higher off what it is on, lit from within at its foot,
    a glassy light across its top and a bright rim, in place of the gloss's stroke."""
    light, base, dark, deep, glint, shadow = WAXES[wax]
    gloss = [(cx + 0.86 * r * math.cos(math.radians(a)), cy + 0.86 * r * math.sin(math.radians(a))) for a in range(198, 262, 4)]
    gloss_d = "M " + " L ".join(f"{x:.2f} {y:.2f}" for x, y in gloss)
    shift, soft = 0.035 * r, 0.018 * r
    blob = smooth_path(blob_points(cx, cy, r))
    if glass:
        lift, spread, opacity = 0.17 * r, 0.15 * r, 0.6
        under = f'''
  <g clip-path="url(#{uid}-in)"><ellipse cx="{cx:.2f}" cy="{cy + 0.95 * r:.2f}" rx="{0.95 * r:.2f}" ry="{0.75 * r:.2f}" fill="url(#{uid}-glow)"/></g>'''
        over = f'''
  <g clip-path="url(#{uid}-in)">
    <ellipse cx="{cx - 0.06 * r:.2f}" cy="{cy - 0.52 * r:.2f}" rx="{0.74 * r:.2f}" ry="{0.40 * r:.2f}" fill="url(#{uid}-spec)"/>
    <path d="{blob}" fill="none" stroke="url(#{uid}-rim)" stroke-width="{0.10 * r:.2f}"/>
  </g>'''
        glass_defs = f'''
    <clipPath id="{uid}-in"><path d="{blob}"/></clipPath>
    <linearGradient id="{uid}-spec" gradientUnits="userSpaceOnUse" x1="0" y1="{cy - 0.92 * r:.2f}" x2="0" y2="{cy - 0.12 * r:.2f}">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.55"/><stop offset="1" stop-color="#ffffff" stop-opacity="0"/>
    </linearGradient>
    <linearGradient id="{uid}-rim" gradientUnits="userSpaceOnUse" x1="0" y1="{cy - r:.2f}" x2="0" y2="{cy + r:.2f}">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.55"/><stop offset="0.45" stop-color="#ffffff" stop-opacity="0"/>
      <stop offset="0.8" stop-color="{glint}" stop-opacity="0"/><stop offset="1" stop-color="{glint}" stop-opacity="0.6"/>
    </linearGradient>
    <radialGradient id="{uid}-glow" gradientUnits="userSpaceOnUse" cx="{cx:.2f}" cy="{cy + 0.95 * r:.2f}" r="{0.95 * r:.2f}">
      <stop offset="0" stop-color="{glint}" stop-opacity="0.45"/><stop offset="1" stop-color="{glint}" stop-opacity="0"/>
    </radialGradient>'''
        gloss_line = ""
    else:
        lift, spread, opacity = 0.09 * r, 0.08 * r, 0.45
        under = over = glass_defs = ""
        gloss_line = f'''
  <path d="{gloss_d}" fill="none" stroke="#ffffff" stroke-opacity="0.35" stroke-width="{0.07 * r:.2f}" stroke-linecap="round"/>'''
    return f'''
  <defs>
    <radialGradient id="{uid}-wax" gradientUnits="userSpaceOnUse" cx="{cx - 0.32 * r:.2f}" cy="{cy - 0.38 * r:.2f}" r="{1.5 * r:.2f}">
      <stop offset="0" stop-color="{light}"/><stop offset="0.5" stop-color="{base}"/><stop offset="1" stop-color="{dark}"/>
    </radialGradient>
    <linearGradient id="{uid}-groove" gradientUnits="userSpaceOnUse" x1="{cx}" y1="{cy - 0.5 * r:.2f}" x2="{cx}" y2="{cy + 0.5 * r:.2f}">
      <stop offset="0" stop-color="{dark}"/><stop offset="1" stop-color="{base}"/>
    </linearGradient>
    <filter id="{uid}-drop" x="-30%" y="-30%" width="160%" height="{"190%" if glass else "170%"}">
      <feDropShadow dx="0" dy="{lift:.2f}" stdDeviation="{spread:.2f}" flood-color="{shadow}" flood-opacity="{opacity}"/>
    </filter>{glass_defs}
    <filter id="{uid}-pressed" x="-20%" y="-20%" width="140%" height="140%">
      <feOffset in="SourceAlpha" dx="{shift:.2f}" dy="{shift:.2f}" result="down"/>
      <feComposite in="SourceAlpha" in2="down" operator="out" result="upper"/>
      <feGaussianBlur in="upper" stdDeviation="{soft:.2f}" result="upper-soft"/>
      <feFlood flood-color="{deep}" flood-opacity="0.95"/>
      <feComposite in2="upper-soft" operator="in"/>
      <feComposite in2="SourceAlpha" operator="in" result="shade"/>
      <feOffset in="SourceAlpha" dx="{-shift:.2f}" dy="{-shift:.2f}" result="up"/>
      <feComposite in="SourceAlpha" in2="up" operator="out" result="lower"/>
      <feGaussianBlur in="lower" stdDeviation="{soft:.2f}" result="lower-soft"/>
      <feFlood flood-color="{glint}" flood-opacity="0.9"/>
      <feComposite in2="lower-soft" operator="in"/>
      <feComposite in2="SourceAlpha" operator="in" result="light"/>
      <feMerge><feMergeNode in="SourceGraphic"/><feMergeNode in="shade"/><feMergeNode in="light"/></feMerge>
    </filter>
  </defs>
  <path d="{blob}" fill="url(#{uid}-wax)" filter="url(#{uid}-drop)"/>{under}{gloss_line}
  <path d="{copperplate_c(cx, cy, r)}" fill-rule="evenodd" fill="url(#{uid}-groove)" filter="url(#{uid}-pressed)"/>{over}'''


# ------------------------------------------------------------------------------------------------------------ the tile

def tile(night):
    """Vox Nubis's tile, as its draw.py has it: light by day, charcoal by night."""
    top, bottom, line, line_opacity = ("#3a3a3f", "#222225", "#ffffff", "0.12") if night else ("#fbfbfa", "#eceae8", "#ffffff", "0.8")
    return f'''
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>
    <filter id="tile-shadow" x="-10%" y="-10%" width="120%" height="125%">
      <feDropShadow dx="0" dy="2" stdDeviation="1.6" flood-color="#000000" flood-opacity="{"0.4" if night else "0.22"}"/>
    </filter>
  </defs>
  <rect x="6" y="6" width="116" height="116" rx="26" fill="url(#tile)" filter="url(#tile-shadow)"/>
  <rect x="6.5" y="6.5" width="115" height="115" rx="25.5" fill="none" stroke="{line}" stroke-opacity="{line_opacity}"/>'''


# ------------------------------------------------------------------------------------------------------- the envelope

# The paper by day (ivory), in Verso's Mist (blue-grey, Blue Envelope's) and by night (slate): the body, the bottom
# flap and the closing flap, each top to bottom; the paper's edge below; the faint line that holds it on a background
# of its own colour; the flap's shadow.
PAPER = {
    "day": {"body": ("#f6efe3", "#e4d6bf"), "bottom": ("#eee3d0", "#d9c9ad"), "flap": ("#fcf8f1", "#eee2cd"),
            "lip": "#cdbb9c", "edge": ("#000000", "0.11"), "shadow": ("#5c4426", "0.28")},
    "mist": {"body": ("#eef2f7", "#cfd9e5"), "bottom": ("#e4eaf2", "#c3cfdd"), "flap": ("#f8fafd", "#dfe6ef"),
             "lip": "#aebccd", "edge": ("#000000", "0.11"), "shadow": ("#2c3e55", "0.28")},
    "night": {"body": ("#505057", "#38383e"), "bottom": ("#48484f", "#313136"), "flap": ("#5c5c63", "#424248"),
              "lip": "#26262a", "edge": ("#ffffff", "0.12"), "shadow": ("#000000", "0.55")},
}


def envelope(x, y, w, h, rx, paper, wax, uid="e", tip=0.62, apex=0.44, seal_r=None, lip=True):
    """The back of an envelope, w by h: the bottom flap rising to `apex`, the closing flap down to `tip` (fractions of
    the height), the seal on the flap's point."""
    p = PAPER[paper]
    tx, ty = x + w / 2, y + h * tip
    ay = y + h * apex
    seal_r = seal_r or h * 0.23
    k = min(w, h) * 0.045  # the flap's rounded point
    edge = f'<rect x="{x}" y="{y + h * 0.025:.2f}" width="{w}" height="{h}" rx="{rx}" fill="{p["lip"]}"/>' if lip else ""
    return f'''
  <defs>
    <linearGradient id="{uid}-body" gradientUnits="userSpaceOnUse" x1="0" y1="{y}" x2="0" y2="{y + h}">
      <stop offset="0" stop-color="{p["body"][0]}"/><stop offset="1" stop-color="{p["body"][1]}"/></linearGradient>
    <linearGradient id="{uid}-bottom" gradientUnits="userSpaceOnUse" x1="0" y1="{ay}" x2="0" y2="{y + h}">
      <stop offset="0" stop-color="{p["bottom"][0]}"/><stop offset="1" stop-color="{p["bottom"][1]}"/></linearGradient>
    <linearGradient id="{uid}-flap" gradientUnits="userSpaceOnUse" x1="0" y1="{y}" x2="0" y2="{ty}">
      <stop offset="0" stop-color="{p["flap"][0]}"/><stop offset="1" stop-color="{p["flap"][1]}"/></linearGradient>
    <clipPath id="{uid}-clip"><rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}"/></clipPath>
    <filter id="{uid}-fs" x="-20%" y="-20%" width="140%" height="160%">
      <feDropShadow dx="0" dy="{h * 0.016:.2f}" stdDeviation="{h * 0.02:.2f}" flood-color="{p["shadow"][0]}" flood-opacity="{p["shadow"][1]}"/>
    </filter>
    <filter id="{uid}-bs" x="-20%" y="-20%" width="140%" height="140%">
      <feDropShadow dx="0" dy="{-h * 0.006:.2f}" stdDeviation="{h * 0.012:.2f}" flood-color="{p["shadow"][0]}" flood-opacity="{float(p["shadow"][1]) * 0.6:.2f}"/>
    </filter>
  </defs>
  {edge}
  <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" fill="url(#{uid}-body)"/>
  <g clip-path="url(#{uid}-clip)">
    <path d="M {x - 2} {y + h + 2} L {tx} {ay} L {x + w + 2} {y + h + 2} Z" fill="url(#{uid}-bottom)" filter="url(#{uid}-bs)"/>
    <path d="M {x - 2} {y - 2} L {x + w + 2} {y - 2} L {tx + k * 1.2:.2f} {ty - k * 0.9:.2f} Q {tx} {ty + k * 0.4:.2f} {tx - k * 1.2:.2f} {ty - k * 0.9:.2f} Z"
          fill="url(#{uid}-flap)" filter="url(#{uid}-fs)"/>
  </g>
  <rect x="{x + 0.5}" y="{y + 0.5}" width="{w - 1}" height="{h - 1}" rx="{rx - 0.5}" fill="none" stroke="{p["edge"][0]}" stroke-opacity="{p["edge"][1]}"/>
  {seal(tx, ty, seal_r, uid + "-seal", wax)}'''


# --------------------------------------------------------------------------------------------------------- the tablet

# The wood by day (honey), in boxwood (pale, with a red cord: Boxwood Tablet's) and by night (walnut): the face, top
# to bottom; the front board's edge, the black wax between the boards, the back board's edge; the grain; the lines
# round the face; the cord; its twist; the address's ink; the light on the face's top edge.
WOOD = {
    "day": {"face": ("#e8c58f", "#c8935a"), "front": "#ad7640", "wax": "#2b211b", "back": "#93602f",
            "grain": ("#8a5a2b", "0.22"), "edge": ("#3b2412", "0.25"), "cord": ("#f3ead6", "#c9b690"),
            "twist": "#9c8862", "ink": ("#4a3523", "0.55"), "light": "0.35"},
    "box": {"face": ("#f3e2bd", "#dcc08c"), "front": "#c09a5e", "wax": "#2b211b", "back": "#a9844c",
            "grain": ("#a07a42", "0.20"), "edge": ("#3b2412", "0.22"), "cord": ("#c64b3c", "#8f2a20"),
            "twist": "#5e1610", "ink": ("#4a3523", "0.5"), "light": "0.4"},
    "night": {"face": ("#80603f", "#5a3e27"), "front": "#46301e", "wax": "#100b08", "back": "#382617",
              "grain": ("#24160c", "0.35"), "edge": ("#ffffff", "0.10"), "cord": ("#d8ccb0", "#9f9072"),
              "twist": "#6e6450", "ink": ("#f0e2c4", "0.30"), "light": "0.18"},
}


# Boxwood Tablet's cord in its seal's colour: the cord's top and bottom, its twist.
RED_CORDS = {"red": (("#c64b3c", "#8f2a20"), "#5e1610"), "violet": (("#8a72ff", "#4b34b5"), "#2a1a70"),
             "dev": (("#4fa6e8", "#1b6fb0"), "#0c3a63")}


def handwriting(x0, x1, base, size, seed):
    """A line of handwriting: words of loops (a prolate trochoid), a tall letter now and then, gaps between words."""
    import random
    rnd = random.Random(seed)
    paths, x = [], x0
    while x < x1 - size * 2:
        letters = rnd.randint(3, 6)
        r, step = size * 0.9, size * 1.15
        points = []
        for i in range(letters * 12 + 1):
            t = i / 12 * 2 * math.pi
            tall = 1.9 if rnd.random() < 0.12 else 1.0
            points.append((x + step * t / (2 * math.pi) - r * 0.55 * math.sin(t), base - r * (1 - math.cos(t)) * 0.5 * tall))
        paths.append("M " + " L ".join(f"{px:.2f} {py:.2f}" for px, py in points))
        x = points[-1][0] + size * 1.6
    return " ".join(paths)


def tablet(x, y, w, h, rx, wood, wax, uid="t", depth=None, address=True, seal_r=None, cord_at=0.5, face=None):
    """The front board of a shut tablet, w by h, the two boards' edges and the wax between them showing below it, a
    cord across it and the seal on the cord. No hinge (holes on one side make it a book), one cord (two crossed make
    it a parcel). `face` is drawn on the board in place of the cord, the address and the seal (Calendar's page of
    days, Contacts' card, each with its own seal)."""
    p = dict(WOOD[wood])
    if wood == "box":
        p["cord"], p["twist"] = RED_CORDS[wax]
    depth = depth if depth is not None else h * 0.12
    cy = y + h * cord_at
    seal_r = seal_r or h * 0.25
    cord = h * 0.07
    grain = []
    for i, fy in enumerate((0.12, 0.27, 0.36, 0.71, 0.86, 0.94)):
        gy, wob = y + h * fy, h * 0.02
        grain.append(f'M {x - 2} {gy:.2f} C {x + w * 0.3:.2f} {gy - wob:.2f} {x + w * 0.55:.2f} '
                     f'{gy + wob * (1.5 if i % 2 else -1):.2f} {x + w + 2} {gy + wob * 0.5:.2f}')
    twists = "".join(
        f'<line x1="{tx:.2f}" y1="{cy - cord / 2 + 0.3:.2f}" x2="{tx + cord * 0.55:.2f}" y2="{cy + cord / 2 - 0.3:.2f}"/>'
        for tx in [x - 1 + i * cord * 0.62 for i in range(int((w + 2) / (cord * 0.62)) + 1)])
    ink = ""
    if address and face is None:
        ink = f'''<g fill="none" stroke="{p["ink"][0]}" stroke-opacity="{p["ink"][1]}" stroke-width="{h * 0.010:.2f}" stroke-linecap="round" stroke-linejoin="round">
      <path d="{handwriting(x + w * 0.16, x + w * 0.58, y + h * 0.20, h * 0.022, 0.3)}"/>
      <path d="{handwriting(x + w * 0.16, x + w * 0.44, y + h * 0.31, h * 0.022, 1.7)}"/></g>'''
    cord_shadow = "" if face is not None else f'''
    <rect x="{x - 1}" y="{cy - cord / 2 + h * 0.025:.2f}" width="{w + 2}" height="{cord:.2f}" fill="#000000" fill-opacity="0.35" filter="url(#{uid}-blur)"/>'''
    on_face = face if face is not None else f'''<rect x="{x - 1}" y="{cy - cord / 2:.2f}" width="{w + 2}" height="{cord:.2f}" rx="{cord / 2:.2f}" fill="url(#{uid}-cord)"/>
  <g clip-path="url(#{uid}-cordclip)" stroke="{p["twist"]}" stroke-width="{cord * 0.16:.2f}" stroke-opacity="0.7">{twists}</g>
  {seal(x + w / 2, cy, seal_r, uid + "-seal", wax)}'''
    return f'''
  <defs>
    <linearGradient id="{uid}-face" gradientUnits="userSpaceOnUse" x1="0" y1="{y}" x2="0" y2="{y + h}">
      <stop offset="0" stop-color="{p["face"][0]}"/><stop offset="1" stop-color="{p["face"][1]}"/></linearGradient>
    <linearGradient id="{uid}-light" gradientUnits="userSpaceOnUse" x1="0" y1="{y}" x2="0" y2="{y + h}">
      <stop offset="0" stop-color="#ffffff" stop-opacity="{p["light"]}"/><stop offset="0.5" stop-color="#ffffff" stop-opacity="0"/></linearGradient>
    <linearGradient id="{uid}-cord" gradientUnits="userSpaceOnUse" x1="0" y1="{cy - cord / 2:.2f}" x2="0" y2="{cy + cord / 2:.2f}">
      <stop offset="0" stop-color="{p["cord"][0]}"/><stop offset="1" stop-color="{p["cord"][1]}"/></linearGradient>
    <clipPath id="{uid}-clip"><rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}"/></clipPath>
    <clipPath id="{uid}-cordclip"><rect x="{x - 1}" y="{cy - cord / 2:.2f}" width="{w + 2}" height="{cord:.2f}" rx="{cord / 2:.2f}"/></clipPath>
    <filter id="{uid}-blur" x="-10%" y="-50%" width="120%" height="200%"><feGaussianBlur stdDeviation="{h * 0.012:.2f}"/></filter>
  </defs>
  <rect x="{x}" y="{y + depth:.2f}" width="{w}" height="{h}" rx="{rx}" fill="{p["back"]}"/>
  <rect x="{x}" y="{y + depth * 0.66:.2f}" width="{w}" height="{h}" rx="{rx}" fill="{p["wax"]}"/>
  <rect x="{x}" y="{y + depth * 0.5:.2f}" width="{w}" height="{h}" rx="{rx}" fill="{p["front"]}"/>
  <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" fill="url(#{uid}-face)"/>
  <g clip-path="url(#{uid}-clip)">
    <g fill="none" stroke="{p["grain"][0]}" stroke-opacity="{p["grain"][1]}" stroke-width="{h * 0.011:.2f}">{"".join(f'<path d="{g}"/>' for g in grain)}</g>
    {ink}{cord_shadow}
  </g>
  <rect x="{x + 0.5}" y="{y + 0.5}" width="{w - 1}" height="{h - 1}" rx="{rx - 0.5}" fill="none" stroke="url(#{uid}-light)"/>
  <rect x="{x + 0.5}" y="{y + 0.5}" width="{w - 1}" height="{h + depth - 1:.2f}" rx="{rx - 0.5}" fill="none" stroke="{p["edge"][0]}" stroke-opacity="{p["edge"][1]}"/>
  {on_face}'''


# ------------------------------------------------------------------------------- Calendar's page and Contacts' card
#
# Cera Calendar's and Cera Contacts' launchers (DESIGN.md, "Calendar and Contacts have launchers of their own") come
# in every look Mail's does, drawn with what each holds: on a tablet, a page of days or a person's card lying on the
# board, sealed at its lower right; from an envelope, the same page or card rising out of it behind its sealed flap.

# The page's paper by day (ivory, whiter than the envelope's) and by night (slate, a shade lighter than the night
# envelope's), top to bottom; the marks on it (the days, the portrait and the card's lines) and their opacity; the
# person in the portrait; the binding rings; the page's own shadow.
PAGE = {
    "day": {"paper": ("#fffaf0", "#f1e6cc"), "mark": ("#c8935a", "0.55"), "person": ("#8a5a2b", "0.8"),
            "ring": "#f3ead6", "shadow": ("#3b2412", 0.30)},
    "night": {"paper": ("#66646b", "#4c4a51"), "mark": ("#ffffff", "0.24"), "person": ("#ece4d3", "0.72"),
              "ring": "#d8ccb0", "shadow": ("#000000", 0.50)},
}


def page_filter(uid, paper, lift):
    colour, opacity = PAGE[paper]["shadow"]
    return (f'<filter id="{uid}-ps" x="-20%" y="-20%" width="140%" height="150%">'
            f'<feDropShadow dx="0" dy="{lift:.2f}" stdDeviation="{lift:.2f}" flood-color="{colour}" flood-opacity="{opacity}"/></filter>')


def page_of_days(x, y, w, h, paper, wax, uid, seal_r=None, glass=False, lift=0.6):
    """Cera Calendar's page, w by h on the 88 by 64 it was drawn on: a band at its head in red wax in every look, the
    violet ones too (only the seal, and Boxwood's cord, follow the wax: a violet calendar page is close to Proton's;
    maintainer, 2026-12-28), two binding rings, and a month's days, the last weeks' under the seal at its lower right.
    No day's number (Calendar's and Proton's pages carry one), nothing like Proton's page."""
    p, (_, base, dark, *_) = PAGE[paper], WAXES["red"]
    sx, sy = w / 88, h / 64
    s, rx, band = min(sx, sy), 4 * min(sx, sy), 14 * sy
    days = [(column, row, 4 if row == 3 else 7) for row, columns in enumerate(((0, 1, 2, 3, 4, 5), (0, 1, 2, 3, 5), (0, 1, 2), (0, 1)))
            for column in columns]
    cells = "".join(f'<rect x="{x + (6 + 14 * c) * sx:.2f}" y="{y + (20 + 12 * r) * sy:.2f}" width="{9 * sx:.2f}" height="{tall * sy:.2f}" rx="{1.5 * s:.2f}"/>'
                    for c, r, tall in days)
    rings = "".join(f'<circle cx="{x + at * sx:.2f}" cy="{y:.2f}" r="{3.6 * s:.2f}"/>' for at in (20, 68))
    sealed = seal(x + 60 * sx, y + 45 * sy, seal_r, uid + "-seal", wax, glass) if seal_r else ""
    return f'''
  <defs>
    <linearGradient id="{uid}-page" gradientUnits="userSpaceOnUse" x1="0" y1="{y:.2f}" x2="0" y2="{y + h:.2f}">
      <stop offset="0" stop-color="{p["paper"][0]}"/><stop offset="1" stop-color="{p["paper"][1]}"/></linearGradient>
    {page_filter(uid, paper, lift)}
  </defs>
  <rect x="{x:.2f}" y="{y:.2f}" width="{w:.2f}" height="{h:.2f}" rx="{rx:.2f}" fill="url(#{uid}-page)" filter="url(#{uid}-ps)"/>
  <path d="M {x:.2f} {y + rx:.2f} a {rx:.2f} {rx:.2f} 0 0 1 {rx:.2f} {-rx:.2f} h {w - 2 * rx:.2f} a {rx:.2f} {rx:.2f} 0 0 1 {rx:.2f} {rx:.2f} v {band - rx:.2f} h {-w:.2f} z" fill="{base}"/>
  <g stroke="{dark}" stroke-width="{1.2 * s:.2f}" fill="{p["ring"]}">{rings}</g>
  <g fill="{p["mark"][0]}" fill-opacity="{p["mark"][1]}">{cells}</g>{sealed}'''


def person_card(x, y, w, h, paper, wax, uid, seal_r=None, glass=False, lift=0.6):
    """Cera Contacts' card, w by h on the 88 by 64 it was drawn on: a portrait of a person at its left, their name and
    two lines beside it, a line under it, the seal at its lower right."""
    p = PAGE[paper]
    sx, sy = w / 88, h / 64
    s = min(sx, sy)
    px, py, pw, ph = x + 8 * sx, y + 8 * sy, 30 * sx, 40 * sy
    lines = "".join(f'<rect x="{x + lx * sx:.2f}" y="{y + ly * sy:.2f}" width="{lw * sx:.2f}" height="{lh * s:.2f}" rx="{lh * s / 2:.2f}" fill-opacity="{o}"/>'
                    for lx, ly, lw, lh, o in ((46, 10, 34, 5, 0.7), (46, 22, 26, 4, 0.7), (46, 32, 30, 4, 0.7), (8, 54, 26, 4, 0.45)))
    sealed = seal(x + 60 * sx, y + 45 * sy, seal_r, uid + "-seal", wax, glass) if seal_r else ""
    return f'''
  <defs>
    <linearGradient id="{uid}-page" gradientUnits="userSpaceOnUse" x1="0" y1="{y:.2f}" x2="0" y2="{y + h:.2f}">
      <stop offset="0" stop-color="{p["paper"][0]}"/><stop offset="1" stop-color="{p["paper"][1]}"/></linearGradient>
    <clipPath id="{uid}-photo"><rect x="{px:.2f}" y="{py:.2f}" width="{pw:.2f}" height="{ph:.2f}" rx="{3 * s:.2f}"/></clipPath>
    {page_filter(uid, paper, lift)}
  </defs>
  <rect x="{x:.2f}" y="{y:.2f}" width="{w:.2f}" height="{h:.2f}" rx="{4 * s:.2f}" fill="url(#{uid}-page)" filter="url(#{uid}-ps)"/>
  <rect x="{px:.2f}" y="{py:.2f}" width="{pw:.2f}" height="{ph:.2f}" rx="{3 * s:.2f}" fill="{p["mark"][0]}" fill-opacity="{float(p["mark"][1]) * 0.8:.2f}"/>
  <g clip-path="url(#{uid}-photo)" fill="{p["person"][0]}" fill-opacity="{p["person"][1]}">
    <circle cx="{px + pw / 2:.2f}" cy="{py + 15 * sy:.2f}" r="{7.5 * s:.2f}"/><ellipse cx="{px + pw / 2:.2f}" cy="{py + 41 * sy:.2f}" rx="{14 * s:.2f}" ry="{13 * s:.2f}"/></g>
  <g fill="{p["mark"][0]}">{lines}</g>{sealed}'''


HOLDS = {"calendar": page_of_days, "contacts": person_card}


def on_board(what, x, y, w, h, paper, wax, seal_r, uid="p"):
    """Calendar's page or Contacts' card lying on a tablet's board x, y, w by h, inset as on the Tablet's 112 by 78."""
    mx, my = w * 12 / 112, h * 8 / 78
    return HOLDS[what](x + mx, y + my, w - 2 * mx, h - 2 * my, paper, wax, uid, seal_r)


# ---------------------------------------------------------------------------------------------------------- the looks

def svg(body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">\n'
            f'  <!-- {NOTE} -->{body}\n</svg>\n')


# Verso's way to the edges: drawn on 8..120, scaled out by 128 / 112.
EDGE = 'transform="translate(-9.142857 -9.142857) scale(1.142857)"'


def envelope_object(night, wax, what="mail"):
    """Envelope: the envelope alone, GNOME's way, its paper's edge below it."""
    paper = "night" if night else "day"
    if what == "mail":
        return svg(envelope(6, 24, 116, 80, 4, paper, wax, seal_r=19))
    return svg(HOLDS[what](20, 10, 88, 64, paper, wax, "p") + envelope(6, 42, 116, 70, 4, paper, wax, seal_r=18))


def envelope_square(night, wax, what="mail"):
    """Square Envelope: a square envelope is the icon, edge to edge, as Verso's print is; for Calendar and Contacts
    the page or card stands out of its top, so the envelope is the square's lower part."""
    paper = "night" if night else "day"
    if what == "mail":
        return svg(f'<g {EDGE}>' + envelope(8, 8, 112, 112, 20, paper, wax, tip=0.6, apex=0.47, seal_r=23, lip=False) + "</g>")
    return svg(f'<g {EDGE}>' + HOLDS[what](18, 13, 92, 66, paper, wax, "p")
               + envelope(8, 46, 112, 74, 16, paper, wax, tip=0.6, apex=0.47, seal_r=21, lip=False) + "</g>")


def envelope_tile(night, wax, what="mail"):
    """Envelope on a Tile: on Vox Nubis's tile; by night the tile goes charcoal and the envelope stays ivory."""
    if what == "mail":
        return svg(tile(night) + envelope(16, 32, 96, 64, 4, "day", wax, seal_r=16))
    return svg(tile(night) + HOLDS[what](27, 20, 74, 54, "day", wax, "p") + envelope(16, 44, 96, 60, 4, "day", wax, seal_r=15))


def envelope_blue(night, wax, what="mail"):
    """Blue Envelope: turned a little, in Mist's blue-grey paper, fresher than ivory."""
    paper = "night" if night else "mist"
    if what == "mail":
        return svg('<g transform="rotate(-8 64 64)">' + envelope(10, 30, 108, 72, 4, paper, wax, seal_r=19) + "</g>")
    return svg('<g transform="rotate(-8 64 64)">' + HOLDS[what](22, 12, 84, 62, "night" if night else "day", wax, "p")
               + envelope(10, 42, 108, 66, 4, paper, wax, seal_r=18) + "</g>")


def tablet_object(night, wax, what="mail"):
    """Tablet: a shut Roman tablet alone, GNOME's way, its two boards' edges below it, an address in ink. The Linux
    app icon."""
    wood = "night" if night else "day"
    if what == "mail":
        return svg(tablet(8, 20, 112, 78, 7, wood, wax, depth=10, seal_r=19, cord_at=0.55))
    return svg(tablet(8, 20, 112, 78, 7, wood, wax, depth=10, face=on_board(what, 8, 20, 112, 78, wood, wax, 13)))


def tablet_square(night, wax, what="mail"):
    """Square Tablet: the board is the icon, edge to edge. The Mac's app icon."""
    wood = "night" if night else "day"
    if what == "mail":
        return svg(f'<g {EDGE}>' + tablet(8, 8, 112, 102, 20, wood, wax, depth=10, seal_r=23, cord_at=0.56) + "</g>")
    return svg(f'<g {EDGE}>' + tablet(8, 8, 112, 102, 20, wood, wax, depth=10, face=on_board(what, 8, 8, 112, 102, wood, wax, 17)) + "</g>")


def tablet_tile(night, wax, what="mail"):
    """Tablet on a Tile: on Vox Nubis's tile, no address; by night the tile goes charcoal and the wood stays."""
    if what == "mail":
        return svg(tile(night) + tablet(17, 30, 94, 60, 6, "day", wax, depth=7, seal_r=16, address=False))
    return svg(tile(night) + tablet(17, 30, 94, 60, 6, "day", wax, depth=7, face=on_board(what, 17, 30, 94, 60, "day", wax, 12)))


def tablet_boxwood(night, wax, what="mail"):
    """Boxwood Tablet: turned a little, pale boxwood, the cord in the seal's colour."""
    wood = "night" if night else "box"
    if what == "mail":
        return svg('<g transform="rotate(-8 64 64)">' + tablet(12, 26, 104, 70, 7, wood, wax, depth=9, seal_r=18, cord_at=0.55) + "</g>")
    return svg('<g transform="rotate(-8 64 64)">' + tablet(12, 26, 104, 70, 7, wood, wax, depth=9, face=on_board(
        what, 12, 26, 104, 70, "night" if night else "day", wax, 13)) + "</g>")


# Apple's grid: the rounded square 824 wide on a 1024 canvas (DESIGN.md, "On the Mac"), here its centre and half its
# side on the 128 grid.
APPLE = (64.0, 64.0, 51.5)


def squircle(cx, cy, half, n=5.0, k=192):
    """Apple's rounded square, a superellipse of degree five (its corners a continuous curve, not a circle's arc), as
    SVG path data."""
    points = []
    for i in range(k):
        t = 2 * math.pi * i / k
        c, s = math.cos(t), math.sin(t)
        points.append((cx + half * math.copysign(abs(c) ** (2 / n), c), cy + half * math.copysign(abs(s) ** (2 / n), s)))
    return "M " + " L ".join(f"{x:.2f} {y:.2f}" for x, y in points) + " Z"


def tablet_rounded(night, wax, what="mail"):
    """Rounded Tablet: the Mac's way, made for Linux. The tablet's board is Apple's rounded square on Apple's grid, with
    Apple's depth: a soft light from above and a bright rim at the top, the boards' edges and the black wax between
    them at its foot, the shadow of what lies on it and of the square itself, and the seal raised and glassy. Cera's
    tablet and seal: never Apple's own icons (not Mail's stamp, not Calendar's page) and never Proton's shapes."""
    p = dict(WOOD["night" if night else "day"])
    cx, cy, half = APPLE
    top, bottom, left, right = cy - half, cy + half, cx - half, cx + half
    depth = 7.0
    face_h = bottom - depth - top
    d = squircle(cx, cy, half)
    grain = []
    for i, fy in enumerate((0.12, 0.27, 0.36, 0.71, 0.86, 0.94)):
        gy, wob = top + face_h * fy, face_h * 0.02
        grain.append(f'M {left - 2} {gy:.2f} C {left + 2 * half * 0.3:.2f} {gy - wob:.2f} {left + 2 * half * 0.55:.2f} '
                     f'{gy + wob * (1.5 if i % 2 else -1):.2f} {right + 2} {gy + wob * 0.5:.2f}')
    if what == "mail":
        ky, cord = top + face_h * 0.56, 7.5
        twists = "".join(
            f'<line x1="{tx:.2f}" y1="{ky - cord / 2 + 0.3:.2f}" x2="{tx + cord * 0.55:.2f}" y2="{ky + cord / 2 - 0.3:.2f}"/>'
            for tx in [left - 1 + i * cord * 0.62 for i in range(int((2 * half + 2) / (cord * 0.62)) + 1)])
        on = f'''
    <rect x="{left - 1}" y="{ky - cord / 2 + 2.2:.2f}" width="{2 * half + 2}" height="{cord:.2f}" fill="#000000" fill-opacity="0.35" filter="url(#r-blur)"/>
    <rect x="{left - 1}" y="{ky - cord / 2:.2f}" width="{2 * half + 2}" height="{cord:.2f}" fill="url(#r-cord)"/>
    <g clip-path="url(#r-cordclip)" stroke="{p["twist"]}" stroke-width="{cord * 0.16:.2f}" stroke-opacity="0.7">{twists}</g>
  </g>{seal(cx, ky, 22, "r-seal", wax, glass=True)}'''
        cord_defs = f'''
    <linearGradient id="r-cord" gradientUnits="userSpaceOnUse" x1="0" y1="{ky - cord / 2:.2f}" x2="0" y2="{ky + cord / 2:.2f}">
      <stop offset="0" stop-color="{p["cord"][0]}"/><stop offset="1" stop-color="{p["cord"][1]}"/></linearGradient>
    <clipPath id="r-cordclip"><rect x="{left - 1}" y="{ky - cord / 2:.2f}" width="{2 * half + 2}" height="{cord:.2f}"/></clipPath>
    <filter id="r-blur" x="-10%" y="-50%" width="120%" height="200%"><feGaussianBlur stdDeviation="1.1"/></filter>'''
    else:
        paper = "night" if night else "day"
        x, y, w, h = (22, 24, 84, 68) if what == "calendar" else (22, 28, 84, 62)
        on = f'''
  </g>{HOLDS[what](x, y, w, h, paper, wax, "p", seal_r=16, glass=True, lift=1.6)}'''
        cord_defs = ""
    return svg(f'''
  <defs>
    <clipPath id="r-clip"><path d="{d}"/></clipPath>
    <linearGradient id="r-face" gradientUnits="userSpaceOnUse" x1="0" y1="{top}" x2="0" y2="{top + face_h:.2f}">
      <stop offset="0" stop-color="{p["face"][0]}"/><stop offset="1" stop-color="{p["face"][1]}"/></linearGradient>
    <linearGradient id="r-light" gradientUnits="userSpaceOnUse" x1="0" y1="{top}" x2="0" y2="{bottom}">
      <stop offset="0" stop-color="#ffffff" stop-opacity="{float(p["light"]) + (0.04 if night else 0.1):.2f}"/><stop offset="0.55" stop-color="#ffffff" stop-opacity="0"/></linearGradient>
    <linearGradient id="r-rim" gradientUnits="userSpaceOnUse" x1="0" y1="{top}" x2="0" y2="{bottom}">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.7"/><stop offset="0.22" stop-color="#ffffff" stop-opacity="0"/>
      <stop offset="0.8" stop-color="#000000" stop-opacity="0"/><stop offset="1" stop-color="#000000" stop-opacity="0.35"/></linearGradient>
    <filter id="r-shadow" x="-10%" y="-10%" width="120%" height="125%">
      <feDropShadow dx="0" dy="1.4" stdDeviation="1.6" flood-color="#000000" flood-opacity="{"0.5" if night else "0.3"}"/></filter>{cord_defs}
  </defs>
  <path d="{d}" fill="{p["back"]}" filter="url(#r-shadow)"/>
  <g clip-path="url(#r-clip)">
    <path d="{d}" transform="translate(0 {-depth * 0.34:.2f})" fill="{p["wax"]}"/>
    <path d="{d}" transform="translate(0 {-depth * 0.5:.2f})" fill="{p["front"]}"/>
    <path d="{d}" transform="translate(0 {-depth:.2f})" fill="url(#r-face)"/>
    <g fill="none" stroke="{p["grain"][0]}" stroke-opacity="{p["grain"][1]}" stroke-width="0.9">{"".join(f'<path d="{g}"/>' for g in grain)}</g>
    <path d="{d}" transform="translate(0 {-depth:.2f})" fill="url(#r-light)"/>
    <path d="{d}" fill="none" stroke="url(#r-rim)" stroke-width="1.6"/>{on}''')


# Every design: its name in the files and the settings, its name in Settings, its drawing; the prototypes' names
# (D1 to D4, A1 to A4, all chosen 2026-12-26) after each. Each draws Mail's look, or Calendar's or Contacts' (`what`).
DESIGNS = {
    "tablet": ("Tablet", tablet_object),                       # D3
    "tablet-square": ("Square Tablet", tablet_square),         # D2
    "tablet-tile": ("Tablet on a Tile", tablet_tile),          # D1
    "tablet-boxwood": ("Boxwood Tablet", tablet_boxwood),      # D4
    "envelope": ("Envelope", envelope_object),                 # A3
    "envelope-square": ("Square Envelope", envelope_square),   # A2
    "envelope-tile": ("Envelope on a Tile", envelope_tile),    # A1
    "envelope-blue": ("Blue Envelope", envelope_blue),         # A4
    "tablet-rounded": ("Rounded Tablet", tablet_rounded),      # the Mac's way on Linux (maintainer, 2026-12-28)
}
LINUX_DEFAULT = "tablet"  # the maintainer's choice, 2026-12-26
MAC_DEFAULT = "tablet-square"  # the maintainer's choice, 2026-12-26
WAX_DEFAULT = "red"  # the maintainer's choice, 2026-12-26; violet the alternative

# The three launchers (DESIGN.md, "Calendar and Contacts have launchers of their own"): what each holds, and its
# icon's name, every look's file named from it.
APPS = {"mail": "dev.hviid.Cera", "calendar": "dev.hviid.Cera.Calendar", "contacts": "dev.hviid.Cera.Contacts"}

# Every look: each design by day and by night, its seal red or violet, for each launcher. Its name is the design's,
# with -night for the night drawing and -violet for the violet seal.
LOOKS = [(design, night, wax, what) for what in APPS for wax in OFFERED_WAXES for design in DESIGNS for night in (False, True)]
# The Dev build's: the same drawings by day and by night, for each launcher, in its own wax.
DEV_LOOKS = [(design, night, "dev", what) for what in APPS for design in DESIGNS for night in (False, True)]


def look_name(design, night, wax):
    return design + ("-night" if night else "") + ("" if wax == WAX_DEFAULT else f"-{wax}")


def file_name(design, night, wax, what="mail"):
    """The file of a look, named from its launcher's icon (`dev.hviid.Cera.Calendar-envelope-night.svg`); the Dev
    build's (`dev.hviid.Cera.Dev`, `dev.hviid.Cera.Dev.Calendar`) are named for it, its wax being its own."""
    look = design + ("-night" if night else "")
    if wax == "dev":
        app = APPS[what].replace("dev.hviid.Cera", "dev.hviid.Cera.Dev", 1)
        return f"{app}.svg" if look == LINUX_DEFAULT else f"{app}-{look}.svg"
    look, app = look_name(design, night, wax), APPS[what]
    return f"{app}.svg" if look == LINUX_DEFAULT else f"{app}-{look}.svg"


# ------------------------------------------------------------------------------------------------- the symbolic icon
#
# The envelope's outline and flap, and the seal a solid blob at the flap's point, cut clear of the flap's lines. No
# letter in it: a letter in a round, in one colour and at 16 pixels, is read as the copyright sign. One evenodd path,
# as GTK draws symbolic icons with a renderer that ignores masks; KDE's stylesheet, so Plasma's tray draws it in its
# text colour (DESIGN.md, "The tray and the menu bar item").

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


def symbolic_icon(badge=None):
    """Wide rather than square, the frame 1.5 wide and the seal low, hanging over the bottom edge: a squarer frame,
    heavier, with the seal in its middle, was read as a camera. `badge` is the tray's state (DESIGN.md, "The tray and
    the menu bar item"): a dot at the top right for unread mail that notifies; the family's exclamation mark in a disc
    at the bottom right while an account must sign in again; the whole icon faded while Proton cannot be reached."""
    from shapely.geometry import LineString, Point, Polygon, box

    core = box(2.85, 4.1, 13.15, 11.9)
    outer = core.buffer(2.35, quad_segs=12)  # 0.5..15.5 by 1.75..14.25, its line centred on 1.25..14.75 by 2.5..13.5
    frame = outer.difference(core.buffer(0.85, quad_segs=12))
    centre, radius = (8, 10.4), 2.6
    wax = Polygon(blob_points(*centre, radius, n=40))
    clearing = Polygon(blob_points(*centre, radius + 0.9, n=40))
    flap = LineString([(1.55, 2.9), (8, 8.8), (14.45, 2.9)]).buffer(0.7, quad_segs=8).intersection(outer)
    shape = frame.union(flap).difference(clearing).union(wax).simplify(0.01)
    fill = "fill:currentColor"
    # The badge is a path of its own in the desktop's own red or amber, the envelope in the bar's colour: GNOME's
    # symbolic recolouring fills `.error` and `.warning` with the shell's error and warning colours, Plasma's
    # `current-color-scheme` stylesheet fills `ColorScheme-NegativeText` and `NeutralText` with its scheme's. So new
    # mail is a red dot on the one-colour icon too, seen at a glance (DESIGN.md, "The tray and the menu bar item").
    badge_path = ""
    if badge == "unread":
        spot = Point(12.9, 3.2)
        shape = shape.difference(spot.buffer(3.7, quad_segs=12))
        dot = spot.buffer(2.8, quad_segs=12).simplify(0.01)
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
    """The top bar icon in colour (Preferences, General: Colour Icon): the day envelope with its red seal, alone on the
    grid, as the Tablet's day drawing is the app icon; the tray's states as the symbolic icon has them, a badge cut clear
    of the paper by a ring in the bar's dark: a red dot at the top right for unread mail that notifies (the dot is
    brighter than the seal's wax, so it is not taken for it), an amber disc with an exclamation mark at the bottom right
    while an account must sign in again, the whole icon faded while Proton cannot be reached."""
    body = envelope(6, 24, 116, 80, 4, "day", "red", seal_r=19)
    if badge == "unread":
        body += ('\n  <circle cx="108" cy="30" r="19" fill="#1e1e1e" fill-opacity="0.55"/>'
                 '\n  <circle cx="108" cy="30" r="15" fill="#e5242b"/>')
    elif badge == "sign-in":
        body += ('\n  <circle cx="104" cy="92" r="26" fill="#1e1e1e" fill-opacity="0.55"/>'
                 '\n  <circle cx="104" cy="92" r="22" fill="#f5a30a"/>'
                 '\n  <rect x="99.5" y="77" width="9" height="19" rx="4.5" fill="#ffffff"/>'
                 '\n  <circle cx="104" cy="105" r="5" fill="#ffffff"/>')
    elif badge == "offline":
        body = f'\n  <g opacity="0.45">{body}\n  </g>'
    return svg(body)


# ------------------------------------------------------------------------------------------------------------ the sheet

def sheet(target: Path, svgs: Path, apps=tuple(APPS)):
    """Every look of the launchers named (Mail, Calendar and Contacts by default), large and at 48 and 16 pixels (16
    also enlarged, pixel for pixel), on GNOME's light and dark backgrounds, a design to a column, a row each for day
    and night in red and then in violet, the launchers' rows of one look side by side, as Verso's linux-app-icon.py
    --sheet lays them out; and, with Mail, the symbolic icon at 16 and 32 pixels."""
    import io
    import resvg_py
    from PIL import Image, ImageDraw, ImageFont

    def render(path, side):
        return Image.open(io.BytesIO(bytes(resvg_py.svg_to_bytes(svg_path=str(path), width=side, height=side)))).convert("RGBA")

    backgrounds = ((0xFA, 0xFA, 0xFB), (0x22, 0x22, 0x26))
    large, enlarged = 192, 4
    font = ImageFont.load_default(size=17)
    panel_width = 10 + large + 12 + 48 + 12 + 16 + 12 + 16 * enlarged + 10
    panel_height, label_height = large + 20, 34
    cell_width, cell_height = panel_width + 10, label_height + 2 * panel_height + 10
    rows = [(night, wax, what) for wax in OFFERED_WAXES for night in (False, True) for what in apps]
    symbolic = 120 if "mail" in apps else 0
    page = Image.new("RGBA", (cell_width * len(DESIGNS) + 10, cell_height * len(rows) + 10 + symbolic), (0xC8, 0xC8, 0xC8, 255))
    draw = ImageDraw.Draw(page)
    for column, (design, (title, _)) in enumerate(DESIGNS.items()):
        for row, (night, wax, what) in enumerate(rows):
            source = svgs / file_name(design, night, wax, what)
            left, top = 10 + column * cell_width, 10 + row * cell_height
            default = " (Linux)" if design == LINUX_DEFAULT else " (Mac)" if design == MAC_DEFAULT else ""
            draw.text((left + 4, top + 6), f"{what.title()}: {title}{default}, {'night' if night else 'day'}, {wax}",
                      fill=(0x20, 0x20, 0x20), font=font)
            pictures = [render(source, large), render(source, 48), render(source, 16)]
            pictures.append(pictures[-1].resize((16 * enlarged, 16 * enlarged), Image.NEAREST))
            for index, background in enumerate(backgrounds):
                panel_top = top + label_height + index * panel_height
                draw.rectangle((left, panel_top, left + panel_width - 1, panel_top + panel_height - 1), fill=background)
                x = left + 10
                for picture in pictures:
                    page.alpha_composite(picture, (x, panel_top + (panel_height - picture.height) // 2))
                    x += picture.width + 12
    if not symbolic:
        target.parent.mkdir(parents=True, exist_ok=True)
        page.convert("RGB").save(target)
        print(f"wrote {target}")
        return
    top = 10 + len(rows) * cell_height
    draw.text((14, top + 6), "Symbolic, 16 and 32 pixels, and 16 enlarged", fill=(0x20, 0x20, 0x20), font=font)
    x = 10
    for index, background in enumerate(backgrounds):
        draw.rectangle((x, top + 34, x + 220, top + 110), fill=background)
        for side, dx in ((16, 10), (32, 36)):
            icon = render(svgs / "dev.hviid.Cera-symbolic.svg", side)
            if index:
                alpha = icon.split()[3]
                icon = Image.new("RGBA", icon.size, (0xEE, 0xEE, 0xEC, 255))
                icon.putalpha(alpha)
            page.alpha_composite(icon, (x + dx, top + 40))
            if side == 16:
                page.alpha_composite(icon.resize((64, 64), Image.NEAREST), (x + 80, top + 40))
        x += 230
    target.parent.mkdir(parents=True, exist_ok=True)
    page.convert("RGB").save(target)
    print(f"wrote {target}")


def main():
    here = Path(__file__).resolve().parent
    if sys.argv[1:2] == ["--sheet"] and len(sys.argv) >= 3 and all(app in APPS for app in sys.argv[3:]):
        sheet(Path(sys.argv[2]).resolve(), here, tuple(sys.argv[3:]) or tuple(APPS))
        return
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else here
    out.mkdir(parents=True, exist_ok=True)
    for design, night, wax, what in LOOKS + DEV_LOOKS:
        (out / file_name(design, night, wax, what)).write_text(DESIGNS[design][1](night, wax, what))
    (out / "dev.hviid.Cera-symbolic.svg").write_text(symbolic_icon())
    for badge in BADGES:
        (out / f"dev.hviid.Cera-{badge}-symbolic.svg").write_text(symbolic_icon(badge))
    (out / "cera-archive-symbolic.svg").write_text(archive_icon())
    (out / "cera-tag-symbolic.svg").write_text(tag_icon())
    (out / "dev.hviid.Cera-tray.svg").write_text(tray_colour_icon())
    for badge in BADGES:
        (out / f"dev.hviid.Cera-tray-{badge}.svg").write_text(tray_colour_icon(badge))
    print(f"wrote {len(LOOKS)} looks for Mail, Calendar and Contacts, {len(DEV_LOOKS)} in the Dev build's wax, and the symbolic icon, with its {len(BADGES)} tray states in one colour and in colour, into {out}")


if __name__ == "__main__":
    main()
