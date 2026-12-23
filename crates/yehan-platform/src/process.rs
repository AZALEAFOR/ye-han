//! Process enumeration, image paths, creation times and exit.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};

use crate::util::{filetime_to_millis, from_wide, pathbuf_from_wide, same_file, OwnedHandle};
use crate::{ProcInfo, GAME_EXE};
use yehan_core::contract::Millis;

/// (pid, executable file name) for every process visible to us.
pub(crate) fn snapshot() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    // SAFETY: plain snapshot request; the handle is owned and closed by OwnedHandle.
    let Some(snap) = OwnedHandle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
    else {
        return out;
    };
    // SAFETY: zeroed POD struct with dwSize set, as Process32FirstW requires.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: valid snapshot handle and correctly sized entry.
    let mut ok = unsafe { Process32FirstW(snap.raw(), &mut entry) };
    while ok != 0 {
        let name = from_wide(&entry.szExeFile).to_string_lossy().into_owned();
        out.push((entry.th32ProcessID, name));
        // SAFETY: as above.
        ok = unsafe { Process32NextW(snap.raw(), &mut entry) };
    }
    out
}

fn open_query(pid: u32) -> Option<OwnedHandle> {
    if pid == 0 {
        return None;
    }
    // SAFETY: limited-information access only; returned handle owned by OwnedHandle.
    OwnedHandle::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })
}

/// Full Win32 image path of `pid`.
pub(crate) fn image_path(pid: u32) -> Option<PathBuf> {
    let h = open_query(pid)?;
    let mut buf = vec![0u16; 32_768];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` u16s; the API writes at most that and updates `len`.
    let ok = unsafe {
        QueryFullProcessImageNameW(h.raw(), PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
    };
    (ok != 0 && len > 0).then(|| pathbuf_from_wide(&buf[..len as usize]))
}

/// Process creation time (Unix ms).
pub(crate) fn start_time(pid: u32) -> Option<Millis> {
    let h = open_query(pid)?;
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut c, mut e, mut k, mut u) = (zero, zero, zero, zero);
    // SAFETY: valid process handle and four writable FILETIMEs.
    let ok = unsafe { GetProcessTimes(h.raw(), &mut c, &mut e, &mut k, &mut u) };
    if ok == 0 {
        return None;
    }
    filetime_to_millis(&c)
}

fn session_of(pid: u32) -> Option<u32> {
    let mut id = 0u32;
    // SAFETY: valid out-pointer; the call needs no process handle.
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}

/// Same logon session as 夜函 (another Windows user's game is none of our business).
fn in_own_session(pid: u32) -> bool {
    let own = session_of(std::process::id());
    own.is_some() && session_of(pid) == own
}

/// The user a process runs as.
struct TokenOwner(Vec<u64>);

impl TokenOwner {
    fn of(pid: u32) -> Option<TokenOwner> {
        let process = open_query(pid)?;
        let mut token = std::ptr::null_mut();
        // SAFETY: valid process handle and out-pointer; the token is owned below.
        if unsafe { OpenProcessToken(process.raw(), TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        let token = OwnedHandle::new(token)?;
        // A TOKEN_USER and the longest SID (68 bytes) fit easily; u64s give the alignment.
        let mut buf = vec![0u64; 32];
        let bytes = std::mem::size_of_val(buf.as_slice()) as u32;
        let mut len = 0u32;
        // SAFETY: `buf` has `bytes` writable bytes.
        let ok = unsafe {
            GetTokenInformation(
                token.raw(),
                TokenUser,
                buf.as_mut_ptr().cast(),
                bytes,
                &mut len,
            )
        };
        (ok != 0).then_some(TokenOwner(buf))
    }

    fn same_as(&self, other: &TokenOwner) -> bool {
        // SAFETY: both buffers were filled with a TOKEN_USER whose SID pointer refers into
        // the same heap buffer, which has not moved and lives as long as `self` / `other`.
        unsafe {
            let sid = |o: &TokenOwner| (*o.0.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            EqualSid(sid(self), sid(other)) != 0
        }
    }
}

pub(crate) fn same_user(pid: u32) -> Option<bool> {
    let (own, other) = (TokenOwner::of(std::process::id())?, TokenOwner::of(pid)?);
    Some(own.same_as(&other))
}

/// Another process than this one runs this process's program file.
fn helper_running(own: &Path) -> bool {
    let name = own.file_name().unwrap_or_default().to_string_lossy();
    snapshot().iter().any(|(pid, other)| {
        *pid != std::process::id()
            && other.to_lowercase() == name.to_lowercase()
            && match image_path(*pid) {
                Some(image) => same_file(own, &image),
                None => in_own_session(*pid),
            }
    })
}

pub(crate) fn is_running(program: &Path) -> bool {
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    snapshot().iter().any(|(pid, other)| {
        other.to_lowercase() == name.to_lowercase()
            && image_path(*pid).is_some_and(|image| same_file(program, &image))
    })
}

pub(crate) fn wait_for_helpers(timeout: Duration) -> bool {
    let Ok(own) = std::env::current_exe() else {
        return false;
    };
    let begun = Instant::now();
    while helper_running(&own) {
        let left = timeout.saturating_sub(begun.elapsed());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
    true
}

/// Whether `pid` in `listing` still is the game client that started at `started_at`
/// (Windows gives the ids of ended processes to new ones).
pub(crate) fn still_runs(listing: &[(u32, String)], pid: u32, started_at: Option<Millis>) -> bool {
    listing
        .iter()
        .any(|(p, name)| *p == pid && name.eq_ignore_ascii_case(GAME_EXE))
        && match (started_at, start_time(pid)) {
            (Some(then), Some(now)) => then == now,
            _ => true,
        }
}

pub(crate) fn find_game_processes(exe: Option<&Path>) -> Vec<ProcInfo> {
    pick_games(&snapshot(), exe)
}

/// `find_game_processes` on a listing the caller already has.
pub(crate) fn pick_games(listing: &[(u32, String)], exe: Option<&Path>) -> Vec<ProcInfo> {
    let mut out: Vec<ProcInfo> = listing
        .iter()
        .filter(|(_, name)| name.eq_ignore_ascii_case(GAME_EXE))
        .filter_map(|&(pid, ref name)| {
            let image = image_path(pid);
            match (exe, image) {
                (Some(want), Some(img)) if same_file(want, &img) => Some((pid, img)),
                (Some(want), None) if in_own_session(pid) => Some((pid, want.to_path_buf())),
                (Some(_), _) => None,
                (None, Some(img)) => Some((pid, img)),
                (None, None) => Some((pid, PathBuf::from(name.as_str()))),
            }
        })
        .map(|(pid, exe)| ProcInfo {
            pid,
            exe,
            started_at: start_time(pid),
        })
        .collect();
    out.sort_by_key(|p| (p.started_at.unwrap_or(i64::MAX), p.pid));
    out
}

/// Block until `pid` has ended (immediately when it cannot be opened).
pub(crate) fn wait_for_exit(pid: u32) {
    // SAFETY: synchronise access only; returned handle owned by OwnedHandle.
    if let Some(h) = OwnedHandle::new(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) }) {
        // SAFETY: valid process handle.
        unsafe { WaitForSingleObject(h.raw(), INFINITE) };
    }
}

/// The test program itself, started again without a window, as a process to look at.
#[cfg(test)]
pub(crate) mod helper {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    const FLAG: &str = "YEHAN_TEST_HELPER";

    /// `exe`: the test program or a copy of it. Ends when its `Child` is dropped.
    pub(crate) fn start(exe: &Path) -> Child {
        Command::new(exe)
            .args(["--exact", "process::helper::stay_until_stdin_closes"])
            .env(FLAG, "1")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    /// Close the pipe the helper waits on and wait for its end.
    pub(crate) fn end(child: &mut Child) {
        drop(child.stdin.take());
        child.wait().unwrap();
    }

    #[test]
    fn stay_until_stdin_closes() {
        if std::env::var_os(FLAG).is_some() {
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_other_processes_of_this_program() {
        assert!(wait_for_helpers(Duration::ZERO));
        let mut child = helper::start(&std::env::current_exe().unwrap());
        assert!(!wait_for_helpers(Duration::from_millis(250)));
        assert_eq!(same_user(child.id()), Some(true));
        let waiting = std::thread::spawn(|| wait_for_helpers(Duration::from_secs(10)));
        helper::end(&mut child);
        assert!(waiting.join().unwrap());
        assert!(
            wait_for_helpers(Duration::ZERO),
            "gone although `child` holds a handle"
        );
    }

    #[test]
    fn users_are_compared() {
        assert_eq!(same_user(std::process::id()), Some(true));
        assert_eq!(same_user(0), None);
        // Windows' own services: another user, or not to be told without rights.
        for (pid, name) in snapshot() {
            if name.eq_ignore_ascii_case("services.exe") {
                assert_ne!(same_user(pid), Some(true));
            }
        }
    }

    #[test]
    fn a_reused_pid_is_another_process() {
        let me = std::process::id();
        let started = start_time(me).unwrap();
        let listing = [(me, "DWRG.exe".to_string())];
        assert!(still_runs(&listing, me, Some(started)));
        assert!(still_runs(&listing, me, None));
        assert!(!still_runs(&listing, me, Some(started - 1)));
        assert!(!still_runs(&[(me, "other.exe".into())], me, Some(started)));
        assert!(!still_runs(&[], me, Some(started)));
    }

    #[test]
    fn own_process_is_visible() {
        let me = std::process::id();
        assert!(snapshot().iter().any(|(pid, _)| *pid == me));
        let img = image_path(me).expect("own image path");
        assert!(img.is_file());
        let started = start_time(me).expect("own start time");
        assert!(started > 1_600_000_000_000);
        assert!(in_own_session(me));
    }
}
