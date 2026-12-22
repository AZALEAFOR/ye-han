//! 华为 (`huawei`). The account page or a QR code confirms a Huawei account on "this phone";
//! that gives a long-lived `serviceToken`, from which every packet draws a fresh access
//! token and game signature.
//! Upstream: `huaChannelHandler.py`, `huaLogin/`.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{json, Value};
use url::Url;

use crate::codec::{b64, form, py_json, py_json_compact, py_str, quote, sha256_hex, unhex};
use crate::cookies::Jar;
use crate::host::{choose, Choice, Event, Page, Qr, View, MAIN};
use crate::http::{Request, Response};
use crate::params::huawei::{APP_ID, CP_ID, PACKAGE_NAME};
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const CHANNEL: &str = "huawei";
const SDK_VERSION: &str = "6.1.0.301";
const QR_SERVICE: &str = "https://id1.cloud.huawei.com/DimensionalCode";
const ACCOUNTS: &str = "https://setting1.hicloud.com/AccountServer/IDM";
const TOKENS: &str = "https://oauth-login.platform.hicloud.com/oauth2/v3/silent_token";
const GAMES: &str = "https://jgw-drcn.jos.dbankcloud.cn/gameservice/api/gbClientApi";
const VERSION: &str = "Version=53000&cVersion=HwID_5.3.0.312&blackScreen=0&appBrand=HUAWEI";
const AGENT: &str = "com.huawei.hwid/5.3.0.312 (Linux; Android 12; SM-G9910) RestClient/5.3.0.312";
const PAGE_AGENT: &str = "Mozilla/5.0 (Linux; Android 13; SM-G9910) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";
const FORM: &str = "application/x-www-form-urlencoded; charset=UTF-8";
const TIMEOUT_MS: u32 = 30_000;
pub(super) const PAUSE: Duration = Duration::from_millis(500);

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Huawei))
}

struct Huawei;

impl Adapter for Huawei {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut way = Way::Page;
        let (mut qr, scan) = loop {
            let mut qr = QrLogin::open(cx)?;
            let next = match way {
                Way::Page => qr.on_page(cx)?,
                Way::Qr => qr.on_phone(cx)?,
            };
            match next {
                Next::Way(other) => way = other,
                Next::Scan(scan) => break (qr, scan),
            }
        };
        let uuid = device_uuid(cx, CHANNEL);
        let (service_token, name) = qr.exchange(cx, &scan, &uuid)?;
        Ok(json!({
            "serviceToken": service_token,
            "name": name,
            "uuid": uuid,
            "device": device(cx),
        }))
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let mut game = Game::open(cx, saved)?;
        let account = game.pick_account(saved)?;
        let signed = game.sign()?;
        if let Some(account) = account {
            saved["gameAccount"] = account.into();
        }

        let player = text(&signed, "playerId", "");
        let signature = text(&signed, "gameAuthSign", "");
        let ts = text(&signed, "ts", "");
        let level = signed.get("playerLevel").map_or("None".into(), py_str);
        let realname = py_json(&json!({"realname_type": 0, "duration": 0}));
        let s = Session {
            login_channel: CHANNEL,
            app_channel: CHANNEL,
            uid: &player,
            session: &signature,
            sdk_version: SDK_VERSION,
        };
        let more = json!({
            "anonymous": "",
            "get_access_token": "0",
            "extra_data": level,
            "timestamp": ts,
            "realname": realname,
        });
        let body = sauth::body(cx, &s, more.clone());
        let login = sauth::exchange(cx, &body, false)?;
        let front = json!({
            "extra_data": level,
            "get_access_token": "0",
            "sdk_udid": cx.device.udid,
            "realname": realname,
        });
        // The game reads this as a form: a bare `+` in the signature would become a space.
        let extra = escaped_extra(&sauth::merged(front, &body), &login, more, quote);
        Ok(sauth::packet(
            cx,
            &s,
            &player,
            &b64(&signature),
            SDK_VERSION,
            extra,
            sauth::DEFAULT_VERSION,
        ))
    }
}

#[derive(Clone, Copy)]
enum Way {
    Page,
    Qr,
}

enum Next {
    Way(Way),
    Scan(Obj),
}

/// One QR code and the cookies that belong to it. The account page is the address inside
/// the code, so both ways end with the same confirmation.
struct QrLogin {
    jar: Jar,
    content: String,
    code: String,
    token: String,
    expires_ms: i64,
}

impl QrLogin {
    fn open(cx: &Cx) -> Result<Self> {
        const STEP: &str = "huawei.qr";
        let mut qr = QrLogin {
            jar: Jar::default(),
            content: String::new(),
            code: String::new(),
            token: String::new(),
            expires_ms: 0,
        };
        let body = "version=53000&appID=com.huawei.hwid&loginChannel=7000700&reqClientType=701&confirmFlag=1&lang=zh_CN";
        let url = format!("{QR_SERVICE}/getqrInfo?{VERSION}");
        let info = object(&qr.post(cx, &url, body.into(), FORM, STEP)?, STEP)?;
        qr.content = text(&info, "content", "");
        qr.code = text(&info, "qrCode", "");
        qr.token = text(&info, "qrToken", "");
        qr.expires_ms = text(&info, "expiredTime", "0").parse().unwrap_or(0);
        if qr.content.is_empty() || qr.token.is_empty() {
            return Err(Error::Unexpected { step: STEP });
        }
        Ok(qr)
    }

    fn post(
        &mut self,
        cx: &Cx,
        url: &str,
        body: String,
        content_type: &str,
        step: &'static str,
    ) -> Result<Response> {
        let url = format!("{url}&ctrID={}", ctr_id(cx));
        let mut request = signed_on(cx, &url, content_type).body(body);
        if let Some(cookies) = self.jar.header(&url, cx.now()) {
            request = request.header("Cookie", cookies);
        }
        let answer = send(cx, request, step)?;
        self.jar.absorb(&url, &answer, cx.now());
        Ok(answer)
    }

    fn poll(&mut self, cx: &Cx) -> Result<Obj> {
        const STEP: &str = "huawei.poll";
        let url = format!("{QR_SERVICE}/async?{VERSION}");
        let body = format!("qrToken={}", self.token);
        object(&self.post(cx, &url, body, FORM, STEP)?, STEP)
    }

    fn on_page(&mut self, cx: &Cx) -> Result<Next> {
        let mut page = Page::new(&self.content);
        page.user_agent = Some(PAGE_AGENT.into());
        page.size = (390, 844);
        page.links = vec![("qr", "用手机扫码登录".into())];
        cx.host.browse(page);
        loop {
            match cx.host.next(None)? {
                Some(Event::Reply(r)) if r.action == "qr" => return Ok(Next::Way(Way::Qr)),
                Some(Event::Url { page, url }) if page == MAIN && is_success(&url) => break,
                _ => {}
            }
        }
        cx.host.show(View::Busy("正在完成登录".into()));
        let mut misses = 0;
        for _ in 0..5 {
            if let Some(scan) = patient(&mut misses, self.poll(cx))? {
                if !text(&scan, "userID", "").is_empty() {
                    return Ok(Next::Scan(scan));
                }
            }
            cx.host.next(Some(PAUSE))?;
        }
        Err(Error::Unexpected {
            step: "huawei.confirm",
        })
    }

    fn on_phone(&mut self, cx: &Cx) -> Result<Next> {
        cx.host.show(View::Qr {
            title: "华为账号扫码登录".into(),
            note: "请用已登录华为账号的手机扫描二维码，并在手机上确认。".into(),
            code: Qr::Text(self.content.clone()),
            links: vec![("page", "用网页登录".into())],
        });
        // The expiry is the server's clock; with a wrong local one fall back to 3 minutes.
        let mut deadline = self.expires_ms / 1000 - 5;
        if deadline <= cx.now() {
            deadline = cx.now() + 180;
        }
        let mut misses = 0;
        while cx.now() < deadline {
            match cx.host.next(Some(PAUSE))? {
                Some(Event::Reply(r)) if r.action == "page" => return Ok(Next::Way(Way::Page)),
                _ => {}
            }
            if let Some(scan) = patient(&mut misses, self.poll(cx))? {
                if !text(&scan, "userID", "").is_empty() {
                    return Ok(Next::Scan(scan));
                }
            }
        }
        Ok(Next::Way(Way::Qr))
    }

    /// The confirmed code for `serviceToken` and the account's nickname.
    fn exchange(&mut self, cx: &Cx, scan: &Obj, uuid: &str) -> Result<(String, String)> {
        const STEP: &str = "huawei.exchange";
        let value = |key, default| xml_escape(&text(scan, key, default));
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><LoginByQrCodeReq><version>53000</version>\
             <accountType>{}</accountType><userAccount>{}</userAccount><userID>{}</userID>\
             <qrCode>{}</qrCode><qrSiteID>{}</qrSiteID><code>{}</code>\
             <appID>com.huawei.hwid</appID><reqClientType>7</reqClientType>\
             <loginChannel>7000000</loginChannel><osVersion>12</osVersion><plmn></plmn>\
             <uuid>{uuid}</uuid><languageCode>zh_CN</languageCode><deviceSecure>0</deviceSecure>\
             <mainAcctLogin>1</mainAcctLogin><clientID></clientID><riskToken></riskToken>\
             <deviceInfo><deviceID>{uuid}</deviceID><deviceType>6</deviceType>\
             <terminalType>Android</terminalType></deviceInfo><loginType>1</loginType>\
             </LoginByQrCodeReq>",
            value("accountType", "0"),
            value("userAccount", ""),
            value("userID", ""),
            xml_escape(&self.code),
            value("siteID", "1"),
            value("code", ""),
        );
        let url = format!("{ACCOUNTS}/loginByQrCode?{VERSION}");
        let answer = self.post(cx, &url, xml, "text/html; charset=UTF-8", STEP)?;
        let answer = answer.text();
        let token = xml_text(&answer, "serviceToken");
        if token.is_empty() {
            return Err(xml_refusal(&answer, STEP));
        }
        Ok((token, xml_text(&answer, "nickName")))
    }
}

/// Which regional host the page ends on is not known. The address only says when to ask
/// the server for the result; nothing is taken from it.
fn is_success(url: &str) -> bool {
    Url::parse(url)
        .is_ok_and(|u| u.scheme() == "https" && u.path().ends_with("/CAS/mobile/loginSuccess.html"))
}

/// The game service on behalf of one account.
struct Game<'a> {
    cx: &'a Cx<'a>,
    service_token: String,
    uuid: String,
    device: Obj,
    access_token: String,
}

impl<'a> Game<'a> {
    fn open(cx: &'a Cx<'a>, saved: &Value) -> Result<Self> {
        let saved = saved.as_object().ok_or(Error::Expired)?;
        let device = saved.get("device").and_then(Value::as_object);
        let mut game = Game {
            cx,
            service_token: text(saved, "serviceToken", ""),
            uuid: text(saved, "uuid", ""),
            device: device.ok_or(Error::Expired)?.clone(),
            access_token: String::new(),
        };
        game.renew()?;
        Ok(game)
    }

    fn renew(&mut self) -> Result<()> {
        const STEP: &str = "huawei.token";
        if self.service_token.chars().count() < 20 {
            return Err(Error::Expired);
        }
        let url = format!(
            "{TOKENS}?client_id={APP_ID}&sdkVersion=61400300&ctrID={}",
            ctr_id(self.cx)
        );
        let body = form(&[
            ("grant_type", "service_token"),
            (
                "service_token",
                &bound_token(&self.service_token, PACKAGE_NAME),
            ),
            ("scope", "openid"),
            ("device_type", "6"),
            ("package_name", PACKAGE_NAME),
            ("siteId", "1"),
            ("device_id", &self.uuid),
            ("need_code", "true"),
            ("client_id", APP_ID),
        ]);
        let request = signed_on(self.cx, &url, "application/x-www-form-urlencoded").body(body);
        let answer = object(&silent(self.cx, request, STEP)?, STEP)?;
        if !text(&answer, "error", "").is_empty() {
            return Err(Error::Expired);
        }
        self.access_token = text(&answer, "access_token", "");
        if self.access_token.is_empty() {
            return Err(Error::Unexpected { step: STEP });
        }
        Ok(())
    }

    fn call(&mut self, step: &'static str, method: &str, params: &[(&str, &str)]) -> Result<Obj> {
        let mut body: Vec<(&str, String)> = [
            ("hmsSdkVersionCode", "60100302"),
            ("hmsSdkVersionName", "6.1.0.302"),
            ("hmsApkVersionName", "6.14.0.302"),
            ("hmsApkVersionCode", "61400302"),
            ("kitver", "61400300"),
            ("thirdAppVersion", "1.5.99"),
            ("clientPackage", "com.huawei.gamebox"),
            ("locale", "zh_CN"),
            ("timeZone", "Asia/Shanghai"),
            ("serviceType", "47"),
            ("odm", "0"),
            ("countryCode", "CN"),
        ]
        .map(|(k, v)| (k, v.to_owned()))
        .into();
        let device = self.device.clone();
        body.extend(device.iter().map(|(k, v)| (k.as_str(), py_str(v))));
        body.push(("method", method.into()));
        body.push(("appId", APP_ID.into()));
        body.push(("gamePackage", PACKAGE_NAME.into()));
        body.extend(params.iter().map(|(k, v)| (*k, v.to_string())));
        body.push(("cpId", CP_ID.into()));
        let agent = format!(
            "com.huawei.hms.game/6.14.0.300 (Linux; Android 12; {}) RestClient/7.0.6.300",
            text(&device, "phoneType", "")
        );
        for retry in [true, false] {
            let mut body = body.clone();
            body.push(("accessToken", self.access_token.clone()));
            let request = Request::post(GAMES)
                .header("User-Agent", &agent)
                .form(&body)
                .timeout_ms(TIMEOUT_MS);
            let answer = object(&send(self.cx, request, step)?, step)?;
            let code = answer.get("rtnCode").map_or(-1, number);
            match code {
                0 => return Ok(answer),
                2 if retry => self.renew()?,
                2 => return Err(Error::Expired),
                _ => return Err(Error::Refused { step, code }),
            }
        }
        unreachable!("the second round always returns")
    }

    /// Make the wanted game account (游戏号) the one the server signs for. `None` when
    /// the game has no such accounts.
    fn pick_account(&mut self, saved: &Value) -> Result<Option<String>> {
        let accounts = match self.accounts() {
            Ok(list) => list,
            Err(Error::Refused { .. } | Error::Unexpected { .. }) => Vec::new(),
            Err(e) => return Err(e),
        };
        if accounts.is_empty() {
            return Ok(None);
        }
        let known = saved.get("gameAccount").and_then(Value::as_str);
        let wanted = match known.filter(|id| accounts.iter().any(|a| a.id == *id)) {
            Some(id) => id.to_owned(),
            None => {
                let options = accounts.iter().enumerate().map(|(i, a)| Choice {
                    id: a.id.clone(),
                    label: if a.name.is_empty() {
                        format!("游戏号 {}", i + 1)
                    } else {
                        a.name.clone()
                    },
                    detail: if a.current { "当前使用" } else { "" }.into(),
                });
                choose(
                    self.cx.host,
                    "选择华为游戏号",
                    "以后都用选中的游戏号登录第五人格。",
                    options.collect(),
                )?
            }
        };
        let current: Vec<&str> = accounts
            .iter()
            .filter(|a| a.current)
            .map(|a| a.id.as_str())
            .collect();
        if current != [wanted.as_str()] {
            self.call(
                "huawei.switch",
                "client.hms.gs.user.switchLoginAccount",
                &[("gaOutId", &wanted)],
            )?;
            // The old access token still belongs to the previous game account.
            self.renew()?;
        }
        Ok(Some(wanted))
    }

    fn accounts(&mut self) -> Result<Vec<GameAccount>> {
        const STEP: &str = "huawei.accounts";
        let answer = self.call(
            STEP,
            "client.hms.gs.user.getLoginAccounts",
            &[("needDetail", "1")],
        )?;
        let list = answer.get("accountList").and_then(Value::as_array);
        let list: Option<Vec<GameAccount>> = list
            .ok_or(Error::Unexpected { step: STEP })?
            .iter()
            .map(|item| {
                let item = item.as_object()?;
                let id = item.get("gaOutId")?.as_str().filter(|id| !id.is_empty())?;
                Some(GameAccount {
                    id: id.to_owned(),
                    name: text(item, "name", ""),
                    current: text(item, "isDefault", "") == "1",
                })
            })
            .collect();
        let list = list.ok_or(Error::Unexpected { step: STEP })?;
        let ids: HashSet<&str> = list.iter().map(|a| a.id.as_str()).collect();
        if ids.len() != list.len() {
            return Err(Error::Unexpected { step: STEP });
        }
        Ok(list)
    }

    fn sign(&mut self) -> Result<Obj> {
        const STEP: &str = "huawei.sign";
        let extra = format!("json={}", py_json_compact(&json!({"appId": APP_ID})));
        let answer = self.call(
            STEP,
            "client.hms.gs.getGameAuthSign",
            &[("idType", "2"), ("gamePopTime", "0"), ("extraBody", &extra)],
        )?;
        let code = answer.get("checkResult").map_or(0, number);
        if code != 0 {
            return Err(Error::Refused { step: STEP, code });
        }
        let complete = ["playerId", "gameAuthSign", "ts"]
            .iter()
            .all(|k| !text(&answer, k, "").is_empty());
        complete
            .then_some(answer)
            .ok_or(Error::Unexpected { step: STEP })
    }
}

struct GameAccount {
    id: String,
    name: String,
    current: bool,
}

fn signed_on(cx: &Cx, url: &str, content_type: &str) -> Request {
    Request::post(url)
        .header("Connection", "Keep-Alive")
        .header("Content-Type", content_type)
        .header("Authorization", (cx.now_ms)().to_string())
        .header("User-Agent", AGENT)
        .timeout_ms(TIMEOUT_MS)
}

/// The phone the game service sees (`makeFakeDevice`), in the order it is sent.
fn device(cx: &Cx) -> Value {
    let traits = Traits::of(cx, CHANNEL);
    let brand = traits.one_of(0, &["Samsung", "Huawei", "Xiaomi", "OPPO"]);
    json!({
        "deviceIdType": 4,
        "deviceId": traits.id,
        "brand": brand,
        "romVersion": format!("V{}IR release-keys", traits.letters(1, 3)),
        "androidVersion": traits.one_of(4, &["12", "13", "11"]),
        "manufacturer": brand,
        "phoneType": format!("SM-{}", traits.letters(5, 4)),
    })
}

// Shared with 荣耀, whose account service is a copy of this one.

/// What a channel gets to know about the phone. Derived from the account's `Device`, so
/// that signing in again comes from the same phone, but different for each channel.
pub(super) struct Traits {
    /// 64 hex digits.
    pub id: String,
    raw: Vec<u8>,
}

impl Traits {
    pub fn of(cx: &Cx, channel: &str) -> Self {
        let raw = sha256_hex(format!("{channel}:traits:{}", cx.device.udid));
        Traits {
            id: sha256_hex(format!("{channel}:id:{}", cx.device.udid)),
            raw: unhex(&raw).unwrap_or_default(),
        }
    }

    pub fn one_of(&self, at: usize, list: &[&'static str]) -> &'static str {
        list[self.raw[at] as usize % list.len()]
    }

    pub fn letters(&self, at: usize, len: usize) -> String {
        const LETTERS: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        self.raw[at..at + len]
            .iter()
            .map(|b| LETTERS[*b as usize % 36] as char)
            .collect()
    }
}

/// Looks like a random UUID, but stays the same for the account's phone.
pub(super) fn device_uuid(cx: &Cx, channel: &str) -> String {
    let h = sha256_hex(format!("{channel}:uuid:{}", cx.device.udid));
    [
        &h[..8],
        &h[8..12],
        &format!("4{}", &h[13..16]),
        &format!("a{}", &h[17..20]),
        &h[20..32],
    ]
    .join("-")
}

pub(super) fn ctr_id(cx: &Cx) -> String {
    format!("{}{}", (cx.now_ms)(), cx.digits(19))
}

/// The account token as the app `package` would present it.
pub(super) fn bound_token(token: &str, package: &str) -> String {
    let front: String = token.chars().take(20).collect();
    front + &sha256_hex(format!("{token}:{package}"))
}

/// Send, and sort out HTTP errors: an overloaded server counts as a network problem.
pub(super) fn send(cx: &Cx, request: Request, step: &'static str) -> Result<Response> {
    let answer = cx.http.send(&request).map_err(|e| e.at(step))?;
    let code = answer.status;
    match code {
        200..=299 => Ok(answer),
        429 | 500.. => Err(Error::Network {
            step,
            code: code.into(),
        }),
        _ => Err(Error::Refused {
            step,
            code: code.into(),
        }),
    }
}

/// `send` for a request that presents the account token: 400 and 401 mean it is dead.
pub(super) fn silent(cx: &Cx, request: Request, step: &'static str) -> Result<Response> {
    send(cx, request, step).map_err(|e| match e {
        Error::Refused {
            code: 400 | 401, ..
        } => Error::Expired,
        e => e,
    })
}

/// While waiting for the player a few failed polls in a row do not matter.
pub(super) fn patient(misses: &mut u32, answer: Result<Obj>) -> Result<Option<Obj>> {
    match answer {
        Err(Error::Network { .. }) if *misses < 4 => {
            *misses += 1;
            Ok(None)
        }
        answer => {
            *misses = 0;
            answer.map(Some)
        }
    }
}

pub(super) fn object(answer: &Response, step: &'static str) -> Result<Obj> {
    serde_json::from_slice(&answer.body).map_err(|_| Error::Unexpected { step })
}

/// `str(o.get(key) or default)`.
pub(super) fn text(o: &Obj, key: &str, default: &str) -> String {
    match o.get(key) {
        None | Some(Value::Null | Value::Bool(false)) => default.into(),
        Some(v) if v.as_i64() == Some(0) || v.as_str() == Some("") => default.into(),
        Some(v) => py_str(v),
    }
}

/// A result code, sent as a number or as text; -1 if it is neither.
pub(super) fn number(v: &Value) -> i64 {
    py_str(v).parse().unwrap_or(-1)
}

/// `extra_unisdk_data` with escaped values in `SAUTH_STR`.
pub(super) fn escaped_extra(
    auth: &Obj,
    login: &Obj,
    more: Value,
    escape: fn(&str) -> String,
) -> String {
    let mut with_name = auth.clone();
    let name = login.get("username").cloned().unwrap_or_default();
    with_name.insert("username".into(), name);
    let line: Vec<String> = with_name
        .iter()
        .map(|(k, v)| format!("{k}={}", escape(&py_str(v))))
        .collect();
    let out = json!({
        "SAUTH_STR": b64(line.join("&")),
        "SAUTH_JSON": b64(py_json(&Value::Object(auth.clone()))),
    });
    let more = more.as_object().cloned().unwrap_or_default();
    py_json(&Value::Object(sauth::merged(out, &more)))
}

pub(super) fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The text at the start of the first element called `tag`; empty if there is none.
pub(super) fn xml_text(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    for (at, _) in xml.match_indices(&open) {
        let rest = &xml[at + open.len()..];
        if !rest.starts_with(|c: char| c == '>' || c == '/' || c.is_ascii_whitespace()) {
            continue;
        }
        let Some((attributes, content)) = rest.split_once('>') else {
            break;
        };
        if attributes.ends_with('/') {
            return String::new();
        }
        if let Some(plain) = content.trim_start().strip_prefix("<![CDATA[") {
            return plain.split("]]>").next().unwrap_or("").trim().to_owned();
        }
        return xml_unescape(content.split('<').next().unwrap_or("").trim());
    }
    String::new()
}

fn xml_unescape(text: &str) -> String {
    let mut parts = text.split('&');
    let mut out = parts.next().unwrap_or("").to_owned();
    for part in parts {
        let entity = part.split_once(';').and_then(|(name, rest)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let digits = name.strip_prefix('#')?;
                    let code = match digits.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => digits.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, rest))
        });
        match entity {
            Some((c, rest)) => {
                out.push(c);
                out.push_str(rest);
            }
            None => {
                out.push('&');
                out.push_str(part);
            }
        }
    }
    out
}

/// `resultCode` of the outermost element; 0 if it has none.
pub(super) fn xml_result_code(xml: &str) -> i64 {
    let root = xml
        .match_indices('<')
        .map(|(at, _)| &xml[at + 1..])
        .find(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic()))
        .and_then(|rest| rest.split('>').next())
        .unwrap_or("");
    let Some((_, value)) = root.split_once("resultCode=") else {
        return 0;
    };
    let value = value.split(['"', '\'']).nth(1).unwrap_or("");
    value.parse().unwrap_or(-1)
}

pub(super) fn xml_refusal(xml: &str, step: &'static str) -> Error {
    match xml_result_code(xml) {
        0 => Error::Unexpected { step },
        code => Error::Refused { step, code },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::unb64;
    use crate::testing::{Bench, FakeHttp, Shown};

    // Expected requests: recorded from the upstream Python with the clock and the
    // "random" numbers of `Bench`.
    const TAIL: &str = "Version=53000&cVersion=HwID_5.3.0.312&blackScreen=0&appBrand=HUAWEI&ctrID=17980992000006048260482604826048";
    const TOKEN_BODY: &str = "grant_type=service_token&service_token=0123456789abcdefghijcd09461cfae44b8de56a1e71d8c0085964a75087b1677a9f9bd314659d67c83a&scope=openid&device_type=6&package_name=com.netease.dwrg.huawei&siteId=1&device_id=11111111-2222-4333-a444-555555555555&need_code=true&client_id=100129243";
    const GAME_BODY: &str = "hmsSdkVersionCode=60100302&hmsSdkVersionName=6.1.0.302&hmsApkVersionName=6.14.0.302&hmsApkVersionCode=61400302&kitver=61400300&thirdAppVersion=1.5.99&clientPackage=com.huawei.gamebox&locale=zh_CN&timeZone=Asia%2FShanghai&serviceType=47&odm=0&countryCode=CN&deviceIdType=4&deviceId=d1&brand=OPPO&romVersion=VABCIR+release-keys&androidVersion=13&manufacturer=OPPO&phoneType=SM-AB12&method=";
    const GAME_APP: &str = "&appId=100129243&gamePackage=com.netease.dwrg.huawei";
    const GAME_END: &str = "&cpId=900086000000106632&accessToken=AT%2F%2B1";
    const SUCCESS: &str = "https://id1.cloud.huawei.com/CAS/mobile/loginSuccess.html?x=1";

    fn body(r: &Request) -> String {
        String::from_utf8(r.body.clone()).unwrap()
    }

    fn saved() -> Value {
        json!({
            "serviceToken": "0123456789abcdefghij+/KLMN==",
            "uuid": "11111111-2222-4333-a444-555555555555",
            "device": {"deviceIdType": 4, "deviceId": "d1", "brand": "OPPO",
                "romVersion": "VABCIR release-keys", "androidVersion": "13",
                "manufacturer": "OPPO", "phoneType": "SM-AB12"},
        })
    }

    fn qr_service(http: &FakeHttp) {
        http.on_call("getqrInfo", |_| Response {
            status: 200,
            headers: vec![("Set-Cookie".into(), "JSESSIONID=J; Path=/".into())],
            body: br#"{"content":"https://id1.cloud.huawei.com/x","qrCode":"QC","qrToken":"QT+1","expiredTime":0}"#.to_vec(),
        });
        http.on(
            "DimensionalCode/async",
            200,
            r#"{"userID":77,"userAccount":"138****0000","code":"C1","siteID":1}"#,
        );
        http.on(
            "loginByQrCode",
            200,
            r#"<?xml version="1.0"?><R resultCode="0"><serviceToken>S&#43;T</serviceToken><user><nickName>小&amp;明</nickName></user></R>"#,
        );
    }

    /// A game service with these game accounts.
    fn game_service(http: &FakeHttp, accounts: Value) {
        http.on("silent_token", 200, r#"{"access_token":"AT/+1"}"#);
        http.on_call("gbClientApi", move |r| {
            let body = String::from_utf8_lossy(&r.body);
            let answer = if body.contains("getLoginAccounts") {
                json!({"rtnCode": 0, "accountList": accounts})
            } else if body.contains("switchLoginAccount") {
                json!({"rtnCode": "0"})
            } else {
                json!({"rtnCode": 0, "playerId": "P1", "gameAuthSign": "a+/=", "ts": 1798099200000i64, "playerLevel": 3})
            };
            Response {
                status: 200,
                headers: Vec::new(),
                body: answer.to_string().into_bytes(),
            }
        });
        http.accept_uni_sauth("u 1@h");
    }

    fn at(url: &str) -> Event {
        Event::Url {
            page: MAIN,
            url: url.into(),
        }
    }

    #[test]
    fn the_page_leads_to_a_packet() {
        let http = FakeHttp::new();
        qr_service(&http);
        game_service(&http, json!([]));
        let bench = Bench::new(&http);
        let cx = bench.cx();
        bench.host.push(at("https://id1.cloud.huawei.com/x"));
        bench.host.push(at(SUCCESS));
        let kept = Huawei.login(&cx).unwrap();
        assert_eq!(kept["serviceToken"], "S+T");
        assert_eq!(kept["name"], "小&明");
        let uuid = kept["uuid"].as_str().unwrap();
        assert_eq!(uuid, device_uuid(&cx, CHANNEL));

        let asked = &http.sent_to("getqrInfo")[0];
        assert_eq!(
            asked.url,
            format!("https://id1.cloud.huawei.com/DimensionalCode/getqrInfo?{TAIL}")
        );
        assert_eq!(asked.header_value("Authorization"), Some("1798099200000"));
        let asked = &http.sent_to("DimensionalCode/async")[0];
        assert_eq!(body(asked), "qrToken=QT+1");
        assert_eq!(asked.header_value("Cookie"), Some("JSESSIONID=J"));
        let asked = &http.sent_to("loginByQrCode")[0];
        assert_eq!(
            asked.url,
            format!("https://setting1.hicloud.com/AccountServer/IDM/loginByQrCode?{TAIL}")
        );
        assert_eq!(
            body(asked),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><LoginByQrCodeReq><version>53000</version><accountType>0</accountType><userAccount>138****0000</userAccount><userID>77</userID><qrCode>QC</qrCode><qrSiteID>1</qrSiteID><code>C1</code><appID>com.huawei.hwid</appID><reqClientType>7</reqClientType><loginChannel>7000000</loginChannel><osVersion>12</osVersion><plmn></plmn><uuid>{uuid}</uuid><languageCode>zh_CN</languageCode><deviceSecure>0</deviceSecure><mainAcctLogin>1</mainAcctLogin><clientID></clientID><riskToken></riskToken><deviceInfo><deviceID>{uuid}</deviceID><deviceType>6</deviceType><terminalType>Android</terminalType></deviceInfo><loginType>1</loginType></LoginByQrCodeReq>"#
            )
        );
    }

    #[test]
    fn the_page_and_the_code_lead_to_each_other() {
        let http = FakeHttp::new();
        qr_service(&http);
        let bench = Bench::new(&http);
        bench.host.reply("qr", &[]);
        bench.host.reply("page", &[]);
        bench.host.reply("qr", &[]);
        bench.host.push(at("about:blank")); // ends the pause before the first poll
        assert!(Huawei.login(&bench.cx()).is_ok());
        let shown = bench.host.shown();
        assert!(matches!(&shown[0], Shown::Browse(p) if p.url == "https://id1.cloud.huawei.com/x"));
        assert!(
            matches!(&shown[1], Shown::View(View::Qr { code: Qr::Text(t), .. }) if t == "https://id1.cloud.huawei.com/x")
        );
        assert!(matches!(&shown[2], Shown::Browse(_)));
        assert_eq!(http.sent_to("getqrInfo").len(), 4);
    }

    #[test]
    fn logins_that_do_not_work_out() {
        let http = FakeHttp::new();
        qr_service(&http);
        let bench = Bench::new(&http);
        for elsewhere in [
            "http://id1.cloud.huawei.com/CAS/mobile/loginSuccess.html",
            "https://id1.cloud.huawei.com/?u=/CAS/mobile/loginSuccess.html",
        ] {
            bench.host.push(at(elsewhere));
        }
        assert_eq!(Huawei.login(&bench.cx()), Err(Error::Cancelled));
        assert!(http.sent_to("DimensionalCode/async").is_empty());

        http.on("loginByQrCode", 200, r#"<R resultCode="70002067"/>"#);
        bench.host.push(at(SUCCESS));
        let refused = Error::Refused {
            step: "huawei.exchange",
            code: 70002067,
        };
        assert_eq!(Huawei.login(&bench.cx()), Err(refused));
    }

    #[test]
    fn a_few_failed_polls_are_forgiven() {
        let http = FakeHttp::new();
        qr_service(&http);
        http.on("DimensionalCode/async", 502, "");
        let bench = Bench::new(&http);
        bench.host.reply("qr", &[]);
        for _ in 0..9 {
            bench.host.push(at("about:blank"));
        }
        let failed = Error::Network {
            step: "huawei.poll",
            code: 502,
        };
        assert_eq!(Huawei.login(&bench.cx()), Err(failed));
        assert_eq!(http.sent_to("DimensionalCode/async").len(), 5);
    }

    #[test]
    fn the_packet_matches_upstream() {
        let http = FakeHttp::new();
        game_service(&http, json!([]));
        let bench = Bench::new(&http);
        let mut kept = saved();
        let packet = Huawei.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(kept, saved());

        let asked = &http.sent_to("silent_token")[0];
        assert_eq!(asked.url, "https://oauth-login.platform.hicloud.com/oauth2/v3/silent_token?client_id=100129243&sdkVersion=61400300&ctrID=17980992000006048260482604826048");
        assert_eq!(body(asked), TOKEN_BODY);
        let asked = http.sent_to("gbClientApi");
        assert_eq!(
            body(&asked[0]),
            format!(
                "{GAME_BODY}client.hms.gs.user.getLoginAccounts{GAME_APP}&needDetail=1{GAME_END}"
            )
        );
        assert_eq!(body(&asked[1]), format!("{GAME_BODY}client.hms.gs.getGameAuthSign{GAME_APP}&idType=2&gamePopTime=0&extraBody=json%3D%7B%22appId%22%3A%22100129243%22%7D{GAME_END}"));
        assert_eq!(
            asked[0].header_value("User-Agent"),
            Some(
                "com.huawei.hms.game/6.14.0.300 (Linux; Android 12; SM-AB12) RestClient/7.0.6.300"
            )
        );

        assert_eq!(packet.get("user_id"), Some("P1"));
        assert_eq!(packet.get("token"), Some("YSsvPQ=="));
        let extra: Obj = serde_json::from_str(packet.get("extra_unisdk_data").unwrap()).unwrap();
        assert_eq!(extra["timestamp"], "1798099200000");
        let line = unb64(extra["SAUTH_STR"].as_str().unwrap()).unwrap();
        let line = String::from_utf8(line).unwrap();
        assert!(line.starts_with("extra_data=3&get_access_token=0&sdk_udid="));
        assert!(line.contains("&sessionid=a%2B%2F%3D&"), "{line}");
    }

    #[test]
    fn extra_data_matches_upstream() {
        let auth = json!({
            "extra_data": "3", "get_access_token": "0", "sdk_udid": "0123456789abcdef",
            "realname": "{\"realname_type\": 0, \"duration\": 0}",
            "gameid": "h55", "sdkuid": "P1", "sessionid": "a+/=",
        });
        let login: Obj = serde_json::from_str(r#"{"username":"u 1@h"}"#).unwrap();
        let extra = escaped_extra(
            auth.as_object().unwrap(),
            &login,
            json!({"anonymous": ""}),
            quote,
        );
        assert_eq!(
            extra,
            r#"{"SAUTH_STR": "ZXh0cmFfZGF0YT0zJmdldF9hY2Nlc3NfdG9rZW49MCZzZGtfdWRpZD0wMTIzNDU2Nzg5YWJjZGVmJnJlYWxuYW1lPSU3QiUyMnJlYWxuYW1lX3R5cGUlMjIlM0ElMjAwJTJDJTIwJTIyZHVyYXRpb24lMjIlM0ElMjAwJTdEJmdhbWVpZD1oNTUmc2RrdWlkPVAxJnNlc3Npb25pZD1hJTJCJTJGJTNEJnVzZXJuYW1lPXUlMjAxJTQwaA==", "SAUTH_JSON": "eyJleHRyYV9kYXRhIjogIjMiLCAiZ2V0X2FjY2Vzc190b2tlbiI6ICIwIiwgInNka191ZGlkIjogIjAxMjM0NTY3ODlhYmNkZWYiLCAicmVhbG5hbWUiOiAie1wicmVhbG5hbWVfdHlwZVwiOiAwLCBcImR1cmF0aW9uXCI6IDB9IiwgImdhbWVpZCI6ICJoNTUiLCAic2RrdWlkIjogIlAxIiwgInNlc3Npb25pZCI6ICJhKy89In0=", "anonymous": ""}"#
        );
    }

    #[test]
    fn asks_once_which_game_account_to_use() {
        let http = FakeHttp::new();
        let accounts = json!([
            {"gaOutId": "g0", "name": "大号", "isDefault": 1},
            {"gaOutId": "g/1", "name": "", "isDefault": 0},
        ]);
        game_service(&http, accounts);
        let bench = Bench::new(&http);
        let mut kept = saved();
        bench.host.reply("choose", &[("id", "g/1")]);
        Huawei.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(kept["gameAccount"], "g/1");
        let switch = &http.sent_to("gbClientApi")[1];
        assert_eq!(body(switch), format!("{GAME_BODY}client.hms.gs.user.switchLoginAccount{GAME_APP}&gaOutId=g%2F1{GAME_END}"));
        assert_eq!(http.sent_to("silent_token").len(), 2);

        Huawei.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(bench.host.shown().len(), 1);

        // The one that is already current needs no switch; a vanished one is asked again.
        let before = http.sent_to("gbClientApi").len();
        kept["gameAccount"] = "g0".into();
        Huawei.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(http.sent_to("gbClientApi").len(), before + 2);
        kept["gameAccount"] = "gone".into();
        let closed = Huawei.packet(&bench.cx(), &mut kept);
        assert_eq!(closed, Err(Error::Cancelled));
    }

    #[test]
    fn a_stale_access_token_is_renewed_once() {
        let http = FakeHttp::new();
        game_service(&http, json!([]));
        http.on("gbClientApi", 200, r#"{"rtnCode":2}"#);
        let bench = Bench::new(&http);
        assert_eq!(
            Huawei.packet(&bench.cx(), &mut saved()),
            Err(Error::Expired)
        );
        assert_eq!(http.sent_to("silent_token").len(), 2);
        assert_eq!(http.sent_to("gbClientApi").len(), 2);
    }

    #[test]
    fn only_a_dead_account_token_asks_for_a_new_login() {
        let network = |code| {
            Err(Error::Network {
                step: "huawei.token",
                code,
            })
        };
        for (status, answer, expected) in [
            (200, r#"{"error":1101}"#, Err(Error::Expired)),
            (400, r#"{"error":1101}"#, Err(Error::Expired)),
            (503, "", network(503)),
        ] {
            let http = FakeHttp::new();
            http.on("silent_token", status, answer);
            let bench = Bench::new(&http);
            assert_eq!(Huawei.packet(&bench.cx(), &mut saved()), expected);
        }
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        assert_eq!(Huawei.packet(&bench.cx(), &mut saved()), network(12029));
        assert_eq!(
            Huawei.packet(&bench.cx(), &mut Value::Null),
            Err(Error::Expired)
        );
    }

    #[test]
    fn xml_is_read_like_upstream() {
        let xml = "<?xml version='1.0'?>\n<r a='1' resultCode='7'><tokens/><token x=\"1\"> a&lt;&#x42;&bad; </token><c><![CDATA[1&2]]></c><e/></r>";
        assert_eq!(xml_text(xml, "token"), "a<B&bad;");
        assert_eq!(xml_text(xml, "c"), "1&2");
        assert_eq!(xml_text(xml, "e"), "");
        assert_eq!(xml_text(xml, "none"), "");
        assert_eq!(xml_result_code(xml), 7);
        assert_eq!(xml_result_code("<r><x resultCode='7'/></r>"), 0);
        assert_eq!(xml_escape("a&b<c>"), "a&amp;b&lt;c&gt;");
    }
}
