//! Development driver: signs in and starts the game without the 夜函 window.
//! Arguments: <dwrg.exe> <data root> <log file> <seconds> <profile>[:channel]...
#![windows_subsystem = "windows"]
use std::io::Write;
use std::sync::{Arc, Mutex};
use yehan_mpay::{link::Link, proto::*};

fn main() {
    // The header of the channel login window comes from the built frontend (`npm run build`).
    let dist = |path: &str| {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist"));
        std::fs::read(root.join(path)).ok()
    };
    if yehan_mpay::run_helper_process(dist) {
        return;
    }
    let a: Vec<String> = std::env::args().collect();
    let log = Arc::new(Mutex::new(std::fs::File::create(&a[3]).unwrap()));
    let start = std::time::Instant::now();
    let put = {
        let log = log.clone();
        move |s: String| {
            let _ = writeln!(
                log.lock().unwrap(),
                "{:>7} {s}",
                start.elapsed().as_millis()
            );
        }
    };
    let p = put.clone();
    let link = match Link::start(move |e| p(format!("{e:?}"))) {
        Ok(l) => l,
        Err(e) => return put(format!("link failed: {e}")),
    };
    put(format!("courier {}", link.courier_pid));
    for (i, profile) in a[5..].iter().enumerate() {
        let (name, mode) = profile.split_once(':').unwrap_or((profile, ""));
        link.send(&Command::Enter(Enter {
            session: i as u64 + 1,
            channel: (!mode.is_empty()).then(|| ChannelRef {
                id: mode.into(),
                name: mode.into(),
            }),
            exe: a[1].clone(),
            data_dir: format!(r"{}\{name}", a[2]),
            remember: true,
            center: (760 + 400 * i as i32, 500),
            light: false,
            running: None,
        }));
    }
    std::thread::sleep(std::time::Duration::from_secs(a[4].parse().unwrap()));
    put("END".into());
}
