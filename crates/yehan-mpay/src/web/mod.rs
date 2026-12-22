//! The window a channel login happens in: the channel's own web pages in a browser of
//! their own (WebView2, one data folder per account) below a slim header, or one of
//! 夜函's views. The drawing part is the web page `login.html` of the frontend.
//!
//! `WebHost` is the adapter's side and may be used from any thread; `window::Window`
//! lives on the thread with the message loop.

mod view;
mod window;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use yehan_channels::cookies::Cookie;
use yehan_channels::host::{Event, Host, Page, PageId, View};
use yehan_channels::{Error, Result};

pub use window::{Assets, Signal, Window, WindowOptions};

/// A script or cookie query that takes longer than this is lost with its page.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);

/// Worker → window.
pub enum Order {
    Show(u32, View),
    Browse(u32, Page),
    Navigate(String),
    Open(PageId, String),
    Close(PageId),
    Run(PageId, String, SyncSender<Option<String>>),
    Cookies(String, SyncSender<Option<Vec<Cookie>>>),
    Clear,
    Toast(String),
    /// Login is over: hide the window and let go of the browser.
    Finish,
    /// Bring the window to the front if there is one.
    Front,
}

/// Window → worker.
pub enum Message {
    /// The number tells which `show`/`browse` it belongs to.
    Event(u32, Event),
    /// The player closed the window; nothing follows.
    Closed,
    Broken(i32),
}

pub struct WebHost {
    send: Box<dyn Fn(Order) -> bool + Send + Sync>,
    inbox: Mutex<Receiver<Message>>,
    /// Counts `show`/`browse`; events of earlier ones are stale.
    turn: AtomicU32,
    pages: AtomicU32,
}

impl WebHost {
    pub fn new(
        send: impl Fn(Order) -> bool + Send + Sync + 'static,
        inbox: Receiver<Message>,
    ) -> Self {
        WebHost {
            send: Box::new(send),
            inbox: Mutex::new(inbox),
            turn: AtomicU32::new(0),
            pages: AtomicU32::new(0),
        }
    }

    /// `true` once something has been shown since the last `finish`.
    pub fn in_use(&self) -> bool {
        self.turn.load(Ordering::Relaxed) % 2 == 1
    }

    pub fn finish(&self) {
        self.next_turn(false);
        (self.send)(Order::Finish);
    }

    /// Turns are odd while the window is in use, even after `finish`.
    fn next_turn(&self, in_use: bool) -> u32 {
        let old = self.turn.load(Ordering::Relaxed);
        let new = match (old % 2 == 1, in_use) {
            (true, true) => old + 2,
            (false, false) => old,
            _ => old + 1,
        };
        self.turn.store(new, Ordering::Relaxed);
        new
    }

    fn query<T>(&self, order: impl FnOnce(SyncSender<Option<T>>) -> Order) -> Result<T> {
        let (tx, rx) = sync_channel(1);
        (self.send)(order(tx));
        let answer = rx.recv_timeout(ANSWER_TIMEOUT).ok().flatten();
        answer.ok_or(Error::Window(-1))
    }
}

impl Host for WebHost {
    fn show(&self, view: View) {
        (self.send)(Order::Show(self.next_turn(true), view));
    }

    fn browse(&self, page: Page) {
        (self.send)(Order::Browse(self.next_turn(true), page));
    }

    fn next(&self, timeout: Option<Duration>) -> Result<Option<Event>> {
        let inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        let until = timeout.map(|t| Instant::now() + t);
        loop {
            let message = match until {
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(t) => inbox.recv_timeout(t.saturating_duration_since(Instant::now())),
            };
            match message {
                Ok(Message::Event(turn, event)) if turn == self.turn.load(Ordering::Relaxed) => {
                    return Ok(Some(event))
                }
                Ok(Message::Event(..)) => {}
                Ok(Message::Closed) => return Err(Error::Cancelled),
                Ok(Message::Broken(code)) => return Err(Error::Window(code)),
                Err(RecvTimeoutError::Timeout) => return Ok(None),
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Cancelled),
            }
        }
    }

    fn navigate(&self, url: &str) {
        (self.send)(Order::Navigate(url.to_owned()));
    }

    fn open_page(&self, url: &str) -> PageId {
        let id = PageId(self.pages.fetch_add(1, Ordering::Relaxed) + 1);
        (self.send)(Order::Open(id, url.to_owned()));
        id
    }

    fn close_page(&self, page: PageId) {
        (self.send)(Order::Close(page));
    }

    fn run(&self, page: PageId, script: &str) -> Result<String> {
        self.query(|tx| Order::Run(page, script.to_owned(), tx))
    }

    fn cookies(&self, url: &str) -> Result<Vec<Cookie>> {
        self.query(|tx| Order::Cookies(url.to_owned(), tx))
    }

    fn clear_site_data(&self) {
        (self.send)(Order::Clear);
    }

    fn toast(&self, text: &str) {
        (self.send)(Order::Toast(text.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::sync::Arc;

    use yehan_channels::host::{Reply, MAIN};

    use super::*;

    fn reply(action: &str) -> Event {
        Event::Reply(Reply {
            action: action.into(),
            values: Vec::new(),
        })
    }

    #[test]
    fn events_of_an_earlier_view_are_dropped() {
        let (tx, rx) = channel();
        let turns = Arc::new(Mutex::new(Vec::new()));
        let host = WebHost::new(
            {
                let turns = turns.clone();
                move |o| {
                    if let Order::Show(t, _) | Order::Browse(t, _) = o {
                        turns.lock().unwrap().push(t);
                    }
                    true
                }
            },
            rx,
        );
        assert!(!host.in_use());
        host.show(View::Busy(String::new()));
        host.browse(Page::new("https://a"));
        assert!(host.in_use());
        let turns = turns.lock().unwrap().clone();
        tx.send(Message::Event(turns[0], reply("old"))).unwrap();
        tx.send(Message::Event(turns[1], reply("new"))).unwrap();
        assert_eq!(host.next(None).unwrap(), Some(reply("new")));
        assert_eq!(host.next(Some(Duration::ZERO)).unwrap(), None);
        host.finish();
        assert!(!host.in_use());
        tx.send(Message::Event(turns[1], reply("late"))).unwrap();
        assert_eq!(host.next(Some(Duration::ZERO)).unwrap(), None);
        tx.send(Message::Broken(5)).unwrap();
        assert_eq!(host.next(None), Err(Error::Window(5)));
        drop(tx);
        assert_eq!(host.next(None), Err(Error::Cancelled));
        // The window is gone: questions fail instead of waiting.
        assert_eq!(host.run(MAIN, "1"), Err(Error::Window(-1)));
    }
}
