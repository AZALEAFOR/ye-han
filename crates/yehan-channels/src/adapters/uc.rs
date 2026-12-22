//! 九游/UC (`uc_platform`). There is no web page: a text message code gives a session of
//! one day and a token to renew it. Every request is sealed with AES and RSA.
//! Upstream: `ucChannelHandler.py`, `ucLogin/`.

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use rsa::pkcs8::DecodePublicKey;
use rsa::traits::PublicKeyParts;
use rsa::{BigUint, RsaPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::codec::{b64, md5_hex, py_json, py_json_compact, py_str, unb64};
use crate::host::{ask, choose, Choice, Field, FieldKind, View};
use crate::http::Request;
use crate::params::uc::{SDK_VER, UC_GAME_ID, VERSION_CODE, VERSION_NAME};
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Packet, Result};

const CHANNEL: &str = "uc_platform";
/// The version of the login SDK; not the one NetEase is told.
const CLIENT_VERSION: &str = "9.8.1.4";
/// `version|key` from the app package, good for asking for the current one.
const FIRST_KEY: &str = "1|MFwwDQYJKoZIhvcNAQEBBQADSwAwSAJBAKjnX9Dkb4gVT2PbXg9QLPUSmoOQndKra4wfGwub16R/zjdqLJgDo6DisetD4diIw/1gjdSU+6nCEaiK+5a9F/8CAwEAAQ==";
const DAY: i64 = 86_400;
const RESEND_AFTER: i64 = 60;

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Uc))
}

struct Uc;

#[derive(Serialize, Deserialize)]
struct Saved {
    sid: String,
    account: String,
    refresh_token: String,
    /// When `sid` ends, in seconds since 1970.
    expires: i64,
    sdk: Sdk,
}

/// What the phone's SDK remembers between requests.
#[derive(Serialize, Deserialize, Clone)]
struct Sdk {
    csid: String,
    installed_ms: i64,
    /// `version|key` as the server announced it.
    key: String,
    si: String,
    werewolf: String,
}

struct Answer {
    code: i64,
    msg: String,
    data: Value,
}

impl Adapter for Uc {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut sdk = Sdk::new(cx);
        let mut country = "86".to_owned();
        let mut phone = String::new();
        let mut error = None;
        // Country code, phone number and time of the last message.
        let mut sent: Option<(String, String, i64)> = None;
        loop {
            let view = form(cx, &country, &phone, error.take(), sent.as_ref());
            let reply = ask(cx.host, view)?;
            country = reply.value("country").trim().to_owned();
            if country.is_empty() {
                country = "86".into();
            }
            phone = reply.value("phone").trim().to_owned();
            let code = reply.value("code").trim();
            let outcome = match reply.action.as_str() {
                _ if phone.is_empty() => Ok(Some("请输入手机号".into())),
                "send_code" => {
                    let outcome = sdk.send_code(cx, &country, &phone);
                    if matches!(outcome, Ok(None)) {
                        sent = Some((country.clone(), phone.clone(), cx.now()));
                    }
                    outcome
                }
                "submit" => match &sent {
                    Some((c, p, _)) if (c, p) == (&country, &phone) => {
                        if code.is_empty() {
                            Ok(Some("请输入验证码".into()))
                        } else {
                            match sign_in(cx, &sdk, &country, &phone, code) {
                                Ok(saved) => return Ok(json!(saved)),
                                Err(e) => Err(e),
                            }
                        }
                    }
                    _ => Ok(Some("请先获取这个手机号的验证码".into())),
                },
                _ => Ok(None),
            };
            error = match outcome {
                Ok(text) => text,
                Err(Error::Network { .. }) => Some("网络不通，请再试一次".into()),
                Err(Error::Refused {
                    step: "uc.accounts",
                    ..
                }) => Some("这个手机号下没有可用的游戏账号".into()),
                Err(Error::Refused { .. }) => Some("登录失败，请检查验证码".into()),
                Err(Error::Unexpected { .. }) => Some("九游没有正常回应，请稍后再试".into()),
                Err(e) => return Err(e),
            };
        }
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let mut s: Saved = serde_json::from_value(saved.clone()).map_err(|_| Error::Expired)?;
        if cx.now() < s.expires {
            match confirm(cx, &s) {
                // The session may have been ended early on the server.
                Err(Error::Refused { .. }) if !s.refresh_token.is_empty() => {}
                done => return done,
            }
        }
        s.renew(cx)?;
        *saved = json!(s);
        confirm(cx, &s)
    }
}

fn form(
    cx: &Cx,
    country: &str,
    phone: &str,
    error: Option<String>,
    sent: Option<&(String, String, i64)>,
) -> View {
    let field = |id, label: &str, kind, value: &str, max_len| Field {
        id,
        label: label.into(),
        kind,
        value: value.into(),
        max_len,
    };
    let code = FieldKind::Code {
        action: "send_code",
        label: "获取验证码",
    };
    let left = sent.map_or(0, |(_, _, at)| at + RESEND_AFTER - cx.now());
    View::Form {
        title: "登录九游账号".into(),
        note: match sent {
            Some((_, to, _)) => format!("验证码已发送到 {}", mask(to)),
            None => "用手机号接收短信验证码。".into(),
        },
        fields: vec![
            field("country", "区号", FieldKind::Phone, country, 4),
            field("phone", "手机号", FieldKind::Phone, phone, 20),
            field("code", "验证码", code, "", 4),
        ],
        submit: "登录".into(),
        links: Vec::new(),
        error,
        cooldown: (left > 0).then_some(("send_code", left as u32)),
    }
}

fn mask(phone: &str) -> String {
    let digits: Vec<char> = phone.chars().collect();
    if digits.len() < 7 {
        return phone.to_owned();
    }
    let part = |c: &[char]| c.iter().collect::<String>();
    format!(
        "{}****{}",
        part(&digits[..3]),
        part(&digits[digits.len() - 4..])
    )
}

/// Code → session, with the choice of an account in between if there are several.
fn sign_in(cx: &Cx, sdk: &Sdk, country: &str, phone: &str, code: &str) -> Result<Saved> {
    const STEP: &str = "uc.login";
    const SERVICE: &str = "unifiedAccount.loginBySmsCode";
    let mut data = json!({
        "mobile": phone,
        "countryCode": country,
        "smsCode": code,
        "loginType": 1,
    });
    let mut answer = sdk.call(cx, STEP, SERVICE, data.clone())?;
    if answer.code == 214 {
        let accounts = answer.data["accountList"].as_array();
        let accounts = accounts.filter(|a| !a.is_empty()).ok_or(Error::Refused {
            step: "uc.accounts",
            code: 214,
        })?;
        let options = accounts.iter().enumerate().map(|(i, a)| account(i, a));
        let picked = choose(cx.host, "选择游戏账号", "", options.collect())?;
        let picked = picked.parse().ok().and_then(|i: usize| accounts.get(i));
        let id = picked.map(|a| &a["accountId"]);
        let ticket = &answer.data["serviceTicket"];
        for (key, value) in [("serviceTicket", Some(ticket)), ("accountId", id)] {
            if let Some(value) = value.filter(|v| filled(v).is_some()) {
                data[key] = value.clone();
            }
        }
        answer = sdk.call(cx, STEP, SERVICE, data)?;
    }
    if answer.code != 1 {
        return Err(Error::Refused {
            step: STEP,
            code: answer.code,
        });
    }
    let mut saved = Saved {
        sid: String::new(),
        account: String::new(),
        refresh_token: String::new(),
        expires: 0,
        sdk: sdk.clone(),
    };
    saved
        .take(cx, &answer.data)
        .ok_or(Error::Unexpected { step: STEP })?;
    Ok(saved)
}

fn account(index: usize, account: &Value) -> Choice {
    let remark = filled(&account["accountRemark"]);
    let (label, detail) = match filled(&account["description"]) {
        Some(description) => (description, remark.unwrap_or_default()),
        None => {
            let label = remark.unwrap_or_else(|| format!("账号 {}", index + 1));
            (label, String::new())
        }
    };
    Choice {
        id: index.to_string(),
        label,
        detail,
    }
}

fn filled(value: &Value) -> Option<String> {
    let text = (!value.is_null()).then(|| py_str(value))?;
    (!text.is_empty()).then_some(text)
}

impl Saved {
    /// Take over a session from an answer; `None` if there is none in it.
    fn take(&mut self, cx: &Cx, data: &Value) -> Option<()> {
        let sid = filled(&data["sid"])?;
        let account = filled(&data["accountId"]).or_else(|| filled(&data["ucid"]))?;
        self.sid = sid;
        self.account = account;
        if let Some(token) = filled(&data["refreshToken"]) {
            self.refresh_token = token;
        }
        let lasts = filled(&data["timeout"]).and_then(|t| t.parse().ok());
        self.expires = cx.now().saturating_add(lasts.unwrap_or(DAY));
        Some(())
    }

    fn renew(&mut self, cx: &Cx) -> Result<()> {
        const STEP: &str = "uc.refresh";
        if self.refresh_token.is_empty() {
            return Err(Error::Expired);
        }
        let data = json!({"sid": self.sid, "refreshToken": self.refresh_token});
        let ask = |sdk: &Sdk| sdk.call(cx, STEP, "ucid.user.refreshLogin", data.clone());
        let known = !self.sdk.si.is_empty();
        if !known {
            self.sdk.init(cx);
        }
        let mut answer = ask(&self.sdk);
        let failed = match &answer {
            Ok(a) => a.code != 1,
            Err(e) => !matches!(e, Error::Network { .. }),
        };
        // Upstream fetches key and `si` anew in every run; the kept ones may be outdated.
        if known && failed {
            self.sdk.init(cx);
            answer = ask(&self.sdk);
        }
        let answer = answer?;
        if answer.code != 1 {
            return Err(Error::Expired);
        }
        self.take(cx, &answer.data).ok_or(Error::Expired)
    }
}

impl Sdk {
    fn new(cx: &Cx) -> Self {
        Sdk {
            csid: cx.uuid(),
            installed_ms: (cx.now_ms)(),
            key: FIRST_KEY.into(),
            si: String::new(),
            werewolf: String::new(),
        }
    }

    /// Fetch the current key and the risk control token. Like upstream, failures are
    /// left to the request that follows.
    fn init(&mut self, cx: &Cx) {
        self.key = FIRST_KEY.into();
        self.si.clear();
        self.werewolf.clear();
        if let Ok(a) = self.call(cx, "uc.key", "system.getSecurityKey", json!({})) {
            if a.code == 1 {
                let key = filled(&a.data["securityKey"]);
                if let Some(key) = key.filter(|k| parse_key(k).is_some()) {
                    self.key = key;
                }
                let device = filled(&a.data["device"]).or_else(|| filled(&a.data["crcCode"]));
                self.werewolf = device.unwrap_or_default();
            }
        }
        if let Ok(a) = self.call(cx, "uc.si", "si.apply", json!({})) {
            if a.code == 1 {
                self.si = filled(&a.data["si"]).unwrap_or_default();
            }
        }
    }

    /// `Ok(Some(text))`: what the player should know about a refusal.
    fn send_code(&mut self, cx: &Cx, country: &str, phone: &str) -> Result<Option<String>> {
        if self.si.is_empty() {
            self.init(cx);
        }
        let data = json!({"mobile": phone, "countryCode": country});
        let answer = self.call(cx, "uc.sms", "unifiedAccount.sendSmsCode", data)?;
        Ok(match answer.code {
            1 => None,
            _ if answer.msg.is_empty() => Some("验证码没有发送成功，请稍后再试".into()),
            _ => Some(format!("验证码没有发送成功：{}", answer.msg)),
        })
    }

    fn call(&self, cx: &Cx, step: &'static str, service: &str, data: Value) -> Result<Answer> {
        let unexpected = Error::Unexpected { step };
        let host = if service.starts_with("unifiedAccount.") {
            "sdk-account.9game.cn"
        } else {
            "sdk.9game.cn"
        };
        let body = json!({
            "id": (cx.now_ms)(),
            "service": service,
            "data": data,
            "game": self.game(),
            "client": self.client(cx),
        });
        let mut secret = [0u8; 32];
        (cx.random)(&mut secret[..16]);
        (cx.random)(&mut secret[16..]);
        let (key, iv) = secret.split_at(16);
        let (version, rsa) = parse_key(&self.key).ok_or(unexpected.clone())?;
        let cipher = cbc::Encryptor::<aes::Aes128>::new(key.into(), iv.into());
        let sealed = cipher.encrypt_padded_vec_mut::<Pkcs7>(py_json_compact(&body).as_bytes());
        let payload = json!({
            "k": b64(rsa_encrypt(cx, &rsa, key)),
            "i": b64(rsa_encrypt(cx, &rsa, iv)),
            "d": b64(sealed),
            "v": version,
        });
        // The servers reset HTTPS connections. The content type is the SDK's, and the
        // agent is a mistake in the SDK that its servers know.
        let url = format!("http://{host}/ng/client/{service}?ver=0&df=adat&os=android");
        let request = Request::post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("User-Agent", "okhttp/${project.version}")
            .body(py_json_compact(&payload));
        let answer = cx.http.send(&request).map_err(|e| e.at(step))?;
        let answer = answer.json().map_err(|_| unexpected.clone())?;
        let sealed = answer["d"].as_str().and_then(unb64).unwrap_or_default();
        let cipher = cbc::Decryptor::<aes::Aes128>::new(key.into(), iv.into());
        let mut plain: Value = cipher
            .decrypt_padded_vec_mut::<Pkcs7>(&sealed)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .ok_or(unexpected)?;
        Ok(Answer {
            code: plain["state"]["code"].as_i64().unwrap_or(-1),
            msg: filled(&plain["state"]["msg"]).unwrap_or_default(),
            data: plain["data"].take(),
        })
    }

    fn game(&self) -> Value {
        json!({
            "cpId": 0,
            "gameId": UC_GAME_ID.parse::<i64>().unwrap_or_default(),
            "channelId": "",
            "serverId": 0,
            "serverName": "",
            "roleId": "",
            "roleName": "",
            "roleLevel": "",
            "zoneId": "",
            "zoneName": "",
            "apkChannelId": "",
            "versionCode": VERSION_CODE.parse::<i64>().unwrap_or_default(),
            "versionName": VERSION_NAME,
            "brandId": "JY",
            "firstInstallTime": self.installed_ms,
            "packType": "net",
            "sign": "",
            "runtimeType": "",
        })
    }

    fn client(&self, cx: &Cx) -> Value {
        let hash = |text: &str| md5_hex(text).to_uppercase();
        // Upstream starts from the computer's name, 夜函 from the account's device.
        let machine = md5_hex(&cx.device.udid);
        let (android_id, utdid) = (&machine[..16], &machine[..24]);
        let nothing = hash("ffffffffffffffff");
        let ex = [
            format!("werewolf:{}", self.werewolf),
            "orient:L".into(),
            format!("sola:{nothing}"),
            format!("csid:{}", self.csid),
            "netType:-2|bssid:02:00:00:00:00:00".into(),
            format!("utdid:{utdid}"),
            "net_id:-1|imsi:".into(),
            format!("osId:{android_id}"),
            "resY:1080|resX:1920|ssid:<unknown ssid>|mac:".into(),
            format!("kaisa:{}", hash(&self.csid)),
            format!("ackerman:{}", hash(android_id)),
            "imei:".into(),
            format!("mikasa:{nothing}"),
            "model:Pixel 6|mobi:|net:wifi".into(),
            format!("uya:{}", hash(utdid)),
            "oaId:null".into(),
        ];
        json!({
            "ex": ex.join("|"),
            "fr": "API Level-33 - Google Pixel 6-13",
            "os": "android",
            "si": self.si,
            "ve": CLIENT_VERSION,
            "mve": CLIENT_VERSION,
            "appId": "17",
            "apiLevel": 33,
            "ssid": "<unknown ssid>",
        })
    }
}

fn parse_key(text: &str) -> Option<(i64, RsaPublicKey)> {
    let (version, key) = text.split_once('|')?;
    let key = RsaPublicKey::from_public_key_der(&unb64(key)?).ok()?;
    // Room for 16 bytes and their padding.
    (key.size() >= 27).then_some((version.trim().parse().ok()?, key))
}

/// PKCS#1 v1.5, written out because the crate wants a random generator of its own kind.
fn rsa_encrypt(cx: &Cx, key: &RsaPublicKey, data: &[u8]) -> Vec<u8> {
    let size = key.size();
    let mut padding = vec![0u8; size - data.len() - 3];
    (cx.random)(&mut padding);
    let mut block = vec![0, 2];
    block.extend(padding.iter().map(|b| b % 255 + 1));
    block.push(0);
    block.extend_from_slice(data);
    let sealed = BigUint::from_bytes_be(&block).modpow(key.e(), key.n());
    let sealed = sealed.to_bytes_be();
    let mut out = vec![0; size - sealed.len()];
    out.extend(sealed);
    out
}

fn confirm(cx: &Cx, saved: &Saved) -> Result<Packet> {
    let s = Session {
        login_channel: CHANNEL,
        app_channel: CHANNEL,
        uid: &saved.account,
        session: &saved.sid,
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
    let token = b64(&saved.sid);
    let version = sauth::DEFAULT_VERSION;
    Ok(sauth::packet(
        cx, &s, s.uid, &token, SDK_VER, extra, version,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Response;
    use crate::testing::{Bench, FakeHttp, Shown, NOW_MS};

    /// Key and IV of every request on the bench: "random" bytes 0, 1, 2, …
    const SECRET: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

    fn sealed(code: i64, msg: &str, data: Value) -> Response {
        let plain = json!({"state": {"code": code, "msg": msg}, "data": data}).to_string();
        let cipher = cbc::Encryptor::<aes::Aes128>::new(&SECRET.into(), &SECRET.into());
        let d = b64(cipher.encrypt_padded_vec_mut::<Pkcs7>(plain.as_bytes()));
        Response {
            status: 200,
            body: json!({"c": 0, "d": d}).to_string().into(),
            ..Response::default()
        }
    }

    fn on(http: &FakeHttp, service: &str, code: i64, msg: &str, data: Value) {
        let answer = sealed(code, msg, data);
        http.on_call(&format!("/{service}?"), move |_| answer.clone());
    }

    fn opened(request: &Request) -> Value {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let cipher = cbc::Decryptor::<aes::Aes128>::new(&SECRET.into(), &SECRET.into());
        let raw = unb64(body["d"].as_str().unwrap()).unwrap();
        let plain = cipher.decrypt_padded_vec_mut::<Pkcs7>(&raw).unwrap();
        serde_json::from_slice(&plain).unwrap()
    }

    fn service() -> FakeHttp {
        let http = FakeHttp::new();
        // The same key under another version, to see that the announced one is used.
        let key = FIRST_KEY.replacen("1|", "5|", 1);
        let data = json!({"securityKey": key, "device": "WW"});
        on(&http, "system.getSecurityKey", 1, "", data);
        on(&http, "si.apply", 1, "", json!({"si": "SI"}));
        on(&http, "unifiedAccount.sendSmsCode", 1, "", json!({}));
        http.accept_uni_sauth("u");
        http
    }

    const PHONE: (&str, &str) = ("phone", "13800000000");

    fn session(sid: &str) -> Value {
        json!({"sid": sid, "accountId": 42, "refreshToken": "R1", "timeout": 600})
    }

    fn kept(expires: i64) -> Value {
        json!({"sid": "OLD", "account": "42", "refresh_token": "R0", "expires": expires,
            "sdk": {"csid": "c", "installed_ms": 1, "key": FIRST_KEY, "si": "SI", "werewolf": "WW"}})
    }

    fn forms(bench: &Bench) -> Vec<(Option<String>, Option<u32>)> {
        let shown = bench.host.shown().into_iter();
        shown
            .filter_map(|s| match s {
                Shown::View(View::Form {
                    error, cooldown, ..
                }) => Some((error, cooldown.map(|c| c.1))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn requests_are_sealed_like_upstream() {
        let http = service();
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let mut sdk = Sdk::new(&cx);
        sdk.si = "SI".into();
        sdk.werewolf = "WW".into();
        sdk.send_code(&cx, "86", "13800000000").unwrap();
        let sent = http.requests().pop().unwrap();
        assert_eq!(sent.url, "http://sdk-account.9game.cn/ng/client/unifiedAccount.sendSmsCode?ver=0&df=adat&os=android");
        // _build_game_data, _build_client_data and encrypt_request with these inputs.
        let plain = r#"{"id":1798099200000,"service":"unifiedAccount.sendSmsCode","data":{"mobile":"13800000000","countryCode":"86"},"game":{"cpId":0,"gameId":800051,"channelId":"","serverId":0,"serverName":"","roleId":"","roleName":"","roleLevel":"","zoneId":"","zoneName":"","apkChannelId":"","versionCode":262401653,"versionName":"2026.0828.1653","brandId":"JY","firstInstallTime":1798099200000,"packType":"net","sign":"","runtimeType":""},"client":{"ex":"werewolf:WW|orient:L|sola:527848B310B793E41E0616F38EE85059|csid:00010203-0405-4607-8809-0a0b0c0d0e0f|netType:-2|bssid:02:00:00:00:00:00|utdid:4032af8d61035123906e58e0|net_id:-1|imsi:|osId:4032af8d61035123|resY:1080|resX:1920|ssid:<unknown ssid>|mac:|kaisa:4B22B42F545A106E20629EC0E8A45CC7|ackerman:59DE1979204935D67AC11C174D3CABD6|imei:|mikasa:527848B310B793E41E0616F38EE85059|model:Pixel 6|mobi:|net:wifi|uya:4DAEF3C79C92A2E475D6E4CB193C2AB8|oaId:null","fr":"API Level-33 - Google Pixel 6-13","os":"android","si":"SI","ve":"9.8.1.4","mve":"9.8.1.4","appId":"17","apiLevel":33,"ssid":"<unknown ssid>"}}"#;
        assert_eq!(py_json_compact(&opened(&sent)), plain);
        let body: Value = serde_json::from_slice(&sent.body).unwrap();
        assert_eq!(body["k"], "YL/8rFts9RELsyNqPYq6XUnVREPRjc9MZKq5N1PPP0dVgLF00CPoH0odXvCdQGZShOUn+yFK7/7uW6KRwx56tg==");
        assert_eq!(md5_hex(&sent.body), "09d033976a0b90239e55708bf608eccb");
    }

    #[test]
    fn code_account_choice_and_packet() {
        let http = service();
        http.on_call("/unifiedAccount.loginBySmsCode?", |r| {
            let data = opened(r)["data"].take();
            if data["serviceTicket"] == "T" && data["accountId"] == 42 {
                return sealed(1, "", session("SID"));
            }
            let list = json!([{"accountId": 41}, {"accountId": 42, "description": "大号", "accountRemark": "常用"}]);
            sealed(214, "", json!({"accountList": list, "serviceTicket": "T"}))
        });
        let bench = Bench::new(&http);
        bench.host.reply("send_code", &[PHONE]);
        bench.host.reply("submit", &[PHONE, ("code", "1234")]);
        bench.host.reply("choose", &[("id", "1")]);
        let mut saved = Uc.login(&bench.cx()).unwrap();
        assert!(!saved.to_string().contains("1234\""));
        assert!(!saved.to_string().contains(PHONE.1));
        assert_eq!(forms(&bench), [(None, None), (None, Some(60))]);
        let labels = bench.host.shown().into_iter().find_map(|s| match s {
            Shown::View(View::Choose { options, .. }) => {
                Some(options.into_iter().map(|o| (o.label, o.detail)))
            }
            _ => None,
        });
        let labels: Vec<_> = labels.unwrap().collect();
        assert_eq!(labels[0], ("账号 1".into(), "".into()));
        assert_eq!(labels[1], ("大号".into(), "常用".into()));
        let sent = &http.sent_to("sendSmsCode")[0];
        let body: Value = serde_json::from_slice(&sent.body).unwrap();
        assert_eq!(body["v"], 5);

        let packet = Uc.packet(&bench.cx(), &mut saved).unwrap();
        assert_eq!(packet.get("user_id"), Some("42"));
        assert_eq!(packet.get("token"), Some(b64("SID").as_str()));
        assert_eq!(packet.get("sdk_version"), Some("9.7.10.0"));
        assert!(http.sent_to("refreshLogin").is_empty());
    }

    #[test]
    fn mistakes_stay_on_the_form() {
        let http = service();
        on(&http, "unifiedAccount.loginBySmsCode", 7, "raw", json!({}));
        let bench = Bench::new(&http);
        bench.host.reply("send_code", &[]);
        bench.host.reply("submit", &[PHONE, ("code", "1234")]);
        bench.host.reply("send_code", &[PHONE]);
        let other = ("phone", "13900000000");
        bench.host.reply("submit", &[other, ("code", "1234")]);
        bench.host.reply("submit", &[PHONE]);
        bench.host.reply("submit", &[PHONE, ("code", "1234")]);
        assert_eq!(Uc.login(&bench.cx()), Err(Error::Cancelled));
        let errors: Vec<_> = forms(&bench).into_iter().map(|f| f.0).collect();
        let text = |t: &str| Some(t.to_owned());
        assert_eq!(
            errors,
            [
                None,
                text("请输入手机号"),
                text("请先获取这个手机号的验证码"),
                None,
                text("请先获取这个手机号的验证码"),
                text("请输入验证码"),
                text("登录失败，请检查验证码"),
            ]
        );
        assert_eq!(http.sent_to("loginBySmsCode").len(), 1);
    }

    #[test]
    fn a_refused_message_says_why_and_can_be_retried_at_once() {
        let http = service();
        on(&http, "unifiedAccount.sendSmsCode", 9, "太频繁", json!({}));
        let bench = Bench::new(&http);
        bench.host.reply("send_code", &[PHONE]);
        assert_eq!(Uc.login(&bench.cx()), Err(Error::Cancelled));
        let expected = (Some("验证码没有发送成功：太频繁".into()), None);
        assert_eq!(forms(&bench)[1], expected);
    }

    #[test]
    fn an_old_session_is_renewed_silently() {
        let http = service();
        let data = json!({"sid": "NEW", "ucid": "42"});
        on(&http, "ucid.user.refreshLogin", 1, "", data);
        let bench = Bench::new(&http);
        let now = NOW_MS / 1000;
        let mut saved = kept(now);
        let packet = Uc.packet(&bench.cx(), &mut saved).unwrap();
        assert_eq!(packet.get("token"), Some(b64("NEW").as_str()));
        // No new token in the answer: the old one stays.
        assert_eq!(saved["refresh_token"], "R0");
        assert_eq!(saved["expires"], now + DAY);
        let asked = opened(&http.sent_to("refreshLogin")[0]);
        assert_eq!(asked["data"], json!({"sid": "OLD", "refreshToken": "R0"}));
        assert!(http.sent_to("getSecurityKey").is_empty());
    }

    #[test]
    fn a_session_the_game_refuses_is_renewed_once() {
        let http = service();
        on(&http, "ucid.user.refreshLogin", 1, "", session("NEW"));
        http.on("/sdk/uni_sauth", 200, r#"{"code":401,"subcode":3}"#);
        let bench = Bench::new(&http);
        let mut saved = kept(i64::MAX);
        let refused = Uc.packet(&bench.cx(), &mut saved);
        assert!(matches!(refused, Err(Error::Refused { code: 3, .. })));
        assert_eq!(http.sent_to("uni_sauth").len(), 2);
        assert_eq!(saved["sid"], "NEW");
    }

    #[test]
    fn outdated_keys_are_replaced_before_giving_up() {
        let http = service();
        on(&http, "ucid.user.refreshLogin", 11, "", json!({}));
        let bench = Bench::new(&http);
        assert_eq!(Uc.packet(&bench.cx(), &mut kept(0)), Err(Error::Expired));
        assert_eq!(http.sent_to("getSecurityKey").len(), 1);
        assert_eq!(http.sent_to("refreshLogin").len(), 2);
        assert_eq!(
            Uc.packet(&bench.cx(), &mut Value::Null),
            Err(Error::Expired)
        );
        let dead = FakeHttp::new();
        let bench = Bench::new(&dead);
        let result = Uc.packet(&bench.cx(), &mut kept(0));
        assert!(matches!(result, Err(Error::Network { .. })));
    }
}
