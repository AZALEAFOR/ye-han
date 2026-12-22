# 夜函 · 工程架构与接口约定

> 本文是所有开发者（含子代理）的共同约定。方案原文见 `docs/superpowers/plans/`，本文不替代它们，只把方案落成可执行的模块边界与接口。

## 1. 模块与所有权

```text
Cargo.toml                    workspace（lead）
crates/yehan-core/            纯逻辑，无 I/O
  src/contract.rs             共享数据契约（lead，只增不改，需同步 src/bridge/types.ts）
  src/flow.rs                 登录工作流状态机（A04）
  src/providers.rs            官服 + 14 个渠道目录、能力与证据（A04，证据来自 A01）
  src/search.rs               渠道/档案搜索（A04）
  src/clientlog.rs            游戏自身 log.txt 的阶段识别（A04）
crates/yehan-store/           SQLite 档案、设置、迁移、备份（A05）
crates/yehan-diag/            脱敏日志、轮换、诊断导出（A05）
crates/yehan-platform/        Windows 层：安装识别、签名、启动、进程监视、聚焦、网络探测、WebView2（A02）
src-tauri/
  src/main.rs                 GUI 子系统入口（lead）
  src/lib.rs                  组装（lead）
  src/desktop.rs              单实例、托盘、窗口、关闭行为、WebView2 预检（A02）
  src/runtime.rs              工作流驱动：执行 Effect、推送快照（lead）
  src/commands.rs             Tauri 命令层（lead）
  tauri.conf.json, capabilities/  （A02）
src/                          React 界面（A03）
  bridge/types.ts, bridge/api.ts  （lead）
  dev/mockBackend.ts          仅开发模式的界面预览数据源（A03；生产包不可达）
tests/ui/                     前端测试（A03/A06）
tools/                        验收工具，如无黑窗监视器（A06）
docs/qa/                      验收记录（A01/A06）
```

**写入纪律**：每个代理只写自己的目录。需要改别人的文件时，在最终报告里写明需求，由 lead 统一修改。`contract.rs` 与 `bridge/*` 只由 lead 修改。

## 2. 登录的真实含义（必须统一口径）

本项目只走受支持的官方流程，不修改 hosts、不安装证书、不做代理拦截、不模拟手机端扫码、不调用未公开接口、不读取或复制任何凭据与会话缓存。参考原版依赖的 `hostmgr/certmgr/mitm_proxy` 路线全部不采用。

| 提供方 | Windows 上的官方路径 | 夜函负责的部分 |
|---|---|---|
| 网易官服（安卓/iOS 角色） | 在 PC 客户端内用网易账号登录；客户端可能沿用其保留的登录状态 | 档案与备注、选择记忆、直接启动游戏程序、检测进程与客户端阶段、引导、取消/超时/恢复、用户确认 |
| 渠道服（14 个候选） | PC 客户端显示二维码，用对应渠道版手机客户端扫码确认 | 同上，并给出该渠道专属步骤；不能在电脑端代替扫码 |

- 「已登录」永远不由夜函自行断定。唯一的成功态 `Confirmed` 来源为 `ResultSource::User`（用户点击「我已进入游戏」），界面须标注「由你确认」。
- 游戏日志只读，仅用于阶段提示（启动中 / 更新资源 / 已可登录 / 正在退出）。不提取任何标识。
- 无法自动完成的能力，在 `ProviderInfo.capabilities` 中如实标为 `user_action / unverified / unavailable`，并在 `limitations` 写明。

## 3. 状态与工作流（A04 实现，lead 驱动）

`LoginFlow::handle(input, now) -> Vec<Effect>` 是唯一改变登录状态的入口。运行时把下列来源统一转成 `FlowInput`：界面命令、启动结果、网络探测、`GameMonitor` 事件、1 秒节拍。

不变量：
1. 同时最多一个活动请求；同一选择重复 `Begin` 不产生新的 Effect（连点十次只启动一次）。
2. `SelectionChanged` 让活动请求失效；之后带旧 `request_id` 的输入一律丢弃。
3. `GameEvent` 是全局事实，总是更新 `GameSnapshot`，只推进当前请求的阶段。
4. 游戏在运行时选择另一档案 → `GameBusy`「游戏已运行，尚未确认当前角色。」，不杀游戏、不重复启动。
5. 进程在 `EARLY_EXIT_MS` 内退出 → `Failed(ExitedEarly)`「游戏未能保持运行。」，不算登录失败。
6. `StartingGame` 超过 `STALL_AFTER_MS` 无进展 → `stalled = true`，提示「没有看到登录窗口？」，提供返回、重新检测、取消；绝不在后台重复发起。
7. 退出应用后重开只恢复选择（存储层），不恢复请求、不自动登录。

### 阶段 → 文案 → 动作

| 阶段 | message | primary | actions |
|---|---|---|---|
| Idle（就绪） | （状态行「已找到游戏」） | `continue_login`（渠道模式未选渠道时 `pick_channel`） | — |
| Idle（未找到游戏） | 没有找到第五人格，请选择安装位置。 | `choose_install` | `redetect` |
| Idle（游戏运行中，非本次请求） | 游戏运行中。 | `return_to_game` | `continue_login` |
| Preparing | 正在检查游戏与网络… | — | `cancel` |
| StartingGame | 正在启动第五人格… | — | `cancel` |
| （stalled） | 没有看到登录窗口？ | `focus_client` | `redetect`, `cancel` |
| AwaitingClient | 请在客户端确认登录。 | `focus_client` | `confirm_in_game`, `show_steps`, `report_expired`, `cancel` |
| AwaitingClient（客户端仍在更新资源） | 游戏正在更新资源… | `focus_client` | `confirm_in_game`, `show_steps`, `cancel` |
| Confirmed | 已进入游戏（由你确认）。 | `return_to_game` | `switch_account` |
| Expired | 登录已过期，请在客户端重新确认。 | `relogin` | `cancel` |
| Cancelled | 已取消登录。 | `continue_login` | `switch_account` |
| Failed(network_unavailable) | 暂时连不上服务，已保留你的选择。 | `retry` | `view_details` |
| Failed(exited_early) | 游戏未能保持运行。 | `retry` | `view_details` |
| Failed(client_closed) | 客户端已关闭，登录结果未知。 | `retry` | `cancel` |
| Failed(launch_failed) | 没能打开游戏。 | `retry` | `view_details`, `choose_install` |
| Failed(game_not_found / install_invalid) | 没有找到第五人格，请选择安装位置。 | `choose_install` | `redetect` |
| GameBusy | 游戏已运行，尚未确认当前角色。 | `show_steps` | `return_to_game`, `confirm_in_game`（你在客户端切换后自行确认） |

### 界面按钮文案（A03）

`continue_login` 继续登录（官服且无档案：使用官服登录）· `pick_channel` 选择渠道 · `choose_install` 选择安装位置 · `redetect` 重新检测 · `cancel` 取消等待/取消 · `focus_client` 返回登录窗口 · `show_steps` 登录步骤（GameBusy：查看切换步骤）· `confirm_in_game` 我已进入游戏 · `report_expired` 提示已过期（悬停说明全文） · `relogin` 重新登录 · `retry` 重试 · `switch_account` 切换账号 · `return_to_game` 返回游戏 · `view_details` 查看详情。等待中的主按钮文字为「正在打开…」，宽度不变。

## 4. Tauri 命令（lead 实现，`src/bridge/api.ts` 为准）

全部命令 `rename_all = "snake_case"`，错误统一为 `CommandError { code, message }`。界面从不传路径或可执行文件；目录、安装包、导出位置都由 Rust 打开原生对话框。事件：`yehan://state`（AppSnapshot）、`yehan://ui`（UiEffect）、`yehan://profiles`、`yehan://settings`、`yehan://visibility`（`{visible}`，隐藏到托盘或最小化时停掉动效）。

## 5. Windows 纪律（全体）

- 发布 EXE 为 GUI 子系统；任何子进程不得是控制台程序；禁止 `cmd`/`powershell`/BAT/VBS；`std::process::Command` 必须带 `CREATE_NO_WINDOW`。
- 游戏只直接启动 `dwrg.exe`（工作目录为游戏目录，不附加参数）。它的清单要求管理员权限：`CreateProcessW` 返回 740 时改用 `ShellExecuteExW`，由 Windows 自己弹出权限提示。
- 打开网址只用 `ShellExecuteExW`，走白名单。
- 只读访问游戏、平台、原版目录；不读 `*mpay*.db` 等凭据库。
- 路径一律宽字符 API；中文与空格路径必须有测试。

## 6. 数据（A05）

数据目录：`%LOCALAPPDATA%\com.yehan.launcher\`（Tauri `app_local_data_dir`；档案含本机游戏路径，不随漫游配置同步）。`yehan.db`、`backups/`、`logs/`。只存档案备注与路由元数据、设置。日志写盘前脱敏。导出诊断由用户触发，不含数据库。

## 7. 构建与检查

```powershell
$rustBin = Join-Path $env:LOCALAPPDATA 'Programs\Rust\1.100.1-x86_64-pc-windows-msvc\bin'
$env:Path = "$rustBin;$env:Path"
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm.cmd run typecheck
npm.cmd run test:ui
npm.cmd run tauri -- build
```

并行开发时每个代理使用独立的 `CARGO_TARGET_DIR`（如 `target/a04`），只测试自己的 crate：`cargo test -p yehan-core`。

## 8. 对原方案的升级

原方案是起点，不是上限。以下几处与 `docs/superpowers/plans/` 不同，以本节为准。

| 原方案 | 现在 | 原因 |
|---|---|---|
| 有发烧游戏平台时经平台启动 | 只直接启动游戏程序 | 产品负责人决定：夜函本身就是启动器。发烧平台只剩「安装记录」用于定位游戏目录（只读） |
| 960 × 600，固定像素布局 | 默认 1120 × 700，整幅构图按 `rem` 等比缩放（960 × 600 为 1 倍），最小 720 × 450 | 大窗口下原布局缩在左侧，偏离设计稿比例 |
| 首版插画静止 | WebGL 单四边形，按深度图分层：视差、雾、窗灯、火漆飘带。30 fps，失焦、隐藏、减少动画时停在静帧；无 GPU 加速时退回静态图 | 设计稿的氛围来自雾与光，静图表现不出来 |
| 小字号改黑体，宋体只收录界面字 | 全界面宋体，覆盖 GB2312 与常用繁体，按字频切片加载；只有长说明用系统黑体 | 昵称是自由文本，收录不全会掉回黑体，与设计稿不符 |
| 圆角面板、通用角花 | 内凹圆角金框（03 稿）与雕版徽章（02 稿） | 对齐已确认的设计稿 |
| 等待状态会压缩整列布局 | 主体控件不跳位，提示固定出现在主按钮下方 | 状态切换时点击目标不移动 |

界面缩放的唯一来源是 `src/styles/base.css` 中 `html` 的 `font-size`；组件尺寸用设计像素书写，经 `src/ui/scale.ts` 换算。
