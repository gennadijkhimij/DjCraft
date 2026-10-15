"""Draw the DjCraft icons (original artwork, MIT OR Apache-2.0 like the code).

    python make_icon.py

Writes djcraft.png (256 px), djcraft.ico (16-256 px) and djcraft-document.ico. Needs Pillow.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
BLUE = (31, 94, 168, 255)
DARK = (18, 58, 110, 255)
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
    im = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    r = n // 6
    d.rounded_rectangle([n * 0.04, n * 0.04, n * 0.96, n * 0.96], radius=r, fill=BLUE, outline=DARK, width=n // 40)
    # A page with a folded corner.
    x0, y0, x1, y1 = n * 0.22, n * 0.14, n * 0.78, n * 0.86
    fold = n * 0.14
    d.polygon([(x0, y0), (x1 - fold, y0), (x1, y0 + fold), (x1, y1), (x0, y1)], fill=PAPER)
    d.polygon([(x1 - fold, y0), (x1 - fold, y0 + fold), (x1, y0 + fold)], fill=(210, 205, 190, 255))
    f = font(int(n * 0.30))
    d.text((n * 0.5, n * 0.52), "Dj", font=f, fill=DARK, anchor="mm")
    # Amber underline: the "craft" accent.
    d.rounded_rectangle([n * 0.30, n * 0.70, n * 0.70, n * 0.75], radius=n // 60, fill=AMBER)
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
