//! What 夜函 keeps of a channel login: one file in the account's folder, encrypted by
//! Windows for the current user (DPAPI). Copied to another computer it is useless.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use yehan_channels::device::{os_random, Device};

const FILE: &str = "channel.bin";

#[derive(Serialize, Deserialize)]
pub struct Account {
    channel: String,
    /// The phone this account appears to use.
    pub device: Device,
    /// This computer's id at NetEase's login service.
    #[serde(default)]
    pub computer: Option<String>,
    /// What the channel's adapter wants to have back.
    #[serde(default)]
    pub saved: Option<Value>,
    /// NetEase did not accept what `saved` leads to: sign in anew next time.
    #[serde(default)]
    pub doubtful: bool,
    /// The player prefers to scan with the phone.
    #[serde(default)]
    pub scan: bool,
    /// NetEase did not accept the scanned login its component remembers: scan anew.
    #[serde(default)]
    pub scan_doubtful: bool,
    #[serde(skip)]
    file: PathBuf,
}

impl Account {
    /// Starts empty when nothing (readable) is stored or it belongs to another channel.
    pub fn load(dir: &Path, channel: &str) -> Self {
        let file = dir.join(FILE);
        let stored = std::fs::read(&file).ok();
        let stored = stored.and_then(|b| crypt(&b, false));
        let account: Option<Account> = stored.and_then(|b| serde_json::from_slice(&b).ok());
        match account.filter(|a| a.channel == channel) {
            Some(account) => Account { file, ..account },
            None => Account {
                channel: channel.to_owned(),
                device: Device::new(os_random),
                computer: None,
                saved: None,
                doubtful: false,
                scan: false,
                scan_doubtful: false,
                file,
            },
        }
    }

    /// Never leaves a half-written file behind.
    pub fn store(&self) -> std::io::Result<()> {
        let plain = serde_json::to_vec(self)?;
        let sealed = crypt(&plain, true).ok_or_else(std::io::Error::last_os_error)?;
        let new = self.file.with_extension("new");
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&new, sealed)?;
        std::fs::rename(&new, &self.file)
    }
}

fn crypt(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).ok()?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let none: *const u16 = std::ptr::null();
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: the input is only read; the output is allocated by Windows and freed here.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                none,
                std::ptr::null(),
                none.cast(),
                none.cast(),
                flags,
                &mut output,
            )
        } else {
            let name = std::ptr::null_mut();
            CryptUnprotectData(
                &input,
                name,
                std::ptr::null(),
                none.cast(),
                none.cast(),
                flags,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return None;
        }
        let copy = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Some(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_restart_and_is_unreadable_on_disk() {
        let dir = std::env::temp_dir().join(format!("夜函 渠道 {}", std::process::id()));
        let mut a = Account::load(&dir, "xiaomi");
        assert!(a.saved.is_none());
        a.saved = Some(serde_json::json!({"token": "SECRET-TOKEN"}));
        a.computer = Some("pc".into());
        a.store().unwrap();
        a.store().unwrap(); // replaces
        let raw = std::fs::read(dir.join(FILE)).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"SECRET"));

        let b = Account::load(&dir, "xiaomi");
        assert_eq!((&b.device, &b.saved), (&a.device, &a.saved));
        assert_eq!(b.computer.as_deref(), Some("pc"));
        // The profile now belongs to another channel, or the file is damaged.
        assert!(Account::load(&dir, "huawei").saved.is_none());
        std::fs::write(dir.join(FILE), b"garbage").unwrap();
        assert!(Account::load(&dir, "xiaomi").saved.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
