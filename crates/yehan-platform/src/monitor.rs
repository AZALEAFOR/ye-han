//! Game process monitor and read-only tailer of the client's own `log.txt`.
//!
//! One background thread polls about once per second. Log line *contents* are
//! never stored or logged: each line is classified and dropped immediately.

use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE,
};

use yehan_core::contract::{ClientStage, GameEvent, Millis};

use crate::util::now_millis;
use crate::ProcInfo;

/// Maps one log line to a stage. Production: `yehan_core::clientlog::classify_line`.
pub type StageClassifier = Arc<dyn Fn(&str) -> Option<ClientStage> + Send + Sync + 'static>;

/// Event sink shared with the monitor thread.
pub type EventSink = Box<dyn Fn(GameEvent) + Send + Sync + 'static>;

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
        self.last_stage = None;
    }

    /// Read newly appended bytes and return the stage *changes* they produced.
    pub fn poll(&mut self) -> Vec<ClientStage> {
        let mut changes = Vec::new();
        let Ok(mut f) = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(&self.path)
        else {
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
        if self.file_id.is_none() {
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

#[derive(Clone, Debug)]
struct Tracked {
    pid: u32,
    exe: PathBuf,
    started_at: Millis,
    window_seen: bool,
}

/// Pure state machine turning process snapshots into `GameEvent`s.
#[derive(Default)]
pub(crate) struct Tracker {
    current: Option<Tracked>,
}

pub(crate) enum TrackerChange {
    None,
    Started { exe: PathBuf, started_at: Millis },
    Exited,
}

impl Tracker {
    pub(crate) fn current_exe(&self) -> Option<&Path> {
        self.current.as_ref().map(|t| t.exe.as_path())
    }

    pub(crate) fn step(
        &mut self,
        procs: &[ProcInfo],
        now: Millis,
        has_window: &dyn Fn(u32) -> bool,
        emit: &mut dyn FnMut(GameEvent),
    ) -> TrackerChange {
        if let Some(t) = &self.current {
            if !procs.iter().any(|p| p.pid == t.pid) {
                let ran = (now - t.started_at).max(0);
                emit(GameEvent::ProcessExited {
                    pid: t.pid,
                    at: now,
                    ran_for_ms: ran,
                });
                self.current = None;
                return TrackerChange::Exited;
            }
        }
        let mut change = TrackerChange::None;
        if self.current.is_none() {
            if let Some(p) = procs.first() {
                let at = p.started_at.unwrap_or(now);
                emit(GameEvent::ProcessStarted { pid: p.pid, at });
                self.current = Some(Tracked {
                    pid: p.pid,
                    exe: p.exe.clone(),
                    started_at: at,
                    window_seen: false,
                });
                change = TrackerChange::Started {
                    exe: p.exe.clone(),
                    started_at: at,
                };
            }
        }
        if let Some(t) = &mut self.current {
            if !t.window_seen && has_window(t.pid) {
                t.window_seen = true;
                emit(GameEvent::WindowShown {
                    pid: t.pid,
                    at: now,
                });
            }
        }
        change
    }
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
    target: Mutex<Target>,
    wake: Condvar,
    wake_lock: Mutex<bool>,
}

/// Background monitor: polls processes and tails the client log (if enabled),
/// invoking `sink` for every `GameEvent`. Stops (and joins) when dropped.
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
        if let Ok(mut t) = self.shared.target.lock() {
            *t = Target { exe, observe_log };
        }
        self.poke();
    }

    /// Whether the background thread is alive.
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    pub fn stop(self) {}

    fn poke(&self) {
        if let Ok(mut w) = self.shared.wake_lock.lock() {
            *w = true;
            self.shared.wake.notify_all();
        }
    }
}

impl Drop for GameMonitor {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.poke();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(shared: Arc<Shared>, sink: EventSink, options: MonitorOptions) {
    let mut tracker = Tracker::default();
    let mut tailer: Option<LogTailer> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        let (exe, observe_log) = match shared.target.lock() {
            Ok(t) => (t.exe.clone(), t.observe_log),
            Err(_) => break,
        };
        let procs = crate::process::find_game_processes(exe.as_deref());
        let now = now_millis();
        let mut emit = |e: GameEvent| sink(e);
        match tracker.step(&procs, now, &crate::window::has_visible_window, &mut emit) {
            TrackerChange::Started { exe, started_at } => {
                let log = exe.parent().map(crate::client_log_path);
                tailer = log.map(|p| {
                    let mut t = LogTailer::new(p, options.classifier.clone());
                    let nb = SystemTime::UNIX_EPOCH
                        + Duration::from_millis(started_at.saturating_sub(2_000).max(0) as u64);
                    t.restart(Some(nb));
                    t
                });
            }
            TrackerChange::Exited => tailer = None,
            TrackerChange::None => {}
        }
        if observe_log && tracker.current_exe().is_some() {
            if let Some(t) = tailer.as_mut() {
                for stage in t.poll() {
                    sink(GameEvent::Stage {
                        stage,
                        at: now_millis(),
                    });
                }
            }
        }
        // Sleep until the next poll, a retarget or stop.
        if let Ok(mut woke) = shared.wake_lock.lock() {
            if !*woke && !shared.stop.load(Ordering::SeqCst) {
                woke = match shared.wake.wait_timeout(woke, options.poll) {
                    Ok((g, _)) => g,
                    Err(_) => break,
                };
            }
            *woke = false;
        }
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
    fn tracker_emits_start_window_exit() {
        let mut t = Tracker::default();
        let mut ev = Vec::new();
        let no_win = |_: u32| false;
        let win = |_: u32| true;
        t.step(&[], 1_000, &no_win, &mut |e| ev.push(e));
        assert!(ev.is_empty());
        t.step(&[proc(7, 900)], 1_000, &no_win, &mut |e| ev.push(e));
        assert_eq!(ev, vec![GameEvent::ProcessStarted { pid: 7, at: 900 }]);
        t.step(&[proc(7, 900)], 2_000, &win, &mut |e| ev.push(e));
        t.step(&[proc(7, 900)], 3_000, &win, &mut |e| ev.push(e));
        assert_eq!(ev[1], GameEvent::WindowShown { pid: 7, at: 2_000 });
        assert_eq!(ev.len(), 2, "window reported once");
        t.step(&[], 5_000, &win, &mut |e| ev.push(e));
        assert_eq!(
            ev[2],
            GameEvent::ProcessExited {
                pid: 7,
                at: 5_000,
                ran_for_ms: 4_100
            }
        );
        t.step(&[proc(9, 6_000)], 6_000, &no_win, &mut |e| ev.push(e));
        assert_eq!(ev[3], GameEvent::ProcessStarted { pid: 9, at: 6_000 });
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
