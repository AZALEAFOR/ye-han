//! OPPO's game service (`oppoGameSdk/`): a ticket for the game and the player's
//! accounts (小号) in it. Answers are protobuf; only the fields used here are read.

use std::cell::Cell;

use super::header;
use crate::codec::{form, md5_hex, quote};
use crate::http::Request;
use crate::params::oppo::PACKAGE_NAME;
use crate::{Cx, Error, Result};

const BASE: &str = "https://isdk.heytapmobi.com";
pub const SDK_VERSION: &str = "6070105";
const OAK: &str = "a78b923440df20ce";
const SALT: &str = "a31cfccd172003e00f5ac59c95387a3b";
/// Part of the text that is signed, in every copy of the SDK. Not used as a key.
const STORE: &str = "STORENEWMIICeAIBADANBgkqhkiG9w0BAQEFAASCAmIwggJeAgEAAoGBANYFY/UJGSzhIhpx6YM5KJ9yRHc7YeURxzb9tDvJvMfENHlnP3DtVkOIjERbpsSd76fjtZnMWY60TpGLGyrNkvuV40L15JQhHAo9yURpPQoI0eg3SLFmTEI/MUiPRCwfwYf2deqKKlsmMSysYYHX9JiGzQuWiYZaawxprSuiqDGvAgMBAAECgYEAtQ0QV00gGABISljNMy5aeDBBTSBWG2OjxJhxLRbndZM81OsMFysgC7dq+bUS6ke1YrDWgsoFhRxxTtx/2gDYciGp/c/h0Td5pGw7T9W6zo2xWI5oh1WyTnn0Xj17O9CmOk4fFDpJ6bapL+fyDy7gkEUChJ9+p66WSAlsfUhJ2TECQQD5sFWMGE2IiEuz4fIPaDrNSTHeFQQr/ZpZ7VzB2tcG7GyZRx5YORbZmX1jR7l3H4F98MgqCGs88w6FKnCpxDK3AkEA225CphAcfyiH0ShlZxEXBgIYt3V8nQuc/g2KJtiV6eeFkxmOMHbVTPGkARvt5VoPYEjwPTg43oqTDJVtlWagyQJBAOvEeJLno9aHNExvznyD4/pR4hec6qqLNgMyIYMfHCl6d3UodVvC1HO1/nMPl+4GvuRnxuoBtxj/PTe7AlUbYPMCQQDOkf4sVv58tqslO+I6JNyHy3F5RCELtuMUR6rG5x46FLqqwGQbO8ORq+m5IZHTV/Uhr4h6GXNwDQRh1EpVW0gBAkAp/v3tPI1riz6UuG0I6uf5er26yl5evPyPrjrD299L4Qy/1EIunayC7JYcSGlR01+EDYYgwUkec+QgrRC/NstV";

pub struct GameSdk<'a> {
    cx: &'a Cx<'a>,
    vaid: &'a str,
    /// Numbers the requests.
    rsq: Cell<i64>,
}

pub struct UserLogin {
    code: String,
    pub ticket: String,
    pub age: i32,
}

impl UserLogin {
    pub fn check(&self) -> Result<()> {
        check("oppo.ticket", &self.code)?;
        if self.ticket.is_empty() {
            return Err(Error::Unexpected {
                step: "oppo.ticket",
            });
        }
        Ok(())
    }
}

/// One of the player's accounts in the game, with the role last played.
pub struct Account {
    pub id: String,
    pub name: String,
    pub realm: String,
    pub role: String,
}

impl<'a> GameSdk<'a> {
    pub fn new(cx: &'a Cx, vaid: &'a str) -> Self {
        let rsq = Cell::new(cx.now() % 100_000);
        GameSdk { cx, vaid, rsq }
    }

    /// The answer may still be a refusal: see `UserLogin::check`.
    pub fn user_login(&self, token: &str) -> Result<UserLogin> {
        const STEP: &str = "oppo.ticket";
        let query = [("adId", ""), ("pkgName", PACKAGE_NAME), ("token", token)];
        let raw = self.get(STEP, "/gamesdk/v2/user/login", &query)?;
        let read = || {
            let m = Message::read(&raw)?;
            let user = m.messages(11)?;
            Some(UserLogin {
                code: m.text(1),
                ticket: m.text(15).trim().to_owned(),
                age: user.last().map_or(0, |u| u.number(18) as i32),
            })
        };
        read().ok_or(Error::Unexpected { step: STEP })
    }

    pub fn accounts(&self, token: &str) -> Result<Vec<Account>> {
        const STEP: &str = "oppo.accounts";
        let query = [("pkgName", PACKAGE_NAME), ("token", token)];
        let raw = self.get(STEP, "/gamesdk/v2/user/account-latest-role", &query)?;
        let bad = Error::Unexpected { step: STEP };
        let m = Message::read(&raw).ok_or(bad.clone())?;
        check(STEP, &m.text(1))?;
        let list = m.messages(11).ok_or(bad.clone())?;
        let accounts: Vec<Account> = list
            .iter()
            .map(|a| Account {
                id: a.text(12).trim().to_owned(),
                name: a.text(19).trim().to_owned(),
                realm: a.text(14).trim().to_owned(),
                role: a.text(16).trim().to_owned(),
            })
            .collect();
        if accounts.is_empty() || accounts.iter().any(|a| a.id.is_empty()) {
            return Err(bad);
        }
        Ok(accounts)
    }

    fn get(&self, step: &'static str, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>> {
        self.rsq.set(self.rsq.get() + 1);
        let query = form(query);
        let url = format!("{BASE}{path}?{query}");
        let device = quote(&format!(
            "Xiaomi/M2102K1AC/32/12/unknown/{SDK_VERSION}/unknown/{SDK_VERSION}"
        ));
        let agent = quote(&format!(
            "Xiaomi/M2102K1AC/32/12/unknown/{SDK_VERSION}/2401/{SDK_VERSION}"
        ));
        let now = (self.cx.now_ms)().to_string();
        let id = format!("///{}", self.vaid);
        let sign = sign(&device, &now, &id, path, &query);
        let rsq = self.rsq.get().to_string();
        let headers = [
            ("Accept", "application/x-protostuff; charset=UTF-8"),
            ("User-Agent", &agent),
            ("t", &now),
            ("id", &id),
            ("udid", &self.cx.device.udid),
            ("oaid", ""),
            ("vaid", self.vaid),
            ("MkMixId", ""),
            ("ocs", &device),
            ("ch", "2401"),
            ("oak", OAK),
            ("locale", "-;cn"),
            ("rom", "unknown"),
            ("pid", "1001"),
            ("country", "CN"),
            ("sdkversion", SDK_VERSION),
            ("sdkType", "0"),
            ("net", "wifi"),
            ("sign", &sign),
            ("appversion", "2.0.15"),
            ("appid", "OPPO#1001#CN"),
            ("ouidStatus", "false"),
            ("clientTime", &now),
            ("ct", &now),
            ("h", "900"),
            ("w", "1600"),
            ("rsq", &rsq),
            ("extOriginalUrl", &url),
        ];
        let request = headers.iter().fold(Request::get(&url), |r, (name, value)| {
            header(r, name, value)
        });
        let answer = self.cx.http.send(&request).map_err(|e| e.at(step))?;
        if !answer.ok() {
            return Err(Error::Network {
                step,
                code: answer.status.into(),
            });
        }
        Ok(answer.body)
    }
}

/// An empty code is fine, too.
fn check(step: &'static str, code: &str) -> Result<()> {
    match code {
        "" | "200" => Ok(()),
        other => Err(Error::Refused {
            step,
            code: other.parse().unwrap_or(-1),
        }),
    }
}

/// `sign2.build_sign`; everything in it is ASCII.
fn sign(ocs: &str, now: &str, id: &str, path: &str, query: &str) -> String {
    let text = [OAK, SALT, ocs, now, id, path, query].concat();
    md5_hex(format!("{text}{}{STORE}", text.len()))
}

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// A protobuf message, as far as this service needs it.
struct Message<'a>(Vec<(u64, Field<'a>)>);

impl<'a> Message<'a> {
    fn read(mut raw: &'a [u8]) -> Option<Self> {
        let mut fields = Vec::new();
        while !raw.is_empty() {
            let key = varint(&mut raw)?;
            match key & 7 {
                0 => fields.push((key >> 3, Field::Number(varint(&mut raw)?))),
                1 => raw = raw.get(8..)?,
                2 => {
                    let length = usize::try_from(varint(&mut raw)?).ok()?;
                    fields.push((key >> 3, Field::Bytes(raw.get(..length)?)));
                    raw = &raw[length..];
                }
                5 => raw = raw.get(4..)?,
                _ => return None,
            }
        }
        Some(Message(fields))
    }

    fn all(&self, number: u64) -> impl DoubleEndedIterator<Item = &Field<'a>> {
        let fields = self.0.iter().filter(move |(n, _)| *n == number);
        fields.map(|(_, f)| f)
    }

    fn text(&self, number: u64) -> String {
        match self.all(number).next_back() {
            Some(Field::Bytes(b)) => String::from_utf8_lossy(b).into_owned(),
            _ => String::new(),
        }
    }

    fn number(&self, number: u64) -> u64 {
        match self.all(number).next_back() {
            Some(Field::Number(n)) => *n,
            _ => 0,
        }
    }

    fn messages(&self, number: u64) -> Option<Vec<Message<'a>>> {
        self.all(number)
            .map(|f| match f {
                Field::Bytes(b) => Message::read(b),
                Field::Number(_) => None,
            })
            .collect()
    }
}

fn varint(raw: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..70).step_by(7) {
        let (&byte, rest) = raw.split_first()?;
        *raw = rest;
        value |= u64::from(byte & 0x7f).checked_shl(shift).unwrap_or(0);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_messages_are_refused() {
        let ok = Message::read(b"\x0a\x01x\x09........\x0d....\x90\x01\x96\x01").unwrap();
        assert_eq!((ok.text(1).as_str(), ok.number(18)), ("x", 150));
        for bad in [&b"\x0a\x05x"[..], b"\x0a", b"\x0b", b"\x09...", b"\x08\xff"] {
            assert!(Message::read(bad).is_none(), "{bad:?}");
        }
        assert!(Message::read(&[[0x08].as_slice(), &[0xff; 12]].concat()).is_none());
        let huge = b"\x0a\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01";
        assert!(Message::read(huge).is_none());
    }
}
