"""Dev-time asset tool (never shipped): every size of the app icon from the one picture
`scripts/assets/app-icon.png`.

    python scripts/build-icon.py      (needs pillow and numpy)
"""

import io
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "icons"
PNGS = {
    "tray-16.png": 16,  # the notification area at 100 %, 125 % and 150 %; above that 32x32.png
    "tray-20.png": 20,
    "tray-24.png": 24,
    "32x32.png": 32,
    "64x64.png": 64,
    "128x128.png": 128,
    "128x128@2x.png": 256,
    "icon.png": 512,
}
# Windows takes the one that fits, for the window, the taskbar and files.
ICO = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
GAMMA = 1.6


def master():
    """The picture, cut to its outline and centred on a square."""
    art = Image.open(ROOT / "scripts/assets/app-icon.png").convert("RGBA")
    px = np.asarray(art).astype(np.float64)
    # The drawing is not quite opaque, and nothing around it quite empty.
    px[..., 3] = np.clip((px[..., 3] - 10) / (245 - 10), 0, 1) * 255
    art = Image.fromarray(px.round().astype(np.uint8), "RGBA")
    art = art.crop(art.getchannel("A").getbbox())
    side = max(art.size)
    square = Image.new("RGBA", (side, side))
    square.paste(art, ((side - art.width) // 2, (side - art.height) // 2))
    return square


def scaled(art, size):
    # Colours weighted by alpha, so that no fringe appears, and about half way to linear
    # light: the gold keeps its brightness and the feathers stay calm.
    px = np.asarray(art).astype(np.float32) / 255
    alpha = px[..., 3:]
    linear = np.concatenate([px[..., :3] ** GAMMA * alpha, alpha], axis=2)
    parts = [Image.fromarray(linear[..., i], "F").resize((size, size), Image.LANCZOS) for i in range(4)]
    out = np.clip(np.stack([np.asarray(p) for p in parts], axis=2), 0, 1)
    alpha = out[..., 3:]
    colour = np.clip(out[..., :3] / np.maximum(alpha, 1e-4), 0, 1) ** (1 / GAMMA)
    small = Image.fromarray((np.concatenate([colour, alpha], axis=2) * 255).round().astype(np.uint8), "RGBA")
    if size > 128:
        return small
    # Small ones lose their edges on the way.
    crisp = small.convert("RGB").filter(ImageFilter.UnsharpMask(0.6, 35, 0))
    crisp.putalpha(small.getchannel("A"))
    return crisp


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
    art = master()
    for name, size in PNGS.items():
        (OUT / name).write_bytes(png(scaled(art, size)))
    (OUT / "icon.ico").write_bytes(ico([scaled(art, s) for s in ICO]))
    for file in sorted(OUT.iterdir()):
        print(f"{file.stat().st_size:>8}  {file.name}")
