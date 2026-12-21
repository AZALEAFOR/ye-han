//! `record` mode: window-event hooks + 5 ms process poller, written as JSON lines.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::Threading::{
    CreateWaitableTimerExW, GetCurrentProcessId, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetAncestor, GetClassNameW, GetMessageW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, KillTimer, PostQuitMessage, SetTimer,
    TranslateMessage, CHILDID_SELF, EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_FOREGROUND, GA_ROOT, MSG, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_TIMER,
};

use crate::pe::Subsystem;
use crate::procs::{is_console_image, snapshot, Proc, ProcEvent, Tracker};
use crate::util::{glob_match, utc_now, wide_to_string, Clock};

/// Window classes that are console windows (conhost, Windows Terminal, ConPTY).
pub const CONSOLE_CLASSES: &[&str] = &[
    "ConsoleWindowClass",
    "CASCADIA_HOSTING_WINDOW_CLASS",
    "PseudoConsoleWindow",
];

pub struct Opts {
    pub watch: Vec<String>,
    pub third_party: Vec<String>,
    pub seconds: f64,
    pub out: PathBuf,
    pub stop_file: Option<PathBuf>,
    pub ready_file: Option<PathBuf>,
    pub strict: bool,
    pub poll_ms: u64,
}

struct WinInfo {
    class: String,
    pid: u32,
    first_ms: f64,
    category: &'static str,
}

#[derive(Default)]
struct Counts {
    window_events: u64,
    windows_gone: u64,
    proc_starts: u64,
    proc_exits: u64,
    tree_starts: u64,
    violations: u64,
    foreign_console: u64,
    third_party_console: u64,
    polls: u64,
    max_gap_ms: f64,
    sum_gap_ms: f64,
    sum_snap_ms: f64,
    max_snap_ms: f64,
}

struct Inner {
    clock: Clock,
    tracker: Tracker,
    third_party: Vec<String>,
    third: HashMap<u32, u64>, // pid -> creation time of third-party subtree members
    out: BufWriter<File>,
    windows: HashMap<isize, WinInfo>,
    counts: Counts,
    strict: bool,
    last_poll_ms: Option<f64>,
}

static STATE: OnceLock<Arc<Mutex<Inner>>> = OnceLock::new();

impl Inner {
    fn emit(&mut self, mut v: Value) {
        if let Some(o) = v.as_object_mut() {
            o.insert("t_ms".into(), json!(self.clock.ms()));
            o.insert("utc".into(), json!(utc_now()));
        }
        let _ = serde_json::to_writer(&mut self.out, &v);
        let _ = self.out.write_all(b"\n");
    }

    fn violation(&mut self, kind: &str, mut detail: Value) {
        self.counts.violations += 1;
        detail["type"] = json!("violation");
        detail["kind"] = json!(kind);
        eprintln!("[VIOLATION] {kind} {}", detail);
        self.emit(detail);
    }

    fn is_third(&self, p: &Proc) -> bool {
        if self.third_party.iter().any(|g| glob_match(g, &p.name)) {
            return true;
        }
        match self.third.get(&p.ppid) {
            Some(&pc) => pc == 0 || p.create == 0 || pc <= p.create,
            None => false,
        }
    }

    /// "tree" | "third_party" | "ignored" | "foreign"
    fn category(&self, pid: u32) -> &'static str {
        match self.tracker.get(pid) {
            Some(p) if self.third.contains_key(&pid) && p.in_tree => "third_party",
            Some(p) if p.in_tree => "tree",
            Some(p) if p.ignored => "ignored",
            _ => "foreign",
        }
    }

    fn handle_procs(&mut self, evs: Vec<ProcEvent>) {
        for ev in evs {
            match ev {
                ProcEvent::Start(p) => {
                    self.counts.proc_starts += 1;
                    let third = p.in_tree && self.is_third(&p);
                    if third {
                        self.third.insert(p.pid, p.create);
                    }
                    let cat = if third {
                        "third_party"
                    } else if p.in_tree {
                        "tree"
                    } else {
                        "foreign"
                    };
                    let rec = json!({
                        "type": "process_start", "pid": p.pid, "ppid": p.ppid, "name": p.name,
                        "path": p.path, "create_filetime": p.create, "category": cat, "watch_root": p.root,
                    });
                    self.emit(rec.clone());
                    if !p.in_tree {
                        continue;
                    }
                    self.counts.tree_starts += 1;
                    let console = is_console_image(&p.name);
                    let sub = p
                        .path
                        .clone()
                        .and_then(|path| self.tracker.subsystem_of(&path));
                    if third {
                        if console || sub == Some(Subsystem::Cui) {
                            self.counts.third_party_console += 1;
                            let mut r = rec.clone();
                            r["type"] = json!("third_party_console");
                            r["subsystem"] = json!(sub.map(|s| s.label()));
                            self.emit(r);
                        }
                    } else if console {
                        self.violation("console_process", rec);
                    } else if sub == Some(Subsystem::Cui) {
                        let mut r = rec;
                        r["subsystem"] = json!("CUI");
                        self.violation("cui_process", r);
                    } else if sub.is_none() {
                        let mut r = rec;
                        r["type"] = json!("warning");
                        r["kind"] = json!("subsystem_unknown");
                        self.emit(r);
                    }
                }
                ProcEvent::Exit(p) => {
                    self.counts.proc_exits += 1;
                    let cat = self.category(p.pid);
                    self.emit(json!({"type": "process_exit", "pid": p.pid, "name": p.name, "category": cat}));
                }
            }
        }
    }

    fn poll_now(&mut self) {
        if let Ok(snap) = snapshot() {
            let evs = self.tracker.apply(snap);
            self.handle_procs(evs);
        }
    }

    fn on_window(&mut self, event: u32, hwnd: HWND, tick: u32) {
        let key = hwnd as isize;
        let hex = format!("0x{:X}", key);
        if event == EVENT_OBJECT_DESTROY {
            if let Some(w) = self.windows.remove(&key) {
                self.counts.window_events += 1;
                let life = self.clock.ms() - w.first_ms;
                self.emit(
                    json!({"type": "window", "event": "destroy", "hwnd": hex, "class": w.class,
                    "pid": w.pid, "category": w.category, "lifetime_ms": life, "tick": tick}),
                );
            }
            return;
        }
        unsafe {
            if IsWindow(hwnd) == 0 {
                // Gone before the out-of-context event was processed: nothing can be read.
                if event != EVENT_SYSTEM_FOREGROUND {
                    self.counts.windows_gone += 1;
                    self.emit(json!({"type": "window_gone", "event": event_name(event), "hwnd": hex, "tick": tick}));
                }
                return;
            }
            if GetAncestor(hwnd, GA_ROOT) != hwnd {
                return;
            }
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 && self.tracker.get(pid).is_none() {
                // The window beat the 5 ms poller: refresh now so attribution is right.
                self.poll_now();
            }
            let mut cbuf = [0u16; 256];
            let n = GetClassNameW(hwnd, cbuf.as_mut_ptr(), cbuf.len() as i32);
            let class = if n > 0 {
                wide_to_string(&cbuf[..n as usize])
            } else {
                String::new()
            };
            let visible = IsWindowVisible(hwnd) != 0;
            let mut rc: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut rc);
            let proc_ = self.tracker.get(pid).cloned();
            let mut cat = self.category(pid);
            // conhost/OpenConsole report their own pid on some builds: attribute via parent.
            if cat == "foreign" {
                if let Some(p) = &proc_ {
                    if matches!(
                        p.name.to_lowercase().as_str(),
                        "conhost.exe" | "openconsole.exe"
                    ) {
                        let pc = self.category(p.ppid);
                        if pc == "tree" || pc == "third_party" {
                            cat = pc;
                        }
                    }
                }
            }
            let image = proc_.as_ref().and_then(|p| p.path.clone());
            let name = proc_.as_ref().map(|p| p.name.clone());
            let title = if cat == "tree" || cat == "third_party" {
                let mut tbuf = [0u16; 512];
                let tn = GetWindowTextW(hwnd, tbuf.as_mut_ptr(), tbuf.len() as i32);
                Some(wide_to_string(&tbuf[..tn.max(0) as usize]))
            } else {
                None
            };
            let rec = json!({
                "type": "window", "event": event_name(event), "hwnd": hex, "class": class,
                "pid": pid, "tid": tid, "name": name, "image": image, "category": cat,
                "visible": visible, "rect": [rc.left, rc.top, rc.right, rc.bottom],
                "title": title, "tick": tick,
            });
            self.counts.window_events += 1;
            self.emit(rec.clone());
            if event != EVENT_SYSTEM_FOREGROUND {
                self.windows.entry(key).or_insert(WinInfo {
                    class: class.clone(),
                    pid,
                    first_ms: self.clock.ms(),
                    category: cat,
                });
            }

            let console_class = CONSOLE_CLASSES.iter().any(|c| *c == class);
            let new_window = event == EVENT_OBJECT_CREATE || event == EVENT_OBJECT_SHOW;
            match cat {
                "tree" => {
                    if console_class {
                        self.violation("console_window", rec);
                    } else if let Some(path) = image {
                        if self.tracker.subsystem_of(&path) == Some(Subsystem::Cui) {
                            self.violation("cui_window", rec);
                        }
                    }
                }
                "third_party" if console_class => {
                    self.counts.third_party_console += 1;
                    let mut r = rec;
                    r["type"] = json!("third_party_console");
                    self.emit(r);
                }
                "foreign" if console_class && new_window => {
                    self.counts.foreign_console += 1;
                    if self.strict {
                        self.violation("foreign_console_window", rec);
                    } else {
                        let mut r = rec;
                        r["type"] = json!("foreign_console_window");
                        eprintln!("[REVIEW] console window outside the watched tree: {}", r);
                        self.emit(r);
                    }
                }
                _ => {}
            }
        }
    }
}

fn event_name(e: u32) -> &'static str {
    match e {
        EVENT_OBJECT_CREATE => "create",
        EVENT_OBJECT_SHOW => "show",
        EVENT_OBJECT_DESTROY => "destroy",
        EVENT_SYSTEM_FOREGROUND => "foreground",
        _ => "other",
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    tick: u32,
) {
    if hwnd.is_null() || id_object != OBJID_WINDOW || id_child != CHILDID_SELF as i32 {
        return;
    }
    if let Some(st) = STATE.get() {
        if let Ok(mut g) = st.lock() {
            g.on_window(event, hwnd, tick);
        }
    }
}

pub fn run(opts: Opts) -> Result<u64, String> {
    if let Some(sf) = &opts.stop_file {
        if sf.exists() {
            return Err(format!(
                "stop file already exists: {} (remove it first)",
                sf.display()
            ));
        }
    }
    let file = File::create(&opts.out)
        .map_err(|e| format!("cannot create {}: {e}", opts.out.display()))?;
    let self_pid = unsafe { GetCurrentProcessId() };
    let clock = Clock::new();
    let tracker = Tracker::new(opts.watch.clone(), self_pid)?;
    let mut inner = Inner {
        clock,
        tracker,
        third_party: opts.third_party.clone(),
        third: HashMap::new(),
        out: BufWriter::new(file),
        windows: HashMap::new(),
        counts: Counts::default(),
        strict: opts.strict,
        last_poll_ms: None,
    };
    let ignored = inner.tracker.ignored_pids();
    let ign_names: Vec<String> = ignored
        .iter()
        .map(|p| {
            inner
                .tracker
                .get(*p)
                .map(|x| x.name.clone())
                .unwrap_or_default()
        })
        .collect();
    inner.emit(json!({
        "type": "start", "tool": "window-sentinel", "version": env!("CARGO_PKG_VERSION"),
        "watch": opts.watch, "third_party": opts.third_party, "seconds": opts.seconds,
        "strict": opts.strict, "poll_ms": opts.poll_ms, "self_pid": self_pid,
        "ignored_pids": ignored, "ignored_names": ign_names,
        "baseline_processes": inner.tracker.live.len(),
    }));
    // Already-running members of the watched tree.
    let mut pre: Vec<Proc> = inner
        .tracker
        .live
        .values()
        .filter(|p| p.in_tree)
        .cloned()
        .collect();
    pre.sort_by_key(|p| p.create);
    for p in pre {
        let third = inner.is_third(&p);
        if third {
            inner.third.insert(p.pid, p.create);
        }
        inner.emit(
            json!({"type": "baseline_tree_process", "pid": p.pid, "ppid": p.ppid, "name": p.name,
            "path": p.path, "category": if third { "third_party" } else { "tree" }}),
        );
    }
    let state = Arc::new(Mutex::new(inner));
    STATE
        .set(state.clone())
        .map_err(|_| "state already initialised".to_string())?;

    unsafe { timeBeginPeriod(1) };
    let stop = Arc::new(AtomicBool::new(false));
    let poller = {
        let state = state.clone();
        let stop = stop.clone();
        let period = Duration::from_millis(opts.poll_ms);
        std::thread::spawn(move || {
            let timer = HrTimer::new();
            while !stop.load(Ordering::Relaxed) {
                let t0 = std::time::Instant::now();
                if let Ok(snap) = snapshot() {
                    let snap_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    let mut g = state.lock().unwrap();
                    g.counts.sum_snap_ms += snap_ms;
                    if snap_ms > g.counts.max_snap_ms {
                        g.counts.max_snap_ms = snap_ms;
                    }
                    let evs = g.tracker.apply(snap);
                    g.handle_procs(evs);
                    let now = g.clock.ms();
                    if let Some(last) = g.last_poll_ms {
                        let gap = now - last;
                        g.counts.sum_gap_ms += gap;
                        if gap > g.counts.max_gap_ms {
                            g.counts.max_gap_ms = gap;
                        }
                    }
                    g.counts.polls += 1;
                    g.last_poll_ms = Some(now);
                }
                // Fixed cadence: sleep only what is left of the period after snapshot + diff.
                if let Some(rest) = period.checked_sub(t0.elapsed()) {
                    hr_sleep(&timer, rest);
                } else {
                    std::thread::yield_now();
                }
            }
        })
    };

    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let (h1, h2) = unsafe {
        (
            SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_SHOW,
                std::ptr::null_mut(),
                Some(win_event_proc),
                0,
                0,
                flags,
            ),
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(win_event_proc),
                0,
                0,
                flags,
            ),
        )
    };
    if h1.is_null() || h2.is_null() {
        stop.store(true, Ordering::Relaxed);
        let _ = poller.join();
        return Err("SetWinEventHook failed".into());
    }
    if let Some(rf) = &opts.ready_file {
        let _ = std::fs::write(rf, b"ready\n");
    }
    eprintln!(
        "window-sentinel: recording (watch={:?}, {}s, out={}); ignoring own pid {} and its launchers {:?}",
        opts.watch,
        opts.seconds,
        opts.out.display(),
        self_pid,
        ignored
    );

    let deadline_ms = opts.seconds * 1000.0;
    let mut stop_reason = "timeout";
    unsafe {
        let timer = SetTimer(std::ptr::null_mut(), 0, 20, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER && msg.hwnd.is_null() {
                let mut g = state.lock().unwrap();
                let _ = g.out.flush();
                if g.clock.ms() >= deadline_ms {
                    PostQuitMessage(0);
                } else if opts.stop_file.as_ref().map(|p| p.exists()).unwrap_or(false) {
                    stop_reason = "stop_file";
                    PostQuitMessage(0);
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(std::ptr::null_mut(), timer);
        UnhookWinEvent(h1);
        UnhookWinEvent(h2);
    }
    stop.store(true, Ordering::Relaxed);
    let _ = poller.join();
    unsafe { timeEndPeriod(1) };

    let mut g = state.lock().unwrap();
    g.poll_now();
    let c = &g.counts;
    let avg = if c.polls > 1 {
        c.sum_gap_ms / (c.polls - 1) as f64
    } else {
        0.0
    };
    let summary = json!({
        "type": "end", "reason": stop_reason,
        "violations": c.violations, "foreign_console_windows": c.foreign_console,
        "third_party_console": c.third_party_console,
        "window_events": c.window_events, "windows_gone_before_read": c.windows_gone,
        "process_starts": c.proc_starts, "process_exits": c.proc_exits, "tree_process_starts": c.tree_starts,
        "polls": c.polls, "poll_gap_avg_ms": r3(avg), "poll_gap_max_ms": r3(c.max_gap_ms),
        "snapshot_avg_ms": r3(if c.polls > 0 { c.sum_snap_ms / c.polls as f64 } else { 0.0 }), "snapshot_max_ms": r3(c.max_snap_ms),
    });
    let violations = c.violations;
    g.emit(summary.clone());
    g.out.flush().map_err(|e| format!("flush: {e}"))?;
    eprintln!("window-sentinel: done: {}", summary);
    Ok(violations)
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// High-resolution waitable timer (Windows 10 1803+); falls back to `thread::sleep`,
/// whose granularity is the system timer tick (often 15.6 ms).
struct HrTimer(HANDLE);
unsafe impl Send for HrTimer {}

impl HrTimer {
    fn new() -> Self {
        let h = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(),
                std::ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };
        HrTimer(h)
    }
}

impl Drop for HrTimer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn hr_sleep(t: &HrTimer, d: Duration) {
    if !t.0.is_null() {
        let due: i64 = -((d.as_nanos() / 100) as i64); // relative, 100 ns units
        unsafe {
            if SetWaitableTimer(t.0, &due, 0, None, std::ptr::null(), 0) != 0 {
                WaitForSingleObject(t.0, INFINITE);
                return;
            }
        }
    }
    std::thread::sleep(d);
}
