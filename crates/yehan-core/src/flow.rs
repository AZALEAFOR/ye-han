//! Login workflow state machine. OWNER: A04.
//!
//! The runtime (src-tauri/src/runtime.rs) feeds `FlowInput`s and executes the
//! returned `Effect`s. The machine never performs I/O itself.
//!
//! Invariants (see docs/ARCHITECTURE.md §3):
//! 1. At most one active request. `Begin` while active for the same selection is a no-op.
//! 2. `SelectionChanged` invalidates the active request; any later input carrying the
//!    old request id is ignored (late results never apply to the new selection).
//! 3. Game facts (`GameEvent`) are global and always update `GameSnapshot`, but only
//!    move the phase of the *current* request.
//! 4. Nothing here ever reports a verified login. `Confirmed` requires `ResultSource::User`.
//!
//! Decisions where docs/ARCHITECTURE.md §3 is silent (kept here so they are reviewable):
//! - Request ids start at 1, increase by one per new request and are never reused.
//!   Every `Begin` that produces a visible outcome (launch, failure, `GameBusy`, resume)
//!   gets a fresh id, so a `Retry` after `Failed` always runs under a new id.
//! - "Active" = `Preparing | OpeningPlatform | StartingGame | AwaitingClient`.
//!   Terminal = `Confirmed | Expired | Cancelled | Failed | GameBusy`; the last request
//!   stays visible until a new `Begin` or a `SelectionChanged`, which returns to `Idle`.
//! - `User { request_id: Some(id) }` with an id that is not the current request's is
//!   dropped entirely (stale button). `request_id: None` is accepted (idle buttons).
//! - `ContinueLogin / Retry / Relogin` replay the last `Begin` parameters (with the latest
//!   installation report) only while the selection is unchanged; otherwise they do
//!   nothing and the runtime must send a fresh `Begin`.
//! - Order of checks on `Begin`: channel chosen → install (Checking/Missing/Invalid) →
//!   game already running → platform presence (launch mode) → network probe → launch.
//! - Game already running on `Begin`:
//!   * the last *user-confirmed* selection is this one → no request; `FocusGame`.
//!   * the running client was launched by (or resumed for) this selection but not yet
//!     confirmed (e.g. after `Cancelled` or `Expired`) → a new request resumes directly
//!     in `AwaitingClient` (or `StartingGame` if no window yet) with `FocusGame`, no
//!     second launch.
//!   * otherwise → `GameBusy` (never kill, never launch).
//! - `Cancel` applies to the current request in an active phase, `Expired` or `Failed`
//!   (the table offers `cancel` there); it never closes the game.
//! - `ConfirmInGame` is accepted in `AwaitingClient`, in a stalled `StartingGame`
//!   while the process runs (window detection may miss a fullscreen client; the stalled
//!   view still lists only `redetect`/`cancel`), and in `GameBusy` (the user switched
//!   accounts inside the running client) — `GameBusy` offers it so it is no dead end.
//! - Double-launch guard: a pending direct launch (< `STALL_AFTER_MS`) is adopted by a
//!   new request instead of launching again; `LaunchResult` matches via `launch_ref`.
//! - A `ProcessStarted` within `STALL_AFTER_MS` of a `Failed(client_closed |
//!   exited_early)` resumes that same request in `StartingGame` (self-restarting client).
//! - `Cancel` is a no-op in `GameBusy` (nothing to cancel; the game is never touched).
//! - `ProcessExited` with a pid different from the tracked one is ignored.
//! - After `ProcessExited`: `Confirmed` and `GameBusy` fall back to `Idle`; `Cancelled`,
//!   `Expired` and `Failed` stay visible.
//! - `LaunchGame` (offered on `Failed(platform_missing)`) starts a new request that
//!   launches directly, without a network probe; it is a no-op while a request is active.
//! - The stall timer counts from the launch and is reset by any progress: a launch
//!   result, `ProcessStarted`, `WindowShown`, or a client stage. Ticks never emit effects.

use crate::contract::*;
use crate::providers;

/// How the runtime should start the game for a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchKind {
    /// ShellExecute `fevergames://mygame/?gameId=<id>`.
    Platform,
    /// CreateProcess on the validated `dwrg.exe`.
    Direct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlowInput {
    /// The user pressed the primary login action for the current selection.
    Begin {
        selection: Selection,
        provider: ProviderRef,
        install: InstallationReport,
        launch_mode: LaunchMode,
        network_check: bool,
        /// The selected profile's role platform (official profiles), used only for the
        /// guidance text ("在登录界面使用网易账号登录（安卓角色）"). `None` for guests.
        role_platform: Option<RolePlatform>,
    },
    /// Selection changed in the UI (tab, profile or channel).
    SelectionChanged {
        selection: Selection,
    },
    Cancel {
        request_id: RequestId,
    },
    /// A workflow button. `request_id` is `None` for actions offered while idle.
    User {
        request_id: Option<RequestId>,
        action: UserAction,
    },
    NetworkProbed {
        request_id: RequestId,
        state: NetworkState,
    },
    LaunchResult {
        request_id: RequestId,
        kind: LaunchKind,
        ok: bool,
    },
    Game(GameEvent),
    InstallChanged(InstallationReport),
    /// Periodic tick (about 1 s) for stall detection.
    Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    ProbeNetwork {
        request_id: RequestId,
    },
    Launch {
        request_id: RequestId,
        kind: LaunchKind,
    },
    FocusGame,
    FocusPlatform,
    /// Persist "user confirmed entering the game" for this profile.
    RecordConfirmed {
        profile_id: ProfileId,
        at: Millis,
    },
    /// UI-only effects the runtime forwards as events.
    OpenProfilePicker,
    OpenChannelPicker,
    OpenInstallPicker,
    OpenDiagnostics,
    ShowSteps {
        provider: ProviderRef,
    },
    Redetect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BeginParams {
    selection: Selection,
    provider: ProviderRef,
    install: InstallationReport,
    launch_mode: LaunchMode,
    network_check: bool,
    role_platform: Option<RolePlatform>,
}

#[derive(Clone, Debug)]
struct Request {
    id: RequestId,
    selection: Selection,
    provider: ProviderRef,
    role_platform: Option<RolePlatform>,
    phase: LoginPhase,
    /// Launch kind chosen at `Begin`; `None` for requests that never launch.
    kind: Option<LaunchKind>,
    /// The request whose `Effect::Launch` this request waits on: itself, or an earlier
    /// request whose direct launch it adopted (see `LoginFlow::launch`).
    launch_ref: Option<RequestId>,
    started_at: Millis,
    updated_at: Millis,
    last_progress: Millis,
    stalled: bool,
    failure: Option<FailureReason>,
    source: ResultSource,
}

impl Request {
    fn is_active(&self) -> bool {
        is_active_phase(self.phase)
    }
    fn is_launching(&self) -> bool {
        matches!(
            self.phase,
            LoginPhase::OpeningPlatform | LoginPhase::StartingGame
        )
    }
    fn set_phase(&mut self, phase: LoginPhase, now: Millis) {
        self.phase = phase;
        self.updated_at = now;
        self.last_progress = now;
        self.stalled = false;
    }
    fn fail(&mut self, reason: FailureReason, now: Millis) {
        self.set_phase(LoginPhase::Failed, now);
        self.failure = Some(reason);
    }
    fn progress(&mut self, now: Millis) {
        self.last_progress = now;
        if self.stalled {
            self.stalled = false;
            self.updated_at = now;
        }
    }
}

/// A `Launch` effect that has not yet been matched by a process or a failed result.
#[derive(Clone, Debug)]
struct PendingLaunch {
    request_id: RequestId,
    kind: LaunchKind,
    at: Millis,
    /// Selection of the request that is currently waiting on this launch.
    selection: Selection,
}

fn is_active_phase(phase: LoginPhase) -> bool {
    matches!(
        phase,
        LoginPhase::Preparing
            | LoginPhase::OpeningPlatform
            | LoginPhase::StartingGame
            | LoginPhase::AwaitingClient
    )
}

/// The state machine. Construct with `LoginFlow::default()`.
#[derive(Debug, Default)]
pub struct LoginFlow {
    /// Last issued request id (0 = none yet).
    last_id: RequestId,
    selection: Selection,
    install: Option<InstallationReport>,
    game: GameSnapshot,
    /// The latest request of the current selection (active or terminal).
    current: Option<Request>,
    last_begin: Option<BeginParams>,
    /// Selection whose request launched (or resumed) the running client.
    game_owner: Option<Selection>,
    /// Selection the user last confirmed in the running client.
    confirmed: Option<Selection>,
    /// The last `Launch` not yet matched by a process / failure.
    pending_launch: Option<PendingLaunch>,
    /// When the idle view last changed.
    touched: Option<Millis>,
}

impl LoginFlow {
    /// Apply one input at time `now` (Unix ms) and return the effects to run, in order.
    pub fn handle(&mut self, input: FlowInput, now: Millis) -> Vec<Effect> {
        match input {
            FlowInput::Begin {
                selection,
                provider,
                install,
                launch_mode,
                network_check,
                role_platform,
            } => self.begin(
                BeginParams {
                    selection,
                    provider,
                    install,
                    launch_mode,
                    network_check,
                    role_platform,
                },
                now,
            ),
            FlowInput::SelectionChanged { selection } => {
                self.select(selection, now);
                Vec::new()
            }
            FlowInput::Cancel { request_id } => {
                self.cancel(request_id, now);
                Vec::new()
            }
            FlowInput::User { request_id, action } => self.user(request_id, action, now),
            FlowInput::NetworkProbed { request_id, state } => {
                self.network_probed(request_id, state, now)
            }
            FlowInput::LaunchResult {
                request_id,
                kind,
                ok,
            } => {
                self.launch_result(request_id, kind, ok, now);
                Vec::new()
            }
            FlowInput::Game(event) => {
                self.game_event(event, now);
                Vec::new()
            }
            FlowInput::InstallChanged(report) => {
                self.install = Some(report);
                self.touched = Some(now);
                Vec::new()
            }
            FlowInput::Tick => {
                self.tick(now);
                Vec::new()
            }
        }
    }

    /// Current login view.
    pub fn login(&self) -> LoginSnapshot {
        match &self.current {
            None => self.idle_snapshot(),
            Some(r) => self.request_snapshot(r),
        }
    }

    /// Current game view folded from `GameEvent`s.
    pub fn game(&self) -> GameSnapshot {
        self.game.clone()
    }

    /// The id of the active (non-terminal) request, if any.
    pub fn active_request(&self) -> Option<RequestId> {
        self.current
            .as_ref()
            .filter(|r| r.is_active())
            .map(|r| r.id)
    }

    /// The selection the flow currently believes is on screen.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// The last installation report seen (from `Begin` or `InstallChanged`).
    pub fn install(&self) -> Option<&InstallationReport> {
        self.install.as_ref()
    }

    // ───────────────────────────── inputs ─────────────────────────────

    fn select(&mut self, selection: Selection, now: Millis) {
        if selection == self.selection {
            return;
        }
        self.selection = selection;
        // Invalidate whatever request belonged to the previous selection; its id is now
        // stale and every later input carrying it is ignored.
        self.current = None;
        self.touched = Some(now);
    }

    fn begin(&mut self, p: BeginParams, now: Millis) -> Vec<Effect> {
        self.select(p.selection.clone(), now);
        self.install = Some(p.install.clone());

        if let Some(r) = &self.current {
            if r.is_active() {
                // Invariant 1: repeated clicks never start a second request.
                return Vec::new();
            }
            if r.phase == LoginPhase::GameBusy && self.game_running() {
                return Vec::new();
            }
        }

        let sel = p.selection.clone();
        if sel.mode == ServerMode::Channel && sel.channel.is_none() {
            return vec![Effect::OpenChannelPicker];
        }
        if p.install.status == InstallStatus::Checking {
            // Detection not finished: stay idle, launch nothing.
            self.current = None;
            return Vec::new();
        }

        self.last_begin = Some(p.clone());
        let matches_selection = p.provider.mode() == sel.mode
            && match p.provider {
                ProviderRef::Official => true,
                ProviderRef::Channel { channel } => sel.channel == Some(channel),
            };
        if !matches_selection {
            self.new_request(&p, LoginPhase::Failed, None, now).failure =
                Some(FailureReason::Internal);
            return Vec::new();
        }

        match p.install.status {
            InstallStatus::Missing => {
                self.new_request(&p, LoginPhase::Failed, None, now).failure =
                    Some(FailureReason::GameNotFound);
                return Vec::new();
            }
            InstallStatus::Invalid => {
                self.new_request(&p, LoginPhase::Failed, None, now).failure =
                    Some(FailureReason::InstallInvalid);
                return Vec::new();
            }
            InstallStatus::Checking | InstallStatus::Ready | InstallStatus::Running => {}
        }

        if self.game_running() {
            return self.begin_while_running(&p, now);
        }

        let platform_ready = p.install.platform.status == PlatformStatus::Ready;
        let kind = match p.launch_mode {
            LaunchMode::Platform if !platform_ready => {
                self.new_request(&p, LoginPhase::Failed, None, now).failure =
                    Some(FailureReason::PlatformMissing);
                return Vec::new();
            }
            LaunchMode::Platform => LaunchKind::Platform,
            LaunchMode::Direct => LaunchKind::Direct,
            LaunchMode::Auto if platform_ready => LaunchKind::Platform,
            LaunchMode::Auto => LaunchKind::Direct,
        };

        if p.network_check {
            let r = self.new_request(&p, LoginPhase::Preparing, Some(kind), now);
            return vec![Effect::ProbeNetwork { request_id: r.id }];
        }
        self.new_request(&p, LoginPhase::Preparing, Some(kind), now);
        self.launch(now)
    }

    /// `Begin` while a game process is already running (see module docs).
    fn begin_while_running(&mut self, p: &BeginParams, now: Millis) -> Vec<Effect> {
        let sel = &p.selection;
        if self.confirmed.as_ref() == Some(sel) {
            let keep = self
                .current
                .as_ref()
                .is_some_and(|r| r.phase == LoginPhase::Confirmed && &r.selection == sel);
            if !keep {
                self.current = None;
                self.touched = Some(now);
            }
            return vec![Effect::FocusGame];
        }
        if self.game_owner.as_ref() == Some(sel) {
            let phase = if self.game.window_found {
                LoginPhase::AwaitingClient
            } else {
                LoginPhase::StartingGame
            };
            self.new_request(p, phase, Some(LaunchKind::Direct), now);
            return vec![Effect::FocusGame];
        }
        self.new_request(p, LoginPhase::GameBusy, None, now);
        Vec::new()
    }

    fn new_request(
        &mut self,
        p: &BeginParams,
        phase: LoginPhase,
        kind: Option<LaunchKind>,
        now: Millis,
    ) -> &mut Request {
        self.last_id += 1;
        self.current.insert(Request {
            id: self.last_id,
            selection: p.selection.clone(),
            provider: p.provider,
            role_platform: p.role_platform,
            phase,
            kind,
            launch_ref: None,
            started_at: now,
            updated_at: now,
            last_progress: now,
            stalled: false,
            failure: None,
            source: ResultSource::None,
        })
    }

    /// Move the current request from `Preparing` to launching and emit the launch.
    ///
    /// Double-launch guard: if a *direct* launch from an earlier request is still
    /// pending (no process, no failure, issued less than `STALL_AFTER_MS` ago), the new
    /// request adopts it instead of starting a second client: it waits in
    /// `StartingGame` with `launch_ref` = the earlier request id and no `Launch` is
    /// emitted. A pending *platform* launch is re-issued normally, because opening the
    /// protocol again only brings the platform forward.
    fn launch(&mut self, now: Millis) -> Vec<Effect> {
        let Some(r) = self.current.as_mut() else {
            return Vec::new();
        };
        if let Some(pending) = self.pending_launch.as_mut() {
            if pending.kind == LaunchKind::Direct && now - pending.at < STALL_AFTER_MS {
                r.set_phase(LoginPhase::StartingGame, now);
                r.launch_ref = Some(pending.request_id);
                pending.selection = r.selection.clone();
                return Vec::new();
            }
        }
        let kind = r.kind.unwrap_or(LaunchKind::Direct);
        r.set_phase(
            match kind {
                LaunchKind::Platform => LoginPhase::OpeningPlatform,
                LaunchKind::Direct => LoginPhase::StartingGame,
            },
            now,
        );
        r.launch_ref = Some(r.id);
        self.pending_launch = Some(PendingLaunch {
            request_id: r.id,
            kind,
            at: now,
            selection: r.selection.clone(),
        });
        vec![Effect::Launch {
            request_id: r.id,
            kind,
        }]
    }

    fn current_mut(&mut self, id: RequestId) -> Option<&mut Request> {
        self.current.as_mut().filter(|r| r.id == id)
    }

    fn network_probed(&mut self, id: RequestId, state: NetworkState, now: Millis) -> Vec<Effect> {
        let running = self.game_running();
        let Some(r) = self.current_mut(id) else {
            return Vec::new();
        };
        if r.phase != LoginPhase::Preparing {
            return Vec::new();
        }
        if state == NetworkState::Offline {
            r.fail(FailureReason::NetworkUnavailable, now);
            return Vec::new();
        }
        // A client may have appeared while probing (started outside 夜函).
        if running {
            let (selection, provider, role_platform) =
                (r.selection.clone(), r.provider, r.role_platform);
            let p = BeginParams {
                selection,
                provider,
                role_platform,
                install: self.install.clone().expect("set by begin"),
                launch_mode: LaunchMode::Direct,
                network_check: false,
            };
            self.current = None;
            return self.begin_while_running(&p, now);
        }
        self.launch(now)
    }

    /// Applies to the current request iff it waits on launch `id` (its own or an
    /// adopted one). A failed result always clears the matching pending launch.
    fn launch_result(&mut self, id: RequestId, kind: LaunchKind, ok: bool, now: Millis) {
        if !ok
            && self
                .pending_launch
                .as_ref()
                .is_some_and(|p| p.request_id == id && p.kind == kind)
        {
            self.pending_launch = None;
        }
        let Some(r) = self
            .current
            .as_mut()
            .filter(|r| r.launch_ref == Some(id) && r.is_launching())
        else {
            return;
        };
        if ok {
            r.progress(now);
        } else {
            r.fail(FailureReason::LaunchFailed, now);
        }
    }

    fn cancel(&mut self, id: RequestId, now: Millis) {
        let Some(r) = self.current_mut(id) else {
            return;
        };
        if r.is_active() || matches!(r.phase, LoginPhase::Expired | LoginPhase::Failed) {
            r.set_phase(LoginPhase::Cancelled, now);
            r.failure = None;
            r.source = ResultSource::None;
        }
    }

    fn tick(&mut self, now: Millis) {
        if let Some(r) = self.current.as_mut() {
            if r.is_launching() && !r.stalled && now - r.last_progress >= STALL_AFTER_MS {
                r.stalled = true;
                r.updated_at = now;
            }
        }
    }

    fn game_event(&mut self, event: GameEvent, now: Millis) {
        match event {
            GameEvent::ProcessStarted { pid, at } => {
                self.game = GameSnapshot {
                    run: GameRunState::Starting,
                    pid: Some(pid),
                    since: Some(at),
                    stage: ClientStage::Unknown,
                    window_found: false,
                };
                let launched = self.pending_launch.take().map(|p| p.selection);
                self.game_owner = match self.current.as_mut() {
                    Some(r) if r.is_launching() => {
                        if r.phase == LoginPhase::OpeningPlatform {
                            r.set_phase(LoginPhase::StartingGame, now);
                        } else {
                            r.progress(now);
                        }
                        Some(r.selection.clone())
                    }
                    // The client restarted itself shortly after closing (e.g. after an
                    // update): resume the same request instead of leaving it failed.
                    Some(r)
                        if r.phase == LoginPhase::Failed
                            && matches!(
                                r.failure,
                                Some(FailureReason::ClientClosed | FailureReason::ExitedEarly)
                            )
                            && now - r.updated_at < STALL_AFTER_MS =>
                    {
                        r.set_phase(LoginPhase::StartingGame, now);
                        r.failure = None;
                        Some(r.selection.clone())
                    }
                    _ => launched,
                };
                self.confirmed = None;
            }
            GameEvent::WindowShown { pid, at } => {
                if self.game.pid.is_some_and(|p| p != pid) {
                    return;
                }
                self.game.run = GameRunState::Running;
                self.game.pid = Some(pid);
                self.game.since.get_or_insert(at);
                self.game.window_found = true;
                self.client_ready(now);
            }
            GameEvent::Stage { stage, .. } => {
                self.game.stage = stage;
                match stage {
                    ClientStage::SdkReady => self.client_ready(now),
                    ClientStage::Booting | ClientStage::Patching => {
                        if let Some(r) = self.current.as_mut().filter(|r| r.is_launching()) {
                            r.progress(now);
                        }
                    }
                    ClientStage::Unknown | ClientStage::Exiting => {}
                }
            }
            GameEvent::ProcessExited {
                pid,
                at,
                ran_for_ms,
            } => {
                if self.game.pid.is_some_and(|p| p != pid) {
                    return;
                }
                let early = ran_for_ms < EARLY_EXIT_MS;
                self.game = GameSnapshot {
                    run: if early {
                        GameRunState::ExitedEarly
                    } else {
                        GameRunState::NotRunning
                    },
                    pid: None,
                    since: Some(at),
                    stage: ClientStage::Unknown,
                    window_found: false,
                };
                self.game_owner = None;
                self.confirmed = None;
                self.pending_launch = None;
                self.touched = Some(now);
                match self.current.as_mut() {
                    Some(r) if r.is_launching() || r.phase == LoginPhase::AwaitingClient => {
                        r.fail(
                            if early {
                                FailureReason::ExitedEarly
                            } else {
                                FailureReason::ClientClosed
                            },
                            now,
                        );
                    }
                    Some(r) if matches!(r.phase, LoginPhase::Confirmed | LoginPhase::GameBusy) => {
                        self.current = None;
                    }
                    _ => {}
                }
            }
        }
    }

    /// The client window or SDK is up: launching requests move to `AwaitingClient`.
    fn client_ready(&mut self, now: Millis) {
        if let Some(r) = self.current.as_mut().filter(|r| r.is_launching()) {
            r.set_phase(LoginPhase::AwaitingClient, now);
        }
    }

    fn user(&mut self, id: Option<RequestId>, action: UserAction, now: Millis) -> Vec<Effect> {
        if let Some(id) = id {
            if self.current.as_ref().map(|r| r.id) != Some(id) {
                return Vec::new(); // stale button
            }
        }
        match action {
            UserAction::Cancel => {
                if let Some(id) = id.or_else(|| self.current.as_ref().map(|r| r.id)) {
                    self.cancel(id, now);
                }
                Vec::new()
            }
            UserAction::ConfirmInGame => self.confirm(now),
            UserAction::ReportExpired => {
                if let Some(r) = self.current.as_mut() {
                    if matches!(
                        r.phase,
                        LoginPhase::AwaitingClient | LoginPhase::StartingGame
                    ) {
                        r.set_phase(LoginPhase::Expired, now);
                        r.source = ResultSource::User;
                    }
                }
                Vec::new()
            }
            UserAction::ContinueLogin | UserAction::Retry | UserAction::Relogin => {
                match self.last_begin.clone() {
                    Some(mut p) if p.selection == self.selection => {
                        if let Some(install) = &self.install {
                            p.install = install.clone();
                        }
                        self.begin(p, now)
                    }
                    _ => Vec::new(),
                }
            }
            UserAction::LaunchGame => self.launch_game(now),
            UserAction::FocusClient | UserAction::ReturnToGame => vec![Effect::FocusGame],
            UserAction::FocusPlatform => vec![Effect::FocusPlatform],
            UserAction::ShowSteps => match self.view_provider() {
                Some(provider) => vec![Effect::ShowSteps { provider }],
                None => vec![Effect::OpenChannelPicker],
            },
            UserAction::SwitchAccount => vec![Effect::OpenProfilePicker],
            UserAction::PickChannel => vec![Effect::OpenChannelPicker],
            UserAction::ChooseInstall => vec![Effect::OpenInstallPicker],
            UserAction::Redetect => vec![Effect::Redetect],
            UserAction::ViewDetails => vec![Effect::OpenDiagnostics],
        }
    }

    fn confirm(&mut self, now: Millis) -> Vec<Effect> {
        let running = self.game_running();
        let Some(r) = self.current.as_mut() else {
            return Vec::new();
        };
        let allowed = r.phase == LoginPhase::AwaitingClient
            || (r.phase == LoginPhase::StartingGame && r.stalled && running)
            || (r.phase == LoginPhase::GameBusy && running);
        if !allowed {
            return Vec::new();
        }
        r.set_phase(LoginPhase::Confirmed, now);
        r.source = ResultSource::User;
        let selection = r.selection.clone();
        self.confirmed = Some(selection.clone());
        self.game_owner = Some(selection.clone());
        match selection.profile_id {
            Some(profile_id) => vec![Effect::RecordConfirmed {
                profile_id,
                at: now,
            }],
            None => Vec::new(),
        }
    }

    fn launch_game(&mut self, now: Millis) -> Vec<Effect> {
        if self.active_request().is_some() {
            return Vec::new();
        }
        if self.game_running() {
            return vec![Effect::FocusGame];
        }
        let p = match self.last_begin.clone() {
            Some(mut p) if p.selection == self.selection => {
                if let Some(install) = &self.install {
                    p.install = install.clone();
                }
                p
            }
            _ => {
                let (Some(provider), Some(install)) = (self.selection_provider(), &self.install)
                else {
                    return Vec::new();
                };
                BeginParams {
                    selection: self.selection.clone(),
                    provider,
                    install: install.clone(),
                    launch_mode: LaunchMode::Direct,
                    network_check: false,
                    role_platform: None,
                }
            }
        };
        match p.install.status {
            InstallStatus::Checking => return Vec::new(),
            InstallStatus::Missing => {
                self.new_request(&p, LoginPhase::Failed, None, now).failure =
                    Some(FailureReason::GameNotFound);
                return Vec::new();
            }
            InstallStatus::Invalid => {
                self.new_request(&p, LoginPhase::Failed, None, now).failure =
                    Some(FailureReason::InstallInvalid);
                return Vec::new();
            }
            InstallStatus::Ready | InstallStatus::Running => {}
        }
        self.new_request(&p, LoginPhase::Preparing, Some(LaunchKind::Direct), now);
        self.launch(now)
    }

    // ───────────────────────────── views ─────────────────────────────

    fn game_running(&self) -> bool {
        matches!(
            self.game.run,
            GameRunState::Starting | GameRunState::Running
        )
    }

    fn selection_provider(&self) -> Option<ProviderRef> {
        match self.selection.mode {
            ServerMode::Official => Some(ProviderRef::Official),
            ServerMode::Channel => self
                .selection
                .channel
                .map(|channel| ProviderRef::Channel { channel }),
        }
    }

    fn view_provider(&self) -> Option<ProviderRef> {
        self.current
            .as_ref()
            .map(|r| r.provider)
            .or_else(|| self.selection_provider())
    }

    fn needs_channel(&self) -> bool {
        self.selection.mode == ServerMode::Channel && self.selection.channel.is_none()
    }

    fn idle_snapshot(&self) -> LoginSnapshot {
        let login_action = if self.needs_channel() {
            UserAction::PickChannel
        } else {
            UserAction::ContinueLogin
        };
        let (message, primary, actions): (&str, Option<UserAction>, Vec<UserAction>) =
            if self.game_running() {
                (
                    "游戏运行中。",
                    Some(UserAction::ReturnToGame),
                    vec![login_action],
                )
            } else {
                match self.install.as_ref().map(|i| i.status) {
                    // Not detected yet: the UI shows a busy primary button.
                    None | Some(InstallStatus::Checking) => ("", None, Vec::new()),
                    Some(InstallStatus::Missing | InstallStatus::Invalid) => (
                        MSG_NOT_FOUND,
                        Some(UserAction::ChooseInstall),
                        vec![UserAction::Redetect],
                    ),
                    Some(InstallStatus::Ready | InstallStatus::Running) => {
                        ("", Some(login_action), Vec::new())
                    }
                }
            };
        LoginSnapshot {
            request_id: None,
            phase: LoginPhase::Idle,
            provider: self.selection_provider(),
            profile_id: self.selection.profile_id.clone(),
            started_at: None,
            updated_at: self.touched,
            failure: None,
            source: ResultSource::None,
            stalled: false,
            message: message.to_string(),
            detail: None,
            primary,
            actions,
        }
    }

    fn request_snapshot(&self, r: &Request) -> LoginSnapshot {
        use UserAction as A;
        let (message, detail, primary, actions): (&str, Option<String>, Option<A>, Vec<A>) =
            match r.phase {
                LoginPhase::Idle => unreachable!("requests never sit in Idle"),
                LoginPhase::OpeningPlatform | LoginPhase::StartingGame if r.stalled => {
                    let opening = r.phase == LoginPhase::OpeningPlatform;
                    (
                        "没有看到登录窗口？",
                        Some(
                            if opening {
                                "平台可能在等你点击开始游戏，或正在下载更新。"
                            } else {
                                "游戏可能仍在加载或更新资源，可以返回窗口查看。"
                            }
                            .to_string(),
                        ),
                        Some(if opening {
                            A::FocusPlatform
                        } else {
                            A::FocusClient
                        }),
                        vec![A::Redetect, A::Cancel],
                    )
                }
                LoginPhase::Preparing => ("正在检查游戏与网络…", None, None, vec![A::Cancel]),
                LoginPhase::OpeningPlatform => (
                    "已打开发烧游戏，请在平台中继续。",
                    Some("若游戏没有自动启动，请在平台中点击第五人格的开始游戏。".to_string()),
                    Some(A::FocusPlatform),
                    vec![A::ShowSteps, A::Cancel],
                ),
                LoginPhase::StartingGame => (
                    "正在启动第五人格…",
                    (self.game.stage == ClientStage::Patching)
                        .then(|| "游戏正在更新资源，完成后会出现登录界面。".to_string()),
                    None,
                    vec![A::Cancel],
                ),
                // The real log shows `[init_unisdk] result=success` *before* the hotfix /
                // patch lines, so the window and SDK can be up while resources are still
                // updating. No "patch complete" marker is known yet, so `Patching` may be
                // stale once the update ends; confirm stays available for that reason.
                LoginPhase::AwaitingClient if self.game.stage == ClientStage::Patching => (
                    "游戏正在更新资源…",
                    Some("更新完成后会出现登录界面，届时请在客户端登录。".to_string()),
                    Some(A::FocusClient),
                    vec![A::ConfirmInGame, A::ShowSteps, A::Cancel],
                ),
                LoginPhase::AwaitingClient => (
                    "请在客户端确认登录。",
                    Some(route_hint(r.provider, r.role_platform)),
                    Some(A::FocusClient),
                    vec![A::ConfirmInGame, A::ShowSteps, A::ReportExpired, A::Cancel],
                ),
                LoginPhase::Confirmed => (
                    "已进入游戏（由你确认）。",
                    None,
                    Some(A::ReturnToGame),
                    vec![A::SwitchAccount],
                ),
                LoginPhase::Expired => (
                    "登录已过期，请在客户端重新确认。",
                    None,
                    Some(A::Relogin),
                    vec![A::Cancel],
                ),
                LoginPhase::Cancelled => (
                    "已取消登录。",
                    None,
                    Some(A::ContinueLogin),
                    vec![A::SwitchAccount],
                ),
                LoginPhase::GameBusy => (
                    "游戏已运行，尚未确认当前角色。",
                    Some(format!(
                        "先在客户端内退出当前账号，再按{}的步骤登录。",
                        providers::short_name(r.provider)
                    )),
                    Some(A::ShowSteps),
                    vec![A::ReturnToGame, A::ConfirmInGame],
                ),
                LoginPhase::Failed => match r.failure.unwrap_or(FailureReason::Internal) {
                    FailureReason::NetworkUnavailable => (
                        "暂时连不上服务，已保留你的选择。",
                        None,
                        Some(A::Retry),
                        vec![A::ViewDetails],
                    ),
                    FailureReason::ExitedEarly => (
                        "游戏未能保持运行。",
                        Some("这不代表登录失败，可以查看详情了解原因。".to_string()),
                        Some(A::Retry),
                        vec![A::ViewDetails],
                    ),
                    FailureReason::ClientClosed => (
                        "客户端已关闭，登录结果未知。",
                        None,
                        Some(A::Retry),
                        vec![A::Cancel],
                    ),
                    FailureReason::LaunchFailed => (
                        "没能打开游戏。",
                        None,
                        Some(A::Retry),
                        vec![A::ViewDetails, A::ChooseInstall],
                    ),
                    FailureReason::GameNotFound | FailureReason::InstallInvalid => (
                        MSG_NOT_FOUND,
                        None,
                        Some(A::ChooseInstall),
                        vec![A::Redetect],
                    ),
                    FailureReason::PlatformMissing => (
                        "没有找到网易发烧游戏平台。",
                        Some("可以不经平台，直接启动游戏。".to_string()),
                        Some(A::LaunchGame),
                        vec![A::ViewDetails],
                    ),
                    FailureReason::Internal => (
                        "出现了意外问题，已保留你的选择。",
                        None,
                        Some(A::Retry),
                        vec![A::ViewDetails],
                    ),
                },
            };
        LoginSnapshot {
            request_id: Some(r.id),
            phase: r.phase,
            provider: Some(r.provider),
            profile_id: r.selection.profile_id.clone(),
            started_at: Some(r.started_at),
            updated_at: Some(r.updated_at),
            failure: if r.phase == LoginPhase::Failed {
                r.failure
            } else {
                None
            },
            source: r.source,
            stalled: r.stalled,
            message: message.to_string(),
            detail,
            primary,
            actions,
        }
    }
}

const MSG_NOT_FOUND: &str = "没有找到第五人格，请选择安装位置。";

/// Second line for `AwaitingClient`: what to do inside the client for this provider.
fn route_hint(provider: ProviderRef, role: Option<RolePlatform>) -> String {
    match providers::scan_with(provider) {
        None => {
            let role_hint = match role {
                Some(RolePlatform::Android) => "（安卓角色）",
                Some(RolePlatform::Ios) => "（iOS 角色）",
                None => "",
            };
            format!("在登录界面使用网易账号登录{role_hint}。")
        }
        Some(scan_with) => format!("在登录界面选择扫码登录，用{scan_with}扫码。"),
    }
}

/// Bottom-left status line for the home screen.
///
/// Priority: the login phase (when it has something specific to say) → the running
/// game → installation problems → network → "已找到游戏".
pub fn status_line(
    install: &InstallationReport,
    game: &GameSnapshot,
    login: &LoginSnapshot,
    network: NetworkState,
) -> (Tone, String) {
    let running = matches!(game.run, GameRunState::Starting | GameRunState::Running);
    let patching = game.stage == ClientStage::Patching;
    let phase_line: Option<(Tone, &str)> = match login.phase {
        LoginPhase::Idle | LoginPhase::Cancelled => None,
        LoginPhase::Preparing => Some((Tone::Busy, "正在检查游戏与网络")),
        LoginPhase::OpeningPlatform | LoginPhase::StartingGame if login.stalled => {
            Some((Tone::Warn, "没有看到登录窗口"))
        }
        LoginPhase::OpeningPlatform => Some((Tone::Busy, "正在打开发烧游戏")),
        LoginPhase::StartingGame if patching => Some((Tone::Busy, "游戏正在更新资源")),
        LoginPhase::StartingGame => Some((Tone::Busy, "正在启动游戏")),
        LoginPhase::AwaitingClient if patching => Some((Tone::Busy, "游戏正在更新资源")),
        LoginPhase::AwaitingClient => Some((Tone::Busy, "等待你在客户端登录")),
        LoginPhase::Confirmed => Some((Tone::Ok, "已进入游戏（由你确认）")),
        LoginPhase::Expired => Some((Tone::Warn, "登录已过期")),
        LoginPhase::GameBusy => Some((Tone::Warn, "游戏已运行，当前角色未确认")),
        LoginPhase::Failed => match login.failure {
            Some(FailureReason::NetworkUnavailable) => Some((Tone::Warn, "网络不可用")),
            Some(FailureReason::ExitedEarly) => Some((Tone::Warn, "游戏未能保持运行")),
            Some(FailureReason::ClientClosed) => Some((Tone::Warn, "客户端已关闭")),
            Some(FailureReason::LaunchFailed) => Some((Tone::Error, "没能打开游戏")),
            Some(FailureReason::PlatformMissing) => Some((Tone::Warn, "没有找到发烧游戏平台")),
            Some(FailureReason::Internal) => Some((Tone::Error, "出现意外问题")),
            // Fall through to the installation line.
            Some(FailureReason::GameNotFound | FailureReason::InstallInvalid) | None => None,
        },
    };
    if let Some((tone, text)) = phase_line {
        return (tone, text.to_string());
    }
    if running && patching {
        return (Tone::Busy, "游戏正在更新资源".to_string());
    }
    if running {
        return (Tone::Ok, "游戏运行中".to_string());
    }
    match install.status {
        InstallStatus::Checking => return (Tone::Busy, "正在检测游戏…".to_string()),
        InstallStatus::Missing => return (Tone::Warn, "没有找到游戏".to_string()),
        InstallStatus::Invalid => return (Tone::Error, "游戏文件校验未通过".to_string()),
        InstallStatus::Ready | InstallStatus::Running => {}
    }
    if network == NetworkState::Offline {
        return (Tone::Warn, "网络不可用".to_string());
    }
    (Tone::Ok, "已找到游戏".to_string())
}
