//! A message loop that also delivers values sent from other threads.

use std::sync::mpsc::{channel, Receiver, Sender};

use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WAKE: u32 = WM_APP + 77;

pub struct Pump<T> {
    rx: Receiver<T>,
    tx: Mailbox<T>,
}

pub struct Mailbox<T> {
    tx: Sender<T>,
    thread: u32,
}

impl<T> Clone for Mailbox<T> {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
            thread: self.thread,
        }
    }
}

impl<T> Mailbox<T> {
    /// `false` once the loop is gone.
    pub fn send(&self, value: T) -> bool {
        let ok = self.tx.send(value).is_ok();
        // SAFETY: posting to a thread id; fails harmlessly when it has ended.
        ok && unsafe { PostThreadMessageW(self.thread, WAKE, 0, 0) } != 0
    }
}

impl<T> Pump<T> {
    /// Call on the thread that will run the loop.
    pub fn new() -> Self {
        let (tx, rx) = channel();
        // SAFETY: creates this thread's message queue so that posts cannot get lost.
        let thread = unsafe {
            let mut m: MSG = std::mem::zeroed();
            PeekMessageW(&mut m, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
            GetCurrentThreadId()
        };
        Self {
            rx,
            tx: Mailbox { tx, thread },
        }
    }

    pub fn mailbox(&self) -> Mailbox<T> {
        self.tx.clone()
    }

    /// Runs until `handle` returns `false`. Values are also picked up on a timer:
    /// a wake-up posted while another component runs its own modal loop is lost.
    pub fn run(&self, mut handle: impl FnMut(T) -> bool) {
        // SAFETY: standard message loop on this thread.
        unsafe {
            SetTimer(std::ptr::null_mut(), 0, 200, None);
            let mut m: MSG = std::mem::zeroed();
            loop {
                while let Ok(value) = self.rx.try_recv() {
                    if !handle(value) {
                        return;
                    }
                }
                if GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) <= 0 {
                    return;
                }
                if m.hwnd.is_null() && m.message == WAKE {
                    continue;
                }
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

impl<T> Default for Pump<T> {
    fn default() -> Self {
        Self::new()
    }
}
