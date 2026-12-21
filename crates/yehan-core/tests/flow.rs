//! Login workflow tests: event groups (完成/取消/超时/离线/过期/重复返回/迟到返回),
//! the M2 测试故事 table, and the ARCHITECTURE §3 phase → message → actions table.

use yehan_core::flow::{status_line, Effect, FlowInput, LaunchKind, LoginFlow};
use yehan_core::*;

use UserAction as A;

// ───────────────────────────── fixtures ─────────────────────────────

fn install(status: InstallStatus, platform: PlatformStatus) -> InstallationReport {
    InstallationReport {
        status,
        game_dir: Some(r"D:\FeverApps\dwrg 第五人格".to_string()),
        exe_path: Some(r"D:\FeverApps\dwrg 第五人格\dwrg.exe".to_string()),
        source: Some(InstallSource::PlatformRecord),
        signature_ok: status == InstallStatus::Ready,
        issues: Vec::new(),
        platform: PlatformReport {
            status: platform,
            launcher_path: None,
            protocol_registered: platform == PlatformStatus::Ready,
            game_id: 73,
        },
        checked_at: 0,
    }
}

fn ready() -> InstallationReport {
    install(InstallStatus::Ready, PlatformStatus::Ready)
}

fn official(profile: &str) -> Selection {
    Selection {
        mode: ServerMode::Official,
        profile_id: Some(profile.to_string()),
        channel: None,
    }
}

fn channel(c: ChannelId, profile: Option<&str>) -> Selection {
    Selection {
        mode: ServerMode::Channel,
        profile_id: profile.map(str::to_string),
        channel: Some(c),
    }
}

fn provider_of(sel: &Selection) -> ProviderRef {
    match sel.channel {
        Some(channel) => ProviderRef::Channel { channel },
        None => ProviderRef::Official,
    }
}

fn begin_with(
    sel: &Selection,
    install: InstallationReport,
    mode: LaunchMode,
    net: bool,
) -> FlowInput {
    FlowInput::Begin {
        selection: sel.clone(),
        provider: provider_of(sel),
        install,
        launch_mode: mode,
        network_check: net,
        role_platform: Some(RolePlatform::Android),
    }
}

/// Begin with a ready install, direct launch, no network probe.
fn begin(sel: &Selection) -> FlowInput {
    begin_with(sel, ready(), LaunchMode::Direct, false)
}

fn user(id: Option<RequestId>, action: UserAction) -> FlowInput {
    FlowInput::User {
        request_id: id,
        action,
    }
}

fn started(pid: u32, at: Millis) -> FlowInput {
    FlowInput::Game(GameEvent::ProcessStarted { pid, at })
}
fn window(pid: u32, at: Millis) -> FlowInput {
    FlowInput::Game(GameEvent::WindowShown { pid, at })
}
fn exited(pid: u32, at: Millis, ran_for_ms: i64) -> FlowInput {
    FlowInput::Game(GameEvent::ProcessExited {
        pid,
        at,
        ran_for_ms,
    })
}
fn stage(stage: ClientStage, at: Millis) -> FlowInput {
    FlowInput::Game(GameEvent::Stage { stage, at })
}

/// A flow with a clock. `t` is in ms from 1_000_000.
struct H {
    flow: LoginFlow,
    now: Millis,
}

impl H {
    fn new() -> H {
        let mut h = H {
            flow: LoginFlow::default(),
            now: 1_000_000,
        };
        h.send(FlowInput::InstallChanged(ready()));
        h
    }
    fn send(&mut self, input: FlowInput) -> Vec<Effect> {
        self.now += 10;
        self.flow.handle(input, self.now)
    }
    fn at(&mut self, delta: Millis, input: FlowInput) -> Vec<Effect> {
        self.now += delta;
        self.flow.handle(input, self.now)
    }
    fn id(&self) -> RequestId {
        self.flow.login().request_id.expect("a request")
    }
    fn phase(&self) -> LoginPhase {
        self.flow.login().phase
    }
    /// Begin + window: request in AwaitingClient for `sel`, game running with `pid`.
    fn reach_awaiting(&mut self, sel: &Selection, pid: u32) -> RequestId {
        self.send(begin(sel));
        let t = self.now;
        self.send(started(pid, t));
        self.send(window(pid, t));
        assert_eq!(self.phase(), LoginPhase::AwaitingClient);
        self.id()
    }
}

fn launches(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|e| matches!(e, Effect::Launch { .. }))
        .count()
}

fn probes(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|e| matches!(e, Effect::ProbeNetwork { .. }))
        .count()
}

// ───────────────────────────── ids & begin ─────────────────────────────

#[test]
fn request_ids_start_at_one_and_never_repeat() {
    let mut h = H::new();
    let a = official("A");
    let fx = h.send(begin(&a));
    assert_eq!(
        fx,
        vec![Effect::Launch {
            request_id: 1,
            kind: LaunchKind::Direct
        }]
    );
    h.send(FlowInput::Cancel { request_id: 1 });
    h.send(user(Some(1), A::ContinueLogin));
    assert_eq!(h.id(), 2);
    h.send(FlowInput::Cancel { request_id: 2 });
    h.send(FlowInput::SelectionChanged {
        selection: channel(ChannelId::Xiaomi, None),
    });
    h.send(begin(&channel(ChannelId::Xiaomi, None)));
    assert_eq!(h.id(), 3);
}

#[test]
fn ten_begin_clicks_launch_once() {
    let mut h = H::new();
    let a = official("A");
    let mut all = Vec::new();
    for _ in 0..10 {
        all.extend(h.send(begin(&a)));
    }
    assert_eq!(launches(&all), 1);
    assert_eq!(all.len(), 1);
    assert_eq!(h.flow.active_request(), Some(1));
}

#[test]
fn ten_begin_clicks_with_network_check_probe_once() {
    let mut h = H::new();
    let a = official("A");
    let mut all = Vec::new();
    for _ in 0..10 {
        all.extend(h.send(begin_with(&a, ready(), LaunchMode::Auto, true)));
    }
    assert_eq!(all, vec![Effect::ProbeNetwork { request_id: 1 }]);
    assert_eq!(h.phase(), LoginPhase::Preparing);
}

#[test]
fn launch_kind_follows_mode_and_platform() {
    // (launch_mode, platform status, expected launch kind or failure)
    let cases: &[(
        LaunchMode,
        PlatformStatus,
        Result<LaunchKind, FailureReason>,
    )] = &[
        (
            LaunchMode::Auto,
            PlatformStatus::Ready,
            Ok(LaunchKind::Platform),
        ),
        (
            LaunchMode::Auto,
            PlatformStatus::Missing,
            Ok(LaunchKind::Direct),
        ),
        (
            LaunchMode::Auto,
            PlatformStatus::Invalid,
            Ok(LaunchKind::Direct),
        ),
        (
            LaunchMode::Platform,
            PlatformStatus::Ready,
            Ok(LaunchKind::Platform),
        ),
        (
            LaunchMode::Platform,
            PlatformStatus::Missing,
            Err(FailureReason::PlatformMissing),
        ),
        (
            LaunchMode::Platform,
            PlatformStatus::Invalid,
            Err(FailureReason::PlatformMissing),
        ),
        (
            LaunchMode::Direct,
            PlatformStatus::Ready,
            Ok(LaunchKind::Direct),
        ),
        (
            LaunchMode::Direct,
            PlatformStatus::Missing,
            Ok(LaunchKind::Direct),
        ),
    ];
    for (mode, platform, expected) in cases {
        let mut h = H::new();
        let fx = h.send(begin_with(
            &official("A"),
            install(InstallStatus::Ready, *platform),
            *mode,
            false,
        ));
        let login = h.flow.login();
        match expected {
            Ok(kind) => {
                assert_eq!(
                    fx,
                    vec![Effect::Launch {
                        request_id: 1,
                        kind: *kind
                    }],
                    "{mode:?}/{platform:?}"
                );
                let phase = match kind {
                    LaunchKind::Platform => LoginPhase::OpeningPlatform,
                    LaunchKind::Direct => LoginPhase::StartingGame,
                };
                assert_eq!(login.phase, phase);
            }
            Err(reason) => {
                assert!(fx.is_empty(), "{mode:?}/{platform:?}");
                assert_eq!(login.phase, LoginPhase::Failed);
                assert_eq!(login.failure, Some(*reason));
            }
        }
    }
}

#[test]
fn install_problems_fail_before_launch() {
    let cases = [
        (InstallStatus::Missing, FailureReason::GameNotFound),
        (InstallStatus::Invalid, FailureReason::InstallInvalid),
    ];
    for (status, reason) in cases {
        let mut h = H::new();
        let fx = h.send(begin_with(
            &official("A"),
            install(status, PlatformStatus::Ready),
            LaunchMode::Auto,
            true,
        ));
        assert!(fx.is_empty());
        let l = h.flow.login();
        assert_eq!(l.failure, Some(reason));
        assert_eq!(l.message, "没有找到第五人格，请选择安装位置。");
        assert_eq!(l.primary, Some(A::ChooseInstall));
        assert_eq!(l.actions, vec![A::Redetect]);
        assert_eq!(h.flow.active_request(), None);
        assert_eq!(
            h.send(user(Some(l.request_id.unwrap()), A::ChooseInstall)),
            vec![Effect::OpenInstallPicker]
        );
    }
}

#[test]
fn begin_while_install_checking_stays_idle() {
    let mut h = H::new();
    let checking = install(InstallStatus::Checking, PlatformStatus::Missing);
    h.send(FlowInput::InstallChanged(checking.clone()));
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Idle);
    assert_eq!(l.message, "");
    assert_eq!(l.primary, None);
    let fx = h.send(begin_with(
        &official("A"),
        checking.clone(),
        LaunchMode::Auto,
        true,
    ));
    assert!(fx.is_empty());
    assert_eq!(h.phase(), LoginPhase::Idle);
    assert_eq!(h.flow.active_request(), None);
    assert_eq!(
        status_line(
            &checking,
            &h.flow.game(),
            &h.flow.login(),
            NetworkState::Unknown
        ),
        (Tone::Busy, "正在检测游戏…".to_string())
    );
}

#[test]
fn channel_mode_without_channel_opens_picker() {
    let mut h = H::new();
    let sel = Selection {
        mode: ServerMode::Channel,
        profile_id: None,
        channel: None,
    };
    h.send(FlowInput::SelectionChanged {
        selection: sel.clone(),
    });
    let l = h.flow.login();
    assert_eq!(l.primary, Some(A::PickChannel));
    let fx = h.send(FlowInput::Begin {
        selection: sel,
        provider: ProviderRef::Official,
        install: ready(),
        launch_mode: LaunchMode::Auto,
        network_check: false,
        role_platform: None,
    });
    assert_eq!(fx, vec![Effect::OpenChannelPicker]);
    assert_eq!(h.flow.active_request(), None);
}

// ───────────────────────────── happy paths ─────────────────────────────

#[test]
fn platform_path_progresses_to_awaiting_client() {
    let mut h = H::new();
    let a = official("A");
    let fx = h.send(begin_with(&a, ready(), LaunchMode::Auto, true));
    assert_eq!(fx, vec![Effect::ProbeNetwork { request_id: 1 }]);
    let fx = h.send(FlowInput::NetworkProbed {
        request_id: 1,
        state: NetworkState::Online,
    });
    assert_eq!(
        fx,
        vec![Effect::Launch {
            request_id: 1,
            kind: LaunchKind::Platform
        }]
    );
    assert_eq!(h.phase(), LoginPhase::OpeningPlatform);
    h.send(FlowInput::LaunchResult {
        request_id: 1,
        kind: LaunchKind::Platform,
        ok: true,
    });
    assert_eq!(h.phase(), LoginPhase::OpeningPlatform);
    let t = h.now;
    h.send(started(42, t));
    assert_eq!(h.phase(), LoginPhase::StartingGame);
    assert_eq!(h.flow.game().run, GameRunState::Starting);
    h.send(stage(ClientStage::Patching, t));
    assert_eq!(h.phase(), LoginPhase::StartingGame);
    assert_eq!(
        h.flow.login().detail.as_deref(),
        Some("游戏正在更新资源，完成后会出现登录界面。")
    );
    h.send(stage(ClientStage::SdkReady, t));
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::AwaitingClient);
    assert_eq!(l.message, "请在客户端确认登录。");
    assert_eq!(
        l.detail.as_deref(),
        Some("在登录界面使用网易账号登录（安卓角色）。")
    );
    assert_eq!(l.source, ResultSource::None);
}

#[test]
fn unknown_network_state_still_launches() {
    let mut h = H::new();
    h.send(begin_with(
        &official("A"),
        ready(),
        LaunchMode::Direct,
        true,
    ));
    let fx = h.send(FlowInput::NetworkProbed {
        request_id: 1,
        state: NetworkState::Unknown,
    });
    assert_eq!(launches(&fx), 1);
}

#[test]
fn awaiting_client_detail_per_route() {
    let cases: &[(Selection, Option<RolePlatform>, &str)] = &[
        (
            official("A"),
            Some(RolePlatform::Ios),
            "在登录界面使用网易账号登录（iOS 角色）。",
        ),
        (official("A"), None, "在登录界面使用网易账号登录。"),
        (
            channel(ChannelId::Xiaomi, Some("B")),
            None,
            "在登录界面选择扫码登录，用小米版第五人格手机客户端扫码。",
        ),
        (
            channel(ChannelId::Baidu, None),
            None,
            "在登录界面选择扫码登录，用百度版第五人格手机客户端扫码。",
        ),
        (
            channel(ChannelId::Qq, None),
            None,
            "在登录界面选择扫码登录，用以 QQ 登录的应用宝版第五人格手机客户端扫码。",
        ),
    ];
    for (sel, role, expected) in cases {
        let mut h = H::new();
        h.send(FlowInput::Begin {
            selection: sel.clone(),
            provider: provider_of(sel),
            install: ready(),
            launch_mode: LaunchMode::Direct,
            network_check: false,
            role_platform: *role,
        });
        let t = h.now;
        h.send(window(7, t));
        assert_eq!(h.flow.login().detail.as_deref(), Some(*expected));
    }
}

// ───────────────────────────── 七组事件 ─────────────────────────────

#[test]
fn event_complete_user_confirm_applies_once() {
    let mut h = H::new();
    let a = official("A");
    let id = h.reach_awaiting(&a, 42);
    let fx = h.send(user(Some(id), A::ConfirmInGame));
    let t = h.now;
    assert_eq!(
        fx,
        vec![Effect::RecordConfirmed {
            profile_id: "A".into(),
            at: t
        }]
    );
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Confirmed);
    assert_eq!(l.source, ResultSource::User);
    assert_eq!(l.message, "已进入游戏（由你确认）。");
    // 重复返回: a second confirm (same or no id) does nothing.
    assert!(h.send(user(Some(id), A::ConfirmInGame)).is_empty());
    assert!(h.send(user(None, A::ConfirmInGame)).is_empty());
    assert_eq!(h.flow.login().updated_at, Some(t));
    assert_eq!(h.flow.active_request(), None);
}

#[test]
fn guest_confirm_records_nothing() {
    let mut h = H::new();
    let g = channel(ChannelId::Lenovo, None);
    let id = h.reach_awaiting(&g, 3);
    assert!(h.send(user(Some(id), A::ConfirmInGame)).is_empty());
    assert_eq!(h.phase(), LoginPhase::Confirmed);
}

#[test]
fn confirm_is_never_accepted_before_the_client_is_up() {
    let mut h = H::new();
    h.send(begin_with(&official("A"), ready(), LaunchMode::Auto, true));
    for _ in 0..3 {
        assert!(h.send(user(Some(1), A::ConfirmInGame)).is_empty());
    }
    assert_eq!(h.phase(), LoginPhase::Preparing);
    h.send(FlowInput::NetworkProbed {
        request_id: 1,
        state: NetworkState::Online,
    });
    assert!(h.send(user(Some(1), A::ConfirmInGame)).is_empty());
    assert_eq!(h.phase(), LoginPhase::OpeningPlatform);
    // ClientLog stages never produce Confirmed either.
    let t = h.now;
    h.send(stage(ClientStage::SdkReady, t));
    assert_eq!(h.phase(), LoginPhase::AwaitingClient);
    assert_eq!(h.flow.login().source, ResultSource::None);
}

#[test]
fn event_cancel_ignores_late_results_and_never_closes_game() {
    let mut h = H::new();
    let a = official("A");
    let id = h.reach_awaiting(&a, 42);
    let fx = h.send(FlowInput::Cancel { request_id: id });
    assert!(fx.is_empty(), "cancel never kills or closes anything");
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Cancelled);
    assert_eq!(l.message, "已取消登录。");
    assert_eq!(l.primary, Some(A::ContinueLogin));
    assert_eq!(l.actions, vec![A::SwitchAccount]);
    assert_eq!(h.flow.game().run, GameRunState::Running);
    // Late inputs for the cancelled request do nothing.
    assert!(h.send(user(Some(id), A::ConfirmInGame)).is_empty());
    h.send(FlowInput::LaunchResult {
        request_id: id,
        kind: LaunchKind::Direct,
        ok: false,
    });
    assert_eq!(h.phase(), LoginPhase::Cancelled);
    // Stale ids are ignored.
    h.send(FlowInput::Cancel { request_id: 99 });
    assert_eq!(h.phase(), LoginPhase::Cancelled);
    // Continue: the client launched for A is still open → resume without relaunch.
    let fx = h.send(user(Some(id), A::ContinueLogin));
    assert_eq!(fx, vec![Effect::FocusGame]);
    assert_eq!(h.phase(), LoginPhase::AwaitingClient);
    assert_ne!(h.id(), id);
}

#[test]
fn cancel_during_preparing_drops_probe_result() {
    let mut h = H::new();
    h.send(begin_with(&official("A"), ready(), LaunchMode::Auto, true));
    h.send(user(Some(1), A::Cancel));
    assert_eq!(h.phase(), LoginPhase::Cancelled);
    let fx = h.send(FlowInput::NetworkProbed {
        request_id: 1,
        state: NetworkState::Online,
    });
    assert!(fx.is_empty());
    assert_eq!(h.phase(), LoginPhase::Cancelled);
}

#[test]
fn event_timeout_stalls_without_retrying() {
    for (mode, primary) in [
        (LaunchMode::Platform, A::FocusPlatform),
        (LaunchMode::Direct, A::FocusClient),
    ] {
        let mut h = H::new();
        h.send(begin_with(&official("A"), ready(), mode, false));
        let mut fx = Vec::new();
        fx.extend(h.at(STALL_AFTER_MS - 100, FlowInput::Tick));
        assert!(!h.flow.login().stalled);
        fx.extend(h.at(100, FlowInput::Tick));
        let l = h.flow.login();
        assert!(l.stalled, "{mode:?}");
        assert_eq!(l.message, "没有看到登录窗口？");
        assert_eq!(l.primary, Some(primary));
        assert_eq!(l.actions, vec![A::Redetect, A::Cancel]);
        for _ in 0..30 {
            fx.extend(h.at(1_000, FlowInput::Tick));
        }
        assert!(fx.is_empty(), "ticks never relaunch");
        assert_eq!(h.flow.active_request(), Some(1));
        assert_eq!(h.send(user(Some(1), A::Redetect)), vec![Effect::Redetect]);
        // Progress clears the stall.
        let t = h.now;
        h.send(started(5, t));
        let l = h.flow.login();
        assert!(!l.stalled);
        assert_eq!(l.phase, LoginPhase::StartingGame);
    }
}

#[test]
fn progress_resets_stall_timer() {
    let mut h = H::new();
    h.send(begin(&official("A")));
    h.at(10_000, FlowInput::Tick);
    let t = h.now;
    h.send(stage(ClientStage::Patching, t));
    h.at(10_000, FlowInput::Tick);
    assert!(!h.flow.login().stalled);
    h.at(STALL_AFTER_MS, FlowInput::Tick);
    assert!(h.flow.login().stalled);
}

#[test]
fn stalled_starting_game_with_process_can_be_confirmed() {
    let mut h = H::new();
    h.send(begin(&official("A")));
    let t = h.now;
    h.send(started(9, t));
    h.at(STALL_AFTER_MS, FlowInput::Tick);
    assert!(h.flow.login().stalled);
    let fx = h.send(user(Some(1), A::ConfirmInGame));
    assert_eq!(fx.len(), 1);
    assert_eq!(h.phase(), LoginPhase::Confirmed);
}

#[test]
fn event_offline_then_retry_ten_times() {
    let mut h = H::new();
    let a = official("A");
    h.send(begin_with(&a, ready(), LaunchMode::Auto, true));
    h.send(FlowInput::NetworkProbed {
        request_id: 1,
        state: NetworkState::Offline,
    });
    let l = h.flow.login();
    assert_eq!(l.failure, Some(FailureReason::NetworkUnavailable));
    assert_eq!(l.message, "暂时连不上服务，已保留你的选择。");
    assert_eq!(l.primary, Some(A::Retry));
    assert_eq!(l.actions, vec![A::ViewDetails]);
    assert_eq!(h.flow.selection(), &a);

    // Ten fast clicks with the id the button was rendered with, then ten with no id.
    let mut fx = Vec::new();
    for _ in 0..10 {
        fx.extend(h.send(user(Some(1), A::Retry)));
    }
    for _ in 0..10 {
        fx.extend(h.send(user(None, A::Retry)));
    }
    assert_eq!(fx, vec![Effect::ProbeNetwork { request_id: 2 }]);
    assert_eq!(h.flow.active_request(), Some(2));

    // Offline again → a new Retry gives exactly one more request and probe.
    h.send(FlowInput::NetworkProbed {
        request_id: 2,
        state: NetworkState::Offline,
    });
    let mut fx = Vec::new();
    for _ in 0..10 {
        fx.extend(h.send(user(Some(2), A::Retry)));
    }
    assert_eq!(probes(&fx), 1);
    assert_eq!(launches(&fx), 0);
    assert_eq!(h.flow.active_request(), Some(3));
    // A late duplicate probe for request 2 is ignored.
    let fx = h.send(FlowInput::NetworkProbed {
        request_id: 2,
        state: NetworkState::Online,
    });
    assert!(fx.is_empty());
    assert_eq!(h.phase(), LoginPhase::Preparing);
}

#[test]
fn event_expired_then_relogin_resumes_running_client() {
    let mut h = H::new();
    let a = official("A");
    let id = h.reach_awaiting(&a, 42);
    assert!(h.send(user(Some(id), A::ReportExpired)).is_empty());
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Expired);
    assert_eq!(l.source, ResultSource::User);
    assert_eq!(l.message, "登录已过期，请在客户端重新确认。");
    assert_eq!(l.primary, Some(A::Relogin));
    assert_eq!(l.actions, vec![A::Cancel]);
    let fx = h.send(user(Some(id), A::Relogin));
    assert_eq!(fx, vec![Effect::FocusGame], "no second launch");
    assert_eq!(h.phase(), LoginPhase::AwaitingClient);
    assert_eq!(h.id(), id + 1);
}

#[test]
fn expired_relogin_after_exit_launches_again() {
    let mut h = H::new();
    let a = official("A");
    let id = h.reach_awaiting(&a, 42);
    h.send(user(Some(id), A::ReportExpired));
    let t = h.now;
    h.send(exited(42, t, 60_000));
    assert_eq!(h.phase(), LoginPhase::Expired);
    let fx = h.send(user(Some(id), A::Relogin));
    assert_eq!(launches(&fx), 1);
}

#[test]
fn event_duplicate_launch_result_applies_once() {
    let mut h = H::new();
    h.send(begin(&official("A")));
    let fail = FlowInput::LaunchResult {
        request_id: 1,
        kind: LaunchKind::Direct,
        ok: false,
    };
    h.send(fail.clone());
    let first = h.flow.login();
    assert_eq!(first.failure, Some(FailureReason::LaunchFailed));
    assert_eq!(first.message, "没能打开游戏。");
    assert_eq!(first.primary, Some(A::Retry));
    assert_eq!(first.actions, vec![A::ViewDetails, A::ChooseInstall]);
    h.send(fail);
    assert_eq!(h.flow.login(), first);
}

#[test]
fn event_late_result_for_stale_id_ignored() {
    let mut h = H::new();
    h.send(begin(&official("A")));
    h.send(FlowInput::Cancel { request_id: 1 });
    // Past the double-launch window, so request 2 launches on its own.
    h.at(STALL_AFTER_MS, FlowInput::Tick);
    let fx = h.send(user(None, A::ContinueLogin));
    assert_eq!(launches(&fx), 1);
    assert_eq!(h.flow.active_request(), Some(2));
    let before = h.flow.login();
    for input in [
        FlowInput::LaunchResult {
            request_id: 1,
            kind: LaunchKind::Direct,
            ok: false,
        },
        FlowInput::NetworkProbed {
            request_id: 1,
            state: NetworkState::Offline,
        },
        FlowInput::Cancel { request_id: 1 },
        user(Some(1), A::ConfirmInGame),
        user(Some(1), A::ShowSteps),
    ] {
        assert!(h.send(input).is_empty());
    }
    assert_eq!(h.flow.login(), before);
}

// ───────────────────────────── 测试故事 ─────────────────────────────

/// 官服 A 等待中切到渠道 B，A 迟到返回 → 仍选 B；反向再测。
#[test]
fn story_late_result_of_a_never_applies_to_b() {
    let a = official("A");
    let b = channel(ChannelId::Bilibili, Some("B"));
    for (first, second) in [(a.clone(), b.clone()), (b, a)] {
        let mut h = H::new();
        h.send(begin_with(&first, ready(), LaunchMode::Auto, false));
        let old = h.id();
        assert_eq!(h.phase(), LoginPhase::OpeningPlatform);
        h.send(FlowInput::SelectionChanged {
            selection: second.clone(),
        });
        assert_eq!(h.flow.active_request(), None);
        for input in [
            FlowInput::LaunchResult {
                request_id: old,
                kind: LaunchKind::Platform,
                ok: false,
            },
            user(Some(old), A::ConfirmInGame),
            user(Some(old), A::ReportExpired),
            FlowInput::Cancel { request_id: old },
        ] {
            assert!(h.send(input).is_empty());
        }
        let l = h.flow.login();
        assert_eq!(h.flow.selection(), &second);
        assert_eq!(l.phase, LoginPhase::Idle);
        assert_eq!(l.profile_id, second.profile_id);
        assert_eq!(l.provider, Some(provider_of(&second)));
        assert_eq!(l.source, ResultSource::None);
        // A's game shows up late: game state updates, B's view stays idle (running).
        let t = h.now;
        h.send(started(11, t));
        h.send(window(11, t));
        let l = h.flow.login();
        assert_eq!(l.phase, LoginPhase::Idle);
        assert_eq!(l.message, "游戏运行中。");
        // And B cannot be confirmed through A's request.
        assert!(h.send(user(Some(old), A::ConfirmInGame)).is_empty());
        assert_ne!(h.phase(), LoginPhase::Confirmed);
    }
}

/// 官服 A 已在游戏内，选择渠道 B → GameBusy，不杀游戏，不显示 B 已登录。
#[test]
fn story_a_in_game_then_select_b_is_game_busy() {
    let mut h = H::new();
    let a = official("A");
    let b = channel(ChannelId::Huawei, Some("B"));
    let id = h.reach_awaiting(&a, 42);
    h.send(user(Some(id), A::ConfirmInGame));
    h.send(FlowInput::SelectionChanged {
        selection: b.clone(),
    });
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Idle);
    assert_eq!(l.message, "游戏运行中。");
    assert_eq!(l.primary, Some(A::ReturnToGame));
    assert_eq!(l.actions, vec![A::ContinueLogin]);

    let mut fx = Vec::new();
    for _ in 0..5 {
        fx.extend(h.send(begin_with(&b, ready(), LaunchMode::Auto, true)));
    }
    assert!(fx.is_empty(), "no launch, no probe, no kill: {fx:?}");
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::GameBusy);
    assert_eq!(l.message, "游戏已运行，尚未确认当前角色。");
    assert_eq!(l.primary, Some(A::ShowSteps));
    assert_eq!(l.actions, vec![A::ReturnToGame, A::ConfirmInGame]);
    assert_eq!(l.source, ResultSource::None);
    assert_eq!(l.profile_id.as_deref(), Some("B"));
    assert_eq!(h.flow.game().run, GameRunState::Running);
    assert_eq!(h.flow.game().pid, Some(42));
    let busy = l.request_id;
    assert_eq!(
        h.send(user(busy, A::ShowSteps)),
        vec![Effect::ShowSteps {
            provider: ProviderRef::Channel {
                channel: ChannelId::Huawei
            }
        }]
    );
    assert_eq!(h.send(user(busy, A::ReturnToGame)), vec![Effect::FocusGame]);

    // Back to A: the confirmed selection just focuses the game.
    h.send(FlowInput::SelectionChanged {
        selection: a.clone(),
    });
    assert_eq!(h.send(begin(&a)), vec![Effect::FocusGame]);
    assert_eq!(h.flow.active_request(), None);

    // The game exits: B can now launch normally.
    let t = h.now;
    h.send(exited(42, t, 600_000));
    h.send(FlowInput::SelectionChanged {
        selection: b.clone(),
    });
    assert_eq!(launches(&h.send(begin(&b))), 1);
}

/// 外部登录页关闭但未返回结果 → 状态未知，可取消、重新打开，档案不丢失。
#[test]
fn story_client_closed_without_result() {
    let mut h = H::new();
    let b = channel(ChannelId::Guopan, Some("B"));
    let id = h.reach_awaiting(&b, 77);
    let t = h.now;
    let fx = h.at(30_000, exited(77, t + 30_000, 30_000));
    assert!(fx.is_empty());
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Failed);
    assert_eq!(l.failure, Some(FailureReason::ClientClosed));
    assert_eq!(l.message, "客户端已关闭，登录结果未知。");
    assert_eq!(l.primary, Some(A::Retry));
    assert_eq!(l.actions, vec![A::Cancel]);
    assert_eq!(l.profile_id.as_deref(), Some("B"));
    assert_eq!(h.flow.selection(), &b);
    assert_eq!(h.flow.game().run, GameRunState::NotRunning);
    // Retry reopens with a new id.
    let fx = h.send(user(Some(id), A::Retry));
    assert_eq!(launches(&fx), 1);
    assert_eq!(h.id(), id + 1);
    // Or cancel from the failure.
    let mut h2 = H::new();
    let id2 = h2.reach_awaiting(&b, 77);
    let t = h2.now;
    h2.at(30_000, exited(77, t, 30_000));
    h2.send(user(Some(id2), A::Cancel));
    assert_eq!(h2.phase(), LoginPhase::Cancelled);
    assert_eq!(h2.flow.selection(), &b);
}

/// 进程启动后立刻退出 → 「游戏未能保持运行」，不标记为登录失败。
#[test]
fn story_process_exits_after_three_seconds() {
    for awaiting in [false, true] {
        let mut h = H::new();
        h.send(begin(&official("A")));
        let t = h.now;
        h.send(started(5, t));
        if awaiting {
            h.send(window(5, t));
        }
        h.send(exited(5, t + 3_000, 3_000));
        let l = h.flow.login();
        assert_eq!(l.failure, Some(FailureReason::ExitedEarly));
        assert_ne!(l.failure, Some(FailureReason::ClientClosed));
        assert_eq!(l.message, "游戏未能保持运行。");
        assert_eq!(l.primary, Some(A::Retry));
        assert_eq!(l.actions, vec![A::ViewDetails]);
        assert_eq!(h.flow.game().run, GameRunState::ExitedEarly);
        assert_eq!(
            h.send(user(Some(1), A::ViewDetails)),
            vec![Effect::OpenDiagnostics]
        );
    }
}

#[test]
fn platform_missing_offers_direct_launch() {
    let mut h = H::new();
    let a = official("A");
    let no_platform = install(InstallStatus::Ready, PlatformStatus::Missing);
    h.send(begin_with(&a, no_platform, LaunchMode::Platform, true));
    let l = h.flow.login();
    assert_eq!(l.failure, Some(FailureReason::PlatformMissing));
    assert_eq!(l.message, "没有找到网易发烧游戏平台。");
    assert_eq!(l.primary, Some(A::LaunchGame));
    assert_eq!(l.actions, vec![A::ViewDetails]);
    let fx = h.send(user(Some(1), A::LaunchGame));
    assert_eq!(
        fx,
        vec![Effect::Launch {
            request_id: 2,
            kind: LaunchKind::Direct
        }]
    );
    assert_eq!(h.phase(), LoginPhase::StartingGame);
    assert_eq!(h.flow.login().provider, Some(ProviderRef::Official));
    // Repeated click is a no-op while active.
    assert!(h.send(user(None, A::LaunchGame)).is_empty());
}

#[test]
fn confirmed_then_game_exits_returns_to_idle() {
    let mut h = H::new();
    let a = official("A");
    let id = h.reach_awaiting(&a, 42);
    h.send(user(Some(id), A::ConfirmInGame));
    let t = h.now;
    h.send(exited(42, t, 3_600_000));
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Idle);
    assert_eq!(l.primary, Some(A::ContinueLogin));
    assert_eq!(h.flow.game().run, GameRunState::NotRunning);
}

#[test]
fn exit_of_unrelated_pid_is_ignored() {
    let mut h = H::new();
    let id = h.reach_awaiting(&official("A"), 42);
    let t = h.now;
    h.send(exited(43, t, 100));
    assert_eq!(h.phase(), LoginPhase::AwaitingClient);
    assert_eq!(h.id(), id);
}

#[test]
fn ui_only_actions_map_to_effects() {
    let mut h = H::new();
    let cases = [
        (A::FocusClient, Effect::FocusGame),
        (A::ReturnToGame, Effect::FocusGame),
        (A::FocusPlatform, Effect::FocusPlatform),
        (A::SwitchAccount, Effect::OpenProfilePicker),
        (A::PickChannel, Effect::OpenChannelPicker),
        (A::ChooseInstall, Effect::OpenInstallPicker),
        (A::Redetect, Effect::Redetect),
        (A::ViewDetails, Effect::OpenDiagnostics),
        (
            A::ShowSteps,
            Effect::ShowSteps {
                provider: ProviderRef::Official,
            },
        ),
    ];
    for (action, effect) in cases {
        assert_eq!(h.send(user(None, action)), vec![effect], "{action:?}");
    }
}

// ───────────────────────────── phase table ─────────────────────────────

struct Row {
    name: &'static str,
    build: fn(&mut H),
    phase: LoginPhase,
    message: &'static str,
    primary: Option<UserAction>,
    actions: &'static [UserAction],
}

fn idle_missing(h: &mut H) {
    h.send(FlowInput::InstallChanged(install(
        InstallStatus::Missing,
        PlatformStatus::Missing,
    )));
}
fn idle_invalid(h: &mut H) {
    h.send(FlowInput::InstallChanged(install(
        InstallStatus::Invalid,
        PlatformStatus::Ready,
    )));
}
fn idle_ready(_: &mut H) {}
fn idle_channel_unpicked(h: &mut H) {
    h.send(FlowInput::SelectionChanged {
        selection: Selection {
            mode: ServerMode::Channel,
            profile_id: None,
            channel: None,
        },
    });
}
fn idle_running(h: &mut H) {
    h.send(started(1, 0));
    h.send(window(1, 0));
}
fn preparing(h: &mut H) {
    h.send(begin_with(&official("A"), ready(), LaunchMode::Auto, true));
}
fn opening(h: &mut H) {
    h.send(begin_with(
        &official("A"),
        ready(),
        LaunchMode::Platform,
        false,
    ));
}
fn starting(h: &mut H) {
    h.send(begin(&official("A")));
}
fn stalled_opening(h: &mut H) {
    opening(h);
    h.at(STALL_AFTER_MS, FlowInput::Tick);
}
fn stalled_starting(h: &mut H) {
    starting(h);
    h.at(STALL_AFTER_MS, FlowInput::Tick);
}
fn awaiting(h: &mut H) {
    h.reach_awaiting(&official("A"), 2);
}
fn confirmed(h: &mut H) {
    awaiting(h);
    let id = h.id();
    h.send(user(Some(id), A::ConfirmInGame));
}
fn expired(h: &mut H) {
    awaiting(h);
    let id = h.id();
    h.send(user(Some(id), A::ReportExpired));
}
fn cancelled(h: &mut H) {
    starting(h);
    h.send(FlowInput::Cancel { request_id: 1 });
}
fn failed_network(h: &mut H) {
    preparing(h);
    h.send(FlowInput::NetworkProbed {
        request_id: 1,
        state: NetworkState::Offline,
    });
}
fn failed_early(h: &mut H) {
    starting(h);
    h.send(started(3, 0));
    h.send(exited(3, 1, 1_000));
}
fn failed_closed(h: &mut H) {
    awaiting(h);
    h.send(exited(2, 1, EARLY_EXIT_MS));
}
fn failed_launch(h: &mut H) {
    starting(h);
    h.send(FlowInput::LaunchResult {
        request_id: 1,
        kind: LaunchKind::Direct,
        ok: false,
    });
}
fn failed_not_found(h: &mut H) {
    h.send(begin_with(
        &official("A"),
        install(InstallStatus::Missing, PlatformStatus::Missing),
        LaunchMode::Auto,
        false,
    ));
}
fn failed_invalid(h: &mut H) {
    h.send(begin_with(
        &official("A"),
        install(InstallStatus::Invalid, PlatformStatus::Ready),
        LaunchMode::Auto,
        false,
    ));
}
fn failed_platform(h: &mut H) {
    h.send(begin_with(
        &official("A"),
        install(InstallStatus::Ready, PlatformStatus::Missing),
        LaunchMode::Platform,
        false,
    ));
}
fn game_busy(h: &mut H) {
    idle_running(h);
    h.send(begin(&official("B")));
}

const NOT_FOUND: &str = "没有找到第五人格，请选择安装位置。";

#[test]
fn phase_table_matches_architecture() {
    use LoginPhase as P;
    let rows = [
        Row {
            name: "idle ready",
            build: idle_ready,
            phase: P::Idle,
            message: "",
            primary: Some(A::ContinueLogin),
            actions: &[],
        },
        Row {
            name: "idle channel unpicked",
            build: idle_channel_unpicked,
            phase: P::Idle,
            message: "",
            primary: Some(A::PickChannel),
            actions: &[],
        },
        Row {
            name: "idle missing",
            build: idle_missing,
            phase: P::Idle,
            message: NOT_FOUND,
            primary: Some(A::ChooseInstall),
            actions: &[A::Redetect],
        },
        Row {
            name: "idle invalid",
            build: idle_invalid,
            phase: P::Idle,
            message: NOT_FOUND,
            primary: Some(A::ChooseInstall),
            actions: &[A::Redetect],
        },
        Row {
            name: "idle running",
            build: idle_running,
            phase: P::Idle,
            message: "游戏运行中。",
            primary: Some(A::ReturnToGame),
            actions: &[A::ContinueLogin],
        },
        Row {
            name: "preparing",
            build: preparing,
            phase: P::Preparing,
            message: "正在检查游戏与网络…",
            primary: None,
            actions: &[A::Cancel],
        },
        Row {
            name: "opening",
            build: opening,
            phase: P::OpeningPlatform,
            message: "已打开发烧游戏，请在平台中继续。",
            primary: Some(A::FocusPlatform),
            actions: &[A::ShowSteps, A::Cancel],
        },
        Row {
            name: "starting",
            build: starting,
            phase: P::StartingGame,
            message: "正在启动第五人格…",
            primary: None,
            actions: &[A::Cancel],
        },
        Row {
            name: "stalled opening",
            build: stalled_opening,
            phase: P::OpeningPlatform,
            message: "没有看到登录窗口？",
            primary: Some(A::FocusPlatform),
            actions: &[A::Redetect, A::Cancel],
        },
        Row {
            name: "stalled starting",
            build: stalled_starting,
            phase: P::StartingGame,
            message: "没有看到登录窗口？",
            primary: Some(A::FocusClient),
            actions: &[A::Redetect, A::Cancel],
        },
        Row {
            name: "awaiting",
            build: awaiting,
            phase: P::AwaitingClient,
            message: "请在客户端确认登录。",
            primary: Some(A::FocusClient),
            actions: &[A::ConfirmInGame, A::ShowSteps, A::ReportExpired, A::Cancel],
        },
        Row {
            name: "confirmed",
            build: confirmed,
            phase: P::Confirmed,
            message: "已进入游戏（由你确认）。",
            primary: Some(A::ReturnToGame),
            actions: &[A::SwitchAccount],
        },
        Row {
            name: "expired",
            build: expired,
            phase: P::Expired,
            message: "登录已过期，请在客户端重新确认。",
            primary: Some(A::Relogin),
            actions: &[A::Cancel],
        },
        Row {
            name: "cancelled",
            build: cancelled,
            phase: P::Cancelled,
            message: "已取消登录。",
            primary: Some(A::ContinueLogin),
            actions: &[A::SwitchAccount],
        },
        Row {
            name: "failed network",
            build: failed_network,
            phase: P::Failed,
            message: "暂时连不上服务，已保留你的选择。",
            primary: Some(A::Retry),
            actions: &[A::ViewDetails],
        },
        Row {
            name: "failed early",
            build: failed_early,
            phase: P::Failed,
            message: "游戏未能保持运行。",
            primary: Some(A::Retry),
            actions: &[A::ViewDetails],
        },
        Row {
            name: "failed closed",
            build: failed_closed,
            phase: P::Failed,
            message: "客户端已关闭，登录结果未知。",
            primary: Some(A::Retry),
            actions: &[A::Cancel],
        },
        Row {
            name: "failed launch",
            build: failed_launch,
            phase: P::Failed,
            message: "没能打开游戏。",
            primary: Some(A::Retry),
            actions: &[A::ViewDetails, A::ChooseInstall],
        },
        Row {
            name: "failed not found",
            build: failed_not_found,
            phase: P::Failed,
            message: NOT_FOUND,
            primary: Some(A::ChooseInstall),
            actions: &[A::Redetect],
        },
        Row {
            name: "failed invalid",
            build: failed_invalid,
            phase: P::Failed,
            message: NOT_FOUND,
            primary: Some(A::ChooseInstall),
            actions: &[A::Redetect],
        },
        Row {
            name: "failed platform",
            build: failed_platform,
            phase: P::Failed,
            message: "没有找到网易发烧游戏平台。",
            primary: Some(A::LaunchGame),
            actions: &[A::ViewDetails],
        },
        Row {
            name: "game busy",
            build: game_busy,
            phase: P::GameBusy,
            message: "游戏已运行，尚未确认当前角色。",
            primary: Some(A::ShowSteps),
            actions: &[A::ReturnToGame, A::ConfirmInGame],
        },
    ];
    for row in rows {
        let mut h = H::new();
        (row.build)(&mut h);
        let l = h.flow.login();
        assert_eq!(l.phase, row.phase, "{}", row.name);
        assert_eq!(l.message, row.message, "{}", row.name);
        assert_eq!(l.primary, row.primary, "{}", row.name);
        assert_eq!(l.actions, row.actions, "{}", row.name);
        // Only a user confirmation may ever carry a result source on success.
        if l.phase == P::Confirmed {
            assert_eq!(l.source, ResultSource::User, "{}", row.name);
        }
        assert_ne!(l.source, ResultSource::ClientLog, "{}", row.name);
        // Status line never panics and is non-empty for every row.
        let (_, text) = status_line(&ready(), &h.flow.game(), &l, NetworkState::Unknown);
        assert!(!text.is_empty(), "{}", row.name);
    }
}

// ───────────────────────────── status line ─────────────────────────────

#[test]
fn status_line_cases() {
    let idle = LoginSnapshot::default();
    let game = GameSnapshot::default();
    let running = GameSnapshot {
        run: GameRunState::Running,
        pid: Some(1),
        since: Some(0),
        stage: ClientStage::SdkReady,
        window_found: true,
    };
    let patching = GameSnapshot {
        stage: ClientStage::Patching,
        ..running.clone()
    };
    let offline_fail = LoginSnapshot {
        phase: LoginPhase::Failed,
        failure: Some(FailureReason::NetworkUnavailable),
        ..LoginSnapshot::default()
    };
    let waiting = LoginSnapshot {
        phase: LoginPhase::AwaitingClient,
        ..LoginSnapshot::default()
    };
    let cases: Vec<(
        InstallationReport,
        &GameSnapshot,
        &LoginSnapshot,
        NetworkState,
        Tone,
        &str,
    )> = vec![
        (
            ready(),
            &game,
            &idle,
            NetworkState::Online,
            Tone::Ok,
            "已找到游戏",
        ),
        (
            install(InstallStatus::Missing, PlatformStatus::Missing),
            &game,
            &idle,
            NetworkState::Online,
            Tone::Warn,
            "没有找到游戏",
        ),
        (
            install(InstallStatus::Invalid, PlatformStatus::Ready),
            &game,
            &idle,
            NetworkState::Online,
            Tone::Error,
            "游戏文件校验未通过",
        ),
        (
            install(InstallStatus::Checking, PlatformStatus::Missing),
            &game,
            &idle,
            NetworkState::Unknown,
            Tone::Busy,
            "正在检测游戏…",
        ),
        (
            ready(),
            &running,
            &idle,
            NetworkState::Online,
            Tone::Ok,
            "游戏运行中",
        ),
        (
            ready(),
            &patching,
            &idle,
            NetworkState::Online,
            Tone::Busy,
            "游戏正在更新资源",
        ),
        (
            ready(),
            &game,
            &idle,
            NetworkState::Offline,
            Tone::Warn,
            "网络不可用",
        ),
        (
            ready(),
            &game,
            &offline_fail,
            NetworkState::Offline,
            Tone::Warn,
            "网络不可用",
        ),
        (
            ready(),
            &running,
            &waiting,
            NetworkState::Online,
            Tone::Busy,
            "等待你在客户端登录",
        ),
    ];
    for (inst, g, l, net, tone, text) in cases {
        assert_eq!(
            status_line(&inst, g, l, net),
            (tone, text.to_string()),
            "{text}"
        );
    }
}

// ───────────────────────────── serde ─────────────────────────────

#[test]
fn login_snapshot_serde_round_trip_uses_snake_case() {
    let mut h = H::new();
    h.send(begin(&channel(ChannelId::M4399, Some("P1"))));
    let t = h.now;
    h.send(window(9, t));
    let snap = h.flow.login();
    let json = serde_json::to_string(&snap).unwrap();
    for needle in [
        "\"request_id\":1",
        "\"phase\":\"awaiting_client\"",
        "\"provider\":{\"kind\":\"channel\",\"channel\":\"m4399\"}",
        "\"profile_id\":\"P1\"",
        "\"source\":\"none\"",
        "\"primary\":\"focus_client\"",
        "\"actions\":[\"confirm_in_game\",\"show_steps\",\"report_expired\",\"cancel\"]",
        "\"stalled\":false",
        "\"started_at\":",
        "\"updated_at\":",
    ] {
        assert!(json.contains(needle), "missing {needle} in {json}");
    }
    let back: LoginSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(back, snap);

    let failed = LoginSnapshot {
        phase: LoginPhase::Failed,
        failure: Some(FailureReason::NetworkUnavailable),
        primary: Some(A::Retry),
        ..LoginSnapshot::default()
    };
    let json = serde_json::to_string(&failed).unwrap();
    assert!(
        json.contains("\"failure\":\"network_unavailable\""),
        "{json}"
    );
    assert!(json.contains("\"primary\":\"retry\""), "{json}");
    assert_eq!(
        serde_json::from_str::<LoginSnapshot>(&json).unwrap(),
        failed
    );
}

// ───────────────────────────── lead review additions ─────────────────────────────

fn launch_result(id: RequestId, kind: LaunchKind, ok: bool) -> FlowInput {
    FlowInput::LaunchResult {
        request_id: id,
        kind,
        ok,
    }
}

/// A direct launch pending → switch to B → Begin(B): B adopts A's launch.
fn adopt_setup() -> (H, Selection) {
    let mut h = H::new();
    let a = official("A");
    let b = channel(ChannelId::Xiaomi, Some("B"));
    assert_eq!(launches(&h.send(begin(&a))), 1);
    h.send(FlowInput::SelectionChanged {
        selection: b.clone(),
    });
    let fx = h.send(begin(&b));
    assert!(fx.is_empty(), "no second launch: {fx:?}");
    assert_eq!(h.phase(), LoginPhase::StartingGame);
    assert_eq!(h.id(), 2);
    (h, b)
}

#[test]
fn pending_direct_launch_is_adopted_not_repeated() {
    let (mut h, _) = adopt_setup();
    // More clicks still launch nothing.
    for _ in 0..5 {
        assert!(h.send(user(None, A::ContinueLogin)).is_empty());
    }
    assert_eq!(h.flow.active_request(), Some(2));
}

#[test]
fn adopted_launch_failure_fails_the_adopter() {
    let (mut h, b) = adopt_setup();
    h.send(launch_result(1, LaunchKind::Direct, false));
    let l = h.flow.login();
    assert_eq!(l.request_id, Some(2));
    assert_eq!(l.failure, Some(FailureReason::LaunchFailed));
    assert_eq!(l.profile_id, b.profile_id);
    // The pending launch is cleared: Retry launches for real.
    let fx = h.send(user(Some(2), A::Retry));
    assert_eq!(
        fx,
        vec![Effect::Launch {
            request_id: 3,
            kind: LaunchKind::Direct
        }]
    );
}

#[test]
fn adopted_launch_success_moves_adopter_and_owner() {
    let (mut h, b) = adopt_setup();
    h.send(launch_result(1, LaunchKind::Direct, true));
    assert_eq!(h.phase(), LoginPhase::StartingGame);
    let t = h.now;
    h.send(started(50, t));
    assert_eq!(h.phase(), LoginPhase::StartingGame);
    h.send(window(50, t));
    assert_eq!(h.phase(), LoginPhase::AwaitingClient);
    assert_eq!(h.id(), 2);
    // game_owner = B: after a cancel, Begin(B) resumes without launching or GameBusy.
    h.send(FlowInput::Cancel { request_id: 2 });
    assert_eq!(h.send(begin(&b)), vec![Effect::FocusGame]);
    assert_eq!(h.phase(), LoginPhase::AwaitingClient);
    // And A is now the one that sees GameBusy.
    h.send(FlowInput::SelectionChanged {
        selection: official("A"),
    });
    assert!(h.send(begin(&official("A"))).is_empty());
    assert_eq!(h.phase(), LoginPhase::GameBusy);
}

#[test]
fn pending_direct_launch_expires_after_stall_window() {
    let mut h = H::new();
    h.send(begin(&official("A")));
    let b = official("B");
    h.send(FlowInput::SelectionChanged {
        selection: b.clone(),
    });
    h.at(STALL_AFTER_MS, FlowInput::Tick);
    assert_eq!(launches(&h.send(begin(&b))), 1);
}

#[test]
fn pending_platform_launch_is_reissued() {
    let mut h = H::new();
    let a = official("A");
    let b = channel(ChannelId::Huawei, None);
    h.send(begin_with(&a, ready(), LaunchMode::Platform, false));
    h.send(FlowInput::SelectionChanged {
        selection: b.clone(),
    });
    let fx = h.send(begin_with(&b, ready(), LaunchMode::Platform, false));
    assert_eq!(
        fx,
        vec![Effect::Launch {
            request_id: 2,
            kind: LaunchKind::Platform
        }]
    );
    // A's late result no longer applies to anyone.
    h.send(launch_result(1, LaunchKind::Platform, false));
    assert_eq!(h.phase(), LoginPhase::OpeningPlatform);
}

#[test]
fn game_busy_confirm_and_cancel() {
    let mut h = H::new();
    // Game running (started outside 夜函), Begin B → GameBusy.
    let t = h.now;
    h.send(started(8, t));
    h.send(window(8, t));
    let b = channel(ChannelId::Oppo, Some("B"));
    h.send(FlowInput::SelectionChanged {
        selection: b.clone(),
    });
    h.send(begin(&b));
    assert_eq!(h.phase(), LoginPhase::GameBusy);
    let id = h.id();
    // Cancel is a no-op in GameBusy.
    assert!(h.send(FlowInput::Cancel { request_id: id }).is_empty());
    assert!(h.send(user(Some(id), A::Cancel)).is_empty());
    assert_eq!(h.phase(), LoginPhase::GameBusy);
    // ShowSteps gives the NEW selection's provider.
    assert_eq!(
        h.send(user(Some(id), A::ShowSteps)),
        vec![Effect::ShowSteps {
            provider: ProviderRef::Channel {
                channel: ChannelId::Oppo
            }
        }]
    );
    // Confirm from GameBusy.
    let fx = h.send(user(Some(id), A::ConfirmInGame));
    let now = h.now;
    assert_eq!(
        fx,
        vec![Effect::RecordConfirmed {
            profile_id: "B".into(),
            at: now
        }]
    );
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::Confirmed);
    assert_eq!(l.source, ResultSource::User);
    // confirmed = B: Begin(B) just focuses the game.
    assert_eq!(h.send(begin(&b)), vec![Effect::FocusGame]);
    assert_eq!(h.phase(), LoginPhase::Confirmed);
}

#[test]
fn awaiting_client_while_patching() {
    let mut h = H::new();
    let a = official("A");
    h.send(begin(&a));
    let t = h.now;
    h.send(started(4, t));
    h.send(stage(ClientStage::SdkReady, t));
    h.send(window(4, t));
    h.send(stage(ClientStage::Patching, t));
    let l = h.flow.login();
    assert_eq!(l.phase, LoginPhase::AwaitingClient);
    assert_eq!(l.message, "游戏正在更新资源…");
    assert_eq!(
        l.detail.as_deref(),
        Some("更新完成后会出现登录界面，届时请在客户端登录。")
    );
    assert_eq!(l.primary, Some(A::FocusClient));
    assert_eq!(l.actions, vec![A::ConfirmInGame, A::ShowSteps, A::Cancel]);
    assert_eq!(
        status_line(&ready(), &h.flow.game(), &l, NetworkState::Online),
        (Tone::Busy, "游戏正在更新资源".to_string())
    );
    // Confirm still works (the stage may be stale).
    assert_eq!(h.send(user(Some(1), A::ConfirmInGame)).len(), 1);
    assert_eq!(h.phase(), LoginPhase::Confirmed);
}

#[test]
fn self_restarting_client_resumes_same_request() {
    for (reason_ran, gap, resumes) in [
        (EARLY_EXIT_MS, 1_000, true),           // client_closed, quick restart
        (2_000, STALL_AFTER_MS - 1, true),      // exited_early, just inside
        (EARLY_EXIT_MS, STALL_AFTER_MS, false), // outside the window
    ] {
        let mut h = H::new();
        let a = official("A");
        let id = h.reach_awaiting(&a, 2);
        let t = h.now;
        h.send(exited(2, t, reason_ran));
        let failed = h.flow.login();
        assert_eq!(failed.phase, LoginPhase::Failed);
        let t = h.now + gap;
        h.at(gap, started(3, t));
        let l = h.flow.login();
        if resumes {
            assert_eq!(l.phase, LoginPhase::StartingGame, "gap {gap}");
            assert_eq!(l.request_id, Some(id));
            assert_eq!(l.failure, None);
            assert!(!l.stalled);
            h.send(window(3, t));
            assert_eq!(h.phase(), LoginPhase::AwaitingClient);
            assert_eq!(h.id(), id);
            // Timer restarted: no stall right after resuming.
        } else {
            assert_eq!(l.phase, LoginPhase::Failed, "gap {gap}");
            assert_eq!(l.failure, failed.failure);
            // Not owned by A: Retry → GameBusy rather than a second launch.
            assert!(h.send(user(Some(id), A::Retry)).is_empty());
            assert_eq!(h.phase(), LoginPhase::GameBusy);
        }
    }
}

#[test]
fn self_restart_stall_timer_restarts() {
    let mut h = H::new();
    let id = h.reach_awaiting(&official("A"), 2);
    h.at(60_000, FlowInput::Tick);
    let t = h.now;
    h.send(exited(2, t, 60_000));
    let t = h.now;
    h.send(started(3, t));
    assert_eq!(h.id(), id);
    h.at(STALL_AFTER_MS - 100, FlowInput::Tick);
    assert!(!h.flow.login().stalled);
    h.at(100, FlowInput::Tick);
    assert!(h.flow.login().stalled);
}
