//! The last step of a small update: putting the new version in the place of the old one.
//!
//! The files are ready beside the installed ones (`yehan_patch::swap`). 夜函 starts its own
//! program once more as the *finisher* and leaves. The finisher exchanges the files, starts
//! the new version and waits until its window works. If that does not happen, it brings the
//! old files back and starts the old version, which tells the user.
//!
//! The finisher is always the old version and what it starts the new one, possibly years
//! later. So `--updated <pid>` and the name of the signal must stay as they are.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use yehan_core::contract::Tone;
use yehan_patch::{swap, PROGRAM};
use yehan_platform::{Opening, Signal};

const TARGET: &str = "yehan::update";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Followed by a `Plan`. Both sides are the same version.
const FINISH_ARG: &str = "--finish-update";
/// Followed by the finisher's process id. Read by later versions: never change it.
const UPDATED_ARG: &str = "--updated";
/// Followed by `Undone`. Both sides are the same version.
const UNDONE_ARG: &str = "--update-undone";

/// 夜函 has said good-bye already when the finisher starts.
const LEAVING: Duration = Duration::from_secs(30);
/// How long a file may be held by somebody else.
const HELD: Duration = Duration::from_secs(10);
/// A cold start on a slow PC takes some seconds; what shows no page by then never will.
const OPENING: Duration = Duration::from_secs(60);

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Read by later versions: never change it.
fn signal_name(finisher: u32) -> String {
    format!("yehan-updated-{finisher}")
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Plan {
    /// The process that has to end first.
    pub leaving: u32,
    /// The new version.
    pub version: String,
    /// The installed files with a new one beside them.
    pub files: Vec<String>,
}

/// An update that did not come to be; everything is as before.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Undone {
    pub version: String,
    pub why: Why,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The files could not be exchanged.
    Held,
    /// The new version did not come up.
    NotOpened,
}

#[derive(Debug, PartialEq)]
enum Failure {
    Undone(Why),
    /// Not even the old files could be brought back.
    Broken,
}

fn command(exe: &Path, args: [&str; 2]) -> io::Result<Child> {
    Command::new(exe)
        .args(args)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
}

/// Start the finisher. The caller leaves right afterwards.
pub fn hand_over(version: &str, files: Vec<String>) -> io::Result<()> {
    let plan = Plan {
        leaving: std::process::id(),
        version: version.to_owned(),
        files,
    };
    let exe = std::env::current_exe()?;
    let finisher = command(&exe, [FINISH_ARG, &serde_json::to_string(&plan)?])?;
    yehan_platform::let_come_forward(finisher.id());
    Ok(())
}

/// The two arguments of this process, if there are exactly two.
fn arguments() -> Option<[String; 2]> {
    let all: Vec<_> = std::env::args_os().skip(1).collect();
    let [mode, value] = <[_; 2]>::try_from(all).ok()?;
    Some([mode.into_string().ok()?, value.into_string().ok()?])
}

/// Returns `false` when this process is not the finisher.
pub fn run_finisher() -> bool {
    let Some([_, plan]) = arguments().filter(|[mode, _]| mode == FINISH_ARG) else {
        return false;
    };
    // Before the exchange: afterwards this file has another name.
    let (Ok(plan), Ok(exe)) = (serde_json::from_str::<Plan>(&plan), std::env::current_exe()) else {
        return true;
    };
    let Some(dir) = exe.parent() else { return true };
    if !yehan_platform::wait_for_exit_within(plan.leaving, LEAVING) {
        return true; // still there, and nothing has been touched
    }
    let open = |args: [&str; 2]| {
        let child = command(&exe, args)?;
        yehan_platform::let_come_forward(child.id());
        Ok(child)
    };
    match exchange(dir, &plan.files, OPENING, HELD, open) {
        Ok(()) => yehan_platform::program_changed(&exe),
        Err(Failure::Undone(why)) => {
            let undone = Undone {
                version: plan.version,
                why,
            };
            let text = serde_json::to_string(&undone).unwrap_or_default();
            let _ = open([UNDONE_ARG, &text]);
        }
        Err(Failure::Broken) => yehan_platform::native_error_box(
            "夜函",
            "更新没有完成，原来的版本也没能恢复。\n\n请到发布页下载安装包，重新安装夜函。账号和设置都还在。",
        ),
    }
    true
}

/// Exchange the files and make sure that what `open` starts then works.
fn exchange(
    dir: &Path,
    files: &[String],
    opening: Duration,
    held: Duration,
    open: impl Fn([&str; 2]) -> io::Result<Child>,
) -> Result<(), Failure> {
    let me = std::process::id();
    let signal = Signal::create(&signal_name(me));
    let swapped = signal.is_some() && swap::swap(dir, files, held).is_ok();
    let Some(signal) = signal.filter(|_| swapped) else {
        let whole = dir.join(PROGRAM).exists();
        return Err(if whole {
            Failure::Undone(Why::Held)
        } else {
            Failure::Broken
        });
    };
    if let Ok(mut child) = open([UPDATED_ARG, &me.to_string()]) {
        match signal.wait(&child, opening) {
            Opening::Works => return Ok(()),
            // The user was quicker and has opened the new version already; only one stays.
            Opening::Ended if yehan_platform::is_running(&dir.join(PROGRAM)) => return Ok(()),
            _ => {}
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    match swap::restore(dir, files, held) {
        // A text that stays new does no harm.
        Err(_) if swap::is_swapped(dir, PROGRAM) => Err(Failure::Broken),
        _ => Err(Failure::Undone(Why::NotOpened)),
    }
}

// ───────────────────────────── the program that is started ─────────────────────────────

/// Why this process was started.
#[derive(Debug, PartialEq)]
pub enum Started {
    Normally,
    /// As the new version, by this finisher.
    Updated(u32),
    /// As the old version, after an update that failed.
    Undone(Undone),
}

fn parse([mode, value]: [String; 2]) -> Started {
    let updated = || value.parse().ok().map(Started::Updated);
    let undone = || serde_json::from_str(&value).ok().map(Started::Undone);
    match mode.as_str() {
        UPDATED_ARG => updated(),
        UNDONE_ARG => undone(),
        _ => None,
    }
    .unwrap_or(Started::Normally)
}

pub fn started() -> &'static Started {
    static STARTED: OnceLock<Started> = OnceLock::new();
    STARTED.get_or_init(|| arguments().map_or(Started::Normally, parse))
}

/// What to do now that the page is there.
#[derive(Debug, PartialEq)]
pub enum Next {
    Go,
    Tell(Tone, String),
    /// End, so that the finisher brings the old version back.
    Leave,
}

/// The page is there and `works` or shows that something is wrong.
pub fn page_opened(works: bool) -> Next {
    // It may come again: a page that crashed is loaded anew.
    static BEFORE: AtomicBool = AtomicBool::new(false);
    if BEFORE.swap(true, Ordering::SeqCst) {
        return Next::Go;
    }
    match started() {
        Started::Normally => Next::Go,
        Started::Undone(undone) => Next::Tell(Tone::Warn, undone.explained()),
        Started::Updated(finisher) if works => {
            let heard = Signal::raise(&signal_name(*finisher));
            tracing::info!(target: TARGET, "updated to {VERSION}, finisher told: {heard}");
            Next::Tell(Tone::Ok, format!("已更新到 {VERSION}。"))
        }
        Started::Updated(_) => {
            tracing::error!(target: TARGET, "the new version does not work, going back");
            Next::Leave
        }
    }
}

impl Undone {
    pub fn explained(&self) -> String {
        let version = &self.version;
        match self.why {
            Why::Held => format!("{version} 没有装上：夜函的文件正被别的程序占用。请重试。"),
            Why::NotOpened => {
                format!("{version} 没能正常打开，已经换回原来的版本。账号和设置没有变。")
            }
        }
    }
}

/// Forget the staged files. Blocking.
pub fn unstage() {
    if let Ok(Some(dir)) = std::env::current_exe().map(|e| e.parent().map(Path::to_path_buf)) {
        swap::tidy(&dir, Duration::ZERO);
    }
}

/// Put everything about the last update in order: the finisher has to be gone, because it
/// runs from the old file. Blocking, for a worker thread.
pub fn tidy() {
    if let Started::Updated(finisher) = started() {
        yehan_platform::wait_for_exit(*finisher);
    }
    if let Started::Undone(undone) = started() {
        tracing::warn!(target: TARGET, "update undone: {undone:?}");
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if let Some(dir) = exe.parent() {
        swap::tidy(dir, HELD);
    }
    if yehan_platform::note_installed_version("夜函", &exe, VERSION) {
        tracing::info!(target: TARGET, "installed version noted");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const FLAG: &str = "YEHAN_TEST_PROGRAM";

    /// What the copies of the test program do that the tests below start.
    #[test]
    fn act_as_the_program() {
        match std::env::var(FLAG).as_deref() {
            Ok("work") => {
                let finisher = std::env::var("YEHAN_TEST_FINISHER").unwrap();
                assert!(Signal::raise(&signal_name(finisher.parse().unwrap())));
            }
            Ok("stay") => std::thread::sleep(Duration::from_secs(60)),
            _ => {}
        }
    }

    fn act(exe: &Path, how: &str, finisher: &str) -> io::Result<Child> {
        Command::new(exe)
            .args(["--exact", "finish::tests::act_as_the_program"])
            .env(FLAG, how)
            .env("YEHAN_TEST_FINISHER", finisher)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    }

    /// The whole exchange, with real programs that are running while it happens. The text beside
    /// the program tells the versions apart: a program that was changed by hand and carries no
    /// signature is taken for a virus by some scanners.
    #[test]
    fn the_new_version_stays_only_if_it_works() {
        let dir = std::env::temp_dir().join(format!("夜函 换新 {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join(PROGRAM);
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let working = std::fs::read(&program).unwrap();
        let text = dir.join("LICENSE.txt");
        std::fs::write(&text, "old").unwrap();
        let files = vec![PROGRAM.to_owned(), "LICENSE.txt".to_owned()];
        let stage = |data: &[u8]| {
            let new = [data.to_vec(), b"new".to_vec()];
            swap::stage(&dir, &files.iter().cloned().zip(new).collect()).unwrap();
        };
        let version = || std::fs::read_to_string(&text).unwrap();
        // Like the finisher itself: runs from the file that is replaced.
        let mut running = act(&program, "stay", "").unwrap();
        let (soon, patient) = (Duration::from_secs(2), Duration::from_secs(20));
        let update = |how: &'static str, opening| {
            exchange(
                &dir,
                &files,
                opening,
                Duration::from_secs(5),
                |[mode, finisher]| {
                    assert_eq!(
                        (mode, finisher),
                        (UPDATED_ARG, &*std::process::id().to_string())
                    );
                    assert_eq!(version(), "new", "the new one is started");
                    assert!(swap::is_swapped(&dir, PROGRAM));
                    act(&program, how, finisher)
                },
            )
        };
        let not_opened = Err(Failure::Undone(Why::NotOpened));
        let names = || -> Vec<PathBuf> {
            let list = std::fs::read_dir(&dir).unwrap().flatten();
            let mut names: Vec<PathBuf> = list.map(|e| e.file_name().into()).collect();
            names.sort();
            names
        };
        let clean = ["LICENSE.txt", PROGRAM].map(PathBuf::from);

        stage(&working);
        assert_eq!(update("end", patient), not_opened, "it ends without a word");
        assert_eq!(std::fs::read(&program).unwrap(), working);
        assert_eq!(version(), "old");
        stage(&working);
        assert_eq!(
            update("stay", soon),
            not_opened,
            "it never says that it works"
        );
        assert_eq!(std::fs::read(&program).unwrap(), working);
        assert_eq!(version(), "old");
        stage(b"MZ but no program");
        assert_eq!(update("work", patient), not_opened, "it cannot be started");
        assert_eq!(std::fs::read(&program).unwrap(), working);
        assert_eq!(version(), "old");
        assert_eq!(names(), clean, "nothing is left");
        assert_eq!(
            update("work", soon),
            Err(Failure::Undone(Why::Held)),
            "nothing staged"
        );

        stage(&working);
        let opened_by_the_user = std::cell::RefCell::new(None);
        let done = exchange(&dir, &files, patient, patient, |_| {
            *opened_by_the_user.borrow_mut() = Some(act(&program, "stay", "")?);
            act(&program, "end", "")
        });
        assert_eq!(done, Ok(()), "it is open already");
        let mut opened = opened_by_the_user.take().unwrap();
        opened.kill().unwrap();
        opened.wait().unwrap();
        swap::restore(&dir, &files, patient).unwrap();

        stage(&working);
        assert_eq!(update("work", patient), Ok(()));
        assert_eq!(version(), "new");
        assert!(
            swap::is_swapped(&dir, PROGRAM),
            "the old one is kept while it runs"
        );
        running.kill().unwrap();
        running.wait().unwrap();
        swap::tidy(&dir, Duration::from_secs(5));
        assert_eq!(names(), clean);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_program_knows_why_it_was_started() {
        let of = |mode: &str, value: &str| parse([mode.into(), value.into()]);
        // Older versions start newer ones with exactly this.
        assert_eq!(of("--updated", "4711"), Started::Updated(4711));
        assert_eq!(signal_name(4711), "yehan-updated-4711");
        for why in [Why::Held, Why::NotOpened] {
            let undone = Undone {
                version: "1.0.1".into(),
                why,
            };
            let text = serde_json::to_string(&undone).unwrap();
            assert!(undone.explained().starts_with("1.0.1 没"));
            assert_eq!(of(UNDONE_ARG, &text), Started::Undone(undone));
        }
        for (mode, value) in [("--updated", "x"), (UNDONE_ARG, "{}"), ("--other", "1")] {
            assert_eq!(of(mode, value), Started::Normally);
        }
    }
}
