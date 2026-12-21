//! Tauri command layer. OWNER: lead.
//!
//! Every command validates its input, never accepts a path, executable or URL
//! from the page, and returns `CommandError { code, message }` on failure.
//! Native dialogs (folders, files, save locations) are opened here, in Rust.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use yehan_core::contract::*;
use yehan_core::flow::FlowInput;
use yehan_store::StoreError;

use crate::desktop;
use crate::runtime::{self, now_ms, Shared, UiEffect};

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
        StoreError::NotFound => "找不到该档案，它可能已被移除。".to_string(),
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

// ───────────────────────────── bootstrap ─────────────────────────────

#[tauri::command(rename_all = "snake_case")]
async fn bootstrap(app: AppHandle) -> CmdResult<Bootstrap> {
    let (health, settings, profiles, providers, data_dir, log_dir) = {
        let state = st(&app);
        let core = state.core();
        (
            core.health.clone(),
            core.settings.clone(),
            core.store.list_profiles().map_err(store_err)?,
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
    })
}

#[tauri::command(rename_all = "snake_case")]
async fn get_snapshot(app: AppHandle) -> CmdResult<AppSnapshot> {
    Ok(runtime::snapshot(&app))
}

#[tauri::command(rename_all = "snake_case")]
async fn ui_ready(app: AppHandle) -> CmdResult<()> {
    desktop::ui_ready(&app);
    Ok(())
}

// ───────────────────────────── selection & login ─────────────────────────────

/// Resolve what the page asked for against the store (the page cannot invent
/// a profile, and a profile always dictates its own mode and channel).
fn normalize_selection(core: &runtime::Core, wanted: Selection) -> CmdResult<Selection> {
    match &wanted.profile_id {
        Some(id) => {
            let p = core.store.get_profile(id).map_err(store_err)?;
            if p.deleted_at.is_some() {
                return Err(err("profile_not_found", "找不到该档案，它可能已被移除。"));
            }
            if p.mode != wanted.mode {
                return Err(err("invalid_input", "档案与所选服务器类型不一致。"));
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
    let normalized = {
        let state = st(&app);
        let mut core = state.core();
        let normalized = normalize_selection(&core, selection)?;
        match core.store.record_selection(&normalized, now_ms()) {
            Ok(settings) => core.settings = settings,
            // Read-only data: keep the choice in memory for this session.
            Err(StoreError::ReadOnly) => {}
            Err(e) => return Err(store_err(e)),
        }
        core.selection = normalized.clone();
        normalized
    };
    runtime::feed(
        &app,
        FlowInput::SelectionChanged {
            selection: normalized,
        },
    );
    runtime::emit_settings(&app);
    runtime::emit_profiles(&app);
    Ok(runtime::snapshot(&app))
}

fn begin_input(core: &runtime::Core) -> CmdResult<FlowInput> {
    let selection = core.selection.clone();
    let provider = match (selection.mode, selection.channel) {
        (ServerMode::Official, _) => ProviderRef::Official,
        (ServerMode::Channel, Some(channel)) => ProviderRef::Channel { channel },
        (ServerMode::Channel, None) => {
            return Err(err("channel_required", "请先选择账号所属渠道。"));
        }
    };
    let role_platform = selection
        .profile_id
        .as_deref()
        .and_then(|id| core.store.get_profile(id).ok())
        .and_then(|p| p.role_platform);
    Ok(FlowInput::Begin {
        selection,
        provider,
        install: core.install.clone(),
        launch_mode: core.settings.launch_mode,
        network_check: core.settings.network_check,
        role_platform,
    })
}

#[tauri::command(rename_all = "snake_case")]
async fn begin_login(app: AppHandle) -> CmdResult<AppSnapshot> {
    runtime::wait_for_detection(&app, Duration::from_secs(6)).await;
    let input = {
        let state = st(&app);
        let core = state.core();
        begin_input(&core)?
    };
    if let Some(ui) = runtime::feed(&app, input) {
        let _ = tauri::Emitter::emit(&app, runtime::EV_UI, &ui);
    }
    Ok(runtime::snapshot(&app))
}

#[tauri::command(rename_all = "snake_case")]
async fn cancel_login(app: AppHandle, request_id: RequestId) -> CmdResult<AppSnapshot> {
    runtime::feed(&app, FlowInput::Cancel { request_id });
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
    // Actions that start a new attempt need a settled installation report.
    if matches!(
        action,
        UserAction::ContinueLogin
            | UserAction::Relogin
            | UserAction::Retry
            | UserAction::LaunchGame
    ) {
        runtime::wait_for_detection(&app, Duration::from_secs(6)).await;
    }
    // ContinueLogin / Retry / Relogin without an active request start a fresh attempt
    // with the current settings and installation (never replay stale parameters).
    let fresh = matches!(
        action,
        UserAction::ContinueLogin | UserAction::Retry | UserAction::Relogin
    );
    let input = if fresh {
        let state = st(&app);
        let core = state.core();
        if core.flow.active_request().is_none() {
            begin_input(&core)?
        } else {
            FlowInput::User { request_id, action }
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

// ───────────────────────────── profiles ─────────────────────────────

#[tauri::command(rename_all = "snake_case")]
async fn list_profiles(app: AppHandle) -> CmdResult<Vec<Profile>> {
    st(&app).core().store.list_profiles().map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn list_removed_profiles(app: AppHandle) -> CmdResult<Vec<Profile>> {
    st(&app).core().store.list_removed().map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn create_profile(app: AppHandle, input: ProfileInput) -> CmdResult<Profile> {
    let p = st(&app)
        .core()
        .store
        .create_profile(input, now_ms())
        .map_err(store_err)?;
    tracing::info!(target: "yehan::commands", "profile created ({:?})", p.mode);
    runtime::emit_profiles(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn update_profile(app: AppHandle, id: ProfileId, input: ProfileInput) -> CmdResult<Profile> {
    let (p, reselect) = {
        let state = st(&app);
        let mut core = state.core();
        let p = core
            .store
            .update_profile(&id, input, now_ms())
            .map_err(store_err)?;
        // If the selected profile changed mode/channel, the selection follows it.
        let reselect = core.selection.profile_id.as_deref() == Some(p.id.as_str())
            && (core.selection.mode != p.mode || core.selection.channel != p.channel);
        if reselect {
            let sel = Selection {
                mode: p.mode,
                profile_id: Some(p.id.clone()),
                channel: p.channel,
            };
            if let Ok(settings) = core.store.record_selection(&sel, now_ms()) {
                core.settings = settings;
            }
            core.selection = sel;
        }
        (p, reselect)
    };
    if reselect {
        let selection = st(&app).core().selection.clone();
        runtime::feed(&app, FlowInput::SelectionChanged { selection });
        runtime::emit_settings(&app);
    }
    runtime::emit_profiles(&app);
    runtime::publish(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn remove_profile(app: AppHandle, id: ProfileId) -> CmdResult<Profile> {
    let (p, new_selection) = {
        let state = st(&app);
        let mut core = state.core();
        let p = core
            .store
            .remove_profile(&id, now_ms())
            .map_err(store_err)?;
        let mut new_selection = None;
        if core.selection.profile_id.as_deref() == Some(id.as_str()) {
            // Keep the tab; fall back to a guest selection on the same channel.
            let sel = Selection {
                mode: core.selection.mode,
                profile_id: None,
                channel: if core.selection.mode == ServerMode::Channel {
                    core.selection.channel
                } else {
                    None
                },
            };
            if let Ok(settings) = core.store.record_selection(&sel, now_ms()) {
                core.settings = settings;
            }
            core.selection = sel.clone();
            new_selection = Some(sel);
        }
        if let Ok(settings) = core.store.settings() {
            core.settings = settings;
        }
        (p, new_selection)
    };
    tracing::info!(target: "yehan::commands", "profile removed (soft, restorable)");
    if let Some(selection) = new_selection {
        runtime::feed(&app, FlowInput::SelectionChanged { selection });
    }
    runtime::emit_profiles(&app);
    runtime::emit_settings(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn restore_profile(app: AppHandle, id: ProfileId) -> CmdResult<Profile> {
    let p = st(&app)
        .core()
        .store
        .restore_profile(&id, now_ms())
        .map_err(store_err)?;
    runtime::emit_profiles(&app);
    Ok(p)
}

#[tauri::command(rename_all = "snake_case")]
async fn reorder_profiles(app: AppHandle, ids: Vec<ProfileId>) -> CmdResult<()> {
    st(&app).core().store.reorder(&ids).map_err(store_err)?;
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
        let mut core = state.core();
        let settings = core.store.update_settings(patch).map_err(store_err)?;
        core.settings = settings.clone();
        settings
    };
    runtime::settings_changed(&app);
    Ok(settings)
}

fn pick_folder(app: &AppHandle) -> Option<PathBuf> {
    app.dialog()
        .file()
        .set_title("选择第五人格安装位置（包含 dwrg.exe 的文件夹）")
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
}

#[tauri::command(rename_all = "snake_case")]
async fn choose_game_dir(app: AppHandle) -> CmdResult<Option<InstallationReport>> {
    let handle = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || pick_folder(&handle))
        .await
        .map_err(|_| err("internal", "无法打开选择窗口。"))?;
    let Some(dir) = picked else {
        return Ok(None);
    };
    let report =
        tauri::async_runtime::spawn_blocking(move || yehan_platform::validate_game_dir(&dir))
            .await
            .map_err(|_| err("internal", "校验所选位置时出错。"))?;
    if report.status == InstallStatus::Ready {
        let dir = report.game_dir.clone();
        {
            let state = st(&app);
            let mut core = state.core();
            let settings = core.store.set_game_dir(dir.as_deref()).map_err(store_err)?;
            core.settings = settings;
        }
        runtime::apply_install(&app, report.clone());
        runtime::emit_settings(&app);
    } else {
        tracing::info!(target: "yehan::commands", "picked folder rejected: {:?}", report.issues);
    }
    Ok(Some(report))
}

#[tauri::command(rename_all = "snake_case")]
async fn clear_game_dir(app: AppHandle) -> CmdResult<InstallationReport> {
    {
        let state = st(&app);
        let mut core = state.core();
        let settings = core.store.set_game_dir(None).map_err(store_err)?;
        core.settings = settings;
    }
    runtime::emit_settings(&app);
    redetect_now(&app).await
}

async fn redetect_now(app: &AppHandle) -> CmdResult<InstallationReport> {
    let configured = st(app).core().settings.game_dir.clone();
    let report = tauri::async_runtime::spawn_blocking(move || {
        yehan_platform::detect_installation(configured.as_deref().map(Path::new))
    })
    .await
    .map_err(|_| err("internal", "检测游戏位置时出错。"))?;
    runtime::apply_install(app, report.clone());
    Ok(report)
}

#[tauri::command(rename_all = "snake_case")]
async fn redetect_installation(app: AppHandle) -> CmdResult<InstallationReport> {
    redetect_now(&app).await
}

// ───────────────────────────── diagnostics & data ─────────────────────────────

fn build_report(app: &AppHandle) -> DiagnosticsReport {
    let scale_factor = app
        .get_webview_window("main")
        .and_then(|w| w.scale_factor().ok());
    let (install, network, health, profile_count, providers_summary, log_dir) = {
        let state = st(app);
        let core = state.core();
        (
            core.install.clone(),
            core.network,
            core.health.clone(),
            core.store.list_profiles().map(|l| l.len()).unwrap_or(0),
            core.providers
                .iter()
                .map(|p| (p.display_name.clone(), p.verification))
                .collect::<Vec<_>>(),
            state.paths.log_dir.clone(),
        )
    };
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
        profile_count,
        providers_summary,
        recent: yehan_diag::recent_lines(&log_dir, 200),
    }
}

#[tauri::command(rename_all = "snake_case")]
async fn diagnostics(app: AppHandle) -> CmdResult<DiagnosticsReport> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || build_report(&handle))
        .await
        .map_err(|_| err("internal", "无法生成诊断信息。"))
}

#[tauri::command(rename_all = "snake_case")]
async fn export_diagnostics(app: AppHandle) -> CmdResult<Option<String>> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let name = format!("夜函诊断-{}.zip", now_ms());
        let dest = handle
            .dialog()
            .file()
            .set_title("导出诊断包")
            .set_file_name(&name)
            .add_filter("ZIP 压缩包", &["zip"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok());
        let Some(dest) = dest else {
            return Ok(None);
        };
        let report = build_report(&handle);
        let log_dir = st(&handle).paths.log_dir.clone();
        let written = yehan_diag::export_bundle(&log_dir, &report, &dest).map_err(|e| {
            tracing::warn!(target: "yehan::commands", "export failed: {e}");
            err("export_failed", "诊断包没有写入成功，请换一个位置重试。")
        })?;
        tracing::info!(target: "yehan::commands", "diagnostics exported");
        Ok(Some(written.display().to_string()))
    })
    .await
    .map_err(|_| err("internal", "导出诊断包时出错。"))?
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
        let core = state.core();
        match kind {
            FolderKind::Data => Some(state.paths.data_dir.clone()),
            FolderKind::Logs => Some(state.paths.log_dir.clone()),
            FolderKind::Backups => Some(core.store.backup_dir()),
            FolderKind::Game => core.install.game_dir.clone().map(PathBuf::from),
        }
    };
    let Some(path) = path else {
        return Err(err("not_found", "还没有可打开的游戏位置。"));
    };
    if matches!(kind, FolderKind::Logs | FolderKind::Backups) {
        let _ = std::fs::create_dir_all(&path);
    }
    tauri::async_runtime::spawn_blocking(move || yehan_platform::reveal_in_explorer(&path))
        .await
        .map_err(|_| err("internal", "无法打开文件夹。"))?
        .map_err(platform_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn list_backups(app: AppHandle) -> CmdResult<Vec<BackupInfo>> {
    st(&app).core().store.list_backups().map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn backup_now(app: AppHandle) -> CmdResult<BackupInfo> {
    st(&app)
        .core()
        .store
        .backup_now("manual", now_ms())
        .map_err(store_err)
}

#[tauri::command(rename_all = "snake_case")]
async fn restore_backup(app: AppHandle, file_name: String) -> CmdResult<DataHealth> {
    let (health, selection) = {
        let state = st(&app);
        let mut core = state.core();
        let health = core
            .store
            .restore_backup(&file_name, now_ms())
            .map_err(store_err)?;
        core.health = health.clone();
        core.settings = core.store.settings().unwrap_or_default();
        core.selection = core.store.restore_selection().unwrap_or_default();
        (health, core.selection.clone())
    };
    tracing::info!(target: "yehan::commands", "backup restored");
    runtime::feed(&app, FlowInput::SelectionChanged { selection });
    runtime::settings_changed(&app);
    runtime::emit_profiles(&app);
    Ok(health)
}

#[derive(Serialize)]
struct UpdatePackageResult {
    status: &'static str,
}

#[tauri::command(rename_all = "snake_case")]
async fn install_update_package(app: AppHandle) -> CmdResult<UpdatePackageResult> {
    let handle = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        handle
            .dialog()
            .file()
            .set_title("选择夜函安装包")
            .add_filter("夜函安装包", &["exe"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|_| err("internal", "无法打开选择窗口。"))?;
    let Some(path) = picked else {
        return Ok(UpdatePackageResult {
            status: "cancelled",
        });
    };
    let check = path.clone();
    let strings =
        tauri::async_runtime::spawn_blocking(move || yehan_platform::exe_version_strings(&check))
            .await
            .map_err(|_| err("internal", "无法读取安装包信息。"))?;
    let is_ours = strings
        .as_ref()
        .and_then(|s| s.product_name.as_deref())
        .map(|n| n.trim() == "夜函")
        .unwrap_or(false);
    let current_exe = std::env::current_exe().ok();
    if !is_ours || current_exe.as_deref() == Some(path.as_path()) {
        return Err(err("not_installer", "所选文件不是夜函安装包。"));
    }
    // Keep a pre-update copy of the data so a rollback can restore it.
    {
        let state = st(&app);
        let core = state.core();
        if !core.store.is_read_only() {
            if let Err(e) = core.store.backup_now("pre-update", now_ms()) {
                tracing::warn!(target: "yehan::commands", "pre-update backup failed: {e}");
            }
        }
    }
    tracing::info!(
        target: "yehan::commands",
        "starting update package (version {:?})",
        strings.and_then(|s| s.product_version)
    );
    tauri::async_runtime::spawn_blocking(move || yehan_platform::launch_installer(&path))
        .await
        .map_err(|_| err("internal", "无法启动安装包。"))?
        .map_err(platform_err)?;
    // Give the response time to reach the page, then exit so the installer can replace files.
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ =
            tauri::async_runtime::spawn_blocking(|| std::thread::sleep(Duration::from_millis(400)))
                .await;
        handle.exit(0);
    });
    Ok(UpdatePackageResult { status: "started" })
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

// ───────────────────────────── window ─────────────────────────────

#[tauri::command(rename_all = "snake_case")]
async fn window_minimize(app: AppHandle) -> CmdResult<()> {
    if let Some(w) = app.get_webview_window("main") {
        w.minimize().map_err(|e| err("window", e.to_string()))?;
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn window_toggle_maximize(app: AppHandle) -> CmdResult<()> {
    if let Some(w) = app.get_webview_window("main") {
        let maximized = w.is_maximized().unwrap_or(false);
        let r = if maximized {
            w.unmaximize()
        } else {
            w.maximize()
        };
        r.map_err(|e| err("window", e.to_string()))?;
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
        begin_login,
        cancel_login,
        perform_action,
        list_profiles,
        list_removed_profiles,
        create_profile,
        update_profile,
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
        install_update_package,
        open_official_site,
        window_minimize,
        window_toggle_maximize,
        window_close,
        quit_app,
    ]
}
