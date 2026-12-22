use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::device::Device;
use crate::host::Host;
use crate::http::Http;

/// JSON object that keeps the order of its fields, like the upstream dictionaries.
pub type Obj = serde_json::Map<String, Value>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The player closed the window.
    #[error("已取消")]
    Cancelled,
    /// What is stored no longer works: the player has to sign in again.
    #[error("渠道登录已失效")]
    Expired,
    #[error("网络请求失败（{step}，{code}）")]
    Network { step: &'static str, code: u32 },
    /// The server understood and said no.
    #[error("渠道拒绝了登录（{step}，{code}）")]
    Refused { step: &'static str, code: i64 },
    /// The answer does not look like anything known.
    #[error("渠道返回了无法识别的内容（{step}）")]
    Unexpected { step: &'static str },
    /// The login window did not work.
    #[error("登录窗口不可用（{0}）")]
    Window(i32),
}

impl Error {
    /// Where it went wrong, for the diagnostics page. Never contains answers.
    pub fn step(&self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
            Self::Network { step, .. } | Self::Refused { step, .. } | Self::Unexpected { step } => {
                step
            }
            Self::Window(_) => "window",
        }
    }

    pub fn code(&self) -> i32 {
        match self {
            Self::Cancelled => 0,
            Self::Expired => -4,
            Self::Network { code, .. } => *code as i32,
            Self::Refused { code, .. } => *code as i32,
            Self::Unexpected { .. } => -2,
            Self::Window(code) => *code,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Everything an adapter may use. Adapters run on a worker thread and may block.
pub struct Cx<'a> {
    pub http: &'a dyn Http,
    pub host: &'a dyn Host,
    /// The phone this account pretends to be; the same one for the account's lifetime.
    pub device: &'a Device,
    /// Milliseconds since 1970.
    pub now_ms: fn() -> i64,
    /// Fills a buffer with random bytes.
    pub random: fn(&mut [u8]),
}

impl Cx<'_> {
    pub fn now(&self) -> i64 {
        (self.now_ms)() / 1000
    }

    /// `len` characters picked at random from `alphabet` (ASCII).
    pub fn pick(&self, alphabet: &str, len: usize) -> String {
        let alphabet = alphabet.as_bytes();
        let mut raw = vec![0u8; len * 2];
        (self.random)(&mut raw);
        let (pairs, _) = raw.as_chunks::<2>();
        pairs
            .iter()
            .map(|b| alphabet[u16::from_le_bytes(*b) as usize % alphabet.len()] as char)
            .collect()
    }

    pub fn hex(&self, len: usize) -> String {
        self.pick("0123456789abcdef", len)
    }

    pub fn digits(&self, len: usize) -> String {
        self.pick("0123456789", len)
    }

    /// Random UUID (version 4) with dashes, lower case.
    pub fn uuid(&self) -> String {
        let mut b = [0u8; 16];
        (self.random)(&mut b);
        b[6] = b[6] & 0x0f | 0x40;
        b[8] = b[8] & 0x3f | 0x80;
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        [&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]].join("-")
    }
}

/// What a phone sends to NetEase to confirm a scanned sign-in ("UniSDK packet").
/// `uuid` and `game_id` of the scan are added by the caller.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
pub struct Packet(pub Vec<(String, String)>);

impl Packet {
    pub fn get(&self, key: &str) -> Option<&str> {
        let field = self.0.iter().find(|(k, _)| k == key);
        field.map(|(_, v)| v.as_str())
    }
}

impl std::fmt::Debug for Packet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Packet({})", self.get("login_channel").unwrap_or("?"))
    }
}

/// One channel. Stateless: everything worth keeping goes into `saved`, a JSON value the
/// caller stores encrypted next to the account.
pub trait Adapter: Send + Sync {
    /// Let the player sign in (web page, form or QR code) and return what to keep.
    /// `Err(Cancelled)` when the window is closed.
    fn login(&self, cx: &Cx) -> Result<Value>;

    /// Build a fresh confirmation without the player, renewing tokens where the channel
    /// allows it; changes to `saved` are stored by the caller. `Err(Expired)` when only
    /// a new `login` can help. The one question allowed here is which sub-account
    /// (小号) to use, and only when `saved` does not say.
    fn packet(&self, cx: &Cx, saved: &mut Value) -> Result<Packet>;
}
