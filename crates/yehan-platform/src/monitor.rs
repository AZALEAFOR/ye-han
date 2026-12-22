//! Game process monitor and read-only tailer of the client's own `log.txt`.
//!
//! One background thread polls about once per second. Log line *contents* are
//! never stored or logged: each line is classified and dropped immediately.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE,
};

use yehan_core::contract::{ClientStage, Millis};
use yehan_core::flow::ClientEvent;

use crate::util::now_millis;
use crate::ProcInfo;

/// Maps one log line to a stage. Production: `yehan_core::clientlog::classify_line`.
pub type StageClassifier = Arc<dyn Fn(&str) -> Option<ClientStage> + Send + Sync + 'static>;

/// Event sink shared with the monitor thread.
pub type EventSink = Box<dyn Fn(ClientEvent) + Send + Sync + 'static>;

/// Most bytes read from the log in one poll (the rest follows next poll).
const MAX_READ_PER_POLL: u64 = 4 * 1024 * 1024;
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

fn file_identity(f: &std::fs::File) -> Option<(u32, u64)> {
    // SAFETY: zeroed POD out struct.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `f` owns a valid file handle for the duration of the call.
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) };
    let index = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
    (ok != 0).then_some((info.dwVolumeSerialNumber, index))
}

// ───────────────────────────── process tracker ─────────────────────────────

struct Tracked {
    exe: PathBuf,
    started_at: Millis,
    /// Was running before the monitor's first look (夜函 did not see it start).
    preexisting: bool,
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
    fn step(&mut self, procs: &[ProcInfo], now: Millis, emit: &mut dyn FnMut(ClientEvent)) {
        let preexisting = !std::mem::replace(&mut self.looked, true);
        self.clients.retain(|pid, _| {
            let alive = procs.iter().any(|p| p.pid == *pid);
            if !alive {
                emit(ClientEvent::Gone { pid: *pid });
            }
            alive
        });
        for p in procs {
            self.clients.entry(p.pid).or_insert_with(|| {
                let started_at = p.started_at.unwrap_or(now);
                emit(ClientEvent::Appeared {
                    pid: p.pid,
                    since: started_at,
                });
                Tracked {
                    exe: p.exe.clone(),
                    started_at,
                    preexisting,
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
    if client.preexisting {
        log.restart_at_end();
    } else {
        let not_before = client.started_at.saturating_sub(2_000).max(0) as u64;
        log.restart(Some(
            SystemTime::UNIX_EPOCH + Duration::from_millis(not_before),
        ));
    }
    Some(log)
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
    /// happens immediately).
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
        let procs = crate::process::find_game_processes(exe.as_deref());
        tracker.step(&procs, now_millis(), &mut |e| deliver(&sink, e));
        for (pid, client) in &mut tracker.clients {
            if !observe_log {
                client.log = None;
                continue;
            }
            if client.log.is_none() {
                // Known as soon as the client has opened its message window.
                client.log = crate::window::client_instance(*pid)
                    .and_then(|instance| log_of(client, instance, &options.classifier));
            }
            for stage in client.log.iter_mut().flat_map(LogTailer::poll) {
                deliver(&sink, ClientEvent::Stage { pid: *pid, stage });
            }
        }
        shared.polled_gen.fetch_max(gen, Ordering::SeqCst);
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
            t.step(procs, now, &mut |e| ev.push(e));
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
    fn each_client_has_its_own_log() {
        let c: StageClassifier = Arc::new(|_: &str| None);
        let client = |preexisting| Tracked {
            exe: PathBuf::from(r"D:\游戏 目录\dwrg.exe"),
            started_at: 5_000,
            preexisting,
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
