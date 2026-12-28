"""Cuts the site's fonts down to the weights and characters it uses.

    uv run --no-project --with fonttools --with brotli tools/fonts.py <mona-sans.woff2>

The argument is the variable Mona Sans with its width axis, for example
@fontsource-variable/mona-sans/files/mona-sans-latin-wdth-normal.woff2.
JetBrains Mono comes from the app.

Mona Sans has a reserved name, so the cut-down font is called Tile Sans.
"""

import io
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

site = Path(__file__).resolve().parent.parent
app = site.parent / "crates/app/assets/fonts"
out = site / "src/assets/fonts"
ASCII = "".join(map(chr, range(0x20, 0x7F)))


def save(font: TTFont, name: str, text: str, features: list[str]) -> None:
    options = subset.Options(layout_features=features, notdef_outline=True, name_IDs=["*"])
    s = subset.Subsetter(options)
    s.populate(text=text)
    s.subset(font)
    font.flavor = "woff2"
    out.mkdir(parents=True, exist_ok=True)
    font.save(out / name)
    print(name, (out / name).stat().st_size)


sans = TTFont(sys.argv[1])
limits = {"wght": (400, 650), "wdth": (100, 114)}
for axis in sans["fvar"].axes:
    limits.setdefault(axis.axisTag, axis.defaultValue)
sans = instancer.instantiateVariableFont(sans, limits)
buffer = io.BytesIO()  # the subsetter needs the tables written out afresh
sans.save(buffer)
sans = TTFont(buffer)
for record in sans["name"].names:
    text = record.toUnicode()
    if "Mona" in text and record.nameID not in (0, 7, 8, 9, 10, 11, 12, 13, 14):
        record.string = text.replace("Mona Sans", "Tile Sans").replace("MonaSans", "TileSans")
save(sans, "tile-sans.woff2", ASCII + "\u2019\u2018\u201c\u201d\u2013\u2014\u2026\u00b7\u00d7\u00a0", ["kern", "liga", "calt", "ccmp", "locl", "mark", "mkmk"])

MONO = ASCII + "\u2192\u2190\u25b8\u25c2\u25be\u25b6\u00d7\u00b7\u2014\u2013\u2019\u2026\u00a0"
for face in ("Regular", "Bold"):
    save(TTFont(app / f"JetBrainsMono-{face}.ttf"), f"mono-{face.lower()}.woff2", MONO, ["ccmp", "locl", "mark"])
