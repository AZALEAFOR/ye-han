# 功能对照

对照对象是 idv-login v6.3.4，依据见 [reference.md](reference.md)。登录的逐项结果见 [login-matrix.md](login-matrix.md)。

状态只有五种：已实现且实测通过、已实现但待实号验证、部分实现、外部平台限制、尚未实现。
代码已写好、但还没有实测记录的，状态格写 `待填：<要测什么>`。
“依据”里的测试文件只说明有自动测试，不代表真机结果。

## 登录

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 官服登录并自动进游戏 | 有 | 已实现且实测通过 | [login-results.md](login-results.md) |
| 官服免密再次登录 | 有 | 已实现但待实号验证 | `crates/yehan-mpay/src/signin.rs` |
| 14 种渠道登录 | 有 | 已实现但待实号验证 | [login-matrix.md](login-matrix.md) |
| 渠道登录后免登录 | 有 | 已实现但待实号验证 | `crates/yehan-mpay/src/direct.rs` 内测试 |
| 登录失效后重新登录 | 有 | 已实现但待实号验证 | `direct.rs`、`courier.rs` 内测试 |
| 改用手机上的游戏扫码 | 有 | 已实现但待实号验证 | 小米已实测能切到扫码；扫码登录未测 |
| 官服用 QQ 或微信登录 | 未核实 | 外部平台限制 | 官服不支持，见 [login-results.md](login-results.md) |
| 选默认账号后开游戏即自动登录 | 有 | 尚未实现 | 夜函记住上次选择，由玩家点「继续登录」 |

## 账号

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 添加、改备注、排序 | 有 | 待填：在正式程序里操作一遍 | `crates/yehan-store/tests/store.rs` |
| 移除，30 天内可恢复 | 能删除，恢复未核实 | 待填：移除后恢复 | `store.rs` 的 `soft_delete_restore_purge` |
| 记住上次选择 | 有 | 待填：重开后选择还在 | `store.rs`、`tests/ui/app.spec.tsx` |
| 每个档案单独保存登录 | 有 | 已实现但待实号验证 | `src-tauri/src/entry.rs` |
| 清除保存的登录 | 能删除账号 | 待填：清除后重新要求登录 | `entry.rs` 内测试 |
| 搜索账号和渠道 | 未核实 | 待填：在正式程序里搜索 | `crates/yehan-core/tests/search.rs`、`tests/ui/search.spec.tsx` |
| 云同步 | 有 | 尚未实现 | 有意不做，见 [reference.md](reference.md) |

## 游戏

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 自动找到游戏 | 有 | 待填：清空设置后自动找到 | `crates/yehan-platform/tests/install.rs` |
| 手动选择目录 | 有 | 待填：选对和选错各一次 | `install.rs`、`tests/ui/app.spec.tsx` |
| 直接启动游戏 | 有 | 已实现且实测通过 | [login-results.md](login-results.md) |
| 多开 | 有启动参数，效果未核实 | 已实现但待实号验证 | `crates/yehan-core/tests/flow.rs` |
| 同一账号不重复启动 | 未核实 | 待填：连点和重复进入 | `flow.rs` 的 `second_click_does_not_start_twice` |
| 判断游戏进行到哪一步 | 未核实 | 已实现且实测通过 | 官服实测；只读游戏日志；`crates/yehan-core/src/providers.rs` 的 `CAPS_OFFICIAL` |
| 重开夜函后认回游戏 | 未核实 | 已实现但待实号验证 | `flow.rs`、`courier.rs` 内测试 |
| 下载、更新、修复游戏 | 有 | 尚未实现 | 有意不做，由官方程序负责 |
| 其他网易游戏 | 有 | 尚未实现 | 有意不做 |

## 界面与窗口

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 关闭时退出或收到托盘 | 关窗即隐藏，未见托盘 | 待填：两种方式和托盘恢复 | `src-tauri/src/desktop.rs` |
| 进入游戏后收到托盘 | 未核实 | 待填：打开开关后进游戏 | `src-tauri/src/runtime.rs` |
| 只开一个夜函窗口 | 未核实 | 待填：重复双击图标 | `desktop.rs` |
| 账号需要处理时任务栏闪烁 | 未核实 | 待填：游戏内登出时观察 | `desktop.rs` 的 `call_attention` |
| 减少动画 | 未核实 | 待填：三种选项 | `src/ui/SettingsSheet.tsx` |
| 100 % 以上缩放 | 未核实 | 待填：125 %、150 %、200 %，含登录窗口 | `docs/qa/screens/` 只有早期主界面图 |
| 全程无命令行窗口 | 无，启动经批处理 | 待填：按 [windows.md](windows.md) 记录 | `tools/window-sentinel` |

## 数据与诊断

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 备份与恢复 | 未核实 | 待填：备份、改动、恢复 | `crates/yehan-store/tests/store.rs` |
| 数据来自新版时只读 | 未核实 | 部分实现 | 存储层能恢复旧备份，界面在只读时禁用「恢复」，见 [known-issues.md](known-issues.md) |
| 日志脱敏 | 未核实 | 待填：检查一次真实登录后的日志 | `crates/yehan-diag/tests/redact.rs` |
| 导出诊断包 | 能导出日志 | 待填：导出并检查内容 | `crates/yehan-diag/tests/export.rs` |
| 启动前检查网络 | 未核实 | 待填：断网后点登录 | `crates/yehan-platform/tests/misc.rs` |
| 遥测 | 有 | 尚未实现 | 有意不做 |

## 安装与更新

| 功能 | idv-login | 状态 | 依据 |
|---|---|---|---|
| 安装包安装 | 有 | 已实现且实测通过 | 安装实测；`src-tauri/tauri.conf.json` |
| 取消安装 | 未核实 | 已实现且实测通过 | 取消安装实测 |
| 用安装向导升级 | 未核实 | 已实现且实测通过 | 0.0.9 → 0.1.0 实测 |
| 在夜函里安装更新包 | 有联网更新提示 | 待填：从「设置 → 更新」升级一次 | `src-tauri/src/commands.rs` 的 `install_update_package` |
| 换回旧版本 | 未核实 | 待填：装回旧版，检查档案 | [RELEASE.md](../RELEASE.md) 第 4 节 |
| 卸载，可选保留数据 | 未核实 | 待填：保留和删除各一次 | `src-tauri/installer/SimpChinese.nsh` |
| 联网检查更新、热更新 | 有 | 尚未实现 | 有意不做 |
| 代码签名 | 未核实 | 尚未实现 | 见 [known-issues.md](known-issues.md) |
