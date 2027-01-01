#!/usr/bin/env python3
"""Cera's Mac icons (DESIGN.md, "The icon"), from the Linux drawings' own shapes (linux/packaging/icons/draw.py: the
rounded square's frame, `drawing()`), so a change to a drawing there comes here when this runs again. Writes into
mac/Icons/, one folder for each app and one for the core process:

    Mail/, Calendar/, Contacts/
        AppIcon.icon                 the Icon Composer document macOS 26 and later show: the ground (Ivory) its fill, in the
                                     light and the dark appearance alike (maintainer, 2026-12-29), the drawing's pieces
                                     as layers the system lights (the wax dot its own layer), tinted and clear made by
                                     the system from them
        AppIconDev.icon              the same with the Dev build's blue dot
        Assets.xcassets/
            AppIcon.appiconset       the asset catalogue's icon for macOS 15, every size a Mac icon set lists, on the
                                     drawing's own square, with its soft shadow
            AppIconDev.appiconset    the Dev build's
            AppIconImage-<look>.imageset      every look of the rounded square (ivory, ivory-violet, ink, ink-violet,
                                     red: draw.py's look names), one 1024 pixel picture each, which Settings, General,
                                     App Icon shows and the app sets as the Dock's and the app switcher's icon while it
                                     runs (`NSApplication.applicationIconImage`)
            AppIconImageDev-<ground>.imageset the Dev build's: its blue dot on each ground
            MeetIconImage-<look>.imageset, MeetIconImageDev-<ground>.imageset
                                     in Mail's alone: the Meet window's icon (draw.py's `meet_icon`, the tiles), in
                                     each look of the rounded square, for the window to show in the look chosen
    Core/
        AppIcon.icon, AppIconDev.icon, Assets.xcassets/AppIcon.appiconset, AppIconDev.appiconset
                                     the core process's mark, which notifications and Login Items show: Cera Mail's
                                     drawing (Ivory, its dot red, the family's brand), the Dev build's blue
        Assets.xcassets/MenuBarIcon[Unread|SignIn|Offline].imageset
                                     the menu bar item's template images, from the symbolic icon
                                     (linux/packaging/icons/dev.hviid.Cera-symbolic.svg and its states), 16 points at 1x
                                     and 2x, one colour (macOS draws it in the menu bar's own): the letter; unread mail
                                     that alerts, a dot at the upper right; an account must sign in again, a key badge at
                                     the lower right (the Mac's own, docs/parity.md); Proton out of reach, faded and
                                     struck through. The same in the Dev build

    mac/make-icons.py                       write all of it into mac/Icons/
    mac/make-icons.py --out DIR             into DIR instead (for trying a change)
    mac/make-icons.py --sheet FILE.png      lay every icon out side by side, at the sizes the Mac shows them, on light and
                                            dark, for looking at a change; writes nothing else. With --glass DIR, the
                                            renderings of the Icon Composer documents that --render made are added
    mac/make-icons.py --render              on the Mac: have Icon Composer's ictool draw each document as macOS 26 and
                                            later do (light, dark, tinted and clear), into mac/build/icons/, for the sheet

The PNGs are committed, as the Mac has no SVG renderer to make them. Needs python3 and rsvg-convert (the Fedora
toolbox `cera` has both), and Pillow for --sheet; run it again when a drawing changes.

What changes from the Linux drawing, so the dot stands on Apple's square:
- The ground is the document's own fill, so macOS 26 and later shape, light and shade the icon as their own; the
  drawing's pieces are its layers, without the filters (drop shadows) an icon's layers cannot carry: each group has the
  system's shadow instead.
- The square is the drawing's own (12 to 116 of 128, 832 of 1024: half a unit past Apple's grid on each side, drawn so
  its edges fall on whole pixels at 32), at 16 to 1024 pixels in the catalogue's PNGs. The three apps differ by the
  drawing alone: Mail's flap and seal, Calendar's band and days with today in wax, Contacts' card's person.
- The menu bar images are drawn on the 16 pixel grid (the letter's edges are on whole pixels at 1x and 2x) and carry
  alpha alone.
"""
import argparse
import importlib.util
import json
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
ICONS = HERE.parent / "linux" / "packaging" / "icons"
spec = importlib.util.spec_from_file_location("draw", ICONS / "draw.py")
draw = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(draw)

SVG = "http://www.w3.org/2000/svg"
ET.register_namespace("", SVG)

# The drawing's rounded square on the 128 grid: the Icon Composer canvas is exactly it.
CX, CY, HALF = draw.APPLE
BOX = f"{CX - HALF:g} {CY - HALF:g} {2 * HALF:g} {2 * HALF:g}"
CANVAS = 1024
# The sizes of a Mac icon set, in points, each at 1x and 2x.
POINT_SIZES = (16, 32, 128, 256, 512)
# The picture of each look, in pixels (shown at half that, at 2x).
IMAGE_PIXELS = 1024
APPS = {"Mail": "mail", "Calendar": "calendar", "Contacts": "contacts"}
DEV_GROUNDS = draw.GROUND_ORDER
ICTOOL = Path("/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool")


# ---------------------------------------------------------------------------------------------------- rendering

def render_png(source, pixels, target):
    """The SVG text as an 8-bit RGBA PNG, `pixels` square, with rsvg-convert."""
    target.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsvg-convert", "-w", str(pixels), "-h", str(pixels), "-o", str(target)], input=source.encode(),
                   check=True)


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n")


def clean(folder):
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True)


# --------------------------------------------------------------------------------------- the Icon Composer documents

def srgb(hex_colour):
    r, g, b = (int(hex_colour[i:i + 2], 16) / 255 for i in (1, 3, 5))
    return f"srgb:{r:.5f},{g:.5f},{b:.5f},1.00000"


def fill(top, bottom):
    return {"linear-gradient": [srgb(top), srgb(bottom)],
            "orientation": {"start": {"x": 0.5, "y": 0}, "stop": {"x": 0.5, "y": 1}}}


def pieces(glyph, wax):
    """The drawing's pieces on its ground, from `draw.drawing`'s own markup, as (name, [SVG elements]) from the bottom
    up, and the definitions they use. The ground and its hairline are left out (the document's fill is the ground);
    the filters are taken off (a layer carries none); the last element of each drawing is its dot of wax."""
    body, defs = draw.drawing(glyph, "ivory", wax, "mac")
    root = ET.fromstring(f'<svg xmlns="{SVG}">{body}</svg>')
    elements = list(root)
    assert elements[0].get("filter") == "url(#ts)", "draw.py's ground is no longer the first element"
    elements = [e for e in elements[1:] if e.get("fill") != "none"]  # the ground's hairline
    for element in elements:
        for node in element.iter():
            node.attrib.pop("filter", None)
    text = [ET.tostring(e, encoding="unicode").replace(f' xmlns="{SVG}"', "") for e in elements]
    defs = re.sub(r"<filter .*?</filter>", "", defs, flags=re.S)
    if glyph == "mail":
        assert len(text) == 2, "Mail is the flap and the seal"
        named = [("Flap", text[:1]), ("Seal", text[1:])]
    elif glyph == "calendar":
        minor = [t for t, e in zip(text, elements) if e.tag == f"{{{SVG}}}circle" and e.get("fill-opacity")]
        assert len(text) == len(minor) + 2, "Calendar is the band, the days and today"
        named = [("Band", text[:1]), ("Days", minor), ("Today", text[-1:])]
    else:
        assert len(text) == 2, "Contacts is the person's body and head"
        named = [("Body", text[:1]), ("Head", text[1:])]
    return named, defs


def layer_svg(elements, defs):
    return (f'<svg xmlns="{SVG}" width="{CANVAS}" height="{CANVAS}" viewBox="{BOX}">\n'
            f'  <!-- {draw.NOTE} Written by mac/make-icons.py from linux/packaging/icons/draw.py. -->\n'
            f'  <defs>{defs}</defs>\n  {"".join(elements)}\n</svg>\n')


def document(glyph, dev, target):
    """An Icon Composer document: Ivory the fill, in both appearances, and a group for each piece, the dot on top."""
    top, bottom = draw.GROUNDS["ivory"][:2]
    named, defs = pieces(glyph, "dev" if dev else "red")
    clean(target)
    assets = target / "Assets"
    assets.mkdir()
    groups = []
    for name, elements in reversed(named):
        file = f"{name.lower()}.svg"
        (assets / file).write_text(layer_svg(elements, defs))
        groups.append({"name": name, "layers": [{"name": name, "image-name": file, "glass": False}],
                       "shadow": {"kind": "neutral", "opacity": 0.5}, "translucency": {"enabled": False, "value": 0.5}})
    write_json(target / "icon.json", {
        "fill-specializations": [{"value": fill(top, bottom)}, {"appearance": "dark", "value": fill(top, bottom)}],
        "groups": groups,
        "supported-platforms": {"squares": "shared"},
    })


# --------------------------------------------------------------------------------------------- the asset catalogue

CATALOG_INFO = {"info": {"author": "xcode", "version": 1}}


def appiconset(folder, source):
    """Every size of a Mac icon set, drawn from the SVG itself at that size, not scaled down."""
    clean(folder)
    images = []
    for points in POINT_SIZES:
        for scale in (1, 2):
            name = f"icon_{points}x{points}{'@2x' if scale == 2 else ''}.png"
            render_png(source, points * scale, folder / name)
            images.append({"filename": name, "idiom": "mac", "scale": f"{scale}x", "size": f"{points}x{points}"})
    write_json(folder / "Contents.json", {"images": images, **CATALOG_INFO})


def imageset(folder, source, pixels):
    """One picture of 2x: `pixels` square, shown at half that."""
    clean(folder)
    stem = folder.name.removesuffix(".imageset")
    name = f"{stem}@2x.png"
    render_png(source, pixels, folder / name)
    write_json(folder / "Contents.json", {"images": [{"filename": name, "idiom": "universal", "scale": "2x"}],
                                           **CATALOG_INFO})


def app(name, glyph, out):
    folder = out / name
    catalog = folder / "Assets.xcassets"
    write_json(catalog / "Contents.json", CATALOG_INFO)
    for dev in (False, True):
        build = "AppIconDev" if dev else "AppIcon"
        wax = "dev" if dev else "red"
        document(glyph, dev, folder / f"{build}.icon")
        appiconset(catalog / f"{build}.appiconset", draw.icon(glyph, "ivory", wax, "mac", square=draw.APPLE))
    for ground, wax in draw.LOOKS:
        look = draw.look_name(ground, wax, "gnome")
        imageset(catalog / f"AppIconImage-{look}.imageset", draw.icon(glyph, ground, wax, "mac", square=draw.APPLE), IMAGE_PIXELS)
    for ground in DEV_GROUNDS:
        imageset(catalog / f"AppIconImageDev-{ground}.imageset", draw.icon(glyph, ground, "dev", "mac", square=draw.APPLE), IMAGE_PIXELS)
    if name == "Mail":
        meet(catalog)


def meet(catalog):
    """The Meet window's icon in every look of the rounded square, beside Mail's, whose app opens a meeting."""
    for ground, wax in draw.LOOKS:
        look = draw.look_name(ground, wax, "gnome")
        imageset(catalog / f"MeetIconImage-{look}.imageset", draw.meet_icon(ground, wax, "mac", square=draw.APPLE), IMAGE_PIXELS)
    for ground in DEV_GROUNDS:
        imageset(catalog / f"MeetIconImageDev-{ground}.imageset", draw.meet_icon(ground, "dev", "mac", square=draw.APPLE), IMAGE_PIXELS)


# ------------------------------------------------------------------------------------------- the menu bar's images
#
# The symbolic icon's letter and its states are the committed SVGs (written by draw.py, which needs shapely): the paths
# are read from them, so the Mac's images are the Linux icon's own shapes and this script needs nothing more than
# rsvg-convert. What a state adds is cut clear of the letter, as the Linux states do.

MENU_POINTS = 16
FADED = 0.4
GAP = 1.0
# The sign-in badge at the lower right: its centre and radius on the 16 pixel grid (the letter's corner is at 15, 14).
BADGE = (12.1, 12.1, 3.9)
# The strike for Proton out of reach, from the upper left to the lower right, round-capped.
STRIKE = ((2.6, 2.4), (13.4, 14.4), 1.5)


def symbolic_paths(name):
    """The path data of a symbolic SVG, by its CSS class: the letter's `ColorScheme-Text` and a badge's own."""
    text = (ICONS / name).read_text()
    paths = {}
    for match in re.finditer(r'<path class="(ColorScheme-\w+)[^"]*"[^>]*? d="([^"]+)"', text):
        paths[match.group(1)] = match.group(2)
    return paths


def key():
    """A key at the badge's centre, its bow at the upper left and its bit at the lower right, as a key lies in a hand:
    a ring, a shaft and two teeth, in the badge's coordinates (a disc of radius 3.9), cut out of the disc."""
    return ('<g transform="rotate(45)" fill="#000000">'
            '<path fill-rule="evenodd" d="M-0.2 0 A1.4 1.4 0 1 1 -3 0 A1.4 1.4 0 1 1 -0.2 0 Z '
            'M-1.15 0 A0.5 0.5 0 1 0 -2.05 0 A0.5 0.5 0 1 0 -1.15 0 Z"/>'
            '<rect x="-0.4" y="-0.45" width="3.2" height="0.9"/>'
            '<rect x="1.3" y="0.4" width="0.75" height="1.3"/><rect x="2.3" y="0.4" width="0.7" height="1.0"/></g>')


def menu_icon(state):
    letter = symbolic_paths("dev.hviid.Cera-symbolic.svg")["ColorScheme-Text"]
    defs = body = ""
    if state == "unread":
        paths = symbolic_paths("dev.hviid.Cera-unread-symbolic.svg")
        body = (f'<path fill="#000000" fill-rule="evenodd" d="{paths["ColorScheme-Text"]}"/>'
                f'<path fill="#000000" d="{paths["ColorScheme-NegativeText"]}"/>')
    elif state == "sign-in":
        x, y, r = BADGE
        defs = (f'<mask id="cut" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16"><rect width="16" '
                f'height="16" fill="#ffffff"/><circle cx="{x}" cy="{y}" r="{r + GAP}" fill="#000000"/></mask>'
                f'<mask id="key" maskUnits="userSpaceOnUse" x="{-r}" y="{-r}" width="{2 * r}" height="{2 * r}">'
                f'<circle r="{r}" fill="#ffffff"/>{key()}</mask>')
        body = (f'<path mask="url(#cut)" fill="#000000" fill-rule="evenodd" d="{letter}"/>'
                f'<g transform="translate({x} {y})" mask="url(#key)"><circle r="{r}" fill="#000000"/></g>')
    elif state == "offline":
        (x1, y1), (x2, y2), width = STRIKE
        line = f'x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke-linecap="round"'
        defs = (f'<mask id="cut" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16"><rect width="16" '
                f'height="16" fill="#ffffff"/><line {line} stroke="#000000" stroke-width="{width + 2 * GAP}"/></mask>')
        body = (f'<path mask="url(#cut)" fill="#000000" fill-opacity="{FADED}" fill-rule="evenodd" d="{letter}"/>'
                f'<line {line} stroke="#000000" stroke-width="{width}"/>')
    else:
        body = f'<path fill="#000000" fill-rule="evenodd" d="{letter}"/>'
    return (f'<svg xmlns="{SVG}" width="16" height="16" viewBox="0 0 16 16">\n'
            f"  <!-- Cera's menu bar icon, {state or 'plain'}, one colour: a template image. Written by "
            f"mac/make-icons.py from the symbolic icon. -->\n  <defs>{defs}</defs>\n  {body}\n</svg>\n")


MENU_STATES = {"MenuBarIcon": "plain", "MenuBarIconUnread": "unread", "MenuBarIconSignIn": "sign-in",
               "MenuBarIconOffline": "offline"}


def core(out):
    folder = out / "Core"
    catalog = folder / "Assets.xcassets"
    write_json(catalog / "Contents.json", CATALOG_INFO)
    for dev in (False, True):
        build = "AppIconDev" if dev else "AppIcon"
        document("mail", dev, folder / f"{build}.icon")
        appiconset(catalog / f"{build}.appiconset", draw.icon("mail", "ivory", "dev" if dev else "red", "mac", square=draw.APPLE))
    for name, state in MENU_STATES.items():
        folder = catalog / f"{name}.imageset"
        clean(folder)
        images = []
        for scale in (1, 2):
            file = f"{name}@{scale}x.png"
            render_png(menu_icon(state), MENU_POINTS * scale, folder / file)
            images.append({"filename": file, "idiom": "universal", "scale": f"{scale}x"})
        write_json(folder / "Contents.json", {"images": images, **CATALOG_INFO,
                                              "properties": {"template-rendering-intent": "template"}})


# ------------------------------------------------------------------------------------------------ on the Mac: ictool

def render_documents(out, work):
    """Have ictool draw each document as macOS 26 and later do, in each rendition, into `work` (run on the Mac)."""
    clean(work)
    documents = [(app_name, out / app_name / f"{build}.icon", build) for app_name in APPS for build in ("AppIcon", "AppIconDev")]
    for app_name, document_folder, build in documents:
        for rendition in ("Default", "Dark", "TintedLight", "TintedDark", "ClearLight", "ClearDark"):
            subprocess.run([str(ICTOOL), str(document_folder), "--export-image", "--output-file",
                            str(work / f"{app_name}-{build}-{rendition}.png"), "--platform", "macOS", "--rendition",
                            rendition, "--width", "256", "--height", "256", "--scale", "2"], check=True,
                           stdout=subprocess.DEVNULL)
    print(f"wrote {len(list(work.glob('*.png')))} renderings into {work}")


# -------------------------------------------------------------------------------------------------- the sheet

def sheet(target, out, glass=None):
    """Every icon in `out` as the Mac shows it: the catalogue's sizes on a light and a dark window, the looks, the menu
    bar's images on a light and a dark bar (at 1x, 2x and enlarged), and, if `glass` holds ictool's renderings, those."""
    from PIL import Image, ImageDraw, ImageFont

    font = ImageFont.load_default(size=17)
    small = ImageFont.load_default(size=13)
    width = 1560
    page = Image.new("RGB", (width, 6000), "#c9c9c9")
    pen = ImageDraw.Draw(page)

    def load(path, side=None):
        image = Image.open(path).convert("RGBA")
        return image.resize((side, side), Image.LANCZOS) if side else image

    def paste(image, x, y):
        page.paste(image, (x, y), image)

    def enlarge(image, k):
        return image.resize((image.width * k, image.height * k), Image.NEAREST)

    y = 10
    for name in APPS:
        catalog = out / name / "Assets.xcassets"
        for build, label in (("AppIcon", "release"), ("AppIconDev", "Dev")):
            pen.text((14, y), f"Cera {name}, {label}: the catalogue's icon (macOS 15), on a light and a dark window: "
                     "256, 128, 64, 32 and 16 pixels, then 32 and 16 enlarged five times to see them", fill="#111", font=font)
            y += 28
            for background in ("#f2f2f2", "#262626"):
                pen.rectangle((0, y, width, y + 270), fill=background)
                x = 14
                for file in ("icon_256x256", "icon_128x128", "icon_32x32@2x", "icon_32x32", "icon_16x16"):
                    image = load(catalog / f"{build}.appiconset" / f"{file}.png")
                    paste(image, x, y + 8)
                    x += image.width + 16
                x += 40
                for points in (32, 16):
                    image = enlarge(load(catalog / f"{build}.appiconset" / f"icon_{points}x{points}.png"), 5)
                    paste(image, x, y + 8)
                    x += image.width + 16
                y += 278
        pen.text((14, y), f"Cera {name}: every look Settings offers, then the Dev build's three", fill="#111", font=font)
        y += 28
        pen.rectangle((0, y, width, y + 160), fill="#d8d8d8")
        x = 14
        for imageset in sorted(catalog.glob("AppIconImage*.imageset")):
            paste(load(next(imageset.glob("*.png")), 128), x, y + 8)
            pen.text((x, y + 140), imageset.name.removesuffix(".imageset").replace("AppIconImage", ""), fill="#111", font=small)
            x += 150
        y += 180
    pen.text((14, y), "The menu bar item's images (plain, unread, must sign in, offline), on a light and a dark bar: 1x, 2x, 2x enlarged "
             "six times", fill="#111", font=font)
    y += 28
    core_catalog = out / "Core" / "Assets.xcassets"
    for background, ink in (("#f0f0f0", 0), ("#1e1e1e", 255)):
        pen.rectangle((0, y, width, y + 220), fill=background)
        x = 14
        for name in MENU_STATES:
            for scale, k in ((1, 1), (2, 1), (2, 6)):
                mask = load(core_catalog / f"{name}.imageset" / f"{name}@{scale}x.png").getchannel("A")
                image = Image.new("RGBA", mask.size, (ink, ink, ink, 255))
                image.putalpha(mask)
                image = enlarge(image, k) if k > 1 else image
                paste(image, x, y + 12)
                x += image.width + 16
            x += 50
        y += 230
    if glass and Path(glass).exists():
        pen.text((14, y), "As macOS 26 and later draw the documents (ictool): light, dark, tinted light, tinted dark, clear light, "
                 "clear dark", fill="#111", font=font)
        y += 28
        for name in APPS:
            for build in ("AppIcon", "AppIconDev"):
                pen.rectangle((0, y, width, y + 150), fill="#8a8a8a")
                x = 14
                for rendition in ("Default", "Dark", "TintedLight", "TintedDark", "ClearLight", "ClearDark"):
                    path = Path(glass) / f"{name}-{build}-{rendition}.png"
                    if path.exists():
                        paste(load(path, 128), x, y + 10)
                    x += 144
                pen.text((x + 10, y + 60), f"{name}, {'Dev' if 'Dev' in build else 'release'}", fill="#fff", font=font)
                y += 156
    target.parent.mkdir(parents=True, exist_ok=True)
    page.crop((0, 0, width, y + 10)).save(target)
    print(f"wrote {target}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", type=Path, default=HERE / "Icons")
    parser.add_argument("--sheet", type=Path, help="write a contact sheet of the icons in --out, and nothing else")
    parser.add_argument("--glass", type=Path, help="with --sheet, the folder --render wrote")
    parser.add_argument("--render", action="store_true", help="on the Mac: ictool's renderings of the documents")
    args = parser.parse_args()
    if args.sheet:
        sheet(args.sheet.resolve(), args.out.resolve(), args.glass)
        return
    if args.render:
        render_documents(args.out, HERE / "build" / "icons")
        return
    args.out.mkdir(parents=True, exist_ok=True)
    for name, glyph in APPS.items():
        app(name, glyph, args.out)
    core(args.out)
    print(f"wrote the icons of {', '.join(APPS)} and the core into {args.out}")


if __name__ == "__main__":
    main()
