// Which part of a picture an avatar or an account's background shows. Pure arithmetic, tested in
// tests/ui/avatar.spec.tsx.

export interface Size {
  width: number;
  height: number;
}

/** Middle of the part as parts of the picture's width and height; `zoom` 1 = as large as fits. */
export interface CropView {
  x: number;
  y: number;
  zoom: number;
}

/** Finished sizes in pixels; their proportions are those of the part. */
export const AVATAR_CUT: Size = { width: 256, height: 256 };
/** Three times 452 × 128, the wide player card of Valorant: such a picture fits as it is. */
export const CARD_CUT: Size = { width: 1356, height: 384 };
export const ZOOM_MAX = 6;

const between = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Size of the part in the picture's own pixels. */
function part(size: Size, zoom: number, cut: Size): Size {
  const scale = Math.min(size.width / cut.width, size.height / cut.height) / zoom;
  return { width: cut.width * scale, height: cut.height * scale };
}

/** Keep the part inside the picture. */
export function clampView(v: CropView, size: Size, cut: Size): CropView {
  const zoom = between(v.zoom, 1, ZOOM_MAX);
  const p = part(size, zoom, cut);
  const [x, y] = [p.width / size.width / 2, p.height / size.height / 2];
  return { x: between(v.x, x, 1 - x), y: between(v.y, y, 1 - y), zoom };
}

/** The part to draw, in the picture's own pixels. */
export function sourceRect(size: Size, view: CropView, cut: Size): Size & { x: number; y: number } {
  const v = clampView(view, size, cut);
  const p = part(size, v.zoom, cut);
  return { x: v.x * size.width - p.width / 2, y: v.y * size.height - p.height / 2, ...p };
}

/** The picture follows the pointer; both distances are parts of the preview's width. */
export function panView(v: CropView, size: Size, cut: Size, dx: number, dy: number): CropView {
  const { width } = sourceRect(size, v, cut);
  return { ...v, x: v.x - (dx * width) / size.width, y: v.y - (dy * width) / size.height };
}

/** Zoom around the middle. */
export function zoomView(v: CropView, zoom: number): CropView {
  return { ...v, zoom };
}
