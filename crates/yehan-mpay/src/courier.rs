//! The courier: one elevated process per running 夜函 that starts game clients, serves
//! their ticket requests and owns one sign-in process per session.
//!
//! It is separate because `dwrg.exe` runs with administrator rights: Windows neither
//! lets a normal process start it without a prompt nor deliver messages to it. The
//! courier therefore trusts nothing it is told: only 夜函 itself may connect, and the
//! game program and login component are checked for NetEase's signature every time.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::gate::{self, Gate, GateEvent, Request};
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

enum Input {
    Command(Command),
    LauncherGone,
    SignIn(SessionId, u32, SignInEvent),
    SignInGone(SessionId, u32),
    Gate(GateEvent),
    GameExited(SessionId, u32),
    Tick,
}

struct Game {
    pid: u32,
    started: Instant,
}

struct Session {
    spec: Enter,
    exe: PathBuf,
    child: Option<(Child, ChildStdin)>,
    signed_in: bool,
    game: Option<Game>,
    request: Option<Request>,
    /// When the client got its ticket.
    handed_over: Option<Instant>,
    /// The game has closed; waiting whether it restarts itself.
    left_at: Option<Instant>,
}

impl Session {
    fn new(spec: Enter, exe: PathBuf) -> Self {
        Session {
            spec,
            exe,
            child: None,
            signed_in: false,
            game: None,
            request: None,
            handed_over: None,
            left_at: None,
        }
    }

    fn child_id(&self) -> u32 {
        self.child.as_ref().map_or(0, |(c, _)| c.id())
    }

    fn tell(&mut self, command: &SignInCommand) -> bool {
        self.child.as_mut().is_some_and(|(_, stdin)| {
            stdin
                .write_all(&to_line(command))
                .and_then(|_| stdin.flush())
                .is_ok()
        })
    }

    fn end_sign_in(&mut self) {
        self.signed_in = false;
        if let Some((mut child, stdin)) = self.child.take() {
            drop(stdin); // the process ends when its input closes
            std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(3);
                while Instant::now() < deadline {
                    if !matches!(child.try_wait(), Ok(None)) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

struct Courier<W: Write> {
    out: W,
    mailbox: Mailbox<Input>,
    gate: Option<Gate>,
    sessions: BTreeMap<SessionId, Session>,
    launcher_gone: bool,
}

/// Runs until 夜函 has gone and nothing is left to do.
pub fn run(commands: impl BufRead + Send + 'static, out: impl Write) {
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
    let mut courier = Courier {
        out,
        mailbox,
        gate: None,
        sessions: BTreeMap::new(),
        launcher_gone: false,
    };
    courier.emit(Event::Ready);
    pump.run(|input| {
        courier.handle(input);
        if courier.sessions.is_empty() {
            courier.gate = None; // give the name back to 发烧平台
        }
        !(courier.launcher_gone && courier.sessions.is_empty())
    });
}

impl<W: Write> Courier<W> {
    fn emit(&mut self, event: Event) {
        let _ = self
            .out
            .write_all(&to_line(&event))
            .and_then(|_| self.out.flush());
    }

    fn trouble(&mut self, session: SessionId, trouble: Trouble, code: i32) {
        self.emit(Event::Trouble {
            session,
            trouble,
            code,
        });
    }

    fn end(&mut self, session: SessionId) {
        if let Some(mut s) = self.sessions.remove(&session) {
            s.end_sign_in();
            self.emit(Event::Ended { session });
        }
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Command(Command::Enter(spec)) => self.enter(spec),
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
                let Some(s) = self.sessions.get_mut(&session) else {
                    return;
                };
                if s.child.is_some() && !s.signed_in {
                    allow_foreground(s.child_id());
                    s.tell(&SignInCommand::Focus);
                } else if s.game.is_some() {
                    self.open_sign_in(session);
                }
            }
            Input::LauncherGone => {
                self.launcher_gone = true;
                // Clients keep running without us; only an entry under way is finished.
                let done: Vec<_> = self
                    .sessions
                    .iter()
                    .filter(|(_, s)| s.game.is_none() || s.handed_over.is_some())
                    .map(|(id, _)| *id)
                    .collect();
                for id in done {
                    self.end(id);
                }
            }
            Input::SignIn(id, child, event) => {
                if self
                    .sessions
                    .get(&id)
                    .is_some_and(|s| s.child_id() == child)
                {
                    self.sign_in_event(id, event);
                }
            }
            Input::SignInGone(id, child) => {
                let Some(s) = self.sessions.get_mut(&id).filter(|s| s.child_id() == child) else {
                    return;
                };
                s.end_sign_in();
                let (playing, done) = (s.game.is_some(), s.handed_over.is_some());
                if !done {
                    self.trouble(id, Trouble::SignIn, -20);
                }
                if !playing {
                    self.end(id);
                }
            }
            Input::Gate(GateEvent::Request(request)) => self.game_asks(request),
            Input::Gate(GateEvent::Unknown { .. }) => {}
            Input::GameExited(id, pid) => {
                let Some(s) = self.sessions.get_mut(&id) else {
                    return;
                };
                let Some(game) = s.game.take_if(|g| g.pid == pid) else {
                    return;
                };
                s.request = None;
                s.left_at = Some(Instant::now());
                if s.handed_over.is_some() {
                    s.end_sign_in();
                }
                let ran_for_ms = game.started.elapsed().as_millis() as u64;
                self.emit(Event::GameExited {
                    session: id,
                    pid,
                    ran_for_ms,
                });
            }
            Input::Tick => {
                for s in self.sessions.values_mut() {
                    if s.signed_in && s.handed_over.is_some_and(|t| t.elapsed() > SIGN_IN_LINGER) {
                        s.end_sign_in();
                    }
                }
                let over: Vec<_> = self
                    .sessions
                    .iter()
                    .filter(|(_, s)| {
                        s.left_at
                            .is_some_and(|t| self.launcher_gone || t.elapsed() > RESTART_GRACE)
                    })
                    .map(|(id, _)| *id)
                    .collect();
                for id in over {
                    self.end(id);
                }
            }
        }
    }

    fn enter(&mut self, spec: Enter) {
        let id = spec.session;
        if self.sessions.contains_key(&id) {
            return;
        }
        // The same account cannot be used twice: a new entry replaces a finished one.
        let same: Vec<_> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.spec.data_dir == spec.data_dir && s.game.is_none())
            .map(|(id, _)| *id)
            .collect();
        for old in same {
            self.end(old);
        }

        let exe = PathBuf::from(&spec.exe);
        if !genuine(&exe) {
            self.trouble(id, Trouble::NotGenuine, 0);
            self.emit(Event::Ended { session: id });
            return;
        }
        if self.gate.is_none() {
            let mailbox = self.mailbox.clone();
            match Gate::open(Rc::new(move |event| {
                mailbox.send(Input::Gate(event));
            })) {
                Ok(gate) => self.gate = Some(gate),
                Err(e) => {
                    let (trouble, code) = match e {
                        gate::GateError::PlatformRunning => (Trouble::PlatformRunning, 0),
                        gate::GateError::Os(code) => (Trouble::Launch, code as i32),
                    };
                    self.trouble(id, trouble, code);
                    self.emit(Event::Ended { session: id });
                    return;
                }
            }
        }
        let running = spec.running;
        let mut session = Session::new(spec, exe);
        if let Some(pid) = running {
            if yehan_platform::process_image(pid).as_deref() != Some(session.exe.as_path()) {
                self.emit(Event::GameExited {
                    session: id,
                    pid,
                    ran_for_ms: 0,
                });
                self.emit(Event::Ended { session: id });
                return;
            }
            session.game = Some(self.watch(id, pid));
        }
        self.sessions.insert(id, session);
        self.open_sign_in(id);
    }

    /// Follow a client this process did not start itself.
    fn watch(&self, id: SessionId, pid: u32) -> Game {
        let mailbox = self.mailbox.clone();
        std::thread::spawn(move || {
            yehan_platform::wait_for_exit(pid);
            mailbox.send(Input::GameExited(id, pid));
        });
        Game {
            pid,
            started: Instant::now(),
        }
    }

    fn open_sign_in(&mut self, id: SessionId) {
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        s.end_sign_in();
        s.handed_over = None;
        let options = SignInOptions {
            kind: s.spec.kind,
            dll: component_of(&s.exe)
                .unwrap_or_default()
                .display()
                .to_string(),
            data_dir: s.spec.data_dir.clone(),
            remember: s.spec.remember,
            center: s.spec.center,
        };
        match spawn_sign_in(id, &options, &self.mailbox) {
            Ok(child) => {
                allow_foreground(child.0.id());
                s.child = Some(child);
            }
            Err(code) => {
                let playing = s.game.is_some();
                self.trouble(id, Trouble::SignIn, code);
                if !playing {
                    self.end(id);
                }
            }
        }
    }

    fn sign_in_event(&mut self, id: SessionId, event: SignInEvent) {
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        match event {
            SignInEvent::Window => self.emit(Event::Window { session: id }),
            SignInEvent::SignedIn { login_channel } => {
                s.signed_in = true;
                let (launched, waiting) = (s.game.is_some(), s.request.is_some());
                self.emit(Event::SignedIn {
                    session: id,
                    login_channel,
                });
                if !launched {
                    self.start_game(id);
                } else if waiting {
                    self.ask_ticket(id);
                }
            }
            SignInEvent::Dismissed => {
                let playing = s.game.is_some();
                s.end_sign_in();
                self.emit(Event::Dismissed { session: id });
                if !playing {
                    self.end(id);
                }
            }
            SignInEvent::Ticket {
                login_channel,
                ticket,
            } => {
                let request = s.request.take();
                let taken = match (&self.gate, &request) {
                    (Some(gate), Some(r)) => gate.answer(r, &login_channel, &ticket),
                    _ => false,
                };
                match request {
                    Some(r) if taken => {
                        if let Some(s) = self.sessions.get_mut(&id) {
                            s.handed_over = Some(Instant::now());
                        }
                        self.emit(Event::HandedOver {
                            session: id,
                            pid: r.pid,
                        });
                        if self.launcher_gone {
                            self.end(id);
                        }
                    }
                    Some(_) => self.trouble(id, Trouble::NotAccepted, 0),
                    None => {}
                }
            }
            SignInEvent::Failed { trouble, code } => {
                let playing = s.game.is_some();
                self.trouble(id, trouble, code);
                if !playing {
                    self.end(id);
                }
            }
        }
    }

    fn ask_ticket(&mut self, id: SessionId) {
        if let Some(s) = self.sessions.get_mut(&id) {
            if !s.tell(&SignInCommand::Ticket) {
                self.trouble(id, Trouble::SignIn, -21);
            }
        }
    }

    fn start_game(&mut self, id: SessionId) {
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        let started = std::process::Command::new(&s.exe)
            .args(GAME_ARGS)
            .current_dir(s.exe.parent().unwrap_or(Path::new("")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match started {
            Ok(mut child) => {
                let pid = child.id();
                s.game = Some(Game {
                    pid,
                    started: Instant::now(),
                });
                let mailbox = self.mailbox.clone();
                std::thread::spawn(move || {
                    let _ = child.wait();
                    mailbox.send(Input::GameExited(id, pid));
                });
                self.emit(Event::GameStarted { session: id, pid });
            }
            Err(e) => {
                self.trouble(id, Trouble::Launch, e.raw_os_error().unwrap_or(-1));
                self.end(id);
            }
        }
    }

    fn game_asks(&mut self, request: Request) {
        let known = self
            .sessions
            .iter()
            .find(|(_, s)| s.game.as_ref().is_some_and(|g| g.pid == request.pid))
            .map(|(id, _)| *id);
        let id = match known {
            Some(id) => id,
            // A client that restarted itself after an update: same program, new process.
            None => {
                let image = yehan_platform::process_image(request.pid);
                let waiting = self.sessions.iter_mut().find(|(_, s)| {
                    s.left_at.is_some() && image.as_deref() == Some(s.exe.as_path())
                });
                let Some((id, _)) = waiting else { return };
                let (id, pid) = (*id, request.pid);
                let game = self.watch(id, pid);
                if let Some(s) = self.sessions.get_mut(&id) {
                    s.left_at = None;
                    s.handed_over = None;
                    s.game = Some(game);
                }
                self.emit(Event::GameStarted { session: id, pid });
                id
            }
        };
        let pid = request.pid;
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        if s.handed_over.is_some_and(|t| t.elapsed() < REPEAT_WINDOW) {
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

/// The right program, and it and its login component are NetEase's. The courier runs
/// with administrator rights, so it never takes 夜函's word for it.
fn genuine(exe: &Path) -> bool {
    exe.is_absolute()
        && exe
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(yehan_platform::GAME_EXE))
        && yehan_platform::is_netease_signed(exe)
        && component_of(exe).is_some_and(|dll| yehan_platform::is_netease_signed(&dll))
}

fn component_of(exe: &Path) -> Option<PathBuf> {
    Some(exe.parent()?.join(COMPONENT))
}

fn allow_foreground(pid: u32) {
    if pid != 0 {
        // SAFETY: plain call; refusal only means the window may open behind others.
        unsafe { AllowSetForegroundWindow(pid) };
    }
}

fn spawn_sign_in(
    id: SessionId,
    options: &SignInOptions,
    mailbox: &Mailbox<Input>,
) -> Result<(Child, ChildStdin), i32> {
    let code = |e: std::io::Error| e.raw_os_error().unwrap_or(-1);
    let mut child = std::process::Command::new(std::env::current_exe().map_err(code)?)
        .arg(crate::SIGN_IN_ARG)
        .arg(String::from_utf8_lossy(&to_line(options)).trim_end())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(code)?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(-1);
    };
    let (mailbox, pid) = (mailbox.clone(), child.id());
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Ok(event) = serde_json::from_str(&line) {
                mailbox.send(Input::SignIn(id, pid, event));
            }
        }
        mailbox.send(Input::SignInGone(id, pid));
    });
    Ok((child, stdin))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_genuine_game_is_started() {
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
