# 功能对照

对照对象是 idv-login v6.3.4，依据见 [reference.md](reference.md)。登录的逐项结果见 [login-matrix.md](login-matrix.md)。

状态只有五种：已实现且实测通过、已实现但待实号验证、部分实现、外部平台限制、尚未实现。
“实测”都是 2026-12-22 在安装好的正式程序上做的，除非另有说明。注明 0.1.1、0.1.2 的是 2026-12-23 用该版本的测试版程序和模拟数据做的。“依据”里的测试文件只说明有自动测试，不代表真机结果。

## 登录

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 官服登录并自动进游戏 | 有 | 已实现且实测通过 | [login-results.md](login-results.md) |
| 官服免密再次登录 | 有 | 已实现且实测通过 | [login-results.md](login-results.md) |
| 14 种渠道登录 | 有 | 已实现但待实号验证 | [login-matrix.md](login-matrix.md) |
| 渠道登录后免登录 | 有 | 已实现但待实号验证 | `crates/yehan-mpay/src/direct.rs` 内测试 |
| 登录失效后重新登录 | 有 | 已实现但待实号验证 | `direct.rs`、`courier.rs` 内测试 |
| 改用手机上的游戏扫码 | 有 | 已实现但待实号验证 | 小米已实测能切到扫码；扫码登录未测 |
| 官服用 QQ 或微信登录 | 未核实 | 外部平台限制 | 官服不支持，见 [login-results.md](login-results.md) |
| 选默认账号后开游戏即自动登录 | 有 | 尚未实现 | 夜函记住上次选择，由玩家点「继续登录」 |

## 账号

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 添加、改备注、排序 | 有 | 已实现且实测通过 | 正式程序实测：建 4 个档案、改名、调换顺序；重名和空备注被拒绝；`crates/yehan-store/tests/store.rs` |
| 移除，30 天内可恢复 | 能删除，恢复未核实 | 已实现且实测通过 | 正式程序实测：移除后可在“最近移除”恢复；`store.rs` 的 `soft_delete_restore_purge` |
| 同名账号不重复出现在“最近移除” | 未核实 | 已实现且实测通过 | 0.1.1 修复。0.1.0 上复现：反复删除再添加同名账号，旧记录一直留着且无法恢复；修复后实测不再出现；`store.rs` 的 `an_account_added_again_is_not_offered_for_restoring` |
| “最近移除”默认折叠、账号置顶 | 未核实 | 已实现且实测通过 | 0.1.1 实测；`tests/ui/manage.spec.tsx` |
| 自己选头像 | 未核实 | 已实现且实测通过 | 0.1.1 实测：添加和编辑时选图、裁剪、保存、重开后保留；坏文件被拒绝；`tests/ui/avatar.spec.tsx` |
| 每个账号的背景图 | 未核实 | 已实现且实测通过 | 0.1.1 实测：选图、更换、移除、重开后保留。0.1.2 实测：主页账号框显示当前账号的背景图，切换账号时跟着换；`tests/ui/manage.spec.tsx`、`store.rs` 的 `background_pictures` |
| 记住上次选择 | 有 | 已实现且实测通过 | 正式程序实测：退出重开后仍选中同一账号；`store.rs`、`tests/ui/app.spec.tsx` |
| 每个档案单独保存登录 | 有 | 已实现但待实号验证 | `src-tauri/src/entry.rs` |
| 清除保存的登录 | 能删除账号 | 已实现但待实号验证 | `entry.rs` 内测试；清除后重新要求登录要用真实账号确认 |
| 搜索账号和渠道 | 未核实 | 已实现且实测通过 | 界面实测（中文、拼音、无结果）；`crates/yehan-core/tests/search.rs`、`tests/ui/search.spec.tsx` |
| 云同步 | 有 | 尚未实现 | 有意不做，见 [reference.md](reference.md) |

## 游戏

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 自动找到游戏 | 有 | 已实现且实测通过 | 空数据首次启动实测自动找到（读安装记录）；`crates/yehan-platform/tests/install.rs` |
| 手动选择目录 | 有 | 已实现且实测通过 | 正式程序实测：取消、选错（中文加空格的空目录，被拒绝且不影响原位置）、选对各一次 |
| 直接启动游戏 | 有 | 已实现且实测通过 | [login-results.md](login-results.md) |
| 多开 | 有启动参数，效果未核实 | 已实现但待实号验证 | `crates/yehan-core/tests/flow.rs` |
| 同一账号不重复启动 | 未核实 | 已实现但待实号验证 | `flow.rs` 的 `second_click_does_not_start_twice`、`courier.rs` 内测试 |
| 判断游戏进行到哪一步 | 未核实 | 已实现且实测通过 | 官服实测；只读游戏日志；`crates/yehan-core/src/providers.rs` 的 `CAPS_OFFICIAL` |
| 重开夜函后认回游戏 | 未核实 | 已实现但待实号验证 | `flow.rs`、`courier.rs` 内测试 |
| 下载、更新、修复游戏 | 有 | 尚未实现 | 有意不做，由官方程序负责 |
| 其他网易游戏 | 有 | 尚未实现 | 有意不做 |

## 界面与窗口

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 关闭时退出或收到托盘 | 关窗即隐藏，未见托盘 | 已实现且实测通过 | 正式程序实测：收到托盘后从图标恢复；选“退出”时进程全部结束 |
| 进入游戏后收到托盘 | 未核实 | 已实现但待实号验证 | `src-tauri/src/runtime.rs` |
| 只开一个夜函窗口 | 未核实 | 已实现且实测通过 | 连续重复打开 10 次，始终同一进程、一个窗口 |
| 账号需要处理时任务栏闪烁 | 未核实 | 已实现且实测通过 | 夜函在托盘、登录进程被强行结束时实测：以最小化方式回到任务栏，不抢焦点；游戏内登出时的提醒待实号验证 |
| 浅色模式 | 未核实 | 已实现且实测通过 | 0.1.1 实测：切换立即生效，重开后保留。渠道登录窗口用联想的表单看过深浅两种外观，没有登录；`tests/ui/app.spec.tsx` |
| 减少动画 | 未核实 | 已实现且实测通过 | 正式程序实测：主视觉静止显示，设置重开后保留 |
| 界面进程崩溃后恢复 | 未核实 | 已实现且实测通过 | 分别结束页面进程和浏览器进程，窗口自动恢复，主程序不受影响 |
| 100 % 以上缩放 | 未核实 | 部分实现 | 界面按比例缩放，在预览里看过 125 %、150 %、200 %；没有在真实的 Windows 高缩放下测过，登录窗口也没有 |
| 全程无命令行窗口 | 无，启动经批处理 | 部分实现 | 已测的场景全部为 0，包括实号登录进游戏；断网等还没有录制，见 [windows.md](windows.md) |

## 数据与诊断

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 备份与恢复 | 未核实 | 已实现且实测通过 | 正式程序实测：备份、改动、恢复后账号、设置和选择都回到备份时；路径穿越被拒绝；`crates/yehan-store/tests/store.rs` |
| 数据来自新版时只读 | 未核实 | 已实现且实测通过 | 正式程序实测：把数据标成更新的版本后只读并提示，在界面里恢复备份后恢复正常，重开仍正常；存储层测试 |
| 日志脱敏 | 未核实 | 已实现且实测通过 | 正式程序的日志和诊断包里查不到账号备注、Windows 用户名、票据；`crates/yehan-diag/tests/redact.rs` |
| 导出诊断包 | 能导出日志 | 已实现且实测通过 | 正式程序实测：内容为 `report.json` 和日志，查不到账号备注和用户名；`crates/yehan-diag/tests/export.rs` |
| 启动前检查网络 | 未核实 | 部分实现 | 联网时实测通过；断网只有自动测试，没有真的断网试过；`crates/yehan-platform/tests/misc.rs` |
| 遥测 | 有 | 尚未实现 | 有意不做 |

## 安装与更新

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 安装包安装 | 有 | 已实现且实测通过 | 安装实测；`src-tauri/tauri.conf.json` |
| 重复安装同一版本 | 未核实 | 已实现且实测通过 | 默认“重新安装（保留账号和设置）” |
| 取消安装 | 未核实 | 已实现且实测通过 | 取消安装实测 |
| 用安装向导升级 | 未核实 | 已实现且实测通过 | 0.0.9 → 0.1.0 实测 |
| 自动检查更新、一键更新 | 有联网更新提示 | 已实现且实测通过 | 用版本号改成 0.0.9 的试验程序对真实发布页各更新一次：Gitee 10.8 秒；Gitee 不可用时改从 GitHub 更新，也成功；`src-tauri/src/update.rs` 内测试 |
| 自己选择安装包更新 | 未核实 | 已实现且实测通过 | 实测 0.1.0 → 0.1.1：约 4 秒后新版自己打开，更新前自动备份；免安装 EXE 被拒绝；有账号正在登录时被拒绝 |
| 换回旧版本 | 未核实 | 已实现且实测通过 | 实测 0.1.1 → 0.1.0：默认“直接覆盖安装”，档案保留 |
| 卸载，可选保留数据 | 未核实 | 已实现且实测通过 | 实测两种：保留数据、勾选“同时删除本机数据”；程序、快捷方式、注册表项都清干净，夜函运行时会先询问并关闭它 |
| 热更新（运行中换代码） | 有 | 尚未实现 | 有意不做 |
| 代码签名 | 未核实 | 尚未实现 | 见 [known-issues.md](known-issues.md) |

## 截图

正式程序 0.1.0，1120×700，100 % 缩放。账号都是测试用的假档案。

| 画面 | 文件 |
|---|---|
| 首页 | [home.jpg](screens/home.jpg) |
| 切换账号、管理账号、添加账号 | [switch-account.jpg](screens/switch-account.jpg)、[manage-accounts.jpg](screens/manage-accounts.jpg)、[add-account.jpg](screens/add-account.jpg) |
| 渠道服、等待登录、设置 | [channel.jpg](screens/channel.jpg)、[signing-in.jpg](screens/signing-in.jpg)、[settings.jpg](screens/settings.jpg) |
| 渠道登录窗口：网页、表单 | [login-bilibili.jpg](screens/login-bilibili.jpg)、[login-lenovo.jpg](screens/login-lenovo.jpg) |
| 发烧平台占用、数据只读、有新版本 | [platform-running.jpg](screens/platform-running.jpg)、[read-only-data.jpg](screens/read-only-data.jpg)、[new-version.jpg](screens/new-version.jpg) |
