// Generates docs/THIRD-PARTY-NOTICES.md. Developer-side only, never shipped.
//
//   node scripts/third-party.mjs
//
// Rust: `cargo metadata` resolve graph from the app package, normal deps only, stopping at
// proc-macro crates (they run at compile time), narrowed with `cargo tree` because metadata
// unifies features across build and normal deps and so reports crates that are not linked.
// npm: production dependency tree of package-lock.json, read from node_modules.
//
// Exit 1 (after writing the file) when a licence is missing, unknown, not compatible with
// GPL-3.0-or-later, or when a component has no licence text.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(root, "docs", "THIRD-PARTY-NOTICES.md");
const APP = "yehan";
const TARGET = "x86_64-pc-windows-msvc";
const problems = [];

// ---------------------------------------------------------------- licences

const COMPATIBLE = new Set([
  "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0", "GPL-3.0-or-later",
  "ISC", "MIT", "MIT-0", "MPL-2.0", "Unicode-3.0", "Unlicense", "Zlib",
]);

/** Is the SPDX expression usable under GPL-3.0-or-later? OR needs one side, AND needs both. */
function compatible(expression) {
  const tokens = expression.replace(/\//g, " OR ").match(/[()]|[^\s()]+/g) ?? [];
  let i = 0;
  const atom = () => {
    const t = tokens[i++];
    if (t !== "(") {
      // "X WITH exception" only adds permissions.
      if (tokens[i] === "WITH") i += 2;
      return COMPATIBLE.has(t);
    }
    const v = or();
    if (tokens[i++] !== ")") throw new Error(`bad licence expression: ${expression}`);
    return v;
  };
  const and = () => {
    let v = atom();
    while (tokens[i] === "AND") { i++; v = atom() && v; }
    return v;
  };
  const or = () => {
    let v = and();
    while (tokens[i] === "OR") { i++; v = and() || v; }
    return v;
  };
  const v = or();
  if (i !== tokens.length) throw new Error(`bad licence expression: ${expression}`);
  return v;
}

const MIT_WEBVIEW2_RS = `MIT License

Copyright (c) 2021 Bill Avery

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

const WEBVIEW2_SDK = `Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`;

// Crates published without a licence file; text taken from their upstream repository.
const TEXT_OVERRIDES = {
  "webview2-com": { text: MIT_WEBVIEW2_RS, from: "https://github.com/wravery/webview2-rs/blob/main/LICENSE" },
  "webview2-com-sys": { text: MIT_WEBVIEW2_RS, from: "https://github.com/wravery/webview2-rs/blob/main/LICENSE" },
  // Same repository and licence as alloc-no-stdlib, which does ship the file.
  "alloc-stdlib": { sameAs: "alloc-no-stdlib", from: "alloc-no-stdlib 包内 LICENSE（同一仓库）" },
};

const LICENCE_FILE = /^(licen[sc]e|copying|unlicense|notice|copyright)/i;

function licenceTexts(dir, declared) {
  const names = readdirSync(dir).filter(
    (f) => LICENCE_FILE.test(f) && !/\.(spdx|rs|html)$/i.test(f) && statSync(join(dir, f)).isFile(),
  );
  if (declared && !names.includes(declared) && existsSync(join(dir, declared))) names.push(declared);
  return names.sort().map((f) => readFileSync(join(dir, f), "utf8"));
}

// ---------------------------------------------------------------- Rust

function cargoEnv() {
  const portable = join(process.env.LOCALAPPDATA ?? "", "Programs", "Rust", `1.100.1-${TARGET}`, "bin");
  const key = Object.keys(process.env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
  // Appended: a cargo that is already on PATH wins.
  return { ...process.env, [key]: `${process.env[key] ?? ""}${delimiter}${portable}` };
}

function cargo(...args) {
  return execFileSync("cargo", args, {
    cwd: root, encoding: "utf8", env: cargoEnv(), maxBuffer: 256 * 1024 * 1024,
    stdio: ["ignore", "pipe", "inherit"], windowsHide: true,
  });
}

function rustPackages() {
  const meta = JSON.parse(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET));
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const members = new Set(meta.workspace_members);
  const app = meta.packages.find((p) => p.name === APP && members.has(p.id));
  if (!app) throw new Error(`package ${APP} not found`);

  const tree = cargo("tree", "-p", APP, "--target", TARGET, "-e", "normal,no-proc-macro", "--locked", "--prefix", "none", "-f", "{p}");
  const linked = new Set(tree.split(/\r?\n/).filter(Boolean).map((l) => l.split(" ").slice(0, 2).join(" ")));

  const seen = new Set();
  const queue = [app.id];
  while (queue.length) {
    const id = queue.pop();
    const p = byId.get(id);
    if (seen.has(id) || p.targets.some((t) => t.kind.includes("proc-macro"))) continue;
    seen.add(id);
    for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg);
  }
  const graph = [...seen].map((id) => byId.get(id));
  const key = (p) => `${p.name} v${p.version}`;
  const inGraph = new Set(graph.map(key));
  for (const k of linked) if (!inGraph.has(k)) throw new Error(`cargo tree lists ${k}, metadata graph does not`);

  return graph
    .filter((p) => linked.has(key(p)) && !members.has(p.id))
    .map((p) => ({
      name: p.name, version: p.version, license: p.license, repository: p.repository ?? p.homepage,
      source: `https://crates.io/crates/${p.name}/${p.version}`,
      dir: dirname(p.manifest_path), texts: licenceTexts(dirname(p.manifest_path), p.license_file),
    }));
}

// ---------------------------------------------------------------- npm

function npmPackages() {
  const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8")).packages;
  const resolve = (from, name) => {
    for (let base = from; ; base = base.replace(/(^|\/)node_modules\/(@[^/]+\/)?[^/]+$/, "")) {
      const k = `${base ? `${base}/` : ""}node_modules/${name}`;
      if (lock[k]) return k;
      if (!base) return null;
    }
  };
  const seen = new Set();
  const queue = [""];
  while (queue.length) {
    const from = queue.pop();
    const { dependencies = {}, optionalDependencies = {} } = lock[from];
    for (const name of Object.keys({ ...dependencies, ...optionalDependencies })) {
      const k = resolve(from, name);
      if (!k) {
        if (name in optionalDependencies) continue;
        throw new Error(`${name} missing from package-lock.json`);
      }
      if (!seen.has(k)) { seen.add(k); queue.push(k); }
    }
  }
  return [...seen].map((k) => {
    const dir = join(root, k);
    if (!existsSync(join(dir, "package.json"))) throw new Error(`${k} is not installed, run npm.cmd ci`);
    const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    if (p.version !== lock[k].version) throw new Error(`${k}: installed ${p.version}, locked ${lock[k].version}; run npm.cmd ci`);
    const url = typeof p.repository === "string" ? p.repository : p.repository?.url;
    return {
      name: p.name, version: p.version, license: p.license,
      repository: url?.replace(/^git\+/, "").replace(/\.git$/, ""),
      source: `https://www.npmjs.com/package/${p.name}/v/${p.version}`, dir, texts: licenceTexts(dir),
    };
  });
}

// ---------------------------------------------------------------- output

function check(p) {
  const id = `${p.name} ${p.version}`;
  if (!p.license) problems.push(`${id}: 元数据没有许可证`);
  else if (!compatible(p.license)) problems.push(`${id}: 许可证 ${p.license} 未确认与 GPL-3.0-or-later 兼容`);
  if (!p.repository) problems.push(`${id}: 元数据没有仓库地址`);
  if (!p.texts.length) problems.push(`${id}: 找不到许可证文本`);
  // MPL-2.0 Exhibit B opts a file out of GPL compatibility. The licence text itself quotes it.
  if (/MPL-2\.0/.test(p.license ?? "")) {
    for (const f of readdirSync(p.dir, { recursive: true })) {
      if (!/\.(rs|toml|js|ts)$/.test(f)) continue;
      if (/Incompatible With Secondary Licenses/i.test(readFileSync(join(p.dir, f), "utf8")))
        problems.push(`${id}: ${f} 声明 MPL "Incompatible With Secondary Licenses"`);
    }
  }
}

const byName = (a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1);
const rust = rustPackages().sort(byName);
const npm = npmPackages().sort(byName);
const all = [...rust, ...npm];

const overridden = [];
for (const p of all) {
  const o = TEXT_OVERRIDES[p.name];
  if (p.texts.length || !o) continue;
  p.texts = o.text ? [o.text] : (all.find((q) => q.name === o.sameAs)?.texts ?? []);
  overridden.push(`- ${p.name} ${p.version}：${o.from}`);
}
all.forEach(check);

const groups = new Map();
for (const p of all) {
  for (const raw of p.texts) {
    const text = raw.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").replace(/[ \t\f]+$/gm, "").replace(/^\n+|\n+$/g, "");
    const hash = createHash("sha256").update(text.replace(/\s+/g, " ").trim()).digest("hex");
    if (!groups.has(hash)) groups.set(hash, { text, users: new Set() });
    groups.get(hash).users.add(`${p.name} ${p.version}`);
  }
}

const fence = (t) => `~~~~text\n${t.replace(/\r\n?/g, "\n").trim()}\n~~~~`;
const table = (list) => [
  "| 名称 | 版本 | 许可证 | 仓库 |", "|---|---|---|---|",
  ...list.map((p) => `| ${p.name} | ${p.version} | ${p.license ?? "缺失"} | ${p.repository ? `<${p.repository}>` : "缺失"} |`),
].join("\n");
const mpl = all.filter((p) => /MPL-2\.0/.test(p.license ?? ""));
const ofl = (font) => readFileSync(join(root, "src", "assets", "fonts", `OFL-${font}.txt`), "utf8");
const sqliteSys = rust.find((p) => p.name === "libsqlite3-sys");
if (!sqliteSys) throw new Error("libsqlite3-sys no longer linked: update the SQLite section");
const sqlite = /#define SQLITE_VERSION\s+"([^"]+)"/.exec(
  readFileSync(join(sqliteSys.dir, "sqlite3", "sqlite3.h"), "utf8"),
)[1];

const md = `# 夜函 · 第三方组件声明

> 本文件由 \`node scripts/third-party.mjs\` 生成，请勿手工编辑。

## 1. 关于本项目

夜函以 GPL-3.0-or-later 发布，全文见随附的 \`LICENSE\`。

夜函是独立项目，功能构思受 idv-login（GPL-3.0，<https://github.com/KKeygen/idv-login>）启发，不包含其任何代码。夜函与网易公司（NetEase）及其关联方没有从属、合作或授权关系；「第五人格」等名称与商标归其各自权利人所有。

夜函 (Yehan) is an independent project inspired by the features of idv-login (GPL-3.0, <https://github.com/KKeygen/idv-login>). It contains none of its code and is not affiliated with NetEase.

## 2. 随附的非包管理器组件

### 字体 Noto Sans SC

界面中文使用 Noto Sans SC（思源黑体）的子集，已裁剪字符和字重，改名为 Yehan Sans，并转换为 WOFF2。SIL Open Font License 1.1，全文见第 6 节。来源：<https://github.com/notofonts/noto-cjk>。
© 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'. Noto is a trademark of Google Inc.

### 字体 Inter

界面的英文和数字使用 Inter 的子集，处理方式同上。SIL Open Font License 1.1，全文见第 6 节。来源：<https://github.com/rsms/inter>（取自 <https://github.com/google/fonts>）。
Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter)

### Microsoft WebView2

- **Evergreen 引导程序**（\`MicrosoftEdgeWebview2Setup.exe\`）：内嵌在安装包中，仅在系统缺少 WebView2 Runtime 时运行。它是 Microsoft 的专有软件，按 Microsoft 的条款分发，不受夜函的 GPL 许可证覆盖，也不与夜函链接。<https://developer.microsoft.com/microsoft-edge/webview2/>
- **WebView2 SDK 加载器**（\`WebView2LoaderStatic.lib\`，由 webview2-com-sys 提供）：静态链接进 \`yehan.exe\`，BSD 3-Clause 形式的 Microsoft 许可证，全文见第 6 节。

### NSIS

安装包由 NSIS（Nullsoft Scriptable Install System，<https://nsis.sourceforge.io/>）生成，含其安装器运行部分。NSIS 使用 zlib/libpng 许可证；其 LZMA 压缩模块使用 Common Public License 1.0，并附有针对安装包的特别例外。条款与源码：<https://nsis.sourceforge.io/License>。
安装包还含 Tauri 的 NSIS 插件 nsis-tauri-utils（<https://github.com/tauri-apps/nsis-tauri-utils>，MIT OR Apache-2.0）。

### SQLite

SQLite ${sqlite} 由 libsqlite3-sys 静态编译进 \`yehan.exe\`。SQLite 属于公有领域（public domain）：<https://www.sqlite.org/copyright.html>。

### Rust 标准库

\`yehan.exe\` 静态链接 Rust 标准库，MIT OR Apache-2.0，Copyright (c) The Rust Project Contributors。<https://github.com/rust-lang/rust>

## 3. Rust 组件（${rust.length}）

实际链接进 \`${TARGET}\` 应用的 crate；不含构建脚本、过程宏与测试依赖。

${table(rust)}

## 4. npm 组件（${npm.length}）

打包进界面的生产依赖。

${table(npm)}

## 5. 许可证核对

${problems.length ? `**需要处理：**\n\n${problems.map((p) => `- ${p}`).join("\n")}` : "以上组件的元数据均声明了许可证，且均可在 GPL-3.0-or-later 作品中使用（多选许可证取其中兼容的一项）。"}

MPL-2.0 组件未经修改，源码可从以下地址取得：

${mpl.map((p) => `- ${p.name} ${p.version}：<${p.source}>`).join("\n") || "- 无"}

以下 crate 的发布包未附许可证文件，文本取自：

${overridden.join("\n") || "- 无"}

## 6. 许可证全文

内容相同的文本已合并。

### Noto Sans SC

${fence(ofl("NotoSansSC"))}

### Inter

${fence(ofl("Inter"))}

### Microsoft WebView2 SDK

${fence(WEBVIEW2_SDK)}

${[...groups.values()].map((g, i) => `### 文本 ${i + 1}\n\n适用于：${[...g.users].join("、")}\n\n${fence(g.text)}`).join("\n\n")}
`;

writeFileSync(OUT, md, "utf8");
console.log(`docs/THIRD-PARTY-NOTICES.md: ${rust.length} crates, ${npm.length} npm packages, ${groups.size} licence texts, ${Buffer.byteLength(md)} bytes`);
const counts = {};
for (const p of all) counts[p.license] = (counts[p.license] ?? 0) + 1;
console.log(counts);
if (problems.length) {
  console.error(`许可证问题：\n${problems.map((p) => `  ${p}`).join("\n")}`);
  process.exit(1);
}
