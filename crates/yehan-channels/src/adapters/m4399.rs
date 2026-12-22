//! 4399 (`4399com`). The channel's OAuth page ends on a callback whose text is the
//! sign-in as JSON and whose address carries the token for later renewals.
//! Upstream: `m4399ChannelHandler.py`, `m4399Login/m4399Channel_windows.py`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use crate::codec::{b64, md5_hex, py_json, py_str, query_value, quote};
use crate::host::{Event, Page, MAIN};
use crate::http::Request;
use crate::params::m4399::{APP_KEY, CHANNEL_ID, SDK_VER};
use crate::sauth::{self, Session};
use crate::{Adapter, Cx, Error, Packet, Result};

const PACKAGE_NAME: &str = "com.netease.dwrg.m4399";
const OAUTH: &str = "https://m.4399api.com/openapiv2/oauth.html";
const RENEW: &str = "https://m.4399api.com/openapiv2/oauth-getinfobyrefresh.html";

pub fn adapter() -> Option<Box<dyn Adapter>> {
    Some(Box::new(M4399))
}

struct M4399;

#[derive(Serialize, Deserialize)]
struct Saved {
    /// The phone as 4399 knows it; has to stay the same for renewals.
    udid: String,
    uid: String,
    state: String,
    /// Only the login page hands one out; renewals keep it valid but never replace it.
    refresh_token: String,
}

/// A complete sign-in out of an answer.
#[derive(Debug, PartialEq, Eq)]
struct Login {
    uid: String,
    state: String,
    access_token: String,
}

impl Adapter for M4399 {
    fn login(&self, cx: &Cx) -> Result<Value> {
        const STEP: &str = "m4399.page";
        let udid = udid(cx.now(), &cx.uuid().replace('-', ""));
        let answer = post(cx, STEP, OAUTH, &udid, "", &[("top_bar", "1")])?;
        if code(&answer) != 607 {
            return Err(Error::Refused {
                step: STEP,
                code: code(&answer),
            });
        }
        let result = &answer["result"];
        let start = text(&result["login_url"])
            .or_else(|| text(&result["login_url_backup"]))
            .filter(|u| Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "http" | "https")))
            .ok_or(Error::Unexpected { step: STEP })?;
        let mut page = Page::new(start);
        page.size = (430, 680);
        cx.host.browse(page);
        loop {
            let url = match cx.host.next(None)? {
                Some(Event::Loaded {
                    page: MAIN,
                    url,
                    ok: true,
                }) => url,
                _ => continue,
            };
            let Some(refresh_token) = callback(&url) else {
                continue;
            };
            let shown = cx.host.run(MAIN, "document.body.innerText")?;
            let shown: Option<String> = serde_json::from_str(&shown).unwrap_or(None);
            let shown = shown.and_then(|t| serde_json::from_str::<Value>(t.trim()).ok());
            // Not JSON: the page is still on its way.
            let Some(answer) = shown else { continue };
            const STEP: &str = "m4399.callback";
            if !matches!(code(&answer), 100 | 200) {
                return Err(Error::Refused {
                    step: STEP,
                    code: code(&answer),
                });
            }
            let login = read(&answer).ok_or(Error::Unexpected { step: STEP })?;
            return Ok(json!(Saved {
                udid,
                uid: login.uid,
                state: login.state,
                refresh_token,
            }));
        }
    }

    /// Each confirmation takes a fresh pair of `state` and `access_token`: first with
    /// the refresh token, then with the last `state`.
    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet> {
        const STEP: &str = "m4399.refresh";
        let mut s: Saved = serde_json::from_value(saved.clone()).map_err(|_| Error::Expired)?;
        let by_token = [
            ("refresh_token", s.refresh_token.as_str()),
            ("source", "4399"),
            ("cloud_ext", ""),
        ];
        let by_state = [
            ("state", s.state.as_str()),
            ("source", "4399"),
            ("refresh", "1"),
        ];
        let mut trouble = None;
        let mut fresh = None;
        for (url, uid, extra) in [(RENEW, s.uid.as_str(), by_token), (OAUTH, "", by_state)] {
            if extra[0].1.is_empty() {
                continue;
            }
            match post(cx, STEP, url, &s.udid, uid, &extra) {
                Ok(answer) => fresh = read(&answer),
                Err(e) => trouble = trouble.or(Some(e)),
            }
            if fresh.is_some() {
                break;
            }
        }
        // As long as one way was not really tried, a new login may be unnecessary.
        let login = fresh.ok_or(trouble.unwrap_or(Error::Expired))?;
        s.uid.clone_from(&login.uid);
        s.state.clone_from(&login.state);
        *saved = json!(s);
        confirm(cx, &login)
    }
}

/// The refresh token (maybe empty) if this is the page the login ends on. The start page
/// carries the same address as a parameter, hence the exact comparison.
fn callback(url: &str) -> Option<String> {
    let at = Url::parse(url).ok()?;
    // 4399 uses both schemes.
    let ours = matches!(at.scheme(), "http" | "https")
        && at.host_str() == Some("m.4399api.com")
        && at.port().is_none()
        && at.path().trim_end_matches('/') == "/openapi/oauth-callback.html";
    let query = at.query().unwrap_or("");
    ours.then(|| query_value(query, "refresh_token").unwrap_or_default())
}

fn code(answer: &Value) -> i64 {
    py_str(&answer["code"]).parse().unwrap_or(-1)
}

fn text(value: &Value) -> Option<String> {
    let text = (!value.is_null()).then(|| py_str(value))?;
    (!text.is_empty()).then_some(text)
}

fn read(answer: &Value) -> Option<Login> {
    let result = &answer["result"];
    matches!(code(answer), 100 | 200).then_some(Login {
        uid: text(&result["uid"])?,
        state: text(&result["state"])?,
        access_token: text(&result["access_token"])?,
    })
}

fn post(
    cx: &Cx,
    step: &'static str,
    url: &str,
    udid: &str,
    uid: &str,
    extra: &[(&str, &str)],
) -> Result<Value> {
    let request = Request::post(url)
        .header(
            "Content-Type",
            "application/x-www-form-urlencoded; charset=UTF-8",
        )
        .header(
            "User-Agent",
            "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36",
        )
        .body(form(udid, uid, extra))
        .timeout_ms(20_000);
    let answer = cx.http.send(&request).map_err(|e| e.at(step))?;
    let answer = answer.json().ok().filter(Value::is_object);
    answer.ok_or(Error::Unexpected { step })
}

fn form(udid: &str, uid: &str, extra: &[(&str, &str)]) -> String {
    let device = json!({
        "DEVICE_IDENTIFIER": "pc-idv-login",
        "PLATFORM_TYPE": "android",
        "SDK_VERSION": SDK_VER,
        "GAME_KEY": APP_KEY,
        "GAME_VERSION": "1.0.286",
        "GAME_VERSION_CODE": 286,
        "BID": PACKAGE_NAME,
        "RUNTIME": "android",
        "CANAL_IDENTIFIER": CHANNEL_ID,
        "UDID": udid,
        "DEBUG": "false",
        "VIP_INFO": "",
        "TEAM": 0,
        "UID": uid,
        "SCREEN_RESOLUTION": "1080*1920",
        "DEVICE_MODEL": "Pixel 7",
        "SYSTEM_VERSION": "13",
        "NETWORK_TYPE": "wifi",
    });
    let mut out = format!("device={}", quote(&py_json(&device)));
    for (key, value) in extra {
        out.push_str(&format!("&{}={}", quote(key), quote(value)));
    }
    out
}

/// Time in China, a random part and a checksum.
fn udid(now: i64, random: &str) -> String {
    let local = now + 8 * 3600;
    let (days, clock) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days, for days after 1970.
    let z = days + 719_468;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + z / 146_097 * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (clock / 3600, clock / 60 % 60, clock % 60);
    let front = format!(
        "{year:04}{month:02}{day:02}{hour:02}{minute:02}{second:02}{}00",
        md5_hex(random)
    );
    let check = md5_hex(format!("cn.m4399.uuid{front}"));
    format!("{front}{}", &check[..14])
}

fn confirm(cx: &Cx, login: &Login) -> Result<Packet> {
    let s = Session {
        login_channel: CHANNEL_ID,
        app_channel: CHANNEL_ID,
        uid: &login.uid,
        session: &login.state,
        sdk_version: SDK_VER,
    };
    let body = sauth::body(cx, &s, Value::Null);
    let game = sauth::exchange(cx, &body, true)?;
    let realname = py_json(&json!({"realname_type": 0, "age": 22}));
    let front = json!({
        "extra_data": null,
        "get_access_token": "1",
        "sdk_udid": cx.device.udid,
        "realname": realname,
    });
    let auth = sauth::merged(front, &body);
    let extra = sauth::extra(&auth, &game, json!({"realname": realname}));
    let token = b64(&login.access_token);
    let version = sauth::DEFAULT_VERSION;
    Ok(sauth::packet(
        cx, &s, s.uid, &token, SDK_VER, extra, version,
    ))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::cookies::Cookie;
    use crate::host::{Host, PageId, View};
    use crate::testing::{Bench, FakeHost, FakeHttp, Shown};

    /// `FakeHost` with a page that has a text.
    struct TextHost<'a>(&'a FakeHost, &'a str);

    impl Host for TextHost<'_> {
        fn show(&self, view: View) {
            self.0.show(view)
        }
        fn browse(&self, page: Page) {
            self.0.browse(page)
        }
        fn next(&self, timeout: Option<Duration>) -> Result<Option<Event>> {
            self.0.next(timeout)
        }
        fn navigate(&self, url: &str) {
            self.0.navigate(url)
        }
        fn open_page(&self, url: &str) -> PageId {
            self.0.open_page(url)
        }
        fn close_page(&self, page: PageId) {
            self.0.close_page(page)
        }
        fn run(&self, page: PageId, script: &str) -> Result<String> {
            self.0.run(page, script)?;
            Ok(json!(self.1).to_string())
        }
        fn cookies(&self, url: &str) -> Result<Vec<Cookie>> {
            self.0.cookies(url)
        }
        fn clear_site_data(&self) {
            self.0.clear_site_data()
        }
        fn toast(&self, text: &str) {
            self.0.toast(text)
        }
    }

    const BACK: &str = "https://m.4399api.com/openapi/oauth-callback.html";
    const UDID: &str = "2026122416000018cacceb8eb59267bcbbbecbf785e2d3006b84ceb8cab356";

    fn answer(state: &str) -> String {
        json!({"code": 100, "result": {"uid": 77, "state": state, "access_token": "A"}}).to_string()
    }

    fn sign_in(bench: &Bench, shown: &str, urls: &[&str]) -> Result<Value> {
        for url in urls {
            bench.host.push(Event::Loaded {
                page: MAIN,
                url: url.to_string(),
                ok: true,
            });
        }
        let host = TextHost(&bench.host, shown);
        M4399.login(&Cx {
            host: &host,
            ..bench.cx()
        })
    }

    fn with_page() -> FakeHttp {
        let http = FakeHttp::new();
        let page = r#"{"code":"607","result":{"login_url":"https://ptlogin.4399.com/x"}}"#;
        http.on("/oauth.html", 200, page);
        http.accept_uni_sauth("u");
        http
    }

    fn kept() -> Value {
        json!({"udid": UDID, "uid": "77", "state": "S1", "refresh_token": "R"})
    }

    fn body(http: &FakeHttp, url: &str) -> String {
        let sent = http.sent_to(url).pop().unwrap();
        String::from_utf8(sent.body).unwrap()
    }

    #[test]
    fn device_and_form_match_upstream() {
        // _build_udid() and M4399Login._encode_form(_device_for_request("77"), …)
        assert_eq!(
            udid(1_798_099_200, "000102030405060708090a0b0c0d0e0f"),
            UDID
        );
        let extra = [
            ("refresh_token", "R+/ 名"),
            ("source", "4399"),
            ("cloud_ext", ""),
        ];
        assert_eq!(form(UDID, "77", &extra), "device=%7B%22DEVICE_IDENTIFIER%22%3A%20%22pc-idv-login%22%2C%20%22PLATFORM_TYPE%22%3A%20%22android%22%2C%20%22SDK_VERSION%22%3A%20%223.16.0%22%2C%20%22GAME_KEY%22%3A%20%22114816%22%2C%20%22GAME_VERSION%22%3A%20%221.0.286%22%2C%20%22GAME_VERSION_CODE%22%3A%20286%2C%20%22BID%22%3A%20%22com.netease.dwrg.m4399%22%2C%20%22RUNTIME%22%3A%20%22android%22%2C%20%22CANAL_IDENTIFIER%22%3A%20%224399com%22%2C%20%22UDID%22%3A%20%222026122416000018cacceb8eb59267bcbbbecbf785e2d3006b84ceb8cab356%22%2C%20%22DEBUG%22%3A%20%22false%22%2C%20%22VIP_INFO%22%3A%20%22%22%2C%20%22TEAM%22%3A%200%2C%20%22UID%22%3A%20%2277%22%2C%20%22SCREEN_RESOLUTION%22%3A%20%221080%2A1920%22%2C%20%22DEVICE_MODEL%22%3A%20%22Pixel%207%22%2C%20%22SYSTEM_VERSION%22%3A%20%2213%22%2C%20%22NETWORK_TYPE%22%3A%20%22wifi%22%7D&refresh_token=R%2B%2F%20%E5%90%8D&source=4399&cloud_ext=");
    }

    #[test]
    fn page_to_packet() {
        let http = with_page();
        http.on("getinfobyrefresh", 200, &answer("S2"));
        let bench = Bench::new(&http);
        let start = format!("https://ptlogin.4399.com/x?redirect_uri={BACK}?refresh_token=no");
        let back = format!("{BACK}?refresh_token=R%2B1&expires_in=9");
        let mut saved = sign_in(&bench, &answer("S1"), &[&start, &back]).unwrap();
        assert_eq!(saved["refresh_token"], "R+1");
        assert_eq!(saved["state"], "S1");
        let runs = bench.host.shown().into_iter();
        assert_eq!(runs.filter(|s| matches!(s, Shown::Run(..))).count(), 1);

        let packet = M4399.packet(&bench.cx(), &mut saved).unwrap();
        assert_eq!(packet.get("user_id"), Some("77"));
        assert_eq!(packet.get("token"), Some(b64("A").as_str()));
        assert_eq!(packet.get("login_channel"), Some("4399com"));
        assert!(body(&http, "uni_sauth").contains(r#""sessionid": "S2""#));
        assert!(body(&http, "getinfobyrefresh")
            .ends_with("&refresh_token=R%2B1&source=4399&cloud_ext="));
        assert_eq!(saved["state"], "S2");
        assert_eq!(saved["refresh_token"], "R+1");
    }

    #[test]
    fn only_the_real_callback_is_read() {
        assert_eq!(callback(BACK).as_deref(), Some(""));
        for forged in [
            "https://m.4399api.com.evil.example/openapi/oauth-callback.html?refresh_token=x",
            "https://evil.example/openapi/oauth-callback.html?refresh_token=x",
            "https://m.4399api.com/openapi/other.html?refresh_token=x",
            "https://m.4399api.com:8443/openapi/oauth-callback.html?refresh_token=x",
        ] {
            assert_eq!(callback(forged), None);
            let http = with_page();
            let result = sign_in(&Bench::new(&http), &answer("S1"), &[forged]);
            assert_eq!(result, Err(Error::Cancelled));
        }
    }

    #[test]
    fn refusals_carry_the_code() {
        let http = with_page();
        let result = sign_in(&Bench::new(&http), r#"{"code":"601"}"#, &[BACK]);
        let step = "m4399.callback";
        assert_eq!(result, Err(Error::Refused { step, code: 601 }));
        let http = FakeHttp::new();
        http.on("/oauth.html", 200, r#"{"code":500}"#);
        let result = sign_in(&Bench::new(&http), "", &[]);
        let step = "m4399.page";
        assert_eq!(result, Err(Error::Refused { step, code: 500 }));
    }

    #[test]
    fn the_last_state_helps_when_the_refresh_token_does_not() {
        let http = with_page();
        http.on("getinfobyrefresh", 200, r#"{"code":"604"}"#);
        http.on("/oauth.html", 200, &answer("S3"));
        let bench = Bench::new(&http);
        let mut saved = kept();
        M4399.packet(&bench.cx(), &mut saved).unwrap();
        assert_eq!(saved["state"], "S3");
        let sent = body(&http, "/oauth.html");
        assert!(sent.contains("%22UID%22%3A%20%22%22"));
        assert!(sent.ends_with("&state=S1&source=4399&refresh=1"));
    }

    #[test]
    fn a_new_login_is_asked_for_only_after_two_refusals() {
        let http = FakeHttp::new();
        http.on("/oauth.html", 200, r#"{"code":"601"}"#);
        let bench = Bench::new(&http);
        let result = M4399.packet(&bench.cx(), &mut kept());
        assert!(matches!(result, Err(Error::Network { .. })));
        http.on("getinfobyrefresh", 200, r#"{"code":"604"}"#);
        let mut saved = kept();
        assert_eq!(M4399.packet(&bench.cx(), &mut saved), Err(Error::Expired));
        assert_eq!(saved, kept());
        assert_eq!(
            M4399.packet(&bench.cx(), &mut Value::Null),
            Err(Error::Expired)
        );
    }
}
