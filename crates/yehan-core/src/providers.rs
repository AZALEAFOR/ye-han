//! Provider catalog (官服 + 15 channel candidates). OWNER: A04, evidence text from A01.
//!
//! Each entry declares the six capabilities with evidence. `Direct` needs local
//! evidence recorded in docs/qa/login-results.md.
//!
//! EDITING EVIDENCE: all evidence / applicability text lives in the `const` tables
//! below (`CAPS_*`, `CHANNELS`). To record new findings (e.g. from A01's research),
//! edit the row for that channel; `catalog()` only assembles these tables.

use crate::contract::*;

// ───────────────────────────── capability evidence ─────────────────────────────

type CapRow = (CapabilityKind, CapabilityLevel, &'static str);

/// Capabilities shared by every channel (渠道服, route `ChannelAccount`): the player signs
/// in on the channel's own page (crate `yehan-channels`), or scans with the channel's
/// mobile client. The login pages were opened for real, but nobody has signed in yet.
pub const CAPS_CHANNEL: [CapRow; 6] = [
    (
        CapabilityKind::SelectChannel,
        CapabilityLevel::Direct,
        "每个账号记录自己的渠道，登录窗口直接打开该渠道的登录",
    ),
    (
        CapabilityKind::OpenAuth,
        CapabilityLevel::Direct,
        "夜函直接打开该渠道自己的登录页或登录表单（本机实测能打开）",
    ),
    (
        CapabilityKind::ReuseSession,
        CapabilityLevel::Unverified,
        "登录凭据加密保存在本机，之后免登录；待实号验证",
    ),
    (
        CapabilityKind::PickAccount,
        CapabilityLevel::UserAction,
        "每张卡片单独保存登录；首次在登录窗口登录目标账号",
    ),
    (
        CapabilityKind::Reauth,
        CapabilityLevel::UserAction,
        "登录失效时自动重新打开登录窗口",
    ),
    (
        CapabilityKind::ConfirmResult,
        CapabilityLevel::Unverified,
        "由游戏自己的日志判断是否登录成功；渠道账号待实号验证",
    ),
];

/// Capabilities of a channel that can only be scanned (route `ChannelScan`): NetEase's own
/// login window shows the QR code and keeps the result.
pub const CAPS_SCAN: [CapRow; 6] = [
    (
        CapabilityKind::SelectChannel,
        CapabilityLevel::Direct,
        "每个账号记录自己的渠道，登录窗口直接显示二维码",
    ),
    (
        CapabilityKind::OpenAuth,
        CapabilityLevel::Direct,
        "夜函直接打开网易的登录窗口，用手机上的游戏扫码（实号验证）",
    ),
    (
        CapabilityKind::ReuseSession,
        CapabilityLevel::Direct,
        "登录窗口记住账号，保存在本机、每张卡片分开，大约三天（实号验证）",
    ),
    (
        CapabilityKind::PickAccount,
        CapabilityLevel::UserAction,
        "每张卡片单独保存登录；扫码时手机上登录的是哪个账号，就登录哪个",
    ),
    (
        CapabilityKind::Reauth,
        CapabilityLevel::UserAction,
        "登录到期后要重新扫码；到期后自动回到二维码待实号验证",
    ),
    (
        CapabilityKind::ConfirmResult,
        CapabilityLevel::Direct,
        "由游戏自己的日志判断是否登录成功（实号验证）",
    ),
];

/// Capabilities of the official server (官服, route `ClientAccount`).
pub const CAPS_OFFICIAL: [CapRow; 6] = [
    (
        CapabilityKind::SelectChannel,
        CapabilityLevel::Direct,
        "官服无需选择渠道",
    ),
    (
        CapabilityKind::OpenAuth,
        CapabilityLevel::Direct,
        "夜函直接打开网易的登录窗口：手机号、邮箱或扫码（实号验证）",
    ),
    (
        CapabilityKind::ReuseSession,
        CapabilityLevel::Direct,
        "登录窗口记住账号，保存在本机、每张卡片分开；下次免密登录（实号验证）",
    ),
    (
        CapabilityKind::PickAccount,
        CapabilityLevel::Unverified,
        "每张卡片对应自己的账号，点哪张就登录哪个；待用两个账号验证",
    ),
    (
        CapabilityKind::Reauth,
        CapabilityLevel::UserAction,
        "登录失效时在登录窗口重新登录",
    ),
    (
        CapabilityKind::ConfirmResult,
        CapabilityLevel::Direct,
        "由游戏自己的日志判断是否登录成功（实号验证）",
    ),
];

/// Signed in with a real account on 2026-12-22, see docs/qa/login-results.md.
pub const VERIFICATION_OFFICIAL: VerificationStatus = VerificationStatus::Verified;
/// Complete, but nobody with a channel account has tried it yet.
pub const VERIFICATION_CHANNEL: VerificationStatus = VerificationStatus::ImplementedUnverified;
/// Scanned with a real 一号玩家 account on 2026-12-23, see docs/qa/login-results.md.
pub const VERIFICATION_SCAN: VerificationStatus = VerificationStatus::Verified;

// ───────────────────────────── channel table ─────────────────────────────

/// Applicability evidence for one channel. `Confirmed(evidence)` / `Unconfirmed(note)`.
#[derive(Clone, Copy)]
enum Appl {
    Confirmed(&'static str),
    #[allow(dead_code)] // kept so evidence can be downgraded by editing one row
    Unconfirmed(&'static str),
}

const ONLY_YYB: &str = "只用于应用宝渠道服的角色；官服不支持 QQ 或微信登录";
const EV_CLOUD: &str = "上游云配置含第五人格（h55）该渠道参数：assets/cloudRes.json";
const EV_CLOUD_V634: &str =
    "上游云配置含第五人格（h55）该渠道参数：assets/cloudRes.json；v6.3.4 发布说明明确列出";
const EV_LENOVO: &str = "上游云配置含第五人格（h55）该渠道参数：assets/cloudRes.json；v6.3.4 发布说明明确列出；上游处理器仅支持第五人格";
const EV_EWAN: &str =
    "BWIKI 渠道服页列有「益玩（一号玩家）」；2026-12-23 用真实账号扫码登录过，见 docs/qa/login-results.md";

struct ClosingRow {
    /// 15:00 in China on that day.
    ends_at: Millis,
    day: &'static str,
    recover: &'static str,
    note: Option<&'static str>,
    /// The notice, opened in the browser. Also needs a line in `yehan_platform::ALLOWED_URLS`.
    page: &'static str,
}

/// https://id5.163.com/news/update/20251226/26477_1278864.html, read on 2026-12-25. The
/// questions and answers on `page` say that characters can still be moved after the end.
const XIAOMI_CLOSED: ClosingRow = ClosingRow {
    ends_at: 1_772_434_800_000,
    day: "2026 年 3 月 2 日",
    recover: "用手机打开小米版第五人格，登录小米账号，点「找回游戏资产」。没有安装包，可以在官方说明里下载。",
    note: None,
    page: "https://id5.163.com/news/update/20251226/26477_1278868.html",
};

/// Published by the game's team on 2026-12-24. Nothing separate was found for 果盘.
const GUOPAN_CLOSING: ClosingRow = ClosingRow {
    ends_at: 1_803_452_400_000,
    day: "2027 年 2 月 24 日",
    recover: "用手机打开果盘版第五人格，登录果盘账号，在游戏首页点「找回资产」。",
    note: Some("公告写的是「233乐园（果盘）渠道」，没有单独说明果盘账号。"),
    page: "https://www.233leyuan.com/post-detail/2135918434438127616",
};

struct ChannelRow {
    channel: ChannelId,
    display: &'static str,
    /// The account to sign in with.
    account: &'static str,
    /// What the login window offers, "of whom: how". `None`: 夜函 has no login for this
    /// channel, scanning is the only way.
    sign_in: Option<&'static str>,
    /// The mobile client that can scan the PC's QR code.
    scan_with: &'static str,
    monogram: &'static str,
    category: ProviderCategory,
    aliases: &'static [&'static str],
    applicability: Appl,
    /// NetEase ends the channel, or has ended it.
    closing: Option<&'static ClosingRow>,
    /// Channel-specific limitations, appended after the common ones.
    extra_limitations: &'static [&'static str],
}

/// The channels in display order. Edit evidence here.
/// Never put upstream app ids, keys or log keys in this table.
const CHANNELS: [ChannelRow; 15] = [
    ChannelRow {
        channel: ChannelId::Bilibili,
        display: "哔哩哔哩",
        account: "哔哩哔哩账号",
        sign_in: Some("哔哩哔哩的登录页：账号密码、手机短信，或用哔哩哔哩扫码"),
        scan_with: "哔哩哔哩版第五人格手机客户端",
        monogram: "哔",
        category: ProviderCategory::Publisher,
        aliases: &["bilibili", "bili", "b站", "blbl", "bz", "哔哩"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Xiaomi,
        display: "小米",
        account: "小米账号",
        sign_in: Some("小米账号的登录页：密码、手机号，或用 QQ"),
        scan_with: "小米版第五人格手机客户端",
        monogram: "米",
        category: ProviderCategory::Publisher,
        aliases: &["xiaomi", "mi", "xm"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: Some(&XIAOMI_CLOSED),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Huawei,
        display: "华为",
        account: "华为账号",
        sign_in: Some("华为账号的登录页，或用华为手机扫码"),
        scan_with: "华为版第五人格手机客户端",
        monogram: "华",
        category: ProviderCategory::Publisher,
        aliases: &["huawei", "hw"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Oppo,
        display: "OPPO",
        account: "OPPO 账号",
        sign_in: Some("OPPO 账号的登录页：短信验证码或密码"),
        scan_with: "OPPO 版第五人格手机客户端",
        monogram: "O",
        category: ProviderCategory::Publisher,
        aliases: &["oppo", "ou"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Vivo,
        display: "vivo",
        account: "vivo 账号",
        sign_in: Some("vivo 账号的登录页：短信验证码或密码"),
        scan_with: "vivo 版第五人格手机客户端",
        monogram: "v",
        category: ProviderCategory::Publisher,
        aliases: &["vivo", "wo"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Honor,
        display: "荣耀",
        account: "荣耀账号",
        sign_in: Some("荣耀账号的登录页，或用荣耀手机扫码"),
        scan_with: "荣耀版第五人格手机客户端",
        monogram: "荣",
        category: ProviderCategory::Publisher,
        aliases: &["honor", "ry", "rongyao"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::M4399,
        display: "4399",
        account: "4399 账号",
        sign_in: Some("4399 的登录页：短信验证码、4399 账号，或页面上的其他方式"),
        scan_with: "4399 版第五人格手机客户端",
        monogram: "4",
        category: ProviderCategory::Publisher,
        aliases: &["m4399", "4399"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Qq,
        display: "应用宝 · QQ",
        account: "QQ 账号",
        sign_in: Some("QQ 的授权页：用手机 QQ 扫码"),
        scan_with: "以 QQ 登录的应用宝版第五人格手机客户端",
        monogram: "Q",
        category: ProviderCategory::LoginMethod,
        aliases: &[
            "qq",
            "应用宝",
            "yingyongbao",
            "yyb",
            "myapp",
            "tencent",
            "腾讯",
        ],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[ONLY_YYB, "QQ 与微信是应用宝的两种登录方式，账号互不相通"],
    },
    ChannelRow {
        channel: ChannelId::Wechat,
        display: "应用宝 · 微信",
        account: "微信账号",
        sign_in: Some("微信的二维码：用手机微信扫码"),
        scan_with: "以微信登录的应用宝版第五人格手机客户端",
        monogram: "微",
        category: ProviderCategory::LoginMethod,
        aliases: &[
            "微信",
            "wechat",
            "wx",
            "weixin",
            "应用宝",
            "yingyongbao",
            "yyb",
            "myapp",
            "tencent",
        ],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[
            ONLY_YYB,
            "QQ 与微信是应用宝的两种登录方式，账号互不相通",
            "微信登录在多设备上可能互相顶号",
        ],
    },
    ChannelRow {
        channel: ChannelId::Uc,
        display: "九游/UC",
        account: "九游账号",
        sign_in: Some("九游的登录表单：手机号和短信验证码"),
        scan_with: "九游版第五人格手机客户端",
        monogram: "九",
        category: ProviderCategory::Publisher,
        aliases: &["uc", "jiuyou", "jy", "九游"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Qihoo,
        display: "360",
        account: "360 账号",
        sign_in: Some("360 账号的登录页"),
        scan_with: "360 版第五人格手机客户端",
        monogram: "36",
        category: ProviderCategory::Publisher,
        aliases: &["qihoo", "360", "qh"],
        applicability: Appl::Confirmed(EV_CLOUD),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Baidu,
        display: "百度（旧版）",
        account: "百度账号",
        sign_in: Some("百度账号的登录页"),
        scan_with: "百度版第五人格手机客户端",
        monogram: "百",
        category: ProviderCategory::Publisher,
        aliases: &["baidu", "bd", "百度旧版"],
        applicability: Appl::Confirmed(EV_CLOUD_V634),
        closing: None,
        extra_limitations: &["仅适用旧版百度渠道账号"],
    },
    ChannelRow {
        channel: ChannelId::Lenovo,
        display: "联想",
        account: "联想账号",
        sign_in: Some("联想的登录表单：账号和密码"),
        scan_with: "联想版第五人格手机客户端",
        monogram: "联",
        category: ProviderCategory::Publisher,
        aliases: &["lenovo", "lx"],
        applicability: Appl::Confirmed(EV_LENOVO),
        closing: None,
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Guopan,
        display: "果盘",
        account: "果盘账号",
        sign_in: Some("果盘的登录表单：密码或短信验证码"),
        scan_with: "果盘版第五人格手机客户端",
        monogram: "果",
        category: ProviderCategory::Publisher,
        aliases: &["guopan", "gp"],
        applicability: Appl::Confirmed(EV_CLOUD_V634),
        closing: Some(&GUOPAN_CLOSING),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Ewan,
        display: "一号玩家",
        account: "一号玩家账号",
        sign_in: None,
        scan_with: "一号玩家版第五人格手机客户端",
        monogram: "壹",
        category: ProviderCategory::Publisher,
        aliases: &["ewan", "益玩", "yw", "yihaowanjia", "yhwj", "1号玩家"],
        applicability: Appl::Confirmed(EV_EWAN),
        closing: None,
        extra_limitations: &[],
    },
];

const OFFICIAL_ALIASES: &[&str] = &["官服", "网易", "netease", "wy", "guanfu", "gf"];
const OFFICIAL_APPLICABILITY: &str = "本机已安装第五人格 PC 客户端";

const COMMON_CHANNEL_LIMITATIONS: [&str; 3] = [
    "渠道改动登录方式后，需要更新夜函才能继续登录",
    "渠道登录尚未用真实渠道账号验证",
    "社区资料称部分渠道可能无法登录 PC 版（未经官方证实）",
];

const SCAN_LIMITATIONS: [&str; 3] = [
    "扫码登录大约保存三天，到期后要重新扫码",
    "只能扫码：夜函还不能直接用账号密码或验证码登录这个渠道",
    "手机上要装有该渠道的第五人格，并已登录要用的账号",
];

const OFFICIAL_LIMITATIONS: [&str; 2] = [
    "密码和验证码只在网易的登录窗口输入，夜函看不到，也不保存",
    "选择安卓或 iOS 角色在游戏内完成",
];

// ───────────────────────────── assembly ─────────────────────────────

fn caps(rows: &[CapRow; 6]) -> Vec<Capability> {
    rows.iter()
        .map(|&(kind, level, evidence)| Capability {
            kind,
            level,
            evidence: evidence.to_string(),
        })
        .collect()
}

fn step(title: &str, detail: impl Into<String>) -> GuideStep {
    GuideStep {
        title: title.to_string(),
        detail: detail.into(),
    }
}

fn official_guide() -> Vec<GuideStep> {
    vec![
        step(
            "打开登录窗口",
            "点一下账号的卡片，夜函会打开网易的登录窗口。若 Windows 询问是否允许更改，请选择「是」：第五人格需要管理员权限才能启动。",
        ),
        step(
            "登录网易账号",
            "可用手机验证码、手机密码、邮箱密码或扫码。保持勾选「记住账号」和「免密登录」，下次不用再输入。",
        ),
        step(
            "自动进入游戏",
            "登录后夜函会启动第五人格并自动登录。随后在游戏里选择安卓或 iOS 角色，两者彼此独立。",
        ),
        step(
            "切换账号与多开",
            "每个账号一张卡片，各自保存登录。游戏运行时再点另一张卡片，就会多开一个客户端。",
        ),
        step(
            "登录失效时",
            "登录窗口会要求重新登录，照做即可。想让卡片换用另一个账号，在卡片的「…」菜单里选「清除保存的登录」。",
        ),
    ]
}

fn channel_guide(row: &ChannelRow) -> Vec<GuideStep> {
    let ChannelRow {
        account,
        sign_in,
        scan_with,
        ..
    } = row;
    let Some(sign_in) = sign_in else {
        return scan_guide(row);
    };
    let mut guide = vec![
        step(
            "打开登录窗口",
            format!("点一下账号的卡片，夜函会打开{sign_in}。若 Windows 询问是否允许更改，请选择「是」：第五人格需要管理员权限才能启动。"),
        ),
        step(
            "登录渠道账号",
            format!("在窗口里登录你玩第五人格用的{account}。密码和验证码只用于这一次登录，夜函不保存；登录后得到的凭据加密保存在本机，下次不用再登录。"),
        ),
        step(
            "自动进入游戏",
            "登录后夜函会启动第五人格并自动进入这个账号。一个渠道账号有多个小号时，会先让你选一个。",
        ),
        step(
            "切换账号与多开",
            "每个账号一张卡片，各自保存登录。游戏运行时再点另一张卡片，就会多开一个客户端。",
        ),
        step(
            "登录不成功时",
            format!("登录失效后窗口会自动重新打开。仍不成功，可以点窗口右下角的「用手机上的游戏扫码」，改用{scan_with}扫描二维码。"),
        ),
    ];
    if row.channel == ChannelId::Baidu {
        guide[1].detail.push_str("仅适用旧版百度渠道账号。");
    }
    guide
}

fn scan_guide(row: &ChannelRow) -> Vec<GuideStep> {
    let ChannelRow {
        account, scan_with, ..
    } = row;
    vec![
        step(
            "打开二维码",
            "点一下账号的卡片，夜函会打开网易的登录窗口，里面是二维码。若 Windows 询问是否允许更改，请选择「是」：第五人格需要管理员权限才能启动。",
        ),
        step(
            "用手机扫码",
            format!("在{scan_with}里登录你的{account}，用游戏里的扫码功能扫描电脑上的二维码，再在手机上确认。"),
        ),
        step(
            "自动进入游戏",
            "确认后夜函会启动第五人格并自动进入这个账号。",
        ),
        step(
            "切换账号与多开",
            "每个账号一张卡片，各自保存登录。游戏运行时再点另一张卡片，就会多开一个客户端。",
        ),
        step(
            "大约三天后重新扫码",
            "扫码登录大约保存三天。到期后再点一下卡片，重新扫一次码即可，卡片的名字、头像和背景都不变。",
        ),
    ]
}

fn channel_row(channel: ChannelId) -> &'static ChannelRow {
    CHANNELS
        .iter()
        .find(|r| r.channel == channel)
        .expect("every ChannelId has a catalog row")
}

/// The account a channel's players sign in with, e.g. `小米账号`; `None` for the official
/// server.
pub fn account_name(provider: ProviderRef) -> Option<&'static str> {
    match provider {
        ProviderRef::Official => None,
        ProviderRef::Channel { channel } => Some(channel_row(channel).account),
    }
}

/// The mobile client to scan with, for a channel that offers nothing else.
pub fn scan_only(provider: ProviderRef) -> Option<&'static str> {
    match provider {
        ProviderRef::Official => None,
        ProviderRef::Channel { channel } => {
            let row = channel_row(channel);
            row.sign_in.is_none().then_some(row.scan_with)
        }
    }
}

/// Has NetEase ended this channel?
pub fn is_over(provider: ProviderRef, now: Millis) -> bool {
    match provider {
        ProviderRef::Official => false,
        ProviderRef::Channel { channel } => channel_row(channel)
            .closing
            .is_some_and(|c| now >= c.ends_at),
    }
}

/// The notice about the end of a channel.
pub fn closing_page(channel: ChannelId) -> Option<&'static str> {
    channel_row(channel).closing.map(|c| c.page)
}

fn official_info() -> ProviderInfo {
    let provider = ProviderRef::Official;
    ProviderInfo {
        id: provider.key(),
        provider,
        display_name: "网易官服".to_string(),
        aliases: OFFICIAL_ALIASES.iter().map(|s| s.to_string()).collect(),
        category: ProviderCategory::OfficialServer,
        monogram: "网".to_string(),
        route: LoginRoute::ClientAccount,
        capabilities: caps(&CAPS_OFFICIAL),
        verification: VERIFICATION_OFFICIAL,
        applicability: Applicability::Confirmed {
            evidence: OFFICIAL_APPLICABILITY.to_string(),
        },
        closing: None,
        guide: official_guide(),
        limitations: OFFICIAL_LIMITATIONS.iter().map(|s| s.to_string()).collect(),
    }
}

fn channel_info(row: &ChannelRow) -> ProviderInfo {
    let provider = ProviderRef::Channel {
        channel: row.channel,
    };
    let (route, capabilities, verification, common) = match row.sign_in {
        Some(_) => (
            LoginRoute::ChannelAccount,
            &CAPS_CHANNEL,
            VERIFICATION_CHANNEL,
            &COMMON_CHANNEL_LIMITATIONS,
        ),
        None => (
            LoginRoute::ChannelScan,
            &CAPS_SCAN,
            VERIFICATION_SCAN,
            &SCAN_LIMITATIONS,
        ),
    };
    let mut limitations: Vec<String> = common.iter().map(|s| s.to_string()).collect();
    if let Some(c) = row.closing {
        let text = format!("{}停运，之后不能登录，请转到官服", c.day);
        limitations.insert(0, text);
    }
    if let Appl::Unconfirmed(_) = row.applicability {
        limitations.push("该渠道是否发行第五人格尚待核实".to_string());
    }
    limitations.extend(row.extra_limitations.iter().map(|s| s.to_string()));
    ProviderInfo {
        id: provider.key(),
        provider,
        display_name: row.display.to_string(),
        aliases: row.aliases.iter().map(|s| s.to_string()).collect(),
        category: row.category,
        monogram: row.monogram.to_string(),
        route,
        capabilities: caps(capabilities),
        verification,
        applicability: match row.applicability {
            Appl::Confirmed(e) => Applicability::Confirmed {
                evidence: e.to_string(),
            },
            Appl::Unconfirmed(n) => Applicability::Unconfirmed {
                note: n.to_string(),
            },
        },
        closing: row.closing.map(|c| Closing {
            ends_at: c.ends_at,
            day: c.day.to_string(),
            recover: c.recover.to_string(),
            note: c.note.map(str::to_string),
        }),
        guide: channel_guide(row),
        limitations,
    }
}

/// The full catalog in display order (official first, then channels).
pub fn catalog() -> Vec<ProviderInfo> {
    std::iter::once(official_info())
        .chain(CHANNELS.iter().map(channel_info))
        .collect()
}

/// Look up one provider.
pub fn find(provider: ProviderRef) -> Option<ProviderInfo> {
    catalog().into_iter().find(|p| p.provider == provider)
}
