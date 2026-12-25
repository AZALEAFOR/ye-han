//! Provider catalog invariants.

use std::collections::HashSet;
use yehan_core::providers::{account_name, catalog, closing_page, find, is_over, scan_only};
use yehan_core::*;

const ALL_KINDS: [CapabilityKind; 6] = [
    CapabilityKind::SelectChannel,
    CapabilityKind::OpenAuth,
    CapabilityKind::ReuseSession,
    CapabilityKind::PickAccount,
    CapabilityKind::Reauth,
    CapabilityKind::ConfirmResult,
];

#[test]
fn catalog_has_official_then_fifteen_channels_in_order() {
    let c = catalog();
    assert_eq!(c.len(), 16);
    assert_eq!(c[0].provider, ProviderRef::Official);
    assert_eq!(c[0].display_name, "网易官服");
    assert_eq!(c[0].monogram, "网");
    assert_eq!(c[0].route, LoginRoute::ClientAccount);
    assert_eq!(c[0].category, ProviderCategory::OfficialServer);
    for alias in ["官服", "网易", "netease", "wy", "guanfu", "gf"] {
        assert!(c[0].aliases.iter().any(|a| a == alias), "{alias}");
    }
    let channels: Vec<ProviderRef> = c[1..].iter().map(|p| p.provider).collect();
    let expected: Vec<ProviderRef> = ChannelId::ALL
        .iter()
        .map(|&channel| ProviderRef::Channel { channel })
        .collect();
    assert_eq!(channels, expected);
    let names: Vec<&str> = c[1..].iter().map(|p| p.display_name.as_str()).collect();
    assert_eq!(
        names,
        [
            "哔哩哔哩",
            "小米",
            "华为",
            "OPPO",
            "vivo",
            "荣耀",
            "4399",
            "应用宝 · QQ",
            "应用宝 · 微信",
            "九游/UC",
            "360",
            "百度（旧版）",
            "联想",
            "果盘",
            "一号玩家"
        ]
    );
}

#[test]
fn ids_are_unique_and_match_keys() {
    let c = catalog();
    let ids: HashSet<&str> = c.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids.len(), c.len());
    for p in &c {
        assert_eq!(p.id, p.provider.key());
        assert_eq!(find(p.provider).as_ref(), Some(p));
    }
}

#[test]
fn every_provider_has_six_capabilities_once_each() {
    for p in catalog() {
        assert_eq!(p.capabilities.len(), 6, "{}", p.id);
        for kind in ALL_KINDS {
            let n = p.capabilities.iter().filter(|c| c.kind == kind).count();
            assert_eq!(n, 1, "{} {kind:?}", p.id);
        }
        for cap in &p.capabilities {
            assert!(!cap.evidence.trim().is_empty(), "{} {:?}", p.id, cap.kind);
        }
    }
}

/// Only what has been tried with a real account may say so.
#[test]
fn nothing_untried_is_claimed() {
    for p in catalog() {
        let level = |kind| {
            p.capabilities
                .iter()
                .find(|c| c.kind == kind)
                .unwrap()
                .level
        };
        let results = [
            level(CapabilityKind::ReuseSession),
            level(CapabilityKind::ConfirmResult),
        ];
        match p.provider {
            ProviderRef::Official => {
                assert_eq!(p.verification, VerificationStatus::Verified);
                assert_eq!(results, [CapabilityLevel::Direct; 2]);
                // Two accounts of one player side by side have not been seen yet.
                let pick = level(CapabilityKind::PickAccount);
                assert_eq!(pick, CapabilityLevel::Unverified);
            }
            // Scanned with a real account on 2026-12-23.
            ProviderRef::Channel {
                channel: ChannelId::Ewan,
            } => {
                assert_eq!(p.verification, VerificationStatus::Verified);
                assert_eq!(results, [CapabilityLevel::Direct; 2]);
                // Nobody has waited for the end of the three days yet.
                let reauth = p
                    .capabilities
                    .iter()
                    .find(|c| c.kind == CapabilityKind::Reauth);
                assert!(reauth.unwrap().evidence.contains("待实号验证"));
            }
            ProviderRef::Channel { .. } => {
                assert_eq!(p.verification, VerificationStatus::ImplementedUnverified);
                assert_eq!(results, [CapabilityLevel::Unverified; 2], "{}", p.id);
                let text = "渠道登录尚未用真实渠道账号验证";
                assert!(p.limitations.iter().any(|l| l == text), "{}", p.id);
            }
        }
    }
}

#[test]
fn routes_categories_and_applicability() {
    let v634: HashSet<ChannelId> = [ChannelId::Baidu, ChannelId::Lenovo, ChannelId::Guopan]
        .into_iter()
        .collect();
    for p in catalog() {
        match p.provider {
            ProviderRef::Official => {
                assert_eq!(
                    p.applicability,
                    Applicability::Confirmed {
                        evidence: "本机已安装第五人格 PC 客户端".into()
                    }
                );
                assert!(p
                    .limitations
                    .iter()
                    .any(|l| l == "选择安卓或 iOS 角色在游戏内完成"));
            }
            ProviderRef::Channel {
                channel: ChannelId::Ewan,
            } => {
                assert_eq!(p.route, LoginRoute::ChannelScan);
                assert_eq!(p.category, ProviderCategory::Publisher);
                assert!(matches!(p.applicability, Applicability::Confirmed { .. }));
                assert!(p.limitations.iter().any(|l| l.contains("三天")));
            }
            ProviderRef::Channel { channel } => {
                assert_eq!(p.route, LoginRoute::ChannelAccount, "{}", p.id);
                let expected_category = match channel {
                    ChannelId::Qq | ChannelId::Wechat => ProviderCategory::LoginMethod,
                    _ => ProviderCategory::Publisher,
                };
                assert_eq!(p.category, expected_category, "{}", p.id);
                match &p.applicability {
                    Applicability::Confirmed { evidence } => {
                        assert!(evidence.contains("assets/cloudRes.json"), "{}", p.id);
                        assert_eq!(
                            evidence.contains("v6.3.4"),
                            v634.contains(&channel),
                            "{}",
                            p.id
                        );
                    }
                    other => panic!("{} not confirmed: {other:?}", p.id),
                }
                let yyb = matches!(channel, ChannelId::Qq | ChannelId::Wechat);
                let only_yyb = "只用于应用宝渠道服的角色；官服不支持 QQ 或微信登录";
                assert_eq!(p.limitations.iter().any(|l| l == only_yyb), yyb);
                if channel == ChannelId::Wechat {
                    assert!(p
                        .limitations
                        .iter()
                        .any(|l| l == "微信登录在多设备上可能互相顶号"));
                }
                for l in [
                    "渠道改动登录方式后，需要更新夜函才能继续登录",
                    "社区资料称部分渠道可能无法登录 PC 版（未经官方证实）",
                ] {
                    assert!(p.limitations.iter().any(|x| x == l), "{} {l}", p.id);
                }
            }
        }
    }
}

#[test]
fn guides_have_three_to_five_specific_steps() {
    for p in catalog() {
        assert!((3..=5).contains(&p.guide.len()), "{}", p.id);
        for s in &p.guide {
            assert!(!s.title.is_empty() && !s.detail.is_empty(), "{}", p.id);
        }
        assert!(
            !p.monogram.is_empty() && p.monogram.chars().count() <= 2,
            "{}",
            p.id
        );
        assert!(!p.limitations.is_empty(), "{}", p.id);
        if let ProviderRef::Channel { .. } = p.provider {
            let account = account_name(p.provider).unwrap();
            assert!(
                p.guide.iter().any(|s| s.detail.contains(account)),
                "{} guide must name the account",
                p.id
            );
        }
    }
    assert_eq!(account_name(ProviderRef::Official), None);
}

#[test]
fn only_ewan_has_to_be_scanned() {
    for p in catalog() {
        let scan = p.route == LoginRoute::ChannelScan;
        assert_eq!(scan_only(p.provider).is_some(), scan, "{}", p.id);
        assert_eq!(scan, p.id == "channel:ewan", "{}", p.id);
        // Nobody is sent to a login page that does not exist.
        let text = p.guide.iter().any(|s| s.detail.contains("登录页"));
        assert!(!(scan && text));
    }
}

/// 小米 ended on 2 March 2026, 果盘 ends on 24 February 2027, both at 15:00 in China.
#[test]
fn only_these_channels_end() {
    const HOUR: i64 = 3_600_000;
    for p in catalog() {
        let ProviderRef::Channel { channel } = p.provider else {
            assert!(p.closing.is_none() && !is_over(p.provider, i64::MAX));
            continue;
        };
        let expected = match channel {
            // 07:00 UTC, in hours since 1970: days * 24 + 7.
            ChannelId::Xiaomi => Some((20_514 * 24 + 7, "2026 年 3 月 2 日")),
            ChannelId::Guopan => Some((20_873 * 24 + 7, "2027 年 2 月 24 日")),
            _ => None,
        };
        let found = p.closing.as_ref().map(|c| (c.ends_at / HOUR, &*c.day));
        assert_eq!(found, expected, "{}", p.id);
        assert_eq!(closing_page(channel).is_some(), expected.is_some());
        let Some(c) = &p.closing else {
            assert!(!is_over(p.provider, i64::MAX));
            continue;
        };
        assert_eq!(c.ends_at % HOUR, 0);
        assert!(!is_over(p.provider, c.ends_at - 1));
        assert!(is_over(p.provider, c.ends_at));
        assert!(p.limitations[0].starts_with(&c.day), "{}", p.id);
    }
}

#[test]
fn provider_info_serializes_snake_case() {
    let p = find(ProviderRef::Channel {
        channel: ChannelId::Qq,
    })
    .unwrap();
    let json = serde_json::to_string(&p).unwrap();
    for needle in [
        "\"id\":\"channel:qq\"",
        "\"category\":\"login_method\"",
        "\"route\":\"channel_account\"",
        "\"kind\":\"select_channel\"",
        "\"level\":\"user_action\"",
        "\"level\":\"unverified\"",
        "\"verification\":\"implemented_unverified\"",
        "\"state\":\"confirmed\"",
    ] {
        assert!(json.contains(needle), "missing {needle}");
    }
    let back: ProviderInfo = serde_json::from_str(&json).unwrap();
    assert_eq!(back, p);
}

/// The interface preview (`src/dev/mockBackend.ts`) and the UI tests show the real texts.
/// After editing the catalog: `$env:YEHAN_BLESS=1; cargo test -p yehan-core --test providers`.
#[test]
fn interface_preview_has_the_same_catalog() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/dev/providers.json");
    let expected = serde_json::to_string_pretty(&catalog()).unwrap() + "\n";
    if std::env::var_os("YEHAN_BLESS").is_some() {
        std::fs::write(path, &expected).unwrap();
    }
    let found = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        found == expected,
        "src/dev/providers.json is outdated; run with YEHAN_BLESS=1"
    );
}
