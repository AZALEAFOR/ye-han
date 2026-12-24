use std::fs;
use std::path::Path;

use rusqlite::Connection;
use yehan_core::contract::*;
use yehan_store::{Store, StoreError, KEEP_BACKUPS, SCHEMA_VERSION};

const T0: i64 = 1_766_400_000_000;

fn official(remark: &str) -> ProfileInput {
    ProfileInput {
        remark: remark.into(),
        note: None,
        mode: ServerMode::Official,
        channel: None,
        role_platform: Some(RolePlatform::Android),
        avatar: AvatarKind::Raven,
        avatar_image: None,
    }
}

fn channel(remark: &str, c: ChannelId) -> ProfileInput {
    ProfileInput {
        remark: remark.into(),
        note: None,
        mode: ServerMode::Channel,
        channel: Some(c),
        role_platform: None,
        avatar: AvatarKind::Lantern,
        avatar_image: None,
    }
}

fn open(dir: &Path) -> (Store, DataHealth) {
    Store::open(dir).expect("open")
}

fn invalid<T: std::fmt::Debug>(r: Result<T, StoreError>) {
    match r {
        Err(StoreError::Invalid(_)) => {}
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn fresh_open_is_healthy_and_crud_works() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, health) = open(tmp.path());
    assert_eq!(health, DataHealth::Healthy);
    assert!(!s.is_read_only());
    assert!(s.path().ends_with("yehan.db"));
    assert!(s.list_profiles().unwrap().is_empty());
    assert_eq!(s.settings().unwrap(), Settings::default());

    let a = s.create_profile(official("  主号  "), T0).unwrap();
    assert_eq!(a.remark, "主号");
    assert_eq!(a.id.len(), 26);
    assert_eq!(a.sort_order, 0);
    assert_eq!((a.created_at, a.updated_at), (T0, T0));
    assert_eq!(a.role_platform, Some(RolePlatform::Android));
    let mut input = channel("B站小号", ChannelId::Bilibili);
    input.note = Some("  每日签到  ".into());
    let b = s.create_profile(input, T0 + 1).unwrap();
    assert_eq!(b.note.as_deref(), Some("每日签到"));
    assert_eq!(b.sort_order, 1);

    assert_eq!(s.get_profile(&a.id).unwrap(), a);
    let ids: Vec<_> = s
        .list_profiles()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![a.id.clone(), b.id.clone()]);

    let mut edit = channel("B站大号", ChannelId::Bilibili);
    edit.note = Some("   ".into());
    edit.role_platform = Some(RolePlatform::Ios);
    let b2 = s.update_profile(&b.id, edit, T0 + 5).unwrap();
    assert_eq!(b2.remark, "B站大号");
    assert_eq!(b2.note, None, "empty note becomes None");
    assert_eq!(b2.role_platform, Some(RolePlatform::Ios));
    assert_eq!(b2.updated_at, T0 + 5);
    assert_eq!(b2.created_at, T0 + 1);

    s.mark_confirmed(&a.id, T0 + 9).unwrap();
    assert_eq!(
        s.get_profile(&a.id).unwrap().last_confirmed_at,
        Some(T0 + 9)
    );
    assert!(matches!(
        s.mark_confirmed("nope", 1),
        Err(StoreError::NotFound)
    ));
    assert!(matches!(s.get_profile("nope"), Err(StoreError::NotFound)));
    assert!(matches!(
        s.update_profile("nope", official("x"), 1),
        Err(StoreError::NotFound)
    ));

    // persisted across reopen
    drop(s);
    let (s, health) = open(tmp.path());
    assert_eq!(health, DataHealth::Healthy);
    assert_eq!(s.list_profiles().unwrap().len(), 2);
}

#[test]
fn remark_and_note_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());

    let cjk24 = "夜".repeat(24);
    assert_eq!(
        s.create_profile(official(&cjk24), T0).unwrap().remark,
        cjk24
    );
    invalid(s.create_profile(official(&"夜".repeat(25)), T0));
    // padding does not count
    s.create_profile(official(&format!("  {}  ", "月".repeat(24))), T0)
        .unwrap();
    // emoji count as chars, not bytes
    s.create_profile(official(&"🌙".repeat(24)), T0).unwrap();
    invalid(s.create_profile(official(&"🌙".repeat(25)), T0));
    invalid(s.create_profile(official(""), T0));
    invalid(s.create_profile(official("   \t "), T0));
    invalid(s.create_profile(official("　　"), T0)); // ideographic spaces
    invalid(s.create_profile(official("a\u{0007}b"), T0));
    invalid(s.create_profile(official("a\nb"), T0));

    let mut n = official("说明");
    n.note = Some("字".repeat(200));
    s.create_profile(n, T0).unwrap();
    let mut n = official("说明2");
    n.note = Some("字".repeat(201));
    invalid(s.create_profile(n, T0));
    let mut n = official("说明3");
    n.note = Some("第一行\n第二行".into());
    assert!(s.create_profile(n, T0).is_ok());

    // mode / channel consistency
    let mut bad = official("官服带渠道");
    bad.channel = Some(ChannelId::Huawei);
    invalid(s.create_profile(bad, T0));
    let mut bad = channel("渠道无渠道", ChannelId::Huawei);
    bad.channel = None;
    invalid(s.create_profile(bad, T0));
    // role platform is allowed for channel profiles too
    let mut ok = channel("渠道带平台", ChannelId::Oppo);
    ok.role_platform = Some(RolePlatform::Ios);
    assert_eq!(
        s.create_profile(ok, T0).unwrap().role_platform,
        Some(RolePlatform::Ios)
    );
}

#[test]
fn same_remark_on_different_channels() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    s.create_profile(channel("小号", ChannelId::Bilibili), T0)
        .unwrap();
    s.create_profile(channel("小号", ChannelId::Xiaomi), T0)
        .unwrap();
    s.create_profile(official("小号"), T0).unwrap();
    invalid(s.create_profile(channel("小号", ChannelId::Bilibili), T0));
    invalid(s.create_profile(channel(" 小号 ", ChannelId::Bilibili), T0));
    assert_eq!(s.list_profiles().unwrap().len(), 3);
}

#[test]
fn soft_delete_restore_purge() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let a = s.create_profile(official("一"), T0).unwrap();
    let b = s.create_profile(official("二"), T0 + 1).unwrap();
    let c = s.create_profile(official("三"), T0 + 2).unwrap();

    let removed = s.remove_profile(&a.id, T0 + 10).unwrap();
    assert_eq!(removed.deleted_at, Some(T0 + 10));
    assert!(matches!(s.get_profile(&a.id), Err(StoreError::NotFound)));
    assert!(matches!(
        s.remove_profile(&a.id, T0 + 11),
        Err(StoreError::NotFound)
    ));
    assert_eq!(s.list_profiles().unwrap().len(), 2);
    s.remove_profile(&b.id, T0 + 20).unwrap();
    let rm: Vec<_> = s
        .list_removed()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(
        rm,
        vec![b.id.clone(), a.id.clone()],
        "most recently removed first"
    );

    // restore goes to the end of the order
    let back = s.restore_profile(&a.id, T0 + 30).unwrap();
    assert_eq!(back.deleted_at, None);
    let live: Vec<_> = s
        .list_profiles()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(live, vec![c.id.clone(), a.id.clone()]);
    invalid(s.restore_profile(&a.id, T0 + 31));
    assert!(matches!(
        s.restore_profile("missing", 1),
        Err(StoreError::NotFound)
    ));

    // purge only removed rows older than the cutoff
    assert!(s.purge_removed(T0 + 20).unwrap().is_empty());
    assert_eq!(s.purge_removed(T0 + 21).unwrap(), vec![b.id.clone()]);
    assert!(s.list_removed().unwrap().is_empty());
    assert!(matches!(
        s.restore_profile(&b.id, 1),
        Err(StoreError::NotFound)
    ));
    assert_eq!(s.list_profiles().unwrap().len(), 2);
}

#[test]
fn an_account_added_again_is_not_offered_for_restoring() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let removed = |s: &Store| -> Vec<_> {
        let list = s.list_removed().unwrap();
        list.into_iter().map(|p| p.id).collect()
    };
    // Removed and added again twice, always under the same name.
    let old = s.create_profile(channel("122", ChannelId::Oppo), T0);
    let old = old.unwrap().id;
    s.remove_profile(&old, T0 + 1).unwrap();
    let newer = s.create_profile(channel("122", ChannelId::Oppo), T0 + 2);
    let newer = newer.unwrap().id;
    assert!(removed(&s).is_empty(), "122 is there again");
    s.remove_profile(&newer, T0 + 3).unwrap();
    assert_eq!(
        removed(&s),
        std::slice::from_ref(&newer),
        "one row for one account"
    );
    s.restore_profile(&newer, T0 + 4).unwrap();
    assert!(removed(&s).is_empty(), "122 is there again");
    invalid(s.restore_profile(&old, T0 + 5));

    // The same name elsewhere is another account.
    let other = s.create_profile(channel("122", ChannelId::Vivo), T0 + 6);
    let other = other.unwrap().id;
    let official = s.create_profile(official("122"), T0 + 7).unwrap().id;
    s.remove_profile(&other, T0 + 8).unwrap();
    s.remove_profile(&official, T0 + 9).unwrap();
    assert_eq!(removed(&s), [official, other]);

    // With another name for the live one, the old one can be restored.
    s.update_profile(&newer, channel("大号", ChannelId::Oppo), T0 + 10)
        .unwrap();
    assert!(removed(&s).contains(&old));
    s.restore_profile(&old, T0 + 11).unwrap();
}

/// 0.1.0 knows nothing of pictures and only writes the row of the profile.
#[test]
fn a_built_in_avatar_chosen_in_0_1_0_replaces_the_picture() {
    let picture = "data:image/webp;base64,UklGRiQAAABXRUJQAAAA==".to_owned();
    let with = |remark: &str| ProfileInput {
        avatar_image: Some(picture.clone()),
        ..official(remark)
    };
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let changed = s.create_profile(with("主号"), T0).unwrap().id;
    let renamed = s.create_profile(with("小号"), T0).unwrap().id;
    let path = s.path().to_owned();
    drop(s);

    let old = Connection::open(&path).unwrap();
    let edit = "UPDATE profiles SET remark = ?2, avatar = ?3, updated_at = 9 WHERE id = ?1";
    old.execute(edit, [&changed, "主号", "moon"]).unwrap();
    old.execute(edit, [&renamed, "新名字", "raven"]).unwrap();
    drop(old);

    let (s, health) = open(tmp.path());
    assert_eq!(health, DataHealth::Healthy);
    let p = s.get_profile(&changed).unwrap();
    assert_eq!((p.avatar, p.avatar_image), (AvatarKind::Moon, None));
    let p = s.get_profile(&renamed).unwrap();
    assert_eq!(
        (p.remark.as_str(), p.avatar_image),
        ("新名字", Some(picture))
    );
}

#[test]
fn own_avatar_pictures() {
    let picture = |fill: &str| format!("data:image/webp;base64,UklGRiQAAABXRUJQ{fill}==");
    let with = |remark: &str, image: String| ProfileInput {
        avatar_image: Some(image),
        ..official(remark)
    };
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let p = s.create_profile(with("主号", picture("AAAA")), T0).unwrap();
    assert_eq!(p.avatar_image, Some(picture("AAAA")));
    assert_eq!(p.avatar, AvatarKind::Raven);
    let plain = s.create_profile(official("小号"), T0).unwrap();
    assert_eq!(plain.avatar_image, None);

    // Another picture; kept through removing, restoring and a restart.
    let edited = s.update_profile(&p.id, with("主号", picture("BBBB")), T0 + 1);
    assert_eq!(edited.unwrap().avatar_image, Some(picture("BBBB")));
    s.remove_profile(&p.id, T0 + 2).unwrap();
    assert_eq!(
        s.list_removed().unwrap()[0].avatar_image,
        Some(picture("BBBB"))
    );
    s.restore_profile(&p.id, T0 + 3).unwrap();
    drop(s);
    let (mut s, health) = open(tmp.path());
    assert_eq!(health, DataHealth::Healthy, "no new schema version");
    let found = s.get_profile(&p.id).unwrap();
    assert_eq!(found.avatar_image, Some(picture("BBBB")));

    // Another built-in one below it changes nothing.
    let moon = |image| ProfileInput {
        avatar: AvatarKind::Moon,
        avatar_image: image,
        ..official("主号")
    };
    let kept = s.update_profile(&p.id, moon(Some(picture("BBBB"))), T0 + 4);
    assert_eq!(kept.unwrap().avatar_image, Some(picture("BBBB")));

    // Back to a built-in one.
    s.update_profile(&p.id, official("主号"), T0 + 4).unwrap();
    assert_eq!(s.get_profile(&p.id).unwrap().avatar_image, None);

    // Only pictures, and no huge ones.
    for bad in [
        String::new(),
        "https://example.com/a.webp".into(),
        "data:image/svg+xml;base64,UklGRiQAAABXRUJQAAAA".into(),
        "data:image/webp;base64,PHN2ZyB4bWxucz0iaHR0cDov".into(),
        picture("AA\"A"),
        picture(&"A".repeat(yehan_store::AVATAR_IMAGE_MAX)),
    ] {
        invalid(s.update_profile(&p.id, with("主号", bad), T0 + 5));
    }

    // Goes away with its profile, and only then.
    s.update_profile(&p.id, with("主号", picture("CCCC")), T0 + 6)
        .unwrap();
    s.update_profile(&plain.id, with("小号", picture("DDDD")), T0 + 6)
        .unwrap();
    s.remove_profile(&p.id, T0 + 7).unwrap();
    s.purge_removed(T0 + 8).unwrap();
    let kept: Vec<String> = {
        let conn = Connection::open(s.path()).unwrap();
        let sql = "SELECT key FROM meta WHERE key LIKE 'avatar:%'";
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    assert_eq!(kept, [format!("avatar:{}", plain.id)]);
}

#[test]
fn background_pictures() {
    let picture = |fill: &str| format!("data:image/webp;base64,UklGRiQAAABXRUJQ{fill}==");
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let a = s.create_profile(official("主号"), T0).unwrap().id;
    let b = s.create_profile(official("小号"), T0).unwrap().id;
    assert_eq!(s.cards().unwrap(), []);

    s.set_card(&a, Some(&picture("AAAA"))).unwrap();
    s.set_card(&a, Some(&picture("BBBB"))).unwrap();
    let card = |id: &str, fill: &str| ProfileCard {
        profile_id: id.into(),
        image: picture(fill),
        position: 50,
    };
    assert_eq!(s.cards().unwrap(), [card(&a, "BBBB")]);

    // Editing the profile leaves it alone; removing hides it until the profile is back.
    s.update_profile(&a, official("改名"), T0 + 1).unwrap();
    s.remove_profile(&a, T0 + 2).unwrap();
    assert_eq!(s.cards().unwrap(), []);
    assert!(matches!(s.set_card(&a, None), Err(StoreError::NotFound)));
    s.restore_profile(&a, T0 + 3).unwrap();
    drop(s);
    let (mut s, health) = open(tmp.path());
    assert_eq!(health, DataHealth::Healthy, "no new schema version");
    assert_eq!(s.cards().unwrap(), [card(&a, "BBBB")]);

    invalid(s.set_card(&a, Some("https://example.com/a.webp")));
    invalid(s.set_card(&a, Some(&picture(&"A".repeat(yehan_store::CARD_IMAGE_MAX)))));
    s.set_card(&b, Some(&picture("CCCC"))).unwrap();
    s.set_card(&b, None).unwrap();
    // Where a wide one is looked at stays with it, and starts again with the next.
    s.set_card_position(&a, 7).unwrap();
    assert_eq!(s.cards().unwrap()[0].position, 7);
    s.set_card_position(&a, 255).unwrap();
    assert_eq!(s.cards().unwrap()[0].position, 100);
    s.set_card(&a, Some(&picture("BBBB"))).unwrap();
    assert_eq!(s.cards().unwrap(), [card(&a, "BBBB")]);

    // Goes away for good with its profile.
    s.remove_profile(&a, T0 + 4).unwrap();
    s.purge_removed(T0 + 5).unwrap();
    let conn = Connection::open(s.path()).unwrap();
    let sql = "SELECT count(*) FROM meta WHERE key LIKE 'card:%'";
    assert_eq!(conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn reorder_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let a = s.create_profile(official("a"), T0).unwrap().id;
    let b = s.create_profile(official("b"), T0).unwrap().id;
    let c = s.create_profile(official("c"), T0).unwrap().id;
    let gone = s.create_profile(official("d"), T0).unwrap().id;
    s.remove_profile(&gone, T0).unwrap();

    s.reorder(&[c.clone(), a.clone(), b.clone()]).unwrap();
    let ids: Vec<_> = s
        .list_profiles()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![c.clone(), a.clone(), b.clone()]);

    invalid(s.reorder(&[c.clone(), a.clone()]));
    invalid(s.reorder(&[c.clone(), a.clone(), b.clone(), gone.clone()]));
    invalid(s.reorder(&[c.clone(), a.clone(), a.clone()]));
    invalid(s.reorder(&[c.clone(), a.clone(), "unknown".to_string()]));
    invalid(s.reorder(&[]));
    // failed reorders changed nothing
    let ids: Vec<_> = s
        .list_profiles()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![c, a, b]);
}

#[test]
fn record_selection_is_atomic_and_complete() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let off = s.create_profile(official("官服"), T0).unwrap();
    let bili = s
        .create_profile(channel("B站", ChannelId::Bilibili), T0)
        .unwrap();

    let settings = s
        .record_selection(
            &Selection {
                mode: ServerMode::Official,
                profile_id: Some(off.id.clone()),
                channel: None,
            },
            T0 + 100,
        )
        .unwrap();
    assert_eq!(settings.last_mode, ServerMode::Official);
    assert_eq!(
        settings.last_official_profile.as_deref(),
        Some(off.id.as_str())
    );
    assert!(settings.recent_channels.is_empty());
    assert_eq!(
        s.get_profile(&off.id).unwrap().last_selected_at,
        Some(T0 + 100)
    );

    let settings = s
        .record_selection(
            &Selection {
                mode: ServerMode::Channel,
                profile_id: Some(bili.id.clone()),
                channel: None,
            },
            T0 + 200,
        )
        .unwrap();
    assert_eq!(settings.last_mode, ServerMode::Channel);
    assert_eq!(
        settings.last_channel_profile.as_deref(),
        Some(bili.id.as_str())
    );
    assert_eq!(
        settings.last_official_profile.as_deref(),
        Some(off.id.as_str())
    );
    assert_eq!(settings.recent_channels, vec![ChannelId::Bilibili]);
    assert_eq!(
        s.get_profile(&bili.id).unwrap().last_selected_at,
        Some(T0 + 200)
    );
    assert_eq!(s.settings().unwrap(), settings);

    // guest channel selections; recent list dedupes and caps at 6
    for (i, c) in [
        ChannelId::Xiaomi,
        ChannelId::Huawei,
        ChannelId::Oppo,
        ChannelId::Vivo,
        ChannelId::Honor,
        ChannelId::M4399,
        ChannelId::Huawei,
    ]
    .into_iter()
    .enumerate()
    {
        s.record_selection(
            &Selection {
                mode: ServerMode::Channel,
                profile_id: None,
                channel: Some(c),
            },
            T0 + 300 + i as i64,
        )
        .unwrap();
    }
    let st = s.settings().unwrap();
    assert_eq!(st.last_channel_profile, None);
    assert_eq!(st.last_channel_guest, Some(ChannelId::Huawei));
    assert_eq!(
        st.recent_channels,
        vec![
            ChannelId::Huawei,
            ChannelId::M4399,
            ChannelId::Honor,
            ChannelId::Vivo,
            ChannelId::Oppo,
            ChannelId::Xiaomi,
        ]
    );

    // A rejected selection changes nothing at all (settings + profile row).
    let before_settings = s.settings().unwrap();
    let before_profile = s.get_profile(&off.id).unwrap();
    invalid(s.record_selection(
        &Selection {
            mode: ServerMode::Channel,
            profile_id: Some(off.id.clone()),
            channel: None,
        },
        T0 + 999,
    ));
    invalid(s.record_selection(
        &Selection {
            mode: ServerMode::Channel,
            profile_id: Some(bili.id.clone()),
            channel: Some(ChannelId::Qq),
        },
        T0 + 999,
    ));
    assert!(matches!(
        s.record_selection(
            &Selection {
                mode: ServerMode::Official,
                profile_id: Some("missing".into()),
                channel: None,
            },
            T0 + 999,
        ),
        Err(StoreError::NotFound)
    ));
    assert_eq!(s.settings().unwrap(), before_settings);
    assert_eq!(s.get_profile(&off.id).unwrap(), before_profile);
    assert_eq!(
        s.get_profile(&bili.id).unwrap().last_selected_at,
        Some(T0 + 200)
    );
}

#[test]
fn restore_selection_drops_removed_profiles() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    assert_eq!(s.restore_selection().unwrap(), Selection::default());

    let off = s.create_profile(official("官服"), T0).unwrap();
    let vivo = s
        .create_profile(channel("vivo号", ChannelId::Vivo), T0)
        .unwrap();
    s.record_selection(
        &Selection {
            mode: ServerMode::Channel,
            profile_id: None,
            channel: Some(ChannelId::Qq),
        },
        T0,
    )
    .unwrap();
    s.record_selection(
        &Selection {
            mode: ServerMode::Official,
            profile_id: Some(off.id.clone()),
            channel: None,
        },
        T0,
    )
    .unwrap();
    s.record_selection(
        &Selection {
            mode: ServerMode::Channel,
            profile_id: Some(vivo.id.clone()),
            channel: Some(ChannelId::Vivo),
        },
        T0,
    )
    .unwrap();
    assert_eq!(
        s.restore_selection().unwrap(),
        Selection {
            mode: ServerMode::Channel,
            profile_id: Some(vivo.id.clone()),
            channel: Some(ChannelId::Vivo),
        }
    );

    s.remove_profile(&vivo.id, T0 + 1).unwrap();
    let st = s.settings().unwrap();
    assert_eq!(st.last_channel_profile, None, "reference cleared on remove");
    assert_eq!(st.last_official_profile.as_deref(), Some(off.id.as_str()));
    assert_eq!(
        s.restore_selection().unwrap(),
        Selection {
            mode: ServerMode::Channel,
            profile_id: None,
            channel: Some(ChannelId::Qq),
        }
    );

    s.remove_profile(&off.id, T0 + 2).unwrap();
    s.record_selection(
        &Selection {
            mode: ServerMode::Official,
            profile_id: None,
            channel: None,
        },
        T0,
    )
    .unwrap();
    assert_eq!(s.restore_selection().unwrap(), Selection::default());

    // A dangling reference written behind the store's back is also dropped.
    drop(s);
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    conn.execute(
        "UPDATE settings SET value = '\"01JFAKEFAKEFAKEFAKEFAKEFAK\"' WHERE key = 'last_official_profile'",
        [],
    )
    .unwrap();
    drop(conn);
    let (s, _) = open(tmp.path());
    assert_eq!(s.restore_selection().unwrap().profile_id, None);
}

#[test]
fn mode_change_clears_stale_last_reference() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let p = s.create_profile(official("会变"), T0).unwrap();
    s.record_selection(
        &Selection {
            mode: ServerMode::Official,
            profile_id: Some(p.id.clone()),
            channel: None,
        },
        T0,
    )
    .unwrap();
    s.update_profile(&p.id, channel("会变", ChannelId::Uc), T0 + 1)
        .unwrap();
    assert_eq!(s.settings().unwrap().last_official_profile, None);
}

#[test]
fn settings_defaults_patch_and_invalid_values() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let st = s
        .update_settings(SettingsPatch {
            close_behavior: Some(CloseBehavior::Tray),
            theme: Some(ThemePref::Light),
            motion: Some(MotionPref::Reduced),
            first_run_done: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(st.close_behavior, CloseBehavior::Tray);
    assert_eq!(st.theme, ThemePref::Light);
    assert_eq!(st.motion, MotionPref::Reduced);
    assert!(st.first_run_done);
    assert!(st.network_check && st.update_check, "untouched defaults");
    let off = SettingsPatch {
        update_check: Some(false),
        ..Default::default()
    };
    assert!(!s.update_settings(off).unwrap().update_check);

    let st = s
        .set_game_dir(Some("  D:\\Games\\第五人格 PC\\dwrg  "))
        .unwrap();
    assert_eq!(st.game_dir.as_deref(), Some("D:\\Games\\第五人格 PC\\dwrg"));
    assert_eq!(s.set_game_dir(Some("  ")).unwrap().game_dir, None);
    s.set_game_dir(Some("E:\\x")).unwrap();
    assert_eq!(s.set_game_dir(None).unwrap().game_dir, None);

    // Corrupt individual values and unknown channels from a newer build.
    drop(s);
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    conn.execute_batch(
        "INSERT OR REPLACE INTO settings VALUES ('theme', '\"sepia\"');
         INSERT OR REPLACE INTO settings VALUES ('motion', 'not json');
         INSERT OR REPLACE INTO settings VALUES ('recent_channels', '[\"bilibili\",\"future_store\",\"qq\",\"bilibili\"]');
         INSERT OR REPLACE INTO settings VALUES ('last_channel_guest', '\"future_store\"');
         INSERT OR REPLACE INTO settings VALUES ('some_future_key', '{\"a\":1}');",
    )
    .unwrap();
    drop(conn);
    let (s, _) = open(tmp.path());
    let st = s.settings().unwrap();
    assert_eq!(st.theme, ThemePref::Dark);
    assert_eq!(st.motion, MotionPref::System);
    assert_eq!(st.close_behavior, CloseBehavior::Tray);
    assert_eq!(st.recent_channels, vec![ChannelId::Bilibili, ChannelId::Qq]);
    assert_eq!(st.last_channel_guest, None);
}

#[test]
fn unknown_stored_values_do_not_crash() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let p = s.create_profile(official("正常"), T0).unwrap();
    drop(s);
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    conn.execute_batch(&format!(
        "INSERT INTO profiles (id, remark, mode, channel, avatar, sort_order, created_at, updated_at)
           VALUES ('A', '未来渠道', 'channel', 'future_store', 'moon', 5, 1, 1);
         INSERT INTO profiles (id, remark, mode, channel, role_platform, avatar, sort_order, created_at, updated_at)
           VALUES ('B', '未来头像', 'official', NULL, 'harmony', 'dragon', 6, 1, 1);
         UPDATE profiles SET avatar = 'dragon' WHERE id = '{}';",
        p.id
    ))
    .unwrap();
    drop(conn);
    let (s, _) = open(tmp.path());
    let list = s.list_profiles().unwrap();
    let ids: Vec<_> = list.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec![p.id.as_str(), "B"], "unknown channel row skipped");
    assert!(list.iter().all(|p| p.avatar == AvatarKind::Moon));
    assert_eq!(list[1].role_platform, None);
    assert!(matches!(s.get_profile("A"), Err(StoreError::NotFound)));
}

#[test]
fn corrupt_file_is_preserved_and_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let garbage: Vec<u8> = (0..8192u32).map(|i| (i * 7 + 13) as u8).collect();
    fs::write(tmp.path().join("yehan.db"), &garbage).unwrap();

    let (mut s, health) = open(tmp.path());
    let preserved = match health {
        DataHealth::RecoveredFromCorrupt { preserved } => preserved,
        other => panic!("expected RecoveredFromCorrupt, got {other:?}"),
    };
    assert!(preserved.starts_with("yehan.db.corrupt-"), "{preserved}");
    assert_eq!(
        fs::read(tmp.path().join(&preserved)).unwrap(),
        garbage,
        "never deleted or altered"
    );
    assert!(!s.is_read_only());
    s.create_profile(official("新的"), T0).unwrap();
    drop(s);
    assert_eq!(open(tmp.path()).1, DataHealth::Healthy);
}

#[test]
fn newer_schema_opens_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let p = s.create_profile(official("旧数据"), T0).unwrap();
    drop(s);
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    drop(conn);
    let before = fs::read(tmp.path().join("yehan.db")).unwrap();

    let (mut s, health) = open(tmp.path());
    assert_eq!(
        health,
        DataHealth::NewerVersion {
            found: SCHEMA_VERSION + 1,
            supported: SCHEMA_VERSION
        }
    );
    assert!(s.is_read_only());
    // reads still work
    assert_eq!(s.list_profiles().unwrap().len(), 1);
    assert!(s.settings().is_ok());
    assert!(s.restore_selection().is_ok());
    // every write is rejected
    let ro = |r: Result<(), StoreError>| assert!(matches!(r, Err(StoreError::ReadOnly)), "{r:?}");
    ro(s.create_profile(official("x"), T0).map(|_| ()));
    ro(s.update_profile(&p.id, official("y"), T0).map(|_| ()));
    ro(s.remove_profile(&p.id, T0).map(|_| ()));
    ro(s.restore_profile(&p.id, T0).map(|_| ()));
    ro(s.purge_removed(T0).map(|_| ()));
    ro(s.reorder(std::slice::from_ref(&p.id)));
    ro(s.mark_confirmed(&p.id, T0));
    ro(s.record_selection(&Selection::default(), T0).map(|_| ()));
    ro(s.update_settings(SettingsPatch::default()).map(|_| ()));
    ro(s.set_game_dir(Some("C:\\x")).map(|_| ()));
    assert_eq!(StoreError::ReadOnly.code(), "read_only");
    drop(s);
    assert_eq!(
        fs::read(tmp.path().join("yehan.db")).unwrap(),
        before,
        "file untouched"
    );
}

#[test]
fn migration_from_v0_writes_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    conn.execute_batch("CREATE TABLE legacy(x TEXT); INSERT INTO legacy VALUES ('keep');")
        .unwrap();
    drop(conn);

    let (s, health) = open(tmp.path());
    let backup = match health {
        DataHealth::Migrated {
            from_version: 0,
            to_version,
            backup,
        } => {
            assert_eq!(to_version, SCHEMA_VERSION);
            backup
        }
        other => panic!("expected Migrated, got {other:?}"),
    };
    assert!(backup.starts_with("yehan-v0-"), "{backup}");
    let copy = Connection::open(s.backup_dir().join(&backup)).unwrap();
    let x: String = copy
        .query_row("SELECT x FROM legacy", [], |r| r.get(0))
        .unwrap();
    assert_eq!(x, "keep");
    let v: i64 = copy
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 0);
    let listed = s.list_backups().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].schema_version, 0);
}

#[test]
fn failed_migration_leaves_file_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    // A conflicting table makes step 0→1 fail midway.
    conn.execute_batch("CREATE TABLE meta(k TEXT); INSERT INTO meta VALUES ('old');")
        .unwrap();
    drop(conn);
    assert!(matches!(Store::open(tmp.path()), Err(StoreError::Db(_))));
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 0);
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'profiles'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0, "no half-applied schema");
    let k: String = conn
        .query_row("SELECT k FROM meta", [], |r| r.get(0))
        .unwrap();
    assert_eq!(k, "old");
    assert_eq!(fs::read_dir(tmp.path().join("backups")).unwrap().count(), 1);
}

#[test]
fn chinese_and_space_path() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("测试 目录").join("夜函 数据");
    let (mut s, health) = open(&dir);
    assert_eq!(health, DataHealth::Healthy);
    assert!(dir.join("yehan.db").is_file());
    let p = s
        .create_profile(channel("华为 账号", ChannelId::Huawei), T0)
        .unwrap();
    let b = s.backup_now("manual", T0).unwrap();
    assert!(dir.join("backups").join(&b.file_name).is_file());
    s.remove_profile(&p.id, T0 + 1).unwrap();
    let health = s.restore_backup(&b.file_name, T0 + 2).unwrap();
    assert_eq!(health, DataHealth::Healthy);
    assert_eq!(s.list_profiles().unwrap()[0].id, p.id);
    drop(s);
    let (s, _) = open(&dir);
    assert_eq!(s.list_profiles().unwrap().len(), 1);
}

#[test]
fn backups_keep_ten_and_list_newest_first() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    s.create_profile(official("x"), T0).unwrap();
    for i in 0..13 {
        let info = s.backup_now("manual", T0 + i * 1000).unwrap();
        assert_eq!(info.created_at, T0 + i * 1000);
        assert_eq!(info.schema_version, SCHEMA_VERSION);
        assert!(info.size_bytes > 0);
    }
    // same timestamp twice gets a unique name
    let dup = s.backup_now("Manual Copy", T0 + 12_000).unwrap();
    assert_ne!(dup.file_name, format!("yehan-manual-{}.db", T0 + 12_000));
    assert!(dup.file_name.starts_with("yehan-manual_copy-"));

    let list = s.list_backups().unwrap();
    assert_eq!(list.len(), KEEP_BACKUPS);
    assert!(list.windows(2).all(|w| w[0].created_at >= w[1].created_at));
    assert_eq!(list.last().unwrap().created_at, T0 + 4000);
    let on_disk = fs::read_dir(s.backup_dir()).unwrap().count();
    assert_eq!(on_disk, KEEP_BACKUPS);
}

#[test]
fn restore_backup_validates_and_round_trips() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let a = s.create_profile(official("备份前"), T0).unwrap();
    let b = s.backup_now("manual", T0).unwrap();
    s.create_profile(official("备份后"), T0 + 1).unwrap();

    for bad in [
        "..\\x",
        "..\\x.db",
        "../yehan.db",
        "C:\\Windows\\x.db",
        "sub\\x.db",
        "yehan.db:ads",
        "",
    ] {
        invalid(s.restore_backup(bad, T0 + 2));
    }
    invalid(s.restore_backup("missing.db", T0 + 2));
    // a corrupt backup is refused before anything is touched
    fs::write(
        s.backup_dir().join("broken-1766400000001.db"),
        b"definitely not sqlite",
    )
    .unwrap();
    invalid(s.restore_backup("broken-1766400000001.db", T0 + 3));
    assert_eq!(s.list_profiles().unwrap().len(), 2);

    let health = s.restore_backup(&b.file_name, T0 + 5).unwrap();
    assert_eq!(health, DataHealth::Healthy);
    let ids: Vec<_> = s
        .list_profiles()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![a.id]);
    // the replaced state was itself backed up
    assert!(s
        .list_backups()
        .unwrap()
        .iter()
        .any(|x| x.file_name.starts_with("yehan-pre_restore-")));
    // the store is usable afterwards
    s.create_profile(official("恢复后"), T0 + 6).unwrap();
}

#[test]
fn restore_backup_recovers_from_newer_version() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    s.create_profile(official("可恢复"), T0).unwrap();
    let b = s.backup_now("upgrade", T0).unwrap();
    drop(s);
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    let (mut s, health) = open(tmp.path());
    assert!(matches!(health, DataHealth::NewerVersion { found: 99, .. }));
    let health = s.restore_backup(&b.file_name, T0 + 1).unwrap();
    assert_eq!(health, DataHealth::Healthy);
    assert!(!s.is_read_only());
    assert!(
        s.list_backups()
            .unwrap()
            .iter()
            .any(|x| x.schema_version == 99),
        "newer DB preserved as a backup"
    );
}

#[test]
fn running_clients_survive_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = Store::open(tmp.path()).unwrap();
    let p = s.create_profile(official("晚枫"), T0).unwrap();
    assert!(s.running().is_empty());
    let clients = vec![yehan_store::RunningClient {
        pid: 42,
        since: T0,
        selection: Selection {
            mode: p.mode,
            profile_id: Some(p.id),
            channel: p.channel,
        },
    }];
    s.set_running(&clients).unwrap();
    drop(s);
    let (s, _) = Store::open(tmp.path()).unwrap();
    assert_eq!(s.running(), clients);
}

/// Nothing of a failed restore stays behind, and the store still works on `remark`.
fn assert_unharmed(s: &mut Store, dir: &Path, remark: &str) {
    let list = s.list_profiles().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].remark, remark);
    let p = s.create_profile(official("之后"), T0 + 50).unwrap();
    s.remove_profile(&p.id, T0 + 51).unwrap();
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["backups", "yehan.db"]);
}

#[test]
fn a_backup_that_cannot_be_migrated_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    s.create_profile(official("原来"), T0).unwrap();
    s.backup_now("manual", T0).unwrap();
    let name = format!("yehan-old-{T0}.db");
    let conn = Connection::open(s.backup_dir().join(&name)).unwrap();
    // A conflicting table makes step 0→1 fail midway.
    conn.execute_batch("CREATE TABLE meta(k TEXT);").unwrap();
    drop(conn);
    let failed = s.restore_backup(&name, T0 + 1);
    assert!(matches!(failed, Err(StoreError::Db(_))), "{failed:?}");
    assert_unharmed(&mut s, tmp.path(), "原来");
}

#[test]
fn a_failed_restore_stays_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    s.create_profile(official("原来"), T0).unwrap();
    let name = format!("yehan-old-{T0}.db");
    fs::create_dir_all(s.backup_dir()).unwrap();
    let conn = Connection::open(s.backup_dir().join(&name)).unwrap();
    conn.execute_batch("CREATE TABLE meta(k TEXT);").unwrap();
    drop((s, conn));
    let conn = Connection::open(tmp.path().join("yehan.db")).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    let (mut s, _) = open(tmp.path());
    assert!(s.restore_backup(&name, T0 + 1).is_err());
    assert!(s.is_read_only());
    assert_eq!(s.list_profiles().unwrap().len(), 1);
}

#[test]
fn a_newer_backup_is_restored_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    s.create_profile(official("较新"), T0).unwrap();
    let b = s.backup_now("manual", T0).unwrap();
    let conn = Connection::open(s.backup_dir().join(&b.file_name)).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    let health = s.restore_backup(&b.file_name, T0 + 1).unwrap();
    assert!(matches!(health, DataHealth::NewerVersion { found: 99, .. }));
    assert!(s.is_read_only());
    assert_eq!(s.list_profiles().unwrap().len(), 1);
}

#[cfg(windows)]
#[test]
fn a_database_file_in_use_elsewhere_fails_the_restore_only() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let b = s.backup_now("manual", T0).unwrap();
    s.create_profile(official("原来"), T0).unwrap();
    // Others may read and write, but not rename or delete.
    let holder = fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .open(s.path())
        .unwrap();
    let failed = s.restore_backup(&b.file_name, T0 + 1);
    assert!(matches!(failed, Err(StoreError::Io(_))), "{failed:?}");
    assert_unharmed(&mut s, tmp.path(), "原来");

    drop(holder);
    s.restore_backup(&b.file_name, T0 + 2).unwrap();
    assert!(s.list_profiles().unwrap().is_empty());
}

#[test]
fn knows_live_and_removed_profiles() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = open(tmp.path());
    let p = s.create_profile(official("主号"), T0).unwrap();
    assert!(s.knows(&p.id).unwrap());
    s.remove_profile(&p.id, T0 + 1).unwrap();
    assert!(s.knows(&p.id).unwrap());
    s.purge_removed(T0 + 2).unwrap();
    assert!(!s.knows(&p.id).unwrap());
    // A row this build cannot show still owns its folder.
    let conn = Connection::open(s.path()).unwrap();
    conn.execute_batch(
        "INSERT INTO profiles (id, remark, mode, channel, avatar, sort_order, created_at, updated_at)
           VALUES ('A', '未来渠道', 'channel', 'future_store', 'moon', 5, 1, 1);",
    )
    .unwrap();
    assert!(s.knows("A").unwrap());
}
