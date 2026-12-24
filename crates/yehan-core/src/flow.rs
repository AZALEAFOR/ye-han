//! Entry workflow: from "进入游戏" to the running client, once per account.
//! OWNER: lead.
//!
//! The runtime (src-tauri/src/runtime.rs) feeds `FlowInput`s and executes the returned
//! `Effect`s. The machine never performs I/O itself.
//!
//! Rules
//! 1. Every account slot (a profile, or a guest login on one server) has at most one
//!    entry; entries of different slots run side by side (多开).
//! 2. The home screen shows the entry of the current selection. Changing the selection
//!    never touches an entry that is under way.
//! 3. A slot whose client is running is never started a second time: the button brings
//!    that client to the front instead.
//! 4. `InGame` is only reported on evidence: the client's own log says it signed in. When
//!    the user switched log reading off, handing over the sign-in is the last fact known
//!    and the texts say just that.
//! 5. Request ids start at 1 and are never reused; anything carrying an unknown id is
//!    ignored, so late results cannot touch a newer entry.
//! 6. Nothing here ever closes a game.

use std::collections::BTreeMap;

use crate::contract::*;
use crate::providers;

/// What happened to one entry, as told by the courier process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryEvent {
    /// NetEase's login window is on screen.
    SignInShown,
    SignedIn,
    /// The user closed the login window.
    Dismissed,
    /// Also sent when a client that updated itself comes back under a new process id.
    GameStarted {
        pid: u32,
    },
    /// The client wants its sign-in.
    GameAsked {
        pid: u32,
    },
    /// Signed in, but the running client does not want a sign-in right now.
    NotAsked {
        pid: u32,
    },
    /// The client took the sign-in.
    HandedOver {
        pid: u32,
    },
    /// A signed-in client asks for a sign-in again (the player signed out inside it).
    AskedAgain {
        pid: u32,
    },
    GameExited {
        pid: u32,
        ran_for_ms: i64,
    },
    Failed(FailureReason),
    /// Nothing more follows for this entry.
    Ended,
}

/// Facts about running clients, whoever started them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientEvent {
    Appeared { pid: u32, since: Millis },
    Stage { pid: u32, stage: ClientStage },
    Gone { pid: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlowInput {
    /// The user pressed the primary action for the current selection.
    Begin {
        network_check: bool,
    },
    SelectionChanged {
        selection: Selection,
    },
    /// A workflow button. `request_id` is `None` for buttons offered while idle.
    User {
        request_id: Option<RequestId>,
        action: UserAction,
    },
    NetworkProbed {
        request_id: RequestId,
        state: NetworkState,
    },
    Entry {
        request_id: RequestId,
        event: EntryEvent,
    },
    /// The courier process has gone; it takes every open login window with it.
    CourierLost,
    Client(ClientEvent),
    /// A client started by an earlier run of 夜函 for this account is still running.
    Adopt {
        pid: u32,
        since: Millis,
        selection: Selection,
    },
    InstallChanged(InstallationReport),
    /// The profile has been removed from the list.
    ProfileRemoved {
        profile_id: ProfileId,
    },
    /// Whether the clients' logs are being read.
    LogObserved(bool),
    /// Periodic tick (about 1 s) for stall detection.
    Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    ProbeNetwork {
        request_id: RequestId,
    },
    /// Open the login window, then start the client.
    Enter {
        request_id: RequestId,
        provider: ProviderRef,
        profile_id: Option<ProfileId>,
    },
    CancelEntry {
        request_id: RequestId,
    },
    /// Bring the login window to the front. `pid`: a running client waits for a sign-in,
    /// so open the window again if it was closed.
    ShowSignIn {
        request_id: RequestId,
        provider: ProviderRef,
        profile_id: Option<ProfileId>,
        pid: Option<u32>,
    },
    FocusGame {
        pid: u32,
    },
    /// Persist "entered the game" for this profile.
    RecordConfirmed {
        profile_id: ProfileId,
        at: Millis,
    },
    /// Something the user has to know about an entry that is not on screen.
    Notice {
        tone: Tone,
        profile_id: Option<ProfileId>,
        provider: ProviderRef,
        text: String,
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

/// Whose account it is. The selection's mode and channel follow from it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Slot {
    Profile(ProfileId),
    Guest(ProviderRef),
}

fn provider_of(selection: &Selection) -> Option<ProviderRef> {
    match selection.mode {
        ServerMode::Official => Some(ProviderRef::Official),
        ServerMode::Channel => selection
            .channel
            .map(|channel| ProviderRef::Channel { channel }),
    }
}

fn slot_of(selection: &Selection) -> Option<Slot> {
    match &selection.profile_id {
        Some(id) => Some(Slot::Profile(id.clone())),
        None => provider_of(selection).map(Slot::Guest),
    }
}

#[derive(Clone, Debug)]
struct Entry {
    id: RequestId,
    slot: Slot,
    provider: ProviderRef,
    /// `Idle`: the client was closed normally; kept only in case it restarts itself.
    phase: LoginPhase,
    started_at: Millis,
    updated_at: Millis,
    last_progress: Millis,
    stalled: bool,
    failure: Option<FailureReason>,
    pid: Option<u32>,
    /// The courier knows this entry and will report its end.
    session: bool,
    /// The client has closed before it was signed in. If it is updating itself it comes
    /// back; otherwise this is what went wrong.
    closed: Option<FailureReason>,
    /// The player has to ask for the sign-in in the game.
    unasked: bool,
}

impl Entry {
    fn set_phase(&mut self, phase: LoginPhase, now: Millis) {
        self.phase = phase;
        self.updated_at = now;
        self.last_progress = now;
        self.stalled = false;
        self.failure = None;
        self.closed = None;
        self.unasked = false;
    }

    fn fail(&mut self, phase: LoginPhase, reason: FailureReason, now: Millis) {
        self.set_phase(phase, now);
        self.failure = Some(reason);
    }

    fn profile_id(&self) -> Option<ProfileId> {
        match &self.slot {
            Slot::Profile(id) => Some(id.clone()),
            Slot::Guest(_) => None,
        }
    }

    /// Between the click and the client's start.
    fn is_opening(&self) -> bool {
        self.pid.is_none()
            && matches!(
                self.phase,
                LoginPhase::Preparing | LoginPhase::SigningIn | LoginPhase::StartingGame
            )
    }

    fn is_waiting(&self) -> bool {
        matches!(
            self.phase,
            LoginPhase::Preparing
                | LoginPhase::SigningIn
                | LoginPhase::StartingGame
                | LoginPhase::Entering
        )
    }

    /// How long this phase may take before the user is told what to look for. The user
    /// may take any time to sign in.
    fn patience(&self) -> Option<Millis> {
        match self.phase {
            _ if self.unasked || self.closed.is_some() => None,
            LoginPhase::Preparing => Some(STALL_AFTER_MS),
            LoginPhase::StartingGame | LoginPhase::Entering => Some(GAME_STALL_AFTER_MS),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Client {
    since: Millis,
    stage: ClientStage,
}

/// The state machine. Construct with `LoginFlow::default()`.
#[derive(Debug)]
pub struct LoginFlow {
    /// Last issued request id (0 = none yet).
    last_id: RequestId,
    selection: Selection,
    install: Option<InstallationReport>,
    entries: Vec<Entry>,
    clients: BTreeMap<u32, Client>,
    log_observed: bool,
    /// When the idle view last changed.
    touched: Option<Millis>,
}

impl Default for LoginFlow {
    fn default() -> Self {
        LoginFlow {
            last_id: 0,
            selection: Selection::default(),
            install: None,
            entries: Vec::new(),
            clients: BTreeMap::new(),
            log_observed: true,
            touched: None,
        }
    }
}

impl LoginFlow {
    /// Apply one input at time `now` (Unix ms) and return the effects to run, in order.
    pub fn handle(&mut self, input: FlowInput, now: Millis) -> Vec<Effect> {
        match input {
            FlowInput::Begin { network_check } => return self.begin(network_check, now),
            FlowInput::User { request_id, action } => return self.user(request_id, action, now),
            FlowInput::NetworkProbed { request_id, state } => {
                return self.network_probed(request_id, state, now)
            }
            FlowInput::Entry { request_id, event } => {
                return self.entry_event(request_id, event, now)
            }
            FlowInput::Client(event) => return self.client_event(event, now),
            FlowInput::SelectionChanged { selection } => self.select(selection, now),
            FlowInput::CourierLost => {
                for e in &mut self.entries {
                    e.session = false;
                    if e.is_opening() {
                        e.fail(LoginPhase::Failed, FailureReason::SignInUnavailable, now);
                    } else if matches!(e.phase, LoginPhase::SigningIn | LoginPhase::StartingGame) {
                        // The client is running and will not get a sign-in by itself.
                        e.fail(LoginPhase::SignedOut, FailureReason::SignInUnavailable, now);
                    }
                }
            }
            FlowInput::Adopt {
                pid,
                since,
                selection,
            } => self.adopt(pid, since, selection, now),
            FlowInput::ProfileRemoved { profile_id } => {
                let slot = Slot::Profile(profile_id);
                let (gone, kept) = std::mem::take(&mut self.entries)
                    .into_iter()
                    .partition(|e| e.slot == slot && e.pid.is_none());
                self.entries = kept;
                let gone: Vec<Entry> = gone;
                let open = gone.into_iter().filter(Entry::is_opening);
                return open
                    .map(|e| Effect::CancelEntry { request_id: e.id })
                    .collect();
            }
            FlowInput::InstallChanged(report) => {
                // A failure whose cause has been repaired must not stay on screen: its only
                // buttons are "choose folder" / "detect again".
                if is_usable(&report) {
                    self.entries.retain(|e| {
                        !matches!(
                            e.failure,
                            Some(FailureReason::GameNotFound | FailureReason::InstallInvalid)
                        )
                    });
                }
                self.install = Some(report);
                self.touched = Some(now);
            }
            FlowInput::LogObserved(on) => {
                self.log_observed = on;
                if !on {
                    // No evidence will follow for entries that wait for it.
                    for e in &mut self.entries {
                        if e.phase == LoginPhase::Entering {
                            e.set_phase(LoginPhase::InGame, now);
                        }
                    }
                }
            }
            FlowInput::Tick => {
                for e in &mut self.entries {
                    if !e.stalled && e.patience().is_some_and(|p| now - e.last_progress >= p) {
                        e.stalled = true;
                        e.updated_at = now;
                    }
                }
            }
        }
        Vec::new()
    }

    /// Login view of the current selection.
    pub fn login(&self) -> LoginSnapshot {
        match self.current().filter(|e| e.phase != LoginPhase::Idle) {
            Some(e) => self.entry_snapshot(e),
            None => self.idle_snapshot(),
        }
    }

    /// The entries of all accounts, oldest first.
    pub fn logins(&self) -> Vec<LoginSnapshot> {
        self.entries
            .iter()
            .filter(|e| e.phase != LoginPhase::Idle)
            .map(|e| self.entry_snapshot(e))
            .collect()
    }

    /// All running clients, oldest first.
    pub fn games(&self) -> Vec<GameClient> {
        let mut games: Vec<GameClient> = self
            .clients
            .iter()
            .map(|(pid, c)| {
                let owner = self.entries.iter().find(|e| e.pid == Some(*pid));
                GameClient {
                    pid: *pid,
                    since: c.since,
                    stage: c.stage,
                    request_id: owner.map(|e| e.id),
                    provider: owner.map(|e| e.provider),
                    profile_id: owner.and_then(Entry::profile_id),
                }
            })
            .collect();
        games.sort_by_key(|g| (g.since, g.pid));
        games
    }

    /// Does the current selection wait for something? The runtime ignores a second
    /// "start" click meanwhile.
    pub fn is_waiting(&self) -> bool {
        self.current().is_some_and(Entry::is_waiting)
    }

    /// Is any entry waiting? Decides whether ticks are needed.
    pub fn any_waiting(&self) -> bool {
        self.entries.iter().any(Entry::is_waiting)
    }

    /// Has this account (`None`: any login without a profile) a login window or a client
    /// open? Its stored sign-in must not be removed meanwhile.
    pub fn in_use(&self, profile_id: Option<&str>) -> bool {
        self.entries
            .iter()
            .any(|e| e.profile_id().as_deref() == profile_id && (e.is_opening() || e.pid.is_some()))
    }

    /// Is a client running for this profile?
    pub fn plays(&self, profile_id: &str) -> bool {
        self.entries
            .iter()
            .any(|e| e.pid.is_some() && e.profile_id().as_deref() == Some(profile_id))
    }

    /// Is any account between the click and the game? Closing 夜函 for good would
    /// interrupt it. Not one that has got stuck: it must not prevent that for ever.
    pub fn any_entering(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.is_opening() || (e.session && e.is_waiting() && !e.stalled && !e.unasked))
    }

    /// Entries that cannot go on without the user.
    pub fn stuck(&self) -> Vec<RequestId> {
        self.entries
            .iter()
            .filter(|e| matches!(e.phase, LoginPhase::SignedOut | LoginPhase::Failed))
            .map(|e| e.id)
            .collect()
    }

    /// Is `id` still waiting to be opened? The runtime asks right before it hands the
    /// entry to the courier (the Windows permission prompt may have been open for
    /// minutes), so that a cancel that came first really prevents it.
    pub fn enter_wanted(&self, id: RequestId) -> bool {
        self.entries
            .iter()
            .any(|e| e.id == id && e.phase == LoginPhase::Preparing)
    }

    /// Where the entry `id` is, if there still is one.
    pub fn phase_of(&self, id: RequestId) -> Option<LoginPhase> {
        self.entries.iter().find(|e| e.id == id).map(|e| e.phase)
    }

    // ───────────────────────────── helpers ─────────────────────────────

    fn current(&self) -> Option<&Entry> {
        let slot = slot_of(&self.selection)?;
        self.entries.iter().find(|e| e.slot == slot)
    }

    fn entry(&mut self, id: RequestId) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    fn new_entry(&mut self, slot: Slot, provider: ProviderRef, now: Millis) -> &mut Entry {
        self.entries.retain(|e| e.slot != slot);
        self.last_id += 1;
        self.entries.push(Entry {
            id: self.last_id,
            slot,
            provider,
            phase: LoginPhase::Preparing,
            started_at: now,
            updated_at: now,
            last_progress: now,
            stalled: false,
            failure: None,
            pid: None,
            session: false,
            closed: None,
            unasked: false,
        });
        self.entries.last_mut().expect("just pushed")
    }

    /// Tell the user about an entry that is not the one on screen.
    fn notice(&self, id: RequestId, tone: Tone, text: &str) -> Vec<Effect> {
        if self.current().is_some_and(|e| e.id == id) {
            return Vec::new();
        }
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| Effect::Notice {
                tone,
                profile_id: e.profile_id(),
                provider: e.provider,
                text: text.to_string(),
            })
            .into_iter()
            .collect()
    }

    // ───────────────────────────── inputs ─────────────────────────────

    fn select(&mut self, selection: Selection, now: Millis) {
        if selection == self.selection {
            return;
        }
        // Old news does not wait for the user to come back.
        if let Some(slot) = slot_of(&self.selection) {
            self.entries.retain(|e| {
                e.slot != slot
                    || e.pid.is_some()
                    || !matches!(e.phase, LoginPhase::Failed | LoginPhase::Cancelled)
            });
        }
        self.selection = selection;
        self.touched = Some(now);
    }

    fn begin(&mut self, network_check: bool, now: Millis) -> Vec<Effect> {
        let (Some(slot), Some(provider)) = (slot_of(&self.selection), provider_of(&self.selection))
        else {
            return vec![Effect::OpenChannelPicker];
        };
        if let Some(e) = self.current() {
            if let Some(pid) = e.pid {
                return match e.phase {
                    LoginPhase::SignedOut | LoginPhase::SigningIn => {
                        vec![show_sign_in(e)]
                    }
                    _ => vec![Effect::FocusGame { pid }],
                };
            }
            match e.phase {
                LoginPhase::SigningIn => return vec![show_sign_in(e)],
                _ if e.is_opening() => return Vec::new(),
                _ => {}
            }
        }
        let problem = match self.install.as_ref().map(|i| i.status) {
            Some(InstallStatus::Ready | InstallStatus::Running) => None,
            // The runtime waits for the first detection before it sends `Begin`.
            None | Some(InstallStatus::Checking) => return Vec::new(),
            Some(InstallStatus::Missing) => Some(FailureReason::GameNotFound),
            Some(InstallStatus::Invalid) => Some(FailureReason::InstallInvalid),
        };
        let e = self.new_entry(slot, provider, now);
        if let Some(reason) = problem {
            e.fail(LoginPhase::Failed, reason, now);
            return Vec::new();
        }
        if network_check {
            return vec![Effect::ProbeNetwork { request_id: e.id }];
        }
        vec![enter(e)]
    }

    fn network_probed(&mut self, id: RequestId, state: NetworkState, now: Millis) -> Vec<Effect> {
        let Some(e) = self.entry(id).filter(|e| e.phase == LoginPhase::Preparing) else {
            return Vec::new();
        };
        if state == NetworkState::Offline {
            e.fail(LoginPhase::Failed, FailureReason::NetworkUnavailable, now);
            return self.notice(id, Tone::Warn, "网络不可用，没有打开登录窗口");
        }
        e.last_progress = now;
        vec![enter(e)]
    }

    fn entry_event(&mut self, id: RequestId, event: EntryEvent, now: Millis) -> Vec<Effect> {
        let log_observed = self.log_observed;
        if let EntryEvent::GameStarted { pid } = event {
            if self.entry(id).is_some() {
                self.clients.entry(pid).or_insert(Client {
                    since: now,
                    stage: ClientStage::Unknown,
                });
            }
        }
        if let EntryEvent::GameExited { pid, .. } = event {
            self.clients.remove(&pid);
        }
        let Some(e) = self.entry(id) else {
            return Vec::new();
        };
        // A failure may also come from 夜函 itself, before the courier heard of the entry.
        if !matches!(event, EntryEvent::Failed(_)) {
            e.session = event != EntryEvent::Ended;
        }
        match event {
            EntryEvent::SignInShown => {
                if e.is_opening() || e.pid.is_some() {
                    e.set_phase(LoginPhase::SigningIn, now);
                }
            }
            EntryEvent::SignedIn => {
                let next = if e.pid.is_some() {
                    LoginPhase::Entering
                } else {
                    LoginPhase::StartingGame
                };
                if e.is_opening() || e.pid.is_some() {
                    e.set_phase(next, now);
                }
            }
            EntryEvent::Dismissed => {
                let phase = if e.pid.is_some() {
                    LoginPhase::SignedOut
                } else {
                    LoginPhase::Cancelled
                };
                e.set_phase(phase, now);
            }
            EntryEvent::GameStarted { pid } => {
                e.pid = Some(pid);
                e.set_phase(LoginPhase::StartingGame, now);
            }
            EntryEvent::GameAsked { pid } => {
                if e.pid == Some(pid) && e.unasked {
                    e.set_phase(LoginPhase::Entering, now);
                }
            }
            EntryEvent::NotAsked { pid } => {
                if e.pid == Some(pid) {
                    e.set_phase(LoginPhase::Entering, now);
                    e.unasked = true;
                }
            }
            EntryEvent::HandedOver { pid } => {
                if e.pid == Some(pid) {
                    let next = if log_observed {
                        LoginPhase::Entering
                    } else {
                        LoginPhase::InGame
                    };
                    e.set_phase(next, now);
                }
            }
            EntryEvent::AskedAgain { pid } => {
                if e.pid == Some(pid) && e.phase != LoginPhase::SignedOut {
                    e.set_phase(LoginPhase::SignedOut, now);
                    return self.notice(id, Tone::Warn, MSG_SIGNED_OUT);
                }
            }
            EntryEvent::GameExited { pid, ran_for_ms } => {
                return self.client_closed(pid, Some(ran_for_ms), now);
            }
            EntryEvent::Failed(reason) => {
                return self.failed(id, reason, now);
            }
            EntryEvent::Ended => {
                if e.is_opening() {
                    let reason = e.closed.unwrap_or(FailureReason::Internal);
                    return self.failed(id, reason, now);
                } else if e.phase == LoginPhase::Idle {
                    self.entries.retain(|e| e.id != id);
                }
            }
        }
        Vec::new()
    }

    fn failed(&mut self, id: RequestId, reason: FailureReason, now: Millis) -> Vec<Effect> {
        if let Some(e) = self.entry(id) {
            let phase = if e.pid.is_some() {
                LoginPhase::SignedOut
            } else {
                LoginPhase::Failed
            };
            e.fail(phase, reason, now);
        }
        let text = failure_text(reason).0;
        self.notice(id, Tone::Warn, text.trim_end_matches('。'))
    }

    /// Both the courier and the monitor report a closed client; the first one counts.
    fn client_closed(&mut self, pid: u32, ran_for_ms: Option<i64>, now: Millis) -> Vec<Effect> {
        let since = self.clients.remove(&pid).map(|c| c.since);
        self.touched = Some(now);
        let Some(e) = self.entries.iter_mut().find(|e| e.pid == Some(pid)) else {
            return Vec::new();
        };
        e.pid = None;
        let ran = ran_for_ms
            .or(since.map(|s| now - s))
            .unwrap_or(EARLY_EXIT_MS);
        match e.phase {
            LoginPhase::StartingGame | LoginPhase::Entering | LoginPhase::SigningIn => {
                let early = ran < EARLY_EXIT_MS;
                let reason = if early {
                    FailureReason::ExitedEarly
                } else {
                    FailureReason::ClientClosed
                };
                if e.session {
                    // Not over yet: a client that updates itself comes back, and the
                    // courier waits for it. An open login window stays as well.
                    if e.phase != LoginPhase::SigningIn {
                        e.set_phase(LoginPhase::StartingGame, now);
                    }
                    e.closed = Some(reason);
                    return Vec::new();
                }
                let id = e.id;
                self.failed(id, reason, now)
            }
            _ => {
                e.set_phase(LoginPhase::Idle, now);
                Vec::new()
            }
        }
    }

    fn client_event(&mut self, event: ClientEvent, now: Millis) -> Vec<Effect> {
        match event {
            ClientEvent::Appeared { pid, since } => {
                self.clients
                    .entry(pid)
                    .and_modify(|c| c.since = since)
                    .or_insert(Client {
                        since,
                        stage: ClientStage::Unknown,
                    });
                Vec::new()
            }
            ClientEvent::Gone { pid } => self.client_closed(pid, None, now),
            ClientEvent::Stage { pid, stage } => {
                let Some(c) = self.clients.get_mut(&pid) else {
                    return Vec::new();
                };
                let owner = self.entries.iter_mut().find(|e| e.pid == Some(pid));
                // Patch lines keep coming after the login page is up, so stages only move
                // forward, except when the player signs out: that opens the login page
                // anew. Of a client of an earlier run only the entry says that it was in.
                let was_in = c.stage >= ClientStage::SignedIn
                    || owner
                        .as_ref()
                        .is_some_and(|e| e.phase == LoginPhase::InGame);
                let signed_out = stage == ClientStage::LoginPage && was_in;
                if stage <= c.stage && !signed_out {
                    return Vec::new();
                }
                c.stage = stage;
                let Some(e) = owner else {
                    return Vec::new();
                };
                e.last_progress = now;
                e.stalled = false;
                if signed_out {
                    if e.phase != LoginPhase::InGame {
                        return Vec::new();
                    }
                    e.set_phase(LoginPhase::SignedOut, now);
                    let id = e.id;
                    return self.notice(id, Tone::Warn, MSG_SIGNED_OUT);
                }
                let signed_in = stage >= ClientStage::SignedIn && stage != ClientStage::Exiting;
                if !signed_in || e.phase == LoginPhase::InGame {
                    return Vec::new();
                }
                e.set_phase(LoginPhase::InGame, now);
                e.profile_id()
                    .map(|profile_id| Effect::RecordConfirmed {
                        profile_id,
                        at: now,
                    })
                    .into_iter()
                    .collect()
            }
        }
    }

    fn adopt(&mut self, pid: u32, since: Millis, selection: Selection, now: Millis) {
        let (Some(slot), Some(provider)) = (slot_of(&selection), provider_of(&selection)) else {
            return;
        };
        if self
            .entries
            .iter()
            .any(|e| e.slot == slot || e.pid == Some(pid))
        {
            return;
        }
        self.clients.entry(pid).or_insert(Client {
            since,
            stage: ClientStage::Unknown,
        });
        let e = self.new_entry(slot, provider, since);
        e.pid = Some(pid);
        e.set_phase(LoginPhase::InGame, now);
    }

    /// With an id the action belongs to that entry, whichever account is selected.
    fn user(&mut self, id: Option<RequestId>, action: UserAction, now: Millis) -> Vec<Effect> {
        let current = match id {
            Some(id) => self.entries.iter().find(|e| e.id == id),
            None => self.current(),
        }
        .filter(|e| e.phase != LoginPhase::Idle);
        if id.is_some() && current.is_none() {
            return Vec::new(); // button of an outdated view
        }
        match action {
            UserAction::Cancel => {
                let Some(id) = current.map(|e| e.id) else {
                    return Vec::new();
                };
                let Some(e) = self.entry(id) else {
                    return Vec::new();
                };
                if e.is_opening() {
                    e.set_phase(LoginPhase::Cancelled, now);
                    return vec![Effect::CancelEntry { request_id: id }];
                }
                if e.pid.is_none() {
                    self.entries.retain(|e| e.id != id); // dismiss the message
                    self.touched = Some(now);
                }
                Vec::new()
            }
            UserAction::FocusClient | UserAction::Relogin => {
                current.map(show_sign_in).into_iter().collect()
            }
            UserAction::ReturnToGame => current
                .and_then(|e| e.pid)
                .map(|pid| Effect::FocusGame { pid })
                .into_iter()
                .collect(),
            // The runtime turns these into `Begin` with the current settings.
            UserAction::ContinueLogin | UserAction::Retry => Vec::new(),
            UserAction::ShowSteps => match current
                .map(|e| e.provider)
                .or_else(|| provider_of(&self.selection))
            {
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

    // ───────────────────────────── views ─────────────────────────────

    fn idle_snapshot(&self) -> LoginSnapshot {
        use UserAction as A;
        let provider = provider_of(&self.selection);
        let start = if provider.is_none() {
            A::PickChannel
        } else {
            A::ContinueLogin
        };
        let (message, primary, actions) = match self.install.as_ref().map(|i| i.status) {
            // Not detected yet: the UI shows a busy primary button.
            None | Some(InstallStatus::Checking) => ("", None, Vec::new()),
            Some(InstallStatus::Missing | InstallStatus::Invalid) => {
                (MSG_NOT_FOUND, Some(A::ChooseInstall), vec![A::Redetect])
            }
            Some(InstallStatus::Ready | InstallStatus::Running) => ("", Some(start), Vec::new()),
        };
        LoginSnapshot {
            request_id: None,
            phase: LoginPhase::Idle,
            provider,
            profile_id: self.selection.profile_id.clone(),
            started_at: None,
            updated_at: self.touched,
            failure: None,
            stalled: false,
            message: message.to_string(),
            detail: None,
            primary,
            actions,
        }
    }

    fn entry_snapshot(&self, e: &Entry) -> LoginSnapshot {
        use UserAction as A;
        let stage = e
            .pid
            .and_then(|pid| self.clients.get(&pid))
            .map_or(ClientStage::Unknown, |c| c.stage);
        let (message, detail, primary, actions): (&str, Option<String>, Option<A>, Vec<A>) = match e
            .phase
        {
            LoginPhase::Preparing if e.stalled => (
                "没有看到登录窗口？",
                Some(
                    "如果 Windows 正在询问是否允许更改，请选择「是」；提示可能在任务栏闪烁。"
                        .to_string(),
                ),
                None,
                vec![A::ViewDetails, A::Cancel],
            ),
            LoginPhase::Idle => unreachable!("shown by the idle view"),
            LoginPhase::Preparing => ("正在打开登录窗口…", None, None, vec![A::Cancel]),
            LoginPhase::SigningIn => (
                "请在登录窗口完成登录。",
                Some(sign_in_hint(e.provider)),
                Some(A::FocusClient),
                if e.pid.is_some() {
                    vec![A::ReturnToGame, A::ShowSteps]
                } else {
                    vec![A::ShowSteps, A::Cancel]
                },
            ),
            LoginPhase::StartingGame if e.pid.is_some() => {
                let detail = if stage == ClientStage::Patching {
                    Some("游戏正在更新资源，完成后会自动登录。")
                } else if e.stalled {
                    Some("游戏可能在更新，或在等你确认提示，可以返回游戏查看。")
                } else {
                    None
                };
                (
                    "正在启动第五人格…",
                    detail.map(str::to_string),
                    e.stalled.then_some(A::ReturnToGame),
                    Vec::new(),
                )
            }
            LoginPhase::StartingGame if e.closed.is_some() => (
                "游戏关闭了。",
                Some("如果它在更新，会很快自己重新打开。".to_string()),
                None,
                vec![A::Cancel],
            ),
            LoginPhase::StartingGame => ("已登录，正在启动第五人格…", None, None, vec![A::Cancel]),
            LoginPhase::Entering
                if e.unasked
                    && (stage == ClientStage::Unknown || stage >= ClientStage::LoginPage) =>
            {
                (
                    "已登录。",
                    Some("请回到游戏，再点一次登录。".to_string()),
                    Some(A::ReturnToGame),
                    Vec::new(),
                )
            }
            LoginPhase::Entering => (
                "正在登录游戏…",
                e.stalled
                    .then(|| "游戏还没有报告登录结果，可以返回游戏查看。".to_string()),
                e.stalled.then_some(A::ReturnToGame),
                Vec::new(),
            ),
            LoginPhase::InGame => (
                match stage {
                    ClientStage::ChoosePlatform => "已登录，请在游戏里选择角色平台。",
                    ClientStage::SignedIn => "已登录，正在进入游戏。",
                    ClientStage::Lobby => "已进入游戏。",
                    _ => "游戏运行中。",
                },
                None,
                Some(A::ReturnToGame),
                vec![A::SwitchAccount],
            ),
            LoginPhase::SignedOut => {
                let (message, detail) = match e.failure {
                    Some(reason) => failure_lines(reason, e.provider),
                    None => ("游戏在等待登录。", Some("登录后会接着进入这个游戏。")),
                };
                (
                    message,
                    detail.map(str::to_string),
                    Some(A::Relogin),
                    vec![A::ReturnToGame],
                )
            }
            LoginPhase::Cancelled => (
                "已取消登录。",
                None,
                Some(A::ContinueLogin),
                vec![A::Cancel],
            ),
            LoginPhase::Failed => {
                let reason = e.failure.unwrap_or(FailureReason::Internal);
                let (message, detail) = failure_lines(reason, e.provider);
                let (primary, actions) = match reason {
                    FailureReason::GameNotFound | FailureReason::InstallInvalid => {
                        (A::ChooseInstall, vec![A::Redetect])
                    }
                    FailureReason::LaunchFailed => {
                        (A::Retry, vec![A::ViewDetails, A::ChooseInstall])
                    }
                    FailureReason::ClientClosed | FailureReason::PermissionDeclined => {
                        (A::Retry, vec![A::Cancel])
                    }
                    _ => (A::Retry, vec![A::ViewDetails, A::Cancel]),
                };
                (message, detail.map(str::to_string), Some(primary), actions)
            }
        };
        LoginSnapshot {
            request_id: Some(e.id),
            phase: e.phase,
            provider: Some(e.provider),
            profile_id: e.profile_id(),
            started_at: Some(e.started_at),
            updated_at: Some(e.updated_at),
            failure: e.failure,
            stalled: e.stalled || (e.closed.is_some() && e.phase == LoginPhase::StartingGame),
            message: message.to_string(),
            detail,
            primary,
            actions,
        }
    }
}

fn enter(e: &Entry) -> Effect {
    Effect::Enter {
        request_id: e.id,
        provider: e.provider,
        profile_id: e.profile_id(),
    }
}

fn show_sign_in(e: &Entry) -> Effect {
    Effect::ShowSignIn {
        request_id: e.id,
        provider: e.provider,
        profile_id: e.profile_id(),
        pid: e.pid,
    }
}

fn is_usable(report: &InstallationReport) -> bool {
    matches!(report.status, InstallStatus::Ready | InstallStatus::Running)
}

const MSG_NOT_FOUND: &str = "没有找到第五人格，请选择安装位置。";
const MSG_SIGNED_OUT: &str = "游戏回到了登录界面，需要重新登录";

fn failure_text(reason: FailureReason) -> (&'static str, Option<&'static str>) {
    match reason {
        FailureReason::GameNotFound | FailureReason::InstallInvalid => (MSG_NOT_FOUND, None),
        FailureReason::NetworkUnavailable => ("暂时连不上服务，已保留你的选择。", None),
        FailureReason::PermissionDeclined => (
            "没有得到 Windows 的允许。",
            Some("第五人格需要管理员权限才能启动，请重试并选择「是」。"),
        ),
        FailureReason::PlatformRunning => (
            "发烧平台正在运行。",
            Some("它会占用游戏的登录通道。请从托盘退出发烧平台，再重试。"),
        ),
        FailureReason::StillEntering => (
            "上一个游戏还没登录完。",
            Some("等它进入游戏后再试；也可以先关掉那个游戏。"),
        ),
        FailureReason::OtherWindowsAccount => (
            "渠道登录需要你自己的管理员权限。",
            Some("刚才授权的是另一个 Windows 账户，它打不开你的登录资料。"),
        ),
        FailureReason::SignInUnavailable => (
            "登录窗口没能正常工作。",
            Some("可以重试；如果一直这样，请确认游戏已更新到最新版本。"),
        ),
        FailureReason::ChannelRefused => (
            "渠道账号没有通过确认。",
            Some("请重试并重新登录；一直不行，可在登录窗口改用手机上的游戏扫码。"),
        ),
        FailureReason::LaunchFailed => ("没能打开游戏。", Some("可以重试，或检查游戏的安装位置。")),
        FailureReason::NotAccepted => ("游戏没有接受这次登录。", Some("请重新登录一次。")),
        FailureReason::ExitedEarly => (
            "游戏未能保持运行。",
            Some("如果游戏正在自我更新，它会很快重新打开。"),
        ),
        FailureReason::ClientClosed => ("登录完成前游戏已关闭。", None),
        FailureReason::Internal => ("出现了意外问题，已保留你的选择。", None),
    }
}

/// The same for one provider: a channel that is scanned has no login page to turn to.
fn failure_lines(
    reason: FailureReason,
    provider: ProviderRef,
) -> (&'static str, Option<&'static str>) {
    let (message, detail) = failure_text(reason);
    let scan = providers::scan_only(provider).is_some();
    if scan && reason == FailureReason::ChannelRefused {
        return (
            message,
            Some("登录可能已经到期。请重试，再用手机扫一次码。"),
        );
    }
    (message, detail)
}

/// Second line while the login window is open.
fn sign_in_hint(provider: ProviderRef) -> String {
    if let Some(client) = providers::scan_only(provider) {
        return format!("用{client}扫描二维码，登录大约保存三天。");
    }
    match providers::account_name(provider) {
        None => "可用手机号、邮箱或扫码。勾选「记住账号」后，下次不用再输入。".to_string(),
        Some(account) => format!("在窗口里登录你的{account}，下次不用再输入。"),
    }
}

/// Bottom-left status line for the home screen.
///
/// Priority: the selected entry (when it has something specific to say) → running
/// clients → installation problems → network → "已找到游戏".
pub fn status_line(
    install: &InstallationReport,
    games: &[GameClient],
    login: &LoginSnapshot,
    network: NetworkState,
) -> (Tone, String) {
    let stage = games
        .iter()
        .find(|g| login.request_id.is_some() && g.request_id == login.request_id)
        .map_or(ClientStage::Unknown, |g| g.stage);
    let line = match login.phase {
        LoginPhase::Idle | LoginPhase::Cancelled | LoginPhase::InGame => None,
        LoginPhase::Preparing if login.stalled => Some((Tone::Warn, "没有看到登录窗口")),
        LoginPhase::Preparing => Some((Tone::Busy, "正在打开登录窗口")),
        LoginPhase::SigningIn => Some((Tone::Busy, "等待你登录")),
        LoginPhase::StartingGame if stage == ClientStage::Patching => {
            Some((Tone::Busy, "游戏正在更新资源"))
        }
        // Stalled with nothing to click: the client has closed and may come back.
        LoginPhase::StartingGame if login.stalled && login.primary.is_none() => {
            Some((Tone::Warn, "游戏已关闭"))
        }
        LoginPhase::StartingGame => Some((Tone::Busy, "正在启动游戏")),
        LoginPhase::Entering if login.primary.is_some() && !login.stalled => {
            Some((Tone::Warn, "等你在游戏里点登录"))
        }
        LoginPhase::Entering => Some((Tone::Busy, "正在登录游戏")),
        LoginPhase::SignedOut => Some((Tone::Warn, "游戏在等待登录")),
        LoginPhase::Failed => match login.failure {
            Some(FailureReason::NetworkUnavailable) => Some((Tone::Warn, "网络不可用")),
            Some(FailureReason::PermissionDeclined) => Some((Tone::Warn, "没有得到权限")),
            Some(FailureReason::PlatformRunning) => Some((Tone::Warn, "发烧平台正在运行")),
            Some(FailureReason::StillEntering) => Some((Tone::Warn, "上一个游戏还在登录")),
            Some(FailureReason::OtherWindowsAccount) => Some((Tone::Warn, "没有得到权限")),
            Some(FailureReason::SignInUnavailable) => Some((Tone::Error, "登录窗口不可用")),
            Some(FailureReason::ChannelRefused) => Some((Tone::Warn, "渠道账号未确认")),
            Some(FailureReason::LaunchFailed) => Some((Tone::Error, "没能打开游戏")),
            Some(FailureReason::NotAccepted) => Some((Tone::Warn, "游戏没有接受登录")),
            Some(FailureReason::ExitedEarly) => Some((Tone::Warn, "游戏未能保持运行")),
            Some(FailureReason::ClientClosed) => Some((Tone::Warn, "游戏已关闭")),
            Some(FailureReason::Internal) => Some((Tone::Error, "出现意外问题")),
            // Fall through to the installation line.
            Some(FailureReason::GameNotFound | FailureReason::InstallInvalid) | None => None,
        },
    };
    if let Some((tone, text)) = line {
        return (tone, text.to_string());
    }
    match games.len() {
        0 => {}
        1 => return (Tone::Ok, "游戏运行中".to_string()),
        n => return (Tone::Ok, format!("{n} 个游戏运行中")),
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
