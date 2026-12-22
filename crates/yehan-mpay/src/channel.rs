//! Channel (渠道服) accounts scanned with a phone in NetEase's login window. The window
//! returns a session for them, while the game expects a one-time code; `confirm` in
//! `yehan-channels` turns one into the other.

use yehan_channels::confirm::{confirm, Handover};
use yehan_channels::http::WinHttp;
use yehan_channels::{Packet, Result};

use crate::component::SignIn;

/// Fields a phone sends when it confirms a scan, taken from the scanned session.
fn packet(s: &SignIn) -> Packet {
    let ext = s.ext_json();
    let e = |k: &str| ext.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let channel = s.scan_channel();
    let fields = [
        ("user_id", s.uid.as_str()),
        ("token", &s.token),
        ("login_channel", &channel),
        ("udid", e("src_udid")),
        ("app_channel", e("src_app_channel")),
        ("sdk_version", e("src_jf_game_id")),
        ("jf_game_id", e("src_jf_game_id")),
        ("pay_channel", e("src_pay_channel")),
        ("extra_data", ""),
        ("extra_unisdk_data", e("extra_unisdk_data")),
        ("gv", "157"),
        ("gvn", "1.5.80"),
        ("cv", "a1.5.0"),
    ];
    Packet(fields.map(|(k, v)| (k.to_owned(), v.to_owned())).to_vec())
}

pub fn hand_over(s: &SignIn) -> Result<Handover> {
    confirm(&WinHttp, &s.device_id, &packet(s), &|wait| {
        std::thread::sleep(wait);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_uses_the_scanned_session() {
        let s = SignIn {
            uid: "u1".into(),
            token: "t1".into(),
            ext: r#"{"src_app_channel":"bilibili_sdk","src_udid":"d","src_jf_game_id":"g","src_pay_channel":"p","extra_unisdk_data":"x+y"}"#.into(),
            ..SignIn::default()
        };
        let p = packet(&s);
        assert_eq!(p.get("login_channel"), Some("bilibili_sdk"));
        assert_eq!(p.get("user_id"), Some("u1"));
        assert_eq!(p.get("jf_game_id"), Some("g"));
        assert_eq!(p.get("extra_unisdk_data"), Some("x+y"));
        assert_eq!(p.get("extra_data"), Some(""));
    }
}
