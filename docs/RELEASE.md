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

1. 获取新版安装包，按第 2 节核对 `SHA256SUMS.txt`。
2. 在「设置 → 更新」点「安装更新包」，选择该文件。夜函会依次：
   - 检查有没有账号正在登录。有就拒绝，等它进入游戏后再更新。
   - 检查所选文件是不是夜函的安装包。免安装的 `yehan.exe` 和其他程序会被拒绝。这里只看文件类型和产品名，不能代替核对校验值。
   - 把本地数据备份为 `backups\yehan-pre_update-<时间>.db`。备份失败只记入日志，更新会继续。
   - 结束登录用的辅助进程。结束不了就中止更新，并提示稍后再试。
   - 启动安装包，然后自己退出。
3. 安装包只显示进度窗口，直接覆盖已安装的版本，完成后重新打开夜函。

这条应用内更新路径的实测结果：待填：从「设置 → 更新」升级一次。

也可以退出夜函后双击新安装包，默认选项是「直接覆盖安装」。这种方式没有更新前备份，可先在「设置 → 数据」点「立即备份」。向导升级 0.0.9 → 0.1.0 已实测。

新版首次运行时如需升级数据库结构，会先再备份一次 `backups\yehan-v<旧数据版本>-<时间>.db`。迁移在单个事务中完成，失败自动回滚。

本地数据在 `%LOCALAPPDATA%\com.yehan.launcher\`，覆盖安装不会改动。备份只含档案和设置，不含保存的登录。`backups\` 只保留最新 10 份，需要长期保留的请复制到别处：

```powershell
Copy-Item "$env:LOCALAPPDATA\com.yehan.launcher\backups" "$HOME\Documents\yehan-backups" -Recurse
```

## 4. 回退

1. 退出夜函，双击 `release\<上一版本>\` 中的安装包。向导会提示本机装的版本比安装包新，保持默认的「直接覆盖安装」。使用免安装 EXE 时，直接换回旧版 `yehan.exe`。
2. 打开旧版。档案和设置正常就不用再做什么。
3. 需要换回更新前的数据时，在「设置 → 数据」找到更新前自动做的备份（按时间辨认），点「恢复」。恢复前会先把当前数据另存一份。
4. 如果新版升级过数据库结构，旧版会进入只读模式，不会写坏数据，但界面上的「恢复」也不可用。这时手动恢复：退出夜函，把数据目录里的 `yehan.db` 改名留底，再把 `backups\` 中更新前的备份复制过来，命名为 `yehan.db`。
5. 回退不影响游戏、发烧平台和 idv-login 的文件。

回退的实测结果：待填：装回旧版并检查档案。

## 5. 卸载

「设置 › 应用 › 已安装的应用 › 夜函 › 卸载」或开始菜单卸载项。卸载器可选择是否删除本地数据目录；不勾选时保留档案、设置和保存的登录，重装后继续使用。卸载只移除夜函自身的安装目录与快捷方式。
