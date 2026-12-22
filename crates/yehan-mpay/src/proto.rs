//! Messages between 夜函, its courier process and the sign-in processes: one JSON
//! object per line. Tickets only ever travel from a sign-in process to the courier.

use serde::{Deserialize, Serialize};

/// One "enter the game with this profile" from click to game exit.
pub type SessionId = u64;

/// Which channel (渠道服) an account belongs to.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ChannelRef {
    /// As in `yehan_core::ChannelId::as_str`.
    pub id: String,
    /// What the player calls it.
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Enter {
    pub session: SessionId,
    /// `None`: a NetEase account (官服).
    pub channel: Option<ChannelRef>,
    /// Validated again by the courier before use.
    pub exe: String,
    /// Where the login component keeps this profile's account.
    pub data_dir: String,
    /// Tick 记住账号 and 免密登录 by default.
    pub remember: bool,
    /// Screen position (physical pixels) the login window is centred on.
    pub center: (i32, i32),
    /// The channel login window in the colours of the light theme.
    #[serde(default)]
    pub light: bool,
    /// Sign in for a client that is already running instead of starting one (夜函 was
    /// closed and opened again meanwhile).
    #[serde(default)]
    pub running: Option<u32>,
}

/// 夜函 → courier.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Enter(Enter),
    /// Give up a sign-in that has not reached the game. Never closes a game.
    Cancel {
        session: SessionId,
    },
    /// Bring the login window to the front; for a running client, open it if necessary.
    ShowWindow {
        session: SessionId,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// 发烧平台 is running and already serves the game.
    PlatformRunning,
    /// The courier of an earlier 夜函 still serves a client that is starting.
    StillEntering,
    /// Another Windows account gave the administrator rights.
    OtherAccount,
    /// Game program or login component missing or not signed by NetEase.
    NotGenuine,
    /// The login component did not work.
    SignIn,
    /// The game could not be started.
    Launch,
    /// The channel account could not be confirmed.
    Channel,
    /// The channel or NetEase could not be reached.
    Network,
    /// The game did not accept the ticket.
    NotAccepted,
}

/// Courier → 夜函.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum Event {
    Ready,
    /// The login window is on screen.
    Window {
        session: SessionId,
    },
    /// `login_channel`: `netease`, or the identifier of the channel.
    SignedIn {
        session: SessionId,
        login_channel: String,
    },
    /// The user closed the login window.
    Dismissed {
        session: SessionId,
    },
    GameStarted {
        session: SessionId,
        pid: u32,
    },
    /// The game asked for its ticket.
    GameAsked {
        session: SessionId,
        pid: u32,
    },
    /// Signed in for a running client that is not asking for a ticket right now.
    NotAsked {
        session: SessionId,
        pid: u32,
    },
    /// A signed-in client asks once more: the player signed out inside it.
    AskedAgain {
        session: SessionId,
        pid: u32,
    },
    HandedOver {
        session: SessionId,
        pid: u32,
    },
    GameExited {
        session: SessionId,
        pid: u32,
        ran_for_ms: u64,
    },
    Trouble {
        session: SessionId,
        trouble: Trouble,
        code: i32,
        /// Where a channel login got stuck, e.g. `xiaomi.token`. For the log.
        step: Option<String>,
    },
    /// Nothing more will follow for this session.
    Ended {
        session: SessionId,
    },
}

/// Courier → sign-in process (stdin).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum SignInCommand {
    Ticket,
    Focus,
}

/// Sign-in process → courier (stdout).
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum SignInEvent {
    Window,
    SignedIn {
        login_channel: String,
    },
    Dismissed,
    Ticket {
        login_channel: String,
        ticket: String,
    },
    Failed {
        trouble: Trouble,
        code: i32,
        step: Option<String>,
    },
}

impl std::fmt::Debug for SignInEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Window => f.write_str("Window"),
            Self::SignedIn { login_channel } => write!(f, "SignedIn({login_channel})"),
            Self::Dismissed => f.write_str("Dismissed"),
            Self::Ticket { login_channel, .. } => write!(f, "Ticket({login_channel})"),
            Self::Failed {
                trouble,
                code,
                step,
            } => write!(f, "Failed({trouble:?}, {code}, {step:?})"),
        }
    }
}

/// Start options of a sign-in process, passed as one JSON argument.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SignInOptions {
    pub channel: Option<ChannelRef>,
    pub dll: String,
    pub data_dir: String,
    pub remember: bool,
    pub center: (i32, i32),
    #[serde(default)]
    pub light: bool,
}

pub fn to_line<T: Serialize>(value: &T) -> Vec<u8> {
    let mut line = serde_json::to_vec(value).unwrap_or_default();
    line.push(b'\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_wire() {
        let enter = Command::Enter(Enter {
            session: 7,
            channel: Some(ChannelRef {
                id: "xiaomi".into(),
                name: "小米".into(),
            }),
            exe: r"D:\游戏 目录\dwrg.exe".into(),
            data_dir: r"C:\数据\accounts\x".into(),
            remember: true,
            center: (-40, 900),
            light: true,
            running: None,
        });
        let line = to_line(&enter);
        assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
        assert_eq!(serde_json::from_slice::<Command>(&line).unwrap(), enter);
        let ev = Event::Trouble {
            session: 1,
            trouble: Trouble::PlatformRunning,
            code: 0,
            step: None,
        };
        assert_eq!(serde_json::from_slice::<Event>(&to_line(&ev)).unwrap(), ev);
    }

    #[test]
    fn debug_output_hides_secrets() {
        let t = SignInEvent::Ticket {
            login_channel: "netease".into(),
            ticket: "SECRET".into(),
        };
        assert_eq!(format!("{t:?}"), "Ticket(netease)");
    }
}
