//! Taking the accounts to another computer.

use std::path::Path;

use serde_json::{json, Value};
use yehan_core::contract::*;
use yehan_store::{Store, StoreError};

const T0: i64 = 1_766_400_000_000;

fn open(dir: &Path) -> Store {
    Store::open(dir).expect("open").0
}

fn picture(fill: &str) -> String {
    format!("data:image/webp;base64,UklGRiQAAABXRUJQ{fill}==")
}

fn account(remark: &str, channel: Option<ChannelId>) -> ProfileInput {
    ProfileInput {
        remark: remark.into(),
        note: None,
        mode: match channel {
            None => ServerMode::Official,
            Some(_) => ServerMode::Channel,
        },
        channel,
        role_platform: Some(RolePlatform::Ios),
        avatar: AvatarKind::Quill,
        avatar_image: None,
    }
}

fn names(s: &Store) -> Vec<String> {
    let list = s.list_profiles().unwrap();
    list.into_iter().map(|p| p.remark).collect()
}

fn refused(s: &mut Store, text: &str) -> String {
    match s.import_accounts(text, T0) {
        Err(StoreError::Invalid(m)) => m,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn accounts_arrive_on_another_computer_as_they_were() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut from = open(old.path());
    let a = from.create_profile(account("甲", None), T0).unwrap();
    let b = ProfileInput {
        note: Some("第一行\n第二行 \"引号\"".into()),
        avatar_image: Some(picture("AAAA")),
        ..account("乙", Some(ChannelId::Bilibili))
    };
    let b = from.create_profile(b, T0).unwrap();
    let gone = from.create_profile(account("已移除", None), T0).unwrap();
    from.remove_profile(&gone.id, T0).unwrap();
    from.set_card(&b.id, Some(&picture("BBBB"))).unwrap();
    from.set_card_position(&b.id, 12).unwrap();
    from.reorder(&[b.id.clone(), a.id.clone()]).unwrap();
    from.mark_confirmed(&a.id, T0).unwrap();
    let (text, count) = from.export_accounts(T0).unwrap();
    assert_eq!(count, 2);
    assert!(!text.contains("已移除") && !text.contains(&a.id));

    let mut to = open(new.path());
    to.create_profile(account("本来就有", None), T0).unwrap();
    let done = to.import_accounts(&text, T0 + 5).unwrap();
    assert_eq!((done.added, done.skipped, done.unreadable), (2, 0, 0));
    assert_eq!(names(&to), ["本来就有", "乙", "甲"]);
    let got = to.list_profiles().unwrap();
    assert_eq!(got[1].note, b.note);
    assert_eq!(got[1].channel, Some(ChannelId::Bilibili));
    assert_eq!(got[1].role_platform, Some(RolePlatform::Ios));
    assert_eq!(got[1].avatar, AvatarKind::Quill);
    assert_eq!(got[1].avatar_image, b.avatar_image);
    assert_ne!(
        got[1].id, b.id,
        "sign-ins are kept by id and do not come along"
    );
    assert_eq!(got[2].last_confirmed_at, None);
    let cards = to.cards().unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(
        (&cards[0].profile_id, &cards[0].image, cards[0].position),
        (&got[1].id, &picture("BBBB"), 12)
    );
    assert_eq!(to.list_backups().unwrap().len(), 1, "the state before it");
}

#[test]
fn what_is_here_stays_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = open(tmp.path());
    let a = s.create_profile(account("甲", None), T0).unwrap();
    s.create_profile(account("乙", None), T0).unwrap();
    let (text, _) = s.export_accounts(T0).unwrap();
    let edited = ProfileInput {
        note: Some("后来写的".into()),
        ..account("甲", None)
    };
    let edited = s.update_profile(&a.id, edited, T0 + 1).unwrap();

    let again = s.import_accounts(&text, T0 + 2).unwrap();
    assert_eq!((again.added, again.skipped), (0, 2));
    assert_eq!(s.get_profile(&a.id).unwrap(), edited);
    assert!(s.list_backups().unwrap().is_empty(), "nothing to undo");

    // The same name on another server is another account; twice in a file is one.
    let mut file: Value = serde_json::from_str(&text).unwrap();
    let twin = json!({ "remark": "甲", "note": null, "mode": "channel", "channel": "bilibili", "role_platform": null, "avatar": "moon" });
    file["accounts"] = json!([twin, twin]);
    let twice = s.import_accounts(&file.to_string(), T0 + 3).unwrap();
    assert_eq!((twice.added, twice.skipped), (1, 1));
    assert_eq!(names(&s), ["甲", "乙", "甲"]);
}

#[test]
fn only_whole_accounts_of_our_own_files_are_taken() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = open(tmp.path());
    for text in [
        "",
        "不是",
        "[]",
        "{}",
        r#"{"format":"other","version":1,"accounts":[]}"#,
    ] {
        refused(&mut s, text);
    }
    for bad in [json!(null), json!(0), json!("1")] {
        let file = json!({ "format": "yehan-accounts", "version": bad, "accounts": [] });
        refused(&mut s, &file.to_string());
    }
    let newer = json!({ "format": "yehan-accounts", "version": 2, "accounts": {} });
    assert!(refused(&mut s, &newer.to_string()).contains("先更新夜函"));

    let entry = |change: Value| {
        let mut e = json!({ "remark": "甲", "note": null, "mode": "official", "channel": null, "role_platform": "ios", "avatar": "moon", "added_later": 1 });
        for (k, v) in change.as_object().unwrap() {
            e[k] = v.clone();
        }
        e
    };
    let file = json!({
        "format": "yehan-accounts",
        "version": 1,
        "accounts": [
            entry(json!({ "remark": "好的" })),
            entry(json!({ "remark": "  " })),
            entry(json!({ "remark": "未知渠道", "mode": "channel", "channel": "someday" })),
            entry(json!({ "remark": "缺渠道", "mode": "channel" })),
            entry(json!({ "remark": "坏头像", "avatar_image": "data:image/svg+xml,<svg/>" })),
            entry(json!({ "remark": "坏背景", "card": "https://example.com/a.webp" })),
            7,
        ],
    });
    // As Notepad may save it.
    let done = s.import_accounts(&format!("\u{feff}{file}"), T0).unwrap();
    assert_eq!((done.added, done.skipped, done.unreadable), (1, 0, 6));
    assert_eq!(names(&s), ["好的"]);
}
