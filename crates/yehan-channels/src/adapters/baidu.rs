//! 百度（旧版） (`baidu`). Baidu's account page leaves the `BDUSS` cookie, which the old
//! 多酷 game SDK exchanges for a game user, an access token and a sign to renew both.
//! Upstream: `baiduChannelHandler.py`, `baiduLogin/`.

use std::io::Read;

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use rsa::BigUint;
use serde_json::{json, Value};
use url::Url;

use crate::codec::{b64, hex, md5_hex, py_str, unb64};
use crate::cookies::Jar;
use crate::host::{Event, Page, View, MAIN};
use crate::http::Request;
use crate::params::baidu as p;
use crate::sauth::{self, AppVersion, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const CHANNEL: &str = "baidu";
const START: &str = "https://passport.baidu.com/v2/?login&u=https%3A%2F%2Fwww.baidu.com%2F";
const HOME: &str = "https://www.baidu.com/";
const ENDPOINT: &str = "https://sdkapi.u.duoku.com/game/call";
const MODULUS: &[u8] = b"B38B9F5D42DEF0BDEF067D3009B1E92475E130399C9DC7CC31F0361D6581D0245CB3AE5664D9337D9370C5CC842D9362F4F51A259DDF928080457A40E682A2BB";
const MAX_BODY: u64 = 1024 * 1024;

const HANDSHAKE: &str = "baidu.handshake";
/// Errors in the frame around an answer, e.g. 2: the server forgot the session.
const FRAME: &str = "baidu.frame";
const LOGIN: &str = "baidu.login";
const REFRESH: &str = "baidu.refresh";

const ACT_HANDSHAKE: u16 = 1;
const ACT_BDUSS: u16 = 2;
const ACT_REFRESH: u16 = 46;

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Baidu))
}

struct Baidu;

impl Adapter for Baidu {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let bduss = web_login(cx)?;
        // A refused cookie must not be offered again next time, and it can only be cleared
        // while the page is there. The answer comes later, so it is always cleared; what is
        // saved renews itself without it.
        cx.host.clear_site_data();
        cx.host.show(View::Busy("正在登录百度账号".into()));
        call(cx, ACT_BDUSS, &json!({ "BDUSS": bduss }), LOGIN)
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let known = |key| filled(saved, key).ok_or(Error::Expired);
        let (uid, account) = (known("uid")?, known("account_id")?);
        let body = json!({
            "AccountIDType": "0",
            "AccountIDValue": account,
            "AutoLoginSign": known("auto_login_sign")?,
        });
        let fresh = call(cx, ACT_REFRESH, &body, REFRESH).map_err(|e| match e {
            Error::Refused {
                code: 36005 | 36100,
                ..
            } => Error::Expired,
            other => other,
        })?;
        if filled(&fresh, "uid") != Some(uid) || filled(&fresh, "account_id") != Some(account) {
            return Err(Error::Expired);
        }
        *saved = fresh;

        let uid = py_str(&saved["uid"]);
        let token = py_str(&saved["access_token"]);
        let s = Session {
            login_channel: CHANNEL,
            app_channel: p::PROTOCOL_APP_CHANNEL,
            uid: &uid,
            session: &token,
            sdk_version: p::SDK_VER,
        };
        let guest = i32::from(saved["is_guest"] == true);
        let body = sauth::body(cx, &s, json!({ "is_unisdk_guest": guest }));
        let login = sauth::exchange(cx, &body, true)?;
        let auth = sauth::merged(json!({ "sdk_udid": cx.device.udid }), &body);
        let extra = sauth::extra(&auth, &login, Value::Null);
        let version = AppVersion {
            gv: p::VERSION_CODE,
            gvn: p::VERSION_NAME,
        };
        let packed = b64(&token);
        Ok(sauth::packet(
            cx,
            &s,
            &uid,
            &packed,
            p::SDK_VER,
            extra,
            version,
        ))
    }
}

/// The account page; it is done when it returns to Baidu's front page with the cookie.
fn web_login(cx: &Cx) -> Result<String> {
    let mut page = Page::new(START);
    page.size = (1060, 700);
    cx.host.browse(page);
    loop {
        let url = match cx.host.next(None)? {
            Some(
                Event::Url { page, url }
                | Event::Loaded {
                    page,
                    url,
                    ok: true,
                },
            ) if page == MAIN => url,
            _ => continue,
        };
        if !is_home(&url) {
            continue;
        }
        let jar = Jar(cx.host.cookies(HOME)?);
        let bduss = jar.value(HOME, "BDUSS", cx.now()).unwrap_or("");
        if !bduss.is_empty() && bduss.bytes().all(|b| b.is_ascii_graphic()) {
            return Ok(bduss.to_owned());
        }
    }
}

fn is_home(url: &str) -> bool {
    Url::parse(url).is_ok_and(|at| {
        at.scheme() == "https"
            && at.host_str() == Some("www.baidu.com")
            && at.port().is_none()
            && at.path() == "/"
    })
}

fn filled<'a>(from: &'a Value, key: &str) -> Option<&'a str> {
    from.get(key)?.as_str().filter(|v| !v.is_empty())
}

/// Sent as text in some answers and as a number in others.
fn integer(from: &Obj, key: &str) -> Option<i64> {
    let value = from.get(key)?;
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

fn text(from: &Obj, key: &str) -> Option<String> {
    let value = from.get(key)?;
    let text = value.is_string() || value.is_i64() || value.is_u64();
    text.then(|| py_str(value)).filter(|t| !t.is_empty())
}

struct Link {
    id: String,
    key: [u8; 16],
}

/// Opens a session and signs in with it; returns what to keep.
fn call(cx: &Cx, act: u16, body: &Value, step: &'static str) -> Result<Value> {
    let forgotten = Error::Refused {
        step: FRAME,
        code: 2,
    };
    let send = || {
        let link = handshake(cx)?;
        post(cx, act, body, &link.key, Some(&link.id), step)
    };
    let answer = match send() {
        Err(e) if e == forgotten => send()?,
        other => other?,
    };
    check(&answer, step)?;
    let read = || {
        Some(json!({
            "uid": text(&answer, "Uid")?,
            "access_token": text(&answer, "AccessToken")?,
            "account_id": text(&answer, "AccountID")?,
            "auto_login_sign": text(&answer, "AutoLoginSign")?,
            "is_guest": integer(&answer, "IsGuest")? != 0,
            "name": text(&answer, "DisplayName").or_else(|| text(&answer, "UserName")),
        }))
    };
    read().ok_or(Error::Unexpected { step })
}

fn check(answer: &Obj, step: &'static str) -> Result<()> {
    match integer(answer, "ResultCode") {
        Some(0) => Ok(()),
        Some(code) => Err(Error::Refused { step, code }),
        None => Err(Error::Unexpected { step }),
    }
}

fn handshake(cx: &Cx) -> Result<Link> {
    const ODD: Error = Error::Unexpected { step: HANDSHAKE };
    let mut modulus = BigUint::parse_bytes(MODULUS, 16).ok_or(ODD)?;
    // The server may ask once each for its other address, a new RSA key and a fresh start.
    let mut asked = Vec::new();
    loop {
        let mut key = [0u8; 16];
        (cx.random)(&mut key);
        let body = hello(cx, &key, &modulus);
        let answer = post(cx, ACT_HANDSHAKE, &body, &key, None, HANDSHAKE)?;
        let code = integer(&answer, "ResultCode").ok_or(ODD)?;
        if matches!(code, 1002..=1004) && !asked.contains(&code) {
            asked.push(code);
            if code == 1004 && !text(&answer, "SdkSysBackCallUrl").is_some_and(|u| is_endpoint(&u))
            {
                return Err(ODD);
            }
            if code == 1002 {
                let new = text(&answer, "PubKey").filter(|k| (128..=1024).contains(&k.len()));
                modulus = new
                    .and_then(|k| BigUint::parse_bytes(k.as_bytes(), 16))
                    .filter(|n| n.bits() >= 512)
                    .ok_or(ODD)?;
            }
            continue;
        }
        check(&answer, HANDSHAKE)?;
        if text(&answer, "BackCallUrl").is_some_and(|u| !is_endpoint(&u)) {
            return Err(ODD);
        }
        let id = text(&answer, "SessionId").filter(|s| s.is_ascii() && s.len() == 32);
        return Ok(Link {
            id: id.ok_or(ODD)?,
            key,
        });
    }
}

/// The server names its address itself, sometimes with `http`. It is always the known
/// one; anything else is not followed.
fn is_endpoint(url: &str) -> bool {
    Url::parse(url).is_ok_and(|at| {
        matches!(at.scheme(), "https" | "http")
            && at.host_str() == Some("sdkapi.u.duoku.com")
            && at.port().is_none()
            && at.path() == "/game/call"
            && at.query().is_none()
    })
}

fn hello(cx: &Cx, key: &[u8; 16], modulus: &BigUint) -> Value {
    let sealed = |text: &str| Value::from(hex(seal(key, text.as_bytes())));
    let device_id = md5_hex(format!("{CHANNEL}{}", cx.device.udid));
    let mut body = Obj::new();
    body.insert("Sign".into(), hex(rsa_seal(cx, key, modulus)).into());
    body.insert("AppKey".into(), sealed(p::APP_KEY));
    for field in [
        "IMSI",
        "IMEI",
        "AdId",
        "MAC1",
        "MAC",
        "ICCID",
        "MCC",
        "MNC",
        "CUID_ENCRYPT",
        "DeviceId",
        "OAID",
    ] {
        let value = if field == "DeviceId" { &device_id } else { "" };
        body.insert(field.into(), sealed(value));
    }
    body.insert("AccountTypePrefer".into(), "0".into());
    body.insert("AppVersionName".into(), p::VERSION_NAME.into());
    body.insert("AppVersionCode".into(), p::VERSION_CODE.into());
    Value::Object(body)
}

/// PKCS#1 v1.5. Done by hand because the server's key is only 512 bits long.
fn rsa_seal(cx: &Cx, data: &[u8], modulus: &BigUint) -> Vec<u8> {
    let size = modulus.bits().div_ceil(8);
    let mut filler = vec![0u8; size - 3 - data.len()];
    (cx.random)(&mut filler);
    let mut block = vec![0, 2];
    block.extend(filler.iter().map(|b| b % 255 + 1));
    block.push(0);
    block.extend_from_slice(data);
    let sealed = BigUint::from_bytes_be(&block)
        .modpow(&BigUint::from(65537u32), modulus)
        .to_bytes_be();
    let mut out = vec![0; size - sealed.len()];
    out.extend(sealed);
    out
}

fn seal(key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    cbc::Encryptor::<aes::Aes128>::new(key.into(), key.into())
        .encrypt_padded_vec_mut::<Pkcs7>(plain)
}

fn post(
    cx: &Cx,
    act: u16,
    body: &Value,
    key: &[u8; 16],
    session: Option<&str>,
    step: &'static str,
) -> Result<Obj> {
    let mut offset = [0u8; 1];
    (cx.random)(&mut offset);
    let wire = frame(act, body, key, session, offset[0] % 29);
    let request = Request::post(ENDPOINT)
        .header("Platform", "2")
        .header("SDKVersion", "4.4.9")
        .header("FWVersion", "10")
        .header("PhoneType", "Android")
        .header("Resolution", "1080x1920")
        .header("Network", "1")
        .header("Jailbreak", "0")
        .header("ChannelID", p::SDK_CHANNEL_ID)
        .header("Accept", "*/*")
        .header("Accept-Language", "zh-cn")
        .header("Accept-Charset", "UTF-8")
        .body(wire)
        .no_redirects();
    let answer = cx.http.send(&request).map_err(|e| e.at(step))?;
    if !(200..300).contains(&answer.status) {
        let code = answer.status.into();
        return Err(Error::Refused { step, code });
    }
    let odd = Error::Unexpected { step };
    let packet = unb64(&answer.text()).ok_or(odd.clone())?;
    let code = packet.get(3..7).and_then(|b| b.try_into().ok());
    match code.map(i32::from_le_bytes) {
        Some(0) => {}
        Some(code) if packet.len() >= 32 => {
            return Err(Error::Refused {
                step: FRAME,
                code: code.into(),
            })
        }
        _ => return Err(odd),
    }
    let answer = unframe(&packet, key).ok_or(odd)?;
    match integer(&answer, "ErrorCode") {
        Some(code @ -5000) => Err(Error::Refused { step, code }),
        _ => Ok(answer),
    }
}

/// 64 bytes of header, then JSON; encrypted once there is a session.
fn frame(act: u16, body: &Value, key: &[u8; 16], session: Option<&str>, offset: u8) -> Vec<u8> {
    let plain = body.to_string().into_bytes();
    let body = match session {
        Some(_) => seal(key, &plain),
        None => plain,
    };
    let at = usize::from(offset);
    let app_id: i32 = p::APP_ID.parse().expect("a number");
    let mut out = vec![0u8; 64];
    if let Some(id) = session {
        out[..32].copy_from_slice(id.as_bytes());
        out[34] = 4;
    }
    out[32] = 3;
    out[35..37].copy_from_slice(&act.to_le_bytes());
    out[37] = offset;
    out[38..42].copy_from_slice(&md5_hex(&body).as_bytes()[at..at + 4]);
    out[42..46].copy_from_slice(&app_id.to_le_bytes());
    out.extend(body);
    out
}

fn unframe(packet: &[u8], key: &[u8; 16]) -> Option<Obj> {
    let (header, body) = packet.split_at_checked(32)?;
    let at = usize::from(header[7]);
    let digest = md5_hex(body);
    if !digest
        .as_bytes()
        .get(at..at + 4)?
        .eq_ignore_ascii_case(&header[8..12])
    {
        return None;
    }
    let plain = match header[0] {
        0 => body.to_vec(),
        1 => {
            let mut out = Vec::new();
            let unpack = flate2::read::GzDecoder::new(body);
            unpack.take(MAX_BODY).read_to_end(&mut out).ok()?;
            out
        }
        4 => cbc::Decryptor::<aes::Aes128>::new(key.into(), key.into())
            .decrypt_padded_vec_mut::<Pkcs7>(body)
            .ok()?,
        _ => return None,
    };
    serde_json::from_slice(&plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cookies::Cookie;
    use crate::http::Response;
    use crate::testing::{Bench, FakeHttp, Shown};

    // The bench's random numbers: every key is 0, 1, 2, …
    const KEY: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    const SESSION: &str = "ssssssssssssssssssssssssssssssss";

    fn answer(encoding: u8, code: i32, body: &Value) -> Response {
        let plain = body.to_string().into_bytes();
        let body = match encoding {
            4 => seal(&KEY, &plain),
            1 => {
                let mut gz = flate2::read::GzEncoder::new(&plain[..], Default::default());
                let mut out = Vec::new();
                gz.read_to_end(&mut out).unwrap();
                out
            }
            _ => plain,
        };
        let mut packet = vec![0u8; 32];
        packet[0] = encoding;
        packet[3..7].copy_from_slice(&code.to_le_bytes());
        packet[7] = 28;
        packet[8..12].copy_from_slice(&md5_hex(&body).as_bytes()[28..]);
        packet.extend(body);
        Response {
            status: 200,
            body: b64(packet).into_bytes(),
            ..Response::default()
        }
    }

    fn act(r: &Request) -> u16 {
        u16::from_le_bytes([r.body[35], r.body[36]])
    }

    fn sent(r: &Request) -> Value {
        let body = r.body[64..].to_vec();
        let plain = match r.body[34] {
            0 => body,
            _ => cbc::Decryptor::<aes::Aes128>::new(&KEY.into(), &KEY.into())
                .decrypt_padded_vec_mut::<Pkcs7>(&body)
                .unwrap(),
        };
        serde_json::from_slice(&plain).unwrap()
    }

    fn welcome() -> Response {
        answer(1, 0, &json!({"ResultCode": 0, "SessionId": SESSION}))
    }

    fn user(token: &str) -> Value {
        json!({"ResultCode": "0", "Uid": 42, "AccessToken": token, "AccountID": "A",
               "AutoLoginSign": format!("sign of {token}"), "DisplayName": "名", "IsGuest": 0})
    }

    /// Answers the handshake and gives `login` to everything else.
    fn server(login: Value) -> FakeHttp {
        let http = FakeHttp::new();
        http.on_call("duoku.com", move |r| match act(r) {
            ACT_HANDSHAKE => welcome(),
            _ => answer(4, 0, &login),
        });
        http.accept_uni_sauth("u");
        http
    }

    fn at_home(bench: &Bench) {
        bench.host.push(Event::Loaded {
            page: MAIN,
            url: HOME.into(),
            ok: true,
        });
    }

    fn give_cookie(bench: &Bench) {
        bench.host.cookies.lock().unwrap().push(Cookie {
            name: "BDUSS".into(),
            value: "secret~1".into(),
            domain: "baidu.com".into(),
            host_only: false,
            path: "/".into(),
            secure: true,
            expires: None,
        });
    }

    fn saved() -> Value {
        json!({"uid": "42", "access_token": "OLD", "account_id": "A",
               "auto_login_sign": "SIGN", "is_guest": false, "name": null})
    }

    #[test]
    fn frames_match_upstream() {
        let body = json!({"A": "0", "B": "名/"});
        assert_eq!(
            hex(frame(ACT_REFRESH, &body, &KEY, Some(SESSION), 5)),
            "73737373737373737373737373737373737373737373737373737373737373730300042e000539663563d5cfa2000000000000000000000000000000000000005de938da95a4552acd002037836b6c89966ae078c7723b9ae4318eabe7043252"
        );
        assert_eq!(
            hex(frame(ACT_HANDSHAKE, &json!({"A": "0"}), &KEY, None, 0)),
            "000000000000000000000000000000000000000000000000000000000000000003000001000038366134d5cfa2000000000000000000000000000000000000007b2241223a2230227d"
        );
    }

    #[test]
    fn handshake_secrets_match_upstream() {
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        let modulus = BigUint::parse_bytes(MODULUS, 16).unwrap();
        let body = hello(&bench.cx(), &KEY, &modulus);
        assert_eq!(body["Sign"], "700202402b690d65a94d771beb8abe50868b2a0d3f12fcf403a4373123078971c0b7effa28070bbfed9e498105a293b2627941ab33b5efa58e1d14adf0059d06");
        assert_eq!(
            body["AppKey"],
            "e99809d8ceae4eb7437de4c6775a08cdfc4199b89b03c40b433771a9fd6cc397"
        );
        assert_eq!(body["IMEI"], "07feef74e1d5036e900eee118e949293");
    }

    #[test]
    fn web_page_to_packet() {
        let http = server(user("T"));
        let bench = Bench::new(&http);
        give_cookie(&bench);
        for forged in [
            "https://www.baidu.com.evil.example/",
            "http://www.baidu.com/",
        ] {
            bench.host.push(Event::Url {
                page: MAIN,
                url: forged.into(),
            });
        }
        at_home(&bench);
        let mut saved = Baidu.login(&bench.cx()).unwrap();
        assert_eq!(saved["access_token"], "T");
        assert!(!saved.to_string().contains("secret~1"));
        let asked = http.sent_to("duoku.com");
        assert_eq!(sent(&asked[1]), json!({"BDUSS": "secret~1"}));

        let packet = Baidu.packet(&bench.cx(), &mut saved).unwrap();
        assert_eq!(packet.get("user_id"), Some("42"));
        assert_eq!(packet.get("token"), Some(b64("T").as_str()));
        assert_eq!(packet.get("app_channel"), Some("allysdk.baidu"));
        assert_eq!(packet.get("gv"), Some("250501937"));
    }

    #[test]
    fn only_the_front_page_with_the_cookie_counts() {
        let http = server(user("T"));
        let bench = Bench::new(&http);
        at_home(&bench);
        assert_eq!(Baidu.login(&bench.cx()), Err(Error::Cancelled));
        give_cookie(&bench);
        bench.host.push(Event::Url {
            page: MAIN,
            url: "https://www.baidu.com/other".into(),
        });
        assert_eq!(Baidu.login(&bench.cx()), Err(Error::Cancelled));
        assert!(http.requests().is_empty());
    }

    #[test]
    fn a_refused_cookie_is_not_offered_again() {
        let http = server(json!({"ResultCode": 7}));
        let bench = Bench::new(&http);
        give_cookie(&bench);
        at_home(&bench);
        let refused = Error::Refused {
            step: LOGIN,
            code: 7,
        };
        assert_eq!(Baidu.login(&bench.cx()), Err(refused));
        // `show` closes the page, and without a page nothing is cleared.
        let shown = bench.host.shown();
        assert!(
            matches!(
                shown.as_slice(),
                [Shown::Browse(_), Shown::Clear, Shown::View(View::Busy(_))]
            ),
            "{shown:?}"
        );
    }

    #[test]
    fn packet_renews_what_is_saved() {
        let http = server(user("NEW"));
        let bench = Bench::new(&http);
        let mut saved = saved();
        Baidu.packet(&bench.cx(), &mut saved).unwrap();
        let asked = http.sent_to("duoku.com");
        assert_eq!(act(&asked[1]), ACT_REFRESH);
        assert_eq!(
            sent(&asked[1]),
            json!({"AccountIDType": "0", "AccountIDValue": "A", "AutoLoginSign": "SIGN"})
        );
        assert_eq!(saved["access_token"], "NEW");
        assert_eq!(saved["auto_login_sign"], "sign of NEW");
    }

    #[test]
    fn when_a_new_login_is_needed() {
        let refused = |code| Error::Refused {
            step: REFRESH,
            code,
        };
        let mut other = user("T");
        other["Uid"] = 43.into();
        for (body, expected) in [
            (json!({"ResultCode": 36005}), Error::Expired),
            (json!({"ResultCode": 36100}), Error::Expired),
            (json!({"ResultCode": 5}), refused(5)),
            (json!({"ResultCode": 0, "ErrorCode": -5000}), refused(-5000)),
            (
                json!({"ResultCode": 0}),
                Error::Unexpected { step: REFRESH },
            ),
            (other, Error::Expired),
        ] {
            let http = server(body);
            let bench = Bench::new(&http);
            let mut kept = saved();
            assert_eq!(Baidu.packet(&bench.cx(), &mut kept), Err(expected));
            assert_eq!(kept, saved());
        }
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        let result = Baidu.packet(&bench.cx(), &mut saved());
        assert!(matches!(result, Err(Error::Network { .. })));
        let result = Baidu.packet(&bench.cx(), &mut Value::Null);
        assert_eq!(result, Err(Error::Expired));
    }

    #[test]
    fn handshake_follows_the_server_but_not_to_other_places() {
        let run = |answers: Vec<Value>| {
            let http = FakeHttp::new();
            let left = std::sync::Mutex::new(answers.into_iter());
            http.on_call("duoku.com", move |_| {
                let next = left.lock().unwrap().next();
                next.map_or_else(welcome, |a| answer(0, 0, &a))
            });
            let bench = Bench::new(&http);
            let link = handshake(&bench.cx());
            (link.map(|l| l.id), http.requests().len())
        };
        let moved = |url: &str| json!({"ResultCode": 1004, "SdkSysBackCallUrl": url});
        let new_key = json!({"ResultCode": 1002, "PubKey": "C".repeat(256)});
        let again = json!({"ResultCode": 1003});
        let good = moved("http://sdkapi.u.duoku.com/game/call");
        let (link, asked) = run(vec![good, new_key, again.clone()]);
        assert_eq!((link.unwrap().as_str(), asked), (SESSION, 4));
        let (link, asked) = run(vec![moved("https://evil.example/game/call")]);
        assert_eq!((link.is_err(), asked), (true, 1));
        let (link, asked) = run(vec![again.clone(), again]);
        assert_eq!((link.is_err(), asked), (true, 2));
    }

    #[test]
    fn a_forgotten_session_is_opened_once_more() {
        for (failures, works) in [(1, true), (2, false)] {
            let http = FakeHttp::new();
            let left = std::sync::atomic::AtomicI32::new(failures);
            http.on_call("duoku.com", move |r| {
                if act(r) == ACT_HANDSHAKE {
                    welcome()
                } else if left.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                    answer(0, 2, &json!({}))
                } else {
                    answer(4, 0, &user("T"))
                }
            });
            http.accept_uni_sauth("u");
            let bench = Bench::new(&http);
            let result = Baidu.packet(&bench.cx(), &mut saved());
            assert_eq!(result.is_ok(), works);
            assert_eq!(http.sent_to("duoku.com").len(), 4);
        }
    }
}
