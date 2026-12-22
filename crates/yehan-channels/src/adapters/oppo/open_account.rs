//! OPPO's account service (`oppoLogin/consts.py`, `oppoOpenAccount/`). Upstream found
//! that it takes plain JSON; the app's encrypted transport is not needed.

use serde_json::{json, Value};

use super::header;
use crate::codec::{b64, md5_hex, py_str, quote};
use crate::http::Request;
use crate::{Cx, Error, Obj, Result};

pub const DOMAIN: &str = "https://uc-client-cn.heytapmobi.com";
pub const PKG_HOST: &str = "com.heytap.htms";
pub const PKG_SDK: &str = "com.oplus.account.open.sdk";
pub const PKG_SDK_SIGN: &str = "00e7ec6745698936072925f64fc2a3e8";
pub const APP_ID: &str = "31288517";
pub const BIZK: &str = "3cd48b0c781835478b0a1783a9eff0c9";
pub const MODEL: &str = "MI";
pub const ROM: &str = "V417IR release-keys";
const BIZK_SECRET: &str = "6CyfIPKEDKF0RIR3fdtFsQ==";
const BIZ_APP_KEY: &str = "cd73441423364d90a6ac6fe2bc727542";

/// How the account service knows this phone.
pub struct Phone {
    /// `PKG_HOST` followed by 32 hex digits.
    pub guid: String,
    /// Given out by the service; empty before the first login.
    pub device_id: String,
}

impl Phone {
    /// `build_vip_header_json`.
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        let app = json!({
            "ucVersion": 0,
            "ucPackage": "",
            "acVersion": 200202,
            "acPackage": PKG_SDK,
            "payVersion": 0,
            "appPackage": PKG_HOST,
            "deviceId": self.device_id,
            "appVersion": 2012701,
            "instantVersion": "",
            "hostPackage": PKG_HOST,
            "hostVersion": 2012701,
            "fromHT": "true",
            "overseaClient": "false",
            "foldMode": "",
        });
        let context = json!({
            "country": "CN",
            "maskRegion": "CN",
            "timeZone": "Asia/Shanghai",
            "locale": "zh_CN",
        });
        let device = json!({"wd": 1600, "ht": 900, "devicetype": "Mobile"});
        let device_info = json!({
            "model": MODEL,
            "ht": 900,
            "wd": 1600,
            "brand": "Xiaomi",
            "hardwareType": "Mobile",
            "nfc": false,
            "lsd": false,
        });
        let sdk = json!({
            "sdkName": "UCBasic",
            "sdkBuildTime": "2024-01-16 14:58:22",
            "sdkVersionName": "2.0.8",
            "headerRevisedVersion": 1,
        });
        let sys = json!({
            "romVersion": "0",
            "osVersion": "12.0.0",
            "androidVersion": "31",
            "osVersionCode": "31",
            "osBuildTime": 1752315442000_i64,
            "uid": "0",
            "utype": "P",
            "betaEnv": false,
            "rpname": "dipper",
            "rotaver": "0",
            "guid": self.guid,
        });
        let system = json!({
            "uid": "0",
            "usn": "",
            "utype": "P",
            "rpname": "dipper",
            "rotaver": "0",
        });
        let safety = json!({
            "imei": "",
            "imei1": "",
            "mac": "",
            "serialNum": "",
            "serial": "",
            "wifissid": "",
            "hasPermission": false,
            "deviceName": "",
            "marketName": "",
        })
        .to_string();
        let quoted = |v: Value| quote(&v.to_string());
        vec![
            ("Ext-App", format!("/2012701/{PKG_HOST}")),
            ("Ext-Instant-Version", String::new()),
            ("Ext-Mobile", format!("//{}/1/CN", self.device_id)),
            (
                "Ext-System",
                "MI/12.0.0/2/Xiaomi//CHINA+MOBILE/200202/".into(),
            ),
            ("X-APP", quoted(app)),
            ("X-BIZ-PACKAGE", PKG_HOST.into()),
            ("X-BIZ-VERSION", "2.1.27_efe796d_250819_outgoing_dom".into()),
            ("X-BusinessSystem", "other".into()),
            ("X-Client-Country", "CN".into()),
            ("X-Client-Device", self.device_id.clone()),
            ("X-Client-GUID", self.guid.clone()),
            ("X-Client-HTOSVersion", "0".into()),
            ("X-Client-Locale", "zh_CN".into()),
            ("X-Client-Timezone", "Asia/Shanghai".into()),
            ("X-Client-package", PKG_SDK.into()),
            ("X-Context", quoted(context)),
            ("X-Device", b64(device.to_string())),
            ("X-Device-Info", quoted(device_info)),
            ("X-From-HT", "true".into()),
            ("X-Op-Upgrade", "true".into()),
            ("X-SDK", quoted(sdk)),
            ("X-SDK-TYPE", "open".into()),
            ("X-SDK-VERSION", "2.2.2".into()),
            ("X-Safety", safety.clone()),
            ("X-Security", safety),
            ("X-Sys", quoted(sys)),
            ("X-Sys-TalkBackState", "false".into()),
            ("X-System", b64(system.to_string())),
            ("accept-language", "zh-CN".into()),
        ]
    }

    fn env_info(&self, cx: &Cx) -> String {
        json!({
            "appId": APP_ID,
            "deviceId": self.device_id,
            "envParam": env_param((cx.now_ms)()),
            "pkgName": PKG_SDK,
            "pkgNameSign": PKG_SDK_SIGN,
        })
        .to_string()
    }

    fn post(
        &self,
        cx: &Cx,
        step: &'static str,
        url: &str,
        special: &[(&str, &str)],
        payload: Value,
    ) -> Result<Obj> {
        let mut request = Request::post(url).body(payload.to_string());
        for (name, value) in self.headers() {
            // These two belong to the encrypted transport.
            if !matches!(name, "X-Safety" | "X-Security") {
                request = header(request, name, &value);
            }
        }
        for (name, value) in [
            ("is_open_account", "true"),
            ("Accept", "application/json"),
            ("X-Protocol-Ver", "3.0"),
            ("X-Protocol-Version", "3.0"),
            ("Content-Type", "application/json; charset=UTF-8"),
        ]
        .iter()
        .chain(special)
        {
            request = header(request, name, value);
        }
        let answer = cx.http.send(&request).map_err(|e| e.at(step))?;
        match answer.json() {
            Ok(Value::Object(o)) => Ok(o),
            _ if !answer.ok() => Err(Error::Network {
                step,
                code: answer.status.into(),
            }),
            _ => Err(Error::Unexpected { step }),
        }
    }

    /// Register the login; returns the `data` of the answer.
    pub fn authorize(&self, cx: &Cx, id_token: &str) -> Result<Obj> {
        const STEP: &str = "oppo.authorize";
        let payload = signed(json!({
            "bizk": BIZK,
            "timestamp": (cx.now_ms)(),
            "sign": "",
            "envInfo": self.env_info(cx),
            "accountIdToken": id_token,
            "bizAppKey": BIZ_APP_KEY,
        }));
        let url = format!("{DOMAIN}/api/authorize");
        let mut answer = self.post(cx, STEP, &url, &[], payload)?;
        if !succeeded(&answer) {
            let code = code(&answer);
            return Err(Error::Refused { step: STEP, code });
        }
        Ok(take_object(&mut answer, "data"))
    }

    /// New tokens for the apps; returns the `data` of the answer.
    pub fn refresh(&self, cx: &Cx, saved: &Value) -> Result<Obj> {
        const STEP: &str = "oppo.refresh";
        let token = |key: &str| {
            let value = saved.get(key).and_then(Value::as_str).unwrap_or("");
            (!value.is_empty()).then_some(value).ok_or(Error::Expired)
        };
        let package = saved["secondaryTokenMap"].get(PKG_HOST);
        let payload = signed(json!({
            "bizk": BIZK,
            "timestamp": (cx.now_ms)(),
            "sign": "",
            "refreshToken": token("refreshToken")?,
            "ssoid": token("ssoid")?,
            "primaryToken": token("primaryToken")?,
            "packageSignMap": package.map(|t| json!({PKG_HOST: t})),
            "refreshTicket": token("refreshTicket")?,
            "envInfo": self.env_info(cx),
            "accessToken": token("accessToken")?,
        }));
        let url = format!("{DOMAIN}/api/token/refresh");
        let mut answer = self.post(cx, STEP, &url, &[], payload)?;
        if !succeeded(&answer) {
            return Err(Error::Expired);
        }
        Ok(take_object(&mut answer, "data"))
    }

    /// Where the player proves an unusual login (`_build_verify_url_from_call_executor`).
    pub fn verification_url(&self, cx: &Cx, param: &Obj) -> Result<String> {
        const STEP: &str = "oppo.verify";
        let now = (cx.now_ms)();
        let given = |key: &str, default: &str| match param.get(key) {
            Some(v) if !v.is_null() && v != "" => v.clone(),
            _ => default.into(),
        };
        let payload = signed(json!({
            "mspBizK": given("bizk", ""),
            "mspBizSec": given("bizs", ""),
            "appId": given("appId", "3574817"),
            "ssoId": "",
            "businessId": given("businessId", ""),
            "deviceId": "",
            "userToken": "",
            "processToken": given("processToken", ""),
            "captchaCode": "",
            "envParam": env_param(now),
            "isBiometricClear": true,
            "isLockScreenClear": false,
            "validateSdkVersion": "2.2.1",
            "duid": self.guid,
            "source": "app",
            "bizk": BIZK,
            "timestamp": now,
        }));
        let special = [
            ("X-Client-package", PKG_HOST),
            ("Ext-Mobile", "///1/CN"),
            ("X-Client-DUID", &self.guid),
        ];
        let url = "https://client-uc.heytapmobi.com/api/v2/business/authentication/auth";
        let answer = self.post(cx, STEP, url, &special, payload)?;
        let data = ["data", "result"]
            .iter()
            .find_map(|k| answer.get(*k)?.as_object());
        let url = data.and_then(|d| d.get("verificationUrl")?.as_str());
        url.filter(|u| u.starts_with("https://"))
            .map(str::to_owned)
            .ok_or(Error::Refused {
                step: STEP,
                code: code(&answer),
            })
    }
}

/// Takes the object out of an answer; empty when there is none.
pub fn take_object(from: &mut Obj, key: &str) -> Obj {
    match from.get_mut(key).map(Value::take) {
        Some(Value::Object(o)) => o,
        _ => Obj::new(),
    }
}

fn succeeded(answer: &Obj) -> bool {
    answer.get("success") == Some(&Value::Bool(true))
}

fn code(answer: &Obj) -> i64 {
    let error = answer.get("error").and_then(|e| e.get("code"));
    let code = error.or(answer.get("code"));
    code.and_then(|c| py_str(c).parse().ok()).unwrap_or(-1)
}

/// `build_env_param_minimal`.
fn env_param(now_ms: i64) -> String {
    // Time since the phone was switched on: anything between an hour and five days.
    let uptime = 3_600_000 + now_ms % 400_000_000;
    let env = json!({
        "SysInfo": {
            "osVersion": "V10.0.11.0",
            "romVersion": ROM,
            "apiVersion": 31,
            "secVersion": "2018-10-01",
            "bootloaderVersion": "unknown",
            "usbStatus": false,
            "curTime": now_ms,
            "upTime": uptime,
            "activeTime": uptime,
        },
        "DevInfo": {
            "buildID": "1.0.0.0",
            "model": MODEL,
            "product": "dipper",
            "brand": "Xiaomi",
            "hwName": "Xiaomi",
            "platform": "phone",
        },
        "NetInfo": {"networkType": "", "cellIP": "", "isVpn": false, "vpnIP": ""},
        "EnvInfo": {
            "isRoot": false,
            "isVirtual": false,
            "vmApp": "",
            "hookFrame": false,
            "hookMethods": false,
            "isFileExist": false,
            "OSisDebuggable": false,
            "roSecure": 1,
        },
        "HardInfo": {
            "screenSize": "1600,900",
            "screenDpi": 240,
            "cpuID": "fp asimd aes pmull sha1 sha2 crc32 atomics,ARMv8 processor rev 1 (aarch64),8,placeholder,null",
            "cpuType": "arm64-v8a,armeabi-v7a,armeabi",
            "btName": "NOP",
            "btMac": null,
        },
        "OtherInfo": {
            "batteryStatus": "charging",
            "batteryPresent": true,
            "batteryHealth": 2,
            "sdkVersion": "1.1.0",
        },
    });
    quote(&env.to_string())
}

/// Puts the signature into `sign`, at the end if the payload has no such field yet.
fn signed(mut payload: Value) -> Value {
    payload["sign"] = sign(&payload).into();
    payload
}

/// `sign_request`: the non-empty fields as `name=value&`, sorted without regard to case.
fn sign(payload: &Value) -> String {
    let fields = payload.as_object().into_iter().flatten();
    let mut parts: Vec<String> = fields
        .filter(|(name, _)| *name != "sign")
        .filter(|(_, value)| match value {
            Value::Null => false,
            Value::String(s) => !s.trim().is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::Object(o) => !o.is_empty(),
            _ => true,
        })
        .map(|(name, value)| format!("{name}={}&", java_text(value)))
        .collect();
    parts.sort_by_key(|p| p.to_lowercase());
    md5_hex(format!("{}key={BIZK_SECRET}", parts.concat()))
}

/// What Java's `toString()` makes of a value.
fn java_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(list) => {
            let list: Vec<String> = list.iter().map(java_text).collect();
            format!("[{}]", list.join(", "))
        }
        Value::Object(map) => {
            let mut map: Vec<_> = map.iter().collect();
            map.sort_by_key(|(k, _)| *k);
            let map: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{k}={}", java_text(v)))
                .collect();
            format!("{{{}}}", map.join(", "))
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_as_upstream() {
        // sign_request({...}) of oppoOpenAccount/sign.py
        let payload = json!({
            "b": true, "A": null, "c": " ", "sign": "x",
            "B2": {"z": 1, "a": "q"}, "l": [1, "x"], "a": 3,
        });
        assert_eq!(sign(&payload), "165a594415e5e60d938f5d288f957be5");
    }
}
