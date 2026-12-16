"""Draws the icon: python3 packaging/icon.py (needs Pillow). Writes icon.png, icon.ico and icon.icns beside it."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter
here = Path(__file__).parent
S = 2048
def ramp(a, b, size=S):
    g = Image.new("RGB", (1, size))
    for y in range(size):
        t = y / (size - 1)
        g.putpixel((0, y), tuple(round(p + (q - p) * t) for p, q in zip(a, b)))
    return g.resize((size, size))
def shape(draw):
    m = Image.new("L", (S, S), 0)
    draw(ImageDraw.Draw(m))
    return m
m = 200  # the margin macOS leaves round an icon
tile = shape(lambda d: d.rounded_rectangle([m, m, S - m, S - m], 370, fill=255))
art = ramp((255, 196, 120), (38, 58, 112))
glow = shape(lambda d: d.ellipse([1130, 330, 1730, 930], fill=150)).filter(ImageFilter.GaussianBlur(130))
art.paste((255, 238, 200), (0, 0), glow)
art.paste((255, 247, 226), (0, 0), shape(lambda d: d.ellipse([1290, 490, 1570, 770], fill=255)))
floor = shape(lambda d: d.rectangle([0, 1330, S, S], fill=255))
art.paste(ramp((66, 60, 84), (30, 30, 52)), (0, 0), floor)
# a cube: lit from the sun's side, with its shadow falling the other way
cx, top, w, h = 960, 720, 440, 250
a, b, c, d = (cx, top), (cx + w, top + h), (cx, top + 2 * h), (cx - w, top + h)
low = lambda p: (p[0], p[1] + 480)
shadow = shape(lambda dr: dr.polygon([low(c), low(d), (d[0] - 330, low(d)[1] + 60), (c[0] - 420, low(c)[1] + 110)], fill=170)).filter(ImageFilter.GaussianBlur(28))
art.paste((14, 14, 30), (0, 0), shadow)
art.paste(ramp((255, 250, 240), (250, 226, 190)), (0, 0), shape(lambda dr: dr.polygon([a, b, c, d], fill=255)))
art.paste(ramp((255, 170, 96), (214, 104, 60)), (0, 0), shape(lambda dr: dr.polygon([c, b, low(b), low(c)], fill=255)))
art.paste(ramp((92, 92, 150), (40, 44, 92)), (0, 0), shape(lambda dr: dr.polygon([d, c, low(c), low(d)], fill=255)))
icon = Image.new("RGBA", (S, S))
icon.paste(art, (0, 0), tile)
icon = icon.resize((1024, 1024), Image.LANCZOS)
icon.resize((256, 256), Image.LANCZOS).save(here / "icon.png")
icon.save(here / "icon.icns")
icon.save(here / "icon.ico", sizes=[(n, n) for n in (16, 32, 48, 64, 128, 256)])
