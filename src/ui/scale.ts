// The whole window is one composition: 1rem = 16 design px at the 960 × 600 reference size and
// grows with the window (see `html { font-size }` in base.css).
export function rootUnit(): number {
  const px = parseFloat(getComputedStyle(document.documentElement).fontSize);
  return Number.isFinite(px) && px > 0 ? px / 16 : 1;
}

/** Design px → CSS length that follows the window scale. */
export function rem(px: number): string {
  return `${px / 16}rem`;
}
