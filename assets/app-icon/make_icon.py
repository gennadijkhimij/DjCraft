"""Draw the DjCraft icons (original artwork, MIT OR Apache-2.0 like the code).

    python make_icon.py

Writes djcraft.png (256 px), djcraft.ico (16-256 px) and djcraft-document.ico. Needs Pillow.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
BLUE = (0x6C, 0x3F, 0xCF, 255)
DARK = (0x4A, 0x26, 0x9E, 255)
PAPER = (250, 248, 240, 255)
AMBER = (245, 166, 35, 255)


def font(size):
    for name in ("segoeuib.ttf", "arialbd.ttf", "DejaVuSans-Bold.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default()


def app_icon(n=1024):
    """Violet rounded square with a white "Dj" (docs/design)."""
    im = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    # Vertical gradient from a lighter to the brand violet.
    top, bottom = (0x84, 0x55, 0xE3), (0x5E, 0x33, 0xC2)
    grad = Image.new("RGBA", (n, n))
    gd = ImageDraw.Draw(grad)
    for y in range(n):
        t = y / (n - 1)
        gd.line([(0, y), (n, y)], fill=tuple(int(a + (b - a) * t) for a, b in zip(top, bottom)) + (255,))
    mask = Image.new("L", (n, n), 0)
    ImageDraw.Draw(mask).rounded_rectangle([n * 0.03, n * 0.03, n * 0.97, n * 0.97], radius=int(n * 0.21), fill=255)
    im.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(im)
    d.text((n * 0.5, n * 0.52), "Dj", font=font(int(n * 0.56)), fill=(255, 255, 255, 255), anchor="mm")
    return im


def document_icon(n=1024):
    im = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    x0, y0, x1, y1 = n * 0.16, n * 0.06, n * 0.84, n * 0.94
    fold = n * 0.2
    d.polygon([(x0, y0), (x1 - fold, y0), (x1, y0 + fold), (x1, y1), (x0, y1)], fill=PAPER, outline=DARK, width=n // 48)
    d.polygon([(x1 - fold, y0), (x1 - fold, y0 + fold), (x1, y0 + fold)], fill=(210, 205, 190, 255), outline=DARK, width=n // 48)
    d.rounded_rectangle([x0 + n * 0.02, n * 0.52, x1 - n * 0.02, n * 0.74], radius=n // 40, fill=BLUE)
    d.text((n * 0.5, n * 0.63), "DjVu", font=font(int(n * 0.15)), fill=PAPER, anchor="mm")
    return im


def main():
    big = app_icon()
    big.resize((256, 256), Image.LANCZOS).save(HERE / "djcraft.png")
    big.save(HERE / "djcraft.ico", sizes=[(s, s) for s in SIZES])
    document_icon().save(HERE / "djcraft-document.ico", sizes=[(s, s) for s in SIZES])


if __name__ == "__main__":
    main()
