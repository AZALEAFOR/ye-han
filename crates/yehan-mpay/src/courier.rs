//! The courier: one elevated process per running 夜函 that starts game clients, serves
//! their ticket requests and owns one sign-in process per session.
//!
//! It is separate because `dwrg.exe` runs with administrator rights: Windows neither
//! lets a normal process start it without a prompt nor deliver messages to it. The
//! courier therefore trusts nothing it is told: only 夜函 itself may connect, and the
//! game program and login component are checked for NetEase's signature every time.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use yehan_platform::{hold_netease_signed, same_file};

use crate::gate::{Gate, GateError, GateEvent, Request};
use crate::helper::Helper;
use crate::proto::*;
use crate::pump::{Mailbox, Pump};

/// What the platform's own install record lists for 第五人格 (`StartupParams`).
const GAME_ARGS: [&str; 1] = ["--start_from_launcher=1"];
const COMPONENT: &str = "mpay.dll";
/// The client repeats its request right after it got a ticket; that is no new request.
const REPEAT_WINDOW: Duration = Duration::from_secs(10);
/// The sign-in process is no longer needed once the client has used the ticket.
const SIGN_IN_LINGER: Duration = Duration::from_secs(30);
/// A client that updated itself comes back under a new process id within this time.
const RESTART_GRACE: Duration = Duration::from_secs(25);
/// How long a client that is still starting gets its ticket after 夜函 was closed. Until
/// then the message channel is taken, for a new 夜函 as well.
const LAST_SERVICE: Duration = Duration::from_secs(5 * 60);
/// How long to wait for the courier of a 夜函 that was closed a moment ago.
const GATE_WAIT: Duration = Duration::from_secs(2);

enum Input {
    Command(Command),
    LauncherGone,
    SignIn(SessionId, u32, SignInEvent),
    SignInGone(SessionId, u32),
    Gate(GateEvent),
    GameExited(SessionId, u32),
    Tick,
}

/// Why something could not be done: what to tell the player, and a code for the log.
type Refusal = (Trouble, i32);

/// Everything the courier does to the rest of the computer. The tests put a recording
/// one in its place.
trait System {
    /// The right program, and it and its login component are NetEase's.
    fn genuine(&self, exe: &Path) -> bool;
    fn runs(&self, pid: u32, exe: &Path) -> bool;
    fn open_gate(&mut self) -> Result<(), Refusal>;
    fn close_gate(&mut self);
    /// `false` when the game did not take the ticket.
    fn answer(&self, request: &Request, login_channel: &str, ticket: &str) -> bool;
    /// Returns the process id.
    fn start_sign_in(&mut self, id: SessionId, options: &SignInOptions) -> Result<u32, Refusal>;
    fn tell(&mut self, child: u32, command: &SignInCommand) -> bool;
    fn finish(&mut self, child: u32);
    fn start_game(&mut self, id: SessionId, exe: &Path) -> Result<u32, Refusal>;
    /// Report the end of a client this process did not start itself.
    fn watch(&mut self, id: SessionId, pid: u32);
}

struct Game {
    pid: u32,
    started: Instant,
}

struct Session {
    spec: Enter,
    exe: PathBuf,
    /// Process id of the sign-in process.
    child: Option<u32>,
    signed_in: bool,
    game: Option<Game>,
    request: Option<Request>,
    /// When the client got its ticket.
    handed_over: Option<Instant>,
    /// The game has closed; waiting whether it restarts itself.
    left_at: Option<Instant>,
}

impl Session {
    /// The player has signed in, the client has not got its ticket yet: this goes on
    /// without 夜函.
    fn on_its_way(&self) -> bool {
        self.signed_in && self.handed_over.is_none()
    }
}

struct Courier<W: Write, S: System> {
    out: W,
    system: S,
    sessions: BTreeMap<SessionId, Session>,
    launcher_gone: Option<Instant>,
}

/// Runs until 夜函 has gone and nothing is left to do. `launcher`: 夜函's process id.
pub fn run(commands: impl BufRead + Send + 'static, out: impl Write, launcher: u32) {
    let pump = Pump::new();
    let mailbox = pump.mailbox();
    std::thread::spawn({
        let mailbox = mailbox.clone();
        move || {
            for line in commands.lines() {
                let Ok(line) = line else { break };
                if let Ok(command) = serde_json::from_str(&line) {
                    mailbox.send(Input::Command(command));
                }
            }
            mailbox.send(Input::LauncherGone);
        }
    });
    std::thread::spawn({
        let mailbox = mailbox.clone();
        move || {
            while mailbox.send(Input::Tick) {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    });
    let system = Windows {
        mailbox,
        launcher,
        gate: None,
        children: HashMap::new(),
    };
    let mut courier = Courier::new(out, system);
    courier.emit(Event::Ready);
    pump.run(|input| courier.handle(input, Instant::now()));
}

impl<W: Write, S: System> Courier<W, S> {
    fn new(out: W, system: S) -> Self {
        Courier {
            out,
            system,
            sessions: BTreeMap::new(),
            launcher_gone: None,
        }
    }

    fn emit(&mut self, event: Event) {
        let _ = self
            .out
            .write_all(&to_line(&event))
            .and_then(|_| self.out.flush());
    }

    fn trouble(&mut self, session: SessionId, (trouble, code): Refusal) {
        self.emit(Event::Trouble {
            session,
            trouble,
            code,
            step: None,
        });
    }

    fn end_sign_in(&mut self, session: SessionId) {
        if let Some(s) = self.sessions.get_mut(&session) {
            s.signed_in = false;
            if let Some(child) = s.child.take() {
                self.system.finish(child);
            }
        }
    }

    fn end(&mut self, session: SessionId) {
        self.end_sign_in(session);
        if self.sessions.remove(&session).is_some() {
            self.emit(Event::Ended { session });
        }
    }

    fn end_where(&mut self, over: impl Fn(&Session) -> bool) {
        let over: Vec<_> = self
            .sessions
            .iter()
            .filter(|(_, s)| over(s))
            .map(|(id, _)| *id)
            .collect();
        for id in over {
            self.end(id);
        }
    }

    /// `false` when there is nothing left to do.
    fn handle(&mut self, input: Input, now: Instant) -> bool {
        self.apply(input, now);
        if self.sessions.is_empty() {
            self.system.close_gate(); // give the name back to 发烧平台
        }
        !(self.launcher_gone.is_some() && self.sessions.is_empty())
    }

    fn apply(&mut self, input: Input, now: Instant) {
        match input {
            Input::Command(Command::Enter(spec)) => self.enter(spec, now),
            Input::Command(Command::Cancel { session }) => {
                if self
                    .sessions
                    .get(&session)
                    .is_some_and(|s| s.game.is_none())
                {
                    self.end(session);
                }
            }
            Input::Command(Command::ShowWindow { session }) => {
                let Some(s) = self.sessions.get(&session) else {
                    return;
                };
                match s.child {
                    Some(child) if !s.signed_in => {
                        self.system.tell(child, &SignInCommand::Focus);
                    }
                    _ if s.game.is_some() => self.open_sign_in(session),
                    _ => {}
                }
            }
            Input::LauncherGone => {
                self.launcher_gone = Some(now);
                // Clients keep running without us; only an entry under way is finished.
                self.end_where(|s| !s.on_its_way());
            }
            Input::SignIn(id, child, event) => {
                if self
                    .sessions
                    .get(&id)
                    .is_some_and(|s| s.child == Some(child))
                {
                    self.sign_in_event(id, event, now);
                }
            }
            Input::SignInGone(id, child) => {
                let Some(s) = self.sessions.get(&id).filter(|s| s.child == Some(child)) else {
                    return;
                };
                let (playing, done) = (s.game.is_some(), s.handed_over.is_some());
                self.end_sign_in(id);
                if !done {
                    self.trouble(id, (Trouble::SignIn, -20));
                }
                if !playing || self.launcher_gone.is_some() {
                    self.end(id);
                }
            }
            Input::Gate(GateEvent::Request(request)) => self.game_asks(request, now),
            Input::Gate(GateEvent::Unknown { .. }) => {}
            Input::GameExited(id, pid) => {
                let Some(s) = self.sessions.get_mut(&id) else {
                    return;
                };
                let Some(game) = s.game.take_if(|g| g.pid == pid) else {
                    return;
                };
                s.request = None;
                s.left_at = Some(now);
                if s.handed_over.is_some() {
                    self.end_sign_in(id);
                }
                let ran_for_ms = now.saturating_duration_since(game.started).as_millis() as u64;
                self.emit(Event::GameExited {
                    session: id,
                    pid,
                    ran_for_ms,
                });
            }
            Input::Tick => {
                let after = |t: Option<Instant>, time| {
                    t.is_some_and(|t| now.saturating_duration_since(t) > time)
                };
                let idle: Vec<_> = self
                    .sessions
                    .iter()
                    .filter(|(_, s)| s.child.is_some() && after(s.handed_over, SIGN_IN_LINGER))
                    .map(|(id, _)| *id)
                    .collect();
                for id in idle {
                    self.end_sign_in(id);
                }
                let alone = after(self.launcher_gone, LAST_SERVICE);
                // Nobody's half-typed login is thrown away because the game was closed.
                let typing = |s: &Session| s.child.is_some() && !s.signed_in;
                self.end_where(|s| alone || (after(s.left_at, RESTART_GRACE) && !typing(s)));
            }
        }
    }

    fn enter(&mut self, spec: Enter, now: Instant) {
        let id = spec.session;
        if self.sessions.contains_key(&id) {
            return;
        }
        // The same account cannot be used twice: a new entry replaces a finished one.
        self.end_where(|s| s.spec.data_dir == spec.data_dir && s.game.is_none());

        let exe = PathBuf::from(&spec.exe);
        let ready = if self.system.genuine(&exe) {
            self.system.open_gate()
        } else {
            Err((Trouble::NotGenuine, 0))
        };
        if let Err(refusal) = ready {
            self.trouble(id, refusal);
            self.emit(Event::Ended { session: id });
            return;
        }
        let mut game = None;
        if let Some(pid) = spec.running {
            if !self.system.runs(pid, &exe) {
                self.emit(Event::GameExited {
                    session: id,
                    pid,
                    ran_for_ms: 0,
                });
                self.emit(Event::Ended { session: id });
                return;
            }
            self.system.watch(id, pid);
            game = Some(Game { pid, started: now });
        }
        let session = Session {
            spec,
            exe,
            child: None,
            signed_in: false,
            game,
            request: None,
            handed_over: None,
            left_at: None,
        };
        self.sessions.insert(id, session);
        self.open_sign_in(id);
    }

    fn open_sign_in(&mut self, id: SessionId) {
        self.end_sign_in(id);
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        s.handed_over = None;
        let options = SignInOptions {
            channel: s.spec.channel.clone(),
            dll: component_of(&s.exe)
                .unwrap_or_default()
                .display()
                .to_string(),
            data_dir: s.spec.data_dir.clone(),
            remember: s.spec.remember,
            center: s.spec.center,
            light: s.spec.light,
        };
        match self.system.start_sign_in(id, &options) {
            Ok(child) => s.child = Some(child),
            Err(refusal) => {
                let playing = s.game.is_some();
                self.trouble(id, refusal);
                if !playing {
                    self.end(id);
                }
            }
        }
    }

    fn sign_in_event(&mut self, id: SessionId, event: SignInEvent, now: Instant) {
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        let pid = s.game.as_ref().map(|g| g.pid);
        match event {
            SignInEvent::Window => self.emit(Event::Window { session: id }),
            SignInEvent::SignedIn { login_channel } => {
                s.signed_in = true;
                let waiting = s.request.is_some();
                self.emit(Event::SignedIn {
                    session: id,
                    login_channel,
                });
                match pid {
                    None => self.start_game(id, now),
                    Some(_) if waiting => self.ask_ticket(id),
                    Some(pid) => self.emit(Event::NotAsked { session: id, pid }),
                }
            }
            SignInEvent::Dismissed => {
                self.end_sign_in(id);
                self.emit(Event::Dismissed { session: id });
                if pid.is_none() {
                    self.end(id);
                }
            }
            SignInEvent::Ticket {
                login_channel,
                ticket,
            } => {
                // Kept until the game has taken it: it does not ask a second time.
                let Some(request) = s.request.clone() else {
                    return;
                };
                if !self.system.answer(&request, &login_channel, &ticket) {
                    self.trouble(id, (Trouble::NotAccepted, 0));
                    return;
                }
                s.request = None;
                s.handed_over = Some(now);
                self.emit(Event::HandedOver {
                    session: id,
                    pid: request.pid,
                });
                if self.launcher_gone.is_some() {
                    self.end(id);
                }
            }
            SignInEvent::Failed {
                trouble,
                code,
                step,
            } => {
                let over = !s.signed_in;
                self.emit(Event::Trouble {
                    session: id,
                    trouble,
                    code,
                    step,
                });
                if pid.is_none() || self.launcher_gone.is_some() {
                    self.end(id);
                } else if over {
                    // It has given up; the next "show" has to start a new one.
                    self.end_sign_in(id);
                }
            }
        }
    }

    fn ask_ticket(&mut self, id: SessionId) {
        let child = self.sessions.get(&id).and_then(|s| s.child);
        if !child.is_some_and(|c| self.system.tell(c, &SignInCommand::Ticket)) {
            self.trouble(id, (Trouble::SignIn, -21));
        }
    }

    fn start_game(&mut self, id: SessionId, now: Instant) {
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        match self.system.start_game(id, &s.exe) {
            Ok(pid) => {
                s.left_at = None;
                s.game = Some(Game { pid, started: now });
                self.emit(Event::GameStarted { session: id, pid });
            }
            Err(refusal) => {
                self.trouble(id, refusal);
                self.end(id);
            }
        }
    }

    fn game_asks(&mut self, request: Request, now: Instant) {
        let pid = request.pid;
        let plays = |s: &Session| s.game.as_ref().is_some_and(|g| g.pid == pid);
        let known = self.sessions.iter().find(|(_, s)| plays(s));
        let id = match known.map(|(id, _)| *id) {
            Some(id) => id,
            // A client that restarted itself after an update: same program, new process.
            None => {
                let system = &self.system;
                let waiting = self
                    .sessions
                    .iter_mut()
                    .find(|(_, s)| s.left_at.is_some() && system.runs(pid, &s.exe));
                let Some((&id, s)) = waiting else { return };
                s.left_at = None;
                s.handed_over = None;
                s.game = Some(Game { pid, started: now });
                self.system.watch(id, pid);
                self.emit(Event::GameStarted { session: id, pid });
                id
            }
        };
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        if s.handed_over
            .is_some_and(|t| now.saturating_duration_since(t) < REPEAT_WINDOW)
        {
            return;
        }
        s.request = Some(request);
        if s.handed_over.is_some() {
            // The player signed out inside the game. 夜函 offers to sign in again; a
            // window popping up over the game unasked would be wrong.
            self.emit(Event::AskedAgain { session: id, pid });
            return;
        }
        let (signed_in, has_child) = (s.signed_in, s.child.is_some());
        self.emit(Event::GameAsked { session: id, pid });
        if signed_in {
            self.ask_ticket(id);
        } else if !has_child {
            self.open_sign_in(id);
        }
    }
}

fn component_of(exe: &Path) -> Option<PathBuf> {
    Some(exe.parent()?.join(COMPONENT))
}

fn allow_foreground(pid: u32) {
    // SAFETY: plain call; refusal only means the window may open behind others.
    unsafe { AllowSetForegroundWindow(pid) };
}

struct Windows {
    mailbox: Mailbox<Input>,
    launcher: u32,
    gate: Option<Gate>,
    children: HashMap<u32, Helper>,
}

impl System for Windows {
    /// The courier runs with administrator rights, so it never takes 夜函's word for it.
    fn genuine(&self, exe: &Path) -> bool {
        exe.is_absolute()
            && exe
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(yehan_platform::GAME_EXE))
            && hold_netease_signed(exe).is_some()
            && component_of(exe).is_some_and(|dll| hold_netease_signed(&dll).is_some())
    }

    fn runs(&self, pid: u32, exe: &Path) -> bool {
        yehan_platform::process_image(pid).is_some_and(|image| same_file(&image, exe))
    }

    fn open_gate(&mut self) -> Result<(), Refusal> {
        if self.gate.is_some() {
            return Ok(());
        }
        let since = Instant::now();
        loop {
            let mailbox = self.mailbox.clone();
            let error = match Gate::open(Rc::new(move |event| {
                mailbox.send(Input::Gate(event));
            })) {
                Ok(gate) => {
                    self.gate = Some(gate);
                    return Ok(());
                }
                Err(e) => e,
            };
            match error {
                GateError::OwnCourier if since.elapsed() < GATE_WAIT => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                GateError::OwnCourier => return Err((Trouble::StillEntering, 0)),
                GateError::PlatformRunning => return Err((Trouble::PlatformRunning, 0)),
                GateError::Os(code) => return Err((Trouble::Launch, code as i32)),
            }
        }
    }

    fn close_gate(&mut self) {
        self.gate = None;
    }

    fn answer(&self, request: &Request, login_channel: &str, ticket: &str) -> bool {
        self.gate
            .as_ref()
            .is_some_and(|gate| gate.answer(request, login_channel, ticket))
    }

    fn start_sign_in(&mut self, id: SessionId, options: &SignInOptions) -> Result<u32, Refusal> {
        let lowered = crate::direct::wanted(options);
        if lowered && yehan_platform::same_user(self.launcher) == Some(false) {
            // Without its administrator rights the other account cannot even read the
            // folder this player's logins are kept in.
            return Err((Trouble::OtherAccount, 0));
        }
        let json = to_line(options);
        let json = String::from_utf8_lossy(&json);
        let args = [crate::SIGN_IN_ARG, json.trim_end()];
        let (child, output) =
            Helper::start(args, lowered).map_err(|code| (Trouble::SignIn, code))?;
        let (mailbox, pid) = (self.mailbox.clone(), child.id);
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if let Ok(event) = serde_json::from_str(&line) {
                    mailbox.send(Input::SignIn(id, pid, event));
                }
            }
            mailbox.send(Input::SignInGone(id, pid));
        });
        allow_foreground(pid);
        self.children.insert(pid, child);
        Ok(pid)
    }

    fn tell(&mut self, child: u32, command: &SignInCommand) -> bool {
        if *command == SignInCommand::Focus {
            allow_foreground(child);
        }
        self.children
            .get_mut(&child)
            .is_some_and(|c| c.send(&to_line(command)))
    }

    fn finish(&mut self, child: u32) {
        if let Some(child) = self.children.remove(&child) {
            std::thread::spawn(move || child.finish(Duration::from_secs(3)));
        }
    }

    fn start_game(&mut self, id: SessionId, exe: &Path) -> Result<u32, Refusal> {
        // Checked again: signing in may have taken minutes. Held until Windows has loaded
        // it, so that nobody can put another program in its place in between.
        let held = hold_netease_signed(exe).ok_or((Trouble::NotGenuine, 0))?;
        let mut child = std::process::Command::new(exe)
            .args(GAME_ARGS)
            .current_dir(exe.parent().unwrap_or(Path::new("")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| (Trouble::Launch, e.raw_os_error().unwrap_or(-1)))?;
        drop(held);
        let (mailbox, pid) = (self.mailbox.clone(), child.id());
        std::thread::spawn(move || {
            let _ = child.wait();
            mailbox.send(Input::GameExited(id, pid));
        });
        Ok(pid)
    }

    fn watch(&mut self, id: SessionId, pid: u32) {
        let mailbox = self.mailbox.clone();
        std::thread::spawn(move || {
            yehan_platform::wait_for_exit(pid);
            mailbox.send(Input::GameExited(id, pid));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"D:\游戏 目录\dwrg.exe";

    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        gate: bool,
        next_pid: u32,
        /// The game does not take the ticket.
        deaf: bool,
        refuse_sign_in: bool,
    }

    impl System for Fake {
        fn genuine(&self, exe: &Path) -> bool {
            exe == Path::new(EXE)
        }
        fn runs(&self, pid: u32, _: &Path) -> bool {
            pid < 1000
        }
        fn open_gate(&mut self) -> Result<(), Refusal> {
            self.gate = true;
            Ok(())
        }
        fn close_gate(&mut self) {
            self.gate = false;
        }
        fn answer(&self, _: &Request, _: &str, _: &str) -> bool {
            self.gate && !self.deaf
        }
        fn start_sign_in(&mut self, _: SessionId, _: &SignInOptions) -> Result<u32, Refusal> {
            if self.refuse_sign_in {
                return Err((Trouble::SignIn, 5));
            }
            self.next_pid += 1;
            self.log.push(format!("sign-in {}", self.next_pid));
            Ok(self.next_pid)
        }
        fn tell(&mut self, child: u32, command: &SignInCommand) -> bool {
            self.log.push(format!("{command:?} {child}"));
            true
        }
        fn finish(&mut self, child: u32) {
            self.log.push(format!("finish {child}"));
        }
        fn start_game(&mut self, _: SessionId, _: &Path) -> Result<u32, Refusal> {
            self.next_pid += 1;
            self.log.push(format!("game {}", self.next_pid));
            Ok(self.next_pid)
        }
        fn watch(&mut self, _: SessionId, pid: u32) {
            self.log.push(format!("watch {pid}"));
        }
    }

    /// A courier with a clock. Process ids count up from 1 in the order of the starts.
    struct H {
        courier: Courier<Vec<u8>, Fake>,
        now: Instant,
        alive: bool,
    }

    impl H {
        fn new() -> Self {
            H {
                courier: Courier::new(Vec::new(), Fake::default()),
                now: Instant::now(),
                alive: true,
            }
        }

        /// What 夜函 hears of it.
        fn send(&mut self, input: Input) -> Vec<Event> {
            self.alive = self.courier.handle(input, self.now);
            let out = std::mem::take(&mut self.courier.out);
            let lines = out.split(|b| *b == b'\n').filter(|l| !l.is_empty());
            lines.map(|l| serde_json::from_slice(l).unwrap()).collect()
        }

        fn enter(&mut self, session: SessionId, running: Option<u32>) -> Vec<Event> {
            self.send(Input::Command(Command::Enter(Enter {
                session,
                channel: None,
                exe: EXE.into(),
                data_dir: format!("dir {session}"),
                remember: true,
                center: (0, 0),
                light: false,
                running,
            })))
        }

        fn show(&mut self, session: SessionId) -> Vec<Event> {
            self.send(Input::Command(Command::ShowWindow { session }))
        }

        fn signed_in(&mut self, session: SessionId, child: u32) -> Vec<Event> {
            let login_channel = "netease".into();
            self.send(Input::SignIn(
                session,
                child,
                SignInEvent::SignedIn { login_channel },
            ))
        }

        fn ticket(&mut self, session: SessionId, child: u32) -> Vec<Event> {
            let event = SignInEvent::Ticket {
                login_channel: "netease".into(),
                ticket: "T".into(),
            };
            self.send(Input::SignIn(session, child, event))
        }

        fn fail(&mut self, session: SessionId, child: u32) -> Vec<Event> {
            let event = SignInEvent::Failed {
                trouble: Trouble::Network,
                code: 1,
                step: None,
            };
            self.send(Input::SignIn(session, child, event))
        }

        fn ask(&mut self, pid: u32) -> Vec<Event> {
            self.send(Input::Gate(GateEvent::Request(Request {
                window: 1,
                pid,
                game: "FGph55".into(),
                instance: 0,
            })))
        }

        fn after(&mut self, seconds: u64) -> Vec<Event> {
            self.now += Duration::from_secs(seconds);
            self.send(Input::Tick)
        }

        fn log(&mut self) -> Vec<String> {
            std::mem::take(&mut self.courier.system.log)
        }

        /// Session 1 with sign-in process 1 and client 2, which has got its ticket.
        fn playing() -> Self {
            let mut h = H::new();
            h.enter(1, None);
            h.signed_in(1, 1);
            h.ask(2);
            h.ticket(1, 1);
            h.log();
            h
        }
    }

    const ENDED: Event = Event::Ended { session: 1 };

    #[test]
    fn the_whole_way_in() {
        let mut h = H::new();
        assert!(h.enter(1, None).is_empty());
        assert!(h.courier.system.gate);
        let login_channel = "netease".into();
        assert_eq!(
            h.signed_in(1, 1),
            [
                Event::SignedIn {
                    session: 1,
                    login_channel
                },
                Event::GameStarted { session: 1, pid: 2 }
            ]
        );
        assert_eq!(h.ask(2), [Event::GameAsked { session: 1, pid: 2 }]);
        assert_eq!(h.ticket(1, 1), [Event::HandedOver { session: 1, pid: 2 }]);
        assert_eq!(h.log(), ["sign-in 1", "game 2", "Ticket 1"]);
        assert!(h.ask(2).is_empty(), "the client repeats itself once");
        h.after(31);
        assert_eq!(h.log(), ["finish 1"], "no longer needed");
        assert_eq!(h.ask(2), [Event::AskedAgain { session: 1, pid: 2 }]);
        assert!(h.log().is_empty(), "no window over the game unasked");
        h.show(1);
        h.signed_in(1, 3);
        assert_eq!(h.ticket(1, 3), [Event::HandedOver { session: 1, pid: 2 }]);
        assert_eq!(h.log(), ["sign-in 3", "Ticket 3"]);
        h.send(Input::GameExited(1, 2));
        assert_eq!(h.after(26), [ENDED]);
        assert!(!h.courier.system.gate && h.alive);
    }

    #[test]
    fn a_failed_sign_in_for_a_running_client_can_be_repeated() {
        let mut h = H::playing();
        h.now += Duration::from_secs(20);
        h.ask(2);
        h.show(1);
        assert_eq!(h.fail(1, 3).len(), 1);
        assert_eq!(h.log(), ["finish 1", "sign-in 3", "finish 3"]);
        h.show(1);
        assert_eq!(h.log(), ["sign-in 4"], "a new window, not a dead one");
        // Signed in, but the ticket could not be fetched: the same applies.
        h.signed_in(1, 4);
        h.fail(1, 4);
        h.show(1);
        assert_eq!(h.log(), ["Ticket 4", "finish 4", "sign-in 5"]);
        h.fail(1, 5);
        h.courier.system.refuse_sign_in = true;
        assert!(matches!(h.show(1)[..], [Event::Trouble { code: 5, .. }]));
        h.courier.system.refuse_sign_in = false;
        h.log();
        h.show(1);
        assert_eq!(h.log(), ["sign-in 6"]);
    }

    #[test]
    fn a_ticket_the_game_did_not_take_is_offered_again() {
        let mut h = H::new();
        h.enter(1, None);
        h.signed_in(1, 1);
        h.ask(2);
        h.courier.system.deaf = true;
        assert!(matches!(
            h.ticket(1, 1)[..],
            [Event::Trouble {
                trouble: Trouble::NotAccepted,
                ..
            }]
        ));
        h.courier.system.deaf = false;
        h.show(1);
        h.signed_in(1, 3);
        assert_eq!(h.ticket(1, 3), [Event::HandedOver { session: 1, pid: 2 }]);
    }

    #[test]
    fn a_client_of_an_earlier_run_has_to_ask_first() {
        let mut h = H::new();
        h.enter(1, Some(77));
        let events = h.signed_in(1, 1);
        assert_eq!(
            events[1..],
            [Event::NotAsked {
                session: 1,
                pid: 77
            }]
        );
        assert_eq!(h.log(), ["watch 77", "sign-in 1"]);
        h.ask(77);
        assert_eq!(h.log(), ["Ticket 1"]);
        assert_eq!(
            h.ticket(1, 1),
            [Event::HandedOver {
                session: 1,
                pid: 77
            }]
        );
        // It has closed meanwhile.
        let events = h.enter(2, Some(2000));
        assert!(matches!(
            events[..],
            [Event::GameExited { pid: 2000, .. }, Event::Ended { .. }]
        ));
    }

    #[test]
    fn a_client_that_updates_itself_keeps_its_sign_in() {
        let mut h = H::new();
        h.enter(1, None);
        h.signed_in(1, 1);
        h.send(Input::GameExited(1, 2));
        assert!(h.after(20).is_empty());
        assert_eq!(
            h.ask(90),
            [
                Event::GameStarted {
                    session: 1,
                    pid: 90
                },
                Event::GameAsked {
                    session: 1,
                    pid: 90
                }
            ]
        );
        assert_eq!(h.ticket(1, 1).len(), 1);
        assert!(h.after(60).is_empty(), "the old exit is forgotten");
    }

    #[test]
    fn closing_the_game_does_not_take_an_open_login_window_away() {
        let mut h = H::playing();
        h.now += Duration::from_secs(20);
        h.ask(2);
        h.show(1);
        h.send(Input::GameExited(1, 2));
        assert!(h.after(600).is_empty());
        h.log();
        let events = h.signed_in(1, 3);
        assert_eq!(events[1..], [Event::GameStarted { session: 1, pid: 4 }]);
        assert!(h.after(600).is_empty(), "the new client runs");
    }

    #[test]
    fn without_yehan_only_a_client_on_its_way_is_served() {
        let mut h = H::playing();
        h.enter(2, None);
        h.signed_in(2, 3);
        h.enter(3, None);
        let events = h.send(Input::LauncherGone);
        assert_eq!(events, [ENDED, Event::Ended { session: 3 }]);
        assert!(h.alive && h.courier.system.gate);
        h.ask(4);
        h.ticket(2, 3);
        assert!(!h.alive && !h.courier.system.gate);

        // A client that never asks does not keep the channel for ever.
        let mut h = H::new();
        h.enter(1, None);
        h.signed_in(1, 1);
        h.send(Input::LauncherGone);
        h.after(299);
        assert!(h.alive);
        h.after(2);
        assert!(!h.alive);

        // Neither does one whose ticket cannot be had.
        let mut h = H::new();
        h.enter(1, None);
        h.signed_in(1, 1);
        h.send(Input::LauncherGone);
        h.ask(2);
        h.fail(1, 1);
        assert!(!h.alive);
    }

    #[test]
    fn cancelling_never_touches_a_running_client() {
        let mut h = H::playing();
        assert!(h
            .send(Input::Command(Command::Cancel { session: 1 }))
            .is_empty());
        h.enter(2, None);
        let events = h.send(Input::Command(Command::Cancel { session: 2 }));
        assert_eq!(events, [Event::Ended { session: 2 }]);
        // Late news of the ended session.
        assert!(h.signed_in(2, 3).is_empty());
        assert!(h.send(Input::SignInGone(2, 3)).is_empty());
    }

    #[test]
    fn only_the_genuine_game_is_started() {
        let mailbox = Pump::new().mailbox();
        let system = Windows {
            mailbox,
            launcher: std::process::id(),
            gate: None,
            children: HashMap::new(),
        };
        let genuine = |exe: &Path| system.genuine(exe);
        assert!(!genuine(Path::new(r"C:\Windows\System32\notepad.exe")));
        assert!(!genuine(Path::new("dwrg.exe")), "relative path");
        let dir = std::env::temp_dir().join(format!("夜函 测试 {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("dwrg.exe");
        std::fs::copy(r"C:\Windows\System32\notepad.exe", &fake).unwrap();
        assert!(!genuine(&fake), "signed by someone else");
        std::fs::remove_dir_all(&dir).unwrap();
        let real = Path::new(r"D:\FeverApps\dwrg2\dwrg.exe");
        if real.is_file() {
            assert!(genuine(real));
        }
    }
}
