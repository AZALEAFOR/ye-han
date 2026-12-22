//! 应用宝 · QQ (`myapp`). QQ's own page returns a code to the phone app's address, which
//! Tencent's game service exchanges for a token of about 60 days. It cannot be renewed.
//! Upstream: `qqChannelHandler.py`, `qqLogin/qqChannel_windows.py`.

use serde_json::{json, Value};
use url::Url;

use super::wechat::{ask, filled, int, packet, sig, zero, Kind, Login, SDK_VERSION};
use crate::codec::{b64, hmac_sha256, py_json};
use crate::host::{Event, Page};
use crate::http::Request;
use crate::params::wechat::CHANNEL as APP_ID;
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const KIND: Kind = Kind {
    login_type: 2,
    session_id: "openid",
    session_type: "kp_actoken",
};

/// What the page came back with.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Proof {
    Code {
        code: String,
        pf: String,
        pf_key: String,
    },
    /// QQ's older way, in case it ignores that a code was asked for.
    Token {
        access_token: String,
        openid: String,
        pay_token: Option<String>,
        expires_in: Option<String>,
    },
}

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Qq))
}

struct Qq;

impl Adapter for Qq {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut login = match prove(cx)? {
            Proof::Code { code, pf, pf_key } => by_code(cx, &code, pf, pf_key)?,
            Proof::Token {
                access_token,
                openid,
                pay_token,
                expires_in,
            } => by_token(cx, access_token, openid, pay_token, expires_in)?,
        };
        login.name = nickname(cx, &login);
        Ok(login.to_saved())
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let login = Login::from_saved(saved)?;
        if !login.in_time(cx) {
            return Err(Error::Expired);
        }
        packet(cx, &login, &KIND)
    }
}

fn prove(cx: &Cx) -> Result<Proof> {
    let mut page = Page::new(format!("https://openmobile.qq.com/oauth2.0/m_authorize?client_id={APP_ID}&scope=all&redirect_uri=auth://tauth.qq.com/&style=qr&response_type=code"));
    page.schemes = vec!["auth"];
    page.keep_cookies = false;
    page.size = (520, 740);
    cx.host.browse(page);
    loop {
        if let Some(Event::Url { url, .. } | Event::Scheme { url, .. }) = cx.host.next(None)? {
            if let Some(proof) = read_proof(&url) {
                return Ok(proof);
            }
        }
    }
}

fn read_proof(url: &str) -> Option<Proof> {
    let at = Url::parse(url).ok()?;
    match (at.scheme(), at.authority(), at.path()) {
        ("auth", "tauth.qq.com", "" | "/") => {
            let query = at.query()?;
            Some(Proof::Code {
                code: only(query, "code")?,
                pf: only(query, "pf").unwrap_or_default(),
                pf_key: only(query, "pfkey").unwrap_or_default(),
            })
        }
        ("https", "imgcache.qq.com", "/open/connect/widget/mobile/login/proxy.htm") => {
            let answer = at.fragment()?;
            Some(Proof::Token {
                access_token: only(answer, "access_token")?,
                openid: only(answer, "openid")?,
                pay_token: only(answer, "pay_token"),
                expires_in: only(answer, "expires_in"),
            })
        }
        _ => None,
    }
}

/// The value of a key that is there exactly once and not empty.
fn only(query: &str, key: &str) -> Option<String> {
    let mut found = url::form_urlencoded::parse(query.as_bytes())
        .filter(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.into_owned());
    found.next().filter(|_| found.next().is_none())
}

fn by_code(cx: &Cx, code: &str, pf: String, pf_key: String) -> Result<Login> {
    const STEP: &str = "qq.code";
    let time = cx.now().to_string();
    let body = py_json(&json!({"appID": APP_ID, "loginCode": code}));
    let request = Request::post("https://ysdk.qq.com/cmd/QQCodeLogin")
        .header("Content-Type", "json")
        .header("Auth-Secret-ID", "ysdk")
        .header("Auth-Secret-Digest", digest(&time, &body))
        .header("Auth-Request-Time", time)
        .body(body);
    let answer = ask(cx, &request, STEP)?;
    zero(&answer, "code", STEP)?;
    let unexpected = Error::Unexpected { step: STEP };
    let data = answer.get("data").and_then(Value::as_object);
    let data = data.ok_or(unexpected.clone())?;
    zero(data, "ret", STEP)?;
    let lifetime = match data.get("expiresIn") {
        None => Some(5_184_000),
        Some(_) => int(data, "expiresIn").filter(|s| *s > 0),
    };
    match (
        filled(data, "openID"),
        filled(data, "accessToken"),
        lifetime,
    ) {
        (Some(openid), Some(atk), Some(atk_expire)) => Ok(Login {
            openid,
            atk,
            atk_expire,
            issued_at: cx.now(),
            rtk: filled(data, "refreshToken"),
            pf: pf.into(),
            pf_key: pf_key.into(),
            name: None,
        }),
        _ => Err(unexpected),
    }
}

fn digest(time: &str, body: &str) -> String {
    let text = format!("POST\n/cmd/QQCodeLogin\njson\nysdk\n{time}\n{body}");
    b64(hmac_sha256(b"yyb@cloud_game:CQ8FA#", text.as_bytes()))
}

fn by_token(
    cx: &Cx,
    access_token: String,
    openid: String,
    pay_token: Option<String>,
    expires_in: Option<String>,
) -> Result<Login> {
    const STEP: &str = "qq.verify";
    let ts = (cx.now_ms)().to_string();
    let request = Request::get("https://ysdk.qq.com/auth/qq_verify_login").query(&[
        ("channel", "00000000"),
        ("offerid", APP_ID),
        ("atk", &access_token),
        ("ptk", pay_token.as_deref().unwrap_or("")),
        ("openid", &openid),
        ("loginType", "0"),
        ("loginplatform", "0"),
        ("platform", "desktop_m_qq"),
        ("isCheckATK", "1"),
        ("isCheckPTK", "1"),
        ("version", SDK_VERSION),
        ("sig", &sig(&ts)),
        ("timestamp", &ts),
        ("appid", APP_ID),
        ("client_hope_switch", "1"),
        ("anti_hope_switch", "1"),
        ("visitor_switch", "-1"),
        ("regChannel", ""),
    ]);
    let mut answer = ask(cx, &request, STEP)?;
    zero(&answer, "ret", STEP)?;
    // The service leaves out what it was told.
    for (key, value) in [
        ("atk", access_token),
        ("openid", openid),
        ("atk_expire", expires_in.unwrap_or("7200".into())),
    ] {
        answer.entry(key).or_insert(value.into());
    }
    let login = Login::from_answer(&answer, cx.now()).ok_or(Error::Unexpected { step: STEP })?;
    tell(cx, &answer);
    Ok(login)
}

/// Pass on what the rules for minors ask for: messages, or a page to confirm one's age.
fn tell(cx: &Cx, answer: &Obj) {
    let judged = match answer.get("judgeLoginData") {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or_default(),
        Some(other) => other.clone(),
        None => return,
    };
    let list = judged.get("instructions").and_then(Value::as_array);
    for one in list.into_iter().flatten().filter_map(Value::as_object) {
        let text = |k| one.get(k).and_then(Value::as_str).unwrap_or("");
        cx.host
            .toast(&format!("{}：{}", text("title"), text("msg")));
        let url = text("url");
        if int(one, "type") == Some(3) && url.starts_with("https://") {
            let page = cx.host.open_page(url);
            // The login itself is complete, whatever happens to this page.
            while let Ok(event) = cx.host.next(None) {
                if event == Some(Event::PageClosed { page }) {
                    break;
                }
            }
        }
    }
}

/// Only to tell accounts apart; going without is fine.
fn nickname(cx: &Cx, login: &Login) -> Option<String> {
    let request = Request::get("https://graph.qq.com/user/get_user_info").query(&[
        ("access_token", login.atk.as_str()),
        ("oauth_consumer_key", APP_ID),
        ("openid", &login.openid),
    ]);
    filled(&ask(cx, &request, "qq.name").ok()?, "nickname")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{PageId, MAIN};
    use crate::testing::{Bench, FakeHttp, Shown, NOW_MS};

    const NOW: i64 = NOW_MS / 1000;
    const TOKEN_PAGE: &str = "https://imgcache.qq.com/open/connect/widget/mobile/login/proxy.htm";

    fn back(bench: &Bench, url: &str) {
        bench.host.push(Event::Scheme {
            page: MAIN,
            url: url.into(),
        });
    }

    #[test]
    fn digest_matches_upstream() {
        assert_eq!(
            digest(
                "1798099200",
                r#"{"appID": "1106682786", "loginCode": "C+1"}"#
            ),
            "fMjTXzglerqSfxVGqTAcf97ZRMDZJig8qW3Mixt0Ygg="
        );
    }

    #[test]
    fn code_to_packet_until_it_runs_out() {
        let http = FakeHttp::new();
        http.on(
            "QQCodeLogin",
            200,
            r#"{"code":0,"data":{"ret":0,"accessToken":"A","openID":"O","expiresIn":100,"refreshToken":"R"}}"#,
        );
        http.on("get_user_info", 200, r#"{"ret":0,"nickname":"小红"}"#);
        http.accept_uni_sauth("u");
        let bench = Bench::new(&http);
        back(&bench, "auth://evil.example/?code=X");
        back(&bench, "auth://tauth.qq.com/?code=C%2B1&pf=PF&pfkey=PK");
        let cx = bench.cx();
        let mut saved = Qq.login(&cx).unwrap();
        assert_eq!(saved["name"], "小红");
        let sent = &http.sent_to("QQCodeLogin")[0];
        assert_eq!(sent.body, br#"{"appID": "1106682786", "loginCode": "C+1"}"#);
        assert_eq!(
            sent.header_value("Auth-Secret-Digest"),
            Some("fMjTXzglerqSfxVGqTAcf97ZRMDZJig8qW3Mixt0Ygg=")
        );
        assert_eq!(sent.header_value("Content-Type"), Some("json"));

        let packet = Qq.packet(&cx, &mut saved).unwrap();
        assert_eq!(packet.get("user_id"), Some("O"));
        assert_eq!(packet.get("token"), Some("A"));
        assert_eq!(packet.get("login_channel"), Some("myapp"));
        let extra: Value = serde_json::from_str(packet.get("extra_unisdk_data").unwrap()).unwrap();
        assert_eq!(
            extra["extra_data"],
            r#"{"login_type": 2, "session_id": "openid", "session_type": "kp_actoken", "openid": "O", "openkey": "A", "pf": "PF", "pfkey": "PK", "zoneid": "1"}"#
        );

        saved["issued_at"] = json!(NOW - 100);
        assert_eq!(Qq.packet(&cx, &mut saved), Err(Error::Expired));
        assert_eq!(Qq.packet(&cx, &mut Value::Null), Err(Error::Expired));
    }

    #[test]
    fn token_way_shows_the_notices_and_keeps_the_login() {
        let http = FakeHttp::new();
        http.on(
            "qq_verify_login",
            200,
            r#"{"ret":0,"pf":"PF","judgeLoginData":"{\"instructions\":[{\"type\":3,\"title\":\"提示\",\"msg\":\"请实名\",\"url\":\"https://jiazhang.qq.com/x\"}]}"}"#,
        );
        let bench = Bench::new(&http);
        back(
            &bench,
            &format!("{TOKEN_PAGE}#access_token=T&openid=O&expires_in=900"),
        );
        bench.host.push(Event::PageClosed { page: PageId(1) });
        let saved = Qq.login(&bench.cx()).unwrap();
        assert_eq!(
            saved,
            json!({"openid":"O","atk":"T","atk_expire":900,"issued_at":NOW,"rtk":null,
                   "pf":"PF","pf_key":null,"name":null})
        );
        let shown = bench.host.shown();
        assert!(shown.contains(&Shown::Toast("提示：请实名".into())));
        assert!(shown.contains(&Shown::Open("https://jiazhang.qq.com/x".into())));
        let sent = &http.sent_to("qq_verify_login")[0].url;
        assert!(sent.contains("&atk=T&ptk=&openid=O&loginType=0&"), "{sent}");
        assert!(sent.ends_with("&visitor_switch=-1&regChannel="), "{sent}");
    }

    #[test]
    fn only_qqs_own_return_addresses_count() {
        for forged in [
            "https://tauth.qq.com/?code=C",
            "auth://tauth.qq.com.evil.example/?code=C",
            "auth://x@tauth.qq.com/?code=C",
            "auth://tauth.qq.com/other?code=C",
            "auth://tauth.qq.com/?code=C&code=D",
            "auth://tauth.qq.com/?code=",
            "http://imgcache.qq.com/open/connect/widget/mobile/login/proxy.htm#access_token=T&openid=O",
            "https://imgcache.qq.com/other#access_token=T&openid=O",
            "https://imgcache.qq.com/open/connect/widget/mobile/login/proxy.htm#access_token=T",
        ] {
            assert_eq!(read_proof(forged), None, "{forged}");
        }
        assert!(read_proof("auth://tauth.qq.com?code=C").is_some());
    }

    #[test]
    fn refusal_and_closed_window() {
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        assert_eq!(Qq.login(&bench.cx()), Err(Error::Cancelled));
        for (answer, code) in [
            (r#"{"code":-3}"#, -3),
            (r#"{"code":0,"data":{"ret":7}}"#, 7),
        ] {
            http.on("QQCodeLogin", 200, answer);
            back(&bench, "auth://tauth.qq.com/?code=C");
            let step = "qq.code";
            assert_eq!(Qq.login(&bench.cx()), Err(Error::Refused { step, code }));
        }
    }
}
