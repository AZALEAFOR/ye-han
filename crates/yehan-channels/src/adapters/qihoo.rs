//! 360 (`360_assistant`). The account page leaves the cookies `Q` and `T`; they last long
//! and can be exchanged for a game token again and again.
//! Upstream: `qihooChannelHandler.py`, `qihooLogin/`.

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use crate::codec::{b64, md5_hex, py_json, py_str, quote_plus, unb64, unquote_plus};
use crate::device::MODEL;
use crate::host::{Event, Page, MAIN};
use crate::http::Request;
use crate::params::qihoo::{APP_ID, APP_KEY, PROTOCOL_APP_CHANNEL, SDK_VER};
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Packet, Result};

const CHANNEL: &str = "360_assistant";
const STEP: &str = "qihoo.token";
/// Also the IV.
const DES_KEY: &[u8; 8] = b"u72g3fds";
const SALT: &str = "13a22fc0a";
const PASSPORT: &str = "https://login.360.cn/api.php";
const START: &str = "https://i.360.cn/login?destUrl=https%3A%2F%2Fi.360.cn%2F";
/// With a phone's agent 360 insists on its phone page.
const DESKTOP: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MOBILE: &str = "Mozilla/5.0 (Linux; Android 13; SM-G9910) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Qihoo))
}

struct Qihoo;

#[derive(Serialize, Deserialize)]
struct Saved {
    q: String,
    t: String,
    qid: String,
    token: String,
    /// In seconds since 1970; 0 when the server did not say.
    expires: i64,
}

impl Adapter for Qihoo {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let (q, t) = web_cookies(cx)?;
        let saved = exchange(cx, &q, &t);
        if matches!(saved, Err(Error::Refused { .. })) {
            // Otherwise the page would hand out the same cookies next time.
            cx.host.clear_site_data();
        }
        Ok(json!(saved?))
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let s: Saved = serde_json::from_value(saved.clone()).map_err(|_| Error::Expired)?;
        if cx.now() < s.expires - 300 {
            match confirm(cx, &s) {
                // The token may have been ended early on the server.
                Err(Error::Refused { .. }) => {}
                done => return done,
            }
        }
        let s = exchange(cx, &s.q, &s.t).map_err(|e| match e {
            Error::Refused { .. } => Error::Expired,
            e => e,
        })?;
        *saved = json!(s);
        confirm(cx, &s)
    }
}

fn web_cookies(cx: &Cx) -> Result<(String, String)> {
    let mut page = Page::new(START);
    page.user_agent = Some(DESKTOP.into());
    page.size = (1260, 700);
    cx.host.browse(page);
    loop {
        let url = match cx.host.next(None)? {
            Some(
                Event::Url { page: MAIN, url }
                | Event::Loaded {
                    page: MAIN, url, ..
                },
            ) => url,
            _ => continue,
        };
        if !is_home(&url) {
            continue;
        }
        let cookies = cx.host.cookies(PASSPORT)?;
        let value = |name: &str| {
            let cookie = cookies
                .iter()
                .find(|c| c.name == name && !c.value.is_empty());
            cookie.map(|c| c.value.clone())
        };
        if let (Some(q), Some(t)) = (value("Q"), value("T")) {
            let q = q.strip_prefix("Q=").map(str::to_owned).unwrap_or(q);
            return Ok((q, t));
        }
    }
}

/// The page 360 returns to after signing in.
fn is_home(url: &str) -> bool {
    Url::parse(url).is_ok_and(|at| {
        at.scheme() == "https"
            && at.host_str() == Some("i.360.cn")
            && at.port().is_none()
            && matches!(at.path(), "/" | "/index")
    })
}

/// Cookies → token (`CommonAccount.getUserInfo`).
fn exchange(cx: &Cx, q: &str, t: &str) -> Result<Saved> {
    let unexpected = Error::Unexpected { step: STEP };
    let request = Request::get(&address(&cx.device.udid))
        .header("User-Agent", MOBILE)
        .header("Cookie", format!("Q={q};T={t}"))
        .no_redirects()
        .timeout_ms(20_000);
    let answer = cx.http.send(&request).map_err(|e| e.at(STEP))?;
    let answer = open(&answer.text()).ok_or(unexpected.clone())?;
    let content = &answer["content"];
    let errno = [&answer["errno"], &content["errno"]]
        .into_iter()
        .find_map(number)
        .ok_or(unexpected.clone())?;
    if errno != 0 {
        return Err(Error::Refused {
            step: STEP,
            code: errno,
        });
    }
    let data = [&answer["data"], &content["data"], &content["user"]]
        .into_iter()
        .find(|d| d.is_object())
        .ok_or(unexpected.clone())?;
    let ticket = &data["qoauth_token"];
    let lasts = number(&ticket["expires_in"]).filter(|s| *s > 0);
    Ok(Saved {
        q: q.to_owned(),
        t: t.to_owned(),
        qid: text(&data["qid"]).ok_or(unexpected.clone())?,
        token: text(&ticket["access_token"]).ok_or(unexpected)?,
        expires: lasts.map_or(0, |s| cx.now().saturating_add(s)),
    })
}

/// 360 sends numbers mostly as strings.
fn number(value: &Value) -> Option<i64> {
    text(value)?.trim().parse().ok()
}

fn text(value: &Value) -> Option<String> {
    let text = (!value.is_null()).then(|| py_str(value))?;
    (!text.is_empty()).then_some(text)
}

/// The whole request is in the address: signed over the raw values, sent escaped, sealed.
fn address(device: &str) -> String {
    let device = md5_hex(device);
    let from = format!("mpc_yxhezi_and_{APP_ID}");
    // In alphabetical order, which the signature needs.
    let params = [
        ("brand", "Xiaomi"),
        ("ckey", APP_KEY),
        ("des", "0"),
        ("format", "json"),
        ("from", &from),
        ("m2", &device),
        ("method", "CommonAccount.getUserInfo"),
        ("mgsdk_channel", "default"),
        ("mgsdk_login_type", "2"),
        ("mid", &device),
        ("model", MODEL),
        ("oaid", ""),
        ("os_version", "12"),
        ("qdas_m2", ""),
        ("res_mode", "1"),
        ("v", "Qhopensdk-2.4.0-816-0"),
    ];
    let raw: String = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let sig = md5_hex(raw + SALT);
    let line = params.map(|(k, v)| format!("{k}={}&", java_quote(v)));
    let sealed = seal(&format!("{}sig={sig}", line.concat()));
    format!("{PASSPORT}?parad={}&from={from}", java_quote(&sealed))
}

/// `java.net.URLEncoder.encode`.
fn java_quote(text: &str) -> String {
    quote_plus(text).replace("%2A", "*").replace('~', "%7E")
}

fn seal(plain: &str) -> String {
    let cipher = cbc::Encryptor::<des::Des>::new(DES_KEY.into(), DES_KEY.into());
    b64(cipher.encrypt_padded_vec_mut::<Pkcs7>(plain.as_bytes()))
}

/// The answer may come URL-encoded, but with its `+` as they are.
fn open(answer: &str) -> Option<Value> {
    let raw = unb64(&unquote_plus(&answer.replace('+', "%2B")))?;
    let cipher = cbc::Decryptor::<des::Des>::new(DES_KEY.into(), DES_KEY.into());
    let plain = cipher.decrypt_padded_vec_mut::<Pkcs7>(&raw).ok()?;
    let value = serde_json::from_str(&String::from_utf8_lossy(&plain)).ok();
    value.filter(Value::is_object)
}

fn confirm(cx: &Cx, saved: &Saved) -> Result<Packet> {
    let s = Session {
        login_channel: CHANNEL,
        app_channel: PROTOCOL_APP_CHANNEL,
        uid: &saved.qid,
        session: &saved.token,
        sdk_version: SDK_VER,
    };
    let body = sauth::body(cx, &s, Value::Null);
    let login = sauth::exchange(cx, &body, true)?;
    let realname = py_json(&json!({"realname_type": 0, "age": 22}));
    let front = json!({
        "extra_data": null,
        "get_access_token": "1",
        "sdk_udid": cx.device.udid,
        "realname": realname,
    });
    let auth = sauth::merged(front, &body);
    let extra = sauth::extra(&auth, &login, json!({"realname": realname}));
    let token = b64(&saved.token);
    let version = sauth::DEFAULT_VERSION;
    Ok(sauth::packet(
        cx, &s, s.uid, &token, SDK_VER, extra, version,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cookies::Cookie;
    use crate::testing::{Bench, FakeHttp, Shown, NOW_MS};

    const NOW: i64 = NOW_MS / 1000;

    fn cookie(name: &str, value: &str) -> Cookie {
        Cookie {
            name: name.into(),
            value: value.into(),
            domain: "360.cn".into(),
            host_only: false,
            path: "/".into(),
            secure: false,
            expires: None,
        }
    }

    fn at(url: &str) -> Event {
        Event::Url {
            page: MAIN,
            url: url.into(),
        }
    }

    fn grant(token: &str) -> String {
        let ticket = json!({"access_token": token, "expires_in": "35210"});
        let data = json!({"qid": "9", "qoauth_token": ticket});
        seal(&json!({"errno": "0", "data": data}).to_string())
    }

    fn kept(expires: i64) -> Value {
        json!({"q": "u=1", "t": "s=2", "qid": "9", "token": "OLD", "expires": expires})
    }

    #[test]
    fn address_and_cipher_match_upstream() {
        // build_query(params, build_from(203840726)) for this device
        assert_eq!(address("0123456789abcdef"), "https://login.360.cn/api.php?parad=htvgUwReNroBi27dAZPocamXAzj2%2FDRgx%2BB6InwDmjmDRR1R6pIRB%2FirZph%2BkXnYUsYYG39Xu7EbZX851rNGdq%2FzuddTHQUO22P29Ya2gYxTD2l4kU4h5jm1gVveEzw6aHFpNnFe3QJYiHTPWL6WJP0jrdJ0F1UCdTNlO3kUYptS1FGg47HAMnJYm%2B1xd4ri9pGXSXcMefq%2Fot21UgchlGQ%2FlrYIeHWM2LAAttOqGlV3V0N48QpWJpdOY4u80TQSPFuYJFe74qEszlXoag6eVs%2BG3EQQLU4DbZDMwElbfM17d0KNuIZlcT4i32CA3CmeLeZbvnkGehoKaw8%2BgSkfOp2L0zK%2FVLj0GFSTtZ8BVMaLSxE9DxnC0Gji4qMLKgt10XLEASr9S2GbQkv%2F%2Bbl%2BWiLWDUqSW%2BTzfb1N%2B5W1kewBnbevoDYsp%2Ftc6quaWHfk0yPGleOYAP%2Fy%2FJXUaQjr3adjLkhWBZHPUDn%2F1nJTX50%3D&from=mpc_yxhezi_and_203840726");
        assert_eq!(java_quote("a b*~/名+"), "a+b*%7E%2F%E5%90%8D%2B");
        let sealed = "vLvepROyQpfkPY8gHvSbNj4QHsNzWCpZF4aYiFuzs4H98aTQpBC4hwl0A+Y/fPk4";
        let plain = json!({"errno": "0", "data": {"qid": "9", "n": "名"}});
        assert_eq!(open(sealed), Some(plain.clone()));
        assert_eq!(open(&java_quote(sealed)), Some(plain));
        assert_eq!(open("<html>"), None);
    }

    #[test]
    fn page_to_packet() {
        let http = FakeHttp::new();
        http.on("login.360.cn", 200, &grant("TOKEN"));
        http.accept_uni_sauth("u");
        let bench = Bench::new(&http);
        *bench.host.cookies.lock().unwrap() = vec![cookie("Q", "Q=u=1"), cookie("T", "s=2")];
        bench.host.push(at(START));
        bench.host.push(at("https://i.360.cn/"));
        let mut saved = Qihoo.login(&bench.cx()).unwrap();
        assert_eq!(saved["expires"], NOW + 35_210);
        let asked = http.sent_to("login.360.cn");
        assert_eq!(asked[0].header_value("Cookie"), Some("Q=u=1;T=s=2"));

        let packet = Qihoo.packet(&bench.cx(), &mut saved).unwrap();
        assert_eq!(packet.get("user_id"), Some("9"));
        assert_eq!(packet.get("token"), Some(b64("TOKEN").as_str()));
        assert_eq!(packet.get("login_channel"), Some(CHANNEL));
        assert_eq!(packet.get("app_channel"), Some("allysdk.360_assistant"));
        assert_eq!(http.sent_to("login.360.cn").len(), 1);
    }

    #[test]
    fn cookies_count_only_on_the_home_page() {
        for url in [
            "http://i.360.cn/",
            "https://i.360.cn.evil.example/",
            "https://i.360.cn/login?destUrl=https://i.360.cn/",
            "https://evil.example/index",
        ] {
            let http = FakeHttp::new();
            let bench = Bench::new(&http);
            *bench.host.cookies.lock().unwrap() = vec![cookie("Q", "1"), cookie("T", "2")];
            bench.host.push(at(url));
            assert_eq!(Qihoo.login(&bench.cx()), Err(Error::Cancelled));
        }
        assert!(is_home("https://i.360.cn/index?x=1"));
        // Signed in, but the cookies are not there yet.
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        bench.host.push(at("https://i.360.cn/"));
        assert_eq!(Qihoo.login(&bench.cx()), Err(Error::Cancelled));
    }

    #[test]
    fn refused_cookies_are_forgotten_by_the_page() {
        let http = FakeHttp::new();
        http.on("login.360.cn", 200, &seal(r#"{"errno":"1605"}"#));
        let bench = Bench::new(&http);
        *bench.host.cookies.lock().unwrap() = vec![cookie("Q", "1"), cookie("T", "2")];
        bench.host.push(at("https://i.360.cn/"));
        let refused = Error::Refused {
            step: STEP,
            code: 1605,
        };
        assert_eq!(Qihoo.login(&bench.cx()), Err(refused));
        assert!(bench.host.shown().contains(&Shown::Clear));
    }

    #[test]
    fn old_tokens_are_renewed_with_the_cookies() {
        for expires in [0, NOW + 300] {
            let http = FakeHttp::new();
            http.on("login.360.cn", 200, &grant("NEW"));
            http.accept_uni_sauth("u");
            let bench = Bench::new(&http);
            let mut saved = kept(expires);
            let packet = Qihoo.packet(&bench.cx(), &mut saved).unwrap();
            assert_eq!(packet.get("token"), Some(b64("NEW").as_str()));
            assert_eq!(saved["token"], "NEW");
            assert_eq!(saved["q"], "u=1");
        }
    }

    #[test]
    fn only_refused_cookies_ask_for_a_new_login() {
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        let result = Qihoo.packet(&bench.cx(), &mut kept(0));
        assert!(matches!(result, Err(Error::Network { .. })));
        http.on("login.360.cn", 502, "<html>");
        let result = Qihoo.packet(&bench.cx(), &mut kept(0));
        assert_eq!(result, Err(Error::Unexpected { step: STEP }));
        http.on("login.360.cn", 200, &seal(r#"{"errno":"1605"}"#));
        http.on("uni_sauth", 200, r#"{"code":401}"#);
        for expires in [0, NOW + 9_000] {
            let result = Qihoo.packet(&bench.cx(), &mut kept(expires));
            assert_eq!(result, Err(Error::Expired));
        }
        let result = Qihoo.packet(&bench.cx(), &mut Value::Null);
        assert_eq!(result, Err(Error::Expired));
    }
}
