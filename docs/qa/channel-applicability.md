# 官服与渠道服适用性核查

> **2026-12-22 更新**：本文是开工前的只读研究，“触犯的约束”一列依据的是最初的方案。产品负责人之后决定以功能为主、参照 idv-login 实现，夜函现在打开各渠道自己的登录页登录。现状见 [login-results.md](login-results.md) 和 [../ARCHITECTURE.md](../ARCHITECTURE.md)；本文关于各渠道是否适用第五人格的核查仍然有效。

**A01 · 2026-12-22 · 只读研究**

- 上游基线：[KKeygen/idv-login @ ac3c3c9](https://github.com/KKeygen/idv-login/tree/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2)（`v6.3.4-stable`）。下文 `S/` 指 `src/`，`C#Lx` 指 [`assets/cloudRes.json`](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json) 的行号；表内均给完整链接。
- 第五人格在上游的游戏代号是 **`h55`**，包名前缀 `com.netease.dwrg`。上游内置云配置 `data` 共 193 条渠道配置，其中 **13 条 `game_id: "h55"`**（C#L1333–L3632），另有 1 条官服扫码配置与 1 条分发配置（C#L3635–L3661）。内置快照的 `version` 为 `v6.3.3-beta`，运行时会拉取更新的签名云配置。
- 渠道 → 处理器映射：[S/channelmgr.py#L71-L116](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L71-L116)。
- 发布说明明确写「新增第五人格百度旧版、联想和果盘渠道登录支持」：[release v6.3.4-stable](https://github.com/KKeygen/idv-login/releases/tag/v6.3.4-stable)，[ext/v6.3.4-stable-CHANGELOG#L12](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/ext/v6.3.4-stable-CHANGELOG#L12)。

## 1. 关键发现

### 1.1 上游怎样登录渠道账号（所有渠道共用）

| 步骤 | 做法 | 触犯的约束 | 证据 |
|---|---|---|---|
| ① 拿渠道会话 | 在电脑上用**渠道手游 SDK 的 client_id / app_key** 打开渠道 OAuth 网页、二维码、短信或账号密码协议 | 调用未公开接口；冒用渠道为手游 SDK 签发的凭据 | 各行「技术机制」列 |
| ② 伪装安卓 SDK 换网易凭据 | `buildSAUTH`：`"platform": "ad"`、伪造 `udid`/`sdklog`；`postSignedData`：用云配置 `log_key` 做 HMAC 签名、UA 伪装 Dalvik，提交 `mgbsdk.matrix.netease.com/h55/sdk/uni_sauth` | 模拟手机端、未公开接口 | [S/channelHandler/channelUtils.py#L36-L78](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/channelUtils.py#L36-L78) |
| ③ 冒充手机扫码 | 对 PC 客户端二维码调用 `mpay/api/qrcode/scan` 和 `qrcode/confirm_login` | 模拟手机端、绕过平台认证 | [S/channelmgr.py#L1289-L1310](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L1289-L1310)、[#L1387-L1428](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L1387-L1428) |
| ④ 拿到二维码 | 根证书 + mitmproxy 截获 `qrcode/create_login` 响应 | 证书、代理/MITM | [S/mitm_addon.py#L647-L723](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L647-L723) |
| ⑤ 免扫码 / 切号 | 保存各渠道会话（`credential_fields`）并重放；写入 MPay 账号库 | 读写凭据与会话缓存 | [S/channelmgr.py#L49-L58](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L49-L58)、[S/mpay_db_sync.py#L129-L148](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mpay_db_sync.py#L129-L148) |

上游 README 自述「涉及模拟手机端SDK的行为」：[README.md#L83-L90](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/README.md#L83-L90)。**结论：14 个渠道模块没有一条可以移植；夜函只能复用「哪些渠道适用于第五人格」这一事实。**

### 1.2 Windows 上的官方路径（能证实到什么程度）

| 来源 | 内容 | 性质 |
|---|---|---|
| [第五人格官网](https://id5.163.com/) | 提供 Windows 客户端下载 `https://loadingbaycn.webapp.163.com/app/v1/download_client/windows/mkt-h55-official/url`；首页未提及 PC 登录方式、扫码或渠道服 | 官方，只能证明下载入口 |
| [官方 PC 下载页](https://adl.netease.com/d/g/id5/c/gbpc) | 仅下载跳转，无登录说明 | 官方 |
| [BWIKI · PC互通版](https://wiki.biligame.com/dwrg/PC%E4%BA%92%E9%80%9A%E7%89%88) | PC 互通版目前仅支持扫码登录；安卓、iOS、渠道客户端账号均可登录；部分渠道因未成年人防沉迷系统未对接暂不能登录；2024-03-28 应用宝更新后，已知渠道服新注册账号均可登录 | 玩家社区，非官方 |
| [BWIKI · 渠道服](https://wiki.biligame.com/dwrg/%E6%B8%A0%E9%81%93%E6%9C%8D) | 「PC客户端是不区分渠道服与官服的」；列出百度、联想、果盘等渠道；易信、魅族、金立已于 2025-02-27 停运 | 玩家社区，非官方 |
| 上游源码（间接） | 官方客户端的 MPay 响应里本来就有二维码、`qrcode_scanners`、扫码引导文字和 `qrcode_select_platform` 字段，上游只是改写它们（[S/mitm_addon.py#L591-L723](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L591-L723)）；上游 README 也写「在扫码界面以对应渠道扫码一次」（[README.md#L59-L63](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/README.md#L59-L63)） | 第三方源码，旁证 |

**未找到**网易或第五人格官方公开的「PC 端渠道服登录 / 扫码登录」说明（已查官网首页、官方下载页，并检索 163.com 相关页面）。各渠道官方也没有查到「在 Windows 上登录第五人格」的公开说明。因此下文每行的「官方路径」统一写为：**由 PC 客户端显示二维码，用户用对应渠道版《第五人格》手机客户端扫码确认**。依据是社区资料和上游旁证，**均待 M0 本机实测**。

## 2. 逐项核查

能力取值只用 `direct / user_action / unverified / unavailable`。以下「通用基线」适用于所有渠道，各行只写差异。

| 能力 | 通用基线 | 依据 |
|---|---|---|
| select_channel | `user_action` | PC 客户端不区分渠道（BWIKI），渠道由用户用哪个手机客户端扫码决定；夜函只记录选择、给出该渠道步骤 |
| open_auth | `unverified` | 可经 `fevergames://mygame/?gameId=73` 拉起（本机只读核查 2026-12-22），但是否落到二维码页未实测 |
| reuse_session | `unverified` | 只能依赖客户端自身保留的登录；夜函不读凭据，能否保留未实测 |
| pick_account | `user_action` | 账号由用户手机端或客户端内选择，夜函无法指定 |
| reauth | `user_action` | 失效后由用户在客户端重新扫码 |
| confirm_result | `user_action` | 没有可信回调；唯一成功来源为用户点「我已进入游戏」（ARCHITECTURE §2） |

### 2.1 总表

| ID | 显示名 | (a) 适用性 | (b) 类型 | 上游第五人格配置 | 上游处理器 |
|---|---|---|---|---|---|
| official_android | 网易官服 · 安卓 | 已确认适用 | 官方发行（网易账号） | [C#L3635-L3648](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L3635-L3648) `netease_qrcode_login_game_list` | 扫码记录 [S/channelmgr.py#L64-L67](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L64-L67) |
| official_ios | 网易官服 · iOS | 已确认适用 | 官方发行（网易账号） | 同上；上游不区分安卓与 iOS | 同上 |
| bilibili | 哔哩哔哩 | 已确认适用 | 发行渠道 | [C#L1635-L1647](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1635-L1647) `bilibili_sdk` | `bilibiliChannelHandler.py` |
| mi | 小米 | 已确认适用 | 发行渠道 | [C#L1333-L1341](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1333-L1341) `xiaomi_app` | `miChannelHandler.py` |
| hua | 华为 | 已确认适用 | 发行渠道 | [C#L1363-L1379](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1363-L1379) `huawei` | `huaChannelHandler.py` |
| oppo | OPPO | 已确认适用 | 发行渠道 | [C#L1600-L1607](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1600-L1607) `oppo`（包 `com.netease.dwrg.nearme.gamecenter`） | `oppoChannelHandler.py` |
| vivo | vivo | 已确认适用 | 发行渠道 | [C#L1506-L1514](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1506-L1514) `nearme_vivo` | `vivoChannelHandler_windows.py` |
| honor | 荣耀 | 已确认适用 | 发行渠道 | [C#L1380-L1393](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1380-L1393) `honor_sdk`（包 `com.netease.dwrg.honor`） | `honorChannelHandler.py` |
| m4399 | 4399 | 已确认适用 | 发行渠道 | [C#L1828-L1840](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1828-L1840) `4399com`（包 `com.netease.dwrg.m4399`） | `m4399ChannelHandler.py` |
| qq | 应用宝 · QQ | 已确认适用 | **登录方式**，属应用宝（`myapp`） | [C#L1342-L1353](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1342-L1353) `myapp`（含 QQ `channel` 与 `wx_appid`） | `myapp_qq` → `qqChannelHandler.py` [S/channelmgr.py#L84-L89](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py#L84-L89) |
| wechat | 应用宝 · 微信 | 已确认适用 | **登录方式**，属应用宝（`myapp`） | 同上 | `myapp` → `wechatChannelHandler.py` |
| uc | 九游 | 已确认适用 | 发行渠道 | [C#L1812-L1827](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L1812-L1827) `uc_platform`（包 `com.netease.dwrg.aligames`） | `ucChannelHandler.py` |
| qihoo | 360 | 已确认适用 | 发行渠道 | [C#L2699-L2712](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L2699-L2712) `360_assistant`（包 `com.netease.dwrg.qihoo`） | `qihooChannelHandler.py` |
| baidu | 百度（旧版） | 已确认适用 | 发行渠道 | [C#L3580-L3597](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L3580-L3597) `baidu`（包 `com.netease.dwrg.baidu`，名「百度（旧版渠道）」） | `baiduChannelHandler.py` |
| lenovo | 联想 | 已确认适用 | 发行渠道 | [C#L3598-L3615](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L3598-L3615) `lenovo_open`；处理器硬性限定 h55 [S/channelHandler/lenovoChannelHandler.py#L57-L59](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/lenovoChannelHandler.py#L57-L59) | `lenovoChannelHandler.py` |
| guopan | 果盘 | 已确认适用 | 发行渠道 | [C#L3616-L3632](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json#L3616-L3632) `guopan`（包 `com.netease.dwrg.guopan`） | `guopanChannelHandler.py` |

说明：「已确认适用」指上游为 h55 写有专门配置，即该渠道存在第五人格发行版。它**不代表**该渠道账号在 PC 互通版能登录（BWIKI 称部分渠道因防沉迷未对接不能登录），这一点要靠实测确认。QQ 与微信共用一条 `myapp` 配置，是应用宝的两种登录方式，按验收表要求**不能算成两个发行渠道**。上游 `mi` 处理器里另有「小米渠道的 QQ 登录」（[S/channelHandler/miLogin/miChannel_windows.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/miLogin/miChannel_windows.py)），那是小米账号体系里的第三方登录，与 `qq` 模块无关。

### 2.2 技术机制与官方路径

| ID | (c) 上游机制 | 依赖的禁止手段 | (d) Windows 官方路径 |
|---|---|---|---|
| official_android / official_ios | 用户用官方手机端扫 PC 码时，MITM 截获 `exchange_token`，把网易账号 `id/token` 存为扫码记录，下次自动冒充扫码 [S/mitm_addon.py#L833-L861](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L833-L861)；另注入「手机账号 / 网易邮箱」登录入口 [S/mitm_addon.py#L40-L75](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L40-L75) | MITM、证书、复制会话、模拟扫码 | 客户端内扫码；用官方手机客户端或网易账号确认。官方公开说明未找到；BWIKI 称仅支持扫码 |
| bilibili | B站 PC 游戏二维码 / OTP 接口 `wpg-api.biligame.com/api/pcg/qrcode/login/*` [bilibiliLogin/bilibiliChannel.py#L66](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/bilibiliLogin/bilibiliChannel.py#L66) → uni_sauth [bilibiliChannelHandler.py#L261-L269](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/bilibiliChannelHandler.py#L261-L269) | 未公开接口、模拟 SDK | 用 B站版第五人格手机客户端扫 PC 码（推测）；无官方说明 |
| mi | 内嵌浏览器打开 `account.xiaomi.com/oauth2/authorize`（手游 client_id）[miLogin/miChannel_windows.py#L99](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/miLogin/miChannel_windows.py#L99) → uni_sauth [miChannelHandler.py#L237-L250](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/miChannelHandler.py#L237-L250) | 冒用 SDK 凭据、模拟 SDK | 同上（小米版客户端扫码，推测） |
| hua | 华为帐号二维码 `id1.cloud.huawei.com/DimensionalCode` + `hicloud` 静默令牌 [huaLogin/huaChannel.py#L39-L40](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/huaLogin/huaChannel.py#L39-L40)、[#L112](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/huaLogin/huaChannel.py#L112) → uni_sauth [huaChannelHandler.py#L345-L360](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/huaChannelHandler.py#L345-L360) | 未公开接口、模拟 SDK | 同上（华为版客户端扫码，推测） |
| oppo | 网页登录 + 复刻 OPPO 游戏 SDK 的 protobuf 协议与签名（`oppoGameSdk/`、`oppoOpenAccount/`）[oppoChannelHandler.py#L334-L336](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/oppoChannelHandler.py#L334-L336)、[#L714-L728](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/oppoChannelHandler.py#L714-L728) | 逆向私有协议、模拟 SDK | 同上（OPPO 版客户端扫码，推测） |
| vivo | 内嵌浏览器登录 vivo 帐号并保存 Cookie [vivoChannelHandler_windows.py#L211-L215](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/vivoChannelHandler_windows.py#L211-L215) → uni_sauth [#L326-L338](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/vivoChannelHandler_windows.py#L326-L338) | 保存 Cookie、模拟 SDK | 同上（vivo 版客户端扫码，推测） |
| honor | 荣耀 OAuth（`honorid://` 回调，冒充游戏助手包 `com.hihonor.gameassistant.gameservice`）[honorLogin/consts.py#L1-L13](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/honorLogin/consts.py#L1-L13) → uni_sauth [honorChannelHandler.py#L244-L255](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/honorChannelHandler.py#L244-L255) | 冒充应用、模拟 SDK | 同上（荣耀版客户端扫码，推测） |
| m4399 | 4399 通行证 OAuth `m.4399api.com/openapiv2/oauth.html` [m4399Login/m4399Channel_windows.py#L21](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/m4399Login/m4399Channel_windows.py#L21) → uni_sauth [m4399ChannelHandler.py#L368-L376](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/m4399ChannelHandler.py#L368-L376) | 冒用 SDK 凭据、模拟 SDK | 同上（4399 版客户端扫码，推测） |
| qq | 手机 QQ OAuth `openmobile.qq.com` + YSDK `ysdk.qq.com/auth/qq_verify_login` [qqLogin/qqChannel_windows.py#L108](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/qqLogin/qqChannel_windows.py#L108)、[#L241](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/qqLogin/qqChannel_windows.py#L241) → uni_sauth [qqChannelHandler.py#L214-L227](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/qqChannelHandler.py#L214-L227) | 冒用 YSDK、模拟 SDK | 用应用宝版第五人格（QQ 登录）扫 PC 码（推测）。BWIKI：2024-03-28 应用宝更新后可登录 |
| wechat | 微信 SDK 扫码 `open.weixin.qq.com/connect/sdk/qrconnect` + `ysdk.qq.com/auth/wx_scan_code_login` [wechatLogin/wechatChannel.py#L65-L77](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/wechatLogin/wechatChannel.py#L65-L77)，并刷新微信 token [wechatChannelHandler.py#L198-L236](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/wechatChannelHandler.py#L198-L236) | 冒用 SDK、保存刷新令牌 | 同上（微信登录）。上游教程提示应用宝微信不支持多设备，会互相顶号（[docs/渠道服手动登录教程.md#L101-L108](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/docs/%E6%B8%A0%E9%81%93%E6%9C%8D%E6%89%8B%E5%8A%A8%E7%99%BB%E5%BD%95%E6%95%99%E7%A8%8B.md#L101-L108)） |
| uc | 九游 SDK 短信登录 `sendSmsCode → loginBySmsCode`，`refreshLogin` 续期 [ucChannelHandler.py#L183-L207](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/ucChannelHandler.py#L183-L207)、[ucLogin/ucChannel.py#L1-L10](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/ucLogin/ucChannel.py#L1-L10) | 未公开接口、模拟 SDK | 同上（九游版客户端扫码，推测） |
| qihoo | 网页登录 `i.360.cn` 取 Q/T Cookie 换 token [qihooLogin/qihooChannel_windows.py#L1-L30](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/qihooLogin/qihooChannel_windows.py#L1-L30)；源码内置「兜底凭证」[qihooLogin/consts.py#L55](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/qihooLogin/consts.py#L55) | 导出 Cookie、内置 SDK 凭据、模拟 SDK | 同上（360 版客户端扫码，推测） |
| baidu | 复刻百度（多酷）SDK 加密协议 `sdkapi.u.duoku.com/game/call`（内置 SDK RSA 公钥）[baiduLogin/protocol.py#L25-L29](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/baiduLogin/protocol.py#L25-L29)；自行签名提交 uni_sauth [baiduChannelHandler.py#L205-L235](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/baiduChannelHandler.py#L205-L235) | 逆向私有协议、模拟 SDK | 同上（百度旧版客户端扫码，推测）；渠道手机端是否仍有扫码入口未核实 |
| lenovo | 复刻联想 USS/游戏认证协议 `uss.lenovomm.com`、`vb.lenovo.com`，源码内置 SDK 签名私钥 [lenovoLogin/protocol.py#L11-L30](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/lenovoLogin/protocol.py#L11-L30) → uni_sauth [lenovoChannelHandler.py#L172-L174](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/lenovoChannelHandler.py#L172-L174) | 逆向私有协议、提取 SDK 密钥、模拟 SDK | 同上（联想版客户端扫码，推测） |
| guopan | 在工具对话框收集果盘账号密码或短信码，复刻 `userapi.guopan.cn/gamesdk/{app_id}` 二进制协议 [guopanChannelHandler.py#L162-L171](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/guopanChannelHandler.py#L162-L171)、[guopanLogin/protocol.py#L227](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/guopanLogin/protocol.py#L227)、[#L338-L401](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/guopanLogin/protocol.py#L338-L401) | 代收密码、逆向私有协议、模拟 SDK | 同上（果盘版客户端扫码，推测） |

### 2.3 能力建议（e）

只写与通用基线不同的格；空白 = 基线。

| ID | select_channel | open_auth | reuse_session | pick_account | reauth | confirm_result |
|---|---|---|---|---|---|---|
| official_android | `direct`：官服无需渠道，本地选择即完成 | 基线 | 基线 | 基线 | 基线 | 基线 |
| official_ios | `unverified`：PC 端如何区分安卓与 iOS 角色，未见官方说明 | 基线 | 基线 | 基线 | 基线 | 基线 |
| bilibili … qihoo（9 项） | 基线 | 基线 | 基线 | 基线 | 基线 | 基线 |
| qq / wechat | 基线；界面须标「应用宝」 | 基线 | `unverified`：微信多设备会互相顶号（上游教程），保留更不确定 | 基线 | 基线 | 基线 |
| baidu / lenovo / guopan | 基线 | `unverified`：另需核实渠道手机端仍可扫码 | 基线 | 基线 | 基线 | 基线 |

**没有任何一格可以标 `direct` 的「登录」能力。** `unavailable` 暂不使用：没有证据表明官方路径缺失，只是尚未实测。若 M0 证实某渠道账号无法在 PC 端扫码登录（如防沉迷未对接），再把该渠道的 open_auth 改为 `unavailable` 并写入 `limitations`。

### 2.4 显示与搜索（f）

| ID | 显示名 | 搜索别名 | 字标 |
|---|---|---|---|
| official_android | 网易官服 · 安卓 | 官服 guanfu gf、网易 wangyi wy、netease、official、安卓 anzhuo az、android | 官 |
| official_ios | 网易官服 · iOS | 官服 guanfu gf、网易 wangyi wy、苹果 pingguo pg、ios、iphone、apple | 苹 |
| bilibili | 哔哩哔哩 | bilibili bilibili bl、B站 bzhan bz、bili、blbl、b服 | B |
| mi | 小米 | xiaomi xm、mi、Xiaomi、米服 | 米 |
| hua | 华为 | huawei hw、Huawei、华为服 | 华 |
| oppo | OPPO | oppo、欧珀 oupo op、OPPO游戏中心 | O |
| vivo | vivo | vivo、维沃 weiwo ww、vivo游戏中心 | V |
| honor | 荣耀 | rongyao ry、honor、荣耀服 | 荣 |
| m4399 | 4399 | 4399、4399游戏盒 youxihe、sisijiujiu ssjj | 4 |
| qq | 应用宝 · QQ | yingyongbao yyb、qq、腾讯 tengxun tx、myapp、tencent | Q |
| wechat | 应用宝 · 微信 | yingyongbao yyb、微信 weixin wx、wechat、腾讯 tengxun tx | 微 |
| uc | 九游 | jiuyou jy、UC、uc、阿里游戏 aligames、九游UC | 九 |
| qihoo | 360 | 360、奇虎 qihu qh、360手机助手 shoujizhushou、sanliuling | 36 |
| baidu | 百度（旧版） | baidu bd、百度游戏 baiduyouxi、多酷 duoku dk、旧版 jiuban | 百 |
| lenovo | 联想 | lianxiang lx、lenovo、联想游戏中心 | 联 |
| guopan | 果盘 | guopan gp、果盘游戏 | 果 |

## 3. 汇总

| 口径 | 已核实适用数 | 待核实数 | 证实无关数 |
|---|---|---|---|
| 14 个渠道模块 | 14 | 0 | 0 |
| 按发行渠道去重（QQ、微信合并为应用宝） | 13 | 0 | 0 |
| 网易官服（安卓 / iOS） | 2 | 0 | 0 |

「已核实适用」只证明该渠道有第五人格发行版、上游为其配置了 h55 参数。**PC 端官方路径的可用性，16 项全部待 M0 实测**，没有任何一项有官方公开文字证明。

## 4. 给 provider 目录（A04）的要点

1. 目录键建议用上游模块名（`bilibili`…`guopan`），并加 `publisher` 字段：`qq` 与 `wechat` 为 `myapp`，其余各自独立。计数时按 publisher 去重。
2. 所有渠道共用同一个 `open_auth` 动作（拉起平台/客户端）。差异只在「渠道专属步骤」文案：用 *X* 版第五人格手机客户端扫码。不得写「已切换」「免扫码」。
3. `limitations` 至少写：「电脑端不能代替手机扫码」「登录状态由客户端保存，夜函不读取」「部分渠道可能因防沉迷未对接无法在 PC 登录（社区资料，待实测）」；`qq/wechat` 加「应用宝微信多设备会互相顶号」；`baidu/lenovo/guopan` 加「旧版渠道，手机端扫码入口待核实」。
4. 不要引入上游任何渠道参数（app_id、log_key、client_id、内置密钥）。这些参数本身就是冒用 SDK 的材料。
