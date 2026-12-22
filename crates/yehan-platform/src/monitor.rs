//! Game process monitor and read-only tailer of the client's own `log.txt`.
//!
//! One background thread polls about once per second. Log line *contents* are
//! never stored or logged: each line is classified and dropped immediately.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use windows_sys::Win32::Storage::FileSystem::{
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

use yehan_core::contract::{ClientStage, Millis};
use yehan_core::flow::ClientEvent;

use crate::util::{file_identity, now_millis};
use crate::ProcInfo;

/// Maps one log line to a stage. Production: `yehan_core::clientlog::classify_line`.
pub type StageClassifier = Arc<dyn Fn(&str) -> Option<ClientStage> + Send + Sync + 'static>;

/// Event sink shared with the monitor thread.
pub type EventSink = Box<dyn Fn(ClientEvent) + Send + Sync + 'static>;

/// Most bytes read from the log in one poll (the rest follows next poll).
const MAX_READ_PER_POLL: u64 = 4 * 1024 * 1024;
/// A client that has run longer than this when it is first seen is no news.
const LATE_MS: Millis = 15_000;
/// A partial line longer than this is discarded.
const MAX_PENDING: usize = 64 * 1024;

// ───────────────────────────── log tailer ─────────────────────────────

/// Incremental, read-only reader of a growing text file.
pub struct LogTailer {
    path: PathBuf,
    offset: u64,
    file_id: Option<(u32, u64)>,
    pending: Vec<u8>,
    /// Content older than this belongs to a previous run and is skipped.
    not_before: Option<SystemTime>,
    /// Skip whatever the file holds at the first poll.
    skip_existing: bool,
    last_stage: Option<ClientStage>,
    classifier: StageClassifier,
    classifier_broken: bool,
}

impl LogTailer {
    pub fn new(path: PathBuf, classifier: StageClassifier) -> LogTailer {
        LogTailer {
            path,
            offset: 0,
            file_id: None,
            pending: Vec::new(),
            not_before: None,
            skip_existing: false,
            last_stage: None,
            classifier,
            classifier_broken: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Start over from offset 0 (a new game process started). A file whose last
    /// write is older than `not_before` is treated as a previous run's log: its
    /// existing bytes are skipped and only later appends are read.
    pub fn restart(&mut self, not_before: Option<SystemTime>) {
        self.offset = 0;
        self.file_id = None;
        self.pending.clear();
        self.not_before = not_before;
        self.skip_existing = false;
        self.last_stage = None;
    }

    /// Start over but report only lines appended from now on. For a client that was
    /// already running: its old lines describe the past, and replaying them would show
    /// e.g. "updating resources" for a game that has been playable for hours.
    pub fn restart_at_end(&mut self) {
        self.restart(None);
        self.skip_existing = true;
    }

    /// Read newly appended bytes and return the stage *changes* they produced.
    pub fn poll(&mut self) -> Vec<ClientStage> {
        let mut changes = Vec::new();
        let Ok(mut f) = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(&self.path)
        else {
            // No file yet: whatever appears later is new.
            self.skip_existing &= self.path.exists();
            return changes;
        };
        let Ok(meta) = f.metadata() else {
            return changes;
        };
        let len = meta.len();
        let id = file_identity(&f);
        if id.is_some() && self.file_id.is_some() && id != self.file_id {
            // Replaced by a new file.
            self.offset = 0;
            self.pending.clear();
        }
        if std::mem::take(&mut self.skip_existing) {
            self.offset = len;
        } else if self.file_id.is_none() {
            if let (Some(nb), Ok(m)) = (self.not_before, meta.modified()) {
                if m < nb {
                    // Stale log from an earlier run: skip what is there now.
                    self.offset = len;
                }
            }
        }
        self.file_id = id;
        if len < self.offset {
            // Truncated: re-read from the start.
            self.offset = 0;
            self.pending.clear();
        }
        if len == self.offset {
            return changes;
        }
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return changes;
        }
        let want = (len - self.offset).min(MAX_READ_PER_POLL);
        let mut buf = Vec::with_capacity(want as usize);
        let Ok(n) = (&mut f).take(want).read_to_end(&mut buf) else {
            return changes;
        };
        self.offset += n as u64;
        self.pending.extend_from_slice(&buf);

        let mut start = 0usize;
        while let Some(pos) = self.pending[start..].iter().position(|&b| b == b'\n') {
            let end = start + pos;
            let mut line = &self.pending[start..end];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            let text = String::from_utf8_lossy(line).into_owned();
            if let Some(stage) = self.classify(&text) {
                if self.last_stage != Some(stage) {
                    self.last_stage = Some(stage);
                    changes.push(stage);
                }
            }
            start = end + 1;
        }
        self.pending.drain(..start);
        if self.pending.len() > MAX_PENDING {
            self.pending.clear();
        }
        changes
    }

    fn classify(&mut self, line: &str) -> Option<ClientStage> {
        if self.classifier_broken {
            return None;
        }
        let c = self.classifier.clone();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| c(line))) {
            Ok(s) => s,
            Err(_) => {
                self.classifier_broken = true;
                tracing::warn!("客户端日志阶段识别不可用，已停止识别");
                None
            }
        }
    }
}

// ───────────────────────────── process tracker ─────────────────────────────

struct Tracked {
    exe: PathBuf,
    /// When known; tells the client from a later process with the same id.
    started_at: Option<Millis>,
    /// What the log holds when it is opened is the past: the client was running before the
    /// monitor's first look, or log reading was off for a while.
    skip_old_log: bool,
    log: Option<LogTailer>,
}

/// Compares process lists and keeps one entry per running client (多开).
#[derive(Default)]
struct Tracker {
    clients: BTreeMap<u32, Tracked>,
    /// At least one snapshot has been processed.
    looked: bool,
}

impl Tracker {
    /// `procs`: clients of the current target. `runs(pid, started_at)`: whether a known
    /// client still runs. That is asked separately because a client keeps its account in
    /// use wherever its folder is, so a changed target must not make 夜函 forget it.
    fn step(
        &mut self,
        procs: &[ProcInfo],
        runs: &dyn Fn(u32, Option<Millis>) -> bool,
        now: Millis,
        emit: &mut dyn FnMut(ClientEvent),
    ) {
        let first_look = !std::mem::replace(&mut self.looked, true);
        self.clients.retain(|pid, client| {
            let alive = runs(*pid, client.started_at);
            if !alive {
                emit(ClientEvent::Gone { pid: *pid });
            }
            alive
        });
        for p in procs {
            self.clients.entry(p.pid).or_insert_with(|| {
                emit(ClientEvent::Appeared {
                    pid: p.pid,
                    since: p.started_at.unwrap_or(now),
                });
                Tracked {
                    exe: p.exe.clone(),
                    started_at: p.started_at,
                    // Also one that was found late, e.g. after another folder was chosen.
                    skip_old_log: first_look || p.started_at.is_some_and(|t| now - t > LATE_MS),
                    log: None,
                }
            });
        }
    }
}

/// The log a client writes to. `instance`: 0 for the first client, counting up (多开).
fn log_of(client: &Tracked, instance: u32, classifier: &StageClassifier) -> Option<LogTailer> {
    let path = crate::client_log_path(client.exe.parent()?, instance);
    let mut log = LogTailer::new(path, classifier.clone());
    if client.skip_old_log {
        log.restart_at_end();
    } else {
        let started_at = client.started_at.unwrap_or_else(now_millis);
        let not_before = started_at.saturating_sub(2_000).max(0) as u64;
        log.restart(Some(
            SystemTime::UNIX_EPOCH + Duration::from_millis(not_before),
        ));
    }
    Some(log)
}

/// New stages in the client's log; `instance` is asked for only until the log is known.
fn read_log(
    client: &mut Tracked,
    observe_log: bool,
    instance: impl FnOnce() -> Option<u32>,
    classifier: &StageClassifier,
) -> Vec<ClientStage> {
    if !observe_log {
        client.log = None;
        client.skip_old_log = true;
        return Vec::new();
    }
    if client.log.is_none() {
        client.log = instance().and_then(|n| log_of(client, n, classifier));
    }
    client.log.as_mut().map(LogTailer::poll).unwrap_or_default()
}

// ───────────────────────────── monitor thread ─────────────────────────────

/// Tunables for [`GameMonitor::start_with`].
#[derive(Clone)]
pub struct MonitorOptions {
    pub poll: Duration,
    pub classifier: StageClassifier,
}

impl Default for MonitorOptions {
    fn default() -> Self {
        MonitorOptions {
            poll: Duration::from_millis(1000),
            classifier: Arc::new(yehan_core::clientlog::classify_line),
        }
    }
}

struct Target {
    exe: Option<PathBuf>,
    observe_log: bool,
}

struct Shared {
    stop: AtomicBool,
    /// Bumped by every `set_target` (starts at 1).
    target_gen: AtomicU64,
    /// Newest target generation that a completed poll has looked at.
    polled_gen: AtomicU64,
    target: Mutex<Target>,
    wake: Condvar,
    wake_lock: Mutex<bool>,
}

/// Background monitor: polls processes and tails the client log (if enabled),
/// invoking `sink` for every `ClientEvent`. Stops (and joins) when dropped.
pub struct GameMonitor {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl GameMonitor {
    pub fn start(exe: Option<PathBuf>, observe_log: bool, sink: EventSink) -> GameMonitor {
        GameMonitor::start_with(exe, observe_log, sink, MonitorOptions::default())
    }

    pub fn start_with(
        exe: Option<PathBuf>,
        observe_log: bool,
        sink: EventSink,
        options: MonitorOptions,
    ) -> GameMonitor {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            target_gen: AtomicU64::new(1),
            polled_gen: AtomicU64::new(0),
            target: Mutex::new(Target { exe, observe_log }),
            wake: Condvar::new(),
            wake_lock: Mutex::new(false),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("yehan-game-monitor".into())
            .spawn(move || run(s, sink, options))
            .map_err(|e| tracing::error!("无法启动游戏监视线程：{e}"))
            .ok();
        GameMonitor { shared, thread }
    }

    /// Retarget after the install changed (takes effect on the next poll, which
    /// happens immediately). Clients already reported stay tracked until they end.
    pub fn set_target(&self, exe: Option<PathBuf>, observe_log: bool) {
        {
            let mut t = lock(&self.shared.target);
            *t = Target { exe, observe_log };
            self.shared.target_gen.fetch_add(1, Ordering::SeqCst);
        }
        self.poke();
    }

    /// Whether the background thread is alive.
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Ask the thread to stop and wait at most `timeout` for it. Unlike dropping, this
    /// can never hang the caller (exit and Windows logoff run on the UI thread).
    /// Returns whether the thread has ended.
    pub fn stop(mut self, timeout: Duration) -> bool {
        self.signal_stop();
        let Some(t) = self.thread.take() else {
            return true;
        };
        let deadline = Instant::now() + timeout;
        while !t.is_finished() {
            if Instant::now() >= deadline {
                return false; // detached; it ends after its current step
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = t.join();
        true
    }

    /// Handle to wait until the current target has been polled once.
    pub fn waiter(&self) -> MonitorWaiter {
        MonitorWaiter {
            gen: self.shared.target_gen.load(Ordering::SeqCst),
            shared: self.shared.clone(),
        }
    }

    fn signal_stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.poke();
    }

    fn poke(&self) {
        *lock(&self.shared.wake_lock) = true;
        self.shared.wake.notify_all();
    }
}

/// See [`GameMonitor::waiter`]. Holds no lock and does not keep the monitor alive.
pub struct MonitorWaiter {
    shared: Arc<Shared>,
    gen: u64,
}

impl MonitorWaiter {
    /// Block until a poll with the target has completed and its events were delivered.
    /// `false` on timeout or when the monitor stops.
    pub fn wait(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.shared.polled_gen.load(Ordering::SeqCst) >= self.gen {
                return true;
            }
            if self.shared.stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A poisoned lock only means some thread panicked; the plain data inside stays usable.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Deliver one event; a panicking sink must not end the monitor thread.
fn deliver(sink: &EventSink, event: ClientEvent) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(event))).is_err() {
        tracing::error!("处理游戏事件时出现内部错误，已继续监视");
    }
}

impl Drop for GameMonitor {
    fn drop(&mut self) {
        self.signal_stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(shared: Arc<Shared>, sink: EventSink, options: MonitorOptions) {
    let mut tracker = Tracker::default();
    while !shared.stop.load(Ordering::SeqCst) {
        let (exe, observe_log, gen) = {
            let t = lock(&shared.target);
            let gen = shared.target_gen.load(Ordering::SeqCst);
            (t.exe.clone(), t.observe_log, gen)
        };
        let listing = crate::process::snapshot();
        // Empty only when Windows failed to list (we run ourselves): no client has ended.
        if !listing.is_empty() {
            tracker.step(
                &crate::process::pick_games(&listing, exe.as_deref()),
                &|pid, started_at| crate::process::still_runs(&listing, pid, started_at),
                now_millis(),
                &mut |e| deliver(&sink, e),
            );
            shared.polled_gen.fetch_max(gen, Ordering::SeqCst);
        }
        for (pid, client) in &mut tracker.clients {
            // Known as soon as the client has opened its message window.
            let instance = || crate::window::client_instance(*pid);
            for stage in read_log(client, observe_log, instance, &options.classifier) {
                deliver(&sink, ClientEvent::Stage { pid: *pid, stage });
            }
        }
        // Sleep until the next poll, a retarget or stop.
        let mut woke = lock(&shared.wake_lock);
        if !*woke && !shared.stop.load(Ordering::SeqCst) {
            woke = match shared.wake.wait_timeout(woke, options.poll) {
                Ok((g, _)) => g,
                Err(e) => e.into_inner().0,
            };
        }
        *woke = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, started: Millis) -> ProcInfo {
        ProcInfo {
            pid,
            exe: PathBuf::from(r"C:\g\dwrg.exe"),
            started_at: Some(started),
        }
    }

    #[test]
    fn tracker_follows_several_clients() {
        let mut t = Tracker::default();
        let mut look = |procs: &[ProcInfo], now| {
            let mut ev = Vec::new();
            let runs = |pid, _| procs.iter().any(|p| p.pid == pid);
            t.step(procs, &runs, now, &mut |e| ev.push(e));
            ev
        };
        assert!(look(&[], 1_000).is_empty());
        assert_eq!(
            look(&[proc(7, 900)], 1_000),
            [ClientEvent::Appeared { pid: 7, since: 900 }]
        );
        assert!(look(&[proc(7, 900)], 2_000).is_empty(), "reported once");
        let mut unreadable = proc(9, 0);
        unreadable.started_at = None;
        assert_eq!(
            look(&[proc(7, 900), unreadable], 3_000),
            [ClientEvent::Appeared {
                pid: 9,
                since: 3_000
            }]
        );
        assert_eq!(look(&[proc(9, 0)], 4_000), [ClientEvent::Gone { pid: 7 }]);
        assert_eq!(look(&[], 5_000), [ClientEvent::Gone { pid: 9 }]);
        assert!(!t.clients.contains_key(&9));
    }

    #[test]
    fn the_log_of_a_client_found_late_is_the_past() {
        let mut t = Tracker::default();
        let runs = |_, _| true;
        t.step(&[], &runs, 0, &mut |_| {});
        t.step(
            &[proc(7, 99_000), proc(8, 1_000)],
            &runs,
            100_000,
            &mut |_| {},
        );
        assert!(!t.clients[&7].skip_old_log && t.clients[&8].skip_old_log);
    }

    #[test]
    fn each_client_has_its_own_log() {
        let c: StageClassifier = Arc::new(|_: &str| None);
        let client = |skip_old_log| Tracked {
            exe: PathBuf::from(r"D:\游戏 目录\dwrg.exe"),
            started_at: Some(5_000),
            skip_old_log,
            log: None,
        };
        let name = |i| log_of(&client(false), i, &c).unwrap().path().to_path_buf();
        assert_eq!(name(0), PathBuf::from(r"D:\游戏 目录\log.txt"));
        assert_eq!(name(1), PathBuf::from(r"D:\游戏 目录\log_inst1.txt"));
        assert!(!log_of(&client(false), 0, &c).unwrap().skip_existing);
        assert!(
            log_of(&client(true), 0, &c).unwrap().skip_existing,
            "old lines are the past"
        );
    }

    #[test]
    fn a_reused_pid_is_a_new_client() {
        let mut t = Tracker::default();
        t.step(&[proc(7, 900)], &|_, _| true, 1_000, &mut |_| {});
        let mut ev = Vec::new();
        let runs = |_, started_at| started_at == Some(5_000);
        t.step(&[proc(7, 5_000)], &runs, 6_000, &mut |e| ev.push(e));
        assert_eq!(
            ev,
            [
                ClientEvent::Gone { pid: 7 },
                ClientEvent::Appeared {
                    pid: 7,
                    since: 5_000
                }
            ]
        );
    }

    #[test]
    fn log_switched_on_again_starts_at_the_end() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("游戏 目录");
        std::fs::create_dir(&dir).unwrap();
        let log = dir.join("log.txt");
        let append = |line: &str| {
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log)
                .unwrap();
            std::io::Write::write_all(&mut f, line.as_bytes()).unwrap();
        };
        let c: StageClassifier = Arc::new(|line: &str| match line {
            "boot" => Some(ClientStage::Booting),
            "patch" => Some(ClientStage::Patching),
            "login" => Some(ClientStage::LoginPage),
            _ => None,
        });
        let client = || Tracked {
            exe: dir.join("dwrg.exe"),
            started_at: Some(now_millis()),
            skip_old_log: false,
            log: None,
        };
        append("boot\n");

        let mut seen = client();
        let mut look = |observe| read_log(&mut seen, observe, || Some(0), &c);
        assert_eq!(look(true), [ClientStage::Booting], "read from its start");
        assert!(look(false).is_empty());
        append("patch\n");
        assert!(look(true).is_empty(), "written meanwhile, no news");
        append("login\n");
        assert_eq!(look(true), [ClientStage::LoginPage]);

        let mut late = client();
        assert!(read_log(&mut late, false, || Some(0), &c).is_empty());
        assert!(read_log(&mut late, true, || Some(0), &c).is_empty());
    }

    #[test]
    fn a_client_stays_tracked_when_the_target_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("游戏 目录");
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join(crate::GAME_EXE);
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let mut child = crate::process::helper::start(&exe);
        let pid = child.id();

        let (tx, rx) = std::sync::mpsc::channel();
        // Only our own process: a real game may be running on this computer.
        let sink: EventSink = Box::new(move |e| match e {
            ClientEvent::Appeared { pid: p, .. } if p == pid => tx.send("appeared").unwrap(),
            ClientEvent::Gone { pid: p } if p == pid => tx.send("gone").unwrap(),
            _ => {}
        });
        let m = GameMonitor::start(Some(exe), false, sink);
        let polled = |m: &GameMonitor| assert!(m.waiter().wait(Duration::from_secs(10)));
        polled(&m);
        assert_eq!(rx.try_recv(), Ok("appeared"));
        for target in [Some(PathBuf::from(r"Z:\不存在\dwrg.exe")), None] {
            m.set_target(target, false);
            polled(&m);
            assert!(rx.try_recv().is_err(), "neither gone nor news");
        }
        m.set_target(Some(PathBuf::from(r"Z:\不存在\dwrg.exe")), false);
        polled(&m);
        crate::process::helper::end(&mut child);
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok("gone"));
        drop(m);
        tmp.close().unwrap();
    }

    #[test]
    fn waiter_sees_first_poll_and_stop_is_bounded() {
        let m = GameMonitor::start(
            Some(PathBuf::from(r"Z:\不存在\dwrg.exe")),
            false,
            Box::new(|_| {}),
        );
        assert!(m.waiter().wait(Duration::from_secs(5)));
        m.set_target(None, false);
        let w = m.waiter();
        assert!(w.wait(Duration::from_secs(5)));
        assert!(m.stop(Duration::from_secs(5)));
    }

    #[test]
    fn panicking_sink_is_contained() {
        let sink: EventSink = Box::new(|_| panic!("sink"));
        deliver(&sink, ClientEvent::Gone { pid: 1 });
    }

    #[test]
    fn monitor_stops_promptly_without_game() {
        let opts = MonitorOptions {
            poll: Duration::from_millis(50),
            classifier: Arc::new(|_: &str| None),
        };
        let m = GameMonitor::start_with(
            Some(PathBuf::from(r"Z:\不存在\dwrg.exe")),
            true,
            Box::new(|_| panic!("no events expected")),
            opts,
        );
        std::thread::sleep(Duration::from_millis(200));
        assert!(m.is_running());
        m.set_target(Some(PathBuf::from(r"Z:\另一个 目录\dwrg.exe")), false);
        let t0 = std::time::Instant::now();
        drop(m);
        assert!(t0.elapsed() < Duration::from_secs(2));
    }
}
