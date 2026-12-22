//! 荣耀 (`honor_sdk`). The account page or a QR code gives a long-lived account token that
//! can authorise the game silently; where it cannot, or if the player prefers, the game's
//! own authorisation page does. Either way ends in a game session (`openId` + `token`).
//! Upstream: `honorChannelHandler.py`, `honorLogin/`.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use url::Url;

use super::huawei::{
    bound_token, ctr_id, device_uuid, escaped_extra, number, object, patient, send, silent, text,
    xml_escape, xml_refusal, xml_result_code, xml_text, Traits, PAUSE,
};
use crate::codec::{b64, form, py_json, quote_plus};
use crate::cookies::Jar;
use crate::host::{Event, Page, Qr, View};
use crate::http::{Request, Response};
use crate::params::honor::{APP_ID, PACKAGE_NAME, SDK_VER};
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const CHANNEL: &str = "honor_sdk";
const ACCOUNT_APP: &str = "com.hihonor.id";
const ACCOUNT_VERSION: &str = "9.0.2.351";
const INTERFACE_VERSION: &str = "60101";
const FORM: &str = "application/x-www-form-urlencoded; charset=UTF-8";
const PAGE_AGENT: &str = "Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";
const OAUTH: &str = "https://login.platform.hihonorcloud.com/oauth2/v3/authorize";
const SCOPE: &str = "openid https://www.hihonor.com/auth/account/base.profile https://www.hihonor.com/auth/account/country";
const GAMES: &str =
    "https://gamecenter-api-drcn.hispace.hihonorcloud.com/game/union/sdk/v1/aggregate";
const APK_VERSION: i64 = 20014303;
const CORE_VERSION: &str = "80014303";
const TIMEOUT_MS: u32 = 30_000;
/// Refusals with this step concern the player's account, not the credentials.
const LOGIN_DATA: &str = "honor.login_data";

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Honor))
}

struct Honor;

impl Adapter for Honor {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut saved = json!({"device": device(cx)});
        let phone = Phone::of(&saved)?;
        let mut way = Way::Page;
        loop {
            let next = match way {
                Way::Oauth => oauth(cx, &phone)?,
                Way::Page | Way::Qr => account(cx, &phone, way)?,
            };
            let session = match next {
                Next::Way(other) => {
                    way = other;
                    continue;
                }
                Next::Code(code) => phone.login(cx, &code)?,
                Next::Account(account) => {
                    let session = phone.login_with(cx, &account);
                    saved["account"] = account.into();
                    match session {
                        Err(e) if !is_final(&e) => {
                            // This account has not allowed the game yet.
                            way = Way::Oauth;
                            continue;
                        }
                        session => session?,
                    }
                }
            };
            keep(&mut saved, session);
            return Ok(saved);
        }
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let session = Phone::of(saved)?.renew(cx, saved)?;
        let (open_id, token) = (session.open_id.clone(), session.token.clone());
        keep(saved, session);

        let s = Session {
            login_channel: CHANNEL,
            app_channel: CHANNEL,
            uid: &open_id,
            session: &token,
            sdk_version: SDK_VER,
        };
        let realname = json!({
            "realname": py_json(&json!({"realname_type": 0, "duration": 0})),
        });
        let body = sauth::body(cx, &s, realname.clone());
        let login = sauth::exchange(cx, &body, false)?;
        let front = json!({"sdk_udid": cx.device.udid, "realname": realname["realname"]});
        let extra = escaped_extra(&sauth::merged(front, &body), &login, realname, quote_plus);
        Ok(sauth::packet(
            cx,
            &s,
            &open_id,
            &b64(&token),
            SDK_VER,
            extra,
            sauth::DEFAULT_VERSION,
        ))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Page,
    Qr,
    Oauth,
}

enum Next {
    Way(Way),
    /// `serviceToken`, `siteId`, `userId`.
    Account(Obj),
    /// Authorisation code for the game.
    Code(String),
}

const WAYS: [(Way, &str, &str); 3] = [
    (Way::Page, "page", "用网页登录"),
    (Way::Qr, "qr", "用手机扫码登录"),
    (Way::Oauth, "oauth", "只授权第五人格"),
];

fn links(current: Way) -> Vec<(&'static str, String)> {
    WAYS.iter()
        .filter(|(way, ..)| *way != current)
        .map(|(_, action, label)| (*action, label.to_string()))
        .collect()
}

fn pressed(event: &Option<Event>) -> Option<Way> {
    let Some(Event::Reply(reply)) = event else {
        return None;
    };
    let way = WAYS.iter().find(|(_, action, _)| *action == reply.action);
    way.map(|(way, ..)| *way)
}

/// Sign in to the Honor account, on its page or by scanning the same address.
fn account(cx: &Cx, phone: &Phone, way: Way) -> Result<Next> {
    let mut expired = false;
    loop {
        let mut qr = QrLogin::open(cx, phone)?;
        let view = |note: &str| View::Qr {
            title: "荣耀账号扫码登录".into(),
            note: note.into(),
            code: Qr::Text(qr.content.clone()),
            links: links(way),
        };
        if way == Way::Page {
            let mut page = Page::new(&qr.content);
            page.user_agent = Some(PAGE_AGENT.into());
            page.size = (390, 844);
            page.links = links(way);
            cx.host.browse(page);
            if expired {
                cx.host.toast("登录页面已过期，请重新登录");
            }
        } else {
            cx.host
                .show(view("请用已登录荣耀账号的手机扫描二维码，并在手机上确认。"));
        }
        let scanned = view("已扫描，请在手机上确认。");
        let mut scanned = (way == Way::Qr).then_some(scanned);
        // On the page the player may take longer: only the server ends it.
        let deadline = (way == Way::Qr).then(|| cx.now() + 180);
        let mut misses = 0;
        while deadline.is_none_or(|d| cx.now() < d) {
            if let Some(other) = pressed(&cx.host.next(Some(PAUSE))?) {
                return Ok(Next::Way(other));
            }
            let Some(scan) = patient(&mut misses, qr.poll(cx, phone))? else {
                continue;
            };
            match text(&scan, "resultCode", "0").as_str() {
                "0" => {
                    if !text(&scan, "userID", "").is_empty() && !text(&scan, "code", "").is_empty()
                    {
                        cx.host.show(View::Busy("正在完成登录".into()));
                        return qr.exchange(cx, phone, &scan).map(Next::Account);
                    }
                }
                "103000200" => {}
                "103000201" => break,
                "103000202" => {
                    if let Some(view) = scanned.take() {
                        cx.host.show(view);
                    }
                }
                code => {
                    return Err(Error::Refused {
                        step: "honor.poll",
                        code: code.parse().unwrap_or(-1),
                    })
                }
            }
        }
        expired = true;
    }
}

/// The game's own authorisation page.
fn oauth(cx: &Cx, phone: &Phone) -> Result<Next> {
    phone.announce(cx);
    let mut verifier = [0u8; 32];
    (cx.random)(&mut verifier);
    let state = cx.uuid();
    let query = form(&[
        ("access_type", "offline"),
        ("response_type", "code"),
        ("client_id", APP_ID),
        ("redirect_uri", "honorid://redirect_url"),
        ("scope", SCOPE),
        (
            "code_challenge",
            &challenge(&URL_SAFE_NO_PAD.encode(verifier)),
        ),
        ("code_challenge_method", "S256"),
        ("nonce", &cx.uuid()),
        ("display", "touch"),
        ("state", &state),
    ]);
    let mut page = Page::new(format!("{OAUTH}?{query}"));
    page.schemes = vec!["honorid"];
    page.links = links(Way::Oauth);
    cx.host.browse(page);
    loop {
        let event = cx.host.next(None)?;
        if let Some(other) = pressed(&event) {
            return Ok(Next::Way(other));
        }
        if let Some(Event::Scheme { url, .. }) = event {
            if let Some(code) = read_code(&url, &state) {
                cx.host.show(View::Busy("正在完成登录".into()));
                return Ok(Next::Code(code));
            }
        }
    }
}

/// The game centre redeems the code itself, so the verifier is never asked for.
fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

fn read_code(url: &str, state: &str) -> Option<String> {
    let at = Url::parse(url).ok()?;
    let ours = at.scheme() == "honorid"
        && at.authority() == "redirect_url"
        && matches!(at.path(), "" | "/");
    let all = |key: &str| -> Vec<String> {
        at.query_pairs()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .collect()
    };
    let mut codes = all("code");
    let valid = ours && all("error").is_empty() && all("state") == [state] && codes.len() == 1;
    codes.pop().filter(|code| valid && !code.is_empty())
}

/// The account service's hosts by site: account pages, account service, tokens.
fn hosts(site: &str) -> Option<[&'static str; 3]> {
    Some(match site {
        "1" => [
            "hnid-drcn.cloud.hihonor.com",
            "hnid-drcn.platform.hihonorcloud.com",
            "login.platform.hihonorcloud.com",
        ],
        "5" => [
            "hnid-dra.cloud.hihonor.com",
            "hnid-dra.platform.hihonorcloud.com",
            "hnoauth-login-dra.cloud.hihonor.com",
        ],
        "7" => [
            "hnid-dre.cloud.hihonor.com",
            "hnid-dre.platform.hihonorcloud.com",
            "hnoauth-login-dre.cloud.hihonor.com",
        ],
        "8" => [
            "hnid-drru.cloud.hihonor.com",
            "hnid-drru.platform.hihonorcloud.com",
            "hnoauth-login-drru.cloud.hihonor.com",
        ],
        _ => return None,
    })
}

/// A request to the account service, without `PKG` and what depends on it.
fn account_request(cx: &Cx, phone: &Phone, host: &str, path: &str, content_type: &str) -> Request {
    Request::post(&format!("https://{host}{path}"))
        .query(&[
            ("Version", INTERFACE_VERSION),
            ("cVersion", &format!("HiHonorID_{ACCOUNT_VERSION}")),
            ("blackScreen", "0"),
            ("appBrand", "HONOR"),
            ("ctrID", &ctr_id(cx)),
        ])
        .header("Content-Type", content_type)
        .header("x-apk-version", ACCOUNT_VERSION)
        .header("UUID", &phone.uuid)
        .timeout_ms(TIMEOUT_MS)
}

/// One QR code and the cookies that belong to it.
struct QrLogin {
    jar: Jar,
    content: String,
    code: String,
    site: String,
    token: String,
}

impl QrLogin {
    fn open(cx: &Cx, phone: &Phone) -> Result<Self> {
        const STEP: &str = "honor.qr";
        let mut qr = QrLogin {
            jar: Jar::default(),
            content: String::new(),
            code: String::new(),
            site: "1".into(),
            token: String::new(),
        };
        let body = form(&[
            ("version", INTERFACE_VERSION),
            ("appID", ACCOUNT_APP),
            ("loginChannel", "7000700"),
            ("reqClientType", "701"),
            ("confirmFlag", "1"),
            ("lang", "zh_CN"),
        ]);
        let host = hosts("1").map_or("", |h| h[0]);
        let path = "/DimensionalCode/getqrInfo";
        let info = object(&qr.post(cx, phone, host, path, body, FORM, STEP)?, STEP)?;
        qr.content = text(&info, "content", "");
        qr.token = text(&info, "qrToken", "");
        if let Ok(content) = Url::parse(&qr.content) {
            for (key, value) in content.query_pairs().filter(|(_, v)| !v.is_empty()) {
                match &*key {
                    "qRCode" => qr.code = value.into_owned(),
                    "qrSiteID" => qr.site = value.into_owned(),
                    _ => {}
                }
            }
        }
        if qr.code.is_empty() || qr.token.is_empty() || hosts(&qr.site).is_none() {
            return Err(Error::Unexpected { step: STEP });
        }
        Ok(qr)
    }

    #[allow(clippy::too_many_arguments)]
    fn post(
        &mut self,
        cx: &Cx,
        phone: &Phone,
        host: &str,
        path: &str,
        body: String,
        content_type: &str,
        step: &'static str,
    ) -> Result<Response> {
        let mut request = account_request(cx, phone, host, path, content_type)
            .header("PKG", ACCOUNT_APP)
            .header("Authorization", (cx.now_ms)().to_string())
            .body(body);
        let url = request.url.clone();
        if let Some(cookies) = self.jar.header(&url, cx.now()) {
            request = request.header("Cookie", cookies);
        }
        let answer = send(cx, request, step)?;
        self.jar.absorb(&url, &answer, cx.now());
        Ok(answer)
    }

    fn poll(&mut self, cx: &Cx, phone: &Phone) -> Result<Obj> {
        const STEP: &str = "honor.poll";
        let host = hosts(&self.site).ok_or(Error::Unexpected { step: STEP })?[0];
        let body = form(&[("qrToken", &self.token)]);
        let path = "/DimensionalCode/async";
        object(&self.post(cx, phone, host, path, body, FORM, STEP)?, STEP)
    }

    fn exchange(&mut self, cx: &Cx, phone: &Phone, scan: &Obj) -> Result<Obj> {
        const STEP: &str = "honor.exchange";
        let site = text(scan, "siteID", "1");
        let host = hosts(&site).ok_or(Error::Unexpected { step: STEP })?[1];
        let user = text(scan, "userID", "");
        let fields = [
            ("version", INTERFACE_VERSION),
            ("accountType", &text(scan, "accountType", "0")),
            ("userAccount", &text(scan, "userAccount", "")),
            ("userID", &user),
            ("qrCode", &self.code),
            ("qrSiteID", &self.site),
            ("code", &text(scan, "code", "")),
            ("appID", ACCOUNT_APP),
            ("reqClientType", "7"),
            ("loginChannel", "7000000"),
            ("osVersion", &phone.android),
            ("plmn", ""),
            ("uuid", &phone.uuid),
            ("languageCode", "zh_CN"),
            ("deviceSecure", "0"),
            ("mainAcctLogin", "1"),
            ("clientID", ""),
            ("riskToken", &text(scan, "riskToken", "")),
        ]
        .map(|(tag, value)| element(tag, value));
        let info = [
            ("deviceID", phone.uuid.as_str()),
            ("deviceType", "6"),
            ("terminalType", "Android"),
        ]
        .map(|(tag, value)| element(tag, value));
        let xml = format!(
            "<?xml version='1.0' encoding='utf-8'?>\n<LoginByQrCodeReq>{}<deviceInfo>{}</deviceInfo><loginType>1</loginType></LoginByQrCodeReq>",
            fields.concat(),
            info.concat(),
        );
        let path = "/AccountServer/IDM/loginByQrCode";
        let answer = self.post(cx, phone, host, path, xml, "text/html; charset=UTF-8", STEP)?;
        let answer = answer.text();
        let token = xml_text(&answer, "serviceToken");
        if xml_result_code(&answer) != 0 || token.is_empty() {
            return Err(xml_refusal(&answer, STEP));
        }
        let confirmed = xml_text(&answer, "userID");
        let mut account = Obj::new();
        account.insert("serviceToken".into(), token.into());
        account.insert("siteId".into(), site.into());
        let user = if confirmed.is_empty() {
            user
        } else {
            confirmed
        };
        account.insert("userId".into(), user.into());
        Ok(account)
    }
}

/// Like Python's `ElementTree` writes it.
fn element(tag: &str, value: &str) -> String {
    if value.is_empty() {
        format!("<{tag} />")
    } else {
        format!("<{tag}>{}</{tag}>", xml_escape(value))
    }
}

/// What the game centre hands out for one sign-in.
struct GameSession {
    open_id: String,
    token: String,
    name: String,
}

fn keep(saved: &mut Value, session: GameSession) {
    saved["session"] = json!({"openId": session.open_id, "token": session.token});
    if !session.name.is_empty() {
        saved["name"] = session.name.into();
    }
}

/// A new authorisation would not change this answer.
fn is_final(e: &Error) -> bool {
    matches!(
        e,
        Error::Network { .. }
            | Error::Refused {
                step: LOGIN_DATA,
                code: 7008 | 7009
            }
    )
}

/// The phone Honor sees (`_make_fake_device`).
fn device(cx: &Cx) -> Value {
    let traits = Traits::of(cx, CHANNEL);
    json!({
        "uuid": device_uuid(cx, CHANNEL),
        "deviceId": traits.id,
        "brand": traits.one_of(0, &["HONOR", "Samsung", "Xiaomi"]),
        "phoneType": format!("SM-{}", traits.letters(1, 4)),
        "androidVersion": traits.one_of(5, &["12", "13", "14"]),
    })
}

struct Phone {
    uuid: String,
    id: String,
    brand: String,
    model: String,
    android: String,
}

impl Phone {
    fn of(saved: &Value) -> Result<Self> {
        let device = saved.get("device").and_then(Value::as_object);
        let device = device.ok_or(Error::Expired)?;
        Ok(Phone {
            uuid: text(device, "uuid", ""),
            id: text(device, "deviceId", ""),
            brand: text(device, "brand", "HONOR"),
            model: text(device, "phoneType", "unknown"),
            android: text(device, "androidVersion", "12"),
        })
    }

    /// First with the game session itself, then with the account.
    fn renew(&self, cx: &Cx, saved: &Value) -> Result<GameSession> {
        if let Some(old) = saved.get("session").and_then(Value::as_object) {
            match self.refresh(cx, old) {
                Err(e) if !is_final(&e) => {}
                done => return done,
            }
        }
        let account = saved.get("account").and_then(Value::as_object);
        match self.login_with(cx, account.ok_or(Error::Expired)?) {
            Err(e @ Error::Refused { .. }) if !is_final(&e) => Err(Error::Expired),
            done => done,
        }
    }

    fn refresh(&self, cx: &Cx, old: &Obj) -> Result<GameSession> {
        let (open_id, token) = (text(old, "openId", ""), text(old, "token", ""));
        if open_id.is_empty() || token.is_empty() {
            return Err(Error::Expired);
        }
        let body = json!({
            "amsPackageName": "com.hihonor.gameassistant.gameservice",
            "appVersionCode": 0,
            "realNameAuthMode": 0,
            "scene": 0,
            "trackingStr": "",
            "tInfo": self.terminal(&open_id, &token),
        });
        read_session(&self.game_centre(cx, "configLogin", body, "honor.refresh")?)
    }

    fn login_with(&self, cx: &Cx, account: &Obj) -> Result<GameSession> {
        self.announce(cx);
        let code = self.authorize(cx, account)?;
        self.login(cx, &code)
    }

    fn login(&self, cx: &Cx, code: &str) -> Result<GameSession> {
        let body = json!({
            "amsPackageName": "com.hihonor.gameassistant.gameservice",
            "appId": APP_ID,
            "oauthCode": code,
            "realNameAuthMode": 0,
            "scene": 0,
            "trackingStr": "",
            "tInfo": self.terminal("", ""),
        });
        read_session(&self.game_centre(cx, "login", body, "honor.login")?)
    }

    /// The real SDK fetches its settings before every authorisation. Nothing in them is
    /// needed here, and a failure does not matter.
    fn announce(&self, cx: &Cx) {
        let body = json!({
            "amsPackageName": "com.hihonor.gameassistant.gameservice",
            "appVersionCode": 0,
            "tInfo": self.terminal("", ""),
        });
        let _ = self.game_centre(cx, "config", body, "honor.config");
    }

    /// A code for the game from the account token, without the player.
    fn authorize(&self, cx: &Cx, account: &Obj) -> Result<String> {
        const STEP: &str = "honor.token";
        let token = text(account, "serviceToken", "");
        let site = text(account, "siteId", "1");
        if token.is_empty() {
            return Err(Error::Expired);
        }
        let host = hosts(&site).ok_or(Error::Expired)?[2];
        let body = form(&[
            ("grant_type", "service_token"),
            ("service_token", &bound_token(&token, PACKAGE_NAME)),
            ("scope", "openid"),
            ("device_type", "6"),
            ("package_name", PACKAGE_NAME),
            ("siteId", &site),
            ("device_id", &self.uuid),
            ("need_code", "true"),
            ("app_version", ""),
            ("client_id", APP_ID),
        ]);
        let request = account_request(cx, self, host, "/oauth2/v3/silent_token", FORM)
            .query(&[("client_id", APP_ID)])
            .header("PKG", PACKAGE_NAME)
            .header("APPID", APP_ID)
            .header("UID", text(account, "userId", ""))
            .body(body);
        let code = text(&object(&silent(cx, request, STEP)?, STEP)?, "code", "");
        (!code.is_empty()).then_some(code).ok_or(Error::Expired)
    }

    fn game_centre(&self, cx: &Cx, method: &str, body: Value, step: &'static str) -> Result<Obj> {
        let request = Request::post(&format!("{GAMES}/{method}"))
            .header("apkVer", APK_VERSION.to_string())
            .header("core-version", CORE_VERSION)
            .header("Area-Id", "1")
            .header("sdk-version", CORE_VERSION)
            .header("x-uuid", &self.id)
            .header("Content-Type", "application/json")
            .timeout_ms(TIMEOUT_MS)
            .body(py_json(&body));
        object(&send(cx, request, step)?, step)
    }

    fn terminal(&self, open_id: &str, access_token: &str) -> Value {
        json!({
            "openId": open_id,
            "accessToken": access_token,
            "randomId": self.id,
            "chId": "HONOR_01",
            "pName": PACKAGE_NAME,
            "apkVer": APK_VERSION,
            "apkVerName": "2.0.14.301",
            "hman": self.brand,
            "htype": self.model,
            "osVer": self.android,
            "language": "zh_CN",
        })
    }
}

/// `parse_session`: login and refresh wrap the same data differently.
fn read_session(answer: &Obj) -> Result<GameSession> {
    const STEP: &str = "honor.session";
    let inner = |o: &Obj, key: &str| -> Option<Obj> {
        let inner = o.get(key)?.as_object()?;
        (!inner.is_empty()).then(|| inner.clone())
    };
    accepted(answer, STEP)?;
    let wrapper = inner(answer, "loginData")
        .or_else(|| inner(answer, "data"))
        .ok_or(Error::Unexpected { step: STEP })?;
    accepted(&wrapper, LOGIN_DATA)?;
    let login = inner(&wrapper, "data").unwrap_or(wrapper);
    let union = inner(&login, "unionToken").ok_or(Error::Unexpected { step: STEP })?;
    let value = |key: &str| {
        let value = union.get(key).and_then(Value::as_str).unwrap_or("");
        (!value.is_empty())
            .then(|| value.to_owned())
            .ok_or(Error::Unexpected { step: STEP })
    };
    Ok(GameSession {
        open_id: value("openId")?,
        token: value("token")?,
        name: text(&login, "displayName", ""),
    })
}

fn accepted(o: &Obj, step: &'static str) -> Result<()> {
    match o
        .get("errorCode")
        .filter(|v| !v.is_null())
        .map_or(0, number)
    {
        0 => Ok(()),
        code => Err(Error::Refused { step, code }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::unb64;
    use crate::host::MAIN;
    use crate::testing::{Bench, FakeHttp, Shown};

    // Expected requests: recorded from the upstream Python with the clock and the
    // "random" numbers of `Bench`.
    const TAIL: &str = "Version=60101&cVersion=HiHonorID_9.0.2.351&blackScreen=0&appBrand=HONOR&ctrID=17980992000006048260482604826048";
    const TERMINAL: &str = r#""randomId": "d1", "chId": "HONOR_01", "pName": "com.netease.dwrg.honor", "apkVer": 20014303, "apkVerName": "2.0.14.301", "hman": "HONOR", "htype": "SM-AB12", "osVer": "13", "language": "zh_CN"}}"#;
    const CONTENT: &str = "https://hnid-drcn.cloud.hihonor.com/q?qRCode=Q%2B1&qrSiteID=1";
    const SESSION: &str = r#"{"errorCode":0,"data":{"errorCode":"0","data":{"displayName":"小明","unionToken":{"openId":"O2","token":"T+2"}}}}"#;
    /// `Cx::uuid` with the numbers of `Bench`.
    const STATE: &str = "00010203-0405-4607-8809-0a0b0c0d0e0f";

    fn body(r: &Request) -> String {
        String::from_utf8(r.body.clone()).unwrap()
    }

    fn saved() -> Value {
        json!({
            "device": {"uuid": "11111111-2222-4333-a444-555555555555", "deviceId": "d1",
                "brand": "HONOR", "phoneType": "SM-AB12", "androidVersion": "13"},
            "account": {"serviceToken": "0123456789abcdefghij+/KLMN==", "siteId": "5", "userId": "77"},
            "session": {"openId": "O", "token": "T/+"},
        })
    }

    fn account_service(http: &FakeHttp) {
        http.on(
            "getqrInfo",
            200,
            &json!({"content": CONTENT, "qrToken": "QT+1"}).to_string(),
        );
        http.on("DimensionalCode/async", 200, r#"{"resultCode":"0","userID":"77","userAccount":"a&b<c>","code":"C1","siteID":"5","riskToken":"R"}"#);
        http.on("loginByQrCode", 200, r#"<R resultCode="0"><serviceToken>0123456789abcdefghij+/KLMN==</serviceToken><userID>78</userID></R>"#);
    }

    fn game_service(http: &FakeHttp) {
        http.on("silent_token", 200, r#"{"code":"CO/1"}"#);
        http.on("aggregate/login", 200, SESSION);
        http.on("aggregate/configLogin", 200, SESSION);
        http.accept_uni_sauth("u 1@h");
    }

    fn tick() -> Event {
        Event::Loaded {
            page: MAIN,
            url: "about:blank".into(),
            ok: true,
        }
    }

    fn back(url: &str) -> Event {
        Event::Scheme {
            page: MAIN,
            url: url.into(),
        }
    }

    #[test]
    fn the_page_leads_to_a_packet() {
        let http = FakeHttp::new();
        account_service(&http);
        game_service(&http);
        let bench = Bench::new(&http);
        let cx = bench.cx();
        bench.host.push(tick());
        let mut kept = Honor.login(&cx).unwrap();
        assert!(matches!(&bench.host.shown()[0], Shown::Browse(p) if p.url == CONTENT));
        assert_eq!(kept["name"], "小明");
        assert_eq!(kept["account"]["userId"], "78");
        assert_eq!(kept["account"]["siteId"], "5");

        let asked = &http.sent_to("getqrInfo")[0];
        assert_eq!(
            asked.url,
            format!("https://hnid-drcn.cloud.hihonor.com/DimensionalCode/getqrInfo?{TAIL}")
        );
        assert_eq!(body(asked), "version=60101&appID=com.hihonor.id&loginChannel=7000700&reqClientType=701&confirmFlag=1&lang=zh_CN");
        assert_eq!(
            body(&http.sent_to("DimensionalCode/async")[0]),
            "qrToken=QT%2B1"
        );

        let packet = Honor.packet(&cx, &mut kept).unwrap();
        assert_eq!(packet.get("user_id"), Some("O2"));
        assert_eq!(packet.get("token"), Some(b64("T+2").as_str()));
        assert_eq!(packet.get("login_channel"), Some("honor_sdk"));
        assert_eq!(packet.get("sdk_version"), Some("2.0.14.301"));
        let extra: Obj = serde_json::from_str(packet.get("extra_unisdk_data").unwrap()).unwrap();
        let line = unb64(extra["SAUTH_STR"].as_str().unwrap()).unwrap();
        let line = String::from_utf8(line).unwrap();
        assert!(
            line.starts_with("sdk_udid=0123456789abcdef&realname=%7B%22realname_type%22%3A+0%2C+%22duration%22%3A+0%7D&gameid=h55&"),
            "{line}"
        );
        assert!(line.ends_with("&username=u+1%40h"), "{line}");
    }

    #[test]
    fn account_requests_match_upstream() {
        let http = FakeHttp::new();
        account_service(&http);
        game_service(&http);
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let kept = saved();
        let phone = Phone::of(&kept).unwrap();
        let mut qr = QrLogin::open(&cx, &phone).unwrap();
        let scan = qr.poll(&cx, &phone).unwrap();
        qr.exchange(&cx, &phone, &scan).unwrap();
        let asked = &http.sent_to("loginByQrCode")[0];
        assert_eq!(
            asked.url,
            format!(
                "https://hnid-dra.platform.hihonorcloud.com/AccountServer/IDM/loginByQrCode?{TAIL}"
            )
        );
        assert_eq!(body(asked), "<?xml version='1.0' encoding='utf-8'?>\n<LoginByQrCodeReq><version>60101</version><accountType>0</accountType><userAccount>a&amp;b&lt;c&gt;</userAccount><userID>77</userID><qrCode>Q+1</qrCode><qrSiteID>1</qrSiteID><code>C1</code><appID>com.hihonor.id</appID><reqClientType>7</reqClientType><loginChannel>7000000</loginChannel><osVersion>13</osVersion><plmn /><uuid>11111111-2222-4333-a444-555555555555</uuid><languageCode>zh_CN</languageCode><deviceSecure>0</deviceSecure><mainAcctLogin>1</mainAcctLogin><clientID /><riskToken>R</riskToken><deviceInfo><deviceID>11111111-2222-4333-a444-555555555555</deviceID><deviceType>6</deviceType><terminalType>Android</terminalType></deviceInfo><loginType>1</loginType></LoginByQrCodeReq>");

        phone
            .login_with(&cx, kept["account"].as_object().unwrap())
            .map(|_| ())
            .unwrap();
        let asked = &http.sent_to("silent_token")[0];
        assert_eq!(asked.url, format!("https://hnoauth-login-dra.cloud.hihonor.com/oauth2/v3/silent_token?{TAIL}&client_id=104450525"));
        assert_eq!(body(asked), "grant_type=service_token&service_token=0123456789abcdefghij97d362bcb4de9c0f02efb1451b0a2b108cc5a6eb2b3681f7ffff6e9a8ba0e043&scope=openid&device_type=6&package_name=com.netease.dwrg.honor&siteId=5&device_id=11111111-2222-4333-a444-555555555555&need_code=true&app_version=&client_id=104450525");
        assert_eq!(asked.header_value("PKG"), Some("com.netease.dwrg.honor"));
        assert_eq!(asked.header_value("UID"), Some("77"));
        assert_eq!(asked.header_value("Authorization"), None);
        let front = r#"{"amsPackageName": "com.hihonor.gameassistant.gameservice", "#;
        let nobody = r#""tInfo": {"openId": "", "accessToken": "", "#;
        assert_eq!(
            body(&http.sent_to("aggregate/config")[0]),
            format!(r#"{front}"appVersionCode": 0, {nobody}{TERMINAL}"#)
        );
        assert_eq!(
            body(&http.sent_to("aggregate/login")[0]),
            format!(
                r#"{front}"appId": "104450525", "oauthCode": "CO/1", "realNameAuthMode": 0, "scene": 0, "trackingStr": "", {nobody}{TERMINAL}"#
            )
        );
        phone
            .refresh(&cx, kept["session"].as_object().unwrap())
            .map(|_| ())
            .unwrap();
        assert_eq!(
            body(&http.sent_to("aggregate/configLogin")[0]),
            format!(
                r#"{front}"appVersionCode": 0, "realNameAuthMode": 0, "scene": 0, "trackingStr": "", "tInfo": {{"openId": "O", "accessToken": "T/+", {TERMINAL}"#
            )
        );
    }

    #[test]
    fn an_account_that_never_allowed_the_game_is_asked_to() {
        let http = FakeHttp::new();
        account_service(&http);
        game_service(&http);
        http.on("silent_token", 200, r#"{"error":1}"#);
        let bench = Bench::new(&http);
        bench.host.push(tick());
        let good = format!("honorid://redirect_url?code=C%2B2&state={STATE}");
        bench.host.push(back(&good.replace(STATE, "forged")));
        bench.host.push(back(&good));
        let kept = Honor.login(&bench.cx()).unwrap();
        assert_eq!(kept["session"]["openId"], "O2");
        assert_eq!(kept["account"]["userId"], "78");
        let shown = bench.host.shown();
        let Shown::Browse(page) = &shown[2] else {
            panic!("{shown:?}")
        };
        assert_eq!(page.url, "https://login.platform.hihonorcloud.com/oauth2/v3/authorize?access_type=offline&response_type=code&client_id=104450525&redirect_uri=honorid%3A%2F%2Fredirect_url&scope=openid+https%3A%2F%2Fwww.hihonor.com%2Fauth%2Faccount%2Fbase.profile+https%3A%2F%2Fwww.hihonor.com%2Fauth%2Faccount%2Fcountry&code_challenge=6oZqdX5MOLq_qBJ8vppAnT4fk6AP8UiP9zX8-Rev_9A&code_challenge_method=S256&nonce=00010203-0405-4607-8809-0a0b0c0d0e0f&display=touch&state=00010203-0405-4607-8809-0a0b0c0d0e0f");
        assert!(body(&http.sent_to("aggregate/login")[0]).contains(r#""oauthCode": "C+2""#));
    }

    #[test]
    fn only_our_own_return_address_counts() {
        let read = |url: &str| read_code(url, "S");
        assert_eq!(
            read("honorid://redirect_url/?state=S&code=C").as_deref(),
            Some("C")
        );
        for forged in [
            "https://redirect_url/?state=S&code=C",
            "honorid://other?state=S&code=C",
            "honorid://redirect_url:1?state=S&code=C",
            "honorid://redirect_url/x?state=S&code=C",
            "honorid://redirect_url?state=X&code=C",
            "honorid://redirect_url?code=C",
            "honorid://redirect_url?state=S&state=S&code=C",
            "honorid://redirect_url?state=S&code=C&code=D",
            "honorid://redirect_url?state=S&code=",
            "honorid://redirect_url?state=S&code=C&error=1",
        ] {
            assert_eq!(read(forged), None, "{forged}");
        }
    }

    #[test]
    fn the_ways_to_log_in_lead_to_each_other() {
        let http = FakeHttp::new();
        account_service(&http);
        http.on(
            "DimensionalCode/async",
            200,
            r#"{"resultCode":"103000202"}"#,
        );
        let bench = Bench::new(&http);
        bench.host.reply("qr", &[]);
        bench.host.push(tick());
        bench.host.push(tick());
        bench.host.reply("oauth", &[]);
        bench.host.reply("page", &[]);
        assert_eq!(Honor.login(&bench.cx()), Err(Error::Cancelled));
        let shown = bench.host.shown();
        assert_eq!(shown.len(), 5);
        assert!(
            matches!(&shown[1], Shown::View(View::Qr { code: Qr::Text(t), .. }) if t == CONTENT)
        );
        assert!(matches!(&shown[2], Shown::View(View::Qr { note, .. }) if note.contains("已扫描")));
        assert!(matches!(&shown[3], Shown::Browse(p) if p.schemes == ["honorid"]));
        assert!(matches!(&shown[4], Shown::Browse(p) if p.url == CONTENT));
    }

    #[test]
    fn an_expired_page_is_opened_again_and_a_refusal_ends_it() {
        let http = FakeHttp::new();
        account_service(&http);
        http.on("DimensionalCode/async", 200, r#"{"resultCode":103000201}"#);
        let bench = Bench::new(&http);
        bench.host.push(tick());
        assert_eq!(Honor.login(&bench.cx()), Err(Error::Cancelled));
        assert_eq!(http.sent_to("getqrInfo").len(), 2);
        assert!(matches!(bench.host.shown()[2], Shown::Toast(_)));

        http.on("DimensionalCode/async", 200, r#"{"resultCode":"42"}"#);
        bench.host.push(tick());
        let refused = Error::Refused {
            step: "honor.poll",
            code: 42,
        };
        assert_eq!(Honor.login(&bench.cx()), Err(refused));
    }

    #[test]
    fn the_account_replaces_a_dead_game_session() {
        let http = FakeHttp::new();
        game_service(&http);
        http.on("aggregate/configLogin", 200, r#"{"errorCode":"1001"}"#);
        let bench = Bench::new(&http);
        let mut kept = saved();
        Honor.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(kept["session"], json!({"openId": "O2", "token": "T+2"}));
        assert_eq!(http.sent_to("silent_token").len(), 1);

        http.on("silent_token", 400, r#"{"error":1}"#);
        assert_eq!(Honor.packet(&bench.cx(), &mut kept), Err(Error::Expired));
        kept["account"] = Value::Null;
        assert_eq!(Honor.packet(&bench.cx(), &mut kept), Err(Error::Expired));
        assert_eq!(
            Honor.packet(&bench.cx(), &mut Value::Null),
            Err(Error::Expired)
        );
    }

    #[test]
    fn a_new_login_is_not_asked_for_when_it_cannot_help() {
        let http = FakeHttp::new();
        game_service(&http);
        http.on(
            "aggregate/configLogin",
            200,
            r#"{"loginData":{"errorCode":7008}}"#,
        );
        let bench = Bench::new(&http);
        let refused = Error::Refused {
            step: LOGIN_DATA,
            code: 7008,
        };
        assert_eq!(Honor.packet(&bench.cx(), &mut saved()), Err(refused));
        assert!(http.sent_to("silent_token").is_empty());

        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        let offline = Error::Network {
            step: "honor.refresh",
            code: 12029,
        };
        assert_eq!(Honor.packet(&bench.cx(), &mut saved()), Err(offline));
    }
}
