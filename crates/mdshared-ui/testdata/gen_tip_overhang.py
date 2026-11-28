"""Write tip-overhang.ttf beside this file, with fontTools (tested with 4.66.1)."""

import runpy
from pathlib import Path

here = Path(__file__).resolve().parent
builder = runpy.run_path(str(here / "../../mdshared-text/testdata/fonts/gen.py"))
build, rects, empty = (builder[name] for name in ("build", "rects", "empty"))

# All outlines are made here. The 'j' extends 250 units to the left of the text origin
# (3 px at the tooltip's 12 px text size), so the pixel test needs no system font.
build(
    here / "tip-overhang.ttf",
    "MDS Tip Overhang",
    "Regular",
    400,
    [
        (".notdef", None, rects((50, 0, 450, 550)), 500),
        ("space", 32, empty(), 300),
        ("j", ord("j"), rects((-250, -150, 200, 100), (50, 100, 200, 450)), 300),
    ],
)
