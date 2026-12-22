//! The launcher side of the game's message channel: a message-only window the game
//! finds by name, asks for a ticket and gets its answer from.

use std::cell::RefCell;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::wire::{self, Packet};

/// Largest packet worth looking at; the known ones are a few hundred bytes.
const MAX_PACKET: u32 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The game's messaging window, where the answer goes.
    pub window: isize,
    pub pid: u32,
    pub game: String,
    pub instance: u32,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GateError {
    #[error("发烧平台正在运行")]
    PlatformRunning,
    /// The courier of a 夜函 that was closed still waits for a client to sign in.
    #[error("上一个夜函还在为游戏登录")]
    OwnCourier,
    #[error("无法建立游戏通道（{0}）")]
    Os(u32),
}

type Sink = Rc<dyn Fn(GateEvent)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateEvent {
    Request(Request),
    /// Anything else the game said; only opcode and length, never content.
    Unknown {
        pid: u32,
        opcode: i32,
        len: usize,
    },
}

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Lives on the thread that created it; that thread must pump messages.
pub struct Gate {
    window: HWND,
}

/// Who is already serving the game?
fn occupied() -> Option<GateError> {
    let name = wide(wire::LAUNCHER_WINDOW);
    // SAFETY: NUL-terminated names.
    let window = unsafe {
        FindWindowExW(
            HWND_MESSAGE,
            std::ptr::null_mut(),
            name.as_ptr(),
            name.as_ptr(),
        )
    };
    if window.is_null() {
        return None;
    }
    // The product name rather than the path: it may be another version of 夜函.
    let own = yehan_platform::process_image(window_pid(window))
        .and_then(|image| yehan_platform::exe_version_strings(&image))
        .and_then(|v| v.product_name)
        .is_some_and(|name| name.trim() == "夜函");
    Some(if own {
        GateError::OwnCourier
    } else {
        GateError::PlatformRunning
    })
}

impl Gate {
    pub fn open(sink: Sink) -> Result<Self, GateError> {
        if let Some(error) = occupied() {
            return Err(error);
        }
        SINK.with(|s| *s.borrow_mut() = Some(sink));
        let name = wide(wire::LAUNCHER_WINDOW);
        // SAFETY: plain class registration and window creation with valid strings.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: name.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassExW(&class);
            let window = CreateWindowExW(
                0,
                name.as_ptr(),
                name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if window.is_null() {
                return Err(GateError::Os(windows_sys::Win32::Foundation::GetLastError()));
            }
            // The game may run with fewer rights than we do.
            ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, std::ptr::null_mut());
            Ok(Self { window })
        }
    }

    /// Hands a ticket to the game that asked. `false` when it did not take it.
    pub fn answer(&self, request: &Request, login_channel: &str, ticket: &str) -> bool {
        let target = request.window as HWND;
        if window_pid(target) != request.pid {
            return false;
        }
        let packet = wire::ticket_packet(login_channel, ticket);
        let data = COPYDATASTRUCT {
            dwData: wire::OP_TICKET as usize,
            cbData: packet.len() as u32,
            lpData: packet.as_ptr() as *mut _,
        };
        let mut result = 0usize;
        // SAFETY: `data` and `packet` outlive the synchronous call.
        unsafe {
            SendMessageTimeoutW(
                target,
                WM_COPYDATA,
                self.window as WPARAM,
                &data as *const _ as LPARAM,
                SMTO_ABORTIFHUNG,
                5000,
                &mut result,
            );
        }
        result != 0
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        SINK.with(|s| *s.borrow_mut() = None);
        // SAFETY: our own window, on its own thread.
        unsafe { DestroyWindow(self.window) };
    }
}

fn window_pid(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: valid out-pointer; a stale handle just yields 0.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    pid
}

fn class_name(window: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: buffer length is passed along.
    let n = unsafe { GetClassNameW(window, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn receive(sender: HWND, raw: &[u8]) -> Option<GateEvent> {
    let pid = window_pid(sender);
    match wire::parse(raw)? {
        Packet::TicketRequest { instance } => {
            let class = class_name(sender);
            let (game, class_instance) = wire::client_window(&class)?;
            (class_instance == instance).then(|| {
                GateEvent::Request(Request {
                    window: sender as isize,
                    pid,
                    game: game.to_owned(),
                    instance,
                })
            })
        }
        Packet::Other { opcode, len } => Some(GateEvent::Unknown { pid, opcode, len }),
    }
}

unsafe extern "system" fn window_proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != WM_COPYDATA {
        return DefWindowProcW(w, msg, wp, lp);
    }
    let data = lp as *const COPYDATASTRUCT;
    if data.is_null() || (*data).lpData.is_null() || (*data).cbData > MAX_PACKET {
        return 0;
    }
    let raw = std::slice::from_raw_parts((*data).lpData as *const u8, (*data).cbData as usize);
    let Some(event) = receive(wp as HWND, raw) else {
        return 0;
    };
    let accepted = matches!(event, GateEvent::Request(_));
    // The sink only queues; the game waits for this call to return.
    if let Some(sink) = SINK.with(|s| s.try_borrow().ok().and_then(|s| s.clone())) {
        sink(event);
    }
    accepted as LRESULT
}
