//! vivo (`nearme_vivo`). The account page leaves cookies; with them the game service
//! lists the player's accounts (小号) and hands out a fresh token for one of them.
//! Upstream: `vivoChannelHandler_windows.py`, `vivoLogin/vivoChannel_windows.py`.

use serde_json::{json, Value};
use url::Url;

use crate::codec::{b64, py_json, py_str};
use crate::cookies::Jar;
use crate::host::{choose, Choice, Event, Page, MAIN};
use crate::http::Request;
use crate::params::vivo::PACKAGE_NAME;
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const CHANNEL: &str = "nearme_vivo";
const SDK_VERSION: &str = "4.7.2.0";
const START: &str = "https://passport.vivo.com.cn/#/login?client_id=67&redirect_uri=https%3A%2F%2Fjoint.vivo.com.cn%2Fgame-subaccount-login%3Ffrom%3Dlogin";
const GET: &str = "https://joint.vivo.com.cn/h5/union/get";
const USE: &str = "https://joint.vivo.com.cn/h5/union/use";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/105.0.0.0 Safari/537.36 Edg/105.0.1343.27";

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Vivo))
}

struct Vivo;

impl Adapter for Vivo {
    fn login(&self, cx: &Cx) -> Result<Value> {
        cx.host.browse(Page::new(START));
        loop {
            match cx.host.next(None)? {
                Some(Event::Url { page: MAIN, url }) if signed_in(&url) => break,
                _ => {}
            }
        }
        let mut jar = Jar::default();
        for url in [GET, USE] {
            for cookie in cx.host.cookies(url)? {
                jar.put(cookie);
            }
        }
        let accounts = accounts(cx, &mut jar)?;
        let account = pick(cx, accounts, None)?;
        Ok(json!({"cookies": jar, "account": account}))
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let jar = saved.get("cookies").cloned().unwrap_or_default();
        let mut jar: Jar = serde_json::from_value(jar).map_err(|_| Error::Expired)?;
        if jar.header(GET, cx.now()).is_none() {
            return Err(Error::Expired);
        }
        let accounts = accounts(cx, &mut jar);
        saved["cookies"] = json!(jar);
        let accounts = accounts.map_err(|e| match e {
            Error::Refused { .. } => Error::Expired,
            other => other,
        })?;
        let account = pick(cx, accounts, saved["account"].as_str())?;
        saved["account"] = account.clone().into();
        let token = open_token(cx, &mut jar, &account);
        saved["cookies"] = json!(jar);
        let token = token?;

        let s = Session {
            login_channel: CHANNEL,
            app_channel: CHANNEL,
            uid: &account,
            session: &token,
            sdk_version: SDK_VERSION,
        };
        let realname = py_json(&json!({"realname_type": 0, "age": 22}));
        let body = sauth::body(cx, &s, json!({"realname": realname}));
        let game = sauth::exchange(cx, &body, true)?;
        let front = json!({
            "extra_data": null,
            "get_access_token": "1",
            "sdk_udid": cx.device.udid,
            "realname": realname,
        });
        let extra = sauth::extra(
            &sauth::merged(front, &body),
            &game,
            json!({"realname": realname}),
        );
        Ok(sauth::packet(
            cx,
            &s,
            &account,
            &b64(&token),
            SDK_VERSION,
            extra,
            sauth::DEFAULT_VERSION,
        ))
    }
}

/// The page the player comes back to, with exactly one `openid`.
fn signed_in(url: &str) -> bool {
    let Ok(at) = Url::parse(url) else {
        return false;
    };
    let ids = at
        .query_pairs()
        .filter(|(k, v)| k == "openid" && !v.is_empty());
    at.scheme() == "https"
        && at.host_str() == Some("joint.vivo.com.cn")
        && at.port().is_none()
        && at.path() == "/game-subaccount-login"
        && ids.count() == 1
}

/// Sends a request with the cookies and returns `data`. `Refused` when the service says
/// no in any way, e.g. by sending us to the login page.
fn call(cx: &Cx, step: &'static str, jar: &mut Jar, request: Request) -> Result<Value> {
    let mut request = request.header("User-Agent", USER_AGENT).no_redirects();
    if let Some(cookies) = jar.header(&request.url, cx.now()) {
        request = request.header("Cookie", cookies);
    }
    let answer = cx.http.send(&request).map_err(|e| e.at(step))?;
    jar.absorb(&request.url, &answer, cx.now());
    let json = answer.json().ok().filter(Value::is_object);
    let Some(mut json) = json else {
        return Err(match answer.status {
            200 => Error::Unexpected { step },
            300..=499 => Error::Refused {
                step,
                code: answer.status.into(),
            },
            status => Error::Network {
                step,
                code: status.into(),
            },
        });
    };
    match json["code"].as_i64() {
        Some(0) => Ok(json["data"].take()),
        code => Err(Error::Refused {
            step,
            code: code.unwrap_or(-1),
        }),
    }
}

fn accounts(cx: &Cx, jar: &mut Jar) -> Result<Vec<Choice>> {
    const STEP: &str = "vivo.accounts";
    let url = format!("{GET}?gamePackage={PACKAGE_NAME}");
    let data = call(cx, STEP, jar, Request::get(&url))?;
    let text = |o: &Obj, key: &str| match o.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(v) => py_str(v),
    };
    let nobody = data
        .as_object()
        .is_none_or(|d| text(d, "openId").is_empty());
    if nobody {
        return Err(Error::Refused {
            step: STEP,
            code: 0,
        });
    }
    let list = data["subAccounts"].as_array().into_iter().flatten();
    let accounts: Vec<Choice> = list
        .filter_map(Value::as_object)
        .map(|a| Choice {
            id: text(a, "subOpenId"),
            label: Some(text(a, "nickName"))
                .filter(|n| !n.is_empty())
                .unwrap_or("默认帐号".into()),
            detail: text(a, "subRole"),
        })
        .collect();
    if accounts.is_empty() || accounts.iter().any(|a| a.id.is_empty()) {
        return Err(Error::Unexpected { step: STEP });
    }
    Ok(accounts)
}

/// The remembered account, else the only one, else the player's choice.
fn pick(cx: &Cx, accounts: Vec<Choice>, known: Option<&str>) -> Result<String> {
    if let Some(account) = accounts.iter().find(|a| Some(a.id.as_str()) == known) {
        return Ok(account.id.clone());
    }
    let note = "以后会一直使用选中的小号。";
    choose(cx.host, "选择小号", note, accounts)
}

fn open_token(cx: &Cx, jar: &mut Jar, account: &str) -> Result<String> {
    const STEP: &str = "vivo.token";
    let request = Request::post(USE).form(&[
        ("noLoading", "True"),
        ("subOpenId", account),
        ("gamePackage", PACKAGE_NAME),
    ]);
    let data = call(cx, STEP, jar, request)?;
    let token = data.as_str().filter(|t| !t.is_empty());
    token
        .map(str::to_owned)
        .ok_or(Error::Unexpected { step: STEP })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::unb64;
    use crate::cookies::Cookie;
    use crate::http::Response;
    use crate::testing::{Bench, FakeHttp, Shown, NOW_MS};

    const BACK: &str = "https://joint.vivo.com.cn/game-subaccount-login?from=login&openid=O1";
    const TWO: &str = r#"{"code":0,"data":{"openId":"O1","subAccounts":[{"subOpenId":"S1","nickName":"甲"},{"subOpenId":"S2","subRole":"园丁"}]}}"#;

    fn cookie(name: &str, value: &str) -> Cookie {
        Cookie {
            name: name.into(),
            value: value.into(),
            domain: "vivo.com.cn".into(),
            host_only: false,
            path: "/".into(),
            secure: true,
            expires: Some(NOW_MS / 1000 + 60),
        }
    }

    fn url(u: &str) -> Event {
        Event::Url {
            page: MAIN,
            url: u.into(),
        }
    }

    fn saved() -> Value {
        json!({"cookies": [cookie("sid", "1")], "account": "S2"})
    }

    #[test]
    fn page_to_packet() {
        let http = FakeHttp::new();
        http.on_call("/h5/union/get", |_| Response {
            status: 200,
            headers: vec![(
                "Set-Cookie".into(),
                "sid=2; Domain=.vivo.com.cn; Path=/; Secure".into(),
            )],
            body: TWO.into(),
        });
        http.on("/h5/union/use", 200, r#"{"code":0,"data":"TO+KEN"}"#);
        http.accept_uni_sauth("u");
        let bench = Bench::new(&http);
        let cx = bench.cx();
        bench.host.cookies.lock().unwrap().push(cookie("sid", "1"));
        bench.host.push(url(
            "https://joint.vivo.com.cn/game-subaccount-login?from=login",
        ));
        bench.host.push(url(BACK));
        bench.host.reply("choose", &[("id", "S2")]);
        let mut saved = Vivo.login(&cx).unwrap();
        assert_eq!(saved["account"], "S2");
        let Some(Shown::View(crate::host::View::Choose { options, .. })) = bench.host.shown().pop()
        else {
            panic!()
        };
        assert_eq!(options[0].label, "甲");
        assert_eq!(options[1].label, "默认帐号");

        let packet = Vivo.packet(&cx, &mut saved).unwrap();
        assert_eq!(packet.get("user_id"), Some("S2"));
        assert_eq!(packet.get("token"), Some(b64("TO+KEN").as_str()));
        assert_eq!(packet.get("login_channel"), Some("nearme_vivo"));
        let get = http.sent_to("/h5/union/get");
        assert_eq!(
            get[0].url,
            "https://joint.vivo.com.cn/h5/union/get?gamePackage=com.netease.dwrg5.vivo"
        );
        assert_eq!(get[0].header_value("Cookie"), Some("sid=1"));
        assert_eq!(get[1].header_value("Cookie"), Some("sid=2"));
        let used = &http.sent_to("/h5/union/use")[0];
        // urllib.parse.urlencode of the dictionary in loginSubAccount
        assert_eq!(
            used.body,
            b"noLoading=True&subOpenId=S2&gamePackage=com.netease.dwrg5.vivo"
        );
        assert_eq!(used.header_value("Cookie"), Some("sid=2"));
        assert_eq!(saved["cookies"][0]["value"], "2");

        let extra: Value = serde_json::from_str(packet.get("extra_unisdk_data").unwrap()).unwrap();
        let line = unb64(extra["SAUTH_STR"].as_str().unwrap()).unwrap();
        let line = String::from_utf8(line).unwrap();
        assert!(line.starts_with(
            r#"extra_data=None&get_access_token=1&sdk_udid=0123456789abcdef&realname={"realname_type": 0, "age": 22}&gameid=h55&"#
        ));
        assert!(line.ends_with("&username=u"));
        assert_eq!(extra["realname"], r#"{"realname_type": 0, "age": 22}"#);
    }

    #[test]
    fn only_the_real_return_address_counts() {
        assert!(signed_in(BACK));
        for forged in [
            "http://joint.vivo.com.cn/game-subaccount-login?openid=1",
            "https://joint.vivo.com.cn.evil.example/game-subaccount-login?openid=1",
            "https://joint.vivo.com.cn:8443/game-subaccount-login?openid=1",
            "https://joint.vivo.com.cn/other?openid=1",
            "https://joint.vivo.com.cn/game-subaccount-login?openid=",
            "https://joint.vivo.com.cn/game-subaccount-login?openid=1&openid=2",
            "https://evil.example/#https://joint.vivo.com.cn/game-subaccount-login?openid=1",
        ] {
            assert!(!signed_in(forged), "{forged}");
        }
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        assert_eq!(Vivo.login(&bench.cx()), Err(Error::Cancelled));
        assert!(http.requests().is_empty());
    }

    #[test]
    fn only_a_refusal_asks_for_a_new_login() {
        let http = FakeHttp::new();
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let network = |r| matches!(r, Err(Error::Network { .. }));
        assert!(network(Vivo.packet(&cx, &mut saved())));
        http.on("/h5/union/get", 502, "<html>");
        assert!(network(Vivo.packet(&cx, &mut saved())));
        for (status, body) in [
            (200, r#"{"code":20002}"#),
            (200, r#"{"code":0,"data":null}"#),
            (302, ""),
        ] {
            http.on("/h5/union/get", status, body);
            assert_eq!(Vivo.packet(&cx, &mut saved()), Err(Error::Expired));
        }
        let mut old = saved();
        old["cookies"][0]["expires"] = 1.into();
        assert_eq!(Vivo.packet(&cx, &mut old), Err(Error::Expired));
        assert_eq!(Vivo.packet(&cx, &mut Value::Null), Err(Error::Expired));

        http.on("/h5/union/get", 200, TWO);
        http.on("/h5/union/use", 200, r#"{"code":5,"msg":"x"}"#);
        let step = "vivo.token";
        assert_eq!(
            Vivo.packet(&cx, &mut saved()),
            Err(Error::Refused { step, code: 5 })
        );
    }
}
