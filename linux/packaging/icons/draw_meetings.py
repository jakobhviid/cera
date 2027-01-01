#!/usr/bin/env python3
"""Draws the meeting services' small marks (`linux/cera/icons/cera-meeting-*-symbolic.svg`).

Each known service gets a monogram: a rounded square with the service's letter cut out of it, the letter drawn as
strokes of one weight so that all fourteen look like one family. The mark is never the service's logo (AGENTS.md: a
service's mark may identify it, and is never Cera's icon or branding); it sits beside the service's name, never instead
of it. A service Cera does not know has a plain video camera.

    python3 -I linux/packaging/icons/draw_meetings.py [OUT_DIR]

needs `shapely` (pip install shapely); the SVGs it writes are committed, so the build does not.
"""
import math
import sys
from pathlib import Path

from shapely.geometry import LineString, Polygon, box
from shapely.ops import unary_union

WEIGHT = 1.5
L, R, T, B, M = 5.75, 10.25, 5.3, 10.7, 8.0
NAME = "cera-meeting-{}-symbolic.svg"


def arc(cx, cy, rx, ry, start, end, steps=24):
    """Points of an ellipse arc, angles in degrees counter-clockwise from +x (screen y points down)."""
    return [
        (cx + rx * math.cos(math.radians(a)), cy - ry * math.sin(math.radians(a)))
        for a in [start + (end - start) * i / steps for i in range(steps + 1)]
    ]


def ring(cx, cy, rx, ry):
    return arc(cx, cy, rx, ry, 0, 360, 48)


# Each letter: the strokes (polylines) its monogram is drawn with.
LETTERS = {
    "P": [[(L, B), (L, T), (8.3, T)] + arc(8.3, T + 1.6, 1.6, 1.6, 90, -90)[1:] + [(L, T + 3.2)]],
    "Z": [[(L, T), (R, T), (L, B), (R, B)]],
    "G": [arc(M, 8.0, 2.3, 2.6, 40, 360, 40) + [(8.3, 8.0)]],
    "T": [[(L - 0.2, T), (R + 0.2, T)], [(M, T), (M, B)]],
    "S": [arc(M, 6.7, 2.3, 1.3, 20, 270, 24) + arc(M, 9.3, 2.3, 1.3, 90, -160, 24)[1:]],
    "W": [[(L - 0.6, T), (6.7, B), (M, 7.4), (9.3, B), (R + 0.6, T)]],
    "J": [[(9.9, T), (9.9, 9.1)] + arc(8.4, 9.1, 1.5, 1.5, 0, -180, 16)[1:]],
    "Y": [[(L - 0.2, T), (M, 8.1)], [(R + 0.2, T), (M, 8.1)], [(M, 8.1), (M, B)]],
    "O": [ring(M, 8.0, 2.3, 2.6)],
    "K": [[(L, T), (L, B)], [(R, T), (L + 0.2, 8.3)], [(7.3, 7.6), (R, B)]],
    "H": [[(L, T), (L, B)], [(R, T), (R, B)], [(L, 8.0), (R, 8.0)]],
    "B": [
        [(L, B), (L, T), (8.4, T)] + arc(8.4, T + 1.35, 1.35, 1.35, 90, -90)[1:] + [(L, T + 2.7)],
        [(8.4, T + 2.7)] + arc(8.4, T + 4.05, 1.35, 1.35, 90, -90)[1:] + [(L, B)],
    ],
    "C": [arc(M, 8.0, 2.3, 2.6, 40, 320, 40)],
    "R": [
        [(L, B), (L, T), (8.3, T)] + arc(8.3, T + 1.6, 1.6, 1.6, 90, -90)[1:] + [(L, T + 3.2)],
        [(7.6, T + 3.2), (R, B)],
    ],
}

# The service, its letter (every letter is one of the service's own where it has one that is free, else another).
MARKS = {
    "proton-meet": "P",
    "zoom": "Z",
    "google-meet": "G",
    "teams": "T",
    "slack": "S",
    "webex": "W",
    "jitsi": "J",
    "whereby": "Y",
    "goto": "O",
    "skype": "K",
    "zoho": "H",
    "bluejeans": "B",
    "chime": "C",
    "ringcentral": "R",
}


def badge():
    return box(1, 1, 15, 15).buffer(-3.5).buffer(3.5, resolution=12)


def monogram(letter):
    strokes = [LineString(points).buffer(WEIGHT / 2, cap_style=3, join_style=1, resolution=6) for points in LETTERS[letter]]
    return badge().difference(unary_union(strokes))


def video():
    body = box(1.2, 4.2, 10.6, 11.8).buffer(-1.6).buffer(1.6, resolution=8)
    lens = Polygon([(11.6, 7.0), (14.8, 4.6), (14.8, 11.4), (11.6, 9.0)])
    return unary_union([body, lens])


def path(shape):
    polygons = list(shape.geoms) if hasattr(shape, "geoms") else [shape]
    parts = []
    for polygon in polygons:
        for ring_ in [polygon.exterior, *polygon.interiors]:
            points = [f"{x:.2f} {y:.2f}".replace(".00", "") for x, y in ring_.simplify(0.02).coords[:-1]]
            parts.append("M " + " L ".join(points) + " Z")
    return " ".join(parts)


def svg(shape):
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg height="16px" viewBox="0 0 16 16" width="16px" xmlns="http://www.w3.org/2000/svg">\n'
        f'    <path d="{path(shape)}" fill="#2e3436" fill-rule="evenodd"/>\n'
        "</svg>\n"
    )


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[2] / "cera" / "icons"
    for name, letter in MARKS.items():
        (out / NAME.format(name)).write_text(svg(monogram(letter)))
    (out / NAME.format("video")).write_text(svg(video()))


if __name__ == "__main__":
    main()
