//! Workflow driver. OWNER: lead.
//!
//! The pure state machine (`yehan_core::flow::LoginFlow`) decides; this module
//! executes its `Effect`s with the Windows layer, feeds results back as
//! `FlowInput`s, and publishes `AppSnapshot`s to the UI.
//!
//! Concurrency rules
//! - In-memory state lives in `Core` behind one `Mutex`. It is held only for short,
//!   non-blocking sections and NEVER across a platform call, disk I/O, a Tauri/WebView
//!   call or an await.
//! - The database has its own `Mutex` (`Shared::store`). Lock order: store → core, never
//!   the other way round. Whoever changes `settings`/`selection` holds the store lock
//!   until `Core` matches, so memory and disk cannot diverge.
//! - Blocking Windows calls (launch, focus, signature checks, network probe,
//!   install detection) run on `spawn_blocking` / dedicated threads.
//! - Every asynchronous result re-enters through `feed`, so late results are
//!   filtered by the state machine's request ids.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use yehan_core::contract::*;
use yehan_core::flow::{status_line, ClientEvent, Effect, FlowInput, LoginFlow};
use yehan_core::providers;
use yehan_diag::LogGuard;
use yehan_platform::{GameMonitor, MonitorWaiter};
use yehan_store::{RunningClient, Store};

use crate::entry::{self, Order};
use crate::{commands, desktop};

pub const EV_STATE: &str = "yehan://state";
pub const EV_UI: &str = "yehan://ui";
pub const EV_PROFILES: &str = "yehan://profiles";
pub const EV_SETTINGS: &str = "yehan://settings";

/// Soft-deleted profiles are purged after this many days.
const PURGE_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// How long the first detection waits for the monitor to say whether the game runs.
const FIRST_POLL_WAIT: Duration = Duration::from_millis(1500);
/// Upper bound for stopping the monitor on exit (Windows logoff allows about 5 s).
const MONITOR_STOP_WAIT: Duration = Duration::from_millis(1000);

pub fn now_ms() -> Millis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// UI-only effects (mirrors `UiEffect` in src/bridge/types.ts).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiEffect {
    OpenProfilePicker,
    OpenChannelPicker,
    OpenInstallPicker,
    OpenDiagnostics,
    ShowSteps {
        provider_id: String,
    },
    /// News about an account that is not the one on screen.
    Notice {
        tone: Tone,
        text: String,
    },
}

pub struct Paths {
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

pub struct Core {
    pub health: DataHealth,
    pub settings: Settings,
    pub flow: LoginFlow,
    pub selection: Selection,
    pub install: InstallationReport,
    pub install_detected: bool,
    pub network: NetworkState,
    pub providers: Vec<ProviderInfo>,
    revision: u64,
    last: Option<AppSnapshot>,
    /// Revision and login state last sent to the UI. Separate from `last`, because a
    /// command may build (and return) a snapshot before `publish` gets to emit it.
    published_revision: u64,
    published_login: (Option<RequestId>, LoginPhase),
    /// Running clients as last written to the database.
    pub saved_clients: Vec<RunningClient>,
    /// Entries that needed the user when the state was last published.
    known_stuck: Vec<RequestId>,
    /// An entry begun in the tray menu that has not got to the game yet.
    pub from_tray: Option<RequestId>,
}

impl Core {
    /// Change the selection in memory and in the state machine in one step.
    pub fn set_selection(&mut self, selection: Selection) {
        self.selection = selection.clone();
        // `SelectionChanged` never produces effects.
        let _ = self
            .flow
            .handle(FlowInput::SelectionChanged { selection }, now_ms());
    }
}

pub struct Shared {
    core: Mutex<Core>,
    store: Mutex<Store>,
    pub paths: Paths,
    monitor: Mutex<Option<GameMonitor>>,
    log_guard: Mutex<Option<LogGuard>>,
    exiting: Arc<AtomicBool>,
    /// Newest detection; results of older ones are dropped.
    detection: AtomicU64,
    /// A native file dialog is open.
    pub dialog_open: AtomicBool,
    pub courier: entry::Courier,
    pub updates: crate::update::Updates,
}

impl Shared {
    pub fn core(&self) -> MutexGuard<'_, Core> {
        // A panic while holding the lock must not brick the app: recover the data.
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The database. Never call this while holding `core()`.
    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn exiting(&self) -> bool {
        self.exiting.load(Ordering::SeqCst)
    }
}

pub fn shared(app: &AppHandle) -> tauri::State<'_, Shared> {
    app.state::<Shared>()
}

/// Placeholder until the first detection finishes (never blocks the first paint).
pub fn checking_install() -> InstallationReport {
    InstallationReport {
        status: InstallStatus::Checking,
        game_dir: None,
        exe_path: None,
        source: None,
        signature_ok: false,
        issues: Vec::new(),
        checked_at: now_ms(),
    }
}

// ───────────────────────────── snapshot & publish ─────────────────────────────

fn build_snapshot(core: &Core) -> AppSnapshot {
    let login = core.flow.login();
    let logins = core.flow.logins();
    let games = core.flow.games();
    let mut install = core.install.clone();
    if install.status == InstallStatus::Ready && !games.is_empty() {
        install.status = InstallStatus::Running;
    }
    let (status_tone, status_text) = status_line(&install, &games, &login, core.network);
    AppSnapshot {
        revision: core.revision,
        selection: core.selection.clone(),
        login,
        logins,
        games,
        install,
        network: core.network,
        status_tone,
        status_text,
    }
}

fn same_ignoring_revision(a: &AppSnapshot, b: &AppSnapshot) -> bool {
    let mut b2 = b.clone();
    b2.revision = a.revision;
    *a == b2
}

/// Current snapshot (also used by commands to answer synchronously).
pub fn snapshot(app: &AppHandle) -> AppSnapshot {
    let state = shared(app);
    let mut core = state.core();
    refresh_snapshot(&mut core)
}

/// Rebuild; bump the revision only when something changed.
fn refresh_snapshot(core: &mut Core) -> AppSnapshot {
    let mut snap = build_snapshot(core);
    match &core.last {
        Some(prev) if same_ignoring_revision(prev, &snap) => prev.clone(),
        _ => {
            core.revision += 1;
            snap.revision = core.revision;
            core.last = Some(snap.clone());
            snap
        }
    }
}

/// Record that `snap` is about to be emitted. Returns (needs emitting, the entry on
/// screen has just reached the game).
fn mark_published(core: &mut Core, snap: &AppSnapshot) -> (bool, bool) {
    let changed = snap.revision != core.published_revision;
    core.published_revision = snap.revision;
    let login = (snap.login.request_id, snap.login.phase);
    let before = std::mem::replace(&mut core.published_login, login);
    // Same entry: choosing an account that is already playing is no arrival.
    let arrived = login.1 == LoginPhase::InGame
        && login.0.is_some()
        && before.0 == login.0
        && before.1 != LoginPhase::InGame;
    (changed, arrived)
}

/// Has an entry got stuck since the last call?
fn newly_stuck(core: &mut Core) -> bool {
    let stuck = core.flow.stuck();
    let known = std::mem::replace(&mut core.known_stuck, stuck);
    core.known_stuck.iter().any(|id| !known.contains(id))
}

/// Has the entry begun in the tray menu failed? Asked once; whoever began it there does not
/// see the window that says why.
pub fn tray_entry_failed(core: &mut Core) -> bool {
    let Some(id) = core.from_tray else {
        return false;
    };
    let phase = core.flow.phase_of(id);
    if !matches!(
        phase,
        Some(LoginPhase::Preparing | LoginPhase::SigningIn | LoginPhase::StartingGame)
    ) {
        core.from_tray = None;
    }
    phase == Some(LoginPhase::Failed)
}

/// Emit the snapshot if it changed and apply the side effects of changes.
pub fn publish(app: &AppHandle) -> AppSnapshot {
    let state = shared(app);
    let (snap, changed, hide, unsaved, stuck, explain) = {
        let mut core = state.core();
        let snap = refresh_snapshot(&mut core);
        let (changed, arrived) = mark_published(&mut core, &snap);
        let unsaved = entry::to_remember(&snap.games) != core.saved_clients;
        let hide = arrived && core.settings.tray_after_launch;
        let stuck = newly_stuck(&mut core);
        let explain = tray_entry_failed(&mut core);
        (snap, changed, hide, unsaved, stuck, explain)
    };
    if unsaved {
        on_worker(app, |app| {
            entry::remember(app);
            refresh_tray(app);
        });
    }
    if explain && !desktop::on_screen(app) {
        desktop::reveal_main(app);
    }
    if stuck {
        desktop::call_attention(app);
    }
    if changed {
        if let Err(e) = app.emit(EV_STATE, &snap) {
            tracing::warn!(target: "yehan::runtime", "emit state failed: {e}");
        }
        // 「启动游戏后隐藏到托盘」: once the player is in; until then there may be something
        // to read or to do here.
        if hide && desktop::tray_available(app) {
            desktop::hide_to_tray(app);
        }
    }
    snap
}

pub fn emit_profiles(app: &AppHandle) {
    let list = shared(app).store().list_profiles();
    match list {
        Ok(list) => {
            let _ = app.emit(EV_PROFILES, &list);
            desktop::set_tray_accounts(app, tray_accounts(app, list));
        }
        Err(e) => tracing::warn!(target: "yehan::runtime", "list profiles failed: {e}"),
    }
}

/// The first accounts of the list as the tray menu words them.
fn tray_accounts(app: &AppHandle, list: Vec<Profile>) -> Vec<(ProfileId, String)> {
    let state = shared(app);
    let core = state.core();
    let now = now_ms();
    list.into_iter()
        .filter(|p| {
            core.flow.plays(&p.id) || !p.provider().is_some_and(|x| providers::is_over(x, now))
        })
        .take(desktop::TRAY_ACCOUNTS)
        .map(|p| {
            let text = if core.flow.plays(&p.id) {
                format!("切到 {}（游戏中）", p.remark)
            } else {
                let server = p.provider().and_then(providers::find);
                let server = server.map_or_else(String::new, |s| s.display_name);
                format!("登录 {}（{server}）", p.remark)
            };
            (p.id, text)
        })
        .collect()
}

fn refresh_tray(app: &AppHandle) {
    let list = shared(app).store().list_profiles();
    match list {
        Ok(list) => desktop::set_tray_accounts(app, tray_accounts(app, list)),
        Err(e) => tracing::warn!(target: "yehan::runtime", "list profiles failed: {e}"),
    }
}

pub fn emit_settings(app: &AppHandle) {
    let settings = shared(app).core().settings.clone();
    let _ = app.emit(EV_SETTINGS, &settings);
}

// ───────────────────────────── feeding the machine ─────────────────────────────

/// Apply one input, run its effects, publish. Returns a UI effect if one was produced.
pub fn feed(app: &AppHandle, input: FlowInput) -> Option<UiEffect> {
    let effects = {
        let state = shared(app);
        let mut core = state.core();
        core.flow.handle(input, now_ms())
    };
    let ui = dispatch(app, effects);
    publish(app);
    ui
}

/// Like `feed` but forwards a produced UI effect to the window (background sources).
pub fn feed_bg(app: &AppHandle, input: FlowInput) {
    if let Some(ui) = feed(app, input) {
        let _ = app.emit(EV_UI, &ui);
    }
}

fn dispatch(app: &AppHandle, effects: Vec<Effect>) -> Option<UiEffect> {
    let mut ui = None;
    for effect in effects {
        tracing::debug!(target: "yehan::runtime", "effect {:?}", effect_name(&effect));
        match effect {
            Effect::ProbeNetwork { request_id } => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = tauri::async_runtime::spawn_blocking(|| {
                        yehan_platform::probe_network(Duration::from_secs(3))
                    })
                    .await
                    .unwrap_or(NetworkState::Unknown);
                    tracing::info!(target: "yehan::runtime", "network probe: {state:?}");
                    shared(&app).core().network = state;
                    feed_bg(&app, FlowInput::NetworkProbed { request_id, state });
                });
            }
            Effect::Enter {
                request_id,
                provider,
                profile_id,
            } => {
                let order = Order {
                    request_id,
                    provider,
                    profile_id,
                    running: None,
                };
                on_worker(app, move |app| entry::open(app, order));
            }
            Effect::ShowSignIn {
                request_id,
                provider,
                profile_id,
                pid,
            } => {
                let order = Order {
                    request_id,
                    provider,
                    profile_id,
                    running: pid,
                };
                on_worker(app, move |app| entry::show(app, order));
            }
            Effect::CancelEntry { request_id } => {
                on_worker(app, move |app| entry::cancel(app, request_id));
            }
            Effect::FocusGame { pid } => {
                on_worker(app, move |_| {
                    if !yehan_platform::focus_process_window(pid) {
                        tracing::info!(target: "yehan::runtime", "game window not found for focus");
                    }
                });
            }
            Effect::Notice {
                tone,
                profile_id,
                provider,
                text,
            } => {
                let name = profile_id
                    .and_then(|id| shared(app).store().get_profile(&id).ok())
                    .map(|p| p.remark)
                    .or_else(|| providers::find(provider).map(|p| p.display_name))
                    .unwrap_or_default();
                ui = Some(UiEffect::Notice {
                    tone,
                    text: format!("{name}：{text}。"),
                });
            }
            Effect::RecordConfirmed { profile_id, at } => {
                let res = shared(app).store().mark_confirmed(&profile_id, at);
                match res {
                    Ok(()) => emit_profiles(app),
                    Err(e) => {
                        tracing::warn!(target: "yehan::runtime", "mark confirmed failed: {e}")
                    }
                }
            }
            Effect::OpenProfilePicker => ui = Some(UiEffect::OpenProfilePicker),
            Effect::OpenChannelPicker => ui = Some(UiEffect::OpenChannelPicker),
            Effect::OpenInstallPicker => ui = Some(UiEffect::OpenInstallPicker),
            Effect::OpenDiagnostics => ui = Some(UiEffect::OpenDiagnostics),
            Effect::ShowSteps { provider } => {
                ui = Some(UiEffect::ShowSteps {
                    provider_id: provider.key(),
                })
            }
            Effect::Redetect => redetect(app.clone()),
        }
    }
    ui
}

/// Everything that may block runs here, never on the caller's thread.
fn on_worker(app: &AppHandle, work: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || work(&app));
}

fn effect_name(e: &Effect) -> &'static str {
    match e {
        Effect::ProbeNetwork { .. } => "probe_network",
        Effect::Enter { .. } => "enter",
        Effect::CancelEntry { .. } => "cancel_entry",
        Effect::ShowSignIn { .. } => "show_sign_in",
        Effect::FocusGame { .. } => "focus_game",
        Effect::Notice { .. } => "notice",
        Effect::RecordConfirmed { .. } => "record_confirmed",
        Effect::OpenProfilePicker => "open_profile_picker",
        Effect::OpenChannelPicker => "open_channel_picker",
        Effect::OpenInstallPicker => "open_install_picker",
        Effect::OpenDiagnostics => "open_diagnostics",
        Effect::ShowSteps { .. } => "show_steps",
        Effect::Redetect => "redetect",
    }
}

// ───────────────────────────── installation ─────────────────────────────

/// Detect the installation on a worker thread and apply the result.
pub fn redetect(app: AppHandle) {
    tauri::async_runtime::spawn_blocking(move || detect_and_apply(&app));
}

/// Start a detection (or a manual choice): results of all earlier ones become stale.
pub fn begin_detection(app: &AppHandle) -> u64 {
    shared(app).detection.fetch_add(1, Ordering::SeqCst) + 1
}

/// Blocking: detect with the current settings and apply. Returns what is now in effect.
pub fn detect_and_apply(app: &AppHandle) -> InstallationReport {
    let token = begin_detection(app);
    let configured = shared(app).core().settings.game_dir.clone();
    let report = std::panic::catch_unwind(|| {
        yehan_platform::detect_installation(configured.as_deref().map(Path::new))
    });
    let report = match report {
        Ok(report) => report,
        Err(_) => {
            // Without a result the UI would stay on "正在检测游戏…" for ever.
            tracing::error!(target: "yehan::runtime", "detection panicked");
            let state = shared(app);
            let core = state.core();
            if core.install_detected {
                core.install.clone()
            } else {
                InstallationReport {
                    status: InstallStatus::Missing,
                    ..checking_install()
                }
            }
        }
    };
    apply_install(app, token, report);
    let state = shared(app);
    let core = state.core();
    core.install.clone()
}

/// Can the game be started from this installation? (`Running` = valid and running now.)
pub fn is_usable(status: InstallStatus) -> bool {
    matches!(status, InstallStatus::Ready | InstallStatus::Running)
}

fn monitor_target(install: &InstallationReport) -> Option<PathBuf> {
    install
        .exe_path
        .as_deref()
        .filter(|_| is_usable(install.status))
        .map(PathBuf::from)
}

/// `Running` is a momentary fact that only the monitor keeps current; storing it would
/// leave the installation "running" after the game was closed.
fn settle(mut report: InstallationReport) -> InstallationReport {
    if report.status == InstallStatus::Running {
        report.status = InstallStatus::Ready;
    }
    report
}

/// Store a new installation report, inform the flow and retarget the monitor. Blocks (at
/// most `FIRST_POLL_WAIT`) until the monitor has looked once, so that the first view already
/// shows what is running. Worker threads only.
pub fn apply_install(app: &AppHandle, token: u64, report: InstallationReport) {
    tracing::info!(
        target: "yehan::runtime",
        "install: {:?} via {:?}, issues {:?}",
        report.status,
        report.source,
        report.issues
    );
    let report = settle(report);
    let state = shared(app);
    let observe = {
        let mut core = state.core();
        if state.detection.load(Ordering::SeqCst) != token {
            tracing::info!(target: "yehan::runtime", "superseded detection result dropped");
            return;
        }
        core.install = report.clone();
        // `InstallChanged` never produces effects.
        let _ = core
            .flow
            .handle(FlowInput::InstallChanged(report.clone()), now_ms());
        core.settings.observe_client_log
    };
    if let Some(waiter) = retarget_monitor(app, monitor_target(&report), observe) {
        if !waiter.wait(FIRST_POLL_WAIT) {
            tracing::warn!(target: "yehan::runtime", "game monitor did not answer in time");
        }
    }
    state.core().install_detected = true;
    publish(app);
}

fn retarget_monitor(app: &AppHandle, exe: Option<PathBuf>, observe: bool) -> Option<MonitorWaiter> {
    let state = shared(app);
    let mut slot = state.monitor.lock().unwrap_or_else(|e| e.into_inner());
    // Checked under the lock: `shutdown` sets the flag before it empties the slot.
    if state.exiting.load(Ordering::SeqCst) {
        return None;
    }
    if let Some(m) = slot.as_ref().filter(|m| m.is_running()) {
        m.set_target(exe, observe);
        return Some(m.waiter());
    }
    let handle = app.clone();
    let exiting = state.exiting.clone();
    let sink = Box::new(move |ev: ClientEvent| {
        if !exiting.load(Ordering::SeqCst) {
            feed_bg(&handle, FlowInput::Client(ev));
        }
    });
    let monitor = GameMonitor::start(exe, observe, sink);
    let waiter = monitor.waiter();
    *slot = Some(monitor);
    Some(waiter)
}

/// Colour the window as the settings, and with `ThemePref::System` Windows, say.
pub fn apply_theme(app: &AppHandle) {
    let theme = shared(app).core().settings.theme;
    desktop::set_light(app, desktop::is_light(theme));
}

/// Re-apply settings that affect running services.
pub fn settings_changed(app: &AppHandle) {
    let (close_to_tray, exe, observe, detected) = {
        let state = shared(app);
        let core = state.core();
        (
            core.settings.close_behavior == CloseBehavior::Tray,
            monitor_target(&core.install),
            core.settings.observe_client_log,
            core.install_detected,
        )
    };
    desktop::set_close_to_tray(app, close_to_tray);
    apply_theme(app);
    feed_bg(app, FlowInput::LogObserved(observe));
    if detected {
        retarget_monitor(app, exe, observe);
    }
    emit_settings(app);
}

/// Wait (on a worker) until the first detection finished, at most `timeout`. Returns
/// whether it did.
pub async fn wait_for_detection(app: &AppHandle, timeout: Duration) -> bool {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let start = std::time::Instant::now();
        while !shared(&app).core().install_detected && start.elapsed() < timeout {
            std::thread::sleep(Duration::from_millis(40));
        }
        let state = shared(&app);
        let core = state.core();
        core.install_detected
    })
    .await
    .unwrap_or(false)
}

// ───────────────────────────── startup ─────────────────────────────

/// Panics have nowhere to print in a GUI process: put them into the (redacted) log.
fn log_panics() {
    std::panic::set_hook(Box::new(|info| {
        let payload = info.payload();
        let text = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("(no message)");
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let thread = std::thread::current();
        tracing::error!(
            target: "yehan::panic",
            "thread {} panicked at {at}: {text}",
            thread.name().unwrap_or("?")
        );
    }));
}

/// Load data and register the shared state. Runs before the window exists, so no command
/// can ever arrive before its state.
fn init(app: &mut tauri::App) -> Result<(), String> {
    let base = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法确定数据目录：{e}"))?;
    let paths = Paths {
        log_dir: base.join("logs"),
        data_dir: base,
    };

    // Logging is best-effort; the app must still start (there is no console to report to).
    let log_guard = yehan_diag::init_logging(&paths.log_dir).ok();
    log_panics();
    tracing::info!(
        target: "yehan::runtime",
        "夜函 {} ({}) starting",
        env!("CARGO_PKG_VERSION"),
        env!("YEHAN_BUILD")
    );

    let (mut store, health) = Store::open(&paths.data_dir).map_err(|e| {
        tracing::error!(target: "yehan::runtime", "store open failed: {e}");
        format!("无法打开本地数据目录。\n\n{e}\n\n请检查磁盘空间与权限后重试。")
    })?;
    tracing::info!(target: "yehan::runtime", "data health: {health:?}");
    if !store.is_read_only() {
        match store.purge_removed(now_ms() - PURGE_AFTER_MS) {
            Ok(ids) => {
                for id in ids {
                    let accounts = entry::accounts_dir(&paths.data_dir);
                    let forgotten = entry::forget(&accounts, Some(&id));
                    tracing::info!(target: "yehan::runtime", "removed profile purged: {forgotten:?}");
                }
            }
            Err(e) => tracing::warn!(target: "yehan::runtime", "purge failed: {e}"),
        }
        let accounts = entry::accounts_dir(&paths.data_dir);
        let known = |id: &str| store.knows(id).unwrap_or(true);
        let before = SystemTime::now() - Duration::from_millis(PURGE_AFTER_MS as u64);
        for id in entry::leftovers(&accounts, known, before) {
            let forgotten = entry::forget(&accounts, Some(&id));
            tracing::info!(target: "yehan::runtime", "left-over login purged: {forgotten:?}");
        }
    }
    let settings = store.settings().unwrap_or_default();
    let selection = store.restore_selection().unwrap_or_default();

    let mut flow = LoginFlow::default();
    let placeholder = checking_install();
    let now = now_ms();
    let _ = flow.handle(FlowInput::InstallChanged(placeholder.clone()), now);
    let _ = flow.handle(
        FlowInput::SelectionChanged {
            selection: selection.clone(),
        },
        now,
    );
    let _ = flow.handle(FlowInput::LogObserved(settings.observe_client_log), now);
    let saved_clients = store.running();
    for input in entry::still_running(saved_clients.clone()) {
        tracing::info!(target: "yehan::runtime", "a client of an earlier run is still running");
        let _ = flow.handle(input, now);
    }

    let core = Core {
        health,
        settings: settings.clone(),
        flow,
        selection,
        install: placeholder,
        install_detected: false,
        network: NetworkState::Unknown,
        providers: providers::catalog(),
        revision: 0,
        last: None,
        published_revision: 0,
        published_login: (None, LoginPhase::Idle),
        saved_clients,
        known_stuck: Vec::new(),
        from_tray: None,
    };
    let updates = crate::update::Updates::new(&paths.data_dir);
    app.manage(Shared {
        core: Mutex::new(core),
        store: Mutex::new(store),
        paths,
        monitor: Mutex::new(None),
        log_guard: Mutex::new(log_guard),
        exiting: Arc::new(AtomicBool::new(false)),
        detection: AtomicU64::new(0),
        dialog_open: AtomicBool::new(false),
        courier: entry::Courier::default(),
        updates,
    });
    desktop::set_close_to_tray(app.handle(), settings.close_behavior == CloseBehavior::Tray);
    apply_theme(app.handle());
    Ok(())
}

/// ~1 s heartbeat for stall detection; only feeds while an entry waits for something.
fn start_ticker(app: AppHandle) {
    let exiting = shared(&app).exiting.clone();
    let spawned = std::thread::Builder::new()
        .name("yehan-ticker".into())
        .spawn(move || {
            while !exiting.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1000));
                if exiting.load(Ordering::SeqCst) {
                    break;
                }
                // Contained: without the heartbeat a stalled launch would never be reported.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let waiting = shared(&app).core().flow.any_waiting();
                    if waiting {
                        feed_bg(&app, FlowInput::Tick);
                    }
                }));
            }
        });
    if let Err(e) = spawned {
        tracing::error!(target: "yehan::runtime", "ticker thread failed: {e}");
    }
}

fn shutdown(app: &AppHandle) {
    let Some(state) = app.try_state::<Shared>() else {
        return;
    };
    if state.exiting.swap(true, Ordering::SeqCst) {
        return;
    }
    tracing::info!(target: "yehan::runtime", "shutting down (the game, if running, is left untouched)");
    let monitor = state
        .monitor
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(m) = monitor {
        // Bounded: this runs on the UI thread, also during Windows logoff.
        if !m.stop(MONITOR_STOP_WAIT) {
            tracing::warn!(target: "yehan::runtime", "game monitor still busy at exit");
        }
    }
    // Dropping the guard flushes the log writer.
    let guard = state
        .log_guard
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    drop(guard);
}

fn setup(app: &mut tauri::App) -> Result<(), String> {
    desktop::manage_state(app);
    init(app)?;
    desktop::setup(app).map_err(|e| {
        tracing::error!(target: "yehan::runtime", "window setup failed: {e}");
        format!("窗口初始化失败。\n\n{e}\n\n{REINSTALL_HINT}")
    })?;
    let handle = app.handle().clone();
    redetect(handle.clone());
    refresh_tray(&handle);
    start_ticker(handle.clone());
    crate::update::start(handle);
    Ok(())
}

const REINSTALL_HINT: &str = "如果问题持续，请重新安装夜函或 Microsoft Edge WebView2 运行时。";

/// The one place that embeds the built frontend; a second one would double the program.
fn context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}

/// A file of the built frontend for the channel login window, which runs in a process of
/// its own without Tauri.
pub fn frontend_file(path: &str) -> Option<Vec<u8>> {
    thread_local! {
        static CONTEXT: tauri::Context<tauri::Wry> = context();
    }
    let embedded = CONTEXT.with(|c| c.assets().get(&path.into()).map(|f| f.into_owned()));
    // Debug builds take the frontend from the development server and embed nothing.
    #[cfg(debug_assertions)]
    let embedded = embedded.or_else(|| {
        let dist = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../dist"));
        std::fs::read(dist.join(path)).ok()
    });
    embedded
}

pub fn run_app() {
    let builder = desktop::register_single_instance(tauri::Builder::default());
    let built = builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(commands::handler())
        .setup(|app| {
            // Tauri turns an `Err` from here into a panic, i.e. a silent disappearance in
            // a GUI process. Tell the user and leave cleanly instead.
            if let Err(message) = setup(app) {
                yehan_platform::native_error_box("夜函无法启动", &message);
                shutdown(app.handle());
                app.handle().cleanup_before_exit();
                std::process::exit(1);
            }
            Ok(())
        })
        .build(context());

    match built {
        Ok(app) => app.run(|handle, event| match event {
            // The only window has gone because its browser crashed; a new one follows.
            RunEvent::ExitRequested {
                code: None, api, ..
            } if desktop::rebuilding(handle) => api.prevent_exit(),
            RunEvent::Exit => shutdown(handle),
            _ => {}
        }),
        Err(e) => {
            yehan_platform::native_error_box(
                "夜函无法启动",
                &format!("程序初始化失败。\n\n{e}\n\n{REINSTALL_HINT}"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yehan_core::flow::EntryEvent;

    fn report(status: InstallStatus) -> InstallationReport {
        InstallationReport {
            status,
            exe_path: Some(r"D:\游戏 目录\dwrg.exe".into()),
            ..checking_install()
        }
    }

    fn core() -> Core {
        Core {
            health: DataHealth::Healthy,
            settings: Settings::default(),
            flow: LoginFlow::default(),
            selection: Selection::default(),
            install: checking_install(),
            install_detected: false,
            network: NetworkState::Unknown,
            providers: Vec::new(),
            revision: 0,
            last: None,
            published_revision: 0,
            published_login: (None, LoginPhase::Idle),
            saved_clients: Vec::new(),
            known_stuck: Vec::new(),
            from_tray: None,
        }
    }

    #[test]
    fn running_installation_is_monitored_and_running_is_not_sticky() {
        let running = report(InstallStatus::Running);
        assert!(monitor_target(&running).is_some());
        assert!(monitor_target(&report(InstallStatus::Invalid)).is_none());

        let mut c = core();
        c.install = settle(running);
        assert_eq!(build_snapshot(&c).install.status, InstallStatus::Ready);
        let mut tell = |ev| {
            c.flow.handle(FlowInput::Client(ev), now_ms());
            let s = build_snapshot(&c);
            (s.install.status, s.status_text)
        };
        let (status, text) = tell(ClientEvent::Appeared { pid: 5, since: 1 });
        assert_eq!(
            (status, text.as_str()),
            (InstallStatus::Running, "游戏运行中")
        );
        assert_eq!(tell(ClientEvent::Gone { pid: 5 }).0, InstallStatus::Ready);
    }

    #[test]
    fn a_failure_is_shown_to_whoever_began_in_the_tray() {
        let begin = |status, network_check| {
            let mut c = core();
            c.set_selection(Selection::default());
            let install = FlowInput::InstallChanged(report(status));
            c.flow.handle(install, now_ms());
            c.flow.handle(FlowInput::Begin { network_check }, now_ms());
            c.from_tray = c.flow.login().request_id;
            assert!(c.from_tray.is_some());
            c
        };
        let mut c = begin(InstallStatus::Missing, true);
        assert!(tray_entry_failed(&mut c));
        assert!(!tray_entry_failed(&mut c), "once");

        let mut c = begin(InstallStatus::Ready, true);
        assert!(!tray_entry_failed(&mut c));
        let request_id = c.from_tray.unwrap();
        let state = NetworkState::Offline;
        c.flow
            .handle(FlowInput::NetworkProbed { request_id, state }, now_ms());
        assert!(tray_entry_failed(&mut c));

        // Once in the game, nothing opens the window over it.
        let mut c = begin(InstallStatus::Ready, false);
        let request_id = c.from_tray.unwrap();
        let mut tell = |event| {
            c.flow
                .handle(FlowInput::Entry { request_id, event }, now_ms());
            assert!(!tray_entry_failed(&mut c));
            c.from_tray
        };
        assert!(tell(EntryEvent::SignInShown).is_some());
        assert!(tell(EntryEvent::SignedIn).is_some());
        assert!(tell(EntryEvent::GameStarted { pid: 5 }).is_some());
        assert_eq!(tell(EntryEvent::HandedOver { pid: 5 }), None);
    }

    #[test]
    fn hiding_waits_for_the_arrival_of_the_entry_on_screen() {
        let mut c = core();
        let mut show = |request_id, phase| {
            let login = LoginSnapshot {
                request_id,
                phase,
                ..LoginSnapshot::default()
            };
            let snap = AppSnapshot {
                login,
                ..build_snapshot(&c)
            };
            mark_published(&mut c, &snap).1
        };
        assert!(!show(Some(1), LoginPhase::Entering));
        assert!(show(Some(1), LoginPhase::InGame));
        assert!(!show(Some(1), LoginPhase::InGame), "once");
        assert!(!show(Some(2), LoginPhase::SigningIn));
        assert!(!show(Some(1), LoginPhase::InGame), "only selected again");
    }

    #[test]
    fn each_stuck_entry_calls_for_attention_once() {
        let mut c = core();
        let ready = report(InstallStatus::Ready);
        c.flow.handle(FlowInput::InstallChanged(ready), 1);
        let begin = FlowInput::Begin {
            network_check: false,
        };
        c.flow.handle(begin.clone(), 1);
        assert!(!newly_stuck(&mut c));
        c.flow.handle(FlowInput::CourierLost, 1);
        assert!(newly_stuck(&mut c) && !newly_stuck(&mut c));
        c.flow.handle(begin, 1);
        assert!(!newly_stuck(&mut c));
        c.flow.handle(FlowInput::CourierLost, 1);
        assert!(newly_stuck(&mut c));
    }

    /// A command reading the snapshot must not swallow the event for everyone else.
    #[test]
    fn snapshot_read_before_publish_still_gets_published() {
        let mut c = core();
        let first = refresh_snapshot(&mut c);
        assert_eq!(mark_published(&mut c, &first), (true, false));
        c.network = NetworkState::Offline;
        let read = refresh_snapshot(&mut c); // e.g. `get_snapshot`
        let published = refresh_snapshot(&mut c);
        assert_eq!(read.revision, published.revision);
        assert_eq!(mark_published(&mut c, &published), (true, false));
        let again = refresh_snapshot(&mut c);
        assert_eq!(mark_published(&mut c, &again), (false, false));
    }
}
