//! Development probe: shows the login window alone (no game). Arguments:
//! <mpay.dll> <data dir> <log file> <seconds> [int option=value ...]
#![windows_subsystem = "windows"]
use std::io::Write;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use yehan_mpay::component::*;

struct Probe(std::cell::RefCell<std::fs::File>);
impl Probe {
    fn put(&self, s: &str) {
        let s = format!(
            "{:?} {s}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
                % 100000
        );
        if let Ok(mut f) = self.0.try_borrow_mut() {
            let _ = writeln!(f, "{s}");
        }
    }
}
impl Events for Probe {
    fn signed_in(&self, r: SignIn) {
        self.put(&format!("CALLBACK {r:?}"));
    }
    fn ticket(&self, code: i32, t: String) {
        self.put(&format!("CALLBACK ticket {code} {} chars", t.len()));
    }
    fn other(&self, i: usize, a: isize) {
        self.put(&format!("CALLBACK {i} {a:#x}"));
    }
    fn log(&self, l: &str) {
        self.put(l);
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let probe = Rc::new(Probe(std::fs::File::create(&a[3]).unwrap().into()));
    let c = Component::load(std::path::Path::new(&a[1]), probe.clone()).unwrap();
    c.set_text_option("mpay_option_data_path", &a[2]).unwrap();
    probe.put(&format!("skin -> {:?}", c.use_default_skin()));
    let hwnd = unsafe {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            900,
            500,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    c.set_parent(hwnd).unwrap();
    for o in &a[5..] {
        let (k, v) = o.split_once('=').unwrap();
        c.set_int_option(k, v.parse().unwrap()).unwrap();
    }
    probe.put(&format!(
        "init -> {:?}",
        c.init(if std::env::var_os("PROBE_GAME").is_some() {
            GAME_ID
        } else {
            LAUNCHER_ID
        })
    ));
    c.login().unwrap();
    let start = Instant::now();
    let mut seen = std::collections::HashMap::new();
    let end = start + Duration::from_secs(a[4].parse().unwrap());
    unsafe {
        SetTimer(hwnd, 1, 30, None);
        let mut m: MSG = std::mem::zeroed();
        while Instant::now() < end && GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
            unsafe extern "system" fn each(
                h: windows_sys::Win32::Foundation::HWND,
                l: isize,
            ) -> i32 {
                let list = &mut *(l as *mut Vec<(usize, String)>);
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                if pid == std::process::id() && IsWindowVisible(h) != 0 {
                    let mut b = [0u16; 128];
                    let n = GetClassNameW(h, b.as_mut_ptr(), 128);
                    list.push((h as usize, String::from_utf16_lossy(&b[..n as usize])));
                }
                1
            }
            let mut list: Vec<(usize, String)> = vec![];
            EnumWindows(Some(each), &mut list as *mut _ as isize);
            for (h, c) in &list {
                if seen.insert(*h, c.clone()).is_none() {
                    probe.put(&format!("WINDOW + {:?} {h:x} {c}", start.elapsed()));
                }
            }
            seen.retain(|h, c| {
                let keep = list.iter().any(|(x, _)| x == h);
                if !keep {
                    probe.put(&format!("WINDOW - {:?} {h:x} {c}", start.elapsed()));
                }
                keep
            });
        }
    }
    probe.put("END");
    std::process::exit(0);
}
