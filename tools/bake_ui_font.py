"""Pack the player's existing OFL face for the platform-independent menu.

Run with Pillow, fonttools and brotli. Assets are checked in so neither
Python nor a browser font stack is required to build the renderer.
"""
from io import BytesIO
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]

ASSETS = ROOT / "crates/vpw-ui/assets"
CELL = 64
COLUMNS = 16
SIZE = 40


def bake():
    source = TTFont(ASSETS / "orbitron.woff2")
    codes = sorted(c for c in source.getBestCmap() if c >= 32)
    source.flavor = None
    data = BytesIO()
    instantiateVariableFont(source, {"wght": 700}).save(data)
    data.seek(0)
    font = ImageFont.truetype(data, SIZE)
    rows = (len(codes) + COLUMNS - 1) // COLUMNS
    atlas = Image.new("L", (COLUMNS * CELL, rows * CELL))
    metrics = bytearray()
    for index, code in enumerate(codes):
        char = chr(code)
        advance = round(font.getlength(char) * 16)
        metrics.extend(code.to_bytes(2, "little"))
        metrics.extend(advance.to_bytes(2, "little"))
        # Negative side bearings (especially 'j') must not paint into the
        # previous glyph. Reserve a margin on both sides for filtering.
        cell = Image.new("L", (CELL, CELL))
        ImageDraw.Draw(cell).text((12, 46), char, font=font, anchor="ls", fill=255)
        atlas.paste(cell, (index % COLUMNS * CELL, index // COLUMNS * CELL))
    ASSETS.mkdir(exist_ok=True)
    (ASSETS / "menu-metrics.bin").write_bytes(metrics)
    atlas.save(ASSETS / "menu-atlas.png", optimize=True)


if __name__ == "__main__":
    bake()
