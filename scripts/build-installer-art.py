"""Dev-time asset tool (never shipped): the pictures of the setup wizard, cut from the
app's own illustration. NSIS wants uncompressed 24-bit BMP files of exactly these sizes.

    python -I scripts/build-installer-art.py      (needs pillow)
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "installer"
INK = (13, 30, 33)
GOLD = (201, 168, 106)

art = Image.open(ROOT / "src/assets/art/night-manor.webp").convert("RGB")


def cut(box, size):
    part = art.crop(box).resize(size, Image.LANCZOS)
    return part.filter(ImageFilter.UnsharpMask(0.6, 60, 2))


def sidebar():
    """Welcome and finish page, 164 x 314: the raven with the letter."""
    size = (164, 314)
    img = cut((508, 0, 508 + round(992 * size[0] / size[1]), 992), size)
    # Fades into the ink colour at the bottom, like the app's window.
    fade = Image.new("L", size)
    draw = ImageDraw.Draw(fade)
    for y in range(size[1]):
        draw.line((0, y, size[0], y), fill=round(210 * max(0, (y - 190) / 124) ** 1.6))
    img = Image.composite(Image.new("RGB", size, INK), img, fade)
    ImageDraw.Draw(img).line((163, 0, 163, 313), fill=GOLD)
    return img


def header():
    """Top of the other pages, 150 x 57: moon and manor."""
    img = cut((150, 60, 150 + round(540 * 150 / 57 * 0.5), 60 + 270), (150, 57))
    ImageDraw.Draw(img).line((149, 0, 149, 56), fill=GOLD)
    return img


OUT.mkdir(parents=True, exist_ok=True)
sidebar().save(OUT / "sidebar.bmp")
header().save(OUT / "header.bmp")
