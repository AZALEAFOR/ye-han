//! Process enumeration, image paths, creation times and the direct launch.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ELEVATION_REQUIRED, FILETIME};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
    CREATE_DEFAULT_ERROR_MODE, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
};

use crate::signature::{verify, SignatureVerdict};
use crate::util::{
    file_name_is, filetime_to_millis, from_wide, pathbuf_from_wide, same_path, wide, OwnedHandle,
};
use crate::{PlatformError, ProcInfo, Result, StartedBy, GAME_EXE};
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

pub(crate) fn launch_direct(exe: &Path) -> Result<StartedBy> {
    let meta = std::fs::metadata(exe).map_err(|_| PlatformError::GameMissing)?;
    if !meta.is_file() || !file_name_is(exe, GAME_EXE) {
        return Err(PlatformError::GameMissing);
    }
    if verify(exe) != SignatureVerdict::NetEase {
        return Err(PlatformError::Launch("游戏程序未通过网易签名校验".into()));
    }
    let dir = exe
        .parent()
        .ok_or_else(|| PlatformError::Launch("无法确定游戏目录".into()))?;
    let app = wide(exe);
    let mut cmdline = wide(format!("\"{}\"", exe.display()));
    let cwd = wide(dir);
    // SAFETY: zeroed POD with cb set, as CreateProcessW requires.
    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    // SAFETY: zeroed out-struct.
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: all strings are NUL-terminated and outlive the call; `cmdline` is a
    // mutable buffer as required; no handle inheritance; no console flags — the
    // target is a GUI program.
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(),
            cmdline.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_UNICODE_ENVIRONMENT | CREATE_DEFAULT_ERROR_MODE,
            std::ptr::null(),
            cwd.as_ptr(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 {
        // SAFETY: reads the thread's last error, set by the call directly above.
        if unsafe { GetLastError() } == ERROR_ELEVATION_REQUIRED {
            // `dwrg.exe` asks for administrator rights. Only the shell can show the
            // elevation prompt; the user decides there.
            crate::shell::start_elevated(exe, dir)?;
            return Ok(StartedBy::Elevation);
        }
        return Err(PlatformError::Launch(crate::util::last_error_text(
            "无法启动游戏程序",
        )));
    }
    // Close both handles immediately; we track the game by pid.
    drop(OwnedHandle::new(pi.hThread));
    drop(OwnedHandle::new(pi.hProcess));
    Ok(StartedBy::CreateProcess)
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

    #[test]
    fn launch_rejects_non_game() {
        let r = launch_direct(Path::new(r"C:\Windows\System32\notepad.exe"));
        assert!(matches!(r, Err(PlatformError::GameMissing)));
        let r = launch_direct(Path::new(r"Z:\不存在\dwrg.exe"));
        assert!(matches!(r, Err(PlatformError::GameMissing)));
    }
}
