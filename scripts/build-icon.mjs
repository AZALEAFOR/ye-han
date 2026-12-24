// Dev-time asset tool (never shipped): draws the app icon, a dark letter sealed with the moon.
//
//     npm run icon      (this, then build-icon.py, which puts the sizes together)
//
// Writes `scripts/assets/app-icon.svg` and every size in `scripts/assets/app-icon/`. Up to 24 px
// the moon of the full drawing is one grey dot, so these sizes have a drawing of their own, with a
// larger seal and edges that lie on whole pixels.
import { writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const assets = path.join(path.dirname(fileURLToPath(import.meta.url)), "assets");

/** Apple's continuous corner, as a superellipse. */
const tile = (inset) => {
  const r = 512 - inset;
  const at = (v) => (512 + r * Math.sign(v) * Math.abs(v) ** 0.4).toFixed(1);
  const points = Array.from({ length: 240 }, (_, i) => (i / 120) * Math.PI).map((t) => `${at(Math.cos(t))} ${at(Math.sin(t))}`);
  return `M${points.join("L")}Z`;
};

/** A circle less another of `k` times its size, moved by (dx, dy) parts of its radius. */
const crescent = (x, y, r, dx, dy, k) => {
  const [a, b, r2] = [r * dx, r * dy, r * k];
  const d = Math.hypot(a, b);
  const m = (r * r - r2 * r2 + d * d) / (2 * d);
  const h = Math.sqrt(r * r - m * m);
  const at = (s) => `${(x + (a * m + s * b * h) / d).toFixed(1)} ${(y + (b * m - s * a * h) / d).toFixed(1)}`;
  return `M${at(1)}A${r} ${r} 0 1 0 ${at(-1)}A${r2} ${r2} 0 0 1 ${at(1)}Z`;
};

const fall = (id, from, to) => `<linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${from}"/><stop offset="1" stop-color="${to}"/></linearGradient>`;
const shadow = (id, dy, blur, opacity) => `<filter id="${id}" color-interpolation-filters="sRGB" x="-40%" y="-40%" width="180%" height="190%"><feDropShadow dx="0" dy="${dy}" stdDeviation="${blur}" flood-color="#02040c" flood-opacity="${opacity}"/></filter>`;
const svg = (defs, body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">\n<defs>\n${defs.join("\n")}\n</defs>\n${body.join("\n")}\n</svg>\n`;
const PAINT = [fall("ground", "#ffffff", "#dfe3ee"), fall("body", "#171b28", "#05070d"), fall("seal", "#ff4b45", "#d3111f")];

const full = () => {
  const T = tile(40);
  const letter = `<rect x="140" y="262" width="744" height="512" rx="112"`;
  return svg(
    [`<clipPath id="tile"><path d="${T}"/></clipPath>`, `<clipPath id="letter">${letter}/></clipPath>`, ...PAINT, fall("flap", "#5d6785", "#3a425c"), shadow("far", 24, 26, 0.38), shadow("fold", 12, 13, 0.6), shadow("near", 10, 12, 0.45)],
    [
      `<g clip-path="url(#tile)">`,
      `<rect width="1024" height="1024" fill="url(#ground)"/>`,
      `${letter} fill="url(#body)" filter="url(#far)"/>`,
      `<g clip-path="url(#letter)">`,
      `<path d="M100 200H924V322L586 566a126 126 0 0 1-148 0L100 322Z" fill="url(#flap)" filter="url(#fold)"/>`,
      `<path d="M100 322 438 566a126 126 0 0 0 148 0L924 322" fill="none" stroke="#fff" stroke-opacity="0.28" stroke-width="7"/>`,
      `</g>`,
      `<circle cx="512" cy="556" r="142" fill="url(#seal)" filter="url(#near)"/>`,
      `<path d="${crescent(503, 563.2, 90, 0.4, -0.3, 0.86)}" fill="#fff"/>`,
      `<path d="${T}" fill="none" stroke="#cbd0de" stroke-width="10"/>`,
      `</g>`,
    ],
  );
};

/** All in pixels of the finished size. */
const small = ({ px, box: [x0, y0, x1, y1], corner, seal: [cx, cy, r], moon }) => {
  const u = 1024 / px;
  const T = tile(0.35 * u);
  const [x, y, w, h] = [x0 * u, y0 * u, (x1 - x0) * u, (y1 - y0) * u];
  const fold = y + 0.2 * h;
  return svg(
    [`<clipPath id="tile"><path d="${T}"/></clipPath>`, `<clipPath id="letter"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${corner * u}"/></clipPath>`, ...PAINT, fall("flap", "#66718f", "#454e6b")],
    [
      `<g clip-path="url(#tile)"><rect width="1024" height="1024" fill="url(#ground)"/><path d="${T}" fill="none" stroke="#aeb5c8" stroke-width="${1.1 * u}"/></g>`,
      `<g clip-path="url(#letter)"><rect width="1024" height="1024" fill="url(#body)"/><path d="M0 0H1024V${fold}H${x + w}L512 ${y + 0.72 * h} ${x} ${fold}H0Z" fill="url(#flap)"/></g>`,
      `<circle cx="${cx * u}" cy="${cy * u}" r="${r * u}" fill="url(#seal)"/>`,
      `<path d="${crescent((cx - 0.12) * u, (cy + 0.1) * u, moon * u, 0.46, -0.34, 0.84)}" fill="#fff"/>`,
    ],
  );
};
const SMALL = [
  { px: 16, box: [2, 4, 14, 13], corner: 1.8, seal: [8, 9, 3.5], moon: 2.5 },
  { px: 20, box: [2, 5, 18, 16], corner: 2.3, seal: [10, 11, 4.2], moon: 3 },
  { px: 24, box: [3, 6, 21, 19], corner: 2.7, seal: [12, 13, 4.6], moon: 3.2 },
];

const drawing = full();
await writeFile(path.join(assets, "app-icon.svg"), drawing);
const sizes = [...SMALL.map((s) => [s.px, small(s)]), ...[32, 40, 48, 64, 96, 128, 256, 1024].map((px) => [px, drawing])];
for (const [px, source] of sizes) {
  const png = new Resvg(source, { fitTo: { mode: "width", value: px } }).render().asPng();
  await writeFile(path.join(assets, "app-icon", `${px}.png`), png);
  console.log(`${String(png.length).padStart(8)}  ${px}.png`);
}
