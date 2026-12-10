"""Makes Athena's icon files from the SVG pack in assets/athena/ (white glyph on black, 64x64).

    ~/.local/bin/uv.exe run --no-project --with resvg-py python scripts/make-app-icon.py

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
"""

import re
import struct
import sys
from pathlib import Path

import resvg_py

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


def radius(size: int) -> float:
    """The corner radius in view box units for an icon of `size` px: a whole number of pixels."""
    pixels = max(2, round(size * CORNER))
    return pixels * VIEW / size


def rounded(svg: str, size: int) -> str:
    r = f"{radius(size):.4g}"
    out, found = GROUND.subn(f'<rect width="64" height="64" rx="{r}" ry="{r}" fill="#000000"/>', svg)
    if found != 1:
        sys.exit("an SVG has no (or another) square ground: update make-app-icon.py")
    return out


def png(svg: Path, size: int) -> bytes:
    text = rounded(svg.read_text(encoding="utf-8"), size)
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
    images = [(size, png(SRC / f"athena-alpha-{size}.svg", size)) for size in SIZES]
    (OUT / "athena.ico").write_bytes(ico(images))
    (OUT / "mark.svg").write_text(mark(SRC / "athena-alpha-master.svg"), encoding="utf-8", newline="\n")
    print(f"wrote {OUT / 'athena.ico'} ({', '.join(str(s) for s, _ in images)} px) and {OUT / 'mark.svg'}")


if __name__ == "__main__":
    main()
