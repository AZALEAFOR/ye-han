//! The NetEase side every channel shares: exchanging a channel session for a game user
//! (`uni_sauth`) and wrapping both into the packet a phone confirms a scan with.
//! Upstream: `channelHandler/channelUtils.py` and the end of every `*ChannelHandler.py`.

use serde_json::{json, Value};

use crate::codec::{b64, hex, hmac_sha256, py_json, py_str, unb64};
use crate::device::USER_AGENT;
use crate::http::Request;
use crate::params::{GAME, LOG_KEY};
use crate::{Cx, Error, Obj, Packet, Result};

const STEP: &str = "uni_sauth";

/// What identifies a channel session towards NetEase.
pub struct Session<'a> {
    /// NetEase's identifier of the channel, e.g. `xiaomi_app`.
    pub login_channel: &'a str,
    /// Usually the same; some channels use their `protocol_app_channel`.
    pub app_channel: &'a str,
    pub uid: &'a str,
    pub session: &'a str,
    pub sdk_version: &'a str,
}

/// `buildSAUTH(...)`. `custom` overrides or appends fields, in order.
pub fn body(cx: &Cx, s: &Session, custom: Value) -> Obj {
    let ip = public_ip(cx);
    let aim = format!(r#"{{"tz":"+0800","tzid":"Asia/Shanghai","aim":"{ip}","country":"CN"}}"#);
    let data = json!({
        "gameid": GAME,
        "login_channel": s.login_channel,
        "app_channel": s.app_channel,
        "platform": "ad",
        "sdkuid": s.uid,
        "udid": cx.device.udid,
        "sessionid": s.session,
        "sdk_version": s.sdk_version,
        "is_unisdk_guest": 0,
        "ip": ip,
        "aim_info": aim,
        "source_app_channel": s.app_channel,
        "source_platform": "ad",
        "client_login_sn": cx.hex(16),
        "step": cx.digits(10),
        "step2": cx.digits(9),
        "hostid": 0,
        "sdklog": cx.device.sdk_log(),
    });
    let Value::Object(mut data) = data else {
        unreachable!()
    };
    if let Value::Object(custom) = custom {
        data.extend(custom);
    }
    data
}

/// The address NetEase sees; like upstream, a failure here is no reason to give up.
fn public_ip(cx: &Cx) -> String {
    let answer = cx
        .http
        .send(&Request::get("https://who.nie.netease.com/").timeout_ms(5000));
    answer
        .ok()
        .and_then(|r| r.json().ok())
        .and_then(|v| v.get("ip")?.as_str().map(str::to_owned))
        .filter(|ip| ip.parse::<std::net::IpAddr>().is_ok())
        .unwrap_or_else(|| "127.0.0.1".into())
}

/// `calcSign(url, "POST", body, key)`: over method, path and body.
pub fn sign(url: &str, method: &str, body: &str, key: &str) -> String {
    let rest = url.replacen("://", "", 1);
    let path = rest.find('/').map_or("", |i| &rest[i..]);
    let text = format!("{}{path}{body}", method.to_uppercase());
    hex(hmac_sha256(key.as_bytes(), text.as_bytes()))
}

/// `postSignedData(data, "h55", escape_slashes)` plus the checks every adapter makes.
/// Returns the decoded `unisdk_login_json`, which always has a `username`.
pub fn exchange(cx: &Cx, body: &Obj, escape_slashes: bool) -> Result<Obj> {
    let url = format!("https://mgbsdk.matrix.netease.com/{GAME}/sdk/uni_sauth");
    let mut text = py_json(&Value::Object(body.clone()));
    if escape_slashes {
        text = text.replace('/', "\\/");
    }
    let request = Request::post(&url)
        .header("X-Client-Sign", sign(&url, "POST", &text, LOG_KEY))
        .header("Content-Type", "application/json")
        .header("User-Agent", USER_AGENT)
        .body(text);
    let answer = cx.http.send(&request).map_err(|e| e.at(STEP))?;
    let answer = answer
        .json()
        .map_err(|_| Error::Unexpected { step: STEP })?;
    let login = answer
        .get("unisdk_login_json")
        .and_then(Value::as_str)
        .and_then(unb64)
        .and_then(|raw| serde_json::from_slice::<Obj>(&raw).ok())
        .filter(|login| {
            let name = login.get("username").and_then(Value::as_str);
            name.is_some_and(|n| !n.is_empty())
        });
    let code = answer.get("code").and_then(Value::as_i64);
    match login {
        Some(login) if code.is_none_or(|c| c == 200) => Ok(login),
        _ => match code {
            Some(code) if code != 200 => {
                let sub = answer.get("subcode").and_then(Value::as_i64);
                Err(Error::Refused {
                    step: STEP,
                    code: sub.filter(|c| *c != 0).unwrap_or(code),
                })
            }
            _ => Err(Error::Unexpected { step: STEP }),
        },
    }
}

/// `extra_unisdk_data`: the sign-in once as `k=v&…` with the user name, once as JSON.
/// `auth` is what the channel puts in front merged with the `body`; `more` are further
/// fields some channels repeat next to them (`realname`, `extra_data`, …).
pub fn extra(auth: &Obj, login: &Obj, more: Value) -> String {
    let mut with_name = auth.clone();
    let name = login.get("username").cloned().unwrap_or_default();
    with_name.insert("username".into(), name);
    let line: Vec<String> = with_name
        .iter()
        .map(|(k, v)| format!("{k}={}", py_str(v)))
        .collect();
    let mut out = Obj::new();
    out.insert("SAUTH_STR".into(), b64(line.join("&")).into());
    let auth = py_json(&Value::Object(auth.clone()));
    out.insert("SAUTH_JSON".into(), b64(auth).into());
    if let Value::Object(more) = more {
        out.extend(more);
    }
    py_json(&Value::Object(out))
}

/// `{**front, **body}`: Python's order, i.e. fields keep the place they had first.
pub fn merged(front: Value, body: &Obj) -> Obj {
    let mut out = match front {
        Value::Object(o) => o,
        _ => Obj::new(),
    };
    for (k, v) in body {
        out.insert(k.clone(), v.clone());
    }
    out
}

/// The version of the phone game a packet claims to come from.
pub struct AppVersion<'a> {
    pub gv: &'a str,
    pub gvn: &'a str,
}

pub const DEFAULT_VERSION: AppVersion = AppVersion {
    gv: "157",
    gvn: "1.5.80",
};

/// The finished packet. `user_id`/`token` as the channel wants them (the token is
/// usually `b64(session)`), `sdk_version` may differ from the one in the sign-in.
pub fn packet(
    cx: &Cx,
    s: &Session,
    user_id: &str,
    token: &str,
    sdk_version: &str,
    extra: String,
    version: AppVersion,
) -> Packet {
    let fields = [
        ("user_id", user_id),
        ("token", token),
        ("login_channel", s.login_channel),
        ("udid", &cx.device.udid),
        ("app_channel", s.app_channel),
        ("sdk_version", sdk_version),
        ("jf_game_id", GAME),
        ("pay_channel", s.login_channel),
        ("extra_data", ""),
        ("extra_unisdk_data", &extra),
        ("gv", version.gv),
        ("gvn", version.gvn),
        ("cv", "a1.5.0"),
    ];
    Packet(
        fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Bench, FakeHttp};

    const S: Session = Session {
        login_channel: "xiaomi_app",
        app_channel: "xiaomi_app",
        uid: "42",
        session: "a/b",
        sdk_version: "3.3.0.7",
    };

    #[test]
    fn sign_covers_method_path_and_body() {
        // hmac.new(b"key", b'POST/h55/sdk/uni_sauth{"a": 1}', sha256).hexdigest()
        let expected = hex(hmac_sha256(b"key", br#"POST/h55/sdk/uni_sauth{"a": 1}"#));
        let url = "https://mgbsdk.matrix.netease.com/h55/sdk/uni_sauth";
        assert_eq!(sign(url, "post", r#"{"a": 1}"#, "key"), expected);
        assert_eq!(sign("https://x", "GET", "", "k"), sign("x", "GET", "", "k"));
    }

    #[test]
    fn exchange_signs_exactly_what_it_sends() {
        let http = FakeHttp::new();
        http.on("who.nie.netease.com", 200, r#"{"ip":"1.2.3.4"}"#);
        let login = b64(r#"{"username":"u@xiaomi"}"#);
        http.on(
            "uni_sauth",
            200,
            &json!({"code":200,"unisdk_login_json":login}).to_string(),
        );
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let body = body(&cx, &S, json!({"realname": "x", "is_unisdk_guest": 1}));
        assert_eq!(body["ip"], "1.2.3.4");
        assert_eq!(body["is_unisdk_guest"], 1);
        assert_eq!(body.keys().next_back().unwrap(), "realname");
        let login = exchange(&cx, &body, true).unwrap();
        assert_eq!(login["username"], "u@xiaomi");
        let sent = http.requests().pop().unwrap();
        let text = String::from_utf8(sent.body.clone()).unwrap();
        assert!(text.contains(r#""sessionid": "a\/b""#), "{text}");
        let expected = sign(&sent.url, "POST", &text, LOG_KEY);
        assert_eq!(sent.header_value("X-Client-Sign"), Some(expected.as_str()));
    }

    #[test]
    fn refusals_name_the_code_and_nothing_else() {
        for (answer, expected) in [
            (
                r#"{"code":401,"subcode":3,"status":"x"}"#,
                Error::Refused {
                    step: STEP,
                    code: 3,
                },
            ),
            (
                r#"{"code":405}"#,
                Error::Refused {
                    step: STEP,
                    code: 405,
                },
            ),
            (r#"{"code":200}"#, Error::Unexpected { step: STEP }),
            ("<html>", Error::Unexpected { step: STEP }),
        ] {
            let http = FakeHttp::new();
            http.on("uni_sauth", 200, answer);
            let bench = Bench::new(&http);
            assert_eq!(exchange(&bench.cx(), &Obj::new(), false), Err(expected));
        }
    }

    #[test]
    fn extra_carries_both_forms() {
        let body: Obj = serde_json::from_str(r#"{"gameid":"h55","sdkuid":"42"}"#).unwrap();
        let auth = merged(json!({"extra_data": null, "gameid": "?"}), &body);
        let login: Obj = serde_json::from_str(r#"{"username":"名"}"#).unwrap();
        let out: Obj =
            serde_json::from_str(&extra(&auth, &login, json!({"realname": "r"}))).unwrap();
        let decode = |k: &str| String::from_utf8(unb64(out[k].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(
            decode("SAUTH_STR"),
            "extra_data=None&gameid=h55&sdkuid=42&username=名"
        );
        assert_eq!(
            decode("SAUTH_JSON"),
            r#"{"extra_data": null, "gameid": "h55", "sdkuid": "42"}"#
        );
        assert_eq!(out["realname"], "r");
    }
}
