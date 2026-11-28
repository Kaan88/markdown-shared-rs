"""Writes the three test fonts of `fixed` (mdshared-text) and its `with_fonts` tests in mdshared-ui.

Run from anywhere: `python -I gen.py <this directory>`. Needs fontTools (tested with 4.66.1).

Every outline here is a rectangle or a triangle written by hand for these tests, so the files are
the repository's own and carry its licence. Each glyph is shaped so a test can tell by its pixels
which file drew it. A, B and x have shapes of their own; the other ASCII characters are a bar
whose height and width follow the code point, so that a line of text reads as a row of distinct
bars.

- `fixed-regular.ttf`: family "MDS Fixed Test", weight 400. Every printable ASCII character
  (U+0020 to U+007E), U+00B7, U+00E9, U+0430, U+2022, U+2026.
- `fixed-semibold.ttf`: the same family, weight 600. The same characters but U+00E9, each wider.
- `fixed-symbol.ttf`: family "MDS Fixed Test Symbol", weight 400. Space, A (half height), U+26A0
  and the combining mark U+20DD, which no other file has: `x` followed by U+20DD is a cluster no
  single file covers (parley shapes it with the regular file and draws the mark as `.notdef`),
  while `A` followed by U+20DD is covered whole by this file.

No file has U+65E5 (Han) or U+1F600 (an emoji): those go through the escape rule.
"""

import sys
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


def rects(*boxes):
    pen = TTGlyphPen(None)
    for x0, y0, x1, y1 in boxes:
        pen.moveTo((x0, y0))
        pen.lineTo((x0, y1))
        pen.lineTo((x1, y1))
        pen.lineTo((x1, y0))
        pen.closePath()
    return pen.glyph()


def hollow(x0, y0, x1, y1, wall):
    pen = TTGlyphPen(None)
    # Outer clockwise, inner counter-clockwise: a box with a hole.
    pen.moveTo((x0, y0))
    pen.lineTo((x0, y1))
    pen.lineTo((x1, y1))
    pen.lineTo((x1, y0))
    pen.closePath()
    pen.moveTo((x0 + wall, y0 + wall))
    pen.lineTo((x1 - wall, y0 + wall))
    pen.lineTo((x1 - wall, y1 - wall))
    pen.lineTo((x0 + wall, y1 - wall))
    pen.closePath()
    return pen.glyph()


def triangle(x0, y0, x1, y1):
    pen = TTGlyphPen(None)
    pen.moveTo((x0, y0))
    pen.lineTo(((x0 + x1) // 2, y1))
    pen.lineTo((x1, y0))
    pen.closePath()
    return pen.glyph()


def empty():
    return TTGlyphPen(None).glyph()


def build(path, family, style, weight, glyphs):
    """`glyphs`: (name, code point or None, glyph, advance), `.notdef` first."""
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder([g[0] for g in glyphs])
    fb.setupCharacterMap({g[1]: g[0] for g in glyphs if g[1] is not None})
    fb.setupGlyf({g[0]: g[2] for g in glyphs})
    metrics = {}
    for name, _, glyph, advance in glyphs:
        glyph.recalcBounds(fb.font["glyf"])
        metrics[name] = (advance, getattr(glyph, "xMin", 0))
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable(
        {
            "familyName": family,
            "styleName": style,
            "typographicFamily": family,
            "typographicSubfamily": style,
            "uniqueFontIdentifier": f"{family} {style} mdshared test",
            "fullName": f"{family} {style}",
            "psName": f"{family}-{style}".replace(" ", ""),
            "version": "Version 1.000",
        }
    )
    fb.setupOS2(
        usWeightClass=weight,
        sTypoAscender=800,
        sTypoDescender=-200,
        sTypoLineGap=0,
        usWinAscent=800,
        usWinDescent=200,
        fsSelection=0x40,
    )
    fb.setupPost()
    # A fixed date (2026-01-01), so the files are the same bytes on every run.
    fb.font["head"].created = fb.font["head"].modified = 3850329600
    fb.font.recalcTimestamp = False
    fb.save(str(path))


def ascii_bars(extra):
    """Glyphs for U+0021..U+007E but A, B and x: a bar `extra` wider for the semibold file."""
    out = []
    for c in range(0x21, 0x7F):
        if chr(c) in "ABx":
            continue
        h = 150 + (c * 37) % 550
        w = 100 + (c * 13) % 200 + extra
        out.append((f"u{c:04X}", c, rects((50, 0, 50 + w, h)), w + 100))
    return out


def main():
    out = Path(sys.argv[1])
    build(
        out / "fixed-regular.ttf",
        "MDS Fixed Test",
        "Regular",
        400,
        [
            (".notdef", None, hollow(50, 0, 450, 700, 60), 500),
            ("space", 0x20, empty(), 300),
            ("A", 0x41, rects((100, 0, 500, 700)), 600),
            ("B", 0x42, rects((100, 0, 300, 700)), 400),
            ("x", 0x78, rects((50, 0, 450, 450)), 500),
            ("eacute", 0xE9, rects((50, 0, 450, 450), (200, 550, 350, 700)), 500),
            ("cyrA", 0x430, rects((50, 0, 450, 300)), 500),
            ("bullet", 0x2022, rects((150, 250, 350, 450)), 500),
            ("middot", 0xB7, rects((200, 300, 300, 400)), 500),
            ("ellipsis", 0x2026, rects((50, 0, 150, 100), (250, 0, 350, 100), (450, 0, 550, 100)), 600),
        ]
        + ascii_bars(0),
    )
    build(
        out / "fixed-semibold.ttf",
        "MDS Fixed Test",
        "SemiBold",
        600,
        [
            (".notdef", None, hollow(50, 0, 550, 700, 120), 600),
            ("space", 0x20, empty(), 300),
            ("A", 0x41, rects((50, 0, 650, 700)), 700),
            ("B", 0x42, rects((50, 0, 450, 700)), 500),
            ("x", 0x78, rects((50, 0, 550, 450)), 600),
            ("cyrA", 0x430, rects((50, 0, 550, 300)), 600),
            ("bullet", 0x2022, rects((100, 200, 400, 500)), 500),
            ("middot", 0xB7, rects((150, 250, 350, 450)), 500),
            ("ellipsis", 0x2026, rects((50, 0, 200, 150), (250, 0, 400, 150), (450, 0, 600, 150)), 650),
        ]
        + ascii_bars(100),
    )
    build(
        out / "fixed-symbol.ttf",
        "MDS Fixed Test Symbol",
        "Regular",
        400,
        [
            (".notdef", None, rects((50, 0, 450, 100)), 500),
            ("space", 0x20, empty(), 300),
            ("A", 0x41, rects((100, 0, 500, 350)), 600),
            ("warning", 0x26A0, triangle(50, 0, 750, 700), 800),
            ("enclosingcircle", 0x20DD, hollow(-550, -100, -50, 800, 50), 0),
        ],
    )


if __name__ == "__main__":
    main()
