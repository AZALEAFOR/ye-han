//! Workflow driver. OWNER: lead.
//!
//! The pure state machine (`yehan_core::flow::LoginFlow`) decides; this module
//! executes its `Effect`s with the Windows layer, feeds results back as
//! `FlowInput`s, and publishes `AppSnapshot`s to the UI.
//!
//! Concurrency rules
//! - All mutable state lives in `Core` behind one `Mutex`. It is held only for
//!   short, non-blocking sections and NEVER across a platform call or an await.
//! - Blocking Windows calls (launch, focus, signature checks, network probe,
//!   install detection) run on `spawn_blocking` / dedicated threads.
//! - Every asynchronous result re-enters through `feed`, so late results are
//!   filtered by the state machine's request ids.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use yehan_core::contract::*;
use yehan_core::flow::{status_line, Effect, FlowInput, LaunchKind, LoginFlow};
use yehan_core::providers;
use yehan_diag::LogGuard;
use yehan_platform::GameMonitor;
use yehan_store::Store;

use crate::{commands, desktop};

pub const EV_STATE: &str = "yehan://state";
pub const EV_UI: &str = "yehan://ui";
pub const EV_PROFILES: &str = "yehan://profiles";
pub const EV_SETTINGS: &str = "yehan://settings";

/// Soft-deleted profiles are purged after this many days.
const PURGE_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;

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
    ShowSteps { provider_id: String },
}

pub struct Paths {
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

pub struct Core {
    pub store: Store,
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
}

pub struct Shared {
    core: Mutex<Core>,
    pub paths: Paths,
    monitor: Mutex<Option<GameMonitor>>,
    log_guard: Mutex<Option<LogGuard>>,
    exiting: Arc<AtomicBool>,
}

impl Shared {
    pub fn core(&self) -> MutexGuard<'_, Core> {
        // A panic while holding the lock must not brick the app: recover the data.
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn shared(app: &AppHandle) -> tauri::State<'_, Shared> {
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
        platform: PlatformReport {
            status: PlatformStatus::Missing,
            launcher_path: None,
            protocol_registered: false,
            game_id: yehan_platform::IDV_GAME_ID,
        },
        checked_at: now_ms(),
    }
}

// ───────────────────────────── snapshot & publish ─────────────────────────────

fn build_snapshot(core: &Core) -> AppSnapshot {
    let login = core.flow.login();
    let game = core.flow.game();
    let mut install = core.install.clone();
    if install.status == InstallStatus::Ready
        && matches!(game.run, GameRunState::Running | GameRunState::Starting)
    {
        install.status = InstallStatus::Running;
    }
    let (status_tone, status_text) = status_line(&install, &game, &login, core.network);
    AppSnapshot {
        revision: core.revision,
        selection: core.selection.clone(),
        login,
        game,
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
    refresh_snapshot(&mut core).0
}

/// Rebuild; bump revision only when something changed. Returns (snapshot, changed, previous).
fn refresh_snapshot(core: &mut Core) -> (AppSnapshot, bool, Option<AppSnapshot>) {
    let mut snap = build_snapshot(core);
    let changed = match &core.last {
        Some(prev) => !same_ignoring_revision(prev, &snap),
        None => true,
    };
    if changed {
        core.revision += 1;
        snap.revision = core.revision;
        let prev = core.last.replace(snap.clone());
        (snap, true, prev)
    } else {
        (core.last.clone().unwrap_or(snap), false, None)
    }
}

/// Emit the snapshot if it changed and apply window side effects of phase changes.
pub fn publish(app: &AppHandle) -> AppSnapshot {
    let state = shared(app);
    let (snap, changed, prev, tray_after_launch) = {
        let mut core = state.core();
        let (snap, changed, prev) = refresh_snapshot(&mut core);
        (snap, changed, prev, core.settings.tray_after_launch)
    };
    if changed {
        if let Err(e) = app.emit(EV_STATE, &snap) {
            tracing::warn!(target: "yehan::runtime", "emit state failed: {e}");
        }
        // 「启动游戏后隐藏到托盘」: hide once the client window is up for the current request.
        let entered_client = snap.login.phase == LoginPhase::AwaitingClient
            && prev
                .as_ref()
                .map(|p| p.login.phase != LoginPhase::AwaitingClient)
                .unwrap_or(true);
        if tray_after_launch && entered_client && desktop::tray_available(app) {
            desktop::hide_to_tray(app);
        }
    }
    snap
}

pub fn emit_profiles(app: &AppHandle) {
    let list = {
        let state = shared(app);
        let core = state.core();
        core.store.list_profiles()
    };
    match list {
        Ok(list) => {
            let _ = app.emit(EV_PROFILES, &list);
        }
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
fn feed_bg(app: &AppHandle, input: FlowInput) {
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
            Effect::Launch { request_id, kind } => {
                let app = app.clone();
                let exe = shared(&app).core().install.exe_path.clone();
                tauri::async_runtime::spawn(async move {
                    let result = tauri::async_runtime::spawn_blocking(move || match kind {
                        LaunchKind::Platform => {
                            yehan_platform::launch_via_platform(yehan_platform::IDV_GAME_ID)
                                .map(|_| None)
                        }
                        LaunchKind::Direct => match exe {
                            Some(exe) => yehan_platform::launch_direct(Path::new(&exe)).map(Some),
                            None => Err(yehan_platform::PlatformError::GameMissing),
                        },
                    })
                    .await;
                    let ok = match result {
                        Ok(Ok(pid)) => {
                            tracing::info!(target: "yehan::runtime", "launch {kind:?} ok (pid {pid:?})");
                            true
                        }
                        Ok(Err(e)) => {
                            tracing::warn!(target: "yehan::runtime", "launch {kind:?} failed: {e}");
                            false
                        }
                        Err(e) => {
                            tracing::error!(target: "yehan::runtime", "launch task panicked: {e}");
                            false
                        }
                    };
                    feed_bg(
                        &app,
                        FlowInput::LaunchResult {
                            request_id,
                            kind,
                            ok,
                        },
                    );
                });
            }
            Effect::FocusGame => {
                let pid = shared(app).core().flow.game().pid;
                if let Some(pid) = pid {
                    tauri::async_runtime::spawn_blocking(move || {
                        if !yehan_platform::focus_process_window(pid) {
                            tracing::info!(target: "yehan::runtime", "game window not found for focus");
                        }
                    });
                }
            }
            Effect::FocusPlatform => {
                let platform = shared(app).core().install.platform.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if !yehan_platform::focus_platform_window(&platform) {
                        tracing::info!(target: "yehan::runtime", "platform window not found for focus");
                    }
                });
            }
            Effect::RecordConfirmed { profile_id, at } => {
                let res = shared(app).core().store.mark_confirmed(&profile_id, at);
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

fn effect_name(e: &Effect) -> &'static str {
    match e {
        Effect::ProbeNetwork { .. } => "probe_network",
        Effect::Launch { .. } => "launch",
        Effect::FocusGame => "focus_game",
        Effect::FocusPlatform => "focus_platform",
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
    tauri::async_runtime::spawn(async move {
        let configured = shared(&app).core().settings.game_dir.clone();
        let report = tauri::async_runtime::spawn_blocking(move || {
            yehan_platform::detect_installation(configured.as_deref().map(Path::new))
        })
        .await;
        match report {
            Ok(report) => apply_install(&app, report),
            Err(e) => tracing::error!(target: "yehan::runtime", "detection task failed: {e}"),
        }
    });
}

/// Store a new installation report, retarget the monitor and inform the flow.
pub fn apply_install(app: &AppHandle, report: InstallationReport) {
    tracing::info!(
        target: "yehan::runtime",
        "install: {:?} via {:?}, platform {:?}, issues {:?}",
        report.status,
        report.source,
        report.platform.status,
        report.issues
    );
    let (exe, observe) = {
        let state = shared(app);
        let mut core = state.core();
        core.install = report.clone();
        core.install_detected = true;
        (
            report
                .exe_path
                .clone()
                .filter(|_| report.status == InstallStatus::Ready)
                .map(PathBuf::from),
            core.settings.observe_client_log,
        )
    };
    retarget_monitor(app, exe, observe);
    feed_bg(app, FlowInput::InstallChanged(report));
}

fn retarget_monitor(app: &AppHandle, exe: Option<PathBuf>, observe: bool) {
    let state = shared(app);
    let mut slot = state.monitor.lock().unwrap_or_else(|e| e.into_inner());
    match slot.as_ref() {
        Some(m) => m.set_target(exe, observe),
        None => {
            let handle = app.clone();
            let exiting = state.exiting.clone();
            let sink = Box::new(move |ev: GameEvent| {
                if exiting.load(Ordering::SeqCst) {
                    return;
                }
                feed_bg(&handle, FlowInput::Game(ev));
            });
            *slot = Some(GameMonitor::start(exe, observe, sink));
        }
    }
}

/// Re-apply settings that affect running services.
pub fn settings_changed(app: &AppHandle) {
    let (close_to_tray, exe, observe) = {
        let state = shared(app);
        let core = state.core();
        let exe = core
            .install
            .exe_path
            .clone()
            .filter(|_| core.install.status == InstallStatus::Ready)
            .map(PathBuf::from);
        (
            core.settings.close_behavior == CloseBehavior::Tray,
            exe,
            core.settings.observe_client_log,
        )
    };
    desktop::set_close_to_tray(app, close_to_tray);
    if shared(app).core().install_detected {
        retarget_monitor(app, exe, observe);
    }
    emit_settings(app);
}

/// Block (on a worker) until the first detection finished, at most `timeout`.
pub async fn wait_for_detection(app: &AppHandle, timeout: Duration) {
    let app = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let start = std::time::Instant::now();
        while !shared(&app).core().install_detected && start.elapsed() < timeout {
            std::thread::sleep(Duration::from_millis(40));
        }
    })
    .await;
}

// ───────────────────────────── startup ─────────────────────────────

fn init(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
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
    tracing::info!(
        target: "yehan::runtime",
        "夜函 {} ({}) starting",
        env!("CARGO_PKG_VERSION"),
        env!("YEHAN_BUILD")
    );

    let (mut store, health) = match Store::open(&paths.data_dir) {
        Ok(v) => v,
        Err(e) => {
            yehan_platform::native_error_box(
                "夜函无法启动",
                &format!("无法打开本地数据目录。\n\n{e}\n\n请检查磁盘空间与权限后重试。"),
            );
            return Err(Box::new(e));
        }
    };
    tracing::info!(target: "yehan::runtime", "data health: {health:?}");
    if !store.is_read_only() {
        match store.purge_removed(now_ms() - PURGE_AFTER_MS) {
            Ok(n) if n > 0 => {
                tracing::info!(target: "yehan::runtime", "purged {n} removed profiles")
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(target: "yehan::runtime", "purge failed: {e}"),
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

    let core = Core {
        store,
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
    };
    app.manage(Shared {
        core: Mutex::new(core),
        paths,
        monitor: Mutex::new(None),
        log_guard: Mutex::new(log_guard),
        exiting: Arc::new(AtomicBool::new(false)),
    });

    let handle = app.handle().clone();
    desktop::set_close_to_tray(&handle, settings.close_behavior == CloseBehavior::Tray);
    redetect(handle.clone());
    start_ticker(handle);
    Ok(())
}

/// ~1 s heartbeat for stall detection; only feeds while a request is active.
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
                let active = shared(&app).core().flow.active_request().is_some();
                if active {
                    feed_bg(&app, FlowInput::Tick);
                }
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
        m.stop();
    }
    // Dropping the guard flushes the log writer.
    let guard = state
        .log_guard
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    drop(guard);
}

pub fn run_app() {
    let builder = desktop::register_single_instance(tauri::Builder::default());
    let built = builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(commands::handler())
        .setup(|app| {
            desktop::setup(app)?;
            init(app)?;
            Ok(())
        })
        .build(tauri::generate_context!());

    match built {
        Ok(app) => app.run(|handle, event| {
            if let RunEvent::Exit = event {
                shutdown(handle);
            }
        }),
        Err(e) => {
            yehan_platform::native_error_box(
                "夜函无法启动",
                &format!("窗口初始化失败。\n\n{e}\n\n如果问题持续，请重新安装夜函或 Microsoft Edge WebView2 运行时。"),
            );
        }
    }
}
