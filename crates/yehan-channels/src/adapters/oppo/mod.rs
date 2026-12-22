//! OPPO (`oppo`). The account page of OPPO's phone system hands over a set of tokens;
//! one of them (the "secondary token") buys a game ticket at any time and is renewed
//! with the others when it stops working. A player can have several accounts (小号).
//! Upstream: `oppoChannelHandler.py`, `oppoLogin/`, `oppoOpenAccount/`, `oppoGameSdk/`.

mod bridge;
mod game_sdk;
mod open_account;

#[cfg(test)]
mod tests;

use serde_json::{json, Value};

use crate::codec::{b64, md5_hex, py_json, py_str};
use crate::host::{choose, Choice, View};
use crate::http::Request;
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};
use game_sdk::{Account, GameSdk, UserLogin, SDK_VERSION};
use open_account::{take_object, Phone, PKG_HOST};

const CHANNEL: &str = "oppo";

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Oppo))
}

struct Oppo;

impl Adapter for Oppo {
    fn login(&self, cx: &Cx) -> Result<Value> {
        let mut phone = phone(cx, "");
        let mut login = bridge::sign_in(cx, &phone)?;
        cx.host.show(View::Busy("正在完成登录".into()));
        phone.device_id = text(&login, "deviceId");
        let tokens = take_object(&mut login, "accountToken");
        let id_token = needed(&tokens, "idToken")?;
        let mut saved = json!({
            "accessToken": needed(&tokens, "accessToken")?,
            "refreshToken": needed(&tokens, "refreshToken")?,
            "ssoid": needed(&login, "ssoid")?,
            "primaryToken": needed(&login, "primaryToken")?,
            "refreshTicket": needed(&login, "refreshTicket")?,
            "secondaryTokenMap": take_object(&mut login, "secondaryTokenMap"),
            "deviceId": phone.device_id,
            "vaid": vaid(cx),
        });
        let data = phone.authorize(cx, &id_token)?;
        keep_device_id(&mut saved, &data);
        Ok(saved)
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let vaid = saved.get("vaid").and_then(Value::as_str);
        let vaid = vaid.ok_or(Error::Expired)?.to_owned();
        let sdk = GameSdk::new(cx, &vaid);
        let (token, login) = ticket(cx, &sdk, saved)?;
        let account = pick(cx, sdk.accounts(&token)?, saved)?;

        let s = Session {
            login_channel: CHANNEL,
            app_channel: CHANNEL,
            uid: &account,
            session: &login.ticket,
            sdk_version: SDK_VERSION,
        };
        let custom = json!({
            "get_access_token": "1",
            "extra_data": py_json(&json!({"adv_channel": "0", "adid": "0"})),
            "realname": py_json(&json!({"realname_type": 0, "age": login.age})),
        });
        let body = sauth::body(cx, &s, custom);
        let game = sauth::exchange(cx, &body, true)?;
        // Only the order of these counts, the body has the values.
        let front = json!({
            "extra_data": "",
            "get_access_token": "1",
            "sdk_udid": cx.device.udid,
            "realname": "",
        });
        let extra = sauth::extra(&sauth::merged(front, &body), &game, Value::Null);
        let token = b64(&login.ticket);
        Ok(sauth::packet(
            cx,
            &s,
            &account,
            &token,
            SDK_VERSION,
            extra,
            sauth::DEFAULT_VERSION,
        ))
    }
}

/// `_login_gamesdk`: with the token at hand, or once more after renewing it.
fn ticket(cx: &Cx, sdk: &GameSdk, saved: &mut Value) -> Result<(String, UserLogin)> {
    let old = secondary_token(saved);
    if let Some(token) = &old {
        let login = sdk.user_login(token)?;
        if login.check().is_ok() {
            return Ok((token.clone(), login));
        }
    }
    let device_id = saved.get("deviceId").and_then(Value::as_str);
    let phone = phone(cx, device_id.unwrap_or(""));
    let mut data = phone.refresh(cx, saved)?;
    keep_device_id(saved, &data);
    for (package, token) in take_object(&mut data, "secondaryTokenMap") {
        if !token.is_null() {
            saved["secondaryTokenMap"][package] = token;
        }
    }
    let token = secondary_token(saved).ok_or(Error::Expired)?;
    let login = sdk.user_login(&token)?;
    match login.check() {
        // Nothing new came and the old one is refused: no use in trying again later.
        Err(Error::Refused { .. }) if old.as_ref() == Some(&token) => Err(Error::Expired),
        Err(e) => Err(e),
        Ok(()) => Ok((token, login)),
    }
}

/// `_pick_secondary_token`: the one for the phone's service app, or the only one.
fn secondary_token(saved: &Value) -> Option<String> {
    let map = saved.get("secondaryTokenMap")?.as_object()?;
    let own = text(map, PKG_HOST);
    if !own.is_empty() {
        return Some(own);
    }
    let only = map.keys().next().filter(|_| map.len() == 1)?;
    Some(text(map, only)).filter(|t| !t.is_empty())
}

/// The remembered account, else the only one, else the player's choice.
fn pick(cx: &Cx, accounts: Vec<Account>, saved: &mut Value) -> Result<String> {
    if let Some(id) = saved.get("accountId").and_then(Value::as_str) {
        if accounts.iter().any(|a| a.id == id) {
            return Ok(id.to_owned());
        }
    }
    let several = accounts.len() > 1;
    let mut unnamed = 0;
    let options = accounts.into_iter().map(|a| {
        let label = if a.name.starts_with("GU") {
            unnamed += 1;
            format!("默认账号{unnamed}")
        } else if a.name.is_empty() {
            a.id.clone()
        } else {
            a.name
        };
        let role = [a.realm, a.role];
        let role: Vec<String> = role.into_iter().filter(|t| !t.is_empty()).collect();
        Choice {
            label,
            detail: role.join(" "),
            id: a.id,
        }
    });
    let note = "以后会一直使用选中的账号。";
    let id = choose(cx.host, "选择账号", note, options.collect())?;
    if several {
        saved["accountId"] = id.clone().into();
    }
    Ok(id)
}

/// Both services get some headers without a value. WinHTTP fails with error 12150 on an
/// empty one; a blank arrives as the same thing.
fn header(request: Request, name: &str, value: &str) -> Request {
    request.header(name, if value.is_empty() { " " } else { value })
}

fn keep_device_id(saved: &mut Value, data: &Obj) {
    let new = text(data, "deviceId");
    if !new.is_empty() && saved["deviceId"].as_str().unwrap_or("").is_empty() {
        saved["deviceId"] = new.into();
    }
}

fn text(o: &Obj, key: &str) -> String {
    match o.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(v) => py_str(v).trim().to_owned(),
    }
}

fn needed(o: &Obj, key: &str) -> Result<String> {
    let value = text(o, key);
    let step = "oppo.login";
    (!value.is_empty())
        .then_some(value)
        .ok_or(Error::Unexpected { step })
}

/// Upstream makes up a UUID once and keeps it; here it follows from the account's
/// device, so that a new login still comes from the same phone.
fn uuid32(cx: &Cx) -> String {
    let h = md5_hex(format!("oppo.guid_uuid:{}", cx.device.udid));
    format!("{}4{}a{}", &h[..12], &h[13..16], &h[17..])
}

fn phone(cx: &Cx, device_id: &str) -> Phone {
    Phone {
        guid: format!("{PKG_HOST}{}", uuid32(cx)),
        device_id: device_id.to_owned(),
    }
}

/// `_generate_oppo_vaid`: the hour it was made (yyMMddHH, Chinese time) and the UUID.
fn vaid(cx: &Cx) -> String {
    let hours = cx.now() / 3600 + 8;
    // Howard Hinnant's civil_from_days.
    let z = hours / 24 + 719_468;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (yoe + i64::from(month <= 2)) % 100;
    format!("{year:02}{month:02}{day:02}{:02}{}", hours % 24, uuid32(cx))
}
