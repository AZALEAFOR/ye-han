//! Small Win32 helpers shared by the platform modules: wide strings, RAII handles,
//! registry reads, time conversion, path comparison and a COM helper thread.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, KEY_READ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};

use yehan_core::contract::Millis;

/// NUL-terminated UTF-16 copy of `s` for wide Win32 APIs.
pub(crate) fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// UTF-16 buffer (optionally NUL-terminated) → `OsString`, stopping at the first NUL.
pub(crate) fn from_wide(buf: &[u16]) -> OsString {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..end])
}

/// Read a NUL-terminated wide string from a raw pointer.
///
/// # Safety
/// `p` must be null or point to a readable, NUL-terminated UTF-16 string.
pub(crate) unsafe fn from_wide_ptr(p: *const u16) -> Option<OsString> {
    if p.is_null() {
        return None;
    }
    let mut len = 0usize;
    // SAFETY: caller guarantees NUL termination, so every read up to and including
    // the terminator is in bounds.
    unsafe {
        while *p.add(len) != 0 {
            len += 1;
        }
        Some(OsString::from_wide(std::slice::from_raw_parts(p, len)))
    }
}

/// Owned kernel handle closed on drop.
pub(crate) struct OwnedHandle(HANDLE);

impl OwnedHandle {
    /// Wrap `h`; returns `None` for null / `INVALID_HANDLE_VALUE`.
    pub(crate) fn new(h: HANDLE) -> Option<OwnedHandle> {
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(OwnedHandle(h))
        }
    }
    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid (checked in `new`) and exclusively owned here,
        // so it is closed exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// Read a `REG_SZ` / `REG_EXPAND_SZ` (expanded) value. `value = None` reads the default value.
pub(crate) fn reg_string(root: HKEY, subkey: &str, value: Option<&str>) -> Option<String> {
    let sub = wide(subkey);
    let val = value.map(wide);
    let val_ptr = val.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    let mut size: u32 = 0;
    // SAFETY: all pointers are valid NUL-terminated strings or null; a null data
    // pointer asks only for the size.
    let rc = unsafe {
        RegGetValueW(
            root,
            sub.as_ptr(),
            val_ptr,
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if rc != ERROR_SUCCESS && rc != ERROR_MORE_DATA {
        return None;
    }
    for _ in 0..3 {
        let mut buf: Vec<u16> = vec![0; (size as usize).div_ceil(2) + 1];
        let mut bytes = (buf.len() * 2) as u32;
        // SAFETY: `buf` holds `bytes` writable bytes; RegGetValueW writes at most that.
        let rc = unsafe {
            RegGetValueW(
                root,
                sub.as_ptr(),
                val_ptr,
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if rc == ERROR_SUCCESS {
            let s = from_wide(&buf).to_string_lossy().trim().to_string();
            return Some(s);
        }
        if rc != ERROR_MORE_DATA {
            return None;
        }
        size = bytes;
    }
    None
}

/// Names of the direct subkeys (at most 256); empty when the key does not exist.
pub(crate) fn reg_subkeys(root: HKEY, subkey: &str) -> Vec<String> {
    let sub = wide(subkey);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated path and valid out-pointer; read-only access.
    let rc = unsafe { RegOpenKeyExW(root, sub.as_ptr(), 0, KEY_READ, &mut key) };
    if rc != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for index in 0..256 {
        // Key names have at most 255 characters.
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: open key; `buf` holds `len` u16s; the optional outputs are null.
        let rc = unsafe {
            RegEnumKeyExW(
                key,
                index,
                buf.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if rc != ERROR_SUCCESS {
            break;
        }
        out.push(from_wide(&buf).to_string_lossy().into_owned());
    }
    // SAFETY: opened above, closed once.
    unsafe { RegCloseKey(key) };
    out
}

/// Read a `REG_DWORD` value.
pub(crate) fn reg_dword(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let sub = wide(subkey);
    let val = wide(value);
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `data` is a 4-byte writable buffer and `size` says so.
    let rc = unsafe {
        RegGetValueW(
            root,
            sub.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    (rc == ERROR_SUCCESS).then_some(data)
}

/// 100-ns intervals between 1601-01-01 and 1970-01-01.
const EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;

pub(crate) fn filetime_to_millis(ft: &FILETIME) -> Option<Millis> {
    let t = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    if t < EPOCH_DIFF_100NS {
        return None;
    }
    Some(((t - EPOCH_DIFF_100NS) / 10_000) as Millis)
}

pub(crate) fn now_millis() -> Millis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as Millis)
        .unwrap_or(0)
}

/// Case-insensitive, separator-insensitive comparison key for a path
/// (strips the `\\?\` verbatim prefix).
pub(crate) fn path_key(p: &Path) -> String {
    let s = p.as_os_str().to_string_lossy().replace('/', "\\");
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.trim_end_matches('\\').to_lowercase()
}

/// (volume serial number, file index) of an open file or folder.
pub(crate) fn file_identity(f: &File) -> Option<(u32, u64)> {
    // SAFETY: zeroed POD out struct.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `f` owns a valid file handle for the duration of the call.
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) };
    let index = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
    (ok != 0).then_some((info.dwVolumeSerialNumber, index))
}

/// Equal paths, or two names of one existing file or folder.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    if path_key(a) == path_key(b) {
        return true;
    }
    // No access rights are requested, so files in use or protected can be compared too;
    // the flag is what allows folders to be opened.
    let open = |p: &Path| {
        std::fs::OpenOptions::new()
            .access_mode(0)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)
            .ok()
    };
    // Both stay open while comparing: an index is only unique among existing files.
    let (Some(a), Some(b)) = (open(a), open(b)) else {
        return false;
    };
    match (file_identity(&a), file_identity(&b)) {
        // Some network drives report index 0 for everything.
        (Some(a), Some(b)) => a == b && a.1 != 0,
        _ => false,
    }
}

pub(crate) fn file_name_is(p: &Path, name: &str) -> bool {
    p.file_name()
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
        .unwrap_or(false)
}

/// Strip a `\\?\` prefix so paths display normally.
pub(crate) fn display_path(p: &Path) -> String {
    let s = p.as_os_str().to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

pub(crate) fn pathbuf_from_wide(buf: &[u16]) -> PathBuf {
    PathBuf::from(from_wide(buf))
}

/// Run `f` on a fresh thread that owns its own single-threaded COM apartment, so the
/// caller's apartment (e.g. Tauri's main thread) is never changed. Blocks until done.
pub(crate) fn with_com_thread<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    std::thread::Builder::new()
        .name("yehan-com".into())
        .spawn(move || {
            // SAFETY: initialising COM on a thread we own; balanced below only when it succeeded.
            let hr = unsafe {
                CoInitializeEx(
                    std::ptr::null(),
                    (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
                )
            };
            let out = f();
            if hr >= 0 {
                // SAFETY: matches the successful CoInitializeEx on this same thread.
                unsafe { CoUninitialize() };
            }
            out
        })
        .ok()?
        .join()
        .ok()
}

/// Last Win32 error as a short Chinese-prefixed message.
pub(crate) fn last_error_text(what: &str) -> String {
    let e = std::io::Error::last_os_error();
    format!("{what}（错误码 {}）", e.raw_os_error().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_helpers() {
        assert!(same_file(
            Path::new(r"D:\A\b.exe"),
            Path::new(r"\\?\d:/a/B.EXE")
        ));
        assert!(file_name_is(Path::new(r"C:\x\DWRG.exe"), "dwrg.exe"));
        assert_eq!(
            display_path(Path::new(r"\\?\C:\测试 目录")),
            r"C:\测试 目录"
        );
    }

    #[test]
    fn same_file_sees_through_other_names() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("游戏 目录");
        std::fs::create_dir(&dir).unwrap();
        let (a, link, copy) = (dir.join("A.exe"), dir.join("别名.exe"), dir.join("c.exe"));
        std::fs::write(&a, b"x").unwrap();
        std::fs::hard_link(&a, &link).unwrap();
        std::fs::copy(&a, &copy).unwrap();
        assert!(same_file(&a, &dir.join("a.EXE")));
        assert!(same_file(&a, &link));
        assert!(!same_file(&a, &copy), "equal content is not the same file");
        assert!(!same_file(&a, &dir.join("missing.exe")));
        assert!(same_file(&dir, &dir.join(".")), "folders");
        assert!(!same_file(&dir, tmp.path()));
        // Also while someone else has the file open for himself alone.
        let _locked = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&a)
            .unwrap();
        assert!(same_file(&a, &link));
    }

    #[test]
    fn filetime_conversion() {
        let ft = FILETIME {
            dwLowDateTime: 0xD53E_8000,
            dwHighDateTime: 0x019D_B1DE,
        };
        assert_eq!(filetime_to_millis(&ft), Some(0));
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        assert_eq!(filetime_to_millis(&zero), None);
    }
}
