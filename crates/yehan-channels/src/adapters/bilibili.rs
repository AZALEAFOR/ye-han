//! 哔哩哔哩 (`bilibili_sdk`). Either the game login page, watched by a script that passes
//! on the page's own login answer, or a code to scan. Both give an access key that can be
//! renewed without the player.
//! Upstream: `bilibiliChannelHandler.py`, `bilibiliLogin/`.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use super::wechat::{ask, filled, int, zero};
use crate::codec::{b64, md5_hex, py_json};
use crate::host::{Event, Page, Qr, View};
use crate::http::Request;
use crate::params::bilibili::{APP_KEY, BILI_GAME_ID, SDK_VER};
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Obj, Packet, Result};

const CHANNEL: &str = "bilibili_sdk";
const API: &str = "https://wpg-api.biligame.com/api/pcg";
const PREFIX: &str = "__BILI_LOGIN__::";
/// Seconds a code can be scanned, and between two questions about it.
const QR_LIFETIME: i64 = 180;
const QR_PAUSE: u64 = 2;

/// Reports the answer of a successful login. The page also asks for an agreement
/// configuration that only exists inside the phone app; the script answers that itself.
const SCRIPT: &str = r#"(function() {
  var AGREEMENT = JSON.stringify({
    request_id: "mock", timestamp: Date.now(), code: 0, message: "\u54CD\u5E94\u6210\u529F",
    data: { cooperation_mode: 0, agreement_switch: "OFF", privacy_tips_switch: "ON" },
    success: true
  });
  var proto = XMLHttpRequest.prototype;
  var open = proto.open, send = proto.send, setHeader = proto.setRequestHeader;
  proto.open = function(method, url) {
    this.__bili_url = String(url);
    this.__bili_mock = this.__bili_url.indexOf("/api/agreement/config") !== -1;
    if (!this.__bili_mock) return open.apply(this, arguments);
  };
  proto.setRequestHeader = function() {
    if (!this.__bili_mock) return setHeader.apply(this, arguments);
  };
  proto.send = function() {
    var self = this;
    if (this.__bili_mock) {
      setTimeout(function() {
        var fields = { readyState: 4, status: 200, statusText: "OK",
                       responseText: AGREEMENT, response: AGREEMENT };
        for (var name in fields)
          Object.defineProperty(self, name, { value: fields[name], configurable: true });
        self.getAllResponseHeaders = function() { return "content-type: application/json\r\n"; };
        self.getResponseHeader = function(h) {
          return h.toLowerCase() === "content-type" ? "application/json" : null;
        };
        if (typeof self.onreadystatechange === "function") self.onreadystatechange();
        self.dispatchEvent(new Event("load"));
        self.dispatchEvent(new Event("loadend"));
      }, 10);
      return;
    }
    this.addEventListener("load", function() {
      try {
        var url = self.__bili_url || "";
        if (url.indexOf("/api/pcg/otp/login") === -1 && url.indexOf("/api/pcg/login") === -1) return;
        var answer = JSON.parse(self.responseText);
        if (answer.code === 0 && (answer.access_key || (answer.data && answer.data.access_key)))
          window.chrome.webview.postMessage("__BILI_LOGIN__::" + self.responseText);
      } catch (e) {}
    });
    return send.apply(this, arguments);
  };
})();"#;

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(Bilibili))
}

struct Bilibili;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
struct Login {
    uid: String,
    access_key: String,
    /// Seconds since 1970, if the server said.
    expires: Option<i64>,
    name: Option<String>,
}

impl Login {
    /// The fields are at the top or, after a login with a password, in `data`.
    fn from_answer(answer: &Obj) -> Option<Self> {
        let data = answer.get("data").and_then(Value::as_object);
        let data = data.filter(|d| d.contains_key("access_key"));
        let get = |k| data.and_then(|d| filled(d, k)).or(filled(answer, k));
        Some(Login {
            uid: get("uid")?,
            access_key: get("access_key")?,
            expires: int(
                data.filter(|d| d.contains_key("expires")).unwrap_or(answer),
                "expires",
            ),
            name: get("uname"),
        })
    }

    /// Five minutes to spare, so that it does not run out on the way.
    fn in_time(&self, cx: &Cx) -> bool {
        self.expires.is_none_or(|e| e >= cx.now() + 300)
    }
}

impl Adapter for Bilibili {
    fn login(&self, cx: &Cx) -> Result<Value> {
        loop {
            if let Some(login) = by_page(cx)? {
                return Ok(json!(login));
            }
            if let Some(login) = by_code(cx)? {
                return Ok(json!(login));
            }
        }
    }

    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        let mut login = Login::deserialize(&*saved).map_err(|_| Error::Expired)?;
        if !login.in_time(cx) {
            renew(cx, &mut login)?;
            *saved = json!(login);
            if !login.in_time(cx) {
                return Err(Error::Expired);
            }
        }
        let s = Session {
            login_channel: CHANNEL,
            app_channel: CHANNEL,
            uid: &login.uid,
            session: &login.access_key,
            sdk_version: SDK_VER,
        };
        let body = sauth::body(cx, &s, Value::Null);
        let user = sauth::exchange(cx, &body, true)?;
        let realname = py_json(&json!({"realname_type": 0, "age": 22}));
        let front = json!({
            "extra_data": null,
            "get_access_token": "1",
            "sdk_udid": cx.device.udid,
            "realname": realname,
        });
        let extra = sauth::extra(
            &sauth::merged(front, &body),
            &user,
            json!({"realname": realname}),
        );
        Ok(sauth::packet(
            cx,
            &s,
            &login.uid,
            &b64(&login.access_key),
            SDK_VER,
            extra,
            sauth::DEFAULT_VERSION,
        ))
    }
}

/// The login page; `None` when the player prefers a code to scan.
fn by_page(cx: &Cx) -> Result<Option<Login>> {
    // Without `sdk_ver`: the page would sign it and the server refuses that signature.
    let mut page = Page::new(format!("https://sdk.biligame.com/login/?cef=true&gameId={BILI_GAME_ID}&appKey={APP_KEY}&is_gov_ver=1"));
    page.scripts = vec![SCRIPT.into()];
    page.size = (370, 439);
    page.links = vec![("qr", "用手机扫码登录".into())];
    cx.host.browse(page);
    loop {
        match cx.host.next(None)? {
            Some(Event::Reply(r)) if r.action == "qr" => return Ok(None),
            Some(Event::Message { url, text, .. }) if from_login_page(&url) => {
                let Some(answer) = text.strip_prefix(PREFIX) else {
                    continue;
                };
                let step = "bilibili.page";
                let answer: Obj =
                    serde_json::from_str(answer).map_err(|_| Error::Unexpected { step })?;
                let login = Login::from_answer(&answer).ok_or(Error::Unexpected { step })?;
                return Ok(Some(login));
            }
            _ => {}
        }
    }
}

fn from_login_page(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.authority() == "sdk.biligame.com")
}

/// Codes to scan, a new one whenever the old one runs out; `None` to go back to the page.
fn by_code(cx: &Cx) -> Result<Option<Login>> {
    const STEP: &str = "bilibili.qrcode";
    loop {
        cx.host.show(View::Busy("正在获取二维码".into()));
        let time = cx.now().to_string();
        let answer = ask(
            cx,
            &post(
                "/qrcode/login/generate",
                &[("game_id", BILI_GAME_ID), ("timestamp", &time)],
            ),
            STEP,
        )?;
        zero(&answer, "code", STEP)?;
        let ticket = filled(&answer, "ticket").ok_or(Error::Unexpected { step: STEP })?;
        let target = filled(&answer, "redirect_url")
            .unwrap_or("https://game.bilibili.com/sdk/scanH5/".into());
        let id = filled(&answer, "game_base_id").unwrap_or_default();
        cx.host.show(View::Qr {
            title: "哔哩哔哩扫码登录".into(),
            note: "用手机上的哔哩哔哩扫一扫，然后在手机上确认。".into(),
            code: Qr::Text(format!("{target}?ticket={ticket}&fromNative=false&id={id}")),
            links: vec![("page", "用账号登录".into())],
        });
        let end = cx.now() + QR_LIFETIME;
        while cx.now() < end {
            let event = cx.host.next(Some(Duration::from_secs(QR_PAUSE)))?;
            if matches!(event, Some(Event::Reply(r)) if r.action == "page") {
                return Ok(None);
            }
            if let Some(login) = scanned(cx, &ticket) {
                return Ok(Some(login));
            }
        }
    }
}

/// Anything but a login means: not yet.
fn scanned(cx: &Cx, ticket: &str) -> Option<Login> {
    let time = cx.now().to_string();
    let request = post(
        "/qrcode/login/status/poll",
        &[
            ("game_id", BILI_GAME_ID),
            ("is_gov_ver", "1"),
            ("merchant_id", ""),
            ("ticket", ticket),
            ("timestamp", &time),
            ("zone_id", ""),
        ],
    );
    let answer = ask(cx, &request, "bilibili.poll").ok()?;
    zero(&answer, "code", "bilibili.poll").ok()?;
    Login::from_answer(&answer)
}

fn post(path: &str, params: &[(&str, &str)]) -> Request {
    Request::post(&format!("{API}{path}"))
        .form(&signed(params))
        .timeout_ms(10_000)
}

/// Adds `sign`: MD5 over the values in the order of their names, then the app key.
fn signed(params: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut sorted = params.to_vec();
    sorted.sort_unstable();
    let text: String = sorted.iter().map(|(_, v)| *v).chain([APP_KEY]).collect();
    params
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .chain([("sign".to_owned(), md5_hex(text))])
        .collect()
}

/// `auto.login`. A time stamp or `sdk_ver` would make the server refuse the signature.
fn renew(cx: &Cx, login: &mut Login) -> Result<()> {
    const STEP: &str = "bilibili.renew";
    let request = Request::post(&format!("{API}/auto.login")).query(&signed(&[
        ("access_key", &login.access_key),
        ("game_id", BILI_GAME_ID),
        ("is_gov_ver", "1"),
    ]));
    let answer = ask(cx, &request, STEP)?;
    match zero(&answer, "code", STEP) {
        Err(Error::Refused { .. }) => return Err(Error::Expired),
        other => other?,
    }
    if filled(&answer, "uid").is_some_and(|uid| uid != login.uid) {
        return Err(Error::Unexpected { step: STEP });
    }
    if let Some(key) = filled(&answer, "access_key") {
        login.access_key = key;
    }
    let expires = int(&answer, "expires").filter(|e| *e != 0);
    login.expires = Some(expires.unwrap_or(cx.now() + 30 * 86400));
    login.name = filled(&answer, "uname").or(login.name.take());
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;
    use crate::codec::{query_value, unb64};
    use crate::host::{PageId, MAIN};
    use crate::testing::{Bench, FakeHttp, Shown, NOW_MS};

    const NOW: i64 = NOW_MS / 1000;
    const LOGIN_PAGE: &str = "https://sdk.biligame.com/login/?cef=true";

    fn message(bench: &Bench, url: &str, text: String) {
        bench.host.push(Event::Message {
            page: MAIN,
            url: url.into(),
            text,
        });
    }

    fn tick(bench: &Bench) {
        bench.host.push(Event::PageClosed { page: PageId(9) });
    }

    fn body(r: &Request) -> String {
        String::from_utf8(r.body.clone()).unwrap()
    }

    #[test]
    fn page_to_packet() {
        let http = FakeHttp::new();
        http.accept_uni_sauth("u");
        let bench = Bench::new(&http);
        let answer = |uid: u32| {
            let data = json!({"uid": uid, "access_key": "K", "expires": NOW + 1000});
            format!(
                "{PREFIX}{}",
                json!({"code": 0, "uname": "小明", "data": data})
            )
        };
        message(&bench, "https://evil.example/login/", answer(6));
        message(&bench, "https://sdk.biligame.com.evil.example/", answer(6));
        message(&bench, "http://sdk.biligame.com/login/", answer(6));
        message(&bench, LOGIN_PAGE, "something else".into());
        message(&bench, LOGIN_PAGE, answer(7));
        let cx = bench.cx();
        let mut saved = Bilibili.login(&cx).unwrap();
        assert_eq!(
            saved,
            json!({"uid":"7","access_key":"K","expires":NOW + 1000,"name":"小明"})
        );
        let packet = Bilibili.packet(&cx, &mut saved).unwrap();
        assert!(http.sent_to("auto.login").is_empty());
        assert_eq!(packet.get("user_id"), Some("7"));
        assert_eq!(packet.get("token"), Some("Sw=="));
        assert_eq!(packet.get("sdk_version"), Some("5.9.6"));
        let extra: Value = serde_json::from_str(packet.get("extra_unisdk_data").unwrap()).unwrap();
        assert_eq!(extra.get("extra_data"), None);
        let line = unb64(extra["SAUTH_STR"].as_str().unwrap()).unwrap();
        let line = String::from_utf8(line).unwrap();
        let start = r#"extra_data=None&get_access_token=1&sdk_udid=0123456789abcdef&realname={"realname_type": 0, "age": 22}&gameid=h55&"#;
        assert!(line.starts_with(start), "{line}");
    }

    #[test]
    fn code_way_and_back() {
        let http = FakeHttp::new();
        http.on(
            "/generate",
            200,
            r#"{"code":0,"ticket":"TK/1","redirect_url":"https://g.example/s/","game_base_id":301}"#,
        );
        http.on("/status/poll", 200, r#"{"code":500012}"#);
        let bench = Bench::new(&http);
        bench.host.reply("qr", &[]);
        tick(&bench);
        bench.host.reply("page", &[]);
        assert_eq!(Bilibili.login(&bench.cx()), Err(Error::Cancelled));
        let shown = bench.host.shown();
        let text = "https://g.example/s/?ticket=TK/1&fromNative=false&id=301";
        assert!(shown
            .iter()
            .any(|s| matches!(s, Shown::View(View::Qr { code: Qr::Text(t), .. }) if t == text)));
        assert!(matches!(shown.last(), Some(Shown::Browse(_))));
        // Bodies made by upstream's `compute_sign` and `requests`.
        assert_eq!(
            body(&http.sent_to("/generate")[0]),
            "game_id=301&timestamp=1798099200&sign=8b8d48ff736ccec50e823b7d1d571136"
        );
        assert_eq!(
            body(&http.sent_to("/status/poll")[0]),
            "game_id=301&is_gov_ver=1&merchant_id=&ticket=TK%2F1&timestamp=1798099200&zone_id=&sign=70ed66e7c3d23ea44472973355a1ecd8"
        );

        http.on(
            "/status/poll",
            200,
            r#"{"code":0,"uid":7,"access_key":"K","expires":"1800000000"}"#,
        );
        bench.host.reply("qr", &[]);
        tick(&bench);
        let saved = Bilibili.login(&bench.cx()).unwrap();
        assert_eq!(
            saved,
            json!({"uid":"7","access_key":"K","expires":1_800_000_000,"name":null})
        );
    }

    #[test]
    fn an_old_code_is_replaced() {
        static CLOCK: AtomicI64 = AtomicI64::new(NOW_MS);
        let http = FakeHttp::new();
        http.on("/generate", 200, r#"{"code":0,"ticket":"T"}"#);
        // Every question takes a minute and a half and fails: that alone ends nothing.
        http.on_call("/status/poll", |_| {
            CLOCK.fetch_add(90_000, Ordering::Relaxed);
            Default::default()
        });
        let bench = Bench::new(&http);
        let mut cx = bench.cx();
        cx.now_ms = || CLOCK.load(Ordering::Relaxed);
        bench.host.reply("qr", &[]);
        (0..3).for_each(|_| tick(&bench));
        assert_eq!(Bilibili.login(&cx), Err(Error::Cancelled));
        assert_eq!(http.sent_to("/generate").len(), 2);
        assert_eq!(http.sent_to("/status/poll").len(), 3);
    }

    #[test]
    fn a_refused_code_is_reported() {
        let http = FakeHttp::new();
        http.on("/generate", 200, r#"{"code":-4,"message":"x"}"#);
        let bench = Bench::new(&http);
        bench.host.reply("qr", &[]);
        let step = "bilibili.qrcode";
        let refused = Err(Error::Refused { step, code: -4 });
        assert_eq!(Bilibili.login(&bench.cx()), refused);
    }

    #[test]
    fn renewal_and_the_end_of_it() {
        let http = FakeHttp::new();
        http.accept_uni_sauth("u");
        let bench = Bench::new(&http);
        let cx = bench.cx();
        let old = json!({"uid":"7","access_key":"AK+1","expires":NOW + 299,"name":"n"});

        let mut saved = old.clone();
        assert!(matches!(
            Bilibili.packet(&cx, &mut saved),
            Err(Error::Network { .. })
        ));
        assert_eq!(saved, old);

        http.on("auto.login", 200, r#"{"code":0,"uid":7,"access_key":"K2"}"#);
        let packet = Bilibili.packet(&cx, &mut saved).unwrap();
        assert_eq!(packet.get("token"), Some("SzI="));
        assert_eq!(
            saved,
            json!({"uid":"7","access_key":"K2","expires":NOW + 30 * 86400,"name":"n"})
        );
        let sent = &http.sent_to("auto.login")[0];
        assert_eq!((sent.method, sent.body.len()), ("POST", 0));
        let query = sent.url.split_once('?').unwrap().1;
        assert_eq!(
            query,
            "access_key=AK%2B1&game_id=301&is_gov_ver=1&sign=daad47f1e68c4a3b31bdc3c978eed0a6"
        );
        assert_eq!(query_value(query, "access_key").as_deref(), Some("AK+1"));

        http.on("auto.login", 200, r#"{"code":0,"uid":8}"#);
        let step = "bilibili.renew";
        let other = Err(Error::Unexpected { step });
        assert_eq!(Bilibili.packet(&cx, &mut old.clone()), other);
        http.on("auto.login", 200, r#"{"code":-101}"#);
        let expired = Err(Error::Expired);
        assert_eq!(Bilibili.packet(&cx, &mut old.clone()), expired);
        assert_eq!(Bilibili.packet(&cx, &mut Value::Null), expired);
    }
}
