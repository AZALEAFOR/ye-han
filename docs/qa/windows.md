# 无黑窗验收流程（Windows）

> 对应 `docs/superpowers/plans/2026-12-22-idv-rust.md` §6「怎样证明没有黑窗」与 `docs/ARCHITECTURE.md`「发布 EXE 为 GUI 子系统；任何子进程不得是控制台程序」。
> 工具：`tools/window-sentinel`（说明见 `tools/README.md`）。本文件是执行清单与结果记录；没有记录的场景一律视为**未验证**。

## 0　判定规则

- **自有程序**（`yehan.exe`、安装器、卸载器及其全部子孙进程）出现任何一次控制台窗口（`ConsoleWindowClass`、`CASCADIA_HOSTING_WINDOW_CLASS`、`PseudoConsoleWindow`），或启动任何控制台程序（`cmd.exe`、`conhost.exe`、`powershell.exe`、`pwsh.exe`、`OpenConsole.exe`、`WindowsTerminal.exe`、`wt.exe`、`wscript.exe`、`cscript.exe`、`mshta.exe`，以及任何 PE 子系统为 CUI 的映像），**即使用 `CREATE_NO_WINDOW` 没画出来，也判失败**。哨兵退出码 `2`。
- **第三方平台/游戏**（如 `FeverGamesLauncher.exe`、`dwrg.exe`）用 `--third-party` 单列为 `third_party_console`，不算我们的违规；但该路径在问题解决前**不能标为端到端通过**，需在备注中写明触发条件。
- 哨兵报告 `foreign_console_window`（树外新出现的控制台窗口）时必须人工复核：用 `--strict` 跑的正式记录中，它同样判失败。
- 两种证据都要：① PE 子系统检查（EXE、快捷方式目标）；② 哨兵记录 + 录屏。仅凭「肉眼没看到黑框」或「没看到 cmd.exe」都不足以判定通过。
- 不采集其他应用窗口标题与用户输入（哨兵只记录被监视进程树的标题）。

## 1　准备

### 1.1　构建哨兵

```powershell
$rustBin = Join-Path $env:LOCALAPPDATA 'Programs\Rust\1.100.1-x86_64-pc-windows-msvc\bin'
$env:Path = "$rustBin;$env:Path"
cd D:\Desktop\第五人格登陆器\tools\window-sentinel
cargo build --release
cargo test --release -- --nocapture     # 自检：必须看到 flash/hidden-console 判 2、quiet 判 0
$S = (Resolve-Path .\target\release\window-sentinel.exe).Path
```

自检未通过时，本轮所有记录无效。

### 1.2　环境记录（每轮开始填写一次）

```powershell
$cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
"Windows: $($cv.ProductName) $($cv.DisplayVersion) build $($cv.CurrentBuild).$($cv.UBR)"
$wv = 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
"WebView2 (machine): $((Get-ItemProperty "HKLM:\$wv" -ErrorAction SilentlyContinue).pv)"
"WebView2 (user):    $((Get-ItemProperty "HKCU:\$($wv -replace 'WOW6432Node\\','')" -ErrorAction SilentlyContinue).pv)"
"DPI: $((Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -ErrorAction SilentlyContinue).AppliedDPI) (96=100%,120=125%,144=150%,192=200%)"
"默认终端: $((Get-ItemProperty 'HKCU:\Console\%%Startup' -ErrorAction SilentlyContinue).DelegationConsole)  (空或 {00000000-…}=conhost；{2EACA947-…}/{E12CFF52-…}=Windows Terminal)"
$exe = "$env:LOCALAPPDATA\夜函\yehan.exe"      # 以实际安装位置为准
"夜函: $((Get-Item $exe).VersionInfo.ProductVersion)  SHA256 $((Get-FileHash $exe).Hash)"
```

| 项目 | 值 |
|---|---|
| 日期 | 2026-12-22 |
| Windows | Windows 10 Pro for Workstations 22H2，19045.6466 |
| WebView2 | 159.0.4402.72 |
| 缩放 | 100 %（96 DPI） |
| 默认终端 | 系统默认（conhost） |
| 账户 | 管理员账户，以普通权限运行；Windows 设成提升权限时不询问 |
| 录屏 | 没有录屏，只有哨兵记录 |

### 1.3　PE 子系统与快捷方式检查（每个构建一次）

```powershell
& $S subsystem $exe                                   # 必须输出 GUI，退出码 0
& $S subsystem "D:\path\夜函_0.1.0_x64-setup.exe"      # 安装器：GUI
& $S subsystem "$(Split-Path $exe)\uninstall.exe"     # 卸载器：GUI
Get-ChildItem (Split-Path $exe) -Recurse -Include *.exe | ForEach-Object { & $S subsystem $_.FullName }   # 安装目录内所有 EXE
# 快捷方式目标（WScript.Shell 为进程内 COM，不会启动 wscript.exe）
$sh = New-Object -ComObject WScript.Shell
foreach ($lnk in @("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\夜函.lnk", "$env:USERPROFILE\Desktop\夜函.lnk")) {
  if (Test-Path $lnk) { $t = $sh.CreateShortcut($lnk); "$lnk -> $($t.TargetPath) $($t.Arguments)"; & $S subsystem $t.TargetPath }
}
```

合格：所有自有 EXE 为 `GUI`；快捷方式直接指向 `yehan.exe`，无 `cmd`/`powershell`/`.bat`/`.vbs` 中转，无参数。

| 日期 | 构建 | yehan.exe | 安装器 | uninstall.exe | 目录内其他 EXE | 快捷方式目标 |
|---|---|---|---|---|---|---|
| 2026-12-22 | 0.1.0（108615c） | GUI | GUI | GUI | 无 | 直接指向 `yehan.exe`，无参数 |

### 1.4　测试桌面

- 普通用户登录交互桌面；除执行哨兵的**一个**终端外，不预先打开其他终端或开发工具。开发者自行打开的工具窗口不计入，也不能替代发布包测试。
- 开启录屏（覆盖全屏，≥ 30 fps）。每次运行在录屏中可按哨兵 `utc` 时间回看可疑帧。
- 哨兵本身是控制台程序，运行它的终端及其父进程会被自动排除（报告 `start.ignored_pids`）。**不要从该终端启动夜函**；夜函一律经 Explorer 启动（`explorer.exe <路径>` 由真实的双击宿主 Explorer 执行 ShellExecute，与双击等价）。

### 1.5　运行包装（在哨兵终端中粘贴一次）

```powershell
$Runs = 'D:\qa-runs\' + (Get-Date -Format 'yyyyMMdd'); New-Item -ItemType Directory -Force $Runs | Out-Null
$Common = @('--watch','yehan.exe','--watch','夜函*-setup.exe','--watch','uninstall.exe','--watch','Au_.exe',
            '--third-party','FeverGamesLauncher.exe','--third-party','dwrg.exe','--strict')

function Invoke-Sentinel {
  param([string]$Name, [scriptblock]$Drive, [int]$Seconds = 120, [switch]$Manual)
  $out = Join-Path $Runs "$Name-$(Get-Date -Format HHmmss).jsonl"
  $stop = "$out.stop"; $ready = "$out.ready"
  $p = Start-Process -FilePath $S -NoNewWindow -PassThru -ArgumentList (@('record') + $Common +
        @('--seconds', $Seconds, '--out', "`"$out`"", '--stop-file', "`"$stop`"", '--ready-file', "`"$ready`""))
  $null = $p.Handle                                   # 保证之后能读到 ExitCode
  while (-not (Test-Path $ready)) { Start-Sleep -Milliseconds 50 }
  Start-Sleep -Milliseconds 500
  if ($Drive) { & $Drive }
  if ($Manual) { Read-Host '完成手动操作后按回车结束记录' } else { Start-Sleep -Seconds 3 }
  New-Item -ItemType File $stop | Out-Null
  $p.WaitForExit()
  & $S summarize $out
  "$Name exit=$($p.ExitCode) report=$out"
}
```

`exit=0` 无违规；`exit=2` 有违规（看 `summarize` 的 VIOLATIONS 段与录屏）；`exit=1` 工具错误，本次无效需重跑。

## 2　场景

通用约定：`$exe` 为已安装的 `yehan.exe`，`$lnk` 为桌面（或开始菜单）快捷方式；「退出夜函」指托盘菜单「退出」（真正退出）。每个场景至少按「次数」列执行，每次一个报告文件。凡需实号而无法继续的步骤，记录到可达的最后一步并在备注写明。

| # | 场景 | 驱动方法 | 次数 | 合格标准 |
|---|---|---|---|---|
| S1 | 双击启动（冷启动） | 确认无 `yehan.exe` 进程（`Get-Process yehan -ea 0` 为空）；`Invoke-Sentinel S1 { explorer.exe $lnk } -Seconds 20`；记录后退出夜函 | 10 | exit=0；树内只有 `yehan.exe` 与 `msedgewebview2.exe` 等 GUI 进程；无 `console_*`/`cui_*` |
| S2 | 已有实例重复打开 | 夜函已运行；`Invoke-Sentinel S2 { 1..10 \| % { explorer.exe $lnk; Start-Sleep 1 } } -Seconds 30` | 10（一次记录内 10 次） | exit=0；第二实例只激活原窗口后退出；仍只有一个主窗口 |
| S3 | 首次初始化（空数据目录） | 退出夜函；把 `%APPDATA%\com.yehan.launcher` 与 `%LOCALAPPDATA%\com.yehan.launcher` **改名备份**（不要删除）；`Invoke-Sentinel S3 { explorer.exe $lnk } -Seconds 40`；结束后退出夜函并还原目录 | 3 | exit=0；建库、WebView2 初始化期间无控制台 |
| S4 | 官服登录（到客户端登录界面） | `Invoke-Sentinel S4 { explorer.exe $lnk } -Seconds 300 -Manual`；在界面选官服档案 →「继续登录」，直到官方客户端登录界面出现 | 3 | exit=0；客户端/平台若在 `--third-party` 子树内闪窗，记 `third_party_console` 并在备注写触发条件 |
| S5 | 渠道服登录（到可达步骤） | 同 S4，选择渠道 → 对应授权页 | 每渠道 3 | 同 S4 |
| S6 | 切换账号 | 夜函已运行；`-Manual`；在档案选择器切换 A→B→A，并发起一次登录后取消 | 3 | exit=0 |
| S7 | 启动游戏 | `-Manual`；点击「启动游戏」直到游戏窗口出现 | 3 | exit=0；`dwrg.exe` 为 third_party |
| S8 | 检测游戏 | 游戏已运行/未运行各一次；`-Manual`；点击「重新检测」，选择安装位置对话框打开再取消 | 3 | exit=0；检测期间无任何子进程是控制台程序 |
| S9 | 取消 | `-Manual`；发起登录 →「取消」；等待「没有看到登录窗口？」出现后再点取消 | 3 | exit=0 |
| S10 | 断网 | 用户可执行的断网方式（拔网线/关 Wi-Fi/飞行模式，**不要**用命令行改网卡）；`-Manual`；冷启动 + 连点重试 10 次 + 恢复网络 | 3 | exit=0 |
| S11 | 安装路径错误 | `-Manual`；在设置中选择不存在/非游戏目录/含中文与空格的目录，再「重新检测」 | 3 | exit=0；错误提示为界面内文字或原生对话框 |
| S12 | 托盘恢复 | `-Manual`；关闭主窗口到托盘 → 单击/双击托盘图标恢复；等待登录中关到托盘再恢复；另做一次「重启资源管理器」（任务管理器 → Windows 资源管理器 → 重新启动）后从托盘恢复 | 3 | exit=0；托盘图标重建，原请求继续 |
| S13 | 更新包启动及重开 | 夜函（旧版）运行中；`Invoke-Sentinel S13 { explorer.exe $newSetup } -Seconds 600 -Manual`；按安装器提示完成升级，勾选/手动重新打开夜函 | 3 | exit=0；安装器、关闭旧实例、重新启动全程无控制台 |
| S14 | 异常处理 | `-Manual`；逐项：数据库文件只读/损坏（先备份）、游戏目录被移走、WebView2 运行时不可用（在测试机上用独立快照环境，勿破坏主力机）、导出诊断 | 每项 3 | exit=0；错误由界面或 Rust 原生对话框给出 |
| S15 | 退出 | 夜函运行中；`Invoke-Sentinel S15 { } -Seconds 60 -Manual`；托盘菜单「退出」 | 3 | exit=0；`process_exit` 中 `yehan.exe` 及树内进程全部结束；托盘图标消失；游戏（若在运行）保持原状 |
| S16 | 安装 | 无旧版本（干净环境/已卸载）；`Invoke-Sentinel S16 { explorer.exe $setup } -Seconds 600 -Manual`；按默认选项完成安装并「运行夜函」 | 3 | exit=0；包括 WebView2 引导安装器在内无控制台；安装器、`yehan.exe` 均 GUI |
| S17 | 卸载 | `Invoke-Sentinel S17 { explorer.exe "$(Split-Path $exe)\uninstall.exe" } -Seconds 300 -Manual`；另做一次「设置 → 应用 → 夜函 → 卸载」入口 | 3 | exit=0；NSIS 会把卸载器复制为 `%TEMP%\~nsu*.tmp\Au_.exe` 再运行，已由 `--watch Au_.exe` 覆盖；从「设置」入口卸载时卸载器父进程不是我们的进程，依赖 `--watch uninstall.exe`/`Au_.exe` 作为根 |

补充说明：

- 「设置 → 应用」等入口由系统进程启动安装器/卸载器，因此必须把安装器、卸载器本身作为 `--watch` 根，而不是依赖父子关系。`$Common` 已包含。
- 如录屏中看到闪烁而报告为 0：先看 `end.poll_gap_max_ms` 与 `window_gone` 计数，再按录屏时间核对 `process_start` 记录。仍无法归因的，记为「疑似」，不能标记通过。
- S4–S7 中第三方平台/游戏出现控制台：报告 `third_party_console`，不计我们的违规；但在「备注」中写「第三方黑窗：<触发条件>」，该路径不能标为端到端通过，需寻找受支持的图形入口。

## 3　结果记录

2026-12-22 用脚本驱动真实的安装包和安装好的程序，每段都用 `--strict` 记录。“违规”是夜函、安装器、卸载器及其子进程的控制台窗口或控制台程序；“树外”是记录期间别处新出现的控制台窗口。

构建一栏：A = 发布前的验收包 0.1.0（108615c），与正式发布包的差别只有更新地址、GitHub 限流时的处理和一句说明文字；B = 修复审查问题后的试构建 f0fa24c；C = 更早的试构建。

公开前把提交记录里的邮箱换成了匿名地址，提交号随之改变，文档已换成新号。早期截图里的提交号是旧的（a001b7bed8 即 108615c）。

| 场景 | 构建 | 做了什么 | 违规 | 树外 |
|---|---|---|---|---|
| S16 安装（默认选项，完成后自动启动） | A | 1 次；另有 B、C 构建的重复安装、升级、换回旧版各 1 次 | 0 | 0 |
| S1 双击启动（冷启动） | A | 10 次，经快捷方式，窗口出现用时 0.48–0.56 秒 | 0 | 0 |
| S2 重复打开 | A | 连续 10 次，始终同一进程 | 0 | 0 |
| S3 首次初始化（空数据目录） | B | 1 次 | 0 | 0 |
| S4 官服登录（到登录窗口） | A | 打开并取消 3 次 | 0 | 0 |
| S5 渠道登录（到登录窗口） | A | 哔哩哔哩、小米、华为、九游、联想各 1 次，哔哩哔哩另停留 6 秒 | 0 | 0 |
| S4、S7 官服完整登录并启动游戏 | A | 真实账号 3 次，其中 1 次免密；中间重开夜函 1 次 | 0 | 0 |
| S6 切换账号 | A | 与上两项一起，切换 8 次 | 0 | 0 |
| S8 检测游戏、S11 选错目录 | B | 重新检测、选错目录、清除目录、打开日志文件夹 | 0 | 0 |
| S9 取消 | A | 8 次 | 0 | 0 |
| S12 托盘恢复 | A | 收到托盘再打开 3 次 | 0 | 0 |
| S13 更新（选择安装包） | B | 1 次，含自动重开 | 0 | 0 |
| S14 异常：界面浏览器进程被结束 | A、B | A 1 次；B 另测页面进程和登录进程被结束 | 0 | 0 |
| S14 异常：数据来自新版、恢复备份 | A | 1 次 | 0 | 0 |
| S15 退出 | A | 4 次，退出后没有残留进程 | 0 | 0 |
| S17 卸载（保留数据、删除数据） | B | 各 1 次，其中一次夜函正在运行 | 0 | 0 |

渠道登录窗口的浏览器进程由系统的资源管理器代为启动，不在夜函的进程树里，所以只被“树外”一栏覆盖。S13 的自动更新（从发布页下载）走的是同一段安装代码，没有另开哨兵。

录制中有一次出现 4 条违规，都是测试脚本自己启动的 `node` 带来的隐藏控制台，换掉启动方式后重录为 0。

游戏自己每次启动约 1 秒后会运行一次 `cmd.exe`。它的控制台窗口始终不可见，约 9 毫秒后消失。这是游戏的行为，哨兵把它记作第三方，不计入违规。

### 还没有记录的场景

| 场景 | 原因 |
|---|---|
| S5 渠道登录到游戏 | 没有渠道账号，只记录到打开登录窗口 |
| S10 断网 | 没有真的断网试 |
| S12 重启资源管理器后托盘图标重建 | 没有做 |
| S14 数据库损坏、缺少 WebView2 | 只有自动测试 |
| 从 Windows「设置 → 应用」卸载 | 没有做，直接运行了 `uninstall.exe` |

### 结论

已记录的场景里，自有违规为 0。上表列出的场景没有记录，所以还不能说“全程无黑窗”，只能说“已测场景无黑窗”。

## 4　方法局限（执行者须知）

- 窗口事件为异步（out-of-context）投递：极短命窗口在处理时可能已销毁（`window_gone`，读不到类名）。5 ms 进程轮询补位：控制台窗口必然伴随控制台进程（`cmd.exe`/`conhost.exe` 等），它们通常存活远超 5 ms，会被记为 `console_process`。事件到达而轮询尚未见过该进程时，哨兵会立即补拍快照。
- 存活不足一个轮询间隔的进程仍可能漏记（以 `end.poll_gap_max_ms` 衡量实际间隔），所以必须同时录屏。
- 默认终端为 Windows Terminal 时，控制台窗口可能由树外的 `WindowsTerminal.exe` 承载：客户进程仍会触发 `console_process`，新终端窗口由 `--strict` 判违规。
- PID 复用按创建时间判断父子；同一轮询间隔内的复用只能靠映像名/父 PID 变化识别。
