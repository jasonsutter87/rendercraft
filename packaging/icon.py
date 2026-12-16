"""The app's icon files, from the brand's: python3 packaging/icon.py (needs Pillow, and brand/logo/png from brand-export).
The engraved raccoon, and the plain cut of him at 48 px and under. Writes icon.png, icon.ico and icon.icns beside it."""
from pathlib import Path
from PIL import Image, ImageDraw
here = Path(__file__).parent
png = here.parent / "brand/logo/png"
def tile(art, size, margin):
    """`art` on a rounded tile, with the clear edge macOS leaves round an icon if `margin`."""
    S = 2048
    m = round(S * margin)
    side = S - 2 * m
    mask = Image.new("L", (side, side), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, side, side], round(side * .22), fill=255)
    out = Image.new("RGBA", (S, S))
    out.paste(art.convert("RGB").resize((side, side), Image.LANCZOS), (m, m), mask)
    return out.resize((size, size), Image.LANCZOS)
big, small = Image.open(png / "icon-1024.png"), Image.open(png / "icon-small-1024.png")
pick = lambda n, margin: tile(small if n <= 48 else big, n, margin if n > 48 else margin / 3)
pick(256, .03).save(here / "icon.png")
sizes = (16, 32, 48, 64, 128, 256)
pick(256, .03).save(here / "icon.ico", sizes=[(n, n) for n in sizes], append_images=[pick(n, .03) for n in sizes[:-1]])
pick(1024, .098).save(here / "icon.icns", append_images=[pick(n, .098) for n in (16, 32, 64, 128, 256, 512)])
