//! Connection between 夜函 and its elevated courier: two one-way named pipes with a
//! random name, one client each, and both ends check who is on the other side.

use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Mutex;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
};
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::proto::{to_line, Command, Event};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const ERROR_PIPE_CONNECTED: u32 = 535;

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("你没有允许 Windows 的权限提示")]
    Declined,
    #[error("无法启动登录服务：{0}")]
    Start(String),
    #[error("登录服务没有响应")]
    Silent,
}

fn random_name() -> String {
    // `RandomState` is seeded from the system's random source.
    let word = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    format!("yehan-{:016x}{:016x}", word(), word())
}

fn path(name: &str, part: char) -> String {
    format!(r"\\.\pipe\{name}-{part}")
}

fn create_pipe(path: &str, access: u32) -> Result<File, LinkError> {
    let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: NUL-terminated name; the default security descriptor lets only this user,
    // administrators and the system write.
    unsafe {
        let h = CreateNamedPipeW(
            name.as_ptr(),
            access | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            16 * 1024,
            16 * 1024,
            0,
            std::ptr::null(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(LinkError::Start(format!("系统错误 {}", GetLastError())));
        }
        Ok(File::from_raw_handle(h))
    }
}

fn accept(pipe: &File) -> bool {
    // SAFETY: valid pipe handle, blocking mode.
    unsafe {
        ConnectNamedPipe(pipe.as_raw_handle() as HANDLE, std::ptr::null_mut()) != 0
            || GetLastError() == ERROR_PIPE_CONNECTED
    }
}

/// 夜函's end. Dropping it tells the courier to finish.
pub struct Link {
    commands: Mutex<File>,
    pub courier_pid: u32,
}

impl Link {
    /// Starts the courier (Windows may ask for permission) and connects. `on_event` runs
    /// on a reader thread and gets `None` once when the courier has gone. Blocking.
    pub fn start(on_event: impl Fn(Option<Event>) + Send + 'static) -> Result<Link, LinkError> {
        let name = random_name();
        let commands = create_pipe(&path(&name, 'c'), PIPE_ACCESS_OUTBOUND)?;
        let events = create_pipe(&path(&name, 'e'), PIPE_ACCESS_INBOUND)?;
        let exe = std::env::current_exe().map_err(|e| LinkError::Start(e.to_string()))?;
        let pid =
            yehan_platform::start_self_elevated(&exe, &format!("{} {name}", crate::COURIER_ARG))
                .map_err(|e| match e {
                    yehan_platform::ElevateError::Declined => LinkError::Declined,
                    yehan_platform::ElevateError::Failed(m) => LinkError::Start(m),
                })?;

        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let ok = accept(&commands) && accept(&events);
            let _ = tx.send(ok.then_some((commands, events)));
        });
        let (commands, events) = match rx.recv_timeout(CONNECT_TIMEOUT) {
            Ok(Some(pipes)) => pipes,
            Ok(None) => return Err(LinkError::Silent),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                // Unblock the waiting thread by connecting to ourselves.
                let _ = OpenOptions::new().read(true).open(path(&name, 'c'));
                let _ = OpenOptions::new().write(true).open(path(&name, 'e'));
                return Err(LinkError::Silent);
            }
        };
        let mut client = 0u32;
        // SAFETY: connected pipe handle and a writable out-value.
        unsafe { GetNamedPipeClientProcessId(commands.as_raw_handle() as HANDLE, &mut client) };
        if client != pid {
            return Err(LinkError::Silent);
        }
        std::thread::spawn(move || {
            for line in BufReader::new(events).lines() {
                let Ok(line) = line else { break };
                if let Ok(event) = serde_json::from_str(&line) {
                    on_event(Some(event));
                }
            }
            on_event(None);
        });
        Ok(Link {
            commands: Mutex::new(commands),
            courier_pid: pid,
        })
    }

    /// `false` when the courier has gone.
    pub fn send(&self, command: &Command) -> bool {
        if matches!(command, Command::Enter(_) | Command::ShowWindow { .. }) {
            // The click was ours; pass on the right to come to the front.
            // SAFETY: plain call; refusal only means the window may open behind others.
            unsafe { AllowSetForegroundWindow(self.courier_pid) };
        }
        let mut pipe = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        pipe.write_all(&to_line(command)).is_ok()
    }
}

/// The courier's end: `(commands, events, process id of 夜函)`. `None` unless the other
/// side is 夜函.
pub fn connect(name: &str) -> Option<(BufReader<File>, File, u32)> {
    let plain = name.strip_prefix("yehan-")?;
    if plain.len() != 32 || !plain.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let commands = OpenOptions::new().read(true).open(path(name, 'c')).ok()?;
    let events = OpenOptions::new().write(true).open(path(name, 'e')).ok()?;
    let own = std::env::current_exe().ok()?;
    let mut server = 0u32;
    for pipe in [&commands, &events] {
        // SAFETY: connected pipe handle and a writable out-value.
        if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle() as HANDLE, &mut server) } == 0
            // Not the path as text: a shortcut may lead through a linked folder.
            || !yehan_platform::same_file(&yehan_platform::process_image(server)?, &own)
        {
            return None;
        }
    }
    Some((BufReader::new(commands), events, server))
}
