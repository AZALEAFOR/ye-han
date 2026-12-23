"""Dev-time asset tool (never shipped): puts the finished sizes of the app icon in
`scripts/assets/app-icon/` where the program and the installer look for them. They were
scaled down from `scripts/assets/app-icon.png` and are not changed here.

    python scripts/build-icon.py      (needs pillow and numpy)
"""

import io
import struct
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SIZES = ROOT / "scripts" / "assets" / "app-icon"
OUT = ROOT / "src-tauri" / "icons"
PNGS = {
    "tray-16.png": 16,  # the notification area at 100 %, 125 % and 150 %; above that 32x32.png
    "tray-20.png": 20,
    "tray-24.png": 24,
    "32x32.png": 32,
    "64x64.png": 64,
    "128x128.png": 128,
    "128x128@2x.png": 256,
}
# Windows takes the one that fits, for the window, the taskbar and files.
ICO = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]


def picture(size):
    image = Image.open(SIZES / f"{size}.png").convert("RGBA")
    assert image.size == (size, size), f"{size}.png is {image.size}"
    return image


def png(image):
    data = io.BytesIO()
    image.save(data, "PNG", optimize=True)
    return data.getvalue()


def bitmap(image):
    px = np.asarray(image)[::-1]
    side = image.width
    head = struct.pack("<IiiHHIIiiII", 40, side, side * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    mask = np.packbits(px[..., 3] == 0, axis=1)
    mask = np.pad(mask, ((0, 0), (0, -mask.shape[1] % 4)))
    return head + px[..., [2, 1, 0, 3]].tobytes() + mask.tobytes()


def ico(images):
    """Only the size of 256 may be a PNG; Pillow would write all of them the same way."""
    head = struct.pack("<HHH", 0, 1, len(images))
    place = len(head) + 16 * len(images)
    entries, body = b"", b""
    for image in images:
        side = image.width % 256
        data = bitmap(image) if side else png(image)
        entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(data), place + len(body))
        body += data
    return head + entries + body


if __name__ == "__main__":
    for name, size in PNGS.items():
        (OUT / name).write_bytes(png(picture(size)))
    (OUT / "icon.png").write_bytes(png(picture(1024).resize((512, 512), Image.LANCZOS)))
    (OUT / "icon.ico").write_bytes(ico([picture(s) for s in ICO]))
    for file in sorted(OUT.iterdir()):
        print(f"{file.stat().st_size:>8}  {file.name}")
