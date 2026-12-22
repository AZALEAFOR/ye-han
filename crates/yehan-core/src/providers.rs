//! Provider catalog (官服 + 14 channel candidates). OWNER: A04, evidence text from A01.
//!
//! Each entry declares the six capabilities with evidence. Nothing here may claim
//! `Direct` without local evidence recorded in docs/qa/login-results.md.
//!
//! EDITING EVIDENCE: all evidence / applicability text lives in the `const` tables
//! below (`CAPS_*`, `CHANNELS`). To record new findings (e.g. from A01's research),
//! edit the row for that channel; `catalog()` only assembles these tables.

use crate::contract::*;

// ───────────────────────────── capability evidence ─────────────────────────────

type CapRow = (CapabilityKind, CapabilityLevel, &'static str);

/// Capabilities shared by every channel (渠道服, route `MobileScan`).
/// The PC client does not pick a channel itself: which channel it enters depends on
/// which channel's mobile client scans the QR code.
pub const CAPS_CHANNEL: [CapRow; 6] = [
    (
        CapabilityKind::SelectChannel,
        CapabilityLevel::UserAction,
        "夜函记录所选渠道；客户端进入哪个渠道取决于你用哪个渠道版手机客户端扫码",
    ),
    (
        CapabilityKind::OpenAuth,
        CapabilityLevel::Unverified,
        "夜函可打开游戏客户端的登录界面；尚未在本机抵达登录界面完成验证",
    ),
    (
        CapabilityKind::ReuseSession,
        CapabilityLevel::Unverified,
        "取决于客户端是否保留登录状态，未实号验证",
    ),
    (
        CapabilityKind::PickAccount,
        CapabilityLevel::UserAction,
        "用登录目标账号的对应渠道版手机客户端扫码",
    ),
    (
        CapabilityKind::Reauth,
        CapabilityLevel::UserAction,
        "在电脑客户端刷新二维码，用手机端重新扫码确认",
    ),
    (
        CapabilityKind::ConfirmResult,
        CapabilityLevel::UserAction,
        "客户端不向第三方提供登录结果，由你在夜函中确认",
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
        CapabilityLevel::Unverified,
        "夜函可打开游戏客户端的登录界面；尚未在本机抵达登录界面完成验证",
    ),
    (
        CapabilityKind::ReuseSession,
        CapabilityLevel::Unverified,
        "客户端可能沿用其保留的登录状态，未实号验证",
    ),
    (
        CapabilityKind::PickAccount,
        CapabilityLevel::UserAction,
        "在客户端内切换网易账号",
    ),
    (
        CapabilityKind::Reauth,
        CapabilityLevel::UserAction,
        "在客户端内用网易账号重新登录",
    ),
    (
        CapabilityKind::ConfirmResult,
        CapabilityLevel::UserAction,
        "客户端不向第三方提供登录结果，由你在夜函中确认",
    ),
];

/// Delivery status for every provider until the on-machine entry test is recorded.
pub const VERIFICATION: VerificationStatus = VerificationStatus::Partial;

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
    /// Name used inside sentences (GameBusy detail etc.).
    short: &'static str,
    /// What the user scans with (used in guidance and the AwaitingClient hint).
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
        short: "哔哩哔哩",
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
        short: "小米",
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
        short: "华为",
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
        short: "OPPO",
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
        short: "vivo",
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
        short: "荣耀",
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
        short: "4399",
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
        short: "应用宝（QQ 登录）",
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
        short: "应用宝（微信登录）",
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
        short: "九游",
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
        short: "360",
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
        short: "百度",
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
        short: "联想",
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
        short: "果盘",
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

const COMMON_CHANNEL_LIMITATIONS: [&str; 4] = [
    "电脑端无法代替手机端扫码",
    "夜函无法得知客户端当前登录的账号",
    "不提供免扫码",
    "社区资料称部分渠道可能无法登录 PC 版（未经官方证实）",
];

const OFFICIAL_LIMITATIONS: [&str; 5] = [
    "夜函无法得知客户端当前登录的账号",
    "客户端是否沿用上次登录由客户端决定，夜函不保存也不读取任何凭据",
    "切换账号需在客户端内完成，夜函不会显示「已切换」",
    "登录结果只能由你在夜函中确认",
    "PC 端如何区分安卓与 iOS 角色未经实号验证",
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
            "打开登录界面",
            "点击「继续登录」，夜函会直接启动第五人格 PC 客户端；若 Windows 询问是否允许更改，请选择「是」，然后等待出现登录界面。",
        ),
        step(
            "用网易账号登录",
            "在客户端登录界面用手机号、邮箱或网易账号登录。若客户端沿用了上次的登录，请先核对界面显示的账号是否为本档案。",
        ),
        step(
            "核对角色平台",
            "官服的安卓角色与 iOS 角色彼此独立。PC 端如何区分两者尚未实号验证，请以客户端界面为准，按档案备注进入对应平台的角色。",
        ),
        step(
            "切换账号",
            "在客户端内注销或切换当前账号，再用目标网易账号登录；夜函只切换本地档案，不会替你切号。",
        ),
        step(
            "登录过期时",
            "客户端提示需重新登录时，在夜函点击「客户端提示需重新登录」，再在客户端内重新登录；进入游戏后点击「我已进入游戏」。",
        ),
    ]
}

fn channel_guide(row: &ChannelRow) -> Vec<GuideStep> {
    let scan_with = row.scan_with;
    let mut guide = vec![
        step(
            "打开登录界面",
            "点击「继续登录」，夜函会直接启动第五人格 PC 客户端；若 Windows 询问是否允许更改，请选择「是」，然后等待出现登录界面。",
        ),
        step(
            "选择扫码登录",
            "在客户端登录界面选择扫码登录，电脑上会显示二维码。进入哪个渠道取决于你用哪个渠道版手机客户端扫码；夜函不会显示、保存或识别这个二维码。",
        ),
        step(
            "用手机扫码",
            format!(
                "在手机上打开已登录目标账号的{scan_with}，用其扫码功能扫描电脑上的二维码并在手机上确认。"
            ),
        ),
        step(
            "切换账号",
            format!(
                "先在手机端{scan_with}切换到目标账号，再在电脑客户端退出当前账号，重新扫码。"
            ),
        ),
        step(
            "二维码或登录过期时",
            "在电脑客户端刷新二维码后重新扫描；若客户端提示需重新登录，在夜函点击「客户端提示需重新登录」再按提示操作。",
        ),
    ];
    if row.channel == ChannelId::Baidu {
        guide[2].detail.push_str("仅旧版百度渠道账号适用。");
    }
    guide
}

fn channel_row(channel: ChannelId) -> &'static ChannelRow {
    CHANNELS
        .iter()
        .find(|r| r.channel == channel)
        .expect("every ChannelId has a catalog row")
}

/// Short name for use inside sentences (e.g. `百度` rather than `百度（旧版）`).
pub fn short_name(provider: ProviderRef) -> &'static str {
    match provider {
        ProviderRef::Official => "网易官服",
        ProviderRef::Channel { channel } => channel_row(channel).short,
    }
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
        verification: VERIFICATION,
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
        verification: VERIFICATION,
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
