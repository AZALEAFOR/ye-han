//! Channel (渠道服) accounts. The login component returns a session for them, while the
//! game expects a one-time QR code. So a fresh QR sign-in is created and confirmed with
//! that session, the way the channel's mobile client confirms a scan; the game then
//! exchanges the code itself. Sequence and fields as documented by idv-login 6.3.4
//! (`fever_bridge.py`, `channelmgr.py`, GPL-3.0).

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::component::{SignIn, GAME_ID, LAUNCHER_CHANNEL};
use crate::http::{self, HttpError};

const API: &str = "/mpay/api/qrcode/";
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(30);
/// "This QR code belongs to another game": the answer names the right one.
const OTHER_GAME: i64 = 1424;

#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    #[error(transparent)]
    Http(#[from] HttpError),
    #[error("渠道登录被拒绝（{0}）")]
    Refused(i64),
    #[error("渠道登录返回的内容不完整")]
    Incomplete,
    #[error("渠道登录确认超时")]
    TimedOut,
}

impl ChannelError {
    pub fn code(&self) -> i32 {
        match self {
            Self::Http(HttpError::Os(c) | HttpError::Status(c)) => *c as i32,
            Self::Http(HttpError::Body) | Self::Incomplete => -2,
            Self::Refused(c) => *c as i32,
            Self::TimedOut => -3,
        }
    }
}

fn accepted(v: Value) -> Result<Value, ChannelError> {
    match v.get("code").and_then(Value::as_i64) {
        Some(code) if code != 0 => Err(ChannelError::Refused(code)),
        _ => Ok(v),
    }
}

/// Fields a phone sends when it confirms a scan.
fn confirmation<'a>(s: &'a SignIn, ext: &'a Value, channel: &'a str) -> Vec<(&'a str, &'a str)> {
    let e = |k: &str| ext.get(k).and_then(Value::as_str).unwrap_or("");
    vec![
        ("user_id", &s.uid),
        ("token", &s.token),
        ("login_channel", channel),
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
    ]
}

/// Returns `(login_channel, code)` for the game.
pub fn confirm(s: &SignIn) -> Result<(String, String), ChannelError> {
    let ext = s.ext_json();
    let channel = s.scan_channel();
    let pid = std::process::id().to_string();
    let base = [
        ("game_id", GAME_ID),
        ("device_id", s.device_id.as_str()),
        ("app_channel", LAUNCHER_CHANNEL),
        ("app_mode", "2"),
        ("app_type", "games"),
        ("arch", "win_x64"),
        ("cv", "c4.10.0"),
        ("qrcode_channel_type", "2"),
        ("is_remember", "2"),
        ("is_outer_browser_open", "1"),
        ("process_id", pid.as_str()),
    ];
    let created = accepted(http::get(&format!("{API}create_login"), &base)?)?;
    let uuid = created
        .get("uuid")
        .and_then(Value::as_str)
        .ok_or(ChannelError::Incomplete)?;
    let interval = created
        .get("query_interval")
        .and_then(Value::as_f64)
        .unwrap_or(1.0);

    let scan = |game: &str| {
        http::get(
            &format!("{API}scan"),
            &[
                ("uuid", uuid),
                ("login_channel", &channel),
                ("app_channel", &channel),
                ("pay_channel", &channel),
                ("game_id", game),
                ("gv", "157"),
                ("gvn", "1.5.80"),
                ("cv", "a1.5.0"),
            ],
        )
    };
    let mut game = GAME_ID.to_owned();
    let mut answer = scan(&game)?;
    if answer.get("code").and_then(Value::as_i64) == Some(OTHER_GAME) {
        game = answer
            .pointer("/game/id")
            .and_then(Value::as_str)
            .ok_or(ChannelError::Incomplete)?
            .to_owned();
        answer = scan(&game)?;
    }
    accepted(answer)?;

    let mut form = confirmation(s, &ext, &channel);
    form.push(("uuid", uuid));
    form.push(("game_id", &game));
    accepted(http::post(&format!("{API}confirm_login"), &form)?)?;

    let deadline = Instant::now() + CONFIRM_TIMEOUT;
    let mut status = 0i64;
    while Instant::now() < deadline {
        let current = status.to_string();
        let mut query = base.to_vec();
        query.push(("uuid", uuid));
        query.push(("curr_status", &current));
        let data = accepted(http::get(&format!("{API}query"), &query)?)?;
        status = data
            .pointer("/qrcode/status")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        match status {
            0 | 1 => std::thread::sleep(Duration::from_secs_f64(interval.clamp(0.3, 5.0))),
            2 => {
                let field = |k: &str| {
                    data.pointer(&format!("/login_info/{k}"))
                        .and_then(Value::as_str)
                        .filter(|v| !v.is_empty())
                        .map(str::to_owned)
                };
                return field("login_channel")
                    .zip(field("code"))
                    .ok_or(ChannelError::Incomplete);
            }
            other => return Err(ChannelError::Refused(other)),
        }
    }
    Err(ChannelError::TimedOut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_uses_the_scanned_session() {
        let s = SignIn {
            uid: "u1".into(),
            token: "t1".into(),
            ext: r#"{"src_app_channel":"bilibili_sdk","src_udid":"d","src_jf_game_id":"g","src_pay_channel":"p","extra_unisdk_data":"x+y"}"#.into(),
            ..SignIn::default()
        };
        let ext = s.ext_json();
        let channel = s.scan_channel();
        assert_eq!(channel, "bilibili_sdk");
        let form = confirmation(&s, &ext, &channel);
        let get = |k: &str| form.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        assert_eq!(get("user_id"), Some("u1"));
        assert_eq!(get("jf_game_id"), Some("g"));
        assert_eq!(get("extra_unisdk_data"), Some("x+y"));
        assert_eq!(get("extra_data"), Some(""));
    }

    #[test]
    fn refusals_carry_the_server_code() {
        assert!(matches!(
            accepted(serde_json::json!({"code": 1351})),
            Err(ChannelError::Refused(1351))
        ));
        assert!(accepted(serde_json::json!({"code": 0})).is_ok());
        assert!(accepted(serde_json::json!({"uuid": "a"})).is_ok());
    }
}
