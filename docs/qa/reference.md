# 原版功能对照矩阵（idv-login v6.3.4-stable）

**A01 · 2026-12-22 · 只读研究，未运行上游任何脚本**

- 对照基线：[KKeygen/idv-login @ ac3c3c9](https://github.com/KKeygen/idv-login/tree/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2)（tag `v6.3.4-stable`），[发布说明](https://github.com/KKeygen/idv-login/releases/tag/v6.3.4-stable)，仓库内 [`ext/v6.3.4-stable-CHANGELOG`](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/ext/v6.3.4-stable-CHANGELOG)。
- 链接约定：下文 `S/` = `https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/`。表内链接均为完整地址。
- 判定：**采用**（夜函按同样体验实现，技术上合规）/ **以官方路径替代**（目标保留，但改走官方客户端或平台）/ **不采用**（附理由）。
- 夜函硬约束：不改 hosts、不装证书、不做代理/MITM、不模拟手机端或调用未公开接口、不读取/复制凭据或会话缓存、不绕过平台认证。

## 0. 一句话结论

原版的「登录」不是在帮用户操作官方客户端，而是**替代**官方客户端与手机端之间的扫码确认：它给本机签发根证书、把游戏流量导入本地 mitmproxy，改写网易 MPay 登录接口的响应；对渠道服，它在电脑上用内嵌浏览器、短信或私有协议拿到渠道 SDK 会话，再**伪装成安卓渠道 SDK**（`platform: "ad"`、伪造设备 `udid`/`sdklog`、Dalvik UA）向 `mgbsdk.matrix.netease.com/{game}/sdk/uni_sauth` 换取网易凭据，最后**冒充手机端**调用 `mpay/api/qrcode/scan` 与 `qrcode/confirm_login` 完成 PC 端二维码。新版还会冒充发烧平台（自带 `mpay.dll`、WM_COPYDATA IPC）并改写 `%APPDATA%\Netease\Mpay\*-mpay.db`。上述核心路径全部触犯夜函硬约束，夜函只能保留其**外围体验**（档案、记忆、启动、阶段提示、恢复引导）。

| 证据 | 位置 |
|---|---|
| 伪造安卓 SDK 登录包 | [S/channelHandler/channelUtils.py#L36-L60](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/channelUtils.py#L36-L60)（`fakeData`、`"platform": "ad"`、随机 `client_login_sn`） |
| 带签名提交 uni_sauth（密钥取自云配置 `log_key`，UA 伪装 Dalvik） | [S/channelHandler/channelUtils.py#L63-L78](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/channelUtils.py#L63-L78) |
| 冒充手机扫码 `qrcode/scan` | [S/channelmgr.py#L1387-L1428](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L1387-L1428) |
| 冒充手机确认 `qrcode/confirm_login` | [S/channelmgr.py#L1289-L1310](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L1289-L1310) |
| README 自述「涉及模拟手机端SDK的行为」 | [README.md#L83-L90](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/README.md#L83-L90) |

## 1. 功能对照矩阵

### 1.1 登录与账号

| # | 功能 | 原版模块 | 用户流程 | 技术实现 | 依赖的禁止手段 | 夜函判定 |
|---|---|---|---|---|---|---|
| 1 | 官服首次登录 | `mitm_addon.py`、`channelmgr.import_from_scan` | 开工具→开游戏→用官方手机端扫 PC 二维码；工具旁路记录 | 拦截 `/mpay/api/users/login/qrcode/exchange_token` 响应，把网易账号 `id/token` 存为「扫码记录」以便下次免扫码 [S/mitm_addon.py#L833-L861](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L833-L861)、[S/channelmgr.py#L693](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L693) | MITM、根证书、复制会话凭据 | **以官方路径替代**：经 `fevergames://mygame/?gameId=73` 拉起，用户在客户端内扫码/登录，夜函只做阶段提示与用户确认 |
| 2 | 渠道服首次登录（「手动登录」） | `channelHandler/*ChannelHandler.py`、`*Login/*` | 在工具的「渠道服账号管理」页选渠道→工具弹出渠道登录窗/短信框→登录后保存 | 用渠道**手游 SDK** 的 client_id 走网页 OAuth、二维码、短信或私有协议拿会话→`buildSAUTH`+`postSignedData`→`simulate_scan`/`simulate_confirm` 完成 PC 二维码。见 [渠道适用性](channel-applicability.md) | 模拟手机端、未公开接口、MITM、保存凭据 | **不采用**。替代：引导用户用对应渠道版手机客户端扫 PC 端二维码 |
| 3 | 记住上次选择 / 默认账号自动登录 | `local_handler._set_default`、`mitm_addon._modify_create_login_response` | 账号设为默认后，开游戏延时 N 秒自动登录 | `genv["auto-{game}"]` 存默认 uuid [S/local_handler.py#L638-L653](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/local_handler.py#L638-L653)；PC 端一出二维码即后台 `simulate_scan` [S/mitm_addon.py#L680-L705](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L680-L705)；延时设置 [S/local_handler.py#L1609](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/local_handler.py#L1609) | 模拟扫码、MITM | **记住选择：采用**（仅本地档案 ID）。**自动登录：不采用**；重开只恢复选择，不自动重放（ARCHITECTURE §3 不变量 7） |
| 4 | 再次登录免扫码 | `channelmgr.channel.cached_unisdk/request_unisdk`、`channel_cache.py` | 选账号即进游戏 | 缓存并复用 SAUTH 包，到期前直接确认二维码 [S/channelmgr.py#L337-L420](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L337-L420) | 保存并重放凭据、模拟扫码 | **以官方路径替代**：只依赖官方客户端**自身**保留的登录状态（能力标 `unverified`），夜函不读不存 |
| 5 | 游戏内账号切换 | `mpay_db_sync.py`、`mpay_wasm.py`、`resources/idv-db.wasm`、`fever_bridge.py` | 在游戏登录框的历史账号下拉里直接切到工具保存的渠道号 | 把渠道凭据写进 `%APPDATA%\Netease\Mpay\*-g-{game}-64-mpay.db`，用磁盘序列号/MachineGuid 复刻 MPay 的令牌变换 [S/mpay_db_sync.py#L27-L60](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mpay_db_sync.py#L27-L60)、[#L129-L148](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mpay_db_sync.py#L129-L148)；启动前刷新 [#L463](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mpay_db_sync.py#L463) | 读写凭据库、逆向私有格式 | **不采用**。替代：切号=用户在客户端内退出并重新扫码/选择，夜函显示「请在客户端选择账号」 |
| 6 | 登录失效恢复 | `channelmgr.expire_unisdk`、`channel_relogin.py` | 失效后标红，可一键打开该渠道登录页重登 | 标记过期并重开渠道网页登录 [S/channel_relogin.py#L27](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channel_relogin.py#L27)；CHANGELOG L14 | 同 #2 | **以官方路径替代**：`report_expired` → `Expired`「登录已过期，请在客户端重新确认」→ 用户重新扫码 |
| 7 | 账号列表 / 改名(备注) / 删除 / 排序 | `local_handler` `/list` `/rename` `/del`，`account_list_policy.py` | 管理页列表、改名、删除；按最近登录排序 | 路由表 [S/local_handler.py#L112-L127](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/local_handler.py#L112-L127)；排序 `-last_login_time` [S/account_list_policy.py#L196-L261](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/account_list_policy.py#L196-L261) | 记录本身含凭据（`credential_fields` [S/channelmgr.py#L49-L58](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L49-L58)） | **采用**，但档案只存本地 ID、备注、提供方、顺序、最近选择时间；删除只删本机备注 |
| 8 | 扫码记录开关 / 二维码水印 | `local_handler._scan_record_setting`、`riskWmUtils.py` | 默认开启「扫码即记录账号」，二维码图上加提示水印 | 改写 `qrcode/image` 与 `create_login` 响应文案 [S/mitm_addon.py#L624-L633](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L624-L633)、[#L716-L723](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L719-L723) | MITM、改写官方响应 | **不采用** |
| 9 | 渠道账号云同步 | `cloudSync.py`、`/cloud-sync/*` | 设主密钥后把账号同步到云端 | Argon2 派生 + AES-SIV 加密后存到第三方便签服务 `api-webnote.txttool.cn` [S/cloudSync.py#L20-L60](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/cloudSync.py#L20-L60) | 外发凭据到第三方 | **不采用** |
| 10 | 登录方式注入 / 客户端配置篡改 | `mitm_addon._modify_login_methods_response/_modify_pc_config_response` | 登录框出现「手机账号 / 网易邮箱」等入口，README 称可「绕过注册时间限制」 | 改 `login_methods`、`pc_config`（`force_related_login`、`cv_review_status` 等）[S/mitm_addon.py#L40-L88](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L40-L88)、[#L591-L645](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L591-L645)；[README.md#L33](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/README.md#L33) | MITM、绕过平台限制 | **不采用** |

### 1.2 网络底座（全部为禁止手段）

| 功能 | 原版模块 | 技术实现 | 夜函判定 |
|---|---|---|---|
| 根证书 | `certmgr.py`、`main.generate_certificates_if_needed` | 自签 CA，`certutil -addstore Root` 导入系统根证书 [S/certmgr.py#L136-L180](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/certmgr.py#L136-L180)、[S/main.py#L989-L1055](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/main.py#L989-L1055)；拦截域名 `service.mkey.163.com`、`sdk-os.mpsdk.easebar.com`、`mgbsdk.matrix.netease.com` [S/main.py#L398-L403](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/main.py#L398-L403) | **不采用** |
| MITM 代理 | `mitm_proxy.py`、`mitm_addon.py`、`proxy_env.py` | 默认 regular 模式：给游戏子进程注入 `HTTP(S)_PROXY=127.0.0.1:10717`；compat 模式：443 反向代理 [S/mitm_proxy.py#L763-L800](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_proxy.py#L763-L800)、[#L1031-L1050](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_proxy.py#L1031-L1050) | **不采用** |
| DNS 劫持 | `mitm_proxy.LocalDnsServer/DnsPolicyManager` | 本地 53 端口 DNS + Windows NRPT 规则把目标域名指向 127.0.0.1 [S/mitm_proxy.py#L399-L760](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_proxy.py#L399-L760) | **不采用** |
| hosts | `hostmgr.py`、`python_hosts/` | 旧版写 hosts 劫持；v6.3.4 首启时删除旧记录，必要时删除重建 hosts 并改 ACL [S/hostmgr.py#L30-L102](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/hostmgr.py#L30-L102)、[S/main.py#L555-L563](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/main.py#L555-L563)；README 教用户「删除 hosts 解除劫持」[README.md#L67-L68](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/README.md#L67-L68) | **不采用**；夜函也不「修复」用户 hosts |
| 冒充发烧平台 | `fever_bridge.py`、`fever_ipc.py`、`fever_skin.py`、`fever_assets.py`、`assets/mpay.dll` | 自载网易 `mpay.dll`（`a50_sdk_cn`）弹登录窗；实现与平台兼容的 XOR 混淆 WM_COPYDATA 主机，按窗口类 `LHMW_FG_clientFGp{game}_i{n}` 把 ticket 交给游戏 [S/fever_bridge.py#L39-L60](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_bridge.py#L39-L60)、[#L1033-L1060](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_bridge.py#L1033-L1060)、[S/fever_ipc.py#L1-L60](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_ipc.py#L1-L60)、[#L261](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_ipc.py#L261) | **不采用**（私有 IPC、再分发网易二进制、绕过平台）。窗口类名规律可作**只读**进程/窗口识别的参考，需本机另行核实 |

### 1.3 游戏、窗口、设置与运维

| # | 功能 | 原版模块 | 技术实现 | 夜函判定 |
|---|---|---|---|---|
| 11 | 游戏检测 / 导入 | `gamemgr.list_fever_games`、`game_import.py` | 读 `HKCU\Software\FeverGames\FeverGamesInstaller\game\*` 的 `LastInstallPath`、`StartupPath` [S/gamemgr.py#L2396-L2420](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/gamemgr.py#L2396-L2420) | **采用（只读）**，作为第二线索；以「本机观察」中的协议、卸载项和签名校验为主。该注册表键本机尚未核实 |
| 12 | 启动游戏 | `gamemgr.Game.start` | 直接 `Popen`/`ShellExecuteExW` 启动 exe，注入代理环境与 `--start_from_launcher=1 --is_multi_start` [S/gamemgr.py#L886-L1036](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/gamemgr.py#L886-L1036)；参数见 `assets/cloudRes.json` [#L3652-L3662](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L3652-L3662) | **以官方路径替代**：`ShellExecuteExW("fevergames://mygame/?gameId=73")`。不仿造平台启动参数（推测：伪造 `--start_from_launcher` 属绕过平台） |
| 13 | 下载 / 安装 / 更新 / 修复游戏 | `download_binary.py`（aria2c）、`install_actions.py`、`/launcher-install` `/launcher-update` | 自行拉取分发包（`download_distributions: [73, 134]`）| **以官方路径替代**：交给发烧平台 |
| 14 | 窗口 / 托盘 | `fever_uimgr.py`、`native_uimgr.py`、`web_uimgr.py`、`inno/idv-login.iss` | Qt+WebView2 窗口，关窗即隐藏不退出 [S/fever_uimgr.py#L468-L494](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_uimgr.py#L468-L494)；控制台被最小化；启动经 BAT、快捷方式要求管理员 [inno/idv-login.iss#L50-L72](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/inno/idv-login.iss#L50-L72)；源码未见托盘实现（全文无 `QSystemTrayIcon`/`Shell_NotifyIcon`） | **以夜函自身设计替代**：GUI 子系统、单实例、关闭行为可选、托盘「打开/退出」、普通用户运行 |
| 15 | 设置 | `local_handler` 路由 | 自动关闭、游戏自启、登录延时、代理模式、扫码记录、调试模式、创建游戏快捷方式 [S/local_handler.py#L127-L170](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/local_handler.py#L127-L170) | **部分采用**：安装位置、关闭行为、外观、启动方式。**不采用**：代理模式、扫码记录、登录延时 |
| 16 | 诊断 / 日志 | `logutil.py`、`debugmgr.py`、`console_capture.py`、`crash_recording.py`、`/export-logs`、`/diagnostics/terminal` | 日志导出并打开目录 [S/local_handler.py#L2056](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/local_handler.py#L2056)；诊断终端 | **采用**：脱敏日志、用户触发导出。**不采用**：终端窗口 |
| 17 | 遥测 | `telemetry.py`、`logutil.py` | Sentry 信封发往 `idv-telemetry.keygen.eu.org`，仅调试模式开启时上报日志记录 [S/telemetry.py#L17-L18](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/telemetry.py#L17-L18)、[#L52-L66](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/telemetry.py#L52-L66) | **不采用**（首版无联网上报） |
| 18 | 工具更新 | `cloudRes.py`、`updater_dialog.py`、`update_version.py` | 云配置携带版本、更新日志、下载地址，弹窗提示 | **以官方路径替代**：有版本号的本地安装包升级/回退（plan §1 范围边界） |
| 19 | 热更新 | `hotfixmgr.py` | 从自建 Gitea、Gitee、jsDelivr、GitHub 及多个 gh 代理下载 `.py` 源码，用 MetaPathFinder 覆盖已装模块 [S/hotfixmgr.py#L42-L50](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/hotfixmgr.py#L42-L50)、[#L357-L368](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/hotfixmgr.py#L357-L368) | **不采用**（远程代码执行） |
| 20 | 云端 UI / 云配置 | `local_handler._serve_index`、`cloudRes.py`、`cloud_signature.py` | 首页优先加载云端 HTML（`login_base64_page`）[S/local_handler.py#L2046-L2054](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/local_handler.py#L2046-L2054)；渠道参数、签名密钥均来自签名云配置 | **不采用**：界面随包发布；无远程配置 |
| 21 | 多游戏 | `gamecatalog.py`、`assets/cloudRes.json` | 动态游戏目录，`data` 共 193 条渠道配置覆盖多款网易游戏 | **不采用**（仅第五人格） |
| 22 | WebView2 运行库安装 | `webview2_setup.py` | 内嵌 PowerShell 脚本静默安装 [S/webview2_setup.py#L142](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/webview2_setup.py#L142) | **以安装器/原生对话框替代**（禁止 PowerShell） |
| 23 | 自定义协议 `idvlogin://` | `uri_scheme.py`、`uimgr.register_url_scheme` | 二维码下方图标跳转到工具账号页 | **不采用**（首版） |
| 24 | 快捷方式 | `/create-game-shortcut`、安装器 | 安装器建两个要求管理员的 BAT 快捷方式 | **采用（改造）**：只建直指夜函 EXE 的快捷方式，不碰旧 `第五人格(IDV-LOGIN).lnk` |

## 2. 原版用户流程（关键路径，摘自上游教程）

| 步骤 | 原版 | 夜函 |
|---|---|---|
| 准备 | 以管理员运行工具（黑窗），保持开启 | 双击 GUI EXE，普通用户 |
| 进登录页 | 开游戏，**不要扫码**，点二维码下方图标进账号管理页 [渠道服手动登录教程#L6-L24](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/docs/%E6%B8%A0%E9%81%93%E6%9C%8D%E6%89%8B%E5%8A%A8%E7%99%BB%E5%BD%95%E6%95%99%E7%A8%8B.md#L6-L24) | 经平台拉起客户端，提示「请在客户端确认登录」 |
| 首次登录 | 在工具里「手动登录」渠道账号（网页/短信/密码） | 用户用对应渠道版手机客户端扫 PC 端二维码 |
| 再次登录 | 管理页点账号即登录 | 若客户端仍保留登录则直接进入，否则重新扫码；夜函不承诺免扫码 |
| 结果 | 工具代为确认 | 用户点「我已进入游戏」，标注「由你确认」 |

## 3. 本机观察

以下均引自 **本机只读核查 2026-12-22**（lead 执行），A01 未重复访问。

| 对象 | 观察结果 | 对夜函的含义 |
|---|---|---|
| 官方入口 | 桌面与开始菜单 `第五人格.url` → `fevergames://mygame/?gameId=73` | 首选启动方式；`73` 与上游 `download_distributions: [73, 134]` 一致（[cloudRes.json#L3652-L3657](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L3652-L3657)）；`134` 含义未知（推测为另一分发版本） |
| 协议处理 | `HKCR\fevergames\shell\open\command` → `"D:\Games\FeverGames\FeverGamesLauncher.exe" "%1"`，网易签名有效 | 启动前校验签名；路径不写死 |
| 游戏本体 | `D:\FeverApps\dwrg2\dwrg.exe` 网易签名有效，无版本资源 | 版本只能另取（如平台或日志），不能读 PE 版本 |
| 游戏日志 | 每次运行写 `D:\FeverApps\dwrg2\log.txt`，标记：`[NeoXWindow::Initialize]`、`hotfix_mgr`、`[patch_main] set_state: N, state_des: X`、`[init_unisdk] result=success`、`Call script game.on_exit()` | 只读用于阶段：窗口初始化→更新资源→SDK 就绪（可登录）→退出。`init_unisdk` 成功**不等于**已登录 |
| 卸载项 | 「Fever Games 73」，DisplayName `第五人格`，InstallLocation 为空，卸载走 `fevergames://uninstall/?gameId=73` | 安装位置不能从卸载项获得，需其他线索或用户选择 |
| 原版安装 | `D:\Games\IDV`：`点我启动工具.bat` → python-embed + `.pyc`；模块含 hostmgr、certmgr、mitm_proxy、mitm_addon、fever_bridge、fever_ipc、mpay_db_sync | 与上游源码一致，确认本机原版走 MITM + 冒充平台路线；夜函不执行、不导入其数据 |
| 旧快捷方式 | `第五人格(IDV-LOGIN).lnk` 指向不存在的 `D:\Games\IDVlogin` | 识别为失效，不修复、不删除 |

## 4. 给 lead 的提示

1. 上游没有任何「合规的 PC 端渠道服登录」实现可借鉴；所有渠道能力都建立在 #2/#4/#5 的禁止手段上。夜函的渠道服适配只能是「选择 + 拉起 + 渠道专属扫码步骤 + 用户确认」。
2. 游戏日志 `[init_unisdk] result=success` 只适合映射为「已可登录」，不能映射成 `Confirmed`。
3. 若将来想做「检测游戏窗口」，上游 `LHMW_FG_clientFGp{game}_i{n}` 窗口类名可作为线索（[S/fever_ipc.py#L34-L36](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_ipc.py#L35-L37)），但须本机只读核实，且不得向该窗口发送消息。
4. 上游内置云配置 `assets/cloudRes.json` 版本字段为 `v6.3.3-beta`，运行时会拉取更新的签名云配置，内置快照可能与用户机器上实际使用的不同。
