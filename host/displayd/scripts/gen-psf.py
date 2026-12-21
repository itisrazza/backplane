#!/usr/bin/env python3
"""Converts one of the Oldschool PC Font Pack's pixel-outline TrueType fonts
(PxPlus_*.ttf) to a PSF2 bitmap font with a Unicode table.

Their outlines are whole pixels, so rendering at the font's native height
gives its bitmaps exactly. Needs Pillow and fontTools:

    uvx --with pillow --with fonttools python gen-psf.py FONT.ttf WIDTH HEIGHT OUT.psfu
"""

import struct
import sys

from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

PSF2_MAGIC = 0x864AB572
PSF2_HAS_UNICODE_TABLE = 0x01
PSF2_SEPARATOR = b"\xff"


def glyph_bitmap(font: ImageFont.FreeTypeFont, character: str, width: int, height: int) -> bytes:
    image = Image.new("L", (width, height), 0)
    ImageDraw.Draw(image).text((0, 0), character, font=font, fill=255, anchor="la")
    pixels = image.load()
    for y in range(height):
        for x in range(width):
            if pixels[x, y] not in (0, 255):
                raise ValueError(f"U+{ord(character):04X} is not pixel-aligned at {width}x{height}")
    row_bytes = (width + 7) // 8
    rows = bytearray()
    for y in range(height):
        bits = sum(1 << (row_bytes * 8 - 1 - x) for x in range(width) if pixels[x, y])
        rows += bits.to_bytes(row_bytes, "big")
    return bytes(rows)


def main(font_path: str, width: int, height: int, output_path: str) -> None:
    codepoints = sorted(
        codepoint
        for codepoint in TTFont(font_path).getBestCmap()
        if codepoint <= 0xFFFF and not 0xD800 <= codepoint <= 0xDFFF
    )
    font = ImageFont.truetype(font_path, size=height, layout_engine=ImageFont.Layout.BASIC)
    glyphs = [glyph_bitmap(font, chr(codepoint), width, height) for codepoint in codepoints]

    glyph_size = height * ((width + 7) // 8)
    header = struct.pack(
        "<8I", PSF2_MAGIC, 0, 32, PSF2_HAS_UNICODE_TABLE, len(glyphs), glyph_size, height, width
    )
    table = b"".join(chr(codepoint).encode() + PSF2_SEPARATOR for codepoint in codepoints)
    with open(output_path, "wb") as file:
        file.write(header + b"".join(glyphs) + table)


if __name__ == "__main__":
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    main(sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4])
