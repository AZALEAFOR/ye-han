//! Process tracking: Toolhelp snapshots, pid→parent map, watched tree.
//!
//! PID reuse: every process is identified by (pid, creation time). A child is only
//! attributed to a parent whose creation time is not later than the child's, so a
//! recycled parent PID cannot drag an unrelated process into the tree (or out of it).
//! Between two polls a PID that vanished and reappeared is detected by a change of
//! image name or parent PID; such an entry is treated as exit + new process.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::pe::{read_subsystem, Subsystem};
use crate::util::{filetime_u64, glob_match, wide_to_string};

/// Image names that are consoles, console hosts or script hosts.
pub const CONSOLE_IMAGES: &[&str] = &[
    "cmd.exe",
    "conhost.exe",
    "powershell.exe",
    "powershell_ise.exe",
    "pwsh.exe",
    "openconsole.exe",
    "windowsterminal.exe",
    "wt.exe",
    "wscript.exe",
    "cscript.exe",
    "mshta.exe",
];

pub fn is_console_image(name: &str) -> bool {
    let n = name.to_lowercase();
    CONSOLE_IMAGES.iter().any(|c| *c == n)
}

#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    /// FILETIME of creation, 0 if it could not be read (exited or access denied).
    pub create: u64,
    pub name: String,
    pub path: Option<String>,
    pub in_tree: bool,
    pub root: bool,
    pub ignored: bool,
}

pub struct SnapEntry {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

pub fn snapshot() -> Result<Vec<SnapEntry>, String> {
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err(format!(
                "CreateToolhelp32Snapshot failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut out = Vec::with_capacity(512);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(h, &mut e) != 0;
        while ok {
            out.push(SnapEntry {
                pid: e.th32ProcessID,
                ppid: e.th32ParentProcessID,
                name: wide_to_string(&e.szExeFile),
            });
            ok = Process32NextW(h, &mut e) != 0;
        }
        CloseHandle(h);
        Ok(out)
    }
}

/// (creation FILETIME, full image path) via PROCESS_QUERY_LIMITED_INFORMATION.
pub fn query_process(pid: u32) -> (u64, Option<String>) {
    if pid == 0 || pid == 4 {
        return (0, None);
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return (0, None);
        }
        let mut c: FILETIME = std::mem::zeroed();
        let mut x: FILETIME = std::mem::zeroed();
        let mut k: FILETIME = std::mem::zeroed();
        let mut u: FILETIME = std::mem::zeroed();
        let create = if GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u) != 0 {
            filetime_u64(&c)
        } else {
            0
        };
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let path =
            if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 {
                Some(String::from_utf16_lossy(&buf[..len as usize]))
            } else {
                None
            };
        CloseHandle(h);
        (create, path)
    }
}

pub enum ProcEvent {
    Start(Proc),
    Exit(Proc),
}

pub struct Tracker {
    watch: Vec<String>,
    pub live: HashMap<u32, Proc>,
    exited: HashMap<u32, Proc>,
    ignored: HashSet<u32>,
    subsystems: HashMap<String, Option<Subsystem>>,
}

impl Tracker {
    /// Takes the baseline snapshot. `self_pid` and its ancestor chain (the shell that
    /// launched the sentinel, the terminal, …) are excluded from the watched tree.
    pub fn new(watch: Vec<String>, self_pid: u32) -> Result<Self, String> {
        let snap = snapshot()?;
        let mut t = Tracker {
            watch,
            live: HashMap::new(),
            exited: HashMap::new(),
            ignored: HashSet::new(),
            subsystems: HashMap::new(),
        };
        let mut procs: Vec<Proc> = snap
            .into_iter()
            .map(|e| {
                let (create, path) = query_process(e.pid);
                Proc {
                    pid: e.pid,
                    ppid: e.ppid,
                    create,
                    name: e.name,
                    path,
                    in_tree: false,
                    root: false,
                    ignored: false,
                }
            })
            .collect();
        // Own ancestor chain, honouring creation order.
        let by_pid: HashMap<u32, (u32, u64)> =
            procs.iter().map(|p| (p.pid, (p.ppid, p.create))).collect();
        let mut cur = self_pid;
        t.ignored.insert(cur);
        while let Some(&(ppid, create)) = by_pid.get(&cur) {
            match by_pid.get(&ppid) {
                Some(&(_, pc))
                    if ppid != 0 && ppid != cur && (pc == 0 || create == 0 || pc <= create) =>
                {
                    if !t.ignored.insert(ppid) {
                        break;
                    }
                    cur = ppid;
                }
                _ => break,
            }
        }
        procs.sort_by_key(|p| p.create);
        for mut p in procs {
            t.classify(&mut p);
            t.live.insert(p.pid, p);
        }
        Ok(t)
    }

    pub fn ignored_pids(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.ignored.iter().copied().collect();
        v.sort();
        v
    }

    fn classify(&self, p: &mut Proc) {
        p.ignored = self.ignored.contains(&p.pid);
        if p.ignored {
            return;
        }
        p.root = self.watch.iter().any(|w| glob_match(w, &p.name));
        let parent = self
            .live
            .get(&p.ppid)
            .or_else(|| self.exited.get(&p.ppid))
            .filter(|par| {
                par.pid != p.pid && (par.create == 0 || p.create == 0 || par.create <= p.create)
            });
        p.in_tree = p.root
            || parent
                .map(|par| par.in_tree && !par.ignored)
                .unwrap_or(false);
    }

    /// Diffs a fresh snapshot against the live map.
    pub fn apply(&mut self, snap: Vec<SnapEntry>) -> Vec<ProcEvent> {
        let mut events = Vec::new();
        let mut seen: HashSet<u32> = HashSet::with_capacity(snap.len());
        let mut fresh: Vec<Proc> = Vec::new();
        for e in snap {
            seen.insert(e.pid);
            if let Some(old) = self.live.get(&e.pid) {
                if old.ppid == e.ppid && old.name == e.name {
                    continue;
                }
                // PID reused between polls.
                let old = self.live.remove(&e.pid).unwrap();
                self.exited.insert(old.pid, old.clone());
                events.push(ProcEvent::Exit(old));
            }
            let (create, path) = query_process(e.pid);
            fresh.push(Proc {
                pid: e.pid,
                ppid: e.ppid,
                create,
                name: e.name,
                path,
                in_tree: false,
                root: false,
                ignored: false,
            });
        }
        let gone: Vec<u32> = self
            .live
            .keys()
            .filter(|pid| !seen.contains(pid))
            .copied()
            .collect();
        // New processes first (a parent may exit in the same interval its child starts).
        fresh.sort_by_key(|p| p.create);
        for mut p in fresh {
            self.classify(&mut p);
            self.live.insert(p.pid, p.clone());
            events.push(ProcEvent::Start(p));
        }
        for pid in gone {
            if let Some(old) = self.live.remove(&pid) {
                self.exited.insert(pid, old.clone());
                events.push(ProcEvent::Exit(old));
            }
        }
        events
    }

    pub fn get(&self, pid: u32) -> Option<&Proc> {
        self.live.get(&pid).or_else(|| self.exited.get(&pid))
    }

    pub fn subsystem_of(&mut self, path: &str) -> Option<Subsystem> {
        if let Some(s) = self.subsystems.get(path) {
            return *s;
        }
        let s = read_subsystem(&PathBuf::from(path)).ok();
        self.subsystems.insert(path.to_string(), s);
        s
    }
}
