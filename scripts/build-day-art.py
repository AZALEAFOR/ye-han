"""Dev-time asset tool (never shipped): the illustration of the light theme for src/ui/Art.tsx.

Usage (needs pillow and numpy):
    python scripts/build-day-art.py docs/superpowers/plans/visuals/04-day-cathedral.png src/assets/art

The painting is used as it is. Outputs
  day-cathedral.webp      colour plate, 1536 x 1024
  day-cathedral-map.png   half-size control map, the same channels as night-manor-map.png:
      R  depth      0 sky .. 1 dove and balustrade (parallax amount)
      G  glass      stained glass that catches the sun
      B  mist room  how much drifting mist may cover this pixel (0 in front of the mist)

Everything lies in front of sky or mist, so soft outlines traced by hand are enough.
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SIZE = (1536, 1024)

DOVE = [(1034, 184), (1064, 128), (1110, 98), (1190, 96), (1260, 126), (1380, 190), (1450, 270), (1512, 390),
        (1536, 420), (1536, 720), (1470, 640), (1400, 500), (1350, 470), (1330, 540), (1206, 540), (1206, 470),
        (1270, 410), (1190, 360), (1150, 290), (1110, 280), (1060, 320), (1068, 440), (1040, 436), (996, 380),
        (996, 336), (968, 342), (932, 246), (1040, 200)]
RAIL = [(300, 1024), (380, 985), (578, 912), (586, 806), (618, 806), (622, 900), (680, 870), (690, 830), (770, 822),
        (820, 790), (868, 800), (890, 800), (894, 700), (926, 700), (934, 800), (970, 730), (1000, 690), (1060, 664),
        (1120, 648), (1126, 690), (1166, 655), (1170, 540), (1202, 540), (1210, 640), (1216, 480), (1326, 480),
        (1336, 540), (1400, 580), (1480, 640), (1536, 720), (1536, 1024)]
BRANCH = [(60, 0), (110, 60), (270, 90), (300, 190), (430, 262), (530, 220), (480, 170), (620, 175), (680, 140),
          (800, 140), (910, 60), (960, 0)]
CHURCH = [(505, 700), (515, 560), (590, 520), (600, 450), (735, 440), (750, 300), (786, 150), (800, 180), (830, 310),
          (840, 400), (875, 390), (885, 290), (904, 200), (925, 300), (946, 400), (975, 480), (1030, 560), (1035, 700)]
TREES = [(330, 760), (350, 610), (390, 500), (470, 465), (560, 510), (560, 640), (680, 650), (880, 680), (1030, 610),
         (1060, 540), (1110, 530), (1170, 580), (1190, 700), (900, 800), (500, 800)]
ROSE = (882, 507, 46)
LANCETS = [(764, 340, 776, 424), (793, 336, 808, 422), (793, 498, 816, 578), (886, 366, 896, 440), (918, 366, 930, 440),
           (700, 540, 722, 598), (640, 560, 664, 602)]


def mask(blur, *shapes, value=1.0):
    im = Image.new("L", SIZE)
    draw = ImageDraw.Draw(im)
    for shape in shapes:
        draw.polygon(shape, fill=255)
    return np.asarray(im.filter(ImageFilter.GaussianBlur(blur)), np.float32) / 255 * value


def glass():
    im = Image.new("L", SIZE)
    draw = ImageDraw.Draw(im)
    x, y, r = ROSE
    draw.ellipse((x - r, y - r, x + r, y + r), fill=255)
    for box in LANCETS:
        draw.rectangle(box, fill=220)
    return np.asarray(im.filter(ImageFilter.GaussianBlur(4)), np.float32) / 255


def main(source, out):
    plate = Image.open(source).convert("RGB")
    if plate.size != SIZE:
        raise SystemExit(f"expected {SIZE}, got {plate.size}")
    plate.save(out / "day-cathedral.webp", quality=88, method=6)

    front = np.maximum(mask(5, DOVE), mask(6, RAIL))
    depth = np.maximum.reduce([mask(14, CHURCH, value=0.30), mask(24, TREES, value=0.40), mask(12, BRANCH, value=0.72), front])
    # Mist gathers from the foot of the church downwards, behind the balustrade.
    y = np.linspace(0, 1, SIZE[1], dtype=np.float32)[:, None]
    low = np.clip((y - 0.50) / 0.22, 0, 1)
    room = low * low * (3 - 2 * low) * (1 - front)

    rgb = np.dstack([depth, glass() * (1 - front), room])
    small = Image.fromarray((np.clip(rgb, 0, 1) * 255 + 0.5).astype(np.uint8)).resize((768, 512), Image.LANCZOS)
    small.save(out / "day-cathedral-map.png", optimize=True)


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
