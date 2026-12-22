//! 应用宝 · 微信 (`myapp`). The player scans a WeChat code; Tencent's game service turns
//! the answer into an access token that WeChat renews without the player for a while.
//! The parts that the QQ way (`qq.rs`) has in common are here too.
//! Upstream: `wechatChannelHandler.py`, `wechatLogin/`.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::codec::{b64, md5_hex, py_json, py_str, unb64};
use crate::host::{Event, Qr, View};
use crate::http::Request;
use crate::params::wechat::{CHANNEL as OFFER_ID, WX_APPID};
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const CHANNEL: &str = "myapp";
pub(super) const SDK_VERSION: &str = "2.2.2";
/// `ERROR_WINHTTP_TIMEOUT`: a long poll that ended without news.
const TIMED_OUT: u32 = 12002;

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Wechat))
}

struct Wechat;

const KIND: Kind = Kind {
    login_type: 8,
    session_id: "hy_gameid",
    session_type: "wc_actoken",
};

impl Adapter for Wechat {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut login = scan(cx)?;
        login.name = nickname(cx, &login);
        Ok(login.to_saved())
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let mut login = Login::from_saved(saved)?;
        if !(login.in_time(cx) && accepted(cx, &login)?) {
            renew(cx, &mut login)?;
            // Before anything else can fail: the old tokens may be void from here on.
            *saved = login.to_saved();
        }
        packet(cx, &login, &KIND)
    }
}

/// What both ways of 应用宝 end with (`myappVeriftResp`, without what nobody reads).
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub(super) struct Login {
    pub openid: String,
    /// Access token, valid for `atk_expire` seconds from `issued_at`.
    pub atk: String,
    pub atk_expire: i64,
    pub issued_at: i64,
    /// Refresh token.
    pub rtk: Option<String>,
    /// Passed on as they came, even `null`.
    pub pf: Value,
    pub pf_key: Value,
    pub name: Option<String>,
}

impl Login {
    /// From an answer of the game service.
    pub fn from_answer(answer: &Obj, now: i64) -> Option<Self> {
        let value = |k: &str| answer.get(k).cloned().unwrap_or_default();
        Some(Login {
            openid: filled(answer, "openid")?,
            atk: filled(answer, "atk")?,
            atk_expire: int(answer, "atk_expire").filter(|s| *s > 0)?,
            issued_at: now,
            rtk: filled(answer, "rtk"),
            pf: value("pf"),
            pf_key: value("pfKey"),
            name: None,
        })
    }

    pub fn from_saved(saved: &Value) -> Result<Self> {
        Login::deserialize(saved).map_err(|_| Error::Expired)
    }

    pub fn to_saved(&self) -> Value {
        json!(self)
    }

    pub fn in_time(&self, cx: &Cx) -> bool {
        self.issued_at.saturating_add(self.atk_expire) > cx.now()
    }
}

/// How the game's service is told which of the two ways was used.
pub(super) struct Kind {
    pub login_type: i32,
    pub session_id: &'static str,
    pub session_type: &'static str,
}

pub(super) fn packet(cx: &Cx, login: &Login, kind: &Kind) -> Result<Packet> {
    let s = Session {
        login_channel: CHANNEL,
        app_channel: CHANNEL,
        uid: &login.openid,
        session: &login.atk,
        sdk_version: SDK_VERSION,
    };
    let more = py_json(&json!({
        "login_type": kind.login_type,
        "session_id": kind.session_id,
        "session_type": kind.session_type,
        "openid": login.openid,
        "openkey": login.atk,
        "pf": login.pf,
        "pfkey": login.pf_key,
        "zoneid": "1",
    }));
    let realname = py_json(&json!({"realname_type": 0, "age": 22}));
    let body = sauth::body(cx, &s, json!({"get_access_token": "1", "extra_data": more}));
    let user = sauth::exchange(cx, &body, true)?;
    let front = json!({
        "extra_data": more,
        "get_access_token": "1",
        "sdk_udid": cx.device.udid,
        "realname": realname,
    });
    let extra = sauth::extra(
        &sauth::merged(front, &body),
        &user,
        json!({"extra_data": more, "realname": realname}),
    );
    Ok(sauth::packet(
        cx,
        &s,
        &login.openid,
        &login.atk,
        SDK_VERSION,
        extra,
        sauth::DEFAULT_VERSION,
    ))
}

/// Signature of the game service (`sig_helper`).
pub(super) fn sig(timestamp: &str) -> String {
    md5_hex(format!("{timestamp}5C2F##3[6$^(68#%#D3E96;]35q#FB46"))
}

/// Send and read a JSON object. Refusals can come with any HTTP status, so that only
/// counts when there is no JSON.
pub(super) fn ask(cx: &Cx, request: &Request, step: &'static str) -> Result<Obj> {
    let answer = cx.http.send(request).map_err(|e| e.at(step))?;
    match serde_json::from_slice(&answer.body) {
        Ok(object) => Ok(object),
        Err(_) if answer.ok() => Err(Error::Unexpected { step }),
        Err(_) => Err(Error::Network {
            step,
            code: answer.status.into(),
        }),
    }
}

/// The server's result code in `key` has to be 0.
pub(super) fn zero(answer: &Obj, key: &str, step: &'static str) -> Result<()> {
    match int(answer, key) {
        Some(0) => Ok(()),
        Some(code) => Err(Error::Refused { step, code }),
        None => Err(Error::Unexpected { step }),
    }
}

pub(super) fn int(o: &Obj, key: &str) -> Option<i64> {
    let v = o.get(key)?;
    v.as_i64().or_else(|| v.as_str()?.trim().parse().ok())
}

/// A text or number that is there and not empty.
pub(super) fn filled(o: &Obj, key: &str) -> Option<String> {
    let v = o.get(key).filter(|v| v.is_string() || v.is_number())?;
    Some(py_str(v)).filter(|s| !s.is_empty() && s != "0")
}

/// Show codes until one is confirmed on the phone.
fn scan(cx: &Cx) -> Result<Login> {
    const STEP: &str = "wechat.verify";
    loop {
        cx.host.show(View::Busy("正在获取二维码".into()));
        let ts = (cx.now_ms)().to_string();
        let (code, uuid) = new_code(cx, &ts)?;
        cx.host.show(View::Qr {
            title: "微信扫码登录".into(),
            note: "用手机微信扫一扫，然后在手机上点允许。".into(),
            code,
            links: vec![("refresh", "刷新二维码".into())],
        });
        let Some(code) = wait(cx, &uuid)? else {
            continue;
        };
        cx.host.show(View::Busy("正在登录".into()));
        let request = Request::get("https://ysdk.qq.com/auth/wx_verify_code").query(&[
            ("channel", "00000000"),
            ("code", &code),
            ("offerid", OFFER_ID),
            ("platform", "desktop_m_wechat"),
            ("client_hope_switch", "1"),
            ("wx_appid", WX_APPID),
            ("version", SDK_VERSION),
            ("sig", &sig(&ts)),
            ("anti_hope_switch", "1"),
            ("appid", WX_APPID),
            ("timestamp", &ts),
        ]);
        let answer = ask(cx, &request, STEP)?;
        zero(&answer, "ret", STEP)?;
        return Login::from_answer(&answer, cx.now()).ok_or(Error::Unexpected { step: STEP });
    }
}

/// A picture to scan and the identifier to ask about it.
fn new_code(cx: &Cx, ts: &str) -> Result<(Qr, String)> {
    const TICKET: &str = "wechat.ticket";
    const CODE: &str = "wechat.qrcode";
    let request = Request::get("https://ysdk.qq.com/auth/wx_scan_code_login").query(&[
        (
            "noncestr",
            format!("!!freeSoftwareDoNOTSell-idv-login!!{ts}").as_str(),
        ),
        ("scope", "snsapi_userinfo,snsapi_friend,snsapi_message"),
        ("wx_appid", WX_APPID),
        ("loginplatform", "2"),
        ("sig", &sig(ts)),
        ("appid", WX_APPID),
        ("timestamp", ts),
    ]);
    let ticket = ask(cx, &request, TICKET)?;
    zero(&ticket, "ret", TICKET)?;
    let params: Vec<(&String, String)> = ticket
        .iter()
        .filter(|(k, v)| !matches!(k.as_str(), "msg" | "ret") && !v.is_null())
        .map(|(k, v)| (k, py_str(v)))
        .collect();
    let request = Request::get("https://open.weixin.qq.com/connect/sdk/qrconnect").query(&params);
    let answer = ask(cx, &request, CODE)?;
    let picture = answer
        .get("qrcode")
        .and_then(|q| q.get("qrcodebase64")?.as_str())
        .and_then(unb64)
        .filter(|p| !p.is_empty());
    match (picture, filled(&answer, "uuid")) {
        (Some(picture), Some(uuid)) => {
            let png = picture.starts_with(b"\x89PNG");
            let code = Qr::Image {
                mime: if png { "image/png" } else { "image/jpeg" },
                base64: b64(picture),
            };
            Ok((code, uuid))
        }
        _ => match int(&answer, "errcode") {
            Some(code) if code != 0 => Err(Error::Refused { step: CODE, code }),
            _ => Err(Error::Unexpected { step: CODE }),
        },
    }
}

/// The login code once the player has agreed; `None` when a new picture is needed.
fn wait(cx: &Cx, uuid: &str) -> Result<Option<String>> {
    const STEP: &str = "wechat.poll";
    let request = Request::get("https://long.open.weixin.qq.com/connect/l/qrconnect")
        .query(&[("f", "json"), ("uuid", uuid)])
        .timeout_ms(35_000);
    loop {
        if let Some(Event::Reply(r)) = cx.host.next(Some(Duration::from_secs(1)))? {
            if r.action == "refresh" {
                return Ok(None);
            }
        }
        let answer = match ask(cx, &request, STEP) {
            Err(Error::Network {
                code: TIMED_OUT, ..
            }) => continue,
            answer => answer?,
        };
        match int(&answer, "wx_errcode") {
            Some(403) => return Err(Error::Cancelled), // declined on the phone
            Some(402) => return Ok(None),              // too old
            _ => {}
        }
        if let Some(code) = filled(&answer, "wx_code") {
            return Ok(Some(code));
        }
    }
}

/// Does WeChat still honour the access token?
fn accepted(cx: &Cx, login: &Login) -> Result<bool> {
    let request = Request::get("https://api.weixin.qq.com/sns/auth")
        .query(&[("access_token", &login.atk), ("openid", &login.openid)]);
    let answer = ask(cx, &request, "wechat.check")?;
    Ok(int(&answer, "errcode") == Some(0))
}

fn renew(cx: &Cx, login: &mut Login) -> Result<()> {
    const STEP: &str = "wechat.refresh";
    let rtk = login.rtk.as_deref().ok_or(Error::Expired)?;
    let request = Request::get("https://api.weixin.qq.com/sns/oauth2/refresh_token").query(&[
        ("appid", WX_APPID),
        ("grant_type", "refresh_token"),
        ("refresh_token", rtk),
    ]);
    let answer = ask(cx, &request, STEP)?;
    match int(&answer, "errcode") {
        None | Some(0) => {}
        // Busy or asked too often: says nothing about the token.
        Some(code @ (-1 | 45009 | 45011)) => return Err(Error::Refused { step: STEP, code }),
        Some(_) => return Err(Error::Expired),
    }
    let unexpected = Error::Unexpected { step: STEP };
    if filled(&answer, "openid").is_some_and(|id| id != login.openid) {
        return Err(unexpected);
    }
    let ttl = int(&answer, "expires_in").filter(|s| *s > 0);
    let (Some(atk), Some(rtk), Some(ttl)) = (
        filled(&answer, "access_token"),
        filled(&answer, "refresh_token"),
        ttl,
    ) else {
        return Err(unexpected);
    };
    login.atk = atk;
    login.rtk = Some(rtk);
    login.atk_expire = ttl;
    login.issued_at = cx.now();
    login.name = nickname(cx, login).or(login.name.take());
    Ok(())
}

/// Only to tell accounts apart; going without is fine.
fn nickname(cx: &Cx, login: &Login) -> Option<String> {
    let request = Request::get("https://api.weixin.qq.com/sns/userinfo")
        .query(&[("access_token", &login.atk), ("openid", &login.openid)]);
    filled(&ask(cx, &request, "wechat.name").ok()?, "nickname")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::query_value;
    use crate::host::{PageId, MAIN};
    use crate::testing::{Bench, FakeHttp, Shown, NOW_MS};

    const NOW: i64 = NOW_MS / 1000;

    fn tick(bench: &Bench) {
        bench.host.push(Event::PageClosed { page: PageId(9) });
    }

    fn codes(http: &FakeHttp) {
        http.on(
            "wx_scan_code_login",
            200,
            r#"{"ret":0,"msg":"ok","appid":"wxA","noncestr":"n/1","timestamp":17,"scope":"a,b","signature":"s"}"#,
        );
        http.on(
            "/connect/sdk/qrconnect",
            200,
            r#"{"errcode":0,"uuid":"U1","qrcode":{"qrcodelength":3,"qrcodebase64":"/9j/"}}"#,
        );
    }

    fn saved() -> Value {
        json!({"openid":"O","atk":"A","atk_expire":7200,"issued_at":NOW - 60,"rtk":"R",
               "pf":"PF","pf_key":"PK","name":null})
    }

    fn extra_data(p: &Packet) -> Value {
        let extra: Value = serde_json::from_str(p.get("extra_unisdk_data").unwrap()).unwrap();
        serde_json::from_str(extra["extra_data"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn sig_matches_upstream() {
        assert_eq!(sig("1798099200000"), "636cb10e22824760d1bdf1424d347d6b");
    }

    #[test]
    fn scan_to_packet() {
        let http = FakeHttp::new();
        codes(&http);
        http.on(
            "/connect/l/qrconnect",
            200,
            r#"{"wx_errcode":405,"wx_code":"C1"}"#,
        );
        http.on(
            "wx_verify_code",
            200,
            r#"{"ret":0,"atk":"A","openid":"O","atk_expire":7200,"rtk":"R","pf":"PF","pfKey":"PK"}"#,
        );
        http.on("/sns/userinfo", 200, r#"{"nickname":"小明"}"#);
        http.on("/sns/auth", 200, r#"{"errcode":0,"errmsg":"ok"}"#);
        http.accept_uni_sauth("u");
        let bench = Bench::new(&http);
        tick(&bench);
        let cx = bench.cx();
        let mut saved = Wechat.login(&cx).unwrap();
        assert_eq!(saved["name"], "小明");
        assert_eq!(saved["issued_at"], NOW);
        assert!(bench.host.shown().iter().any(|s| matches!(s,
            Shown::View(View::Qr { code: Qr::Image { mime: "image/jpeg", base64 }, .. }) if base64 == "/9j/")));
        let url = |part: &str| http.sent_to(part)[0].url.clone();
        assert_eq!(
            url("wx_scan_code_login"),
            "https://ysdk.qq.com/auth/wx_scan_code_login?noncestr=%21%21freeSoftwareDoNOTSell-idv-login%21%211798099200000&scope=snsapi_userinfo%2Csnsapi_friend%2Csnsapi_message&wx_appid=wxc88a4fdf253cb98c&loginplatform=2&sig=636cb10e22824760d1bdf1424d347d6b&appid=wxc88a4fdf253cb98c&timestamp=1798099200000"
        );
        assert_eq!(
            url("/connect/sdk/qrconnect"),
            "https://open.weixin.qq.com/connect/sdk/qrconnect?appid=wxA&noncestr=n%2F1&timestamp=17&scope=a%2Cb&signature=s"
        );
        assert!(url("/connect/l/qrconnect").ends_with("?f=json&uuid=U1"));
        assert!(url("wx_verify_code").contains("&offerid=1106682786&platform=desktop_m_wechat&"));

        let before = saved.clone();
        let packet = Wechat.packet(&cx, &mut saved).unwrap();
        assert_eq!(saved, before);
        assert_eq!(packet.get("user_id"), Some("O"));
        assert_eq!(packet.get("token"), Some("A"));
        assert_eq!(packet.get("login_channel"), Some("myapp"));
        assert_eq!(packet.get("sdk_version"), Some("2.2.2"));
        assert_eq!(
            py_json(&extra_data(&packet)),
            r#"{"login_type": 8, "session_id": "hy_gameid", "session_type": "wc_actoken", "openid": "O", "openkey": "A", "pf": "PF", "pfkey": "PK", "zoneid": "1"}"#
        );
    }

    #[test]
    fn old_codes_are_replaced_and_closing_or_declining_ends_it() {
        let http = FakeHttp::new();
        codes(&http);
        http.on("/connect/l/qrconnect", 200, r#"{"wx_errcode":402}"#);
        let bench = Bench::new(&http);
        tick(&bench);
        bench.host.reply("refresh", &[]);
        assert_eq!(Wechat.login(&bench.cx()), Err(Error::Cancelled));
        assert_eq!(http.sent_to("/connect/sdk/qrconnect").len(), 3);
        assert_eq!(http.sent_to("/connect/l/qrconnect").len(), 1);

        http.on("/connect/l/qrconnect", 200, r#"{"wx_errcode":403}"#);
        let bench = Bench::new(&http);
        tick(&bench);
        tick(&bench);
        assert_eq!(Wechat.login(&bench.cx()), Err(Error::Cancelled));
        assert_eq!(http.sent_to("/connect/l/qrconnect").len(), 2);
    }

    #[test]
    fn a_refused_code_is_reported_with_its_number() {
        let http = FakeHttp::new();
        codes(&http);
        http.on("/connect/l/qrconnect", 200, r#"{"wx_code":"C1"}"#);
        http.on("wx_verify_code", 200, r#"{"ret":2002,"msg":"x"}"#);
        let bench = Bench::new(&http);
        bench.host.push(Event::Loaded {
            page: MAIN,
            url: String::new(),
            ok: true,
        });
        let step = "wechat.verify";
        let refused = Err(Error::Refused { step, code: 2002 });
        assert_eq!(Wechat.login(&bench.cx()), refused);
    }

    #[test]
    fn a_rejected_token_is_renewed_and_kept_even_if_the_game_fails() {
        let http = FakeHttp::new();
        http.on("/sns/auth", 200, r#"{"errcode":40003}"#);
        http.on(
            "/sns/oauth2/refresh_token",
            200,
            r#"{"access_token":"A2","refresh_token":"R2","expires_in":7200,"openid":"O"}"#,
        );
        let bench = Bench::new(&http);
        let mut kept = saved();
        assert!(matches!(
            Wechat.packet(&bench.cx(), &mut kept),
            Err(Error::Network {
                step: "uni_sauth",
                ..
            })
        ));
        assert_eq!(
            (&kept["atk"], &kept["rtk"], &kept["issued_at"]),
            (&json!("A2"), &json!("R2"), &json!(NOW))
        );
        let sent = http.sent_to("/sns/oauth2/refresh_token");
        let query = sent[0].url.split_once('?').unwrap().1;
        assert_eq!(query_value(query, "refresh_token").as_deref(), Some("R"));

        // Out of time: renewed without asking about the old token first.
        http.accept_uni_sauth("u");
        let mut kept = saved();
        kept["issued_at"] = json!(NOW - 7200);
        let packet = Wechat.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(packet.get("token"), Some("A2"));
        assert_eq!(http.sent_to("/sns/auth").len(), 1);
    }

    #[test]
    fn only_a_dead_refresh_token_asks_for_a_new_login() {
        let refresh = "/sns/oauth2/refresh_token";
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let mut old = saved();
        old["issued_at"] = json!(0);
        assert!(matches!(
            Wechat.packet(&cx, &mut old),
            Err(Error::Network { .. })
        ));
        http.on(refresh, 200, r#"{"errcode":-1}"#);
        assert!(matches!(
            Wechat.packet(&cx, &mut old),
            Err(Error::Refused { code: -1, .. })
        ));
        http.on(refresh, 200, r#"{"errcode":42002}"#);
        assert_eq!(Wechat.packet(&cx, &mut old), Err(Error::Expired));
        old["rtk"] = Value::Null;
        assert_eq!(Wechat.packet(&cx, &mut old), Err(Error::Expired));
        assert_eq!(Wechat.packet(&cx, &mut Value::Null), Err(Error::Expired));
        assert!(matches!(
            Wechat.packet(&cx, &mut saved()),
            Err(Error::Network { .. })
        ));
    }
}
