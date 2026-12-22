//! The phone an account appears to use. NetEase and the channels expect one; upstream
//! makes up a single one for everybody, 夜函 one per account.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::codec::py_json;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub udid: String,
    pub imei: String,
}

pub const MODEL: &str = "M2102K1AC";
/// What an Android app of that phone sends unless it says otherwise.
pub const USER_AGENT: &str = "Dalvik/2.1.0 (Linux; U; Android 12; M2102K1AC Build/V417IR)";

impl Device {
    pub fn new(random: fn(&mut [u8])) -> Self {
        let mut raw = [0u8; 23];
        random(&mut raw);
        Device {
            udid: raw[..8].iter().map(|b| format!("{b:02x}")).collect(),
            imei: raw[8..].iter().map(|b| (b'0' + b % 10) as char).collect(),
        }
    }

    /// `json.dumps(fake_device)`: the `sdklog` field of a sign-in.
    pub fn sdk_log(&self) -> String {
        py_json(&json!({
            "device_model": MODEL,
            "os_name": "android",
            "os_ver": "12",
            "udid": self.udid,
            "app_ver": "157",
            "imei": self.imei,
            "country_code": "CN",
            "is_emulator": 0,
            "is_root": 0,
            "oaid": "",
        }))
    }
}

/// Random bytes from Windows.
pub fn os_random(buf: &mut [u8]) {
    // Windows documents that this cannot fail; an all-zero buffer must never go unnoticed.
    getrandom::fill(buf).expect("Windows random numbers");
}
