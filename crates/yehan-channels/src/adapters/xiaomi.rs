//! 小米 (`xiaomi_app`). Xiaomi account page, or QQ from there; both give a code that the
//! game centre exchanges for a long-lived ticket (`uuid` + `st`).
//! Upstream: `miChannelHandler.py`, `miLogin/`.

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit};
use serde_json::{json, Value};
use url::Url;

use crate::codec::{b64, py_json, py_str, query_value, unb64};
use crate::device::USER_AGENT;
use crate::host::{Event, Page, MAIN};
use crate::http::{Request, Response};
use crate::params::xiaomi::APP_ID;
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const CHANNEL: &str = "xiaomi_app";
const SDK_VERSION: &str = "3.3.0.7";
const KEY: &[u8; 16] = b"migc_game_sdkkey";
const SERVICE: &str = "http://account.migc.g.mi.com";

const START: &str = "https://account.xiaomi.com/fe/service/login/password?sid=newgamecenterweb&qs=%253Fsid%253Dnewgamecenterweb%2526callback%253Dhttps%25253A%25252F%25252Fgame.xiaomi.com%25252Fauth%25252Fmi_login&callback=https%3A%2F%2Fgame.xiaomi.com%2Fauth%2Fmi_login&_sign=GDzEamQvXougqttdJc8mC0nEyRA%3D&serviceParam=%7B%22checkSafePhone%22%3Afalse%2C%22checkSafeAddress%22%3Afalse%2C%22lsrp_score%22%3A0.0%7D&showActiveX=false&theme=&needTheme=false&bizDeviceType=&_locale=zh_CN";
const QQ: &str = "https://openmobile.qq.com/oauth2.0/m_authorize?client_id=1106134065&scope=all&redirect_uri=auth://tauth.qq.com/&style=qr&response_type=token";

/// How the player proved who they are, with the service's `accountType`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Proof {
    Xiaomi {
        code: String,
    },
    Qq {
        openid: String,
        access_token: String,
    },
}

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Xiaomi))
}

struct Xiaomi;

impl Adapter for Xiaomi {
    fn login(&self, cx: &Cx) -> Result<Value> {
        const STEP: &str = "xiaomi.oauth";
        let proof = prove(cx)?;
        let mut params = match &proof {
            Proof::Xiaomi { code } => vec![("accountType", "4"), ("code", code)],
            Proof::Qq {
                openid,
                access_token,
            } => vec![
                ("accountType", "2"),
                ("openid", openid),
                ("accessToken", access_token),
            ],
        };
        params.extend([("isSaveSt", "true"), ("appid", "2000202")]);
        let url = format!("{SERVICE}/misdk/v2/oauth");
        let request = Request::get(&url).query(&[("p", seal(&params))]);
        let answer = cx.http.send(&headers(request)).map_err(|e| e.at(STEP))?;
        let oauth = open(&answer).ok_or(Error::Unexpected { step: STEP })?;
        if oauth.get("code").and_then(Value::as_i64) != Some(0) {
            let code = oauth.get("code").and_then(Value::as_i64).unwrap_or(-1);
            return Err(Error::Refused { step: STEP, code });
        }
        if !has(&oauth, "uuid") || !has(&oauth, "st") {
            return Err(Error::Unexpected { step: STEP });
        }
        Ok(json!({
            "uuid": oauth["uuid"],
            "st": oauth["st"],
            "phone": phone(cx),
        }))
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        const STEP: &str = "xiaomi.session";
        let uuid = saved.get("uuid").cloned().ok_or(Error::Expired)?;
        let st = saved.get("st").map(py_str).ok_or(Error::Expired)?;
        let uid = py_str(&uuid);
        let mut params = vec![
            ("fuid", uid.as_str()),
            ("devAppId", APP_ID.trim_start_matches("mi_")),
            ("toke", &st), // the service really calls it that
        ];
        let phone = saved.get("phone").and_then(Value::as_object);
        let phone = phone.ok_or(Error::Expired)?;
        params.extend(
            phone
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str().unwrap_or(""))),
        );
        let url = format!("{SERVICE}/migc-sdk-account/getLoginAppAccount_v2");
        let request = headers(Request::post(&url)).form(&[("p", seal(&params))]);
        let answer = cx.http.send(&request).map_err(|e| e.at(STEP))?;
        let account = open(&answer).ok_or(Error::Unexpected { step: STEP })?;
        if account.get("retCode").and_then(Value::as_i64) != Some(200) {
            return Err(Error::Expired);
        }
        if !has(&account, "appAccountId") || !has(&account, "session") {
            return Err(Error::Unexpected { step: STEP });
        }
        let account_id = py_str(&account["appAccountId"]);
        let session = py_str(&account["session"]);

        let s = Session {
            login_channel: CHANNEL,
            app_channel: CHANNEL,
            uid: &account_id,
            session: &session,
            sdk_version: SDK_VERSION,
        };
        let body = sauth::body(cx, &s, Value::Null);
        let login = sauth::exchange(cx, &body, false)?;
        let more = py_json(&json!({"adv_channel": "0", "adid": "0"}));
        let realname = py_json(&json!({"realname_type": 0, "age": 18}));
        let front = json!({
            "extra_data": more,
            "get_access_token": "1",
            "sdk_udid": uuid,
            "realname": realname,
        });
        let extra = sauth::extra(
            &sauth::merged(front, &body),
            &login,
            json!({"extra_data": more, "realname": realname, "get_access_token": "1"}),
        );
        let token = b64(&session);
        Ok(sauth::packet(
            cx,
            &s,
            &uid,
            &token,
            "3.0.5.002",
            extra,
            sauth::DEFAULT_VERSION,
        ))
    }
}

/// The web part: password page → game centre → OAuth page → code.
fn prove(cx: &Cx) -> Result<Proof> {
    let mut page = Page::new(START);
    page.schemes = vec!["auth"];
    page.keep_cookies = false;
    page.links = vec![("qq", "用 QQ 登录".into())];
    cx.host.browse(page);
    let mut state: Option<String> = None;
    let mut qq = false;
    loop {
        let url = match cx.host.next(None)? {
            Some(Event::Reply(r)) if r.action == "qq" => {
                qq = true;
                cx.host.navigate(QQ);
                continue;
            }
            Some(Event::Url { page, url } | Event::Scheme { page, url }) if page == MAIN => url,
            _ => continue,
        };
        if let Some(proof) = read_proof(&url, state.as_deref(), qq) {
            return Ok(proof);
        }
        let Ok(at) = Url::parse(&url) else { continue };
        match (at.scheme(), at.host_str()) {
            ("https", Some("graph.qq.com")) if !qq => {
                qq = true;
                cx.host.navigate(QQ);
            }
            ("https", Some("game.xiaomi.com")) if !at.path().starts_with("/oauthcallback/") => {
                let new = cx.hex(32);
                cx.host.navigate(&format!("https://account.xiaomi.com/oauth2/authorize?client_id=2882303761517516898&response_type=code&scope=1%203&redirect_uri=http%3A%2F%2Fgame.xiaomi.com%2Foauthcallback%2Fmioauth&state={new}"));
                state = Some(new);
            }
            _ => {}
        }
    }
}

fn read_proof(url: &str, state: Option<&str>, qq: bool) -> Option<Proof> {
    let at = Url::parse(url).ok()?;
    if qq {
        let app = at.scheme() == "auth" && at.host_str() == Some("tauth.qq.com");
        let web = at.scheme() == "https"
            && at.host_str() == Some("imgcache.qq.com")
            && at.path() == "/open/connect/widget/mobile/login/proxy.htm";
        let value = |k| query_value(at.fragment()?, k).filter(|v| !v.is_empty());
        if !(app || web) {
            return None;
        }
        return Some(Proof::Qq {
            openid: value("openid")?,
            access_token: value("access_token")?,
        });
    }
    let ours = matches!(at.scheme(), "http" | "https")
        && at.host_str() == Some("game.xiaomi.com")
        && at.path() == "/oauthcallback/mioauth";
    let query = at.query()?;
    let same = state.is_some() && query_value(query, "state").as_deref() == state;
    let code = query_value(query, "code").filter(|c| !c.is_empty())?;
    (ours && same).then_some(Proof::Xiaomi { code })
}

fn has(o: &Obj, key: &str) -> bool {
    o.get(key)
        .is_some_and(|v| !v.is_null() && !py_str(v).is_empty())
}

fn headers(r: Request) -> Request {
    r.header("User-Agent", USER_AGENT)
        .header("Connection", "close")
}

/// The phone the game centre sees (`miLogin/consts.py`, `makeFakeDevice`).
fn phone(cx: &Cx) -> Value {
    const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let imei = cx.pick(
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
        8,
    );
    let model = format!("SM-{}", cx.pick(LETTERS, 4));
    let system = format!("{}_stable_{}", cx.pick(LETTERS, 2), cx.pick(LETTERS, 2));
    let build = format!("V{}IR release-keys", cx.pick(LETTERS, 3));
    json!({
        "imei": imei,
        "sdkVersion": "SDK_MI_SP_3.3.0.7",
        "channel": "meng_1449_177_android",
        "ua": format!("Xiaomi|{model}|{system}|{build}|64|{model}"),
        "currentChannel": "meng_1449_177_android",
        "imeiMd5": crate::codec::md5_hex(&imei),
        "firstChannel": "meng_1449_177_android",
        "oaid": "",
        "needRealNameInfo": "false",
        "needServiceToken": "true",
        "needRiskControl": "true",
    })
}

/// `k=v&…` without any escaping, AES-128-ECB, Base64.
fn seal(params: &[(&str, &str)]) -> String {
    let line: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let cipher = ecb::Encryptor::<aes::Aes128>::new(KEY.into());
    b64(cipher.encrypt_padded_vec_mut::<Pkcs7>(line.join("&").as_bytes()))
}

fn open(answer: &Response) -> Option<Obj> {
    let raw = unb64(&answer.text())?;
    let cipher = ecb::Decryptor::<aes::Aes128>::new(KEY.into());
    let plain = cipher.decrypt_padded_vec_mut::<Pkcs7>(&raw).ok()?;
    serde_json::from_slice(&plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Bench, FakeHttp, Shown};

    fn sealed(v: Value) -> String {
        let cipher = ecb::Encryptor::<aes::Aes128>::new(KEY.into());
        b64(cipher.encrypt_padded_vec_mut::<Pkcs7>(v.to_string().as_bytes()))
    }

    fn unsealed(p: &str) -> String {
        let cipher = ecb::Decryptor::<aes::Aes128>::new(KEY.into());
        String::from_utf8(
            cipher
                .decrypt_padded_vec_mut::<Pkcs7>(&unb64(p).unwrap())
                .unwrap(),
        )
        .unwrap()
    }

    fn url(u: &str) -> Event {
        Event::Url {
            page: MAIN,
            url: u.into(),
        }
    }

    #[test]
    fn password_page_to_packet() {
        let http = FakeHttp::new();
        http.on(
            "/misdk/v2/oauth",
            200,
            &sealed(json!({"code":0,"uuid":77,"st":"ST"})),
        );
        http.on(
            "getLoginAppAccount_v2",
            200,
            &sealed(json!({"retCode":200,"appAccountId":555,"session":"SESSION"})),
        );
        http.accept_uni_sauth("u");
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let state = cx.hex(32);
        bench.host.push(url("https://account.xiaomi.com/pass"));
        bench
            .host
            .push(url("https://game.xiaomi.com/auth/mi_login?x=1"));
        let back = "http://game.xiaomi.com/oauthcallback/mioauth?code=C%2B1&state=";
        bench.host.push(url(&format!("{back}forged")));
        bench.host.push(url(&format!("{back}{state}")));
        let mut saved = Xiaomi.login(&cx).unwrap();
        assert!(matches!(&bench.host.shown()[1], Shown::Navigate(u) if u.ends_with(&state)));
        let asked = http.sent_to("/misdk/v2/oauth");
        let p = query_value(asked[0].url.split_once('?').unwrap().1, "p").unwrap();
        assert_eq!(
            unsealed(&p),
            "accountType=4&code=C+1&isSaveSt=true&appid=2000202"
        );
        let packet = Xiaomi.packet(&cx, &mut saved).unwrap();
        assert_eq!(packet.get("user_id"), Some("77"));
        assert_eq!(packet.get("token"), Some(b64("SESSION").as_str()));
        assert_eq!(packet.get("login_channel"), Some(CHANNEL));
        let asked = http.sent_to("getLoginAppAccount_v2");
        let body = String::from_utf8(asked[0].body.clone()).unwrap();
        let p = unsealed(&query_value(&body, "p").unwrap());
        assert!(
            p.starts_with("fuid=77&devAppId=2882303761517637640&toke=ST&imei="),
            "{p}"
        );
    }

    #[test]
    fn qq_answers_only_count_in_qq_mode_and_from_the_right_place() {
        let good = "auth://tauth.qq.com/?#access_token=T&openid=O";
        let proof = Proof::Qq {
            openid: "O".into(),
            access_token: "T".into(),
        };
        assert_eq!(read_proof(good, None, true), Some(proof));
        assert_eq!(read_proof(good, None, false), None);
        let forged = "https://evil.example/open/connect/widget/mobile/login/proxy.htm#access_token=T&openid=O";
        assert_eq!(read_proof(forged, None, true), None);
        assert_eq!(
            read_proof("auth://tauth.qq.com/#openid=O", None, true),
            None
        );
    }

    #[test]
    fn a_refused_ticket_asks_for_a_new_login() {
        let http = FakeHttp::new();
        http.on(
            "getLoginAppAccount_v2",
            200,
            &sealed(json!({"retCode": 4002})),
        );
        let bench = Bench::new(&http);
        let mut saved = json!({"uuid": 1, "st": "x", "phone": {}});
        assert_eq!(Xiaomi.packet(&bench.cx(), &mut saved), Err(Error::Expired));
        assert_eq!(
            Xiaomi.packet(&bench.cx(), &mut Value::Null),
            Err(Error::Expired)
        );
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        assert!(matches!(
            Xiaomi.packet(&bench.cx(), &mut saved),
            Err(Error::Network { .. })
        ));
    }
}
