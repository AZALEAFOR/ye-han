# 夜函 · 构建说明

## 1. 环境

| 工具 | 版本（本机已验证） | 说明 |
|---|---|---|
| Rust / Cargo | 1.100.1（x86_64-pc-windows-msvc，便携版） | 不写入永久 PATH，构建前在当前会话启用 |
| rustfmt / Clippy | 1.11.0 / 0.1.100 | |
| Node.js / npm | 24.16.0 / 11.13.0 | 仅构建期使用，发布包不含 Node |
| Tauri CLI | 2.13.1（项目内 `@tauri-apps/cli` 锁定） | |
| Visual Studio Build Tools 2022 | MSVC x64 14.44 | |
| Windows SDK | 10.0.26100.0 | |
| WebView2 Runtime | Evergreen | 运行期依赖；安装包内嵌官方引导程序 |

每次打开新的 PowerShell 后：

```powershell
$rustBin = Join-Path $env:LOCALAPPDATA 'Programs\Rust\1.100.1-x86_64-pc-windows-msvc\bin'
$env:Path = "$rustBin;$env:Path"
```

## 2. 首次准备

```powershell
npm.cmd ci
```

`Cargo.lock` 与 `package-lock.json` 均已提交，依赖版本固定。

## 3. 检查与测试

```powershell
cargo fmt --all -- --check
npm.cmd run build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm.cmd run typecheck
npm.cmd run test:ui
```

`npm.cmd run build` 生成 `dist\`，编译 `src-tauri` 时需要它存在。

## 4. 开发运行

```powershell
npm.cmd run tauri -- dev
```

开发模式下界面可在纯浏览器中预览（`npm.cmd run dev` 后访问 `http://127.0.0.1:1420/?scenario=multi`），此时使用仅开发模式存在的示例数据源；正式构建不包含该数据源。

## 5. 发布构建

正式发布使用发布脚本：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\release.ps1
```

脚本依次执行：核对版本号 → 第 3 节的全部检查 → 重新生成 `docs\THIRD-PARTY-NOTICES.md` → Tauri 构建 → 核验产物（产品名与版本信息、EXE 为 GUI 子系统）→ 生成补丁 → 收集到 `release\<版本>\`。PATH 中没有 cargo 时自动使用第 1 节的便携工具链，无需先设置 PATH。任何一步失败都会以非零退出码结束，不留下不完整的版本目录。Windows PowerShell 5.1 与 PowerShell 7（`pwsh`）均可运行。

| 参数 | 作用 |
|---|---|
| `-SkipChecks` | 跳过格式、静态检查与测试，仅用于试构建；`build-info.json` 会记录 `checksSkipped` |
| `-NoPatches` | 不生成补丁。新版安装包除了换文件还要做别的事时使用，见 [RELEASE.md](RELEASE.md) 第 2 节 |
| `-Force` | 替换已存在的 `release\<版本>\`；默认拒绝覆盖 |

首次构建时 Tauri 会联网下载 NSIS 与 WebView2 引导程序。

只构建、不收集：

```powershell
npm.cmd run tauri -- build
```

| 产物 | 位置 |
|---|---|
| 可直接双击运行的 EXE | `target\release\yehan.exe` |
| Windows 安装包（NSIS，当前用户安装） | `target\release\bundle\nsis\夜函_<版本>_x64-setup.exe`（发布脚本收集时改名为 `yehan_<版本>_x64-setup.exe`） |

设置了 `CARGO_TARGET_DIR` 时，以上 `target` 换成该目录；发布脚本同样遵循它。

单独重新生成第三方声明（许可证缺失或与 GPL-3.0-or-later 不兼容时退出码为 1）：

```powershell
node scripts\third-party.mjs
```

## 6. 中文路径

工程位于含中文的路径 `D:\Desktop\第五人格登陆器` 下构建与测试。应用的数据目录、游戏目录、导出位置均以宽字符 API 处理，并有含中文与空格路径的自动化测试。
