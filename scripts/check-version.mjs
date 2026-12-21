// Verifies that Cargo workspace, tauri.conf.json and package.json share one version.
// Usage: node scripts/check-version.mjs   (exit 1 on mismatch)
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
const ws = cargo.split("[workspace.package]")[1] ?? "";
const cargoVersion = /^\s*version\s*=\s*"([^"]+)"/m.exec(ws)?.[1];
const tauriVersion = JSON.parse(readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8")).version;
const pkgVersion = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;

const versions = { "Cargo.toml": cargoVersion, "tauri.conf.json": tauriVersion, "package.json": pkgVersion };
const unique = new Set(Object.values(versions));
if (unique.size !== 1 || !cargoVersion) {
  console.error("版本号不一致：", versions);
  process.exit(1);
}
console.log(`version ${cargoVersion} ok`);
