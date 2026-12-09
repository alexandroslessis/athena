"""Makes Athena's icon files from the SVG pack in assets/athena/ (white glyph on black, 64x64).

    ~/.local/bin/uv.exe run --no-project --with resvg-py python scripts/make-app-icon.py

Writes, under crates/native/assets/athena/:
  athena.ico  the app icon (16, 24, 32, 48, 64, 128 and 256 px, each rendered from its own
              athena-alpha-<size>.svg, stored as PNG): crates/native/build.rs embeds it in
              athena.exe and athena-gallery.exe as resource 1, which GPUI uses for the window
              class (taskbar, Alt+Tab, title bar).
  mark.svg    the glyph alone on a transparent ground: GPUI paints an SVG as a mask in the text
              colour, so the in-app logo (the brand in the title bar and the welcome page) takes
              the theme's colours.
Run it again after changing the SVGs; the outputs are committed.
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


def png(svg: Path, size: int) -> bytes:
    return bytes(resvg_py.svg_to_bytes(svg_path=str(svg), width=size, height=size))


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
