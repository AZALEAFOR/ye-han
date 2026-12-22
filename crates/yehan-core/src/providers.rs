//! Provider catalog (官服 + 14 channel candidates). OWNER: A04, evidence text from A01.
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

/// Capabilities shared by every channel (渠道服, route `MobileScan`).
/// The login window does not ask for a channel: which one the game enters depends on
/// which channel's mobile client scans the QR code.
pub const CAPS_CHANNEL: [CapRow; 6] = [
    (
        CapabilityKind::SelectChannel,
        CapabilityLevel::UserAction,
        "夜函记录所选渠道；进入哪个渠道由扫码的手机客户端决定",
    ),
    (
        CapabilityKind::OpenAuth,
        CapabilityLevel::Direct,
        "夜函直接打开网易的登录窗口并显示二维码（本机实测）",
    ),
    (
        CapabilityKind::ReuseSession,
        CapabilityLevel::Unverified,
        "登录窗口能记住账号；渠道账号的再次登录待实号验证",
    ),
    (
        CapabilityKind::PickAccount,
        CapabilityLevel::UserAction,
        "每个档案单独保存账号；首次用目标账号的渠道版手机客户端扫码",
    ),
    (
        CapabilityKind::Reauth,
        CapabilityLevel::UserAction,
        "登录失效时在登录窗口重新扫码",
    ),
    (
        CapabilityKind::ConfirmResult,
        CapabilityLevel::Unverified,
        "由游戏自己的日志判断是否登录成功；渠道账号待实号验证",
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
        "登录窗口记住账号，保存在本机、按档案分开",
    ),
    (
        CapabilityKind::PickAccount,
        CapabilityLevel::Direct,
        "每个档案对应自己的账号，切换档案即切换账号",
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

// ───────────────────────────── channel table ─────────────────────────────

/// Applicability evidence for one channel. `Confirmed(evidence)` / `Unconfirmed(note)`.
#[derive(Clone, Copy)]
enum Appl {
    Confirmed(&'static str),
    #[allow(dead_code)] // kept so evidence can be downgraded by editing one row
    Unconfirmed(&'static str),
}

const EV_CLOUD: &str = "上游云配置含第五人格（h55）该渠道参数：assets/cloudRes.json";
const EV_CLOUD_V634: &str =
    "上游云配置含第五人格（h55）该渠道参数：assets/cloudRes.json；v6.3.4 发布说明明确列出";
const EV_LENOVO: &str = "上游云配置含第五人格（h55）该渠道参数：assets/cloudRes.json；v6.3.4 发布说明明确列出；上游处理器仅支持第五人格";

struct ChannelRow {
    channel: ChannelId,
    display: &'static str,
    /// What the user scans with (used in guidance and the login window hint).
    scan_with: &'static str,
    monogram: &'static str,
    category: ProviderCategory,
    aliases: &'static [&'static str],
    applicability: Appl,
    /// Channel-specific limitations, appended after the common ones.
    extra_limitations: &'static [&'static str],
}

/// The 14 channels in display order. Edit evidence here.
/// Never put upstream app ids, keys or log keys in this table.
const CHANNELS: [ChannelRow; 14] = [
    ChannelRow {
        channel: ChannelId::Bilibili,
        display: "哔哩哔哩",
        scan_with: "哔哩哔哩版第五人格手机客户端",
        monogram: "哔",
        category: ProviderCategory::Publisher,
        aliases: &["bilibili", "bili", "b站", "blbl", "bz", "哔哩"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Xiaomi,
        display: "小米",
        scan_with: "小米版第五人格手机客户端",
        monogram: "米",
        category: ProviderCategory::Publisher,
        aliases: &["xiaomi", "mi", "xm"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Huawei,
        display: "华为",
        scan_with: "华为版第五人格手机客户端",
        monogram: "华",
        category: ProviderCategory::Publisher,
        aliases: &["huawei", "hw"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Oppo,
        display: "OPPO",
        scan_with: "OPPO 版第五人格手机客户端",
        monogram: "O",
        category: ProviderCategory::Publisher,
        aliases: &["oppo", "ou"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Vivo,
        display: "vivo",
        scan_with: "vivo 版第五人格手机客户端",
        monogram: "v",
        category: ProviderCategory::Publisher,
        aliases: &["vivo", "wo"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Honor,
        display: "荣耀",
        scan_with: "荣耀版第五人格手机客户端",
        monogram: "荣",
        category: ProviderCategory::Publisher,
        aliases: &["honor", "ry", "rongyao"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::M4399,
        display: "4399",
        scan_with: "4399 版第五人格手机客户端",
        monogram: "4",
        category: ProviderCategory::Publisher,
        aliases: &["m4399", "4399"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Qq,
        display: "应用宝 · QQ",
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
        extra_limitations: &["QQ 与微信是应用宝的两种登录方式，账号互不相通"],
    },
    ChannelRow {
        channel: ChannelId::Wechat,
        display: "应用宝 · 微信",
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
        extra_limitations: &[
            "QQ 与微信是应用宝的两种登录方式，账号互不相通",
            "微信登录在多设备上可能互相顶号",
        ],
    },
    ChannelRow {
        channel: ChannelId::Uc,
        display: "九游/UC",
        scan_with: "九游版第五人格手机客户端",
        monogram: "九",
        category: ProviderCategory::Publisher,
        aliases: &["uc", "jiuyou", "jy", "九游"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Qihoo,
        display: "360",
        scan_with: "360 版第五人格手机客户端",
        monogram: "36",
        category: ProviderCategory::Publisher,
        aliases: &["qihoo", "360", "qh"],
        applicability: Appl::Confirmed(EV_CLOUD),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Baidu,
        display: "百度（旧版）",
        scan_with: "百度版第五人格手机客户端",
        monogram: "百",
        category: ProviderCategory::Publisher,
        aliases: &["baidu", "bd", "百度旧版"],
        applicability: Appl::Confirmed(EV_CLOUD_V634),
        extra_limitations: &["仅适用旧版百度渠道账号"],
    },
    ChannelRow {
        channel: ChannelId::Lenovo,
        display: "联想",
        scan_with: "联想版第五人格手机客户端",
        monogram: "联",
        category: ProviderCategory::Publisher,
        aliases: &["lenovo", "lx"],
        applicability: Appl::Confirmed(EV_LENOVO),
        extra_limitations: &[],
    },
    ChannelRow {
        channel: ChannelId::Guopan,
        display: "果盘",
        scan_with: "果盘版第五人格手机客户端",
        monogram: "果",
        category: ProviderCategory::Publisher,
        aliases: &["guopan", "gp"],
        applicability: Appl::Confirmed(EV_CLOUD_V634),
        extra_limitations: &[],
    },
];

const OFFICIAL_ALIASES: &[&str] = &["官服", "网易", "netease", "wy", "guanfu", "gf"];
const OFFICIAL_APPLICABILITY: &str = "本机已安装第五人格 PC 客户端";

const COMMON_CHANNEL_LIMITATIONS: [&str; 3] = [
    "首次登录需要手机上的渠道版客户端扫码，电脑端不能代替",
    "渠道登录尚未用真实渠道账号验证",
    "社区资料称部分渠道可能无法登录 PC 版（未经官方证实）",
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
            "点击「继续登录」，夜函会打开网易的登录窗口。若 Windows 询问是否允许更改，请选择「是」：第五人格需要管理员权限才能启动。",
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
            "每个档案各自保存一个账号。游戏运行时换一个档案再点「继续登录」，就会多开一个客户端。",
        ),
        step(
            "登录失效时",
            "登录窗口会要求重新登录，照做即可。想让档案换用另一个账号，请在「管理账号」里清除已保存的登录。",
        ),
    ]
}

fn channel_guide(row: &ChannelRow) -> Vec<GuideStep> {
    let scan_with = row.scan_with;
    let mut guide = vec![
        step(
            "打开登录窗口",
            "点击「继续登录」，夜函会打开网易的登录窗口并显示二维码。若 Windows 询问是否允许更改，请选择「是」：第五人格需要管理员权限才能启动。",
        ),
        step(
            "用手机扫码",
            format!("在手机上打开已登录目标账号的{scan_with}，扫描电脑上的二维码，并在手机上确认。"),
        ),
        step(
            "自动进入游戏",
            "确认后夜函会启动第五人格并自动登录。进入哪个渠道由扫码的手机客户端决定。",
        ),
        step(
            "切换账号与多开",
            "每个档案各自保存一个账号。游戏运行时换一个档案再点「继续登录」，就会多开一个客户端。",
        ),
        step(
            "二维码或登录失效时",
            "在登录窗口刷新二维码后重新扫码。",
        ),
    ];
    if row.channel == ChannelId::Baidu {
        guide[1].detail.push_str("仅旧版百度渠道账号适用。");
    }
    guide
}

fn channel_row(channel: ChannelId) -> &'static ChannelRow {
    CHANNELS
        .iter()
        .find(|r| r.channel == channel)
        .expect("every ChannelId has a catalog row")
}

/// The phrase naming what the user scans with, e.g. `小米版第五人格手机客户端`.
/// `None` for the official server (no scan).
pub fn scan_with(provider: ProviderRef) -> Option<String> {
    match provider {
        ProviderRef::Official => None,
        ProviderRef::Channel { channel } => Some(channel_row(channel).scan_with.to_string()),
    }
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
        guide: official_guide(),
        limitations: OFFICIAL_LIMITATIONS.iter().map(|s| s.to_string()).collect(),
    }
}

fn channel_info(row: &ChannelRow) -> ProviderInfo {
    let provider = ProviderRef::Channel {
        channel: row.channel,
    };
    let mut limitations: Vec<String> = COMMON_CHANNEL_LIMITATIONS
        .iter()
        .map(|s| s.to_string())
        .collect();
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
        route: LoginRoute::MobileScan,
        capabilities: caps(&CAPS_CHANNEL),
        verification: VERIFICATION_CHANNEL,
        applicability: match row.applicability {
            Appl::Confirmed(e) => Applicability::Confirmed {
                evidence: e.to_string(),
            },
            Appl::Unconfirmed(n) => Applicability::Unconfirmed {
                note: n.to_string(),
            },
        },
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
