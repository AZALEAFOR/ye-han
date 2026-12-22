//! 夜函's side of the login host: the connection to the courier process, the folders
//! accounts are kept in, and clients left over from an earlier run.
//! OWNER: lead.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use tauri::{AppHandle, Manager};
use yehan_core::contract::*;
use yehan_core::flow::{EntryEvent, FlowInput};
use yehan_mpay::link::{Link, LinkError};
use yehan_mpay::proto::{ChannelRef, Command, Enter, Event, Trouble};
use yehan_store::RunningClient;

use crate::desktop;
use crate::runtime::{feed_bg, shared};

const TARGET: &str = "yehan::entry";
/// Folder below the data dir; one folder per account slot inside.
const ACCOUNTS_DIR: &str = "accounts";
const GUEST_PREFIX: &str = "guest-";

/// The courier connection. Its lock is held while Windows asks for permission, so only
/// worker threads may take it. Never taken while holding `core()` or `store()`.
#[derive(Default)]
pub struct Courier {
    link: Mutex<Option<Link>>,
    /// Entries the running courier knows.
    sessions: Mutex<HashSet<RequestId>>,
}

/// What to open.
pub struct Order {
    pub request_id: RequestId,
    pub provider: ProviderRef,
    pub profile_id: Option<ProfileId>,
    /// Sign in for this running client instead of starting one.
    pub running: Option<u32>,
}

fn account_dir(app: &AppHandle, profile_id: Option<&str>, provider: ProviderRef) -> PathBuf {
    let name = match (profile_id, provider) {
        (Some(id), _) => id.to_string(),
        (None, ProviderRef::Official) => format!("{GUEST_PREFIX}official"),
        (None, ProviderRef::Channel { channel }) => format!("{GUEST_PREFIX}{}", channel.as_str()),
    };
    shared(app).paths.data_dir.join(ACCOUNTS_DIR).join(name)
}

/// Where the login window goes: the middle of 夜函's window, or of the screen.
fn window_center(app: &AppHandle) -> (i32, i32) {
    let Some(w) = app.get_webview_window(desktop::MAIN_WINDOW) else {
        return (0, 0);
    };
    let on_screen = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true);
    if let (true, Ok(p), Ok(s)) = (on_screen, w.outer_position(), w.outer_size()) {
        return (p.x + s.width as i32 / 2, p.y + s.height as i32 / 2);
    }
    match w.primary_monitor() {
        Ok(Some(m)) => (
            m.position().x + m.size().width as i32 / 2,
            m.position().y + m.size().height as i32 / 2,
        ),
        _ => (0, 0),
    }
}

/// Open the login window for one entry. Blocking (Windows may ask for permission).
pub fn open(app: &AppHandle, order: Order) {
    let id = order.request_id;
    if let Err(reason) = try_open(app, order) {
        feed_bg(
            app,
            FlowInput::Entry {
                request_id: id,
                event: EntryEvent::Failed(reason),
            },
        );
    }
}

fn try_open(app: &AppHandle, order: Order) -> Result<(), FailureReason> {
    let state = shared(app);
    let id = order.request_id;
    let mut slot = state.courier.link.lock().unwrap_or_else(|e| e.into_inner());
    // Twice: the connection found may be one whose courier has just gone.
    for _ in 0..2 {
        if slot.is_none() {
            let handle = app.clone();
            let link = Link::start(move |event| on_event(&handle, event)).map_err(|e| {
                tracing::warn!(target: TARGET, "courier not started: {e}");
                match e {
                    LinkError::Declined => FailureReason::PermissionDeclined,
                    _ => FailureReason::SignInUnavailable,
                }
            })?;
            tracing::info!(target: TARGET, "courier running, pid {}", link.courier_pid);
            *slot = Some(link);
        }
        let (exe, light) = {
            let core = state.core();
            if order.running.is_none() && !core.flow.enter_wanted(id) {
                return Ok(()); // cancelled while Windows was asking
            }
            (
                core.install.exe_path.clone(),
                core.settings.theme == ThemePref::Light,
            )
        };
        let data_dir = account_dir(app, order.profile_id.as_deref(), order.provider);
        let enter = Command::Enter(Enter {
            session: id,
            channel: match order.provider {
                ProviderRef::Official => None,
                ProviderRef::Channel { channel } => Some(ChannelRef {
                    id: channel.as_str().to_owned(),
                    name: yehan_core::providers::find(order.provider)
                        .map_or_else(String::new, |p| p.display_name),
                }),
            },
            exe: exe.ok_or(FailureReason::GameNotFound)?,
            data_dir: data_dir.display().to_string(),
            remember: true,
            center: window_center(app),
            light,
            running: order.running,
        });
        state.courier.sessions().insert(id);
        if slot.as_ref().is_some_and(|link| link.send(&enter)) {
            return Ok(());
        }
        state.courier.sessions().clear();
        *slot = None;
    }
    Err(FailureReason::SignInUnavailable)
}

/// Bring an open login window to the front, or open it again for a client that waits for
/// a sign-in. Blocking.
pub fn show(app: &AppHandle, order: Order) {
    let session = order.request_id;
    let known = shared(app).courier.sessions().contains(&session);
    if known && send(app, &Command::ShowWindow { session }) {
        return;
    }
    if order.running.is_some() {
        open(app, order);
    }
}

pub fn cancel(app: &AppHandle, session: RequestId) {
    send(app, &Command::Cancel { session });
}

/// Let the courier finish and wait until it and the login windows are gone: a new version
/// cannot be installed while the program file is in use. Blocking.
pub fn close(app: &AppHandle) -> bool {
    let state = shared(app);
    let link = state
        .courier
        .link
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    drop(link);
    yehan_platform::wait_for_helpers(Duration::from_secs(10))
}

fn send(app: &AppHandle, command: &Command) -> bool {
    let state = shared(app);
    let slot = state.courier.link.lock().unwrap_or_else(|e| e.into_inner());
    slot.as_ref().is_some_and(|link| link.send(command))
}

impl Courier {
    fn sessions(&self) -> std::sync::MutexGuard<'_, HashSet<RequestId>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Runs on the connection's reader thread.
fn on_event(app: &AppHandle, event: Option<Event>) {
    let state = shared(app);
    if state.exiting() {
        return;
    }
    let Some(event) = event else {
        tracing::warn!(target: TARGET, "courier has gone");
        state.courier.sessions().clear();
        feed_bg(app, FlowInput::CourierLost);
        return;
    };
    // `Debug` of these types leaves out everything personal.
    tracing::info!(target: TARGET, "{event:?}");
    let (request_id, event) = match event {
        Event::Ready => return,
        Event::Window { session } => (session, EntryEvent::SignInShown),
        Event::SignedIn {
            session,
            login_channel: _,
        } => (session, EntryEvent::SignedIn),
        Event::Dismissed { session } => (session, EntryEvent::Dismissed),
        Event::GameStarted { session, pid } => (session, EntryEvent::GameStarted { pid }),
        Event::GameAsked { session, pid } => (session, EntryEvent::GameAsked { pid }),
        Event::NotAsked { session, pid } => (session, EntryEvent::NotAsked { pid }),
        Event::AskedAgain { session, pid } => (session, EntryEvent::AskedAgain { pid }),
        Event::HandedOver { session, pid } => (session, EntryEvent::HandedOver { pid }),
        Event::GameExited {
            session,
            pid,
            ran_for_ms,
        } => {
            let ran_for_ms = i64::try_from(ran_for_ms).unwrap_or(i64::MAX);
            (session, EntryEvent::GameExited { pid, ran_for_ms })
        }
        Event::Trouble {
            session, trouble, ..
        } => (session, EntryEvent::Failed(reason(trouble))),
        Event::Ended { session } => {
            state.courier.sessions().remove(&session);
            (session, EntryEvent::Ended)
        }
    };
    feed_bg(app, FlowInput::Entry { request_id, event });
}

fn reason(trouble: Trouble) -> FailureReason {
    match trouble {
        Trouble::PlatformRunning => FailureReason::PlatformRunning,
        Trouble::StillEntering => FailureReason::StillEntering,
        Trouble::OtherAccount => FailureReason::OtherWindowsAccount,
        Trouble::NotGenuine => FailureReason::InstallInvalid,
        Trouble::SignIn => FailureReason::SignInUnavailable,
        Trouble::Launch => FailureReason::LaunchFailed,
        Trouble::Channel => FailureReason::ChannelRefused,
        Trouble::Network => FailureReason::NetworkUnavailable,
        Trouble::NotAccepted => FailureReason::NotAccepted,
    }
}

// ───────────────────────────── stored accounts ─────────────────────────────

/// Remove the logins that are remembered: of one profile, or (`None`) of all
/// logins without a profile. The caller has made sure they are not in use. Blocking.
pub fn forget(accounts: &std::path::Path, profile_id: Option<&str>) -> std::io::Result<()> {
    let dirs: Vec<PathBuf> = match profile_id {
        // Ids come from the store, but a path must never leave the folder.
        Some(id) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            vec![accounts.join(id)]
        }
        Some(_) => return Err(std::io::ErrorKind::InvalidInput.into()),
        None => match std::fs::read_dir(accounts) {
            Ok(list) => list
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with(GUEST_PREFIX))
                .map(|e| e.path())
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        },
    };
    for dir in dirs {
        // A login process that is just ending may hold its files for a moment.
        let mut left = 20;
        loop {
            match std::fs::remove_dir_all(&dir) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) if left == 0 => return Err(e),
                Err(_) => {
                    left -= 1;
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
    Ok(())
}

pub fn accounts_dir(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join(ACCOUNTS_DIR)
}

/// Ids whose login is stored although no profile has them (an older backup was restored)
/// and that nobody used since `before`. Until then the newer data may be restored as well.
pub fn leftovers(
    accounts: &std::path::Path,
    known: impl Fn(&str) -> bool,
    before: SystemTime,
) -> Vec<String> {
    let used_since = |dir: &std::path::Path| {
        let inside = std::fs::read_dir(dir).into_iter().flatten().flatten();
        let times = inside.map(|e| e.metadata()).chain([dir.metadata()]);
        // What cannot be read counts as used.
        times
            .map(|m| m.and_then(|m| m.modified()))
            .any(|t| t.map_or(true, |t| t >= before))
    };
    let list = std::fs::read_dir(accounts).into_iter().flatten().flatten();
    list.filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| !id.starts_with(GUEST_PREFIX) && !known(id))
        .filter(|id| !used_since(&accounts.join(id)))
        .collect()
}

// ───────────────────────────── clients of an earlier run ─────────────────────────────

/// What to remember about the running clients, so that a restarted 夜函 knows them.
pub fn to_remember(games: &[GameClient]) -> Vec<RunningClient> {
    games
        .iter()
        .filter_map(|g| {
            let provider = g.provider?;
            let channel = match provider {
                ProviderRef::Official => None,
                ProviderRef::Channel { channel } => Some(channel),
            };
            let profile_id = g.profile_id.clone();
            let selection = Selection {
                mode: provider.mode(),
                profile_id,
                channel,
            };
            Some(RunningClient {
                pid: g.pid,
                since: g.since,
                selection,
            })
        })
        .collect()
}

/// Remembered clients that still run: same process id and same start time.
pub fn still_running(remembered: Vec<RunningClient>) -> Vec<FlowInput> {
    if remembered.is_empty() {
        return Vec::new();
    }
    let procs = yehan_platform::find_game_processes(None);
    remembered
        .into_iter()
        .filter_map(|c| {
            let p = procs.iter().find(|p| p.pid == c.pid)?;
            let since = p.started_at?;
            // `since` may be the moment the courier reported the start.
            ((since - c.since).abs() < 5_000).then_some(FlowInput::Adopt {
                pid: c.pid,
                since,
                selection: c.selection,
            })
        })
        .collect()
}

/// Write the running clients down when they changed. Worker threads only.
pub fn remember(app: &AppHandle) {
    let state = shared(app);
    // The list is read under the store lock: of two calls the later one writes the newer.
    let mut store = state.store();
    let clients = {
        let mut core = state.core();
        let clients = to_remember(&core.flow.games());
        if clients == core.saved_clients {
            return;
        }
        core.saved_clients = clients.clone();
        clients
    };
    if let Err(e) = store.set_running(&clients) {
        tracing::warn!(target: TARGET, "running clients not saved: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgetting_accounts_stays_inside_the_folder() {
        let base = std::env::temp_dir().join(format!("夜函 账号 {}", std::process::id()));
        let accounts = accounts_dir(&base);
        for d in ["ABC123", "guest-official", "guest-xiaomi"] {
            std::fs::create_dir_all(accounts.join(d)).unwrap();
            std::fs::write(accounts.join(d).join("x.db"), b"x").unwrap();
        }
        std::fs::write(base.join("yehan.db"), b"x").unwrap();
        assert!(forget(&accounts, Some("..")).is_err());
        assert!(forget(&accounts, Some("")).is_err());
        assert!(base.join("yehan.db").is_file());
        forget(&accounts, None).unwrap();
        assert!(accounts.join("ABC123").is_dir() && !accounts.join("guest-xiaomi").exists());
        forget(&accounts, Some("ABC123")).unwrap();
        forget(&accounts, Some("ABC123")).unwrap(); // nothing left is fine
        assert!(!accounts.join("ABC123").exists());
        std::fs::remove_dir_all(&base).unwrap();
        forget(&accounts, None).unwrap();
    }

    #[test]
    fn only_old_logins_without_a_profile_are_left_over() {
        let base = std::env::temp_dir().join(format!("夜函 遗留 {}", std::process::id()));
        let accounts = accounts_dir(&base);
        for d in ["KNOWN", "GONE", "guest-official"] {
            std::fs::create_dir_all(accounts.join(d)).unwrap();
            std::fs::write(accounts.join(d).join("x.db"), b"x").unwrap();
        }
        let find = |before| leftovers(&accounts, |id| id == "KNOWN", before);
        let now = SystemTime::now();
        assert!(find(now - Duration::from_secs(60)).is_empty(), "just used");
        assert_eq!(find(now + Duration::from_secs(60)), ["GONE"]);
        std::fs::remove_dir_all(&base).unwrap();
        assert!(find(now + Duration::from_secs(60)).is_empty());
    }

    #[test]
    fn only_clients_of_known_accounts_are_remembered() {
        let game = |pid, provider| GameClient {
            pid,
            since: 1,
            stage: ClientStage::Lobby,
            request_id: None,
            provider,
            profile_id: Some("p".into()),
        };
        let channel = ChannelId::Xiaomi;
        let list = to_remember(&[
            game(1, None),
            game(2, Some(ProviderRef::Channel { channel })),
        ]);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].pid, list[0].selection.channel), (2, Some(channel)));
        assert_eq!(list[0].selection.mode, ServerMode::Channel);
        assert!(still_running(list).is_empty(), "no such process");
    }
}
