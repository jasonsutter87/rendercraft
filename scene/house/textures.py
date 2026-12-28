"""Pictures for the house's brick, roofs and siding, drawn here so that they're ours to give away."""
import base64, io, random
from PIL import Image, ImageDraw, ImageFilter

def url(im, q=80):
    b = io.BytesIO(); im.convert("RGB").save(b, "JPEG", quality=q)
    return "data:image/jpeg;base64," + base64.b64encode(b.getvalue()).decode()

def grain(im, amount, rnd):
    n = Image.effect_noise(im.size, amount).convert("L").filter(ImageFilter.GaussianBlur(.6))
    px, q = im.load(), n.load()
    for y in range(im.height):
        for x in range(im.width):
            d = q[x, y] - 128
            px[x, y] = tuple(max(0, min(255, c + d)) for c in px[x, y])
    return im

def bricks(cols, rows, w, h, gap, colors, mortar, seed, bond=.5):
    rnd = random.Random(seed); im = Image.new("RGB", (cols * w, rows * h), mortar); d = ImageDraw.Draw(im)
    for r in range(rows):
        off = int((r % 2) * w * bond)
        for c in range(cols):
            col = rnd.choice(colors); k = rnd.uniform(.86, 1.12); col = tuple(min(255, int(v * k)) for v in col)
            j = lambda: rnd.randint(-1, 1)
            x, y = c * w + off, r * h
            for dx in (0, -cols * w):
                d.rounded_rectangle([x + dx + gap / 2 + j(), y + gap / 2, x + dx + w - gap / 2 + j(), y + h - gap / 2], 3, fill=col)
    return grain(im, 14, rnd)

def shingles(cols, rows, w, h, colors, seed):
    rnd = random.Random(seed); im = Image.new("RGB", (cols * w, rows * h)); d = ImageDraw.Draw(im)
    for r in range(rows):
        off = rnd.randint(0, w); xs = [int(c * w + rnd.uniform(-.22, .22) * w) + off for c in range(cols)]
        for i, x in enumerate(xs):
            x1 = xs[i + 1] if i + 1 < cols else xs[0] + cols * w
            col = rnd.choice(colors); k = rnd.uniform(.8, 1.15)
            foot = rnd.randint(0, 3)
            for y in range(h):
                # darker up under the course above, lightest at the butt, then its shadow
                s = k * (.62 + .45 * min(1, y / (h * .35)) + .08 * y / h) * (.38 if y >= h - 3 - foot else 1)
                f = tuple(min(255, int(v * s)) for v in col)
                for dx in (0, -cols * w):
                    d.line([x + dx + 1, r * h + y, x1 + dx - 2, r * h + y], fill=f)
    return grain(im, 12, rnd)

def pantiles(cols, rows, w, h, seed):
    import math
    rnd = random.Random(seed); im = Image.new("RGB", (cols * w, rows * h)); px = im.load()
    for r in range(rows):
        for c in range(cols):
            k = rnd.uniform(.8, 1.12); base = rnd.choice([(186, 98, 62), (170, 84, 54), (198, 116, 76)])
            for y in range(h):
                for x in range(w):
                    s = k * (.4 + .65 * abs(math.sin(math.pi * x / w))) * (.5 if y > h - 5 else 1)
                    px[c * w + x, r * h + y] = tuple(min(255, int(v * s)) for v in base)
    return grain(im, 10, rnd)

def siding(rows, h, w, color):
    im = Image.new("RGB", (w, rows * h), color); d = ImageDraw.Draw(im)
    for r in range(rows):
        for y, k in ((0, .5), (1, .7), (2, .88)):
            d.line([0, r * h + y, w, r * h + y], fill=tuple(int(c * k) for c in color))
    return grain(im, 5, random.Random(1))

TUDOR = [(142, 72, 54), (128, 62, 48), (156, 84, 62), (112, 58, 50), (150, 92, 70), (96, 56, 52)]
def all_of_them():
    return {
        # name: (picture, metres across, metres up)
        "Clinker brick": (url(bricks(8, 16, 88, 30, 5, TUDOR, (176, 164, 146), 3)), 1.84, 1.2),
        "Brick paving": (url(bricks(6, 12, 80, 40, 4, [(150, 84, 64), (134, 72, 56), (162, 98, 74), (120, 70, 58)], (120, 108, 94), 5)), 1.26, 1.26),
        "Asphalt shingles": (url(shingles(12, 8, 64, 72, [(104, 94, 84), (92, 84, 78), (116, 104, 90), (84, 78, 74), (108, 90, 76)], 7)), 2.4, 1.8),
        "Asphalt shingles gray": (url(shingles(10, 8, 48, 56, [(92, 96, 100), (80, 84, 90), (102, 104, 106)], 9)), 2.0, 1.6),
        "Clay pantiles brick": (url(pantiles(8, 4, 48, 84, 11)), 1.9, 1.5),
        "White painted siding": (url(siding(8, 24, 32, (222, 216, 202))), .3, 1.12),
    }
if __name__ == "__main__":
    for n, (u, _, _) in all_of_them().items():
        open(n.replace(" ", "_") + ".jpg", "wb").write(base64.b64decode(u.split(",")[1])); print(n, len(u) // 1024, "KB")
