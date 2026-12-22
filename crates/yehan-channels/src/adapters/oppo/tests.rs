//! Digests and protobuf samples come from the upstream Python run with the same inputs
//! (clock, UUID and device of `Bench`).

use super::*;
use crate::codec::{sha256_hex, unhex};
use crate::host::{Event, PageId, MAIN};
use crate::http::Response;
use crate::testing::{Bench, FakeHttp, Shown};

const PAGE: &str = "https://muc.heytap.com/account-external-sdk/login?x=1";
const TOP: PageId = PageId(1);
const TICKET: &str =
    "0a0332303012026f6b5a065a013790011662065a01318001037a085449434b45542b2f9a010174";
const TWO_ACCOUNTS: &str = "0a033230305a1762024131880180d095ffbc319001059a010547553132335a29620241327206e4b880e58cba820106e59bade4b881880180d095ffbc319001059a0106e5b08fe58fb7";
/// `code: "5001"` and nothing else.
const REFUSED: &str = "0a0435303031";

fn bytes(hex: &str) -> Response {
    Response {
        status: 200,
        headers: Vec::new(),
        body: unhex(hex).unwrap(),
    }
}

fn on_bytes(http: &FakeHttp, url: &str, hex: &'static str) {
    http.on_call(url, move |_| bytes(hex));
}

fn login_resp() -> Value {
    json!({
        "accountToken": {"idToken": "ID.token/+=", "accessToken": "AT", "refreshToken": "RT"},
        "ssoid": "S1",
        "primaryToken": "PT",
        "refreshTicket": "RK",
        "secondaryTokenMap": {PKG_HOST: "SEC+/=", "b": "2"},
        "deviceId": "DEV/1+2",
    })
}

fn saved() -> Value {
    json!({
        "accessToken": "AT",
        "refreshToken": "RT",
        "ssoid": "S1",
        "primaryToken": "PT",
        "refreshTicket": "RK",
        "secondaryTokenMap": {PKG_HOST: "SEC+/=", "b": "2"},
        "deviceId": "DEV/1+2",
        "vaid": "261224169cfc91922fa04dc8a40d6abbf8f94dd3",
    })
}

fn say(bench: &Bench, page: PageId, url: &str, method: &str, param: Value, callback: &str) {
    let text = json!({"method": method, "param": param.to_string(), "callbackid": callback});
    bench.host.push(Event::Message {
        page,
        url: url.into(),
        text: text.to_string(),
    });
}

fn headers_digest(r: &Request) -> String {
    let mut lines: Vec<String> = r
        .headers
        .iter()
        .inspect(|(name, value)| assert!(!value.is_empty(), "{name}"))
        .map(|(k, v)| format!("{}: {}\n", k.to_lowercase(), v.trim()))
        .collect();
    lines.sort();
    sha256_hex(lines.concat())
}

fn scripts(bench: &Bench) -> Vec<(PageId, String)> {
    let shown = bench.host.shown().into_iter();
    shown
        .filter_map(|s| match s {
            Shown::Run(page, script) => Some((page, script)),
            _ => None,
        })
        .collect()
}

#[test]
fn login_to_packet_with_the_same_requests_as_upstream() {
    let http = FakeHttp::new();
    http.on("/api/authorize", 200, r#"{"success":true,"data":{}}"#);
    on_bytes(&http, "/user/login", TICKET);
    on_bytes(&http, "/account-latest-role", TWO_ACCOUNTS);
    http.accept_uni_sauth("u");
    let bench = Bench::new(&http);
    let cx = bench.cx();
    let finish = json!({"loginResp": login_resp()});
    say(&bench, MAIN, PAGE, "vip.onFinish", finish, "1");
    let mut kept = Oppo.login(&cx).unwrap();
    assert_eq!(kept, saved());
    let sent = http.sent_to("/api/authorize").pop().unwrap();
    assert_eq!(
        sha256_hex(&sent.body),
        "076f7d529dd6275c0577b6dadc3c1d993273fd10ab1e16bc5f473001cfab652c"
    );
    assert_eq!(
        headers_digest(&sent),
        "b4f8a50b88346e986a882db9f33d753d795f288935a44a7cdcded81f6ec55d74"
    );

    bench.host.reply("choose", &[("id", "A2")]);
    let packet = Oppo.packet(&cx, &mut kept).unwrap();
    assert_eq!(packet.get("user_id"), Some("A2"));
    assert_eq!(packet.get("token"), Some(b64("TICKET+/").as_str()));
    assert_eq!(packet.get("login_channel"), Some("oppo"));
    assert_eq!(packet.get("sdk_version"), Some("6070105"));
    let sent = http.sent_to("/user/login").pop().unwrap();
    assert!(sent
        .url
        .ends_with("?adId=&pkgName=com.netease.dwrg.nearme.gamecenter&token=SEC%2B%2F%3D"));
    assert_eq!(
        headers_digest(&sent),
        "54ef897b260631c4ef73f49d375eec0d157388e63824c5d4d406001997d34a62"
    );
    let sent = http.sent_to("/account-latest-role").pop().unwrap();
    assert_eq!(
        headers_digest(&sent),
        "4438fb11005dbb4edd282ee9d503c2024f5fd3ec6fe25ca0ecc637a6645f5d70"
    );
    let sent = http.sent_to("uni_sauth").pop().unwrap();
    let body: Value = serde_json::from_slice(&sent.body).unwrap();
    assert_eq!(body["realname"], r#"{"realname_type": 0, "age": 22}"#);

    let asked = bench.host.shown().into_iter().find_map(|s| match s {
        Shown::View(View::Choose { options, .. }) => Some(options),
        _ => None,
    });
    let labels: Vec<_> = asked
        .unwrap()
        .into_iter()
        .map(|o| (o.label, o.detail))
        .collect();
    let expected = [("默认账号1", ""), ("小号", "一区 园丁")];
    assert_eq!(labels, expected.map(|(a, b)| (a.into(), b.into())));
    // The choice is remembered: no more events are left to answer a question.
    let again = Oppo.packet(&cx, &mut kept).unwrap();
    assert_eq!(again.get("user_id"), Some("A2"));
}

#[test]
fn a_refused_token_is_renewed_once() {
    let http = FakeHttp::new();
    http.on_call("/user/login", |r| {
        bytes(if r.url.ends_with("token=NEW") {
            TICKET
        } else {
            REFUSED
        })
    });
    http.on(
        "/api/token/refresh",
        200,
        r#"{"success":true,"data":{"secondaryTokenMap":{"com.heytap.htms":"NEW"},"deviceId":"other"}}"#,
    );
    on_bytes(&http, "/account-latest-role", TWO_ACCOUNTS);
    http.accept_uni_sauth("u");
    let bench = Bench::new(&http);
    let mut kept = saved();
    kept["accountId"] = "A1".into();
    let packet = Oppo.packet(&bench.cx(), &mut kept).unwrap();
    assert_eq!(packet.get("user_id"), Some("A1"));
    let expected = json!({PKG_HOST: "NEW", "b": "2"});
    assert_eq!(kept["secondaryTokenMap"], expected);
    assert_eq!(kept["deviceId"], "DEV/1+2");
    let sent = http.sent_to("/api/token/refresh");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sha256_hex(&sent[0].body),
        "44f941038c6d9269c505526eec1c9ae2662146d01e5a91b19159e5542d676e8c"
    );
}

#[test]
fn only_a_refusal_asks_for_a_new_login() {
    let http = FakeHttp::new();
    let bench = Bench::new(&http);
    let cx = bench.cx();
    let network = |r| matches!(r, Err(Error::Network { .. }));
    assert_eq!(Oppo.packet(&cx, &mut Value::Null), Err(Error::Expired));
    assert!(network(Oppo.packet(&cx, &mut saved())));
    http.on("/user/login", 503, "");
    assert!(network(Oppo.packet(&cx, &mut saved())));
    on_bytes(&http, "/user/login", REFUSED);
    assert!(network(Oppo.packet(&cx, &mut saved())));
    http.on("/api/token/refresh", 502, "<html>");
    assert!(network(Oppo.packet(&cx, &mut saved())));
    http.on("/api/token/refresh", 200, r#"{"success":false}"#);
    assert_eq!(Oppo.packet(&cx, &mut saved()), Err(Error::Expired));
    // Renewed without anything new.
    http.on("/api/token/refresh", 200, r#"{"success":true,"data":{}}"#);
    assert_eq!(Oppo.packet(&cx, &mut saved()), Err(Error::Expired));
}

#[test]
fn strangers_and_incomplete_answers_do_not_log_in() {
    let http = FakeHttp::new();
    http.on("/api/authorize", 200, r#"{"success":true}"#);
    let bench = Bench::new(&http);
    for url in [
        "https://evil.example/",
        "https://notheytap.com/",
        "https://heytap.com.evil.example/",
        "http://muc.heytap.com/",
    ] {
        say(&bench, MAIN, url, "vip.onFinish", login_resp(), "1");
    }
    say(&bench, PageId(9), PAGE, "vip.onFinish", login_resp(), "1");
    bench.host.push(Event::Message {
        page: MAIN,
        url: PAGE.into(),
        text: "not json".into(),
    });
    assert_eq!(Oppo.login(&bench.cx()), Err(Error::Cancelled));
    assert!(http.requests().is_empty());

    let mut partial = login_resp();
    partial["primaryToken"] = "".into();
    let method = "accountExternalSdk.setToken";
    say(&bench, MAIN, PAGE, method, partial, "1");
    let step = "oppo.login";
    assert_eq!(Oppo.login(&bench.cx()), Err(Error::Unexpected { step }));

    http.on(
        "/api/authorize",
        200,
        r#"{"success":false,"error":{"code":"3040"}}"#,
    );
    say(&bench, MAIN, PAGE, method, login_resp(), "1");
    let step = "oppo.authorize";
    let code = 3040;
    assert_eq!(Oppo.login(&bench.cx()), Err(Error::Refused { step, code }));
}

#[test]
fn a_security_check_opens_on_top_and_reports_back() {
    let http = FakeHttp::new();
    http.on(
        "/authentication/auth",
        200,
        r#"{"data":{"verificationUrl":"https://check.example/v?a=1"}}"#,
    );
    let bench = Bench::new(&http);
    let cx = bench.cx();
    let ask = json!({"bizk": "k", "bizs": "s", "businessId": "biz", "processToken": "p/t"});
    let method = "account.CallMethodExecutor";
    say(&bench, MAIN, PAGE, method, ask, "7");
    let child = "https://check.example/done";
    // The page of the check itself can never be the login.
    let method = "accountExternalSdk.setToken";
    say(&bench, TOP, child, method, login_resp(), "1");
    let passed = json!({"code": "200", "data": {"ticket": "T\"1"}});
    say(&bench, TOP, child, "vip.onFinish", passed, "2");
    let phone = phone(&cx, "DEV/1+2");
    assert_eq!(bridge::sign_in(&cx, &phone).unwrap_err(), Error::Cancelled);

    let sent = http.sent_to("/authentication/auth").pop().unwrap();
    assert_eq!(
        sha256_hex(&sent.body),
        "2c7b5a2780539b9e0f6aa1fc509443dc059ea13c5df9ccd53d2f7f97465b2ffc"
    );
    assert_eq!(
        headers_digest(&sent),
        "90244cafa009e8bbd30fe165e001d92c1aea94d55000a7911e8a7c236a8a6c52"
    );
    let shown = bench.host.shown();
    assert!(shown.contains(&Shown::Open("https://check.example/v?a=1".into())));
    assert!(shown.contains(&Shown::Close(TOP)));
    let scripts = scripts(&bench);
    assert_eq!(scripts.len(), 2);
    let answer = json!({
        "code": 0,
        "msg": "success!",
        "data": {
            "businessId": "biz",
            "code": "VERIFY_RESULT_CODE_SUCCESS",
            "msg": "success",
            "requestCode": "",
            "ticket": "T\"1",
        },
    });
    let call = format!("callback(\"7\", {});", json!(answer.to_string()));
    assert!(scripts[0].1.contains(&call), "{}", scripts[0].1);
    assert!(scripts[1].1.contains("onRefresh()"));
    assert!(scripts.iter().all(|(page, _)| *page == MAIN));
}

#[test]
fn an_observed_page_answers_the_page_that_opened_it() {
    let http = FakeHttp::new();
    let bench = Bench::new(&http);
    let cx = bench.cx();
    let open = "vip.openAndObserveWebview";
    let id = "https://id.heytap.com/a";
    say(&bench, MAIN, PAGE, open, json!({"content": id}), "3");
    say(&bench, TOP, id, "vip.onFinish", json!({"x": 1}), "1");
    say(&bench, MAIN, PAGE, open, json!({"content": id}), "4");
    bench.host.push(Event::PageClosed { page: TOP }); // the first one, long gone
    bench.host.push(Event::PageClosed { page: PageId(2) });
    let bad = json!({"content": "file:///c:/x"});
    say(&bench, MAIN, PAGE, open, bad, "5");
    say(
        &bench,
        MAIN,
        PAGE,
        "vip.makeToast",
        json!({"content": "提示"}),
        "6",
    );
    let phone = phone(&cx, "");
    assert_eq!(bridge::sign_in(&cx, &phone).unwrap_err(), Error::Cancelled);
    let scripts = scripts(&bench);
    let expected = [
        r#"callback("3", "{\"code\":0,\"msg\":\"success!\",\"data\":{\"x\":1}}");"#,
        r#"callback("4", "{\"code\":0,\"msg\":\"success!\",\"data\":{}}");"#,
        r#"callback("5", "{\"code\":5999,"#,
    ];
    assert_eq!(scripts.len(), expected.len());
    for ((page, script), expected) in scripts.iter().zip(expected) {
        assert_eq!(*page, MAIN);
        assert!(script.contains(expected), "{script}");
    }
    assert!(bench.host.shown().contains(&Shown::Toast("提示".into())));
}

#[test]
fn values_in_the_page_script_are_encoded() {
    let http = FakeHttp::new();
    let bench = Bench::new(&http);
    let phone = phone(&bench.cx(), "\"</script>';x=1//");
    assert!(bridge::sign_in(&bench.cx(), &phone).is_err());
    let Shown::Browse(page) = &bench.host.shown()[0] else {
        panic!()
    };
    let script = &page.scripts[0];
    assert!(!script.contains("__CONFIG__"));
    assert!(script.contains(r#""deviceId":"\"</script>';x=1//""#));
}
