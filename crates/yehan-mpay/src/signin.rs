//! The sign-in process: hosts NetEase's login window for one account and answers
//! ticket requests while it lives. Ends when its standard input closes.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, Write};
use std::path::Path;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use yehan_channels::confirm::Handover;

use crate::channel;
use crate::component::{Component, Events, SignIn, GAME_ID, LAUNCHER_ID};
use crate::proto::*;
use crate::pump::{Mailbox, Pump};

enum Input {
    Command(SignInCommand),
    InputClosed,
    LoggedIn(SignIn),
    Ticket(i32, String),
    ChannelTicket(yehan_channels::Result<Handover>),
    WindowCheck,
}

struct Relay(Mailbox<Input>);

impl Events for Relay {
    fn signed_in(&self, result: SignIn) {
        self.0.send(Input::LoggedIn(result));
    }
    fn ticket(&self, code: i32, ticket: String) {
        self.0.send(Input::Ticket(code, ticket));
    }
    fn other(&self, _index: usize, _arg: isize) {}
}

fn say(event: &SignInEvent) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(&to_line(event)).and_then(|_| out.flush());
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The component centres its window on a visible parent: one pixel is enough. As an
/// application window it also gives the login window its button in the taskbar;
/// without one a login window behind other windows could not be found again.
fn host_window(center: (i32, i32)) -> HWND {
    let (class, title) = (wide("STATIC"), wide("第五人格 · 登录"));
    /// Where the program file keeps its icon.
    const ICON: *const u16 = 32512 as *const u16;
    // SAFETY: a system class; coordinates are given in physical pixels, hence the
    // short switch of the thread's DPI mode around the move.
    unsafe {
        let window = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        let icon = LoadIconW(GetModuleHandleW(std::ptr::null()), ICON);
        SendMessageW(window, WM_SETICON, ICON_BIG as usize, icon as LPARAM);
        SendMessageW(window, WM_SETICON, ICON_SMALL as usize, icon as LPARAM);
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        SetWindowPos(window, HWND_TOP, center.0, center.1, 1, 1, SWP_SHOWWINDOW);
        SetThreadDpiAwarenessContext(old);
        window
    }
}

/// Visible windows of the component in this process.
fn component_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(w: HWND, list: LPARAM) -> i32 {
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == std::process::id() && IsWindowVisible(w) != 0 {
            let mut buf = [0u16; 64];
            let n = GetClassNameW(w, buf.as_mut_ptr(), 64).max(0) as usize;
            if String::from_utf16_lossy(&buf[..n])
                .to_ascii_uppercase()
                .starts_with("MPAY_LOGIN")
            {
                (*(list as *mut Vec<HWND>)).push(w);
            }
        }
        1
    }
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: the callback only runs during the call, with our own vector.
    unsafe { EnumWindows(Some(each), &mut list as *mut _ as LPARAM) };
    list
}

fn focus() -> bool {
    let windows = component_windows();
    if let Some(w) = windows.first() {
        // SAFETY: plain window calls; failure only means it stays behind.
        unsafe {
            if IsIconic(*w) != 0 {
                ShowWindow(*w, SW_RESTORE);
            }
            SetForegroundWindow(*w);
        }
    }
    !windows.is_empty()
}

/// Entry point of the process. Never returns normally: the component cannot be torn
/// down safely, so the process simply ends.
pub fn run(options: &SignInOptions) -> ! {
    let code = i32::from(host(options).is_none());
    std::process::exit(code)
}

fn host(options: &SignInOptions) -> Option<()> {
    // The component draws for 96 DPI; let Windows scale it like the game's own window.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED) };
    let fail = |code| {
        say(&SignInEvent::Failed {
            trouble: Trouble::SignIn,
            code,
        })
    };

    let pump = Pump::new();
    let mailbox = pump.mailbox();
    std::thread::spawn({
        let mailbox = mailbox.clone();
        move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Ok(command) = serde_json::from_str(&line) {
                    mailbox.send(Input::Command(command));
                }
            }
            if !mailbox.send(Input::InputClosed) {
                std::process::exit(0);
            }
        }
    });

    let _ = std::fs::create_dir_all(&options.data_dir);
    let component = match Component::load(Path::new(&options.dll), Rc::new(Relay(mailbox.clone())))
    {
        Ok(c) => c,
        Err(e) => {
            fail(e.code());
            return None;
        }
    };
    let started = (|| {
        component.use_default_skin()?;
        let mut dir = options.data_dir.clone();
        if !dir.ends_with('\\') {
            dir.push('\\');
        }
        component.set_text_option("mpay_option_data_path", &dir)?;
        component.set_int_option(
            "mpay_option_remember_account_in_login",
            if options.remember { 2 } else { 0 },
        )?;
        component.set_parent(host_window(options.center))?;
        component.init(match options.kind {
            Kind::Official => LAUNCHER_ID,
            Kind::Channel => GAME_ID,
        })?;
        component.login()
    })();
    if let Err(e) = started {
        fail(e.code());
        return None;
    }

    let window_seen = Cell::new(false);
    let signed: RefCell<Option<SignIn>> = RefCell::new(None);
    std::thread::spawn({
        let mailbox = mailbox.clone();
        move || {
            while mailbox.send(Input::WindowCheck) {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    });
    pump.run(|input| {
        match input {
            Input::InputClosed => return false,
            Input::WindowCheck => {
                if !window_seen.get() && signed.borrow().is_none() && focus() {
                    window_seen.set(true);
                    say(&SignInEvent::Window);
                }
            }
            Input::Command(SignInCommand::Focus) => {
                focus();
            }
            Input::LoggedIn(result) if result.code == 0 => {
                say(&SignInEvent::SignedIn {
                    login_channel: result.login_channel(),
                });
                *signed.borrow_mut() = Some(result);
            }
            Input::LoggedIn(_) => {
                *signed.borrow_mut() = None;
                say(&SignInEvent::Dismissed);
            }
            Input::Command(SignInCommand::Ticket) => {
                let current = signed.borrow().clone();
                match current {
                    Some(s) if s.login_channel() == "netease" => {
                        if let Err(e) = component.request_ticket() {
                            fail(e.code());
                        }
                    }
                    Some(s) => {
                        let mailbox = mailbox.clone();
                        std::thread::spawn(move || {
                            mailbox.send(Input::ChannelTicket(channel::hand_over(&s)));
                        });
                    }
                    None => fail(-1),
                }
            }
            Input::Ticket(0, ticket) if !ticket.is_empty() => {
                say(&SignInEvent::Ticket {
                    login_channel: "netease".into(),
                    ticket,
                });
            }
            Input::Ticket(code, _) => fail(code),
            Input::ChannelTicket(Ok(h)) => {
                say(&SignInEvent::Ticket {
                    login_channel: h.login_channel,
                    ticket: h.code,
                });
            }
            Input::ChannelTicket(Err(e)) => {
                say(&SignInEvent::Failed {
                    trouble: Trouble::Channel,
                    code: e.code(),
                });
            }
        }
        true
    });
    Some(())
}
