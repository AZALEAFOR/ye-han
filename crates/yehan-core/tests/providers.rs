//! Provider catalog invariants.

use std::collections::HashSet;
use yehan_core::providers::{catalog, find, scan_with, short_name};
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
fn catalog_has_official_then_fourteen_channels_in_order() {
    let c = catalog();
    assert_eq!(c.len(), 15);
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
            "果盘"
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
            if cap.level == CapabilityLevel::Direct {
                assert_eq!(cap.kind, CapabilityKind::SelectChannel, "{}", p.id);
                assert_eq!(p.provider, ProviderRef::Official, "{}", p.id);
            }
        }
        let level = |kind| {
            p.capabilities
                .iter()
                .find(|c| c.kind == kind)
                .unwrap()
                .level
        };
        // Nothing confirms a login automatically; the user does.
        assert_eq!(
            level(CapabilityKind::ConfirmResult),
            CapabilityLevel::UserAction,
            "{}",
            p.id
        );
        // Not yet verified on this machine.
        assert_eq!(
            level(CapabilityKind::OpenAuth),
            CapabilityLevel::Unverified,
            "{}",
            p.id
        );
        assert_eq!(
            level(CapabilityKind::ReuseSession),
            CapabilityLevel::Unverified,
            "{}",
            p.id
        );
    }
}

#[test]
fn nothing_claims_verified() {
    for p in catalog() {
        assert_ne!(p.verification, VerificationStatus::Verified, "{}", p.id);
        assert_eq!(p.verification, VerificationStatus::Partial);
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("\"verified\""), "{json}");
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
                    .any(|l| l == "PC 端如何区分安卓与 iOS 角色未经实号验证"));
            }
            ProviderRef::Channel { channel } => {
                assert_eq!(p.route, LoginRoute::MobileScan, "{}", p.id);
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
                if channel == ChannelId::Wechat {
                    assert!(p
                        .limitations
                        .iter()
                        .any(|l| l == "微信登录在多设备上可能互相顶号"));
                }
                for l in [
                    "电脑端无法代替手机端扫码",
                    "夜函无法得知客户端当前登录的账号",
                    "不提供免扫码",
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
            let scan = scan_with(p.provider).unwrap();
            assert!(
                p.guide.iter().any(|s| s.detail.contains(&scan)),
                "{} guide must name what to scan with",
                p.id
            );
        }
    }
    assert_eq!(scan_with(ProviderRef::Official), None);
    assert_eq!(
        short_name(ProviderRef::Channel {
            channel: ChannelId::Baidu
        }),
        "百度"
    );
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
        "\"route\":\"mobile_scan\"",
        "\"kind\":\"select_channel\"",
        "\"level\":\"user_action\"",
        "\"level\":\"unverified\"",
        "\"verification\":\"partial\"",
        "\"state\":\"confirmed\"",
    ] {
        assert!(json.contains(needle), "missing {needle}");
    }
    let back: ProviderInfo = serde_json::from_str(&json).unwrap();
    assert_eq!(back, p);
}
