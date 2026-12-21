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
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm.cmd run typecheck
npm.cmd run test:ui
```

## 4. 开发运行

```powershell
npm.cmd run tauri -- dev
```

开发模式下界面可在纯浏览器中预览（`npm.cmd run dev` 后访问 `http://127.0.0.1:1420/?scenario=multi`），此时使用仅开发模式存在的示例数据源；正式构建不包含该数据源。

## 5. 发布构建

```powershell
npm.cmd run tauri -- build
```

产物：

| 文件 | 位置 |
|---|---|
| 可直接双击运行的 EXE | `target\release\yehan.exe` |
| Windows 安装包（NSIS，当前用户安装） | `target\release\bundle\nsis\夜函_<版本>_x64-setup.exe` |

发布前执行 `scripts/release.ps1`（见 `docs/RELEASE.md`）生成 `release\<版本>\` 目录、SHA-256 校验文件与版本说明。

## 6. 中文路径

工程位于含中文的路径 `D:\Desktop\第五人格登陆器` 下构建与测试。应用的数据目录、游戏目录、导出位置均以宽字符 API 处理，并有含中文与空格路径的自动化测试。
