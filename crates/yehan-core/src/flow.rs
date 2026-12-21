//! Login workflow state machine. OWNER: A04.
//!
//! The runtime (src-tauri/src/runtime.rs) feeds `FlowInput`s and executes the
//! returned `Effect`s. The machine never performs I/O itself.
//!
//! Invariants (see docs/ARCHITECTURE.md §Login workflow):
//! 1. At most one active request. `Begin` while active for the same selection is a no-op.
//! 2. `SelectionChanged` invalidates the active request; any later input carrying the
//!    old request id is ignored (late results never apply to the new selection).
//! 3. Game facts (`GameEvent`) are global and always update `GameSnapshot`, but only
//!    move the phase of the *current* request.
//! 4. Nothing here ever reports a verified login. `Confirmed` requires `ResultSource::User`.

use crate::contract::*;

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
    },
    /// Selection changed in the UI (tab, profile or channel).
    SelectionChanged { selection: Selection },
    Cancel { request_id: RequestId },
    /// A workflow button. `request_id` is `None` for actions offered while idle.
    User { request_id: Option<RequestId>, action: UserAction },
    NetworkProbed { request_id: RequestId, state: NetworkState },
    LaunchResult { request_id: RequestId, kind: LaunchKind, ok: bool },
    Game(GameEvent),
    InstallChanged(InstallationReport),
    /// Periodic tick (about 1 s) for stall detection.
    Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    ProbeNetwork { request_id: RequestId },
    Launch { request_id: RequestId, kind: LaunchKind },
    FocusGame,
    FocusPlatform,
    /// Persist "user confirmed entering the game" for this profile.
    RecordConfirmed { profile_id: ProfileId, at: Millis },
    /// UI-only effects the runtime forwards as events.
    OpenProfilePicker,
    OpenChannelPicker,
    OpenInstallPicker,
    OpenDiagnostics,
    ShowSteps { provider: ProviderRef },
    Redetect,
}

/// The state machine. Construct with `LoginFlow::default()`.
#[derive(Debug, Default)]
pub struct LoginFlow {
    // A04: private fields.
}

impl LoginFlow {
    /// Apply one input at time `now` (Unix ms) and return the effects to run, in order.
    pub fn handle(&mut self, input: FlowInput, now: Millis) -> Vec<Effect> {
        let _ = (input, now);
        unimplemented!("A04")
    }

    /// Current login view.
    pub fn login(&self) -> LoginSnapshot {
        unimplemented!("A04")
    }

    /// Current game view folded from `GameEvent`s.
    pub fn game(&self) -> GameSnapshot {
        unimplemented!("A04")
    }

    /// The id of the active (non-terminal) request, if any.
    pub fn active_request(&self) -> Option<RequestId> {
        unimplemented!("A04")
    }
}

/// Bottom-left status line for the home screen.
pub fn status_line(
    install: &InstallationReport,
    game: &GameSnapshot,
    login: &LoginSnapshot,
    network: NetworkState,
) -> (Tone, String) {
    let _ = (install, game, login, network);
    unimplemented!("A04")
}
