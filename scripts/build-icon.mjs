// Dev-time: render scripts/assets/app-icon.svg to a 1024 px PNG, then run
//   npx tauri icon <png> -o src-tauri/icons
// and keep only the Windows outputs (see docs/ASSETS.md).
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const svg = await readFile(path.join(root, "scripts/assets/app-icon.svg"), "utf8");
const png = new Resvg(svg, { fitTo: { mode: "width", value: 1024 } }).render().asPng();
const out = process.argv[2] ?? path.join(root, "node_modules/.cache/yehan-icon-1024.png");
await writeFile(out, png);
console.log(out, png.length, "bytes");
