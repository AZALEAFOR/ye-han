# 各渠道有没有第五人格

2026-12-22 的资料核查，回答“这个渠道是否发行过《第五人格》”。登录能不能用，看 [login-matrix.md](login-matrix.md)。

- 依据是 [idv-login @ ac3c3c9](https://github.com/KKeygen/idv-login/tree/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2)（v6.3.4-stable）的内置配置 [`assets/cloudRes.json`](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json)。表里的 `C#L…` 是它的行号，`S/` 是它的 `src/`。
- 第五人格在其中的代号是 `h55`，包名前缀 `com.netease.dwrg`。共有 13 条渠道配置；应用宝一条配置对应 QQ 和微信两种登录方式，所以夜函列出 14 项。
- 它运行时会拉取更新的配置，内置的这份可能不是最新。
- 百度旧版、联想、果盘是 [v6.3.4-stable](https://github.com/KKeygen/idv-login/releases/tag/v6.3.4-stable) 新增的。

## 公开资料怎么说 PC 端登录

| 来源 | 内容 | 性质 |
|---|---|---|
| [第五人格官网](https://id5.163.com/) | 提供 Windows 客户端下载 `https://loadingbaycn.webapp.163.com/app/v1/download_client/windows/mkt-h55-official/url`；首页未提及 PC 登录方式、扫码或渠道服 | 官方，只能证明下载入口 |
| [官方 PC 下载页](https://adl.netease.com/d/g/id5/c/gbpc) | 仅下载跳转，无登录说明 | 官方 |
| [BWIKI · PC互通版](https://wiki.biligame.com/dwrg/PC%E4%BA%92%E9%80%9A%E7%89%88) | PC 互通版目前仅支持扫码登录；安卓、iOS、渠道客户端账号均可登录；部分渠道因未成年人防沉迷系统未对接暂不能登录；2024-03-28 应用宝更新后，已知渠道服新注册账号均可登录 | 玩家社区，非官方 |
| [BWIKI · 渠道服](https://wiki.biligame.com/dwrg/%E6%B8%A0%E9%81%93%E6%9C%8D) | 「PC客户端是不区分渠道服与官服的」；列出百度、联想、果盘等渠道；易信、魅族、金立已于 2025-02-27 停运 | 玩家社区，非官方 |
| 上游源码（间接） | 官方客户端的 MPay 响应里本来就有二维码、`qrcode_scanners`、扫码引导文字和 `qrcode_select_platform` 字段，上游只是改写它们（[S/mitm_addon.py#L591-L723](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py#L591-L723)）；上游 README 也写「在扫码界面以对应渠道扫码一次」（[README.md#L59-L63](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/README.md#L59-L63)） | 第三方源码，旁证 |

**未找到**网易或第五人格官方公开的「PC 端渠道服登录 / 扫码登录」说明（已查官网首页、官方下载页，并检索 163.com 相关页面）。各渠道官方也没有查到「在 Windows 上登录第五人格」的公开说明。

## 渠道清单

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

说明：「已确认适用」指上游为 h55 写有专门配置，即该渠道存在第五人格发行版。它**不代表**该渠道账号在 PC 互通版能登录（BWIKI 称部分渠道因防沉迷未对接不能登录），这一点要靠实测确认。QQ 与微信共用一条 `myapp` 配置，是应用宝的两种登录方式，不能算成两个发行渠道。上游 `mi` 处理器里另有「小米渠道的 QQ 登录」（[S/channelHandler/miLogin/miChannel_windows.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelHandler/miLogin/miChannel_windows.py)），那是小米账号体系里的第三方登录，与 `qq` 模块无关。

## 停运情况

2026-12-25 查阅。官方安装包指官网[各渠道下载地址](https://id5.163.com/news/update/20240912/26477_1180271.html)给出的文件。

| 渠道 | 情况 | 依据 |
|---|---|---|
| 小米 | 2026-03-02 15 时停运。停运后仍可在手机上找回角色 | [公告](https://id5.163.com/news/update/20251226/26477_1278864.html)、[找回指引和问答](https://id5.163.com/news/update/20251226/26477_1278868.html) |
| 果盘 | 2026-12-24 起停止下载、充值和注册，2027-02-24 15 时停运 | [公告](https://www.233leyuan.com/post-detail/2135918434438127616)，写的是“233乐园（果盘）渠道” |
| 百度（旧版） | 没查到公告；官方安装包停在 2025-02-21。不能据此判断停运：一号玩家的停在 2024-09，仍能登录 | 官网下载地址 |
| 哔哩哔哩、OPPO、vivo、4399、应用宝、九游、360、联想 | 没查到公告；官方安装包为 2026-06-18 | 官网下载地址 |
| 华为、荣耀 | 没查到公告；官网入口指向各自的应用商店 | 官网下载地址 |

## 结论

一号玩家不在上面的配置里：BWIKI 渠道服页列有「益玩（一号玩家）」（2026-12-23 查阅），当天用户也用真实账号扫码登录成功。

其他 14 种渠道登录都有对应的第五人格发行配置。这只证明渠道存在，不证明账号能登录 PC 版。
