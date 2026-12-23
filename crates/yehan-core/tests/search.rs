//! Provider / profile search and client-log classification.

use yehan_core::providers::catalog;
use yehan_core::search::{normalize, search_profiles, search_providers};
use yehan_core::*;

fn ids(query: &str) -> Vec<String> {
    let c = catalog();
    search_providers(&c, query)
        .into_iter()
        .map(|p| p.id.clone())
        .collect()
}

#[test]
fn empty_or_blank_query_returns_all_in_order() {
    let all: Vec<String> = catalog().into_iter().map(|p| p.id).collect();
    assert_eq!(ids(""), all);
    assert_eq!(ids("   "), all);
    assert_eq!(ids("\u{3000}"), all);
}

#[test]
fn aliases_names_and_initials_match() {
    let cases: &[(&str, &str)] = &[
        ("官服", "official"),
        ("netease", "official"),
        ("GF", "official"),
        ("网易", "official"),
        ("哔哩哔哩", "channel:bilibili"),
        ("Bilibili", "channel:bilibili"),
        ("bili", "channel:bilibili"),
        ("B站", "channel:bilibili"),
        ("blbl", "channel:bilibili"),
        ("bz", "channel:bilibili"),
        ("xiaomi", "channel:xiaomi"),
        ("xm", "channel:xiaomi"),
        ("huawei", "channel:huawei"),
        ("hw", "channel:huawei"),
        ("荣耀", "channel:honor"),
        ("rongyao", "channel:honor"),
        ("ry", "channel:honor"),
        ("九游", "channel:uc"),
        ("UC", "channel:uc"),
        ("jy", "channel:uc"),
        ("jiuyou", "channel:uc"),
        ("qihoo", "channel:qihoo"),
        ("百度", "channel:baidu"),
        ("bd", "channel:baidu"),
        ("lenovo", "channel:lenovo"),
        ("lx", "channel:lenovo"),
        ("果盘", "channel:guopan"),
        ("gp", "channel:guopan"),
        ("一号玩家", "channel:ewan"),
        ("益玩", "channel:ewan"),
        ("yhwj", "channel:ewan"),
        ("１号玩家", "channel:ewan"),
        ("m4399", "channel:m4399"),
        ("微信", "channel:wechat"),
        ("wx", "channel:wechat"),
        ("weixin", "channel:wechat"),
        ("tencent", "channel:qq"),
        ("tencent", "channel:wechat"),
        ("应用宝", "channel:qq"),
        ("yyb", "channel:wechat"),
        ("myapp", "channel:qq"),
        ("OPPO", "channel:oppo"),
        ("vivo", "channel:vivo"),
    ];
    for (q, id) in cases {
        let got = ids(q);
        assert!(got.iter().any(|g| g == id), "{q} → {got:?}");
    }
}

#[test]
fn full_width_and_case_are_normalised() {
    assert_eq!(normalize("ＢＩＬＩ"), "bili");
    assert_eq!(normalize("  Ｍ４３９９ "), "m4399");
    assert_eq!(normalize("百度（旧版）"), "百度(旧版)");
    assert!(ids("ＢＩＬＩ").contains(&"channel:bilibili".to_string()));
    assert!(ids("４３９９").contains(&"channel:m4399".to_string()));
    assert!(ids("ＱＱ").contains(&"channel:qq".to_string()));
    assert!(ids(" b 站 ").contains(&"channel:bilibili".to_string()));
    assert!(ids("百度(旧版)").contains(&"channel:baidu".to_string()));
}

#[test]
fn exact_single_results() {
    assert_eq!(ids("360"), vec!["channel:qihoo"]);
    assert_eq!(ids("果盘"), vec!["channel:guopan"]);
    assert_eq!(ids("联想"), vec!["channel:lenovo"]);
    assert!(ids("zzzz-no-such").is_empty());
}

fn profile(id: &str, remark: &str, mode: ServerMode, channel: Option<ChannelId>) -> Profile {
    Profile {
        id: id.into(),
        remark: remark.into(),
        note: None,
        mode,
        channel,
        role_platform: None,
        avatar: AvatarKind::Moon,
        avatar_image: None,
        sort_order: 0,
        created_at: 0,
        updated_at: 0,
        last_selected_at: None,
        last_confirmed_at: None,
        deleted_at: None,
    }
}

#[test]
fn profile_search_by_remark_and_provider() {
    let c = catalog();
    let mut deleted = profile("4", "大号", ServerMode::Official, None);
    deleted.deleted_at = Some(1);
    let ps = vec![
        profile("1", "大号", ServerMode::Official, None),
        profile(
            "2",
            "Night Owl",
            ServerMode::Channel,
            Some(ChannelId::Xiaomi),
        ),
        profile("3", "小号", ServerMode::Channel, Some(ChannelId::Bilibili)),
        deleted,
    ];
    let hit = |q: &str| -> Vec<String> {
        search_profiles(&ps, &c, q)
            .into_iter()
            .map(|p| p.id.clone())
            .collect()
    };
    assert_eq!(hit(""), vec!["1", "2", "3"]);
    assert_eq!(hit("大号"), vec!["1"]);
    assert_eq!(hit("night"), vec!["2"]);
    assert_eq!(hit("no"), vec!["2"]);
    assert_eq!(hit("xm"), vec!["2"]);
    assert_eq!(hit("b站"), vec!["3"]);
    assert_eq!(hit("官服"), vec!["1"]);
}
