//! The last step of every channel login. The game wants the one-time code of a QR
//! sign-in, so one is created here and confirmed the way the channel's phone app would.
//! Upstream: `fever_bridge.py` (`_request_channel_qrcode_ticket`) and `channelmgr.py`
//! (`simulate_scan`, `simulate_confirm`).
//!
//! Registering a computer, creating the sign-in and scanning it need no account and were
//! checked against the real service on 2026-12-22. Confirming works as well: a scanned
//! 一号玩家 account got into the game with it on 2026-12-23.

use std::time::Duration;

use serde_json::Value;

use crate::codec::quote;
use crate::http::{Http, Request};
use crate::{Error, Packet, Result};

const HOST: &str = "https://service.mkey.163.com";
/// The PC game towards NetEase's login service.
pub const GAME_ID: &str = "aecfrt3rmaaaaajl-g-h55";
/// Channel of the launcher platform.
pub const LAUNCHER_CHANNEL: &str = "a50_sdk_cn";
const VERSION: &str = "c4.10.0";
/// "This QR code belongs to another game": the answer names the right one.
const OTHER_GAME: i64 = 1424;
/// "用户登录已失效": the service does not know this computer (any more).
const UNKNOWN_DEVICE: i64 = 1311;
const TRIES: u32 = 30;

pub struct Handover {
    pub login_channel: String,
    pub code: String,
}

fn accepted(step: &'static str, answer: Value) -> Result<Value> {
    match answer.get("code").and_then(Value::as_i64) {
        Some(code) if code != 0 => Err(Error::Refused { step, code }),
        _ => Ok(answer),
    }
}

fn ask(http: &dyn Http, step: &'static str, request: Request) -> Result<Value> {
    let answer = http.send(&request).map_err(|e| e.at(step))?;
    // Errors come as JSON with a 4xx status: their code says more than the status.
    match answer.json() {
        Ok(v) if answer.ok() || v.get("code").is_some() => Ok(v),
        _ if !answer.ok() => Err(Error::Refused {
            step,
            code: answer.status.into(),
        }),
        _ => Err(Error::Unexpected { step }),
    }
}

/// Make this computer known to the login service; returns its device id. `unique` is any
/// random text. No account is involved.
pub fn register(http: &dyn Http, unique: &str) -> Result<String> {
    const STEP: &str = "netease.device";
    let url = format!("{HOST}/mpay/games/{GAME_ID}/devices");
    let request = Request::post(&url).form(&[
        ("app_channel", LAUNCHER_CHANNEL),
        ("app_mode", "2"),
        ("app_type", "games"),
        ("arch", "win_x64"),
        ("cv", VERSION),
        ("mcount_app_key", ""),
        ("mcount_transaction_id", ""),
        ("process_id", &std::process::id().to_string()),
        ("sv", "10.0.19045"),
        ("updater_cv", ""),
        ("game_id", GAME_ID),
        ("gv", "251881013"),
        ("unique_id", unique),
        ("brand", "Microsoft"),
        ("device_name", "PC"),
        ("device_type", "Computer"),
        ("device_model", "pc_mode"),
        ("resolution", "1920x1080"),
        ("system_name", "windows"),
        ("system_version", "10.0.19045"),
    ]);
    let answer = accepted(STEP, ask(http, STEP, request)?)?;
    let id = answer.pointer("/device/id").and_then(Value::as_str);
    id.map(str::to_owned)
        .ok_or(Error::Unexpected { step: STEP })
}

/// `true` when a new `register` is what it takes.
pub fn device_unknown(error: &Error) -> bool {
    matches!(error, Error::Refused { step: "netease.create", code } if *code == UNKNOWN_DEVICE)
}

/// Turn a packet into the code for the game. `pause` waits between two looks at the
/// state; it returns `false` to give up.
pub fn confirm(
    http: &dyn Http,
    device_id: &str,
    packet: &Packet,
    pause: &dyn Fn(Duration) -> bool,
) -> Result<Handover> {
    let channel = packet.get("login_channel").unwrap_or("");
    let pid = std::process::id().to_string();
    let base = [
        ("game_id", GAME_ID),
        ("device_id", device_id),
        ("app_channel", LAUNCHER_CHANNEL),
        ("app_mode", "2"),
        ("app_type", "games"),
        ("arch", "win_x64"),
        ("cv", VERSION),
        ("qrcode_channel_type", "2"),
        ("is_remember", "2"),
        ("is_outer_browser_open", "1"),
        ("process_id", &pid),
    ];
    let get = |step, path: &str, query: &[(&str, &str)]| {
        let url = format!("{HOST}/mpay/api/qrcode/{path}");
        ask(http, step, Request::get(&url).query(query))
    };

    const CREATE: &str = "netease.create";
    let created = accepted(CREATE, get(CREATE, "create_login", &base)?)?;
    let uuid = created.get("uuid").and_then(Value::as_str);
    let uuid = uuid.ok_or(Error::Unexpected { step: CREATE })?;
    let interval = created.get("query_interval").and_then(Value::as_f64);
    let interval = Duration::from_secs_f64(interval.unwrap_or(1.0).clamp(0.3, 5.0));

    const SCAN: &str = "netease.scan";
    let scan = |game: &str| {
        let query = [
            ("uuid", uuid),
            ("login_channel", channel),
            ("app_channel", channel),
            ("pay_channel", channel),
            ("game_id", game),
            ("gv", "157"),
            ("gvn", "1.5.80"),
            ("cv", "a1.5.0"),
        ];
        get(SCAN, "scan", &query)
    };
    let mut game = GAME_ID.to_owned();
    let mut answer = scan(&game)?;
    if answer.get("code").and_then(Value::as_i64) == Some(OTHER_GAME) {
        let other = answer.pointer("/game/id").and_then(Value::as_str);
        game = other.ok_or(Error::Unexpected { step: SCAN })?.to_owned();
        answer = scan(&game)?;
    }
    accepted(SCAN, answer)?;

    const CONFIRM: &str = "netease.confirm";
    let mut form: Vec<String> = packet
        .0
        .iter()
        .map(|(k, v)| format!("{k}={}", quote(&unescape(v))))
        .collect();
    form.push(format!("uuid={}", quote(uuid)));
    form.push(format!("game_id={}", quote(&game)));
    let request = Request::post(&format!("{HOST}/mpay/api/qrcode/confirm_login"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form.join("&"));
    accepted(CONFIRM, ask(http, CONFIRM, request)?)?;

    const QUERY: &str = "netease.query";
    let mut status = 0i64;
    for _ in 0..TRIES {
        let current = status.to_string();
        let mut query = base.to_vec();
        query.extend([("uuid", uuid), ("curr_status", &current)]);
        let data = accepted(QUERY, get(QUERY, "query", &query)?)?;
        status = data
            .pointer("/qrcode/status")
            .and_then(Value::as_i64)
            .ok_or(Error::Unexpected { step: QUERY })?;
        match status {
            0 | 1 => {
                if !pause(interval) {
                    return Err(Error::Cancelled);
                }
            }
            2 => {
                let field = |k: &str| {
                    let v = data.pointer(&format!("/login_info/{k}"))?.as_str()?;
                    (!v.is_empty()).then(|| v.to_owned())
                };
                return field("login_channel")
                    .zip(field("code"))
                    .map(|(login_channel, code)| Handover {
                        login_channel,
                        code,
                    })
                    .ok_or(Error::Unexpected { step: QUERY });
            }
            other => {
                return Err(Error::Refused {
                    step: QUERY,
                    code: other,
                })
            }
        }
    }
    Err(Error::Refused {
        step: QUERY,
        code: status,
    })
}

/// Upstream sends the values as they are, so the server decodes `%XX` once. Values taken
/// from a scan do contain such sequences; decode them here and encode everything
/// properly, which also keeps `+` intact.
fn unescape(value: &str) -> String {
    crate::codec::unquote_plus(&value.replace('+', "%2B"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::query_value;
    use crate::http::Response;
    use crate::testing::FakeHttp;

    fn packet() -> Packet {
        Packet(vec![
            ("user_id".into(), "7".into()),
            ("login_channel".into(), "xiaomi_app".into()),
            (
                "extra_unisdk_data".into(),
                r#"{"SAUTH_JSON": "a+b%3D%3D"}"#.into(),
            ),
        ])
    }

    fn service() -> FakeHttp {
        let http = FakeHttp::new();
        http.on("create_login", 200, r#"{"uuid":"U","query_interval":1}"#);
        http.on("/scan", 200, r#"{"qrcode_info":{}}"#);
        http.on("confirm_login", 200, "{}");
        http.on_call("/query", |r| Response {
            status: 200,
            body: if r.url.contains("curr_status=0") {
                br#"{"qrcode":{"status":1}}"#.to_vec()
            } else {
                br#"{"qrcode":{"status":2},"login_info":{"login_channel":"xiaomi_app","code":"C"}}"#
                    .to_vec()
            },
            ..Response::default()
        });
        http
    }

    #[test]
    fn a_packet_becomes_a_code() {
        let http = service();
        let out = confirm(&http, "D", &packet(), &|_| true).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((&*out.login_channel, &*out.code), ("xiaomi_app", "C"));
        let sent = http.sent_to("confirm_login").pop().unwrap();
        let body = String::from_utf8(sent.body).unwrap();
        let extra = query_value(&body, "extra_unisdk_data").unwrap();
        assert_eq!(extra, r#"{"SAUTH_JSON": "a+b=="}"#);
        assert_eq!(query_value(&body, "uuid").as_deref(), Some("U"));
        assert_eq!(http.sent_to("/query").len(), 2);
    }

    #[test]
    fn follows_the_answer_to_another_game() {
        let http = service();
        http.on_call("/scan", |r| Response {
            status: 200,
            body: if r.url.contains(GAME_ID) {
                br#"{"code":1424,"game":{"id":"other"}}"#.to_vec()
            } else {
                b"{}".to_vec()
            },
            ..Response::default()
        });
        assert!(confirm(&http, "D", &packet(), &|_| true).is_ok());
        let body = String::from_utf8(http.sent_to("confirm_login")[0].body.clone()).unwrap();
        assert_eq!(query_value(&body, "game_id").as_deref(), Some("other"));
    }

    #[test]
    fn refusals_and_giving_up() {
        let http = service();
        http.on("create_login", 401, r#"{"reason":"x","code":1311}"#);
        let e = confirm(&http, "D", &packet(), &|_| true).err().unwrap();
        assert!(device_unknown(&e));
        let http = service();
        http.on("confirm_login", 400, r#"{"code":1351}"#);
        let e = confirm(&http, "D", &packet(), &|_| true).err().unwrap();
        assert_eq!((e.step(), e.code()), ("netease.confirm", 1351));
        assert!(!device_unknown(&e));
        let e = confirm(&service(), "D", &packet(), &|_| false).err();
        assert_eq!(e, Some(Error::Cancelled));
        let http = service();
        http.on("/scan", 502, "<html>");
        let e = confirm(&http, "D", &packet(), &|_| true).err().unwrap();
        assert_eq!((e.step(), e.code()), ("netease.scan", 502));
    }

    #[test]
    fn registers_a_computer() {
        let http = FakeHttp::new();
        http.on("/devices", 201, r#"{"device":{"id":"ID","key":"K"}}"#);
        assert_eq!(register(&http, "u").as_deref(), Ok("ID"));
        let http = FakeHttp::new();
        http.on("/devices", 200, "{}");
        assert!(register(&http, "u").is_err());
    }
}
