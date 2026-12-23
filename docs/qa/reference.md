# 与 idv-login 的对照

对照版本：[idv-login v6.3.4-stable](https://github.com/KKeygen/idv-login/releases/tag/v6.3.4-stable)，[提交 ac3c3c9](https://github.com/KKeygen/idv-login/tree/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2)，GPL-3.0。
只读过源码，没有运行。下文对它的描述来自 2026-12-22 的阅读。

登录做法最早由 idv-login 摸清。夜函用 Rust 另写，沿用同一思路，渠道参数取自它的[云配置](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/assets/cloudRes.json)。

## idv-login 怎么做

它有两条路：

1. **代理**：安装自签根证书，让游戏的登录请求经过本机代理，再改写网易的响应（[mitm_addon.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_addon.py)、[certmgr.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/certmgr.py)）。
2. **代替发烧平台**：加载网易的登录组件 `mpay.dll`，用窗口消息把票据交给游戏（[fever_bridge.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_bridge.py)、[fever_ipc.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/fever_ipc.py)）。

渠道服先取得渠道登录，再替网易的扫码登录点确认（[channelmgr.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/channelmgr.py)）。

夜函只走第二条路。

## 相同的做法

| 方面 | 做法 |
|---|---|
| 启动 | 直接启动游戏程序，不经发烧平台 |
| 交付登录 | 占用发烧平台的消息通道，应答游戏的票据请求 |
| 官服 | 用网易登录组件自己的窗口 |
| 渠道服 | 打开渠道的登录页或表单，按渠道手机客户端的方式提交，再确认网易的扫码登录 |
| 免登录 | 保存渠道凭据，下次直接换新的确认数据 |
| 账号 | 列表、备注、删除、失效后重新登录 |
| 找游戏 | 读取发烧平台的安装记录 |

渠道服这部分属于模拟渠道手机客户端，idv-login 的 [README](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/README.md#L83-L90) 也这样说明。风险见[根目录 README](../../README.md#风险)。

## 不同的做法

| 方面 | idv-login | 夜函 | 原因 |
|---|---|---|---|
| `mpay.dll` | 随工具附带 | 用游戏目录里的那份，加载前校验网易签名 | 不分发网易的文件，版本跟着游戏走 |
| 权限 | 快捷方式要求管理员 | 主程序和渠道网页用普通权限，只有启动游戏的部分用管理员权限 | 第三方网页不该有管理员权限 |
| 官服账号 | 还会记录扫码、写入网易组件的账号库 | 每个档案一个目录，由网易组件自己保存 | 不改网易的数据格式 |
| 渠道凭据 | 存在账号记录里 | 用 Windows DPAPI 加密，按档案分开 | 换用户或换电脑后不能用 |
| 渠道参数 | 云配置，运行时更新 | 编译在程序里 | 没有远程配置；代价是渠道改动后要发新版 |
| 界面 | 可加载云端页面 | 随程序打包 | 显示内容不受远程控制 |
| 更新 | 联网提示；热更新替换单个源码文件 | 联网提示，玩家点了才下载；只下载补丁，核对校验值；新版打不开会换回旧版 | 夜函是编译好的单个程序，不能换源码文件，改用新旧程序的差异 |
| 运行方式 | Python，经批处理启动 | 单个 Windows 程序 | 不出现命令行窗口 |

## 有意不做

| 功能 | 原因 |
|---|---|
| 改 hosts、装根证书、代理和改写响应（[mitm_proxy.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/mitm_proxy.py)、[hostmgr.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/hostmgr.py)） | 影响整台电脑，出错后难恢复；第二条路不需要它们 |
| 云同步（[cloudSync.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/cloudSync.py)） | 登录凭据不离开本机 |
| 热更新（[hotfixmgr.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/hotfixmgr.py)） | 不在玩家不知情时运行远程代码。只做玩家点了才装的小补丁 |
| 遥测（[telemetry.py](https://github.com/KKeygen/idv-login/blob/ac3c3c91072fdb007472766c7bae2afc8f4bd2f2/src/telemetry.py)） | 不上报数据；诊断包由玩家自己导出 |
| 其他游戏 | 只做第五人格 |
| 下载、更新、修复游戏 | 由官方程序负责 |

逐项状态见 [feature-matrix.md](feature-matrix.md)。各渠道是否有第五人格，见 [channel-applicability.md](channel-applicability.md)。
