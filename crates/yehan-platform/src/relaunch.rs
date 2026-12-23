//! Watching a new version of 夜函 come up, and telling Windows about it.

use std::ffi::OsStr;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::Child;
use std::time::Duration;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows_sys::Win32::System::Threading::{
    CreateEventW, OpenEventW, OpenProcess, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    EVENT_MODIFY_STATE, PROCESS_SYNCHRONIZE,
};
use windows_sys::Win32::UI::Shell::{
    SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_IDLIST,
    SHCNF_PATHW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::util::{reg_string, same_file, wide, OwnedHandle};
use crate::Opening;

/// A named event of this logon session.
pub struct Signal(OwnedHandle);

fn full_name(name: &str) -> Vec<u16> {
    wide(format!(r"Local\{name}"))
}

impl Signal {
    pub fn create(name: &str) -> Option<Signal> {
        // SAFETY: NUL-terminated name; the returned handle is owned.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, full_name(name).as_ptr()) };
        OwnedHandle::new(event).map(Signal)
    }

    /// Raise the signal somebody else has created.
    pub fn raise(name: &str) -> bool {
        // SAFETY: NUL-terminated name; the returned handle is owned.
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, full_name(name).as_ptr()) };
        // SAFETY: valid event handle with the right to set it.
        OwnedHandle::new(event).is_some_and(|e| unsafe { SetEvent(e.raw()) } != 0)
    }

    /// Wait until `program` raises the signal or ends.
    pub fn wait(&self, program: &Child, patience: Duration) -> Opening {
        // The signal first: whoever raised it and has ended since did work.
        let handles = [self.0.raw(), program.as_raw_handle() as HANDLE];
        let ms = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: two valid handles that live until the call returns.
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, ms) } {
            WAIT_OBJECT_0 => Opening::Works,
            n if n == WAIT_OBJECT_0 + 1 => Opening::Ended,
            _ => Opening::Silent,
        }
    }
}

pub(crate) fn wait_for_exit_within(pid: u32, patience: Duration) -> bool {
    // SAFETY: synchronise access only; returned handle owned by OwnedHandle.
    let Some(h) = OwnedHandle::new(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) }) else {
        return true;
    };
    let ms = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: valid process handle.
    unsafe { WaitForSingleObject(h.raw(), ms) == WAIT_OBJECT_0 }
}

pub(crate) fn let_come_forward(pid: u32) {
    // SAFETY: plain call.
    unsafe { AllowSetForegroundWindow(pid) };
}

pub(crate) fn program_changed(program: &Path) {
    let path = wide(program.as_os_str());
    // SAFETY: a NUL-terminated path for SHCNF_PATHW, no items for SHCNE_ASSOCCHANGED.
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM as i32,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            path.as_ptr().cast(),
            std::ptr::null(),
        );
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}

const INSTALLED_PROGRAMS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const VERSION: &str = "DisplayVersion";

pub(crate) fn note_installed_version(product: &str, program: &Path, version: &str) -> bool {
    note_in(
        &format!(r"{INSTALLED_PROGRAMS}\{product}"),
        program,
        version,
    )
}

fn note_in(key: &str, program: &Path, version: &str) -> bool {
    let read = |value| reg_string(HKEY_CURRENT_USER, key, Some(value));
    let (Some(dir), Some(noted)) = (read("InstallLocation"), read(VERSION)) else {
        return false;
    };
    let ours = program
        .parent()
        .is_some_and(|d| same_file(d, Path::new(dir.trim_matches('"'))));
    if !ours || noted == version {
        return false;
    }
    let (key, value, data) = (wide(key), wide(VERSION), wide(OsStr::new(version)));
    // SAFETY: NUL-terminated strings; the size counts the bytes of `data` with its NUL.
    let rc = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    rc == ERROR_SUCCESS
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Registry::RegDeleteTreeW;

    use super::*;
    use crate::process::helper;

    #[test]
    fn a_program_is_watched_until_it_reports_or_ends() {
        let name = format!("yehan-test-{}", std::process::id());
        assert!(!Signal::raise(&name), "nobody waits for it");
        let signal = Signal::create(&name).unwrap();
        // A copy: another test counts the processes of the test program itself.
        let tmp = tempfile::tempdir().unwrap();
        let program = tmp.path().join("另一个 程序.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let mut child = helper::start(&program);
        let soon = Duration::from_millis(100);
        assert_eq!(signal.wait(&child, soon), Opening::Silent);
        assert!(!wait_for_exit_within(child.id(), soon));
        helper::end(&mut child);
        assert_eq!(signal.wait(&child, soon), Opening::Ended);
        assert!(wait_for_exit_within(child.id(), soon));
        assert!(Signal::raise(&name));
        assert_eq!(signal.wait(&child, soon), Opening::Works);
    }

    #[test]
    fn only_the_installed_program_notes_its_version() {
        let key = format!(r"Software\yehan-test-{}", std::process::id());
        let set = |value: &str, text: &str| {
            let (key, value, data) = (wide(&key), wide(value), wide(text));
            // SAFETY: as in `note_in`.
            let rc = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    value.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                )
            };
            assert_eq!(rc, ERROR_SUCCESS);
        };
        let program = Path::new(r"C:\装 在这里\yehan.exe");
        assert!(!note_in(&key, program, "1.0.1"), "not installed");
        set("InstallLocation", r#""C:\装 在这里""#);
        set(VERSION, "1.0.0");
        assert!(!note_in(&key, Path::new(r"D:\别处\yehan.exe"), "1.0.1"));
        assert!(note_in(&key, program, "1.0.1"));
        assert_eq!(
            reg_string(HKEY_CURRENT_USER, &key, Some(VERSION)).as_deref(),
            Some("1.0.1")
        );
        assert!(!note_in(&key, program, "1.0.1"), "nothing to do");
        // SAFETY: NUL-terminated path of the key made above.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
    }
}
