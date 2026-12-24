//! Entry workflow tests: the way in, every way it can go wrong, several accounts at once.

use yehan_core::flow::{status_line, ClientEvent, Effect, EntryEvent, FlowInput, LoginFlow};
use yehan_core::*;

use LoginPhase as P;
use UserAction as A;

fn install(status: InstallStatus) -> InstallationReport {
    InstallationReport {
        status,
        game_dir: Some(r"D:\游戏 目录".to_string()),
        exe_path: Some(r"D:\游戏 目录\dwrg.exe".to_string()),
        source: Some(InstallSource::InstallRecord),
        signature_ok: status == InstallStatus::Ready,
        issues: Vec::new(),
        checked_at: 0,
    }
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

/// A flow with a clock.
struct H {
    flow: LoginFlow,
    now: Millis,
}

impl H {
    fn new(selection: Selection) -> H {
        let mut h = H {
            flow: LoginFlow::default(),
            now: 1_000_000,
        };
        h.send(FlowInput::InstallChanged(install(InstallStatus::Ready)));
        h.select(selection);
        h
    }
    fn send(&mut self, input: FlowInput) -> Vec<Effect> {
        self.now += 10;
        self.flow.handle(input, self.now)
    }
    fn select(&mut self, selection: Selection) {
        assert!(self
            .send(FlowInput::SelectionChanged { selection })
            .is_empty());
    }
    fn begin(&mut self) -> Vec<Effect> {
        self.send(FlowInput::Begin {
            network_check: false,
        })
    }
    fn click(&mut self, action: UserAction) -> Vec<Effect> {
        let request_id = self.flow.login().request_id;
        self.send(FlowInput::User { request_id, action })
    }
    fn ev(&mut self, request_id: RequestId, event: EntryEvent) -> Vec<Effect> {
        self.send(FlowInput::Entry { request_id, event })
    }
    fn stage(&mut self, pid: u32, stage: ClientStage) -> Vec<Effect> {
        self.send(FlowInput::Client(ClientEvent::Stage { pid, stage }))
    }
    fn wait(&mut self, ms: Millis) {
        self.now += ms;
        assert!(
            self.send(FlowInput::Tick).is_empty(),
            "ticks have no effects"
        );
    }
    fn view(&self) -> LoginSnapshot {
        self.flow.login()
    }
    fn phase(&self) -> LoginPhase {
        self.view().phase
    }
    fn id(&self) -> RequestId {
        self.view().request_id.expect("an entry")
    }
    fn status(&self) -> (Tone, String) {
        let i = install(InstallStatus::Ready);
        status_line(&i, &self.flow.games(), &self.view(), NetworkState::Online)
    }
    /// From the click to the lobby for the current selection.
    fn enter(&mut self, pid: u32) -> RequestId {
        self.begin();
        let id = self.id();
        self.ev(id, EntryEvent::SignInShown);
        self.ev(id, EntryEvent::SignedIn);
        self.ev(id, EntryEvent::GameStarted { pid });
        self.ev(id, EntryEvent::HandedOver { pid });
        self.stage(pid, ClientStage::SignedIn);
        assert_eq!(self.phase(), P::InGame);
        id
    }
}

#[test]
fn the_whole_way_in() {
    let mut h = H::new(official("a"));
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::Idle, Some(A::ContinueLogin))
    );

    let fx = h.send(FlowInput::Begin {
        network_check: true,
    });
    let id = h.id();
    assert_eq!(fx, [Effect::ProbeNetwork { request_id: id }]);
    assert_eq!(h.phase(), P::Preparing);
    let fx = h.send(FlowInput::NetworkProbed {
        request_id: id,
        state: NetworkState::Online,
    });
    let enter = Effect::Enter {
        request_id: id,
        provider: ProviderRef::Official,
        profile_id: Some("a".into()),
    };
    assert_eq!(fx, [enter]);
    assert!(h.flow.enter_wanted(id));

    h.ev(id, EntryEvent::SignInShown);
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::SigningIn, Some(A::FocusClient))
    );
    assert_eq!(
        h.click(A::FocusClient),
        [show(id, ProviderRef::Official, Some("a"), None)]
    );
    h.ev(id, EntryEvent::SignedIn);
    assert_eq!(h.phase(), P::StartingGame);
    h.ev(id, EntryEvent::GameStarted { pid: 7 });
    h.stage(7, ClientStage::Patching);
    assert!(h.view().detail.unwrap().contains("更新资源"));
    h.stage(7, ClientStage::LoginPage);
    h.stage(7, ClientStage::Patching);
    assert_eq!(
        h.flow.games()[0].stage,
        ClientStage::LoginPage,
        "late patch lines do not count"
    );
    h.ev(id, EntryEvent::HandedOver { pid: 7 });
    assert_eq!(h.phase(), P::Entering, "not yet proven");
    let fx = h.stage(7, ClientStage::SignedIn);
    assert_eq!(
        fx,
        [Effect::RecordConfirmed {
            profile_id: "a".into(),
            at: h.now
        }]
    );
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::InGame, Some(A::ReturnToGame))
    );
    assert!(h.stage(7, ClientStage::ChoosePlatform).is_empty());
    assert!(h.view().message.contains("角色平台"));
    h.stage(7, ClientStage::Lobby);
    assert_eq!(h.view().message, "已进入游戏。");
    assert_eq!(h.status(), (Tone::Ok, "游戏运行中".into()));
    assert_eq!(h.click(A::ReturnToGame), [Effect::FocusGame { pid: 7 }]);
    assert_eq!(
        h.begin(),
        [Effect::FocusGame { pid: 7 }],
        "never a second client per account"
    );

    h.ev(
        id,
        EntryEvent::GameExited {
            pid: 7,
            ran_for_ms: 90_000,
        },
    );
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::Idle, Some(A::ContinueLogin))
    );
    assert!(h.flow.games().is_empty());
}

fn show(id: RequestId, provider: ProviderRef, profile: Option<&str>, pid: Option<u32>) -> Effect {
    Effect::ShowSignIn {
        request_id: id,
        provider,
        profile_id: profile.map(str::to_string),
        pid,
    }
}

#[test]
fn several_accounts_play_side_by_side() {
    let mut h = H::new(official("a"));
    let a = h.enter(7);
    h.select(channel(ChannelId::Xiaomi, Some("b")));
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::Idle, Some(A::ContinueLogin))
    );
    let b = h.enter(8);
    assert_ne!(a, b);
    let games = h.flow.games();
    assert_eq!(games.len(), 2);
    assert_eq!(
        (games[0].pid, games[0].profile_id.as_deref()),
        (7, Some("a"))
    );
    assert_eq!(
        (games[1].pid, games[1].profile_id.as_deref()),
        (8, Some("b"))
    );
    assert_eq!(
        games[1].provider,
        Some(ProviderRef::Channel {
            channel: ChannelId::Xiaomi
        })
    );
    assert_eq!(h.status().1, "2 个游戏运行中");
    h.ev(
        b,
        EntryEvent::GameExited {
            pid: 8,
            ran_for_ms: 60_000,
        },
    );
    assert_eq!(h.phase(), P::Idle);
    assert_eq!(h.status().1, "游戏运行中");
    h.select(official("a"));
    assert_eq!((h.phase(), h.id()), (P::InGame, a));
}

#[test]
fn an_entry_goes_on_while_another_account_is_on_screen() {
    let mut h = H::new(official("a"));
    h.begin();
    let a = h.id();
    h.ev(a, EntryEvent::SignInShown);
    h.select(official("b"));
    assert_eq!(h.phase(), P::Idle);
    assert_eq!(
        h.status().1,
        "已找到游戏",
        "says nothing about the other account"
    );
    assert!(h.flow.any_waiting() && !h.flow.is_waiting());
    let others = h.flow.logins();
    assert_eq!(others.len(), 1, "but its card does");
    assert_eq!(
        (others[0].profile_id.as_deref(), others[0].phase),
        (Some("a"), P::SigningIn)
    );
    assert!(h.flow.in_use(Some("a")) && !h.flow.in_use(Some("b")) && !h.flow.in_use(None));
    let fx = h.ev(a, EntryEvent::Failed(FailureReason::LaunchFailed));
    assert!(matches!(&fx[..], [Effect::Notice { profile_id: Some(p), .. }] if p == "a"));
    h.select(official("a"));
    assert_eq!(
        h.view().failure,
        Some(FailureReason::LaunchFailed),
        "still there to be read"
    );
    h.select(official("b"));
    h.select(official("a"));
    assert_eq!(h.phase(), P::Idle, "but only once");
}

#[test]
fn second_click_does_not_start_twice() {
    let mut h = H::new(official("a"));
    assert_eq!(h.begin().len(), 1);
    let id = h.id();
    assert!(h.begin().is_empty());
    h.ev(id, EntryEvent::SignInShown);
    assert_eq!(
        h.begin(),
        [show(id, ProviderRef::Official, Some("a"), None)]
    );
    h.ev(id, EntryEvent::SignedIn);
    assert!(h.begin().is_empty());
    assert_eq!(h.id(), id);
}

#[test]
fn cancel_before_the_game_starts() {
    let mut h = H::new(official("a"));
    h.begin();
    let id = h.id();
    assert_eq!(h.click(A::Cancel), [Effect::CancelEntry { request_id: id }]);
    assert!(
        !h.flow.enter_wanted(id),
        "a late permission prompt must not open the window"
    );
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::Cancelled, Some(A::ContinueLogin))
    );
    h.ev(id, EntryEvent::SignInShown);
    h.ev(id, EntryEvent::Ended);
    assert_eq!(h.phase(), P::Cancelled, "late news changes nothing");
    h.begin();
    assert!(h.id() > id);
    let id = h.id();
    h.ev(id, EntryEvent::SignInShown);
    h.ev(id, EntryEvent::Dismissed);
    h.ev(id, EntryEvent::Ended);
    assert_eq!(h.phase(), P::Cancelled, "closing the window is a cancel");
}

#[test]
fn a_card_acts_on_its_own_entry() {
    let mut h = H::new(channel(ChannelId::Bilibili, Some("a")));
    h.begin();
    let a = h.id();
    h.ev(a, EntryEvent::SignInShown);
    h.select(official("b"));
    h.begin();
    let b = h.id();
    let mut on = |request_id, action| {
        h.send(FlowInput::User {
            request_id: Some(request_id),
            action,
        })
    };
    let provider = ProviderRef::Channel {
        channel: ChannelId::Bilibili,
    };
    assert_eq!(on(a, A::ShowSteps), [Effect::ShowSteps { provider }]);
    assert_eq!(on(a, A::FocusClient), [show(a, provider, Some("a"), None)]);
    assert_eq!(on(a, A::Cancel), [Effect::CancelEntry { request_id: a }]);
    assert_eq!(h.id(), b, "the other one goes on");
    let phases: Vec<_> = h.flow.logins().iter().map(|l| l.phase).collect();
    assert_eq!(phases, [P::Cancelled, P::Preparing]);
}

#[test]
fn a_running_client_cannot_be_cancelled() {
    let mut h = H::new(official("a"));
    h.begin();
    let id = h.id();
    h.ev(id, EntryEvent::SignedIn);
    h.ev(id, EntryEvent::GameStarted { pid: 7 });
    assert!(!h.view().actions.contains(&A::Cancel));
    assert!(h.click(A::Cancel).is_empty());
    assert_eq!(h.phase(), P::StartingGame);
}

#[test]
fn signing_out_inside_the_game() {
    let mut h = H::new(official("a"));
    let id = h.enter(7);
    h.stage(7, ClientStage::Lobby);
    h.stage(7, ClientStage::LoginPage);
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::SignedOut, Some(A::Relogin))
    );
    h.ev(id, EntryEvent::AskedAgain { pid: 7 });
    let reopen = show(id, ProviderRef::Official, Some("a"), Some(7));
    assert_eq!(h.click(A::Relogin), std::slice::from_ref(&reopen));
    assert_eq!(h.begin(), [reopen]);
    h.ev(id, EntryEvent::SignInShown);
    assert_eq!(h.phase(), P::SigningIn);
    h.ev(id, EntryEvent::Dismissed);
    assert_eq!(h.phase(), P::SignedOut, "the client still waits");
    h.ev(id, EntryEvent::SignInShown);
    h.ev(id, EntryEvent::SignedIn);
    assert_eq!(h.phase(), P::Entering);
    h.ev(id, EntryEvent::HandedOver { pid: 7 });
    assert_eq!(h.stage(7, ClientStage::SignedIn).len(), 1);
    assert_eq!(h.phase(), P::InGame);
    // Signed in again by the client itself: no action of ours needed.
    h.stage(7, ClientStage::LoginPage);
    h.stage(7, ClientStage::SignedIn);
    assert_eq!(h.phase(), P::InGame);
}

#[test]
fn client_that_restarts_itself_after_an_update() {
    let mut h = H::new(official("a"));
    h.begin();
    let id = h.id();
    h.ev(id, EntryEvent::SignedIn);
    h.ev(id, EntryEvent::GameStarted { pid: 7 });
    h.ev(
        id,
        EntryEvent::GameExited {
            pid: 7,
            ran_for_ms: 3_000,
        },
    );
    assert_eq!(h.phase(), P::StartingGame, "it may come back");
    assert!(h.view().message.contains("关闭") && h.view().primary.is_none());
    assert_eq!(h.status(), (Tone::Warn, "游戏已关闭".into()));
    assert!(h.begin().is_empty(), "no second client meanwhile");
    h.wait(3_600_000);
    h.ev(id, EntryEvent::GameStarted { pid: 9 });
    assert_eq!((h.phase(), h.view().failure), (P::StartingGame, None));
    h.ev(id, EntryEvent::HandedOver { pid: 7 });
    assert_eq!(h.phase(), P::StartingGame, "about the old process");
    h.ev(id, EntryEvent::HandedOver { pid: 9 });
    h.stage(9, ClientStage::SignedIn);
    // Closed normally, then back again: still the same account.
    h.ev(
        id,
        EntryEvent::GameExited {
            pid: 9,
            ran_for_ms: 100_000,
        },
    );
    assert_eq!(h.phase(), P::Idle);
    h.ev(id, EntryEvent::GameStarted { pid: 10 });
    assert_eq!((h.phase(), h.id()), (P::StartingGame, id));
}

#[test]
fn a_new_entry_replaces_a_closed_one() {
    let mut h = H::new(official("a"));
    let old = h.enter(7);
    h.send(FlowInput::Client(ClientEvent::Gone { pid: 7 }));
    h.begin();
    let new = h.id();
    assert!(new > old);
    h.ev(
        old,
        EntryEvent::GameExited {
            pid: 7,
            ran_for_ms: 5,
        },
    );
    h.ev(old, EntryEvent::Ended);
    assert_eq!((h.phase(), h.id()), (P::Preparing, new));
}

#[test]
fn a_scanned_channel_speaks_of_scanning() {
    let detail = |id, event| {
        let mut h = H::new(channel(id, None));
        h.begin();
        let id = h.id();
        h.ev(id, event);
        h.view().detail.unwrap()
    };
    let refused = || EntryEvent::Failed(FailureReason::ChannelRefused);
    let shown = detail(ChannelId::Ewan, EntryEvent::SignInShown);
    assert!(shown.contains("扫描二维码") && shown.contains("三天"));
    assert!(detail(ChannelId::Ewan, refused()).contains("再用手机扫一次码"));
    assert!(detail(ChannelId::Xiaomi, EntryEvent::SignInShown).contains("小米账号"));
    assert!(detail(ChannelId::Xiaomi, refused()).contains("改用手机上的游戏扫码"));
}

#[test]
fn failures_say_what_to_do() {
    use FailureReason as F;
    for (reason, primary) in [
        (F::PermissionDeclined, A::Retry),
        (F::PlatformRunning, A::Retry),
        (F::StillEntering, A::Retry),
        (F::OtherWindowsAccount, A::Retry),
        (F::SignInUnavailable, A::Retry),
        (F::ChannelRefused, A::Retry),
        (F::LaunchFailed, A::Retry),
        (F::Internal, A::Retry),
        (F::InstallInvalid, A::ChooseInstall),
    ] {
        let mut h = H::new(official("a"));
        h.begin();
        let id = h.id();
        h.ev(id, EntryEvent::Failed(reason));
        h.ev(id, EntryEvent::Ended);
        let v = h.view();
        assert_eq!(
            (v.phase, v.failure, v.primary),
            (P::Failed, Some(reason), Some(primary))
        );
        assert!(!v.message.is_empty() && !v.actions.contains(&primary));
        // With the client already running, the way on is to sign in again.
        let mut h = H::new(official("a"));
        let id = h.enter(7);
        h.ev(id, EntryEvent::Failed(reason));
        assert_eq!(
            (h.phase(), h.view().primary),
            (P::SignedOut, Some(A::Relogin))
        );
    }
}

#[test]
fn install_and_network_problems() {
    let mut h = H::new(official("a"));
    for (status, reason) in [
        (InstallStatus::Missing, FailureReason::GameNotFound),
        (InstallStatus::Invalid, FailureReason::InstallInvalid),
    ] {
        h.send(FlowInput::InstallChanged(install(status)));
        assert_eq!(h.view().primary, Some(A::ChooseInstall));
        assert!(h.begin().is_empty());
        assert_eq!(h.view().failure, Some(reason));
        h.send(FlowInput::InstallChanged(install(InstallStatus::Ready)));
        assert_eq!(
            (h.phase(), h.view().primary),
            (P::Idle, Some(A::ContinueLogin))
        );
    }
    h.send(FlowInput::InstallChanged(install(InstallStatus::Checking)));
    assert!(h.begin().is_empty());
    assert_eq!((h.phase(), h.view().primary), (P::Idle, None));

    h.send(FlowInput::InstallChanged(install(InstallStatus::Ready)));
    h.send(FlowInput::Begin {
        network_check: true,
    });
    let id = h.id();
    let fx = h.send(FlowInput::NetworkProbed {
        request_id: id,
        state: NetworkState::Offline,
    });
    assert!(fx.is_empty());
    assert_eq!(h.view().failure, Some(FailureReason::NetworkUnavailable));
    let late = FlowInput::NetworkProbed {
        request_id: id,
        state: NetworkState::Online,
    };
    assert!(h.send(late).is_empty(), "too late");
}

#[test]
fn losing_the_courier() {
    let mut h = H::new(official("a"));
    h.enter(7);
    h.select(official("b"));
    h.begin();
    h.send(FlowInput::CourierLost);
    assert_eq!(h.view().failure, Some(FailureReason::SignInUnavailable));
    h.select(official("a"));
    assert_eq!(h.phase(), P::InGame, "the client does not need it any more");
    h.stage(7, ClientStage::LoginPage);
    h.click(A::Relogin);
    let id = h.id();
    h.ev(id, EntryEvent::SignInShown);
    h.send(FlowInput::CourierLost);
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::SignedOut, Some(A::Relogin))
    );
}

#[test]
fn stalls_are_explained_and_end_with_progress() {
    let mut h = H::new(official("a"));
    h.begin();
    let id = h.id();
    h.wait(STALL_AFTER_MS - 100);
    assert!(!h.view().stalled);
    h.wait(200);
    assert!(h.view().stalled && h.view().detail.unwrap().contains("Windows"));
    assert_eq!(h.status(), (Tone::Warn, "没有看到登录窗口".into()));
    h.ev(id, EntryEvent::SignInShown);
    h.wait(3_600_000);
    assert!(!h.view().stalled, "signing in may take any time");
    h.ev(id, EntryEvent::SignedIn);
    h.ev(id, EntryEvent::GameStarted { pid: 7 });
    h.wait(GAME_STALL_AFTER_MS);
    assert_eq!(
        (h.view().stalled, h.view().primary),
        (true, Some(A::ReturnToGame))
    );
    h.stage(7, ClientStage::Patching);
    assert!(!h.view().stalled);
}

#[test]
fn without_log_reading_the_hand_over_is_the_last_fact() {
    let mut h = H::new(official("a"));
    h.send(FlowInput::LogObserved(false));
    h.begin();
    let id = h.id();
    h.ev(id, EntryEvent::GameStarted { pid: 7 });
    h.ev(id, EntryEvent::HandedOver { pid: 7 });
    assert_eq!(
        (h.phase(), h.view().message.as_str()),
        (P::InGame, "游戏运行中。")
    );
    // Switched off while waiting for the log.
    let mut h = H::new(official("a"));
    h.begin();
    let id = h.id();
    h.ev(id, EntryEvent::GameStarted { pid: 7 });
    h.ev(id, EntryEvent::HandedOver { pid: 7 });
    assert_eq!(h.phase(), P::Entering);
    h.send(FlowInput::LogObserved(false));
    assert_eq!(h.phase(), P::InGame);
}

#[test]
fn clients_of_an_earlier_run_and_of_others() {
    let mut h = H::new(official("a"));
    h.send(FlowInput::Client(ClientEvent::Appeared {
        pid: 5,
        since: 500,
    }));
    h.send(FlowInput::Client(ClientEvent::Appeared {
        pid: 6,
        since: 400,
    }));
    assert_eq!(h.phase(), P::Idle, "someone else's client does not block");
    h.send(FlowInput::Adopt {
        pid: 5,
        since: 500,
        selection: official("a"),
    });
    assert_eq!(
        (h.phase(), h.view().primary),
        (P::InGame, Some(A::ReturnToGame))
    );
    let games = h.flow.games();
    assert_eq!(
        (games[0].pid, games[0].request_id),
        (6, None),
        "oldest first"
    );
    assert_eq!(games[1].profile_id.as_deref(), Some("a"));
    // The player signs out: only its login page tells.
    h.select(official("b"));
    let fx = h.stage(5, ClientStage::LoginPage);
    assert!(matches!(&fx[..], [Effect::Notice { .. }]));
    h.select(official("a"));
    let id = h.id();
    assert_eq!(h.view().primary, Some(A::Relogin));
    h.ev(id, EntryEvent::SignedIn);
    h.ev(id, EntryEvent::NotAsked { pid: 5 });
    assert_eq!(h.view().primary, Some(A::ReturnToGame));
    assert!(h.view().detail.unwrap().contains("再点一次登录"));
    assert_eq!(h.status().1, "等你在游戏里点登录");
    h.wait(3_600_000);
    assert!(!h.view().stalled);
    h.ev(id, EntryEvent::GameAsked { pid: 5 });
    assert_eq!((h.phase(), h.view().primary), (P::Entering, None));
    h.ev(id, EntryEvent::HandedOver { pid: 5 });
    h.stage(5, ClientStage::SignedIn);
    assert_eq!(h.phase(), P::InGame);
    h.send(FlowInput::Client(ClientEvent::Gone { pid: 5 }));
    assert_eq!(h.phase(), P::Idle);
}

#[test]
fn a_client_that_closes_before_the_sign_in() {
    // It does not come back.
    let start = || {
        let mut h = H::new(official("a"));
        h.begin();
        let id = h.id();
        h.ev(id, EntryEvent::SignedIn);
        h.ev(id, EntryEvent::GameStarted { pid: 7 });
        h.send(FlowInput::Client(ClientEvent::Gone { pid: 7 }));
        (h, id)
    };
    let (mut h, id) = start();
    h.ev(id, EntryEvent::Ended);
    assert_eq!(
        (h.phase(), h.view().failure),
        (P::Failed, Some(FailureReason::ExitedEarly))
    );
    // The user does not want to wait.
    let (mut h, id) = start();
    assert_eq!(h.click(A::Cancel), [Effect::CancelEntry { request_id: id }]);
    h.ev(id, EntryEvent::Ended);
    assert_eq!(h.phase(), P::Cancelled);
    assert!(h.click(A::Cancel).is_empty());
    assert_eq!(h.phase(), P::Idle, "the message can be put away");
    // No courier left that would wait.
    let (mut h, _) = start();
    h.send(FlowInput::CourierLost);
    assert_eq!(h.phase(), P::Failed);

    // The login window for a running client outlives it.
    let mut h = H::new(official("a"));
    let id = h.enter(7);
    h.ev(id, EntryEvent::AskedAgain { pid: 7 });
    h.ev(id, EntryEvent::SignInShown);
    h.send(FlowInput::Client(ClientEvent::Gone { pid: 7 }));
    assert_eq!(h.phase(), P::SigningIn);
    h.ev(id, EntryEvent::SignedIn);
    h.ev(id, EntryEvent::GameStarted { pid: 8 });
    assert_eq!(h.phase(), P::StartingGame);
}

#[test]
fn a_removed_profile_leaves_no_login_behind() {
    let removed = |p: &str| FlowInput::ProfileRemoved {
        profile_id: p.into(),
    };
    let mut h = H::new(official("a"));
    h.begin();
    let id = h.id();
    assert!(h.send(removed("b")).is_empty());
    assert!(h.flow.any_entering());
    assert_eq!(
        h.send(removed("a")),
        [Effect::CancelEntry { request_id: id }]
    );
    assert_eq!(h.phase(), P::Idle);
    assert!(!h.flow.any_entering());
    h.enter(7);
    assert!(h.flow.plays("a") && !h.flow.plays("b"));
    assert!(h.send(removed("a")).is_empty());
    assert!(h.flow.plays("a"), "a running client is never lost");
}

#[test]
fn entries_that_need_the_user() {
    let mut h = H::new(official("a"));
    let a = h.enter(7);
    assert!(h.flow.stuck().is_empty() && !h.flow.any_entering());
    h.stage(7, ClientStage::LoginPage);
    h.select(official("b"));
    h.begin();
    let b = h.id();
    h.ev(b, EntryEvent::Failed(FailureReason::StillEntering));
    assert_eq!(h.flow.stuck(), [a, b]);
}

#[test]
fn guests_and_buttons_without_an_entry() {
    let none = Selection {
        mode: ServerMode::Channel,
        profile_id: None,
        channel: None,
    };
    let mut h = H::new(none);
    assert_eq!(h.view().primary, Some(A::PickChannel));
    assert_eq!(h.begin(), [Effect::OpenChannelPicker]);
    h.select(channel(ChannelId::Bilibili, None));
    h.begin();
    let id = h.id();
    h.ev(id, EntryEvent::SignInShown);
    assert!(h.view().detail.unwrap().contains("哔哩哔哩"));
    assert!(h.ev(id, EntryEvent::SignedIn).is_empty());
    let steps = [Effect::ShowSteps {
        provider: ProviderRef::Channel {
            channel: ChannelId::Bilibili,
        },
    }];
    assert_eq!(h.click(A::ShowSteps), steps);
    for (action, effect) in [
        (A::SwitchAccount, Effect::OpenProfilePicker),
        (A::PickChannel, Effect::OpenChannelPicker),
        (A::ChooseInstall, Effect::OpenInstallPicker),
        (A::Redetect, Effect::Redetect),
        (A::ViewDetails, Effect::OpenDiagnostics),
    ] {
        assert_eq!(
            h.send(FlowInput::User {
                request_id: None,
                action
            }),
            [effect]
        );
    }
    let stale = FlowInput::User {
        request_id: Some(id + 5),
        action: A::Cancel,
    };
    assert!(h.send(stale).is_empty());
    assert_eq!(h.phase(), P::StartingGame);
}

#[test]
fn status_line_without_an_entry() {
    let idle = LoginSnapshot::default();
    let line = |s, n| status_line(&install(s), &[], &idle, n).1;
    assert_eq!(
        line(InstallStatus::Checking, NetworkState::Unknown),
        "正在检测游戏…"
    );
    assert_eq!(
        line(InstallStatus::Missing, NetworkState::Offline),
        "没有找到游戏"
    );
    assert_eq!(
        line(InstallStatus::Invalid, NetworkState::Online),
        "游戏文件校验未通过"
    );
    assert_eq!(
        line(InstallStatus::Ready, NetworkState::Offline),
        "网络不可用"
    );
    assert_eq!(
        line(InstallStatus::Ready, NetworkState::Unknown),
        "已找到游戏"
    );
}
