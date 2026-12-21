//! Small helpers: wide strings, case-insensitive globbing, clocks.

use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows_sys::Win32::System::Time::FileTimeToSystemTime;

pub fn wide_to_string(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

/// Case-insensitive glob with `*` and `?` (Unicode aware, e.g. `夜函*-setup.exe`).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Monotonic high-resolution clock (QueryPerformanceCounter) relative to start.
#[derive(Clone, Copy)]
pub struct Clock {
    freq: i64,
    base: i64,
}

impl Clock {
    pub fn new() -> Self {
        let (mut freq, mut base) = (0i64, 0i64);
        unsafe {
            QueryPerformanceFrequency(&mut freq);
            QueryPerformanceCounter(&mut base);
        }
        Clock {
            freq: freq.max(1),
            base,
        }
    }
    /// Milliseconds since start, microsecond resolution.
    pub fn ms(&self) -> f64 {
        let mut now = 0i64;
        unsafe { QueryPerformanceCounter(&mut now) };
        let us = ((now - self.base) as i128 * 1_000_000 / self.freq as i128) as f64;
        (us / 1000.0 * 1000.0).round() / 1000.0
    }
}

/// UTC wall clock, `YYYY-MM-DDTHH:MM:SS.ffffffZ`.
pub fn utc_now() -> String {
    unsafe {
        let mut ft: FILETIME = std::mem::zeroed();
        GetSystemTimePreciseAsFileTime(&mut ft);
        let raw = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
        let mut st: SYSTEMTIME = std::mem::zeroed();
        FileTimeToSystemTime(&ft, &mut st);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}Z",
            st.wYear,
            st.wMonth,
            st.wDay,
            st.wHour,
            st.wMinute,
            st.wSecond,
            (raw % 10_000_000) / 10
        )
    }
}

pub fn filetime_u64(ft: &FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

#[cfg(test)]
mod tests {
    use super::glob_match;
    #[test]
    fn globbing() {
        assert!(glob_match("yehan.exe", "YeHan.EXE"));
        assert!(glob_match("夜函*-setup.exe", "夜函_0.1.0_x64-setup.exe"));
        assert!(glob_match("Au_.exe", "au_.exe"));
        assert!(glob_match("*", "x"));
        assert!(glob_match("a?c.exe", "abc.exe"));
        assert!(!glob_match("yehan.exe", "yehan2.exe"));
        assert!(!glob_match("夜函*-setup.exe", "夜函.exe"));
    }
}
