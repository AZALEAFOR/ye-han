//! 果盘 (`guopan`). Account and password, or phone number and SMS code, sent to 果盘's user
//! service as protobuf messages under XXTEA. One account can hold several game accounts;
//! the player picks one at login.
//! Upstream: `guopanChannelHandler.py`, `guopanLogin/`.

use serde_json::{json, Value};

use crate::codec::{b64, md5_hex, unb64};
use crate::host::{ask, choose, Choice, Event, Field, FieldKind, Page, View};
use crate::http::Request;
use crate::params::guopan as p;
use crate::sauth::{self, AppVersion, Session};
use crate::{Adapter, Cx, Error, Packet, Result};

const CHANNEL: &str = "guopan";
const TERMS: &str = "https://www.guopan.cn/zcxy.html";
const PRIVACY: &str = "https://user.guopan.cn/conceal.html";
/// Seconds between two codes to the same phone.
const SMS_PAUSE: i64 = 120;

const SALT: &str = "guopan.salt";
const PASSWORD: &str = "guopan.password";
const SMS_SEND: &str = "guopan.sms_send";
const SMS_LOGIN: &str = "guopan.sms_login";
const REFRESH: &str = "guopan.refresh";
const PROFILE: &str = "guopan.profile";
const ACCOUNTS: &str = "guopan.accounts";
const SELECT: &str = "guopan.select";
/// The login key is not valid (any more), whatever was asked for.
const AUTH: &str = "guopan.auth";

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Guopan))
}

struct Guopan;

impl Adapter for Guopan {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut form = Form::default();
        loop {
            let reply = ask(cx.host, form.view(cx.now()))?;
            form.name = reply.value("name").trim().to_owned();
            form.error = None;
            let secret = reply.value("secret");
            let tried = match reply.action.as_str() {
                "password" | "sms" => {
                    form.sms = reply.action == "sms";
                    continue;
                }
                "terms" => {
                    read_page(cx, TERMS)?;
                    continue;
                }
                "privacy" => {
                    read_page(cx, PRIVACY)?;
                    continue;
                }
                "send_code" if form.name.is_empty() => {
                    form.error = Some("请输入手机号".into());
                    continue;
                }
                "send_code" => Client::new(cx).send_code(&form.name).map(|()| {
                    form.next_code_at = cx.now() + SMS_PAUSE;
                    None
                }),
                _ if form.name.is_empty() || secret.is_empty() => {
                    let what = if form.sms {
                        "请输入手机号和验证码"
                    } else {
                        "请输入账号和密码"
                    };
                    form.error = Some(what.into());
                    continue;
                }
                _ => sign_in(cx, &form.name, secret, form.sms).map(Some),
            };
            match tried {
                Ok(Some(saved)) => return Ok(saved),
                Ok(None) => {}
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => form.error = Some(explain(&e)),
            }
        }
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        refresh(cx, saved).map_err(|e| match e {
            Error::Refused { step: AUTH, .. } => Error::Expired,
            other => other,
        })?;
        let game_uin = known(saved, "game_uin")?;
        let login_key = known(saved, "login_key")?;
        let s = Session {
            login_channel: CHANNEL,
            app_channel: p::PROTOCOL_APP_CHANNEL,
            uid: game_uin,
            session: login_key,
            sdk_version: p::SDK_VER,
        };
        let body = sauth::body(cx, &s, Value::Null);
        let login = sauth::exchange(cx, &body, true)?;
        let auth = sauth::merged(json!({ "sdk_udid": cx.device.udid }), &body);
        let extra = sauth::extra(&auth, &login, Value::Null);
        let version = AppVersion {
            gv: p::VERSION_CODE,
            gvn: p::VERSION_NAME,
        };
        let token = b64(login_key);
        Ok(sauth::packet(
            cx,
            &s,
            game_uin,
            &token,
            p::SDK_VER,
            extra,
            version,
        ))
    }
}

#[derive(Default)]
struct Form {
    sms: bool,
    /// Account or phone number.
    name: String,
    error: Option<String>,
    next_code_at: i64,
}

impl Form {
    fn view(&self, now: i64) -> View {
        let field = |id, label: &str, kind, value: &str, max_len| Field {
            id,
            label: label.into(),
            kind,
            value: value.into(),
            max_len,
        };
        let wait = u32::try_from(self.next_code_at - now).unwrap_or(0);
        let code = FieldKind::Code {
            action: "send_code",
            label: "获取验证码",
        };
        let (note, fields, other) = if self.sms {
            (
                "没有注册过的手机号，果盘可能会为它创建新账号。登录即表示你同意果盘的用户协议和隐私政策。",
                vec![
                    field("name", "手机号", FieldKind::Phone, &self.name, 64),
                    field("secret", "验证码", code, "", 64),
                ],
                ("password", "用密码登录"),
            )
        } else {
            (
                "密码只用于这次登录，不会保存。登录即表示你同意果盘的用户协议和隐私政策。",
                vec![
                    field("name", "账号", FieldKind::Text, &self.name, 128),
                    field("secret", "密码", FieldKind::Password, "", 256),
                ],
                ("sms", "用短信登录"),
            )
        };
        let links = [other, ("terms", "用户协议"), ("privacy", "隐私政策")];
        View::Form {
            title: "果盘账号登录".into(),
            note: note.into(),
            fields,
            submit: "登录".into(),
            links: links.map(|(a, l)| (a, l.to_owned())).into(),
            error: self.error.clone(),
            cooldown: (self.sms && wait > 0).then_some(("send_code", wait)),
        }
    }
}

/// One of 果盘's legal texts, until the player goes back.
fn read_page(cx: &Cx, url: &str) -> Result<()> {
    let mut page = Page::new(url);
    page.links = vec![("back", "返回登录".into())];
    cx.host.browse(page);
    while !matches!(cx.host.next(None)?, Some(Event::Reply(r)) if r.action == "back") {}
    Ok(())
}

fn explain(error: &Error) -> String {
    match error {
        Error::Network { .. } => "连接不上果盘，请检查网络后再试".into(),
        Error::Refused {
            step: PASSWORD | SMS_LOGIN,
            code: 1035,
        } => "这个账号正在申请注销，请先到果盘的应用里确认是否撤销".into(),
        Error::Refused {
            step: SMS_SEND,
            code,
        } => format!("验证码没有发出，请稍后再试（{code}）"),
        Error::Refused {
            step: SALT | PASSWORD,
            code,
        } => format!("登录没有成功，请检查账号和密码（{code}）"),
        Error::Refused {
            step: SMS_LOGIN,
            code,
        } => format!("登录没有成功，请检查手机号和验证码（{code}）"),
        Error::Refused { step: SELECT, .. } => "这个游戏账号现在不能使用，请重试或换一个".into(),
        Error::Unexpected { step: "choose" } => "这个果盘账号里没有可用的游戏账号".into(),
        _ => "果盘没有完成登录，请稍后再试".into(),
    }
}

fn sign_in(cx: &Cx, name: &str, secret: &str, sms: bool) -> Result<Value> {
    let mut client = Client::new(cx);
    if sms {
        client.code_login(name, secret)?;
    } else {
        client.password_login(name, secret)?;
    }
    let accounts = client.accounts()?;
    let options = accounts.iter().enumerate().map(|(i, a)| Choice {
        id: a.game_uin.clone(),
        label: format!("游戏账号 {}", i + 1),
        detail: a.game_uin.clone(),
    });
    let title = "选择游戏账号";
    let note = "以后都会用这个账号进入游戏。";
    let picked = choose(cx.host, title, note, options.collect())?;
    let account = accounts.iter().find(|a| a.game_uin == picked);
    let account = account.ok_or(Error::Unexpected { step: SELECT })?;
    client.select(account)?;
    Ok(json!({
        "uin": client.uin.to_string(),
        "login_key": client.login_key,
        "selected_uin": account.uin.to_string(),
        "game_uin": account.game_uin,
    }))
}

/// A new login key for the same game account. It is kept at once, whatever happens later.
fn refresh(cx: &Cx, saved: &mut Value) -> Result<()> {
    let uin = known(saved, "uin")?.to_owned();
    let mut client = Client::new(cx);
    client.login_key = known(saved, "login_key")?.to_owned();
    let fields = client.login(104, "", None, REFRESH)?;
    client.adopt(&fields, REFRESH)?;
    if client.uin.to_string() != uin {
        return Err(Error::Expired);
    }
    saved["login_key"] = client.login_key.as_str().into();
    let accounts = client.accounts()?;
    let (selected, game_uin) = (known(saved, "selected_uin")?, known(saved, "game_uin")?);
    let account = accounts
        .iter()
        .find(|a| a.game_uin == game_uin && a.uin.to_string() == selected);
    // Gone: the player has to pick another one.
    client.select(account.ok_or(Error::Expired)?)
}

fn known<'a>(saved: &'a Value, key: &str) -> Result<&'a str> {
    let value = saved.get(key).and_then(Value::as_str);
    value.filter(|v| !v.is_empty()).ok_or(Error::Expired)
}

struct GameAccount {
    uin: u64,
    game_uin: String,
    /// As the server sent it; selecting an account sends it back.
    raw: Vec<u8>,
}

/// A conversation with the user service; every request repeats who is asking.
struct Client<'a> {
    cx: &'a Cx<'a>,
    device_id: String,
    uin: u64,
    login_key: String,
    username: String,
}

impl<'a> Client<'a> {
    fn new(cx: &'a Cx<'a>) -> Self {
        Client {
            cx,
            device_id: md5_hex(format!("{CHANNEL}{}", cx.device.udid)),
            uin: 0,
            login_key: String::new(),
            username: String::new(),
        }
    }

    fn password_login(&mut self, name: &str, password: &str) -> Result<()> {
        let first = self.login(101, name, Some((4, "")), SALT)?;
        let salt = first.text(4).filter(|s| !s.is_empty());
        let salt = salt.ok_or(Error::Unexpected { step: SALT })?;
        self.uin = first.number(3).unwrap_or(0);
        self.login_key = first.text(2).unwrap_or_default();
        self.username = name.to_owned();
        let digest = md5_hex(format!("{salt}{password}"));
        let fields = self.login(102, name, Some((4, &digest)), PASSWORD)?;
        self.adopt(&fields, PASSWORD)
    }

    fn send_code(&self, phone: &str) -> Result<()> {
        let body = Message::new()
            .bytes(1, self.common())
            .bytes(2, phone)
            .number(3, 108);
        self.request(3, 5, body, SMS_SEND).map(drop)
    }

    fn code_login(&mut self, phone: &str, code: &str) -> Result<()> {
        let fields = self.login(105, phone, Some((5, code)), SMS_LOGIN)?;
        self.adopt(&fields, SMS_LOGIN)?;
        self.username = phone.to_owned();
        Ok(())
    }

    fn login(
        &self,
        way: u64,
        name: &str,
        proof: Option<(u32, &str)>,
        step: &'static str,
    ) -> Result<Fields> {
        let mut body = Message::new()
            .number(1, way)
            .bytes(2, self.common())
            .bytes(3, name);
        if let Some((field, value)) = proof {
            body = body.bytes(field, value);
        }
        let answer = self.request(15, 17, body, step)?.message(18);
        answer.ok_or(Error::Unexpected { step })
    }

    fn adopt(&mut self, fields: &Fields, step: &'static str) -> Result<()> {
        let key = fields.text(2).filter(|k| !k.is_empty());
        let uin = fields.number(3).filter(|u| *u != 0);
        let (Some(key), Some(uin)) = (key, uin) else {
            return Err(Error::Unexpected { step });
        };
        self.login_key = key;
        self.uin = uin;
        Ok(())
    }

    fn accounts(&mut self) -> Result<Vec<GameAccount>> {
        let body = Message::new().bytes(1, self.common());
        let profile = self.request(13, 15, body, PROFILE)?.message(16);
        let name = profile.and_then(|p| p.text(1));
        self.username = name.ok_or(Error::Unexpected { step: PROFILE })?;

        let odd = Error::Unexpected { step: ACCOUNTS };
        let body = Message::new().number(1, app_id()).number(2, self.uin);
        let listing = self.request(37, 40, body, ACCOUNTS)?.message(41);
        let mut accounts: Vec<GameAccount> = Vec::new();
        for raw in listing.ok_or(odd.clone())?.all(1) {
            let read = || {
                let fields = Fields::parse(raw)?;
                Some(GameAccount {
                    uin: fields.number(2).filter(|u| *u != 0)?,
                    game_uin: fields.text(3).filter(|g| !g.is_empty())?,
                    raw: raw.to_vec(),
                })
            };
            let account = read().ok_or(odd.clone())?;
            if accounts.iter().any(|a| a.game_uin == account.game_uin) {
                return Err(odd);
            }
            accounts.push(account);
        }
        Ok(accounts)
    }

    fn select(&self, account: &GameAccount) -> Result<()> {
        let body = Message::new().number(1, app_id()).bytes(2, &account.raw);
        self.request(43, 46, body, SELECT).map(drop)
    }

    /// The phone and the SDK, with the fields a PC cannot know left empty.
    fn common(&self) -> Vec<u8> {
        let id = &self.device_id;
        Message::new()
            .bytes(1, id)
            .number(2, 104)
            .bytes(3, "sdk_5.5.0.2")
            .bytes(4, "")
            .number(5, 100)
            .number(6, 102)
            .number(7, 1004)
            .bytes(9, id)
            .number(12, 0)
            .bytes(13, &self.username)
            .number(14, 0)
            .number(15, 0)
            .bytes(20, id)
            .number(21, app_id())
            .bytes(22, "")
            .number(23, 0)
            .number(26, 0)
            .bytes(28, "")
            .bytes(29, id)
            .bytes(30, "")
            .number(32, 0)
            .bytes(33, "")
            .bytes(34, "")
            .bytes(35, "")
            .bytes(36, "")
            .0
    }

    fn request(
        &self,
        operation: u64,
        field: u32,
        body: Message,
        step: &'static str,
    ) -> Result<Fields> {
        let header = Message::new()
            .number(1, 1205)
            .number(2, self.uin)
            .bytes(3, &self.login_key)
            .number(4, 1)
            .bytes(7, self.common());
        let inner = Message::new()
            .number(1, 1)
            .number(2, operation)
            .bytes(field, body.0);
        let outer = Message::new()
            .number(1, 0)
            .bytes(2, header.0)
            .bytes(3, inner.0);
        let request = Request::post(&format!("https://userapi.guopan.cn/gamesdk/{}", p::APP_ID))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept-Encoding", "identity")
            .body(mime_b64(&encrypt(&outer.0)))
            .no_redirects();
        let answer = self.cx.http.send(&request).map_err(|e| e.at(step))?;
        if !answer.ok() {
            let code = answer.status.into();
            return Err(Error::Refused { step, code });
        }
        let odd = Error::Unexpected { step };
        let plain = unb64(&answer.text()).and_then(|raw| decrypt(&raw));
        let outer = plain.and_then(|raw| Fields::parse(&raw));
        let outer = outer.ok_or(odd.clone())?;
        match outer.code().ok_or(odd.clone())? {
            0 => {}
            code @ (1001 | 1002) => return Err(Error::Refused { step: AUTH, code }),
            code => return Err(Error::Refused { step, code }),
        }
        if outer.message(2).and_then(|h| h.number(1)) != Some(1205) {
            return Err(odd);
        }
        let result = outer.message(3).ok_or(odd.clone())?;
        match result.code().ok_or(odd)? {
            0 => Ok(result),
            code => Err(Error::Refused { step, code }),
        }
    }
}

fn app_id() -> u64 {
    p::APP_ID.parse().expect("a number")
}

/// `base64.encodebytes`: a line break after every 76 characters and at the end.
fn mime_b64(data: &[u8]) -> String {
    data.chunks(57).map(|line| b64(line) + "\n").collect()
}

/// A protobuf message being written.
struct Message(Vec<u8>);

impl Message {
    fn new() -> Self {
        Message(Vec::new())
    }

    fn varint(&mut self, mut value: u64) {
        while value >= 128 {
            self.0.push(value as u8 | 128);
            value >>= 7;
        }
        self.0.push(value as u8);
    }

    fn number(mut self, field: u32, value: u64) -> Self {
        self.varint(u64::from(field) << 3);
        self.varint(value);
        self
    }

    fn bytes(mut self, field: u32, value: impl AsRef<[u8]>) -> Self {
        let value = value.as_ref();
        self.varint(u64::from(field) << 3 | 2);
        self.varint(value.len() as u64);
        self.0.extend_from_slice(value);
        self
    }
}

enum Item {
    Number(u64),
    Bytes(Vec<u8>),
}

/// A protobuf message that was read.
struct Fields(Vec<(u64, Item)>);

impl Fields {
    fn parse(mut data: &[u8]) -> Option<Self> {
        fn varint(data: &mut &[u8]) -> Option<u64> {
            let mut value = 0u64;
            for shift in (0..64).step_by(7) {
                let (byte, rest) = data.split_first()?;
                *data = rest;
                value |= u64::from(byte & 127) << shift;
                if *byte < 128 {
                    return Some(value);
                }
            }
            None
        }
        let mut fields = Vec::new();
        while !data.is_empty() {
            let tag = varint(&mut data)?;
            let size = match tag & 7 {
                0 => {
                    fields.push((tag >> 3, Item::Number(varint(&mut data)?)));
                    continue;
                }
                1 => 8,
                2 => usize::try_from(varint(&mut data)?).ok()?,
                5 => 4,
                _ => return None,
            };
            let (value, rest) = data.split_at_checked(size)?;
            fields.push((tag >> 3, Item::Bytes(value.to_vec())));
            data = rest;
        }
        Some(Fields(fields))
    }

    fn number(&self, field: u64) -> Option<u64> {
        self.0.iter().find_map(|(f, item)| match item {
            Item::Number(n) if *f == field => Some(*n),
            _ => None,
        })
    }

    fn all(&self, field: u64) -> impl Iterator<Item = &[u8]> {
        self.0.iter().filter_map(move |(f, item)| match item {
            Item::Bytes(b) if *f == field => Some(b.as_slice()),
            _ => None,
        })
    }

    fn text(&self, field: u64) -> Option<String> {
        String::from_utf8(self.all(field).next()?.to_vec()).ok()
    }

    fn message(&self, field: u64) -> Option<Fields> {
        Fields::parse(self.all(field).next()?)
    }

    /// Field 1 of every answer, an `int32`: 0 or what went wrong.
    fn code(&self) -> Option<i64> {
        self.number(1).map(|n| i64::from(n as i32))
    }
}

// XXTEA, with the length of the plain text as last word.

const DELTA: u32 = 0x9E37_79B9;

fn words(data: &[u8]) -> Vec<u32> {
    let word = |c: &[u8]| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        u32::from_le_bytes(w)
    };
    data.chunks(4).map(word).collect()
}

fn mix(z: u32, y: u32, sum: u32, position: usize) -> u32 {
    let key = words(p::APP_KEY.as_bytes());
    let k = key[position & 3 ^ (sum >> 2 & 3) as usize];
    ((z >> 5 ^ y << 2).wrapping_add(y >> 3 ^ z << 4)) ^ ((sum ^ y).wrapping_add(k ^ z))
}

fn encrypt(plain: &[u8]) -> Vec<u8> {
    let mut v = words(plain);
    v.push(plain.len() as u32);
    let n = v.len();
    let mut sum = 0u32;
    for _ in 0..6 + 52 / n {
        sum = sum.wrapping_add(DELTA);
        for i in 0..n {
            let (z, y) = (v[(i + n - 1) % n], v[(i + 1) % n]);
            v[i] = v[i].wrapping_add(mix(z, y, sum, i));
        }
    }
    v.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn decrypt(sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < 8 || !sealed.len().is_multiple_of(4) {
        return None;
    }
    let mut v = words(sealed);
    let n = v.len();
    let rounds = 6 + 52 / n as u32;
    for round in (1..=rounds).rev() {
        let sum = DELTA.wrapping_mul(round);
        for i in (0..n).rev() {
            let (z, y) = (v[(i + n - 1) % n], v[(i + 1) % n]);
            v[i] = v[i].wrapping_sub(mix(z, y, sum, i));
        }
    }
    let length = v.pop()? as usize;
    let mut plain: Vec<u8> = v.iter().flat_map(|w| w.to_le_bytes()).collect();
    if length > plain.len() || length + 4 <= plain.len() {
        return None;
    }
    plain.truncate(length);
    Some(plain)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{hex, unhex};
    use crate::http::Response;
    use crate::testing::{Bench, FakeHttp, Shown};

    fn reply(code: u64, result: Message) -> Response {
        let outer = Message::new()
            .number(1, code)
            .bytes(2, Message::new().number(1, 1205).0)
            .bytes(3, result.0);
        Response {
            status: 200,
            body: mime_b64(&encrypt(&outer.0)).into_bytes(),
            ..Response::default()
        }
    }

    /// Result code, a second required number, and the content.
    fn result(code: u64, field: u32, content: Message) -> Message {
        Message::new()
            .number(1, code)
            .number(2, 0)
            .bytes(field, content.0)
    }

    /// Header and body of a request, the latter with its operation in field 2.
    fn parts(r: &Request) -> (Fields, Fields) {
        let raw = unb64(std::str::from_utf8(&r.body).unwrap()).unwrap();
        let outer = Fields::parse(&decrypt(&raw).unwrap()).unwrap();
        (outer.message(2).unwrap(), outer.message(3).unwrap())
    }

    fn asked(http: &FakeHttp) -> Vec<(u64, Fields)> {
        let list = http.sent_to("userapi.guopan.cn");
        list.iter()
            .map(|r| {
                let (_, inner) = parts(r);
                (inner.number(2).unwrap(), inner)
            })
            .collect()
    }

    fn game(uin: u64, name: &str) -> Vec<u8> {
        Message::new().bytes(9, "x").number(2, uin).bytes(3, name).0
    }

    /// A user 77 whose password is "pw", SMS code "1234" and saved key "OLD".
    fn server(games: &[(u64, &str)]) -> FakeHttp {
        let http = FakeHttp::new();
        let listing = games.iter().fold(Message::new(), |m, (uin, name)| {
            m.bytes(1, game(*uin, name))
        });
        let listing = listing.0;
        http.on_call("userapi.guopan.cn", move |r| {
            let (header, inner) = parts(r);
            match inner.number(2).unwrap() {
                15 => {
                    let login = inner.message(17).unwrap();
                    let way = login.number(1).unwrap();
                    let user = Message::new().number(1, 0).bytes(2, "KEY").number(3, 77);
                    let good = match way {
                        101 => true,
                        102 => login.text(4) == Some(md5_hex("SALTpw")),
                        104 => header.text(3).as_deref() == Some("OLD"),
                        _ => login.text(5).as_deref() == Some("1234"),
                    };
                    match (good, way) {
                        (true, 101) => reply(0, result(0, 18, user.bytes(4, "SALT"))),
                        (true, _) => reply(0, result(0, 18, user)),
                        (false, 104) => reply(1002, Message::new()),
                        _ => reply(0, result(1004, 18, Message::new())),
                    }
                }
                13 => reply(0, result(0, 16, Message::new().bytes(1, "name"))),
                37 => reply(0, result(0, 41, Message(listing.clone()))),
                _ => reply(0, result(0, 90, Message::new())),
            }
        });
        http.accept_uni_sauth("u");
        http
    }

    fn saved(key: &str) -> Value {
        json!({"uin": "77", "login_key": key, "selected_uin": "5", "game_uin": "g5"})
    }

    fn typed<'a>(name: &'a str, secret: &'a str) -> [(&'a str, &'a str); 2] {
        [("name", name), ("secret", secret)]
    }

    fn last_form(bench: &Bench) -> (Vec<Field>, String, Option<(&'static str, u32)>) {
        match bench.host.shown().pop() {
            Some(Shown::View(View::Form {
                fields,
                error,
                cooldown,
                ..
            })) => (fields, error.unwrap_or_default(), cooldown),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn xxtea_matches_upstream() {
        let long: Vec<u8> = (0..60).collect();
        for (plain, sealed) in [
            (&b"a"[..], "e470451ffb685e62"),
            (b"hello world, xx", "1bf8f599ae886d1dee0730167c27248d77980793"),
            (&long, "571bd2345d4ec280a6af7a185cb0aa5feaed4f2337311603e9247977900a9c0971d30d5b6ba5d1a339a0d3348dee985080e265c51687d39c27f45d36d17de08b"),
        ] {
            assert_eq!(hex(encrypt(plain)), sealed);
            assert_eq!(decrypt(&unhex(sealed).unwrap()).unwrap(), plain);
        }
        assert!(decrypt(&[1; 12]).is_none());
        assert!(decrypt(&[1; 7]).is_none());
    }

    #[test]
    fn requests_match_upstream() {
        // MD5 of what upstream's client sends for the same input.
        let sent = |run: &dyn Fn(&mut Client)| {
            let http = FakeHttp::new();
            let bench = Bench::new(&http);
            let cx = bench.cx();
            let mut client = Client::new(&cx);
            client.device_id = "d".repeat(32);
            run(&mut client);
            md5_hex(&http.requests()[0].body)
        };
        let phone = "13800000000";
        assert_eq!(
            sent(&|c| assert!(c.send_code(phone).is_err())),
            "f99c516245be73e9ee54d89b68cffb76"
        );
        assert_eq!(
            sent(&|c| assert!(c.password_login("player", "pw").is_err())),
            "30a2af0d48ef7e78053608372af5c39f"
        );
        assert_eq!(
            sent(&|c| assert!(c.code_login(phone, "1234").is_err())),
            "ae3984b467db30e9ae476f56ecb0216d"
        );
        assert_eq!(
            sent(&|c| {
                c.login_key = "LK".into();
                assert!(c.login(104, "", None, REFRESH).is_err());
            }),
            "9ca079b83a174868f963549d65b1fa5a"
        );
        let account = GameAccount {
            uin: 5,
            game_uin: "g5".into(),
            raw: vec![0x10, 5],
        };
        assert_eq!(
            sent(&|c| {
                (c.uin, c.login_key, c.username) = (77, "LK".into(), "name".into());
                assert!(c.select(&account).is_err());
            }),
            "a7c8c8fd985b27331746f03e36252347"
        );
    }

    #[test]
    fn password_and_one_game_account_to_packet() {
        let http = server(&[(5, "g5")]);
        let bench = Bench::new(&http);
        bench.host.reply("submit", &typed(" player ", "pw"));
        let kept = Guopan.login(&bench.cx()).unwrap();
        assert_eq!(kept, saved("KEY"));
        let asked = asked(&http);
        let operations: Vec<u64> = asked.iter().map(|(op, _)| *op).collect();
        assert_eq!(operations, [15, 15, 13, 37, 43]);
        let chosen = asked[4].1.message(46).unwrap();
        assert_eq!(chosen.all(2).next(), Some(game(5, "g5").as_slice()));

        let mut kept = saved("OLD");
        let packet = Guopan.packet(&bench.cx(), &mut kept).unwrap();
        assert_eq!(kept, saved("KEY"));
        assert_eq!(packet.get("user_id"), Some("g5"));
        assert_eq!(packet.get("token"), Some(b64("KEY").as_str()));
        assert_eq!(packet.get("gvn"), Some("1.5.200"));
    }

    #[test]
    fn sms_and_several_game_accounts() {
        let http = server(&[(5, "g5"), (6, "g6")]);
        let bench = Bench::new(&http);
        bench.host.reply("sms", &[("name", "138")]);
        bench.host.reply("send_code", &typed("138", ""));
        bench.host.reply("submit", &typed("138", "0000"));
        bench.host.reply("submit", &typed("138", "1234"));
        bench.host.reply("choose", &[("id", "g6")]);
        let kept = Guopan.login(&bench.cx()).unwrap();
        assert_eq!(kept["game_uin"], "g6");
        assert_eq!(kept["selected_uin"], "6");
        let shown = bench.host.shown();
        let Shown::View(View::Form {
            fields,
            error,
            cooldown,
            ..
        }) = &shown[3]
        else {
            panic!()
        };
        assert_eq!(
            (fields[0].value.as_str(), fields[1].value.as_str()),
            ("138", "")
        );
        assert!(error.as_ref().unwrap().contains("1004"));
        assert_eq!(*cooldown, Some(("send_code", 120)));
    }

    #[test]
    fn mistakes_show_the_form_again() {
        let http = server(&[]);
        let bench = Bench::new(&http);
        let cx = bench.cx();
        for (name, secret, expected) in [
            ("player", "", "请输入账号和密码"),
            ("player", "bad", "登录没有成功，请检查账号和密码（1004）"),
            ("player", "pw", "这个果盘账号里没有可用的游戏账号"),
        ] {
            bench.host.reply("submit", &typed(name, secret));
            assert_eq!(Guopan.login(&cx), Err(Error::Cancelled));
            let (fields, error, cooldown) = last_form(&bench);
            assert_eq!((error.as_str(), cooldown), (expected, None));
            assert_eq!(
                (fields[0].value.as_str(), fields[1].value.as_str()),
                ("player", "")
            );
        }
        let leaving = Error::Refused {
            step: PASSWORD,
            code: 1035,
        };
        assert!(explain(&leaving).contains("注销"));
    }

    #[test]
    fn the_terms_can_be_read_without_losing_the_name() {
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        bench.host.reply("terms", &typed("player", ""));
        bench.host.reply("back", &[]);
        assert_eq!(Guopan.login(&bench.cx()), Err(Error::Cancelled));
        assert!(matches!(&bench.host.shown()[1], Shown::Browse(p) if p.url == TERMS));
        assert_eq!(last_form(&bench).0[0].value, "player");
    }

    #[test]
    fn when_a_new_login_is_needed() {
        let run =
            |http: &FakeHttp, mut kept: Value| Guopan.packet(&Bench::new(http).cx(), &mut kept);
        let http = server(&[(5, "g5")]);
        assert_eq!(run(&http, saved("REVOKED")), Err(Error::Expired));
        assert_eq!(run(&http, Value::Null), Err(Error::Expired));
        let mut other = saved("OLD");
        other["uin"] = "78".into();
        assert_eq!(run(&http, other), Err(Error::Expired));
        assert_eq!(
            run(&server(&[(6, "g6")]), saved("OLD")),
            Err(Error::Expired)
        );
        let result = run(&FakeHttp::new(), saved("OLD"));
        assert!(matches!(result, Err(Error::Network { .. })));
        http.on("userapi.guopan.cn", 502, "");
        let refused = Error::Refused {
            step: REFRESH,
            code: 502,
        };
        assert_eq!(run(&http, saved("OLD")), Err(refused));
    }

    #[test]
    fn broken_answers_are_refused() {
        assert!(Fields::parse(&[0x08]).is_none());
        assert!(Fields::parse(&[0x12, 5, 1]).is_none());
        assert!(Fields::parse(&[0x0b]).is_none());
        let negative = Message::new().number(1, u64::MAX);
        assert_eq!(Fields::parse(&negative.0).unwrap().code(), Some(-1));
    }
}
