// Dev-time (never shipped): the pictures of the setup wizard, the moon poster of the app
// (src/ui/art/Poster.tsx, colours of the dark theme) in the two formats NSIS wants.
//   node scripts/build-installer-art.mjs
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const out = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "installer");
const C = { a: "#131a24", b: "#18212d", c: "#1f2a38", d: "#0f151d", e: "#0a0f15", moon: "#f1ead9" };

/** A crescent: the circle, less a slightly smaller one up and to the right of it. */
function crescent(x, y, r) {
  const [dx, dy, r2] = [r * 0.38, -r * 0.27, r * 0.93];
  const d = Math.hypot(dx, dy);
  const along = (r * r - r2 * r2 + d * d) / (2 * d);
  const half = Math.sqrt(r * r - along * along);
  const at = (side) => `${x + (dx * along + side * dy * half) / d} ${y + (dy * along - side * dx * half) / d}`;
  return `<path d="M${at(1)}A${r} ${r} 0 1 0 ${at(-1)}A${r2} ${r2} 0 0 1 ${at(1)}Z" fill="${C.moon}"/>`;
}
const moon = (x, y, r) => `
  <circle cx="${x}" cy="${y}" r="${r * 2.6}" fill="${C.b}"/>
  <circle cx="${x}" cy="${y}" r="${r * 1.75}" fill="${C.c}"/>
  ${crescent(x, y, r)}`;

const PICTURES = {
  // Welcome and finish page.
  sidebar: [164, 314, `${moon(88, 104, 40)}
    <path d="M0 236c26-14 48-10 72 0s46-18 92-14v92H0Z" fill="${C.d}"/>
    <path d="M0 270c34-14 60-4 90-3s52-14 74-9v56H0Z" fill="${C.e}"/>`],
  // Top of the other pages.
  header: [150, 57, `${moon(112, 22, 13)}
    <path d="M0 45c24-10 42-7 64-1s42-11 86-7v20H0Z" fill="${C.d}"/>
    <path d="M0 52c30-8 54-2 80-2s48-8 70-5v12H0Z" fill="${C.e}"/>`],
};

/** Uncompressed, 24 bit, bottom row first. */
function bmp(width, height, rgba) {
  const row = (width * 3 + 3) & ~3;
  const file = Buffer.alloc(54 + row * height);
  file.write("BM", 0, "latin1");
  file.writeUInt32LE(file.length, 2);
  file.writeUInt32LE(54, 10);
  file.writeUInt32LE(40, 14);
  file.writeInt32LE(width, 18);
  file.writeInt32LE(height, 22);
  file.writeUInt16LE(1, 26);
  file.writeUInt16LE(24, 28);
  file.writeUInt32LE(row * height, 34);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const from = (y * width + x) * 4;
      const to = 54 + (height - 1 - y) * row + x * 3;
      file[to] = rgba[from + 2];
      file[to + 1] = rgba[from + 1];
      file[to + 2] = rgba[from];
    }
  return file;
}

for (const [name, [w, h, shapes]] of Object.entries(PICTURES)) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}"><rect width="${w}" height="${h}" fill="${C.a}"/>${shapes}</svg>`;
  const image = new Resvg(svg, { fitTo: { mode: "width", value: w } }).render();
  if (image.width !== w || image.height !== h) throw new Error(`${name}: ${image.width} x ${image.height}`);
  writeFileSync(join(out, `${name}.bmp`), bmp(w, h, image.pixels));
}
