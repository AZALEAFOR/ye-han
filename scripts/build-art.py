"""Dev-time asset tool (never shipped): turn the approved home mockup into the layered
illustration used by src/ui/Art.tsx.

Usage (throwaway venv with pillow, numpy, opencv-python-headless):
    python -I scripts/build-art.py <01-home.png> <src/assets/art> [review-dir]

Only the painting survives. Everything that was UI in the mockup is removed:
  * x < 440 is dropped; 440..585 (the strip the baked title, selector and button reached
    into) is rebuilt from mirrored painting pixels and melts into the ink colour;
  * the baked gear / minimize / close glyphs are inpainted and re-grained.

Outputs
  night-manor.webp       colour plate, 1146 x 992
  parchment.webp         primary-button paper, lettering and frame line removed, 1056 x 194
  night-manor-map.png    half-size control map, one job per channel
      R  depth      0 sky .. 1 raven and gate (parallax amount)
      G  lamps      lit windows, soft (candle flicker)
      B  mist room  how much drifting mist may cover this pixel (0 in front of the mist)
"""

import sys
from pathlib import Path

import cv2
import numpy as np
from PIL import Image

X0 = 440
GLYPH_BOX = (1400, 8, 1576, 56)
MIRROR_X = 586


def luma(rgb):
    return rgb.astype(np.float32) @ np.array([0.299, 0.587, 0.114], np.float32)


def remove_glyphs(img):
    h, w, _ = img.shape
    x0, y0, x1, y1 = GLYPH_BOX
    lum = luma(img[y0:y1, x0:x1])
    med = cv2.medianBlur(lum.astype(np.uint8), 21).astype(np.float32)
    mask = cv2.dilate(((lum - med) > 18).astype(np.uint8) * 255, np.ones((5, 5), np.uint8), iterations=2)
    full = np.zeros((h, w), np.uint8)
    full[y0:y1, x0:x1] = mask
    out = cv2.inpaint(img, full, 9, cv2.INPAINT_TELEA).astype(np.float32)
    below = img[y1 : 2 * y1 - y0, x0:x1][::-1].astype(np.float32)
    grain = below - cv2.GaussianBlur(below, (0, 0), 3)
    soft = cv2.GaussianBlur(mask.astype(np.float32) / 255, (0, 0), 2.5)[..., None]
    out[y0:y1, x0:x1] += grain * soft * 0.9
    return np.clip(out, 0, 255).astype(np.uint8)


def rebuild_left(img):
    """x < MIRROR_X carried controls: rebuild the whole strip from the mirrored painting."""
    out = img.astype(np.float32).copy()
    n = MIRROR_X - X0
    # Fall off towards the ink colour so the mirrored trees recede like the original edge.
    fade = np.linspace(0.30, 1.0, n, dtype=np.float32)[None, :, None] ** 1.2
    mirrored = img[:, MIRROR_X : MIRROR_X + n][:, ::-1].astype(np.float32)
    ink = np.array([10, 27, 30], np.float32)
    out[:, X0:MIRROR_X] = ink + (mirrored - ink) * fade
    return np.clip(out, 0, 255).astype(np.uint8)


def grabcut(img, sure_fg, prob_fg, region, iters=6):
    mask = np.full(img.shape[:2], cv2.GC_BGD, np.uint8)
    mask[region > 0] = cv2.GC_PR_BGD
    mask[prob_fg > 0] = cv2.GC_PR_FGD
    mask[sure_fg > 0] = cv2.GC_FGD
    bg, fg = np.zeros((1, 65)), np.zeros((1, 65))
    cv2.grabCut(img[..., ::-1].copy(), mask, None, bg, fg, iters, cv2.GC_INIT_WITH_MASK)
    return ((mask == cv2.GC_FGD) | (mask == cv2.GC_PR_FGD)).astype(np.uint8)


def poly(shape, pts):
    m = np.zeros(shape[:2], np.uint8)
    cv2.fillPoly(m, [np.array(pts, np.int32)], 1)
    return m


def darker_than_surround(lum, sigma, margin):
    """Thin dark ironwork / twigs against mist or moon."""
    k = int(sigma) | 1
    closed = cv2.morphologyEx(lum.astype(np.uint8), cv2.MORPH_CLOSE, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (k, k)))
    bg = cv2.GaussianBlur(closed.astype(np.float32), (0, 0), sigma / 3)
    return ((bg - lum) > margin).astype(np.uint8)


def parchment(img):
    """The paper of the mockup's button without its lettering, arrow and engraved frame."""
    x0, y0, x1, y1 = 50, 639, 578, 736
    b = img[y0:y1, x0:x1].copy()
    h, w, _ = b.shape
    lum = luma(b)
    base = cv2.medianBlur(np.clip(lum, 0, 255).astype(np.uint8), 41).astype(np.float32)
    ink = ((base - lum) > 34).astype(np.uint8)
    # Frame band: the thin rule sits 6..14 px inside; its embossed highlight goes with it.
    frame = np.zeros((h, w), np.uint8)
    cv2.rectangle(frame, (7, 6), (w - 9, h - 8), 1, 4)
    for cx, cy in ((13, 13), (w - 14, 13), (13, h - 14), (w - 14, h - 14)):
        cv2.rectangle(frame, (cx - 9, cy - 9), (cx + 9, cy + 9), 1, -1)
    # Letters carry an embossed halo, so grow their mask well past the strokes.
    mask = cv2.dilate(ink, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (15, 15))) | frame
    corner = np.ones((h, w), np.uint8)
    cv2.rectangle(corner, (3, 3), (w - 4, h - 4), 0, -1)
    r = 11
    for cx, cy in ((0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)):
        cv2.circle(corner, (cx, cy), r, 1, -1)
    mask |= corner
    low = cv2.inpaint(b, mask, 7, cv2.INPAINT_TELEA)
    low = cv2.GaussianBlur(low, (0, 0), 2.2).astype(np.float32)
    f = b.astype(np.float32)
    high = f - cv2.GaussianBlur(f, (0, 0), 2.2)
    donor = high.copy()
    dmask = mask.copy()
    # Borrow real paper grain for the holes from flipped / shifted clean areas.
    for cand_h, cand_m in (
        (high[::-1], mask[::-1]),
        (high[:, ::-1], mask[:, ::-1]),
        (np.roll(high, 131, 1), np.roll(mask, 131, 1)),
        (np.roll(high, -97, 1), np.roll(mask, -97, 1)),
        (np.roll(high, (23, 57), (0, 1)), np.roll(mask, (23, 57), (0, 1))),
        (np.roll(high, (-31, 211), (0, 1)), np.roll(mask, (-31, 211), (0, 1))),
    ):
        take = (dmask == 1) & (cand_m == 0)
        donor[take] = cand_h[take]
        dmask[take] = 0
    donor[dmask == 1] = 0
    soft = cv2.GaussianBlur(mask.astype(np.float32), (0, 0), 1.2)[..., None]
    clean = f * (1 - soft) + (low + donor) * soft
    up = cv2.resize(np.clip(clean, 0, 255), (w * 2, h * 2), interpolation=cv2.INTER_LANCZOS4)
    rng = np.random.default_rng(5)
    fine = cv2.GaussianBlur(rng.normal(0, 1, (h * 2, w * 2)).astype(np.float32), (0, 0), 0.7)
    fibre = cv2.GaussianBlur(rng.normal(0, 1, (h * 2, w * 2)).astype(np.float32), (0, 0), sigmaX=5, sigmaY=0.8)
    up += (fine * 5.0 + fibre * 7.0)[..., None] * np.array([1.0, 0.96, 0.86], np.float32)
    return np.clip(up, 0, 255).astype(np.uint8)


def drop_specks(mask, area):
    n, labels, stats, _ = cv2.connectedComponentsWithStats(mask, connectivity=8)
    keep = np.zeros(n, np.uint8)
    keep[1:] = stats[1:, cv2.CC_STAT_AREA] >= area
    return keep[labels]


def main(src, out_dir, review=None):
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    img = np.array(Image.open(src).convert("RGB"))
    paper = Image.fromarray(parchment(img))
    paper.save(out / "parchment.webp", "WEBP", quality=88, method=6)
    img = rebuild_left(remove_glyphs(img))
    h, w, _ = img.shape
    lum = luma(img)
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)

    # --- foreground: raven + letter -------------------------------------------------
    raven_core = poly(img.shape, [(1170, 140), (1230, 128), (1330, 190), (1440, 250), (1530, 370), (1585, 440), (1585, 660), (1500, 520), (1420, 450), (1340, 410), (1270, 380), (1220, 280), (1200, 200)])
    raven_zone = poly(img.shape, [(1070, 235), (1090, 160), (1150, 110), (1290, 100), (1420, 170), (1540, 290), (1586, 380), (1586, 760), (1540, 740), (1450, 560), (1390, 500), (1330, 510), (1260, 580), (1240, 520), (1330, 450), (1240, 400), (1190, 300), (1170, 230), (1120, 215)])
    raven = grabcut(img, raven_core, raven_zone, cv2.dilate(raven_zone, np.ones((31, 31), np.uint8)))
    raven &= (lum < 118).astype(np.uint8)
    beak = poly(img.shape, [(1082, 224), (1096, 190), (1140, 160), (1175, 150), (1190, 190), (1130, 205)])
    letter = poly(img.shape, [(979, 270), (1132, 201), (1162, 296), (1076, 322), (1112, 470), (1064, 460), (1040, 410), (1050, 345), (1008, 363)])
    fg = raven | beak | letter

    # --- foreground: gate, post, vines ------------------------------------------------
    iron = darker_than_surround(lum, 61, 13)
    gate_zone = poly(img.shape, [(620, 992), (700, 975), (770, 860), (800, 840), (850, 880), (940, 850), (985, 760), (1020, 750), (1060, 800), (1210, 690), (1220, 580), (1260, 580), (1280, 500), (1390, 500), (1400, 590), (1500, 570), (1586, 700), (1586, 992)])
    post = poly(img.shape, [(1276, 535), (1310, 505), (1365, 505), (1385, 545), (1380, 700), (1398, 850), (1392, 992), (1292, 992), (1282, 850), (1290, 700)])
    gate = (iron & gate_zone & (lum < 74).astype(np.uint8)) | post
    gate = cv2.morphologyEx(gate, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8))
    gate = drop_specks(gate, 90)
    near = np.clip(fg + gate, 0, 1).astype(np.float32)

    # --- middle: upper-left branch, manor, trees ---------------------------------------
    k = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (27, 27))
    twig = (cv2.morphologyEx(lum.astype(np.uint8), cv2.MORPH_BLACKHAT, k) > 22).astype(np.uint8)
    twig = drop_specks(twig, 120)
    branch_zone = poly(img.shape, [(440, 0), (1250, 0), (1250, 100), (1010, 100), (990, 225), (900, 220), (840, 280), (800, 395), (690, 370), (560, 400), (440, 420)])
    branch = (twig & branch_zone).astype(np.float32)
    trunk = poly(img.shape, [(560, 60), (720, 40), (700, 110), (650, 190), (600, 260), (540, 340), (520, 200)]).astype(np.float32)
    branch = np.maximum(branch, trunk * (lum < 60))
    manor = poly(img.shape, [(700, 560), (740, 470), (780, 410), (818, 270), (860, 410), (880, 460), (905, 440), (930, 520), (1000, 540), (1016, 440), (1030, 540), (1058, 590), (1110, 640), (1190, 570), (1230, 640), (1190, 720), (1040, 720), (880, 700), (700, 700)]).astype(np.float32)
    trees = poly(img.shape, [(540, 400), (640, 390), (740, 470), (720, 600), (900, 700), (880, 760), (760, 830), (690, 850), (660, 992), (440, 992), (440, 420)]).astype(np.float32)

    # --- depth -------------------------------------------------------------------------
    depth = 0.10 + 0.10 * np.clip((yy - 380) / 500, 0, 1)
    depth = np.maximum(depth, cv2.GaussianBlur(manor, (0, 0), 14) * 0.34)
    depth = np.maximum(depth, cv2.GaussianBlur(trees, (0, 0), 18) * 0.46)
    depth = np.maximum(depth, cv2.GaussianBlur(cv2.dilate(branch, np.ones((9, 9), np.uint8)), (0, 0), 7) * 0.6)
    near_grown = cv2.GaussianBlur(cv2.dilate(near, np.ones((9, 9), np.uint8)), (0, 0), 3.5)
    depth = np.maximum(depth, near_grown)

    # --- lamps -------------------------------------------------------------------------
    r, g, b = [img[..., i].astype(np.float32) for i in range(3)]
    warm = np.clip((r - b - 40) / 70, 0, 1) * np.clip((lum - 60) / 70, 0, 1)
    house = poly(img.shape, [(755, 415), (870, 415), (1060, 560), (1060, 725), (870, 660), (750, 600)]).astype(np.float32)
    core = warm * house
    halo = cv2.GaussianBlur(core, (0, 0), 16) * 2.4
    lamps = np.clip(np.maximum(core, halo * 0.75), 0, 1)

    # --- mist room -----------------------------------------------------------------------
    solid = cv2.GaussianBlur(near, (0, 0), 1.1)
    behind = 1 - np.clip(solid, 0, 1)
    band = np.clip((yy - 330) / 330, 0, 1)
    band = band * (1 - 0.25 * np.clip((yy - 900) / 92, 0, 1))
    mist = behind * (0.06 + 0.94 * band) * (1 - 0.45 * cv2.GaussianBlur(branch, (0, 0), 2))

    cmap = np.stack([depth, lamps, mist], -1)[:, X0:]
    cmap8 = np.clip(cmap * 255 + 0.5, 0, 255).astype(np.uint8)
    plate = Image.fromarray(img[:, X0:])
    plate.save(out / "night-manor.webp", "WEBP", quality=90, method=6)
    half = cv2.resize(cmap8, (cmap8.shape[1] // 2, cmap8.shape[0] // 2), interpolation=cv2.INTER_AREA)
    Image.fromarray(half).save(out / "night-manor-map.png", optimize=True)
    for f in ("parchment.webp", "night-manor.webp", "night-manor-map.png"):
        print(f, (out / f).stat().st_size)
    if review:
        rv = Path(review)
        rv.mkdir(parents=True, exist_ok=True)
        plate.save(rv / "plate.png")
        paper.save(rv / "parchment.png")
        for i, n in enumerate(("depth", "lamps", "mist")):
            Image.fromarray(cmap8[..., i]).save(rv / f"map-{n}.png")
        Image.fromarray(np.concatenate([np.array(plate)[:, :, :], np.repeat(cmap8[..., :1], 3, -1), np.repeat(cmap8[..., 2:], 3, -1)], 1)).resize((1719, 496)).save(rv / "sheet.png")


if __name__ == "__main__":
    main(*sys.argv[1:])
