//! Tauri command layer. OWNER: lead.
//!
//! Every command validates its input, never accepts a path, executable or URL
//! from the page, and returns `CommandError { code, message }` on failure.
//! Native dialogs (folders, files, save locations) are opened here, in Rust.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};
use yehan_core::contract::*;
use yehan_core::flow::FlowInput;
use yehan_store::{Store, StoreError};

use crate::desktop;
use crate::entry;
use crate::finish;
use crate::runtime::{self, now_ms, Shared, UiEffect};
use crate::update::{self, Fetched};

type CmdResult<T> = Result<T, CommandError>;

fn err(code: &str, message: impl Into<String>) -> CommandError {
    CommandError {
        code: code.to_string(),
        message: message.into(),
    }
}

fn store_err(e: StoreError) -> CommandError {
    let message = match &e {
        StoreError::ReadOnly => {
            "数据来自更新版本的夜函，当前为只读模式，未做任何修改。".to_string()
        }
        StoreError::NotFound => "找不到该账号，它可能已被移除。".to_string(),
        StoreError::Invalid(m) => m.clone(),
        StoreError::Db(_) | StoreError::Io(_) => {
            tracing::error!(target: "yehan::commands", "store error: {e}");
            "本地数据暂时无法写入，请稍后重试，或在诊断中查看详情。".to_string()
        }
    };
    err(e.code(), message)
}

fn platform_err(e: yehan_platform::PlatformError) -> CommandError {
    tracing::warn!(target: "yehan::commands", "platform error: {e}");
    err("platform_error", e.to_string())
}

fn st(app: &AppHandle) -> tauri::State<'_, Shared> {
    app.state::<Shared>()
}

/// Run blocking work off the async workers; a panic becomes an error, not a dead button.
async fn blocking<T: Send + 'static>(
    app: &AppHandle,
    what: &'static str,
    f: impl FnOnce(&AppHandle) -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || f(&app))
        .await
        .map_err(|_| err("internal", what))?
}

/// Show one native file dialog, modal to the main window when that is on screen.
/// Blocking; worker threads only.
fn with_dialog<T>(
    app: &AppHandle,
    show: impl FnOnce(FileDialogBuilder<tauri::Wry>) -> T,
) -> CmdResult<T> {
    struct Open<'a>(tauri::State<'a, Shared>);
    impl Drop for Open<'_> {
        fn drop(&mut self) {
            self.0.dialog_open.store(false, Ordering::SeqCst);
        }
    }
    let state = st(app);
    if state.dialog_open.swap(true, Ordering::SeqCst) {
        return Err(err("busy", "已经打开了一个选择窗口，请先完成或关闭它。"));
    }
    let _open = Open(state);
    let mut dialog = app.dialog().file();
    if let Some(w) = app.get_webview_window(desktop::MAIN_WINDOW) {
        if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true) {
            dialog = dialog.set_parent(&w);
        }
    }
    Ok(show(dialog))
}

// ───────────────────────────── bootstrap ─────────────────────────────

#[tauri::command(rename_all = "snake_case")]
async fn bootstrap(app: AppHandle) -> CmdResult<Bootstrap> {
    let profiles = st(&app).store().list_profiles().map_err(store_err)?;
    let (health, settings, providers, data_dir, log_dir) = {
        let state = st(&app);
        let core = state.core();
        (
            core.health.clone(),
            core.settings.clone(),
            core.providers.clone(),
            state.paths.data_dir.display().to_string(),
            state.paths.log_dir.display().to_string(),
        )
    };
    Ok(Bootstrap {
        app: AppInfo {
            name: "夜函".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            build: env!("YEHAN_BUILD").to_string(),
            data_dir,
            log_dir,
        },
        health,
        settings,
        profiles,
        providers,
        snapshot: runtime::snapshot(&app),
        update: st(&app).updates.status(),
    })
}

#[tauri::command(rename_all = "snake_case")]
async fn get_snapshot(app: AppHandle) -> CmdResult<AppSnapshot> {
    Ok(runtime::snapshot(&app))
}

#[tauri::command(rename_all = "snake_case")]
async fn ui_ready(app: AppHandle, works: bool) -> CmdResult<()> {
    let news = match finish::page_opened(works) {
        finish::Next::Leave => {
            app.exit(1);
            return Ok(());
        }
        finish::Next::Go => None,
        finish::Next::Tell(tone, text) => Some((tone, text)),
    };
    desktop::ui_ready(&app);
    if let Some((tone, text)) = news {
        let _ = tauri::Emitter::emit(&app, runtime::EV_UI, &UiEffect::Notice { tone, text });
    }
    Ok(())
}

// ───────────────────────────── selection & login ─────────────────────────────

/// Resolve what the page asked for against the store (the page cannot invent
/// a profile, and a profile always dictates its own mode and channel).
fn normalize_selection(store: &Store, wanted: Selection) -> CmdResult<Selection> {
    match &wanted.profile_id {
        Some(id) => {
            let p = store.get_profile(id).map_err(store_err)?;
            if p.deleted_at.is_some() {
                return Err(err("profile_not_found", "找不到该账号，它可能已被移除。"));
            }
            if p.mode != wanted.mode {
                return Err(err("invalid_input", "账号与所选服务器类型不一致。"));
            }
            Ok(Selection {
                mode: p.mode,
                profile_id: Some(p.id),
                channel: p.channel,
            })
        }
        None => Ok(match wanted.mode {
            ServerMode::Official => Selection {
                mode: ServerMode::Official,
                profile_id: None,
                channel: None,
            },
            ServerMode::Channel => Selection {
                mode: ServerMode::Channel,
                profile_id: None,
                channel: wanted.channel,
            },
        }),
    }
}

#[tauri::command(rename_all = "snake_case")]
async fn select(app: AppHandle, selection: Selection) -> CmdResult<AppSnapshot> {
    choose(&app, selection)?;
    Ok(runtime::snapshot(&app))
}

fn choose(app: &AppHandle, selection: Selection) -> CmdResult<()> {
    {
        let state = st(app);
        let mut store = state.store();
        let normalized = normalize_selection(&store, selection)?;
        let settings = match store.record_selection(&normalized, now_ms()) {
            Ok(settings) => Some(settings),
            // Read-only data: keep the choice in memory for this session.
            Err(StoreError::ReadOnly) => None,
            Err(e) => return Err(store_err(e)),
        };
        let mut core = state.core();
        if let Some(settings) = settings {
            core.settings = settings;
        }
        core.set_selection(normalized);
    }
    runtime::publish(app);
    runtime::emit_settings(app);
    runtime::emit_profiles(app);
    Ok(())
}

fn begin_input(app: &AppHandle) -> CmdResult<FlowInput> {
    let state = st(app);
    let core = state.core();
    if core.selection.mode == ServerMode::Channel && core.selection.channel.is_none() {
        return Err(err("channel_required", "请先选择账号所属渠道。"));
    }
    Ok(FlowInput::Begin {
        network_check: core.settings.network_check,
    })
}

/// A new attempt needs a finished detection.
async fn settled_install(app: &AppHandle) -> CmdResult<()> {
    if runtime::wait_for_detection(app, Duration::from_secs(6)).await {
        Ok(())
    } else {
        Err(err("busy", "还在检测游戏位置，请稍候再试。"))
    }
}

/// A card on the wall: choose the account and sign it in, in one step. One that is already
/// playing or signing in comes to the front.
#[tauri::command(rename_all = "snake_case")]
async fn sign_in(app: AppHandle, selection: Selection) -> CmdResult<AppSnapshot> {
    settled_install(&app).await?;
    // No waiting from here on, or another card clicked meanwhile would take its place.
    choose(&app, selection)?;
    let input = begin_input(&app)?;
    if let Some(ui) = runtime::feed(&app, input) {
        let _ = tauri::Emitter::emit(&app, runtime::EV_UI, &ui);
    }
    Ok(runtime::snapshot(&app))
}

/// An account in the tray menu: choose it and sign it in, without the window. That opens only
/// if something has to be said.
pub fn login_from_tray(app: &AppHandle, id: ProfileId) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = begin_from_tray(&app, &id).await {
            tracing::warn!(target: "yehan::commands", "sign-in from the tray: {}", e.code);
            desktop::reveal_main(&app);
            let notice = UiEffect::Notice {
                tone: Tone::Error,
                text: e.message,
            };
            let _ = tauri::Emitter::emit(&app, runtime::EV_UI, &notice);
        }
    });
}

async fn begin_from_tray(app: &AppHandle, id: &str) -> CmdResult<()> {
    let profile = st(app).store().get_profile(id).map_err(store_err)?;
    let selection = Selection {
        mode: profile.mode,
        profile_id: Some(profile.id),
        channel: profile.channel,
    };
    choose(app, selection)?;
    settled_install(app).await?;
    runtime::feed_bg(app, begin_input(app)?);
    let failed = {
        let state = st(app);
        let mut core = state.core();
        core.from_tray = core.flow.login().request_id;
        runtime::tray_entry_failed(&mut core)
    };
    if failed {
        desktop::reveal_main(app);
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn cancel_login(app: AppHandle, request_id: RequestId) -> CmdResult<AppSnapshot> {
    let action = UserAction::Cancel;
    let request_id = Some(request_id);
    runtime::feed(&app, FlowInput::User { request_id, action });
    Ok(runtime::snapshot(&app))
}

#[derive(Serialize)]
struct ActionOutcome {
    snapshot: AppSnapshot,
    ui: Option<UiEffect>,
}

#[tauri::command(rename_all = "snake_case")]
async fn perform_action(
    app: AppHandle,
    action: UserAction,
    request_id: Option<RequestId>,
) -> CmdResult<ActionOutcome> {
    // These two start with the current selection, settings and installation. A button of an
    // outdated view goes to the state machine, which drops it.
    let input = if matches!(action, UserAction::ContinueLogin | UserAction::Retry) {
        settled_install(&app).await?;
        let shown = st(&app).core().flow.login().request_id;
        if request_id.is_some() && request_id != shown {
            FlowInput::User { request_id, action }
        } else {
            begin_input(&app)?
        }
    } else {
        FlowInput::User { request_id, action }
    };
    let ui = runtime::feed(&app, input);
    Ok(ActionOutcome {
        snapshot: runtime::snapshot(&app),
        ui,
    })
}

/// Bring one of the running clients to the front (多开).
#[tauri::command(rename_all = "snake_case")]
async fn focus_client(app: AppHandle, pid: u32) -> CmdResult<()> {
    let known = st(&app).core().flow.games().iter().any(|g| g.pid == pid);
    if !known {
        return Err(err("not_running", "这个游戏窗口已经关闭。"));
    }
    blocking(&app, "切换窗口时出错，请重试。", move |_| {
        if yehan_platform::focus_process_window(pid) {
            Ok(())
        } else {
            Err(err("no_window", "游戏窗口还没有出现，请稍候。"))
        }
    })
    .await
}

/// Remove the account NetEase's component remembers for a profile, or (without an id) for
/// logins without a profile. The next login asks for an account again.
#[tauri::command(rename_all = "snake_case")]
async fn forget_account(app: AppHandle, profile_id: Option<ProfileId>) -> CmdResult<()> {
    blocking(&app, "清除登录时出错，请重试。", move |app| {
        let state = st(app);
        if let Some(id) = &profile_id {
            state.store().get_profile(id).map_err(store_err)?;
        }
        if state.core().flow.in_use(profile_id.as_deref()) {
            return Err(err(
                "in_use",
                "这个账号正在使用，请先关闭它的游戏和登录窗口。",
            ));
        }
        let accounts = entry::accounts_dir(&state.paths.data_dir);
        entry::forget(&accounts, profile_id.as_deref()).map_err(|e| {
            tracing::warn!(target: "yehan::commands", "forget account failed: {e}");
            err("io", "暂时无法清除，请稍后重试。")
        })?;
        tracing::info!(target: "yehan::commands", "stored account removed");
        Ok(())
    })
    .await
}

// ───────────────────────────── profiles ─────────────────────────────

#[tauri::command(rename_all = "snake_case")]
async fn list_profiles(app: AppHandle) -> CmdResult<Vec<Profile>> {
    st(&app).store().list_profiles().map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn list_removed_profiles(app: AppHandle) -> CmdResult<Vec<Profile>> {
    st(&app).store().list_removed().map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn create_profile(app: AppHandle, input: ProfileInput) -> CmdResult<Profile> {
    let p = st(&app)
        .store()
        .create_profile(input, now_ms())
        .map_err(store_err)?;
    tracing::info!(target: "yehan::commands", "profile created ({:?})", p.mode);
    runtime::emit_profiles(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn profile_cards(app: AppHandle) -> CmdResult<Vec<ProfileCard>> {
    st(&app).store().cards().map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn set_profile_card(app: AppHandle, id: ProfileId, image: Option<String>) -> CmdResult<()> {
    let state = st(&app);
    let mut store = state.store();
    store.set_card(&id, image.as_deref()).map_err(store_err)
}

/// Which part of a background wider than its card is seen, in percent from the left.
#[tauri::command(rename_all = "snake_case")]
async fn set_card_position(app: AppHandle, id: ProfileId, position: u8) -> CmdResult<()> {
    st(&app)
        .store()
        .set_card_position(&id, position)
        .map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn update_profile(app: AppHandle, id: ProfileId, input: ProfileInput) -> CmdResult<Profile> {
    let (p, reselect) = {
        let state = st(&app);
        let mut store = state.store();
        let p = store
            .update_profile(&id, input, now_ms())
            .map_err(store_err)?;
        // If the selected profile changed mode/channel, the selection follows it.
        let current = state.core().selection.clone();
        let reselect = current.profile_id.as_deref() == Some(p.id.as_str())
            && (current.mode != p.mode || current.channel != p.channel);
        if reselect {
            let sel = Selection {
                mode: p.mode,
                profile_id: Some(p.id.clone()),
                channel: p.channel,
            };
            let settings = store.record_selection(&sel, now_ms());
            let mut core = state.core();
            if let Ok(settings) = settings {
                core.settings = settings;
            }
            core.set_selection(sel);
        }
        (p, reselect)
    };
    if reselect {
        runtime::emit_settings(&app);
    }
    runtime::emit_profiles(&app);
    runtime::publish(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn remove_profile(app: AppHandle, id: ProfileId) -> CmdResult<Profile> {
    let p = {
        let state = st(&app);
        let mut store = state.store();
        if state.core().flow.plays(&id) {
            return Err(err(
                "in_use",
                "这个账号的游戏还在运行，请先关闭游戏再移除。",
            ));
        }
        let p = store.remove_profile(&id, now_ms()).map_err(store_err)?;
        let current = state.core().selection.clone();
        // Keep the tab; fall back to a guest selection on the same channel.
        let fallback = (current.profile_id.as_deref() == Some(id.as_str())).then(|| Selection {
            mode: current.mode,
            profile_id: None,
            channel: current
                .channel
                .filter(|_| current.mode == ServerMode::Channel),
        });
        if let Some(sel) = &fallback {
            if let Err(e) = store.record_selection(sel, now_ms()) {
                tracing::warn!(target: "yehan::commands", "record selection failed: {e}");
            }
        }
        let settings = store.settings();
        let mut core = state.core();
        if let Ok(settings) = settings {
            core.settings = settings;
        }
        if let Some(sel) = fallback {
            core.set_selection(sel);
        }
        p
    };
    tracing::info!(target: "yehan::commands", "profile removed (soft, restorable)");
    // Also closes its login window.
    runtime::feed(&app, FlowInput::ProfileRemoved { profile_id: id });
    runtime::emit_profiles(&app);
    runtime::emit_settings(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn restore_profile(app: AppHandle, id: ProfileId) -> CmdResult<Profile> {
    let p = st(&app)
        .store()
        .restore_profile(&id, now_ms())
        .map_err(store_err)?;
    runtime::emit_profiles(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn reorder_profiles(app: AppHandle, ids: Vec<ProfileId>) -> CmdResult<()> {
    st(&app).store().reorder(&ids).map_err(store_err)?;
    runtime::emit_profiles(&app);
    Ok(())
}

// ───────────────────────────── settings & install ─────────────────────────────

#[tauri::command(rename_all = "snake_case")]
async fn get_settings(app: AppHandle) -> CmdResult<Settings> {
    Ok(st(&app).core().settings.clone())
}

#[tauri::command(rename_all = "snake_case")]
async fn update_settings(app: AppHandle, patch: SettingsPatch) -> CmdResult<Settings> {
    let settings = {
        let state = st(&app);
        let mut store = state.store();
        let settings = store.update_settings(patch).map_err(store_err)?;
        state.core().settings = settings.clone();
        settings
    };
    runtime::settings_changed(&app);
    Ok(settings)
}

/// Store the game folder; memory and disk change together.
fn save_game_dir(app: &AppHandle, dir: Option<&str>) -> CmdResult<()> {
    let state = st(app);
    let mut store = state.store();
    let settings = store.set_game_dir(dir).map_err(store_err)?;
    state.core().settings = settings;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn choose_game_dir(app: AppHandle) -> CmdResult<Option<InstallationReport>> {
    blocking(&app, "校验所选位置时出错，请重试。", |app| {
        let picked = with_dialog(app, |d| {
            d.set_title("选择第五人格安装位置（包含 dwrg.exe 的文件夹）")
                .blocking_pick_folder()
        })?;
        let Some(dir) = picked.and_then(|p| p.into_path().ok()) else {
            return Ok(None);
        };
        let report = yehan_platform::validate_game_dir(&dir);
        // `Running` is a valid folder too: the game may be open while the user picks it.
        if runtime::is_usable(report.status) {
            save_game_dir(app, report.game_dir.as_deref())?;
            let token = runtime::begin_detection(app);
            runtime::apply_install(app, token, report.clone());
            runtime::emit_settings(app);
        } else {
            tracing::info!(target: "yehan::commands", "picked folder rejected: {:?}", report.issues);
        }
        Ok(Some(report))
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn clear_game_dir(app: AppHandle) -> CmdResult<InstallationReport> {
    save_game_dir(&app, None)?;
    runtime::emit_settings(&app);
    redetect_installation(app).await
}

#[tauri::command(rename_all = "snake_case")]
async fn redetect_installation(app: AppHandle) -> CmdResult<InstallationReport> {
    blocking(&app, "检测游戏位置时出错，请重试。", |app| {
        Ok(runtime::detect_and_apply(app))
    })
    .await
}

// ───────────────────────────── diagnostics & data ─────────────────────────────

/// Paths leave the app through the diagnostics (export, copy): hide the account name.
/// `redact` knows `X:\Users\<name>`; a relocated profile folder is handled here.
fn private_path(path: String, profile_dir: Option<&str>) -> String {
    let profile_dir = profile_dir.map(|d| d.trim_end_matches('\\')).unwrap_or("");
    let path = match path.get(..profile_dir.len()) {
        Some(head)
            if !profile_dir.is_empty()
                && head.to_lowercase() == profile_dir.to_lowercase()
                && matches!(path.as_bytes().get(profile_dir.len()), None | Some(b'\\')) =>
        {
            format!("%USERPROFILE%{}", &path[profile_dir.len()..])
        }
        _ => path,
    };
    yehan_diag::redact(&path).into_owned()
}

fn build_report(app: &AppHandle) -> DiagnosticsReport {
    let scale_factor = app
        .get_webview_window(desktop::MAIN_WINDOW)
        .and_then(|w| w.scale_factor().ok());
    let profile_count = st(app).store().list_profiles().map(|l| l.len());
    let (mut install, network, health, providers_summary, log_dir) = {
        let state = st(app);
        let core = state.core();
        (
            core.install.clone(),
            core.network,
            core.health.clone(),
            core.providers
                .iter()
                .map(|p| (p.display_name.clone(), p.verification))
                .collect::<Vec<_>>(),
            state.paths.log_dir.clone(),
        )
    };
    let profile_dir = std::env::var("USERPROFILE").ok();
    for path in [&mut install.game_dir, &mut install.exe_path] {
        *path = path.take().map(|p| private_path(p, profile_dir.as_deref()));
    }
    DiagnosticsReport {
        env: EnvInfo {
            app_version: format!("{} ({})", env!("CARGO_PKG_VERSION"), env!("YEHAN_BUILD")),
            os: yehan_platform::os_description(),
            webview2: yehan_platform::webview2_version(),
            arch: std::env::consts::ARCH.to_string(),
            scale_factor,
        },
        install,
        network,
        health,
        profile_count: profile_count.unwrap_or(0),
        providers_summary,
        recent: yehan_diag::recent_lines(&log_dir, 200),
    }
}

#[tauri::command(rename_all = "snake_case")]
async fn diagnostics(app: AppHandle) -> CmdResult<DiagnosticsReport> {
    blocking(&app, "无法生成诊断信息，请重试。", |app| {
        Ok(build_report(app))
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn export_diagnostics(app: AppHandle) -> CmdResult<Option<String>> {
    blocking(&app, "导出诊断包时出错，请重试。", |app| {
        let name = format!("夜函诊断-{}.zip", now_ms());
        let picked = with_dialog(app, |d| {
            d.set_title("导出诊断包")
                .set_file_name(&name)
                .add_filter("ZIP 压缩包", &["zip"])
                .blocking_save_file()
        })?;
        let Some(dest) = picked.and_then(|p| p.into_path().ok()) else {
            return Ok(None);
        };
        let report = build_report(app);
        let log_dir = st(app).paths.log_dir.clone();
        let written = yehan_diag::export_bundle(&log_dir, &report, &dest).map_err(|e| {
            tracing::warn!(target: "yehan::commands", "export failed: {e}");
            err("export_failed", "诊断包没有写入成功，请换一个位置重试。")
        })?;
        tracing::info!(target: "yehan::commands", "diagnostics exported");
        Ok(Some(written.display().to_string()))
    })
    .await
}

#[derive(serde::Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "snake_case")]
enum FolderKind {
    Data,
    Logs,
    Game,
    Backups,
}

#[tauri::command(rename_all = "snake_case")]
async fn open_folder(app: AppHandle, kind: FolderKind) -> CmdResult<()> {
    let path: Option<PathBuf> = {
        let state = st(&app);
        match kind {
            FolderKind::Data => Some(state.paths.data_dir.clone()),
            FolderKind::Logs => Some(state.paths.log_dir.clone()),
            FolderKind::Backups => Some(state.store().backup_dir()),
            FolderKind::Game => state.core().install.game_dir.clone().map(PathBuf::from),
        }
    };
    let Some(path) = path else {
        return Err(err("not_found", "还没有可打开的游戏位置。"));
    };
    blocking(&app, "无法打开文件夹，请重试。", move |_| {
        // Only our own folders are ever created.
        if matches!(kind, FolderKind::Logs | FolderKind::Backups) {
            let _ = std::fs::create_dir_all(&path);
        }
        yehan_platform::reveal_in_explorer(&path).map_err(platform_err)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn list_backups(app: AppHandle) -> CmdResult<Vec<BackupInfo>> {
    blocking(&app, "无法读取备份列表，请重试。", |app| {
        st(app).store().list_backups().map_err(store_err)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn backup_now(app: AppHandle) -> CmdResult<BackupInfo> {
    blocking(&app, "备份时出错，请重试。", |app| {
        st(app)
            .store()
            .backup_now("manual", now_ms())
            .map_err(store_err)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn restore_backup(app: AppHandle, file_name: String) -> CmdResult<DataHealth> {
    blocking(&app, "恢复备份时出错，请重试。", move |app| {
        let health = {
            let state = st(app);
            let mut store = state.store();
            let health = store
                .restore_backup(&file_name, now_ms())
                .map_err(store_err)?;
            let settings = store.settings().unwrap_or_default();
            let selection = store.restore_selection().unwrap_or_default();
            let mut core = state.core();
            core.health = health.clone();
            core.settings = settings;
            // What the backup says about running clients is outdated: `publish` writes it anew.
            core.saved_clients = store.running();
            core.set_selection(selection);
            health
        };
        tracing::info!(target: "yehan::commands", "backup restored");
        runtime::publish(app);
        runtime::settings_changed(app);
        runtime::emit_profiles(app);
        // The backup may name another game folder.
        runtime::redetect(app.clone());
        Ok(health)
    })
    .await
}

/// Ending of the files that take the accounts to another computer.
const ACCOUNTS_FILE: &str = "yehan";
/// Far above any real file: a hundred accounts with the largest pictures.
const ACCOUNTS_FILE_MAX: u64 = 200 * 1024 * 1024;

/// Write the accounts to a file of the user's choice. `None`: cancelled.
#[tauri::command(rename_all = "snake_case")]
async fn export_accounts(app: AppHandle, name: String) -> CmdResult<Option<ExportResult>> {
    // A suggestion for the dialog, never a path.
    if name.chars().count() > 80 || name.contains(['/', '\\', ':']) {
        return Err(err("invalid_input", "文件名无效。"));
    }
    blocking(&app, "导出时出错，请重试。", move |app| {
        let (text, accounts) = st(app)
            .store()
            .export_accounts(now_ms())
            .map_err(store_err)?;
        if accounts == 0 {
            return Err(err("invalid_input", "还没有账号可以导出。"));
        }
        let picked = with_dialog(app, |d| {
            d.set_title("导出账号")
                .set_file_name(&name)
                .add_filter("夜函账号文件", &[ACCOUNTS_FILE])
                .blocking_save_file()
        })?;
        let Some(dest) = picked.and_then(|p| p.into_path().ok()) else {
            return Ok(None);
        };
        std::fs::write(&dest, text).map_err(|e| {
            tracing::warn!(target: "yehan::commands", "accounts not exported: {}", e.kind());
            err("export_failed", "文件没有写入成功，请换一个位置重试。")
        })?;
        tracing::info!(target: "yehan::commands", accounts, "accounts exported");
        Ok(Some(ExportResult {
            path: dest.display().to_string(),
            accounts,
        }))
    })
    .await
}

/// Add the accounts of a file written by `export_accounts`. `None`: cancelled.
#[tauri::command(rename_all = "snake_case")]
async fn import_accounts(app: AppHandle) -> CmdResult<Option<ImportResult>> {
    blocking(&app, "导入时出错，请重试。", |app| {
        let picked = with_dialog(app, |d| {
            d.set_title("选择夜函导出的账号文件")
                .add_filter("夜函账号文件", &[ACCOUNTS_FILE])
                .blocking_pick_file()
        })?;
        let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
            return Ok(None);
        };
        let unreadable = |e: std::io::Error| {
            tracing::warn!(target: "yehan::commands", "accounts not read: {}", e.kind());
            err("import_failed", "无法读取这个文件，请检查后重试。")
        };
        if std::fs::metadata(&path).map_err(unreadable)?.len() > ACCOUNTS_FILE_MAX {
            return Err(err(
                "invalid_input",
                "这个文件太大，不是夜函导出的账号文件。",
            ));
        }
        let bytes = std::fs::read(&path).map_err(unreadable)?;
        let result = st(app)
            .store()
            .import_accounts(&String::from_utf8_lossy(&bytes), now_ms())
            .map_err(store_err)?;
        tracing::info!(target: "yehan::commands", ?result, "accounts imported");
        if result.added > 0 {
            runtime::emit_profiles(app);
        }
        Ok(Some(result))
    })
    .await
}

#[derive(Serialize)]
struct UpdatePackageResult {
    status: &'static str,
}

#[tauri::command(rename_all = "snake_case")]
async fn install_update_package(app: AppHandle) -> CmdResult<UpdatePackageResult> {
    nobody_enters(&app)?;
    let picked = blocking(&app, "无法打开选择窗口，请重试。", |app| {
        with_dialog(app, |d| {
            d.set_title("选择夜函安装包")
                .add_filter("夜函安装包", &["exe"])
                .blocking_pick_file()
        })
    })
    .await?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(UpdatePackageResult {
            status: "cancelled",
        });
    };
    install_from(&app, path).await?;
    Ok(UpdatePackageResult { status: "started" })
}

fn nobody_enters(app: &AppHandle) -> CmdResult<()> {
    if st(app).core().flow.any_entering() {
        Err(err("busy", "有账号正在登录，请等它进入游戏后再更新。"))
    } else {
        Ok(())
    }
}

/// Check the installer, make a backup, end the helper processes, start it and leave.
async fn install_from(app: &AppHandle, path: PathBuf) -> CmdResult<()> {
    let check = path.clone();
    let strings = blocking(app, "无法读取安装包信息。", move |_| {
        // The program itself bears the same name.
        let installer = yehan_platform::is_installer(&check);
        Ok(yehan_platform::exe_version_strings(&check).filter(|_| installer))
    })
    .await?;
    let is_ours = strings
        .as_ref()
        .and_then(|s| s.product_name.as_deref())
        .is_some_and(|n| n.trim() == "夜函");
    if !is_ours {
        return Err(err("not_installer", "所选文件不是夜函安装包。"));
    }
    ready_to_leave(app).await?;
    tracing::info!(
        target: "yehan::commands",
        "starting update package (version {:?})",
        strings.and_then(|s| s.product_version)
    );
    blocking(app, "无法启动安装包。", move |_| {
        yehan_platform::launch_installer(&path).map_err(platform_err)
    })
    .await?;
    leave(app);
    Ok(())
}

/// Let the finisher put the staged files in place and leave.
async fn switch_over(app: &AppHandle, version: String, files: Vec<String>) -> CmdResult<()> {
    ready_to_leave(app).await?;
    tracing::info!(target: "yehan::commands", "switching to {version}: {files:?}");
    blocking(app, "无法启动更新。", move |_| {
        finish::hand_over(&version, files).map_err(|e| {
            tracing::warn!(target: "yehan::commands", "finisher not started: {e}");
            err("launch_failed", "无法启动更新，请重试。")
        })
    })
    .await?;
    leave(app);
    Ok(())
}

/// Everything that has to be done before the program file is replaced.
async fn ready_to_leave(app: &AppHandle) -> CmdResult<()> {
    nobody_enters(app)?;
    // Keep a pre-update copy of the data so a rollback can restore it.
    blocking(app, "更新前备份时出错，请重试。", |app| {
        let state = st(app);
        let store = state.store();
        if !store.is_read_only() {
            if let Err(e) = store.backup_now("pre-update", now_ms()) {
                tracing::warn!(target: "yehan::commands", "pre-update backup failed: {e}");
            }
        }
        drop(store);
        if entry::close(app) {
            Ok(())
        } else {
            tracing::warn!(target: "yehan::commands", "helper processes still running");
            Err(err("busy", "登录服务还没有结束，请稍后再试。"))
        }
    })
    .await
}

/// Give the response time to reach the page, then exit so that files can be replaced.
fn leave(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ =
            tauri::async_runtime::spawn_blocking(|| std::thread::sleep(Duration::from_millis(400)))
                .await;
        handle.exit(0);
    });
}

/// Look for a newer version now. The answer comes as an event.
#[tauri::command(rename_all = "snake_case")]
async fn check_update(app: AppHandle) -> CmdResult<()> {
    blocking(&app, "检查更新时出错，请重试。", |app| {
        update::check(app, true);
        Ok(())
    })
    .await
}

/// Fetch the version on offer and install it. Progress and problems come as events.
#[tauri::command(rename_all = "snake_case")]
async fn start_update(app: AppHandle) -> CmdResult<()> {
    nobody_enters(&app)?;
    let fetched = blocking(&app, "下载更新时出错，请重试。", |app| {
        Ok(update::download(app))
    })
    .await?;
    let installed = match fetched {
        None => return Ok(()),
        Some(Fetched::Installer(path)) => install_from(&app, path).await,
        Some(Fetched::Staged { version, files }) => {
            let done = switch_over(&app, version, files).await;
            if done.is_err() {
                let _ = blocking(&app, "", |_| {
                    finish::unstage();
                    Ok(())
                })
                .await;
            }
            done
        }
    };
    if let Err(e) = &installed {
        update::offer(&app, Some(e.message.clone()));
    }
    installed
}

#[tauri::command(rename_all = "snake_case")]
async fn cancel_update(app: AppHandle) -> CmdResult<()> {
    update::cancel(&app);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn open_release_page(app: AppHandle) -> CmdResult<()> {
    let page = update::page(&app).ok_or_else(|| err("not_found", "还没有发布页。"))?;
    blocking(&app, "无法打开网页。", move |_| {
        yehan_platform::open_allowed_url(&page).map_err(platform_err)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn open_official_site() -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(|| {
        yehan_platform::open_allowed_url("https://id5.163.com/")
    })
    .await
    .map_err(|_| err("internal", "无法打开网页。"))?
    .map_err(platform_err)
}

/// The notice about the end of a channel.
#[tauri::command(rename_all = "snake_case")]
async fn open_closing_page(app: AppHandle, channel: ChannelId) -> CmdResult<()> {
    let page = yehan_core::providers::closing_page(channel)
        .ok_or_else(|| err("not_found", "这个渠道没有停运公告。"))?;
    blocking(&app, "无法打开网页。", move |_| {
        yehan_platform::open_allowed_url(page).map_err(platform_err)
    })
    .await
}

// ───────────────────────────── window ─────────────────────────────

fn window_err(e: tauri::Error) -> CommandError {
    tracing::warn!(target: "yehan::commands", "window operation failed: {e}");
    err("window", "窗口操作没有完成，请重试。")
}

#[tauri::command(rename_all = "snake_case")]
async fn window_minimize(app: AppHandle) -> CmdResult<()> {
    if let Some(w) = app.get_webview_window(desktop::MAIN_WINDOW) {
        w.minimize().map_err(window_err)?;
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn window_toggle_maximize(app: AppHandle) -> CmdResult<()> {
    if let Some(w) = app.get_webview_window(desktop::MAIN_WINDOW) {
        let maximized = w.is_maximized().unwrap_or(false);
        let r = if maximized {
            w.unmaximize()
        } else {
            w.maximize()
        };
        r.map_err(window_err)?;
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn window_close(app: AppHandle) -> CmdResult<()> {
    desktop::request_close(&app);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn quit_app(app: AppHandle) -> CmdResult<()> {
    desktop::quit(&app);
    Ok(())
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        bootstrap,
        get_snapshot,
        ui_ready,
        select,
        sign_in,
        cancel_login,
        perform_action,
        focus_client,
        forget_account,
        list_profiles,
        list_removed_profiles,
        create_profile,
        update_profile,
        profile_cards,
        set_profile_card,
        set_card_position,
        remove_profile,
        restore_profile,
        reorder_profiles,
        get_settings,
        update_settings,
        choose_game_dir,
        clear_game_dir,
        redetect_installation,
        diagnostics,
        export_diagnostics,
        open_folder,
        list_backups,
        backup_now,
        restore_backup,
        export_accounts,
        import_accounts,
        install_update_package,
        check_update,
        start_update,
        cancel_update,
        open_release_page,
        open_official_site,
        open_closing_page,
        window_minimize,
        window_toggle_maximize,
        window_close,
        quit_app,
    ]
}

#[cfg(test)]
mod tests {
    use super::private_path;

    #[test]
    fn diagnostics_paths_hide_the_account_name() {
        let p = |s: &str, home: &str| private_path(s.to_string(), Some(home));
        assert_eq!(
            p(r"C:\Users\Zhang San\Games\dwrg.exe", r"E:\x"),
            r"C:\Users\<user>\Games\dwrg.exe"
        );
        // Relocated profile folder, other letter case.
        assert_eq!(
            p(r"d:\用户\张三\游戏\dwrg.exe", r"D:\用户\张三"),
            r"%USERPROFILE%\游戏\dwrg.exe"
        );
        // Only whole components match.
        assert_eq!(
            p(r"D:\用户\张三丰\dwrg.exe", r"D:\用户\张三"),
            r"D:\用户\张三丰\dwrg.exe"
        );
        assert_eq!(p(r"D:\FeverApps\dwrg2", ""), r"D:\FeverApps\dwrg2");
    }
}
