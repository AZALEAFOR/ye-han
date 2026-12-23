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
5. 在 Gitee 和 GitHub 各建一个发布，标签都是 `v<版本>`，说明用 `NOTES.md` 的内容（夜函里按纯文本显示，前 2000 字）。GitHub 发布后要过一会儿，“最新版”地址才指向新版本。两边都上传同一批文件：`yehan_<版本>_x64-setup.exe`、`build-info.json`、`SHA256SUMS.txt`、`LICENSE`、`THIRD-PARTY-NOTICES.md`，以及全部 `*.patch`。

夜函的自动更新依赖第 5 步，注意：

- 两个地址写在根 `Cargo.toml` 的 `homepage`（Gitee，优先）和 `repository`（GitHub，备用）。改地址要出新版本，旧版本仍会去旧地址。
- GitHub 的查询接口对同一网络每小时只答 60 次。被拒绝时，夜函改读 `releases/latest/download/build-info.json`，这时标签必须正好是 `v<版本>`，更新说明显示不出来。
- 少了 `build-info.json`，夜函无法核对文件，只会让玩家自己打开发布页。
- 少传了补丁不会出错，玩家会改为下载完整安装包。
- 两边的安装包必须是同一个文件，补丁也一样。一边下载失败时，夜函只在校验值相同时才改用另一边。
- 测试版用 `0.2.0-beta` 这类标签不会被提供，但也不要让它成为“最新发布”，否则夜函会报看不懂。

`release\<版本>\` 的内容：

| 文件 | 内容 |
|---|---|
| `yehan_<版本>_x64-setup.exe` | NSIS 安装包（当前用户安装，内嵌 WebView2 官方引导程序） |
| `yehan.exe` | 免安装 EXE，可直接双击（需本机已有 WebView2） |
| `LICENSE`、`THIRD-PARTY-NOTICES.md` | GPL-3.0 全文与第三方声明，分发时须一并提供 |
| `yehan_<旧版本>-<版本>.patch` | 从旧版本更新用的补丁，每个一两 MB |
| `build-info.json` | 版本、Git 提交、是否含未提交改动、工具链版本、构建时间、每个文件的大小和 SHA-256、每个补丁适用的版本和文件。自动更新用它核对下载的文件 |
| `SHA256SUMS.txt` | 上述文件的 SHA-256 |
| `NOTES.md` | 版本说明（手工编写，不在校验文件内） |

**补丁。** 脚本为最近 3 个版本（0.1.5 及以后）各生成一个补丁，用的是 `release\` 里那几个版本的文件，所以这些目录要留着，内容不能改；脚本会先按各自的 `build-info.json` 核对。补丁只替换 `yehan.exe`、`LICENSE.txt`、`THIRD-PARTY-NOTICES.md`，并改正系统里登记的版本号，不会执行安装包里的其他步骤。所以：

- 安装包要多装文件时，先改 `crates/yehan-patch/src/lib.rs` 的 `INSTALLED`（有测试对照 `tauri.conf.json`）。旧版夜函不认识新文件名，会自动改用完整安装包。
- `src-tauri/installer/hooks.nsh` 新增了安装时必须做的事，这一版就用 `-NoPatches` 发布。
- `src-tauri/src/finish.rs` 里的 `--updated` 参数和信号名不能改：旧版靠它们确认新版已经打开。改了的话，旧版会以为新版打不开而换回去。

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

**自动检查。** 夜函启动几秒后查看发布页，之后每天一次：先 Gitee，查不到新版本或连不上再看 GitHub。有新版本时窗口右上角出现「新版本 x.y.z」，点开是「设置 → 更新」。查不到不会打扰玩家。只读取发布页，不上传任何内容。可以在设置里关掉，也可以点「检查更新」手动查。

**下载并安装。** 玩家点了才下载。有适合本机程序的补丁就下载补丁，否则下载完整安装包。下载后核对大小和 SHA-256，不一致就删掉不装。Gitee 下载失败时自动改用 GitHub 上的同一个文件。

**用补丁更新**（0.1.5 起）：

1. 只有本机 `yehan.exe` 的 SHA-256 与补丁要求的完全一致才使用。免安装的 `yehan.exe` 与安装后的文件差 3 个字节，也用不了补丁。
2. 用 Windows 自带的差分功能（`msdelta.dll`）在内存里还原出新文件，核对 SHA-256 后写成旁边的 `*.new`。
3. 检查有没有账号正在登录、备份数据、结束辅助进程，与下面的第 1、3、4 步相同。
4. 启动收尾进程（`--finish-update`），夜函退出。收尾进程把旧文件改名为 `*.old`，换上新文件，启动新版。
5. 新版界面正常显示后通知收尾进程，更新完成，`*.old` 随即删除。新版在 60 秒内退出或没有反应，就结束它、换回旧文件、重新打开旧版并说明情况。
6. 第 1、2 步有任何一项不成，自动改为下载完整安装包。

这里的校验只能发现下载损坏，不能证明发布者身份：安装包没有代码签名，发布账号被盗时挡不住。请给两个平台的账号都开启两步验证。

**自己选安装包。** 先按第 2 节核对 `SHA256SUMS.txt`，再在「设置 → 更新」点「选择安装包」。

用完整安装包更新时，夜函会依次：

1. 检查有没有账号正在登录。有就拒绝，等它进入游戏后再更新。
2. 检查文件是不是夜函的安装包。免安装的 `yehan.exe` 和其他程序会被拒绝。这里只看文件类型和产品名，不能代替核对校验值。
3. 把本地数据备份为 `backups\yehan-pre_update-<时间>.db`。备份失败只记入日志，更新会继续。
4. 结束登录用的辅助进程。结束不了就中止更新，并提示稍后再试。
5. 启动安装包，然后自己退出。
6. 安装包只显示进度窗口，直接覆盖已安装的版本，完成后重新打开夜函。

实测（2026-12-22）：0.1.0 → 0.1.1。选择安装包约 4 秒后新版自己打开。自动更新用本机的两个假发布页试过：第一个下载到一半断开，自动换到第二个，点击后 5.6 秒新版打开。档案和设置都保留。0.1.0 发布后又用版本号改成 0.0.9 的试验程序对真实发布页各试一次：从 Gitee 更新，点击后 10.8 秒新版打开；把 Gitee 地址改错后从 GitHub 更新，也成功，当时 GitHub 的查询接口正好拒绝回答。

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
4. 如果新版升级过数据库结构，旧版会进入只读模式，不会写坏数据。这时按第 3 步恢复更新前的备份，就能继续用旧版。
5. 回退不影响游戏、发烧平台和 idv-login 的文件。

实测（2026-12-22）：0.1.1 → 0.1.0，档案和设置保留。目前两个版本的数据格式相同，只读这种情况只有自动测试。

## 5. 卸载

「设置 › 应用 › 已安装的应用 › 夜函 › 卸载」或开始菜单卸载项。卸载器可选择是否删除本地数据目录；不勾选时保留档案、设置和保存的登录，重装后继续使用。卸载只移除夜函自身的安装目录与快捷方式。
