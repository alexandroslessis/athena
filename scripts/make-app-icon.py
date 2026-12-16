"""Makes Athena's icon files from the SVG pack in assets/athena/ (white glyph on black, 64x64).

    ~/.local/bin/uv.exe run --no-project --with resvg-py --with pillow python scripts/make-app-icon.py

Writes, under crates/native/assets/athena/:
  athena.ico  the app icon (16, 24, 32, 48, 64, 128 and 256 px, each rendered from its own
              athena-alpha-<size>.svg, stored as PNG): crates/native/build.rs embeds it in
              athena.exe and athena-gallery.exe as resource 1, which GPUI uses for the window
              class (taskbar, Alt+Tab, title bar); the installer uses it too.
  mark.svg    the glyph alone on a transparent ground: GPUI paints an SVG as a mask in the text
              colour, so the in-app logo (the welcome page) takes the theme's colours.
Run it again after changing the SVGs; the outputs are committed.

The SVGs have a square black ground. The icon's ground is a rounded square, as Windows 11's own
app icons are (v0.5.1, the user's request): this script rounds the ground's corners as it renders
each size, with a radius of about 21% of the side, a whole number of pixels at that size (so the
small sizes stay crisp), and transparent outside the corners. The SVGs stay as they are.

Since v0.5.5 (CP10.9, decision Q2) the ground is a gradient in the colours of Zed's app icon, and
the glyph is a little smaller and optically centred, both done here as the SVGs are rendered, so
the SVGs and the welcome page's one-colour mark (mark.svg, from the master) stay as they are.
The colours are the only thing taken from Zed's icon (see TOP and BOTTOM below), none of its art.
CP11.2: across the whole side the two colours (30 levels of grey apart) read as a flat black square
at the taskbar's sizes, so the frames up to SMALL px make the same change over the middle half.
"""

import io
import re
import struct
import sys
from pathlib import Path

import resvg_py
from PIL import Image

SIZES = [16, 24, 32, 48, 64, 128, 256]
ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets" / "athena"
OUT = ROOT / "crates" / "native" / "assets" / "athena"

# The corner radius as a share of the side (Windows 11 app icons: about a fifth).
CORNER = 0.21
# The SVGs' view box side.
VIEW = 64
# The ground every SVG of the pack has: a black square over the whole view box.
GROUND = re.compile(r'<rect width="64" height="64" fill="#000000"/>')
# The glyph every SVG of the pack has: its transform, and the white of its fill.
GLYPH = re.compile(r'transform="translate\(([\d.]+) ([\d.]+)\) scale\(([\d.]+) -([\d.]+)\)"')

# The ground's gradient, top to bottom: the colours of Zed's stable app icon, read on 2026-12-16
# from the pixels of crates/zed/resources/app-icon@2x.png of a local checkout of Zed (the ground
# of its rounded square, away from the glyph: five samples across the top edge run #222325,
# #2a2929, #333232, #2f2d2c, #303032 (mean about #2d2d2e), five across the bottom edge all about
# #0b0b0c, and the columns at the left and right run between the two). Only these colours are
# used; none of Zed's artwork. The glyph's white is the Z's white (#fefefe).
TOP = "#2d2d2e"
BOTTOM = "#0b0b0c"
GLYPH_WHITE = "#fefefe"
# The frames the taskbar and Alt+Tab draw (16 to 64 px) go from TOP to BOTTOM between these two
# offsets and are solid outside them, so the change is twice as steep; the larger frames keep the
# whole side.
SMALL = 64
SMALL_STOPS = (0.25, 0.75)
# How big the glyph is, against the SVGs' (their glyph is 42 of the 64 units wide, which looked
# large against Zed's): 0.86 leaves it 36 units, a little over half the icon.
GLYPH_SCALE = 0.86
# How much of the glyph's visual weight offset is corrected: the alpha's loop is at the lower
# left and its tail is a thin stroke at the upper right, so centring its bounding box leaves it
# looking low and to the left. 1.0 would centre the centre of mass, 0.0 the bounding box.
OPTICAL = 0.6


def radius(size: int) -> float:
    """The corner radius in view box units for an icon of `size` px: a whole number of pixels."""
    pixels = max(2, round(size * CORNER))
    return pixels * VIEW / size


def glyph_placement(svg: str) -> tuple[float, float, float]:
    """Where the glyph goes: the translate (x, y) and scale of its transform, smaller and with its
    visual centre (the bounding box's, pulled toward the centre of mass by OPTICAL) at the middle
    of the icon. Measured on a render of the SVG's own glyph, so a changed glyph re-centres."""
    match = GLYPH.search(svg)
    if match is None:
        sys.exit("an SVG has no (or another) glyph transform: update make-app-icon.py")
    tx, ty, sx, sy = (float(v) for v in match.groups())
    # The glyph alone, white on black, 512 px: its bounding box and its centre of mass.
    data = resvg_py.svg_to_bytes(svg_string=svg, width=512, height=512)
    image = Image.open(io.BytesIO(bytes(data))).convert("L")
    unit = 512 / VIEW
    xs = ys = weight = 0.0
    left = top = 10**9
    right = bottom = -1
    pixels = image.load()
    for y in range(512):
        for x in range(512):
            v = pixels[x, y]
            if v > 127:
                left, right = min(left, x), max(right, x)
                top, bottom = min(top, y), max(bottom, y)
            xs += v * (x + 0.5)
            ys += v * (y + 0.5)
            weight += v
    box = ((left + right + 1) / 2 / unit, (top + bottom + 1) / 2 / unit)
    mass = (xs / weight / unit, ys / weight / unit)
    visual = (box[0] + OPTICAL * (mass[0] - box[0]), box[1] + OPTICAL * (mass[1] - box[1]))
    # The glyph's own coordinates of that visual centre, then the new transform that puts it at (32, 32).
    gx, gy = (visual[0] - tx) / sx, (ty - visual[1]) / sy
    nsx, nsy = sx * GLYPH_SCALE, sy * GLYPH_SCALE
    return VIEW / 2 - nsx * gx, VIEW / 2 + nsy * gy, nsx


def rounded(svg: str, size: int, placement: tuple[float, float, float]) -> str:
    """The SVG with the gradient ground, rounded corners and the smaller, centred glyph."""
    r = f"{radius(size):.4g}"
    start, end = SMALL_STOPS if size <= SMALL else (0.0, 1.0)
    ground = (
        '<defs><linearGradient id="ground" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="{start}" stop-color="{TOP}"/><stop offset="{end}" stop-color="{BOTTOM}"/>'
        "</linearGradient></defs>"
        f'<rect width="64" height="64" rx="{r}" ry="{r}" fill="url(#ground)"/>'
    )
    out, found = GROUND.subn(ground, svg)
    if found != 1:
        sys.exit("an SVG has no (or another) square ground: update make-app-icon.py")
    x, y, s = placement
    out = GLYPH.sub(f'transform="translate({x:.5f} {y:.5f}) scale({s:.5f} -{s:.5f})"', out)
    return out.replace('fill="#FFFFFF"', f'fill="{GLYPH_WHITE}"')


def png(svg: Path, size: int, placement: tuple[float, float, float]) -> bytes:
    text = rounded(svg.read_text(encoding="utf-8"), size, placement)
    return bytes(resvg_py.svg_to_bytes(svg_string=text, width=size, height=size))


def ico(images: list[tuple[int, bytes]]) -> bytes:
    head = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, data = b"", b""
    for size, blob in images:
        entries += struct.pack(
            "<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(blob), offset + len(data)
        )
        data += blob
    return head + entries + data


def mark(master: Path) -> str:
    svg = master.read_text(encoding="utf-8")
    svg = re.sub(r"\s*<title>.*?</title>", "", svg, flags=re.S)
    svg = re.sub(r"\s*<rect [^>]*/>", "", svg)
    if "<rect" in svg:
        sys.exit("the master has a shape other than the background rect: update make-app-icon.py")
    return svg.replace('fill="#FFFFFF"', 'fill="#000"').strip() + "\n"


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    # The glyph is the same in every SVG of the pack: measured once, on the master.
    placement = glyph_placement((SRC / "athena-alpha-master.svg").read_text(encoding="utf-8"))
    print(f"glyph: translate({placement[0]:.4f} {placement[1]:.4f}) scale({placement[2]:.5f})")
    images = [(size, png(SRC / f"athena-alpha-{size}.svg", size, placement)) for size in SIZES]
    (OUT / "athena.ico").write_bytes(ico(images))
    (OUT / "mark.svg").write_text(mark(SRC / "athena-alpha-master.svg"), encoding="utf-8", newline="\n")
    print(f"wrote {OUT / 'athena.ico'} ({', '.join(str(s) for s, _ in images)} px) and {OUT / 'mark.svg'}")


if __name__ == "__main__":
    main()
