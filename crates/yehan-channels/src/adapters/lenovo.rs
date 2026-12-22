//! 联想 (`lenovo_open`). Account and password go to Lenovo's account service, which gives a
//! long-lived ticket (TGT). Every sign-in renews it when due, takes a game ticket (ST) for
//! it and passes the checks of Lenovo's game service.
//! Upstream: `lenovoChannelHandler.py`, `lenovoLogin/`.

use rsa::pkcs8::DecodePrivateKey;
use rsa::{Pkcs1v15Sign, RsaPrivateKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::codec::{b64, md5_hex, py_json, py_json_compact, py_str, unb64};
use crate::host::{ask, Field, FieldKind, View};
use crate::http::{Request, Response};
use crate::params::lenovo as p;
use crate::sauth::{self, AppVersion, Session};
use crate::{Adapter, Cx, Error, Packet, Result};

const CHANNEL: &str = "lenovo_open";
const PACKAGE_NAME: &str = "com.netease.dwrg.lenovo";
const USS: &str = "https://uss.lenovomm.com/";
const GAME: &str = "https://vb.lenovo.com/game-ms-user-identify-core/api/gameCertification/";

/// Signs requests to the game service. Not a secret: the same key is in every published
/// app that contains Lenovo's SDK.
const SDK_SIGNER: &str =
    "MIICdQIBADANBgkqhkiG9w0BAQEFAASCAl8wggJbAgEAAoGBAIe45LhcT4nEnzP6/VuZU60wYjnJ\
8308890fxTZyDR1IebWOnFgEZfV+N+09wgz5vEu44oT+1/G2ZzgYpW8lHoKSIgi8X/30/bBVXLws\
aWE7iPC6bEk+ypUcTKBhu/uFnl552UOPx/AAcgMRisGqfH3WXWCCvcrMm8zgHVHAI3uDAgMBAAEC\
gYAmRUy5b8492uPJlIy8t4+Q1oPcJ8YxGm7pe3vwzlhEWZt4Rq5vY04c22qJy1BcuE8QSyIUvofF\
8NlKSCjeHmlrnbfNpnyQU/GTQ8sdmqhp4TJh1M9AT5ZMEKTkkAwj6gynPvkqT8+6oEOjXQ9ZvPcn\
suOgWo2Tpk9hpbLPlXYTgQJBANphWKDoIST1G+/d+bVBK2Dx6EN0sOJqb/Jm9vKKIFbRISW8HyCC\
uQ5/5Cai23jaBMb4QlioQR3Q0wETggCOIe0CQQCfGkvyi0XdhwoD/mhlyQ/RxqURcFIdjvj1zBm9\
bPsDkrUT1MHmYFUWw02szsJWoxK+HbQFipde9Wvys/YzNCUvAkAlq48nSoOVJXbpPKg7fP9nnLMN\
F87/b47aCKrmka8carzGDppr+EDF4IfRplwnj6wtSlvfgT6iTwhm8h+Fyv7NAkBHa3uKPiC3p8XE\
MzDT+CSky2IP6PbDlAmH9P3c/Y3UdcfZRhlge//WPwegOhQc5gkk1JqaHjODCfJSOZycMZ07AkAJ\
dj57Zw5hzQYDFueTrbmdmWf7rPX0Gz5fdc4zD0gkwW4wElvrU+R2l+FVrs9d9wMrcFFOOMDE2FdH\
g0ud7SsK";
/// DER prefix of a SHA-256 digest in a PKCS#1 v1.5 signature.
const SHA256_PREFIX: [u8; 19] = [
    0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
    0x00, 0x04, 0x20,
];

const PASSWORD: &str = "lenovo.password";
const RENEW: &str = "lenovo.renew";
const TICKET: &str = "lenovo.ticket";
const USER: &str = "lenovo.user";
/// Lenovo's own limits; code 3: the account has never been used in a game.
const GATE: &str = "lenovo.gate";
const REALNAME: &str = "lenovo.realname";

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Lenovo))
}

struct Lenovo;

impl Adapter for Lenovo {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut account = String::new();
        let mut error = None;
        loop {
            let reply = ask(cx.host, form(&account, error))?;
            account = reply.value("account").trim().to_owned();
            let password = reply.value("password");
            if account.is_empty() || password.is_empty() {
                error = Some("请输入账号和密码");
                continue;
            }
            let result = password_login(cx, &account, password).and_then(|mut saved| {
                // Shows at once whether Lenovo lets this account play.
                resume(cx, &mut saved)?;
                Ok(saved)
            });
            match result {
                Ok(saved) => return Ok(saved),
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => error = Some(explain(&e)),
            }
        }
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let pass = resume(cx, saved)?;
        let s = Session {
            login_channel: CHANNEL,
            app_channel: p::PROTOCOL_APP_CHANNEL,
            uid: "0", // the same for every Lenovo account; the ticket tells them apart
            session: &pass.st,
            sdk_version: p::SDK_VER,
        };
        let realname = match &pass.realname {
            Some(known) => json!({ "realname": py_json_compact(known) }),
            None => json!({}),
        };
        let mut custom = json!({ "deviceid": device_id(cx) });
        if let Some(text) = realname.get("realname") {
            custom["realname"] = text.clone();
        }
        let body = sauth::body(cx, &s, custom);
        let login = sauth::exchange(cx, &body, true)?;
        let front = json!({"get_access_token": "1", "sdk_udid": cx.device.udid});
        let extra = sauth::extra(&sauth::merged(front, &body), &login, realname);
        let version = AppVersion {
            gv: p::VERSION_CODE,
            gvn: p::VERSION_NAME,
        };
        let token = b64(&pass.st);
        Ok(sauth::packet(
            cx,
            &s,
            s.uid,
            &token,
            p::SDK_VER,
            extra,
            version,
        ))
    }
}

fn form(account: &str, error: Option<&str>) -> View {
    let field = |id, label: &str, kind, value: &str| Field {
        id,
        label: label.into(),
        kind,
        value: value.into(),
        max_len: 128,
    };
    View::Form {
        title: "联想账号登录".into(),
        note: "密码只用于这次登录，不会保存。账号激活和实名认证请先在联想的游戏客户端完成。".into(),
        fields: vec![
            field("account", "手机号或邮箱", FieldKind::Text, account),
            field("password", "密码", FieldKind::Password, ""),
        ],
        submit: "登录".into(),
        links: Vec::new(),
        error: error.map(str::to_owned),
        cooldown: None,
    }
}

fn explain(error: &Error) -> &'static str {
    match error {
        Error::Network { .. } => "连接不上联想，请检查网络后再试",
        Error::Refused {
            step: GATE,
            code: 3,
        } => "请先在联想的游戏客户端激活账号，再回来登录",
        Error::Refused { step: GATE, .. } => "联想限制了这次登录，请到联想的游戏客户端查看",
        Error::Refused { step: REALNAME, .. } => "请先在联想的游戏客户端完成实名认证，再回来登录",
        e if e.step() == PASSWORD => "登录没有成功，请检查账号和密码",
        _ => "联想没有完成登录，请稍后再试",
    }
}

fn device_id(cx: &Cx) -> String {
    md5_hex(format!("{CHANNEL}{}", cx.device.udid))
}

fn source() -> String {
    format!("android:{PACKAGE_NAME}-{}", p::APP_VERSION)
}

/// Returns what to keep: the long-lived ticket.
fn password_login(cx: &Cx, account: &str, password: &str) -> Result<Value> {
    let kind = if account.contains('@') {
        "email"
    } else {
        "msisdn"
    };
    let request = Request::post(&format!("{USS}authen/1.2/tgt/user/get"))
        .query(&[(kind, account)])
        .form(&[
            ("source", source().as_str()),
            ("lang", "zh-CN"),
            ("deviceidtype", "mac"),
            ("deviceid", &device_id(cx)),
            ("devicecategory", "unknown"),
            ("devicevendor", "Lenovo"),
            ("devicefamily", "unknown"),
            ("devicemodel", "Lenovo"),
            ("osversion", "5.1"),
            ("osname", "Android"),
            ("imsi", ""),
            ("passwordEncryptionType", "1"),
            ("password", &password_digest(password)),
        ]);
    let answer = send(cx, request, PASSWORD)?;
    let ticket = tickets(&answer, PASSWORD)?.swap_remove(0);
    if ticket.user.is_empty() {
        return Err(Error::Unexpected { step: PASSWORD });
    }
    let mut saved = json!({ "account_id": ticket.user });
    keep(cx, &mut saved, &ticket);
    Ok(saved)
}

fn keep(cx: &Cx, saved: &mut Value, tgt: &Ticket) {
    saved["tgt"] = tgt.value.as_str().into();
    saved["tgt_ttl"] = tgt.ttl.into();
    saved["tgt_issued_at"] = cx.now().into();
}

/// Good for one sign-in.
struct Pass {
    st: String,
    realname: Option<Value>,
}

/// A renewed ticket goes into `saved` at once, whatever happens afterwards.
fn resume(cx: &Cx, saved: &mut Value) -> Result<Pass> {
    let known = |saved: &Value, key| {
        let value = saved.get(key).and_then(Value::as_str);
        value.filter(|v| !v.is_empty()).map(str::to_owned)
    };
    let account = known(saved, "account_id").ok_or(Error::Expired)?;
    let mut tgt = known(saved, "tgt").ok_or(Error::Expired)?;
    if renewal_due(saved, cx.now()) {
        match renew(cx, &tgt) {
            Ok(new) if new.user == account => {
                keep(cx, saved, &new);
                tgt = new.value;
            }
            Err(Error::Expired) => return Err(Error::Expired),
            // The old ticket is still good for a while.
            _ => {}
        }
    }

    let request = Request::get(&format!("{USS}authen/1.2/st/getbycredential")).query(&[
        ("source", source().as_str()),
        ("lang", "zh-CN"),
        ("lpsutgt", &tgt),
        ("realm", p::APP_ID),
    ]);
    let answer = send(cx, request, TICKET)?;
    let list = tickets(&answer, TICKET)?;
    let named = |names: [&str; 2]| {
        list.iter()
            .find(|t| names.contains(&t.name.to_lowercase().as_str()))
    };
    if let Some(new) = named(["lpstgt", "lpsutgt"]) {
        keep(cx, saved, new);
    }
    let st = named(["lpsst", "lpsust"]).ok_or(Error::Unexpected { step: TICKET })?;
    let st = st.value.clone();

    let odd = Error::Unexpected { step: USER };
    let request = Request::post(&format!("{USS}verifyst/1.2/getuserinfo")).form(&[
        ("lang", "zh-CN"),
        ("realm", p::APP_ID),
        ("lpsust", &st),
    ]);
    let answer = send(cx, request, USER)?.json().map_err(|_| odd.clone())?;
    let info = answer.get("IdentityInfo").ok_or(odd.clone())?;
    if info.get("AccountID").map(py_str) != Some(account) {
        return Err(Error::Expired);
    }
    let activated = match info.get("verified").map(py_str).as_deref() {
        Some("1") => "1",
        Some("0") => "0",
        _ => return Err(odd),
    };
    gate(cx, &st, activated)?;
    let realname = realname(cx, &st)?;
    Ok(Pass { st, realname })
}

/// After half of its life; also when that is unknown or the clock went backwards.
fn renewal_due(saved: &Value, now: i64) -> bool {
    let number = |key| saved.get(key).and_then(Value::as_i64);
    match (number("tgt_issued_at"), number("tgt_ttl")) {
        (Some(issued), Some(ttl)) if issued >= 0 && ttl > 0 => {
            now < issued || now >= issued.saturating_add(ttl / 2)
        }
        _ => true,
    }
}

fn renew(cx: &Cx, tgt: &str) -> Result<Ticket> {
    let request = Request::post(&format!("{USS}authen/1.2/tgt/renew")).form(&[
        ("source", source().as_str()),
        ("lang", "zh-CN"),
        ("lpsutgt", tgt),
    ]);
    let answer = send(cx, request, RENEW)?;
    Ok(tickets(&answer, RENEW)?.swap_remove(0))
}

/// May the account play at all?
fn gate(cx: &Cx, st: &str, activated: &str) -> Result<()> {
    let sdk = format!("V{}", p::SDK_VER);
    let fields = [
        ("activeState", activated),
        ("channelId", ""),
        ("manufacturer", "Lenovo"),
        ("deviceModel", "Lenovo"),
        ("loginOut", "1"),
        ("osVersion", "5.1"),
        ("sdkVersion", &sdk),
    ];
    let body: serde_json::Map<String, Value> = signed(&fields)?
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into()))
        .collect();
    let request = Request::post(&format!("{GAME}loginout"))
        .header("Content-Type", "application/json")
        .body(py_json(&Value::Object(body)));
    let data = ask_game(cx, request, st, GATE)?;
    match data.get("loginLimitType").and_then(Value::as_i64) {
        Some(2) => Ok(()),
        Some(code) => Err(Error::Refused { step: GATE, code }),
        None => Err(Error::Unexpected { step: GATE }),
    }
}

/// The game's `realname` field, or `None` where Lenovo lets the player in without.
fn realname(cx: &Cx, st: &str) -> Result<Option<Value>> {
    let odd = Error::Unexpected { step: REALNAME };
    let request = Request::get(&format!("{GAME}certification")).query(&signed(&[])?);
    let data = ask_game(cx, request, st, REALNAME)?;
    let status = data.get("certificationStatus").and_then(Value::as_i64);
    let status = status.ok_or(odd.clone())?;
    if status != 1 {
        let config = data.get("verifyConfigStatus").filter(|c| !c.is_null());
        let optional = config.is_none_or(|c| c.get("loginForceStatus") == Some(&json!(1)));
        if data.get("minors") == Some(&Value::Bool(false)) && optional {
            return Ok(None);
        }
        return Err(Error::Refused {
            step: REALNAME,
            code: status,
        });
    }
    let age = data.get("args").and_then(Value::as_i64); // really called that
    let age = age.filter(|a| (0..=150).contains(a)).ok_or(odd.clone())?;
    let pi = data.get("pi").and_then(Value::as_str).ok_or(odd)?;
    let kind = if age >= 18 { 0 } else { 1 };
    Ok(Some(json!({"age": age, "pi": pi, "realname_type": kind})))
}

fn ask_game(cx: &Cx, request: Request, st: &str, step: &'static str) -> Result<Value> {
    let request = request.header("realm", p::APP_ID).header("token", st);
    let answer = send(cx, request, step)?.json().ok();
    let answer = answer.ok_or(Error::Unexpected { step })?;
    match answer.get("code").and_then(Value::as_i64) {
        Some(10000) => {}
        // Not the step of `gate`'s own answers, whose codes mean something else.
        Some(code) => {
            return Err(Error::Refused {
                step: "lenovo.game",
                code,
            })
        }
        None => return Err(Error::Unexpected { step }),
    }
    let data = answer.get("data").filter(|d| d.is_object());
    data.cloned().ok_or(Error::Unexpected { step })
}

fn send(cx: &Cx, request: Request, step: &'static str) -> Result<Response> {
    let request = request.no_redirects().timeout_ms(25_000);
    let answer = cx.http.send(&request).map_err(|e| e.at(step))?;
    if matches!(step, RENEW | TICKET) && says_expired(&answer) {
        return Err(Error::Expired);
    }
    if !answer.ok() {
        let code = answer.status.into();
        return Err(Error::Refused {
            step: if step == GATE || step == REALNAME {
                "lenovo.game"
            } else {
                step
            },
            code,
        });
    }
    Ok(answer)
}

fn password_digest(password: &str) -> String {
    let first = md5_hex(password).to_uppercase();
    md5_hex(first).to_uppercase()
}

/// The common fields, `fields` and the signature over all that are not empty.
fn signed<'a>(fields: &[(&'a str, &str)]) -> Result<Vec<(&'a str, String)>> {
    let mut all = vec![
        ("appId", p::CERTIFICATION_APP_ID.to_owned()),
        ("openAppId", p::APP_ID.to_owned()),
        ("sign_type", "RSA2".to_owned()),
    ];
    all.extend(fields.iter().map(|(k, v)| (*k, v.to_string())));
    let signature = sign(&all).ok_or(Error::Unexpected {
        step: "lenovo.sign",
    })?;
    all.push(("sign", signature));
    Ok(all)
}

fn sign(fields: &[(&str, String)]) -> Option<String> {
    let mut parts: Vec<_> = fields.iter().filter(|(_, v)| !v.is_empty()).collect();
    parts.sort();
    let line: Vec<String> = parts.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let mut digest = SHA256_PREFIX.to_vec();
    digest.extend(Sha256::digest(line.join("&")));
    let key = RsaPrivateKey::from_pkcs8_der(&unb64(SDK_SIGNER)?).ok()?;
    let signature = key.sign(Pkcs1v15Sign::new_unprefixed(), &digest).ok()?;
    Some(b64(signature))
}

#[derive(Default)]
struct Ticket {
    name: String,
    value: String,
    user: String,
    ttl: i64,
}

/// All `TicketInfo` elements; there is at least one and each has a value and a lifetime.
fn tickets(answer: &Response, step: &'static str) -> Result<Vec<Ticket>> {
    let read = || {
        let nodes = elements(&answer.text())?;
        let mut list = Vec::new();
        for (at, _) in nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.name == "ticketinfo")
        {
            let mut ticket = Ticket::default();
            for child in nodes.iter().filter(|n| n.parent == Some(at)) {
                let text = child.text.trim().to_owned();
                match child.name.as_str() {
                    "name" => ticket.name = text,
                    "value" => ticket.value = text,
                    "userid" => ticket.user = text,
                    "ttl" => ticket.ttl = text.parse().ok()?,
                    _ => {}
                }
            }
            if ticket.value.is_empty() || ticket.ttl <= 0 {
                return None;
            }
            list.push(ticket);
        }
        (!list.is_empty()).then_some(list)
    };
    read().ok_or(Error::Unexpected { step })
}

fn says_expired(answer: &Response) -> bool {
    let nodes = elements(&answer.text()).unwrap_or_default();
    nodes
        .iter()
        .any(|n| n.name == "code" && n.text.trim().eq_ignore_ascii_case("USS-0120"))
}

struct Element {
    /// Lower case, without namespace prefix.
    name: String,
    /// Up to the first child.
    text: String,
    parent: Option<usize>,
}

/// Just enough XML for the account service's short answers: elements and their text.
/// `None` for anything broken or with comments, CDATA or a DTD.
fn elements(xml: &str) -> Option<Vec<Element>> {
    let mut list: Vec<Element> = Vec::new();
    let mut open: Vec<(usize, &str)> = Vec::new();
    let (_, mut rest) = xml.split_once('<')?;
    loop {
        let (tag, after) = rest.split_once('>')?;
        let (text, next) = match after.split_once('<') {
            Some((text, next)) => (text, Some(next)),
            None => (after, None),
        };
        if tag.starts_with('!') {
            return None;
        } else if let Some(name) = tag.strip_prefix('/') {
            let (_, opened) = open.pop()?;
            if opened != name.trim_end() {
                return None;
            }
        } else if !tag.starts_with('?') {
            let full = tag.trim_end_matches('/').split_ascii_whitespace().next()?;
            let name = full.rsplit(':').next()?.to_lowercase();
            let empty = tag.ends_with('/');
            list.push(Element {
                name,
                text: if empty {
                    String::new()
                } else {
                    unescape(text)?
                },
                parent: open.last().map(|(at, _)| *at),
            });
            if !empty {
                open.push((list.len() - 1, full));
            }
        }
        match next {
            Some(next) => rest = next,
            None => return open.is_empty().then_some(list),
        }
    }
}

fn unescape(text: &str) -> Option<String> {
    let mut parts = text.split('&');
    let mut out = parts.next()?.to_owned();
    for part in parts {
        let (entity, rest) = part.split_once(';')?;
        out.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = entity.strip_prefix('#')?;
                let code = match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)?
            }
        });
        out.push_str(rest);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::query_value;
    use crate::testing::{Bench, FakeHttp, Shown, NOW_MS};

    const NOW: i64 = NOW_MS / 1000;
    const OPEN: &str = r#"{"code":10000,"data":{"loginLimitType":2}}"#;
    const ADULT: &str =
        r#"{"code":10000,"data":{"certificationStatus":1,"args":30,"pi":"P","minors":false}}"#;
    const EXPIRED: &str = "<Error><Code>USS-0120</Code></Error>";

    fn ticket(name: &str, value: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><r:R xmlns:r="u"><r:TicketInfo><Name>{name}</Name><Value>{value}</Value><TTL>1000</TTL><Userid>7</Userid></r:TicketInfo></r:R>"#
        )
    }

    fn server() -> FakeHttp {
        let http = FakeHttp::new();
        http.on("tgt/user/get", 200, &ticket("lpsutgt", "TGT"));
        http.on("tgt/renew", 200, &ticket("lpsutgt", "TGT2"));
        http.on("st/getbycredential", 200, &ticket("lpsust", "S&amp;T"));
        let info = r#"{"IdentityInfo":{"AccountID":7,"verified":"1"}}"#;
        http.on("getuserinfo", 200, info);
        http.on("gameCertification/loginout", 200, OPEN);
        http.on("gameCertification/certification", 200, ADULT);
        http.accept_uni_sauth("u");
        http
    }

    fn saved(issued: i64) -> Value {
        json!({"account_id": "7", "tgt": "OLD", "tgt_ttl": 1000, "tgt_issued_at": issued})
    }

    fn text(body: &[u8]) -> String {
        String::from_utf8(body.to_vec()).unwrap()
    }

    fn shown_error(bench: &Bench) -> (String, String) {
        let shown = bench.host.shown();
        match shown.last() {
            Some(Shown::View(View::Form { fields, error, .. })) => {
                assert_eq!(fields[1].value, "");
                let error = error.clone().unwrap_or_default();
                (fields[0].value.clone(), error)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn digest_and_signature_match_upstream() {
        assert_eq!(
            password_digest("pä ss1"),
            "317696FFAE03A6007B85299685BB1E6B"
        );
        let fields = [
            ("appId", "202105120001"),
            ("openAppId", "x"),
            ("sign_type", "RSA2"),
            ("channelId", ""),
            ("activeState", "1"),
        ];
        assert_eq!(
            sign(&fields.map(|(k, v)| (k, v.to_owned()))).unwrap(),
            "C/bDi47LCrE6MVk0sXxHZG7LzPfwcRN7otntzxMhMeLneMMxW+hIbZZ3IlNcoA9LwQWpRSu7dc/Wb4OVluQ8riC/UNBhkI+I1mKJEXyYYHdULKA3IF+b54U8x7M0WKjU18IW/umH7jyopBaZL9Cn1++b9zMfQbWQCzf0bjsyCVA="
        );
    }

    #[test]
    fn password_to_packet() {
        let http = server();
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let typed = [("account", " a@b.cn "), ("password", "pä ss1")];
        bench.host.reply("submit", &typed);
        let mut saved = Lenovo.login(&cx).unwrap();
        let expected = json!({"account_id": "7", "tgt": "TGT", "tgt_ttl": 1000,
                              "tgt_issued_at": NOW});
        assert_eq!(saved, expected);
        let asked = &http.sent_to("tgt/user/get")[0];
        assert!(asked.url.ends_with("?email=a%40b.cn"), "{}", asked.url);
        let body = text(&asked.body);
        assert!(body.starts_with(
            "source=android%3Acom.netease.dwrg.lenovo-2026.0611.0155&lang=zh-CN&deviceidtype=mac&"
        ));
        assert!(body.ends_with(
            "&imsi=&passwordEncryptionType=1&password=317696FFAE03A6007B85299685BB1E6B"
        ));

        let packet = Lenovo.packet(&cx, &mut saved).unwrap();
        assert!(http.sent_to("tgt/renew").is_empty());
        assert_eq!(packet.get("user_id"), Some("0"));
        assert_eq!(packet.get("token"), Some(b64("S&T").as_str()));
        let extra: Value = serde_json::from_str(packet.get("extra_unisdk_data").unwrap()).unwrap();
        assert_eq!(
            extra["realname"],
            r#"{"age":30,"pi":"P","realname_type":0}"#
        );
        let sauth = text(&http.sent_to("uni_sauth")[0].body);
        assert!(sauth.contains(r#""sdkuid": "0""#) && sauth.contains(r#""deviceid": ""#));
    }

    #[test]
    fn game_requests_are_signed_as_sent() {
        let http = server();
        let bench = Bench::new(&http);
        resume(&bench.cx(), &mut saved(NOW)).unwrap();
        let gate = &http.sent_to("loginout")[0];
        assert_eq!(gate.header_value("token"), Some("S&T"));
        let body = text(&gate.body);
        assert!(body.starts_with(
            r#"{"appId": "202105120001", "openAppId": "1801100723689.app.ln", "sign_type": "RSA2", "activeState": "1", "channelId": "", "#
        ), "{body}");
        let body: Value = serde_json::from_str(&body).unwrap();
        let fields: Vec<(&str, String)> = body
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, _)| *k != "sign")
            .map(|(k, v)| (k.as_str(), py_str(v)))
            .collect();
        assert_eq!(body["sign"], sign(&fields).unwrap());
        let asked = &http.sent_to("gameCertification/certification")[0].url;
        let signature = query_value(asked.split_once('?').unwrap().1, "sign").unwrap();
        assert_eq!(signature, signed(&[]).unwrap().last().unwrap().1);
    }

    #[test]
    fn a_wrong_password_shows_the_form_again() {
        let http = server();
        http.on("tgt/user/get", 200, "<Error><Code>USS-0101</Code></Error>");
        let bench = Bench::new(&http);
        let typed = [("account", "138"), ("password", "bad")];
        bench.host.reply("submit", &typed);
        assert_eq!(Lenovo.login(&bench.cx()), Err(Error::Cancelled));
        assert!(http.sent_to("tgt/user/get")[0].url.ends_with("?msisdn=138"));
        let shown = shown_error(&bench);
        assert_eq!(shown.0, "138");
        assert_eq!(shown.1, "登录没有成功，请检查账号和密码");

        let bench = Bench::new(&http);
        bench.host.reply("submit", &[("account", "138")]);
        assert_eq!(Lenovo.login(&bench.cx()), Err(Error::Cancelled));
        assert_eq!(shown_error(&bench).1, "请输入账号和密码");
        assert_eq!(http.sent_to("tgt/user/get").len(), 1);
    }

    #[test]
    fn tickets_are_renewed_after_half_their_life() {
        assert!(!renewal_due(&saved(NOW - 499), NOW));
        assert!(renewal_due(&saved(NOW - 500), NOW));
        assert!(renewal_due(&saved(NOW + 1), NOW));
        assert!(renewal_due(&json!({"tgt": "x"}), NOW));

        let http = server();
        let bench = Bench::new(&http);
        let mut kept = saved(NOW - 600);
        Lenovo.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(
            (&kept["tgt"], &kept["tgt_issued_at"]),
            (&json!("TGT2"), &json!(NOW))
        );

        // Not renewed for some other reason: the old one still works.
        http.on("tgt/renew", 500, "");
        let mut kept = saved(NOW - 600);
        Lenovo.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(kept, saved(NOW - 600));
        let asked = http.sent_to("getbycredential");
        assert!(asked.last().unwrap().url.contains("&lpsutgt=OLD&"));
    }

    #[test]
    fn when_a_new_login_is_needed() {
        for (path, body) in [
            ("tgt/renew", EXPIRED),
            ("st/getbycredential", EXPIRED),
            (
                "getuserinfo",
                r#"{"IdentityInfo":{"AccountID":"8","verified":"1"}}"#,
            ),
        ] {
            let http = server();
            let status = if body == EXPIRED { 401 } else { 200 };
            http.on(path, status, body);
            let bench = Bench::new(&http);
            let result = Lenovo.packet(&bench.cx(), &mut saved(0));
            assert_eq!(result, Err(Error::Expired), "{path}");
        }
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        let result = Lenovo.packet(&bench.cx(), &mut saved(0));
        assert!(matches!(result, Err(Error::Network { .. })));
        let result = Lenovo.packet(&bench.cx(), &mut Value::Null);
        assert_eq!(result, Err(Error::Expired));
    }

    #[test]
    fn lenovos_limits_are_respected() {
        let try_with = |path: &str, body: &str| {
            let http = server();
            http.on(path, 200, body);
            let bench = Bench::new(&http);
            let result = resume(&bench.cx(), &mut saved(NOW));
            result.map(|pass| pass.realname)
        };
        let limit = |n| format!(r#"{{"code":10000,"data":{{"loginLimitType":{n}}}}}"#);
        let error = try_with("loginout", &limit(3)).unwrap_err();
        assert!(explain(&error).contains("激活"));
        let error = try_with("loginout", &limit(1)).unwrap_err();
        assert!(explain(&error).contains("限制"));
        let error = try_with("loginout", r#"{"code":3}"#).unwrap_err();
        assert!(!explain(&error).contains("激活"));

        let path = "gameCertification/certification";
        let status =
            |rest: &str| format!(r#"{{"code":10000,"data":{{"certificationStatus":0{rest}}}}}"#);
        let forced = r#","minors":false,"verifyConfigStatus":{"loginForceStatus":2}"#;
        let optional = r#","minors":false,"verifyConfigStatus":{"loginForceStatus":1}"#;
        assert_eq!(try_with(path, &status(optional)), Ok(None));
        assert_eq!(try_with(path, &status(r#","minors":false"#)), Ok(None));
        for rest in [forced, "", r#","minors":true"#] {
            let error = try_with(path, &status(rest)).unwrap_err();
            assert!(explain(&error).contains("实名"));
        }
        let young = ADULT.replace("30", "17");
        let realname = try_with(path, &young).unwrap().unwrap();
        assert_eq!(realname["realname_type"], 1);
    }

    #[test]
    fn xml_that_is_not_plain_is_refused() {
        for bad in [
            "",
            "text",
            "<a><b></a></b>",
            "<a>",
            "<!DOCTYPE a><a></a>",
            "<a>&x;</a>",
        ] {
            assert!(elements(bad).is_none(), "{bad}");
        }
        let nodes = elements("<a><B c='d'>x&#x41;&lt;</B><e/></a>\n").unwrap();
        assert_eq!(
            (nodes[1].name.as_str(), nodes[1].text.as_str()),
            ("b", "xA<")
        );
        assert_eq!((nodes[2].name.as_str(), nodes[2].parent), ("e", Some(0)));
    }
}
