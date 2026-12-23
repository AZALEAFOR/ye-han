//! WebView2 runtime probe, OS description, native message boxes, file version info.

use std::path::Path;

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_YESNO,
};

use crate::util::{reg_dword, reg_string, wide};

const WEBVIEW2_CLIENT: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

/// What the browser engine goes by for `prefers-color-scheme`, light when it is not set.
pub(crate) fn system_light() -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    reg_dword(HKEY_CURRENT_USER, key, "AppsUseLightTheme") != Some(0)
}

pub(crate) fn webview2_version() -> Option<String> {
    let wow = format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT}");
    let native = format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT}");
    let user = format!(r"Software\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT}");
    let found = [
        (HKEY_LOCAL_MACHINE, wow.as_str()),
        (HKEY_LOCAL_MACHINE, native.as_str()),
        (HKEY_CURRENT_USER, user.as_str()),
    ]
    .into_iter()
    .filter_map(|(root, key)| reg_string(root, key, Some("pv")))
    .find(|v| is_real_version(v));
    found
}

pub(crate) fn is_real_version(v: &str) -> bool {
    let v = v.trim();
    !v.is_empty() && v != "0.0.0.0" && v.chars().all(|c| c.is_ascii_digit() || c == '.')
}

pub(crate) fn os_description() -> String {
    // SAFETY: zeroed POD with the size field set, as RtlGetVersion requires.
    let mut vi: OSVERSIONINFOW = unsafe { std::mem::zeroed() };
    vi.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
    // SAFETY: valid, correctly sized out struct; RtlGetVersion always succeeds for it.
    let status = unsafe { RtlGetVersion(&mut vi) };
    let cv = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut product = reg_string(HKEY_LOCAL_MACHINE, cv, Some("ProductName"))
        .unwrap_or_else(|| "Windows".to_string());
    let display = reg_string(HKEY_LOCAL_MACHINE, cv, Some("DisplayVersion"))
        .or_else(|| reg_string(HKEY_LOCAL_MACHINE, cv, Some("ReleaseId")));
    let ubr = reg_dword(HKEY_LOCAL_MACHINE, cv, "UBR");
    if status != 0 {
        return product;
    }
    // Windows 11 still reports "Windows 10" in ProductName.
    if vi.dwMajorVersion == 10 && vi.dwBuildNumber >= 22_000 {
        product = product.replacen("Windows 10", "Windows 11", 1);
    }
    let build = match ubr {
        Some(u) => format!("{}.{}", vi.dwBuildNumber, u),
        None => vi.dwBuildNumber.to_string(),
    };
    match display {
        Some(d) if !d.is_empty() => format!("{product} {d} ({build})"),
        _ => format!("{product} ({build})"),
    }
}

pub(crate) fn error_box(title: &str, text: &str) {
    let t = wide(title);
    let m = wide(text);
    // SAFETY: NUL-terminated strings that outlive the modal call; no owner window.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            m.as_ptr(),
            t.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

/// Yes/No warning box; `true` when the user picked 「是」.
pub(crate) fn yes_no_box(title: &str, text: &str) -> bool {
    let t = wide(title);
    let m = wide(text);
    // SAFETY: as in `error_box`.
    let r = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            m.as_ptr(),
            t.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND,
        )
    };
    r == IDYES
}

/// Selected `StringFileInfo` values of an executable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionStrings {
    pub product_name: Option<String>,
    pub company_name: Option<String>,
    pub file_description: Option<String>,
    pub product_version: Option<String>,
}

pub(crate) fn exe_version_strings(path: &Path) -> Option<VersionStrings> {
    let wpath = wide(path);
    let mut ignored = 0u32;
    // SAFETY: valid NUL-terminated path; `ignored` is a writable out param.
    let size = unsafe { GetFileVersionInfoSizeW(wpath.as_ptr(), &mut ignored) };
    if size == 0 || size > 16 * 1024 * 1024 {
        return None;
    }
    // u32 storage keeps the block 4-byte aligned for the UTF-16 / DWORD reads below.
    let mut block = vec![0u32; (size as usize).div_ceil(4)];
    // SAFETY: `block` provides at least `size` writable bytes.
    let ok = unsafe { GetFileVersionInfoW(wpath.as_ptr(), 0, size, block.as_mut_ptr().cast()) };
    if ok == 0 {
        return None;
    }
    let base = block.as_ptr().cast::<std::ffi::c_void>();

    let query = |sub: &str| -> Option<(*const u8, u32)> {
        let wsub = wide(sub);
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: `base` is the version block filled above (alive for this closure);
        // VerQueryValueW returns a pointer *into* that block.
        let ok = unsafe { VerQueryValueW(base, wsub.as_ptr(), &mut ptr, &mut len) };
        (ok != 0 && !ptr.is_null() && len > 0).then_some((ptr as *const u8, len))
    };

    let mut langs: Vec<String> = Vec::new();
    if let Some((p, len)) = query(r"\VarFileInfo\Translation") {
        let n = (len as usize) / 4;
        for i in 0..n.min(16) {
            // SAFETY: the translation table has `len` bytes = n entries of (u16, u16).
            let (lang, cp) = unsafe {
                (
                    std::ptr::read_unaligned(p.add(i * 4).cast::<u16>()),
                    std::ptr::read_unaligned(p.add(i * 4 + 2).cast::<u16>()),
                )
            };
            langs.push(format!("{lang:04x}{cp:04x}"));
        }
    }
    for fallback in ["080404b0", "040904b0"] {
        if !langs.iter().any(|l| l == fallback) {
            langs.push(fallback.to_string());
        }
    }

    let field = |name: &str| -> Option<String> {
        langs.iter().find_map(|lc| {
            let (p, len) = query(&format!(r"\StringFileInfo\{lc}\{name}"))?;
            // SAFETY: for string values VerQueryValueW reports `len` in characters,
            // pointing at a UTF-16 string inside the aligned version block.
            let chars = unsafe { std::slice::from_raw_parts(p.cast::<u16>(), len as usize) };
            let s = crate::util::from_wide(chars)
                .to_string_lossy()
                .trim()
                .to_string();
            (!s.is_empty()).then_some(s)
        })
    };

    let vs = VersionStrings {
        product_name: field("ProductName"),
        company_name: field("CompanyName"),
        file_description: field("FileDescription"),
        product_version: field("ProductVersion"),
    };
    Some(vs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_filter() {
        assert!(is_real_version("159.0.4402.72"));
        assert!(!is_real_version("0.0.0.0"));
        assert!(!is_real_version(""));
    }

    #[test]
    fn os_description_is_windows() {
        let d = os_description();
        assert!(d.contains("Windows"), "{d}");
    }
}
