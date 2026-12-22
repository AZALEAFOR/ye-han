# 夜函 · 版本管理、更新与回退

## 1. 版本号

- 采用语义化版本 `主.次.修订`。唯一来源是根 `Cargo.toml` 的 `[workspace.package] version`，`src-tauri/tauri.conf.json` 与 `package.json` 必须同值（`scripts/check-version.mjs` 在构建前校验）。
- 构建号为 Git 短哈希，显示在「设置 › 关于」与诊断报告中。
- 应用标识 `com.yehan.launcher`、数据目录 `%LOCALAPPDATA%\com.yehan.launcher\`、单实例标识、安装目录与快捷方式均独立于参考原版（idv-login），二者可共存、互不读写。

### 提升版本号

以 0.2.0 为例：

1. 把 `Cargo.toml` 中 `[workspace.package]` 的 `version` 与 `src-tauri\tauri.conf.json` 的 `version` 改为 `0.2.0`。
2. 更新 `package.json`、两个锁文件并核对（cargo 需在 PATH 中，见 `docs/BUILD.md` 第 1 节）：

```powershell
npm.cmd version 0.2.0 --no-git-tag-version
cargo update --workspace
node scripts\check-version.mjs
```

## 2. 发布

1. 提升版本号并提交全部改动。工作区不干净时脚本仍会构建，但 `build-info.json` 标记 `dirty: true`，这样的构建不应发布。
2. 运行发布脚本：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\release.ps1
```

3. 若 `docs\THIRD-PARTY-NOTICES.md` 因依赖变化而更新，提交后用 `-Force` 重新运行，使提交号与内容一致。
4. 手工编写 `release\<版本>\NOTES.md`：新增、修复、已知问题、数据库版本。

`release\<版本>\` 的内容：

| 文件 | 内容 |
|---|---|
| `夜函_<版本>_x64-setup.exe` | NSIS 安装包（当前用户安装，内嵌 WebView2 官方引导程序） |
| `yehan.exe` | 免安装 EXE，可直接双击（需本机已有 WebView2） |
| `LICENSE`、`THIRD-PARTY-NOTICES.md` | GPL-3.0 全文与第三方声明，分发时须一并提供 |
| `build-info.json` | 版本、Git 提交、是否含未提交改动、工具链版本、构建时间、文件大小 |
| `SHA256SUMS.txt` | 上述文件的 SHA-256 |
| `NOTES.md` | 版本说明（手工编写，不在校验文件内） |

对外分发 EXE 或安装包时，GPL-3.0 要求同时提供对应版本的完整源代码。

核对校验值（在版本目录中运行，每行应为 `True`）：

```powershell
Get-Content -Encoding UTF8 SHA256SUMS.txt | ForEach-Object {
  $hash, $name = $_ -split ' \*', 2
  "$((Get-FileHash -LiteralPath $name).Hash -eq $hash)  $name"
}
```

脚本不会改动其他版本的目录。保留至少上一个可用版本的发布目录，用于回退。

## 3. 更新

夜函不自动联网下载更新（尚无可信发布渠道）。更新方式：

1. 获取新版安装包并按第 2 节核对 `SHA256SUMS.txt`。
2. 「设置 › 更新 › 安装更新包」选择该安装包。夜函会：校验文件版本信息中的产品名为「夜函」→ 先把本地数据备份为 `backups\yehan-pre-update-<时间>.db` → 启动安装包 → 自行退出。
3. 安装包覆盖安装，完成页可勾选「运行夜函」重新打开。首次运行新版时若数据库结构需要升级，会在迁移前再备份一次 `backups\yehan-v<旧版本>-<时间>.db`，迁移在单个事务中完成，失败自动回滚。

也可以先退出夜函再双击新安装包，效果相同，只是没有更新前备份；可先在「设置 › 数据」点击「立即备份」。

本地数据在 `%LOCALAPPDATA%\com.yehan.launcher\`（数据库 `yehan.db`，备份在 `backups\`），覆盖安装不会改动。`backups\` 只保留最新 10 份，需要长期保留的请复制到别处：

```powershell
Copy-Item "$env:LOCALAPPDATA\com.yehan.launcher\backups" "$HOME\Documents\yehan-backups" -Recurse
```

## 4. 回退

1. 退出夜函，运行 `release\<上一版本>\` 中的安装包（安装器会提示已装有更新的版本）。若安装器先运行卸载程序，不要勾选删除应用数据。使用免安装 EXE 时，直接换回旧版 `yehan.exe`。
2. 若新版已把数据库升级到更高结构版本，旧版打开时会识别为「数据来自更新版本的夜函」，进入只读模式，不会写坏数据。
3. 在「设置 › 数据」中选择升级前的备份（`yehan-pre-update-…` 或 `yehan-v<旧版本>-…`）点击「恢复」。恢复前会先把当前数据另存一份备份。
4. 回退不影响游戏、发烧平台与参考原版的任何文件。

## 5. 卸载

「设置 › 应用 › 已安装的应用 › 夜函 › 卸载」或开始菜单卸载项。卸载器可选择是否删除本地数据目录；不勾选时保留档案与日志，重装后自动恢复。卸载只移除夜函自身的安装目录与快捷方式。
