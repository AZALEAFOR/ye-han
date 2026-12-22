//! OPPO's login page is made for the inside of a phone app and talks to it through
//! `HeytapNativeApi`. `bridge.js` stands in for the app; the calls that open pages or
//! end the login are handled here (`oppoLogin/jsbridge.py`).

use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

use super::open_account::{self as oa, Phone};
use crate::codec::py_str;
use crate::host::{Event, Page, PageId, MAIN};
use crate::{Cx, Error, Obj, Result};

const START: &str = "https://muc.heytap.com/account-external-sdk/login";
const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 12.0.0; MI=8 Build/V417IR; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/101.0.4951.61 Safari/537.36 DayNight/0 ColorOSVersion/ language/zh languageTag/zh-CN locale/zh_CN timeZone/Asia/Shanghai model/MI appPackageName/com.heytap.htms appVersion/2012701 foldMode/ largeScreen/false displayWidth/1600 displayHeight/864 realScreenWidth/1600 realScreenHeight/900 navHeight/72 isThird/1 X-BusinessSystem/other hardwareType/Mobile isMagicWindow/0 isTalkBackState/0 JSBridge/2 ClientType/UserCenter usercenter/2.1.27_efe796d_250819_outgoing_dom_f91d222_250808 WebFitMethod/1 switchHost/1 localstorageEncrypt/1 deepThemeColor/rgba(0,189,19,1.0) themeColor/rgba(0,189,19,1.0) isPanel/0 regionCode/CN Business/account";
/// Sites whose pages may use the bridge.
const SITES: [&str; 3] = ["heytap.com", "heytapmobi.com", "oppo.com"];

#[derive(Deserialize)]
struct Call {
    method: String,
    #[serde(default)]
    param: Value,
    #[serde(default)]
    callbackid: Value,
}

/// The one page on top of the login page.
struct Child {
    page: PageId,
    host: String,
    /// Who opened it with `openAndObserveWebview` and wants to know how it ended.
    observer: Option<(PageId, String)>,
}

/// A security check the login page has asked for.
struct Check {
    callback: String,
    business: Value,
}

struct Bridge<'a> {
    cx: &'a Cx<'a>,
    phone: &'a Phone,
    child: Option<Child>,
    check: Option<Check>,
}

/// Let the player sign in; returns the page's `loginResp`.
pub fn sign_in(cx: &Cx, phone: &Phone) -> Result<Obj> {
    let mut page = Page::new(START);
    page.user_agent = Some(USER_AGENT.into());
    page.scripts = vec![script(phone)];
    cx.host.browse(page);
    let mut bridge = Bridge {
        cx,
        phone,
        child: None,
        check: None,
    };
    loop {
        match cx.host.next(None)? {
            Some(Event::PageClosed { page }) => bridge.closed(page)?,
            Some(Event::Message { page, url, text }) => {
                if let Some(login) = bridge.message(page, &url, &text)? {
                    return Ok(login);
                }
            }
            _ => {}
        }
    }
}

fn script(phone: &Phone) -> String {
    let headers: Obj = phone
        .headers()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into()))
        .collect();
    let config = json!({
        "bizk": oa::BIZK,
        "host": oa::PKG_HOST,
        "sdk": oa::PKG_SDK,
        "sdkSign": oa::PKG_SDK_SIGN,
        "appId": oa::APP_ID,
        "domain": oa::DOMAIN,
        "country": "CN",
        "model": oa::MODEL,
        "rom": oa::ROM,
        "guid": phone.guid,
        "deviceId": phone.device_id,
        "headers": headers,
    });
    include_str!("bridge.js").replacen("__CONFIG__", &config.to_string(), 1)
}

impl Bridge<'_> {
    fn message(&mut self, page: PageId, url: &str, text: &str) -> Result<Option<Obj>> {
        let opened = self.child.as_ref().filter(|c| c.page == page);
        let from_child = opened.is_some();
        let Some(host) = secure_host(url) else {
            return Ok(None);
        };
        let ours = SITES
            .iter()
            .any(|s| host == *s || host.strip_suffix(s).is_some_and(|h| h.ends_with('.')));
        // The security check may live elsewhere; where exactly, OPPO's server has said.
        let known = ours || opened.is_some_and(|c| c.host == host);
        if !(page == MAIN || from_child) || !known {
            return Ok(None);
        }
        let Ok(call) = serde_json::from_str::<Call>(text) else {
            return Ok(None);
        };
        let param = match call.param {
            Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::Null),
            other => other,
        };
        let callback = match call.callbackid {
            Value::Null => String::new(),
            id => py_str(&id),
        };
        let content = param.get("content").and_then(Value::as_str).unwrap_or("");
        match call.method.as_str() {
            "vip.makeToast" if !content.is_empty() => {
                let short: String = content.chars().take(200).collect();
                self.cx.host.toast(&short);
            }
            "vip.openAndObserveWebview" => {
                if !self.open(content, Some((page, callback.clone()))) {
                    let msg = if param.is_object() {
                        "apiObject param content is null or empty"
                    } else {
                        "apiObject is null"
                    };
                    let answer = json!({"code": 5999, "msg": msg, "data": {}});
                    self.answer(page, &callback, answer)?;
                }
            }
            "account.CallMethodExecutor" => {
                if let Value::Object(param) = param {
                    self.check = Some(Check {
                        callback,
                        business: param.get("businessId").cloned().unwrap_or("".into()),
                    });
                    let url = self.phone.verification_url(self.cx, &param)?;
                    self.open(&url, None);
                }
            }
            "vip.onFinish" if from_child => self.child_finished(param)?,
            "vip.onFinish" | "accountExternalSdk.setToken" if ours => return login_of(param),
            _ => {}
        }
        Ok(None)
    }

    /// Replaces the page on top; `false` if the address is none to go to.
    fn open(&mut self, url: &str, observer: Option<(PageId, String)>) -> bool {
        let Some(host) = secure_host(url) else {
            return false;
        };
        self.close_child();
        let page = self.cx.host.open_page(url);
        self.child = Some(Child {
            page,
            host,
            observer,
        });
        true
    }

    fn close_child(&mut self) {
        if let Some(child) = self.child.take() {
            self.cx.host.close_page(child.page);
        }
    }

    fn child_finished(&mut self, param: Value) -> Result<()> {
        let observer = self.child.as_mut().and_then(|c| c.observer.take());
        if let Some((page, callback)) = observer {
            self.observed(page, &callback, param)?;
            self.close_child();
            return Ok(());
        }
        let data = &param["data"];
        let ticket = data["ticket"].as_str().unwrap_or("");
        let passed = param["code"] == "200" && !ticket.is_empty();
        let check = if passed { self.check.take() } else { None };
        let operate = &data["operate"];
        let verified = operate["operateType"] == "loginVerify"
            && operate["operateSuccess"] == true
            && data["needResult"] == true;
        if let Some(check) = &check {
            let answer = json!({
                "code": 0,
                "msg": "success!",
                "data": {
                    "businessId": check.business,
                    "code": "VERIFY_RESULT_CODE_SUCCESS",
                    "msg": "success",
                    "requestCode": "",
                    "ticket": ticket,
                },
            });
            self.answer(MAIN, &check.callback, answer)?;
        }
        if check.is_some() || verified {
            self.close_child();
            self.refresh()?;
        }
        Ok(())
    }

    /// The player closed a page.
    fn closed(&mut self, page: PageId) -> Result<()> {
        let Some(child) = self.child.take_if(|c| c.page == page) else {
            return Ok(());
        };
        self.check = None;
        match child.observer {
            Some((page, callback)) => self.observed(page, &callback, Value::Null),
            None => self.refresh(),
        }
    }

    fn observed(&self, page: PageId, callback: &str, param: Value) -> Result<()> {
        let data = if param.is_object() { param } else { json!({}) };
        let answer = json!({"code": 0, "msg": "success!", "data": data});
        self.answer(page, callback, answer)
    }

    /// The page looks at its state again after a check.
    fn refresh(&self) -> Result<()> {
        let script = "setTimeout(function(){if(window.onRefresh){onRefresh()}},50);";
        self.run(MAIN, script)
    }

    fn answer(&self, page: PageId, callback: &str, answer: Value) -> Result<()> {
        if callback.is_empty() {
            return Ok(());
        }
        let (id, text) = (json!(callback), json!(answer.to_string()));
        let script = format!("(function(){{try{{if(window.HeytapJsApi && typeof window.HeytapJsApi.callback==='function'){{window.HeytapJsApi.callback({id}, {text});}}}}catch(e){{}}}})();");
        self.run(page, &script)
    }

    /// A page that is gone needs no answer.
    fn run(&self, page: PageId, script: &str) -> Result<()> {
        match self.cx.host.run(page, script) {
            Err(Error::Cancelled) => Err(Error::Cancelled),
            _ => Ok(()),
        }
    }
}

fn secure_host(url: &str) -> Option<String> {
    let at = Url::parse(url).ok()?;
    let host = at.host_str().filter(|_| at.scheme() == "https")?;
    Some(host.to_owned())
}

/// `param["loginResp"]` or, failing that, `param` itself.
fn login_of(param: Value) -> Result<Option<Obj>> {
    let Value::Object(mut param) = param else {
        return Ok(None);
    };
    match param.remove("loginResp") {
        Some(Value::Object(login)) if !login.is_empty() => Ok(Some(login)),
        None | Some(Value::Null | Value::Object(_)) if param.is_empty() => Err(Error::Cancelled),
        None | Some(Value::Null | Value::Object(_)) => Ok(Some(param)),
        Some(_) => Ok(None),
    }
}
