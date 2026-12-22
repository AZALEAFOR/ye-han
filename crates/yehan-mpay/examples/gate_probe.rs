//! Development probe, run elevated: opens the launcher channel, starts the game N times
//! and logs what it says. Arguments: <dwrg.exe> <log file> <seconds> <copies> [game args...]
#![windows_subsystem = "windows"]
use std::io::Write;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use yehan_mpay::gate::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let log = std::cell::RefCell::new(std::fs::File::create(&a[2]).unwrap());
    let start = Instant::now();
    let put = Rc::new(move |s: String| {
        let _ = writeln!(log.borrow_mut(), "{:>7} {s}", start.elapsed().as_millis());
    });
    let p = put.clone();
    let gate = Gate::open(Rc::new(move |e| p(format!("{e:?}"))));
    put(format!("gate {:?}", gate.as_ref().err()));
    if gate.is_err() {
        return;
    }
    let copies: u32 = a[4].parse().unwrap();
    let mut children = vec![];
    let end = start + Duration::from_secs(a[3].parse().unwrap());
    unsafe {
        SetTimer(std::ptr::null_mut(), 1, 250, None);
        let mut m: MSG = std::mem::zeroed();
        while Instant::now() < end && GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
            if (children.len() as u32) < copies
                && start.elapsed() >= Duration::from_secs(8 * children.len() as u64)
            {
                let exe = std::path::Path::new(&a[1]);
                let c = std::process::Command::new(exe)
                    .args(&a[5..])
                    .current_dir(exe.parent().unwrap())
                    .spawn();
                put(format!("start {:?}", c.as_ref().map(|c| c.id())));
                children.push(c);
            }
        }
    }
    for c in children.iter_mut().flatten() {
        put(format!("exit state {:?} {:?}", c.id(), c.try_wait()));
        let _ = c.kill();
    }
    put("END".into());
}
