//! Process enumeration, image paths, creation times and exit.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, INFINITE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

use crate::util::{filetime_to_millis, from_wide, pathbuf_from_wide, same_path, OwnedHandle};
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

pub(crate) fn find_game_processes(exe: Option<&Path>) -> Vec<ProcInfo> {
    let mut out: Vec<ProcInfo> = snapshot()
        .into_iter()
        .filter(|(_, name)| name.eq_ignore_ascii_case(GAME_EXE))
        .filter_map(|(pid, name)| {
            let image = image_path(pid);
            match (exe, image) {
                (Some(want), Some(img)) if same_path(want, &img) => Some((pid, img)),
                (Some(want), None) if in_own_session(pid) => Some((pid, want.to_path_buf())),
                (Some(_), _) => None,
                (None, Some(img)) => Some((pid, img)),
                (None, None) => Some((pid, PathBuf::from(name))),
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

#[cfg(test)]
mod tests {
    use super::*;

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
