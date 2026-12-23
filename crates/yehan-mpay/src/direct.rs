//! Channel accounts without a phone: the player signs in on the channel's own page once,
//! 夜函 keeps the result encrypted and confirms the game's sign-in with it from then on.
//! Runs in the sign-in process, in place of NetEase's component.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use yehan_channels::confirm::{confirm, device_unknown, register, Handover};
use yehan_channels::device::os_random;
use yehan_channels::host::{ask, Choice, Host, View};
use yehan_channels::http::{Http, HttpError, Request, Response, WinHttp};
use yehan_channels::{adapters, Adapter, Cx, Error, Packet, Result};

use crate::component::GAME_ID;
use crate::proto::*;
use crate::pump::Pump;
use crate::signin::{say, Commands};
use crate::store::Account;
use crate::web::{Assets, Order, Signal, WebHost, Window, WindowOptions};

/// A confirmation prepared this long ago is made anew; channels and NetEase give no
/// limit, upstream prepares one for every sign-in.
const FRESH: Duration = Duration::from_secs(60);
const WEB_DIR: &str = "web";

pub enum Outcome {
    /// Standard input was closed.
    Over,
    /// The player wants to scan with the phone.
    Scan,
}

enum Input {
    Command(SignInCommand),
    Closed,
    Order(Order),
    Signal(Signal),
}

/// Network access that ends with the login: once the window is closed nothing more is
/// sent.
struct Net<'a> {
    inner: &'a dyn Http,
    over: &'a AtomicBool,
}

impl Http for Net<'_> {
    fn send(&self, request: &Request) -> std::result::Result<Response, HttpError> {
        const CANCELLED: u32 = 1223;
        if self.over.load(Ordering::Relaxed) {
            return Err(HttpError { os: CANCELLED });
        }
        self.inner.send(request)
    }
}

/// Is there a way in without the phone, and does the player want it?
pub fn wanted(options: &SignInOptions) -> bool {
    options.channel.as_ref().is_some_and(|c| {
        adapters::find(&c.id).is_some() && !Account::load(Path::new(&options.data_dir), &c.id).scan
    })
}

/// Remember whether this account signs in by scanning. Only a scan that worked counts:
/// who opens the QR code and closes it again gets the login page next time.
pub fn prefer_scan(options: &SignInOptions, scan: bool) {
    change(options, |a| std::mem::replace(&mut a.scan, scan) != scan);
}

/// Remember whether NetEase refused the scanned login, see [`fresh_scan`].
pub fn doubt_scan(options: &SignInOptions, doubtful: bool) {
    change(options, |a| {
        std::mem::replace(&mut a.scan_doubtful, doubtful) != doubtful
    });
}

/// `edit` returns whether there is anything to store.
fn change(options: &SignInOptions, edit: impl Fn(&mut Account) -> bool) {
    if let Some(channel) = &options.channel {
        let mut account = Account::load(Path::new(&options.data_dir), &channel.id);
        if edit(&mut account) {
            let _ = account.store();
        }
    }
}

/// Does this error speak against the stored login, rather than the connection?
pub fn login_refused(e: &Error) -> bool {
    !matches!(
        e,
        Error::Network { .. } | Error::Window(_) | Error::Cancelled
    )
}

/// A scan lasts about three days. Should the component still offer one that NetEase no
/// longer accepts, every entry would fail in the same way: take it away, so that the
/// component shows a new QR code. Call before the component is loaded.
pub fn fresh_scan(options: &SignInOptions) {
    let dir = Path::new(&options.data_dir);
    let doubtful = |c: &ChannelRef| Account::load(dir, &c.id).scan_doubtful;
    if !options.channel.as_ref().is_some_and(doubtful) {
        return;
    }
    // The process that was refused may hold the file for another moment.
    for _ in 0..20 {
        if remove_scans(dir).is_ok() {
            return doubt_scan(options, false);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Only the component's accounts for the game: a channel's own login stays.
fn remove_scans(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(GAME_ID) && name.contains("mpay.db") {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

pub fn host(
    options: &SignInOptions,
    channel_ref: &ChannelRef,
    commands: &Commands,
    assets: Assets,
) -> Outcome {
    let Some(adapter) = adapters::find(&channel_ref.id) else {
        return Outcome::Scan;
    };
    let dir = Path::new(&options.data_dir);
    let pump = Pump::new();
    commands.deliver_to({
        let mailbox = pump.mailbox();
        move |c| mailbox.send(c.map_or(Input::Closed, Input::Command))
    });

    let (events, inbox) = channel();
    let window = Window::new(
        WindowOptions {
            data_dir: dir.join(WEB_DIR),
            center: options.center,
            light: options.light,
            channel: channel_ref.name.clone(),
            assets,
        },
        events,
        {
            let mailbox = pump.mailbox();
            move |signal| {
                mailbox.send(Input::Signal(signal));
            }
        },
    );
    let web = WebHost::new(
        {
            let mailbox = pump.mailbox();
            move |order| mailbox.send(Input::Order(order))
        },
        inbox,
    );
    let over = Arc::new(AtomicBool::new(false));
    let (tickets, wanted_tickets) = channel();
    std::thread::spawn({
        let over = over.clone();
        let account = Account::load(dir, &channel_ref.id);
        let remember = options.remember;
        move || {
            let mut login = Login {
                adapter: adapter.as_ref(),
                net: Net {
                    inner: &WinHttp,
                    over: &over,
                },
                web: &web,
                account,
                remember,
                pause: std::thread::sleep,
            };
            login.serve(&wanted_tickets, &|event| {
                if !over.load(Ordering::Relaxed) {
                    say(&event);
                }
            });
        }
    });

    let mut outcome = Outcome::Over;
    pump.run(|input| {
        match input {
            Input::Closed => {
                over.store(true, Ordering::Relaxed);
                window.handle(Order::Finish);
                return false;
            }
            Input::Command(SignInCommand::Ticket) => {
                let _ = tickets.send(());
            }
            Input::Command(SignInCommand::Focus) => window.handle(Order::Front),
            Input::Order(order) if !over.load(Ordering::Relaxed) => window.handle(order),
            Input::Order(_) => {}
            Input::Signal(Signal::Shown) => say(&SignInEvent::Window),
            Input::Signal(Signal::Closed) => {
                over.store(true, Ordering::Relaxed);
                say(&SignInEvent::Dismissed);
            }
            Input::Signal(Signal::Scan) => {
                over.store(true, Ordering::Relaxed);
                outcome = Outcome::Scan;
                return false;
            }
        }
        true
    });
    outcome
}

struct Login<'a> {
    adapter: &'a dyn Adapter,
    net: Net<'a>,
    web: &'a dyn Screen,
    account: Account,
    remember: bool,
    pause: fn(Duration),
}

/// The window as the login needs it; a fake one in the tests.
trait Screen: Host {
    fn in_use(&self) -> bool;
    fn finish(&self);
}

impl Screen for WebHost {
    fn in_use(&self) -> bool {
        WebHost::in_use(self)
    }
    fn finish(&self) {
        WebHost::finish(self)
    }
}

fn now_ms() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_millis() as i64)
}

pub fn failed(e: &Error) -> SignInEvent {
    SignInEvent::Failed {
        trouble: match e {
            Error::Window(_) => Trouble::SignIn,
            Error::Network { .. } => Trouble::Network,
            _ => Trouble::Channel,
        },
        code: e.code(),
        step: Some(e.step().to_owned()),
    }
}

impl Login<'_> {
    /// Sign in, then answer one request for a ticket after the other.
    fn serve(&mut self, tickets: &Receiver<()>, tell: &dyn Fn(SignInEvent)) {
        let packet = match self.enter() {
            Ok(p) => p,
            Err(Error::Cancelled) => return tell(SignInEvent::Dismissed),
            Err(e) => return tell(failed(&e)),
        };
        tell(SignInEvent::SignedIn {
            login_channel: packet.get("login_channel").unwrap_or("").to_owned(),
        });
        let mut ready = Some((packet, Instant::now()));
        while tickets.recv().is_ok() {
            let packet = match ready.take() {
                Some((p, made)) if made.elapsed() < FRESH => Ok(p),
                _ => self.enter(),
            };
            match packet.and_then(|p| self.ticket(&p)) {
                Ok(h) => {
                    self.doubt(false);
                    tell(SignInEvent::Ticket {
                        login_channel: h.login_channel,
                        ticket: h.code,
                    });
                }
                Err(Error::Cancelled) => return tell(SignInEvent::Dismissed),
                Err(e) => {
                    self.doubt(login_refused(&e));
                    tell(failed(&e));
                }
            }
        }
    }

    /// A confirmation for this account: from what is stored if possible, otherwise the
    /// player signs in. The window is gone afterwards.
    fn enter(&mut self) -> Result<Packet> {
        let mut known = self.account.saved.is_some() && !self.account.doubtful;
        let result = loop {
            let tried = if known {
                self.packet()
            } else {
                self.sign_in().and_then(|()| {
                    self.web.show(View::Busy("正在确认账号".into()));
                    self.packet()
                })
            };
            match tried {
                Ok(p) => break Ok(p),
                Err(Error::Cancelled) => break Err(Error::Cancelled),
                Err(e @ Error::Window(_)) => break Err(e),
                // What is stored is no longer good for anything: straight to the login.
                Err(Error::Expired | Error::Refused { .. }) if known => known = false,
                // Nobody is looking at the window: 夜函 itself shows what went wrong.
                Err(e) if !self.web.in_use() => {
                    self.doubt(!matches!(e, Error::Network { .. }));
                    break Err(e);
                }
                Err(e) => {
                    if let Err(e) = self.explain(&e) {
                        break Err(e);
                    }
                    known = false;
                }
            }
        };
        if self.web.in_use() {
            self.web.finish();
        }
        result
    }

    /// Returns when the player wants to try again.
    fn explain(&self, e: &Error) -> Result<()> {
        let what = match e {
            Error::Network { .. } => "网络请求没有成功，请检查网络后再试",
            Error::Unexpected { .. } => "渠道返回了夜函不认识的内容，可能是对方改了登录方式",
            Error::Expired => "渠道说这次登录已失效，请重新登录",
            _ => "渠道没有接受这次登录",
        };
        let note = format!("{what}。（{}，{}）", e.step(), e.code());
        let again = Choice {
            id: "again".into(),
            label: "重新登录".into(),
            detail: String::new(),
        };
        ask(
            self.web,
            View::Choose {
                title: "登录没有完成".into(),
                note,
                options: vec![again],
            },
        )
        .map(|_| ())
    }

    fn sign_in(&mut self) -> Result<()> {
        let cx = Cx {
            http: &self.net,
            host: self.web,
            device: &self.account.device,
            now_ms,
            random: os_random,
        };
        self.account.saved = Some(self.adapter.login(&cx)?);
        self.account.doubtful = false;
        self.keep();
        Ok(())
    }

    /// Without this a stored login that the channel accepts but NetEase does not would
    /// fail in the same way for ever.
    fn doubt(&mut self, doubtful: bool) {
        if self.account.doubtful != doubtful {
            self.account.doubtful = doubtful;
            self.keep();
        }
    }

    fn packet(&mut self) -> Result<Packet> {
        let mut saved = self.account.saved.clone().unwrap_or_default();
        let cx = Cx {
            http: &self.net,
            host: self.web,
            device: &self.account.device,
            now_ms,
            random: os_random,
        };
        let result = self.adapter.packet(&cx, &mut saved);
        // Also after a failure: tokens may have been renewed before it.
        if self.account.saved.as_ref() != Some(&saved) {
            self.account.saved = Some(saved);
            self.keep();
        }
        result
    }

    fn ticket(&mut self, packet: &Packet) -> Result<Handover> {
        let mut new = false;
        loop {
            let computer = match &self.account.computer {
                Some(id) => id.clone(),
                None => {
                    new = true;
                    let mut unique = [0u8; 16];
                    os_random(&mut unique);
                    let unique: String = unique.iter().map(|b| format!("{b:02x}")).collect();
                    let id = register(&self.net, &unique)?;
                    self.account.computer = Some(id.clone());
                    self.keep();
                    id
                }
            };
            let pause = |time| {
                (self.pause)(time);
                !self.net.over.load(Ordering::Relaxed)
            };
            match confirm(&self.net, &computer, packet, &pause) {
                Err(e) if device_unknown(&e) && !new => self.account.computer = None,
                result => return result,
            }
        }
    }

    /// Failing to write only means that the player has to sign in again next time.
    fn keep(&self) {
        if self.remember && !self.net.over.load(Ordering::Relaxed) {
            let _ = self.account.store();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicU32;
    use std::sync::Mutex;

    use serde_json::{json, Value};
    use yehan_channels::cookies::Cookie;
    use yehan_channels::host::{Event, Page, PageId, Reply};

    use super::*;

    /// NetEase's service; the first computer id it hears of may be unknown to it.
    #[derive(Default)]
    struct Service {
        forget_first: bool,
        refuse: AtomicBool,
        registered: AtomicU32,
        sent: Mutex<Vec<String>>,
    }

    impl Http for Service {
        fn send(&self, r: &Request) -> std::result::Result<Response, HttpError> {
            self.sent.lock().unwrap().push(r.url.clone());
            let old = self.registered.load(Ordering::Relaxed) == 0;
            let body = if r.url.contains("/devices") {
                let n = self.registered.fetch_add(1, Ordering::Relaxed);
                format!(r#"{{"device":{{"id":"PC{n}"}}}}"#)
            } else if r.url.contains("create_login") && self.refuse.load(Ordering::Relaxed) {
                r#"{"code":1000}"#.into()
            } else if r.url.contains("create_login") && self.forget_first && old {
                r#"{"code":1311}"#.into()
            } else if r.url.contains("create_login") {
                r#"{"uuid":"U"}"#.into()
            } else if r.url.contains("/query") {
                r#"{"qrcode":{"status":2},"login_info":{"login_channel":"c","code":"CODE"}}"#.into()
            } else {
                "{}".into()
            };
            Ok(Response {
                status: 200,
                body: body.into_bytes(),
                ..Response::default()
            })
        }
    }

    #[derive(Default)]
    struct FakeScreen {
        used: AtomicBool,
        views: Mutex<Vec<View>>,
        finished: AtomicU32,
        /// Does the player press "again", or close the window?
        again: Mutex<u32>,
    }

    impl Host for FakeScreen {
        fn show(&self, view: View) {
            self.used.store(true, Ordering::Relaxed);
            self.views.lock().unwrap().push(view);
        }
        fn browse(&self, _: Page) {
            self.used.store(true, Ordering::Relaxed);
        }
        fn next(&self, _: Option<Duration>) -> Result<Option<Event>> {
            let mut left = self.again.lock().unwrap();
            if *left == 0 {
                return Err(Error::Cancelled);
            }
            *left -= 1;
            Ok(Some(Event::Reply(Reply {
                action: "choose".into(),
                values: vec![("id".into(), "again".into())],
            })))
        }
        fn navigate(&self, _: &str) {}
        fn open_page(&self, _: &str) -> PageId {
            PageId(1)
        }
        fn close_page(&self, _: PageId) {}
        fn run(&self, _: PageId, _: &str) -> Result<String> {
            Ok("null".into())
        }
        fn cookies(&self, _: &str) -> Result<Vec<Cookie>> {
            Ok(Vec::new())
        }
        fn clear_site_data(&self) {}
        fn toast(&self, _: &str) {}
    }

    impl Screen for FakeScreen {
        fn in_use(&self) -> bool {
            self.used.load(Ordering::Relaxed)
        }
        fn finish(&self) {
            self.used.store(false, Ordering::Relaxed);
            self.finished.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Answers `packet` with what the test lined up, then with success.
    #[derive(Default)]
    struct Channel {
        logins: AtomicU32,
        packets: Mutex<VecDeque<Error>>,
    }

    impl Adapter for Channel {
        fn login(&self, cx: &Cx) -> Result<Value> {
            cx.host.browse(Page::new("https://login"));
            let n = self.logins.fetch_add(1, Ordering::Relaxed);
            Ok(json!({"login": n, "renewed": 0}))
        }
        fn packet(&self, _: &Cx, saved: &mut Value) -> Result<Packet> {
            let n = saved["renewed"].as_u64().unwrap_or(0);
            saved["renewed"] = json!(n + 1);
            match self.packets.lock().unwrap().pop_front() {
                Some(e) => Err(e),
                None => Ok(Packet(vec![("login_channel".into(), "c".into())])),
            }
        }
    }

    struct Case {
        dir: std::path::PathBuf,
        service: Service,
        screen: FakeScreen,
        channel: Channel,
    }

    impl Case {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("夜函 直登 {name} {}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Case {
                dir,
                service: Service::default(),
                screen: FakeScreen::default(),
                channel: Channel::default(),
            }
        }

        fn saved(&self) -> Option<Value> {
            Account::load(&self.dir, "c").saved
        }

        /// One start of the process that is asked for `tickets` tickets.
        fn run(&self, tickets: usize) -> Vec<String> {
            let over = AtomicBool::new(false);
            let (tx, rx) = channel();
            (0..tickets).for_each(|_| tx.send(()).unwrap());
            drop(tx);
            let said = RefCell::new(Vec::new());
            Login {
                adapter: &self.channel,
                net: Net {
                    inner: &self.service,
                    over: &over,
                },
                web: &self.screen,
                account: Account::load(&self.dir, "c"),
                remember: true,
                pause: |_| {},
            }
            .serve(&rx, &|e| said.borrow_mut().push(format!("{e:?}")));
            said.into_inner()
        }
    }

    impl Drop for Case {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const DONE: [&str; 2] = ["SignedIn(c)", "Ticket(c)"];

    #[test]
    fn signs_in_once_and_then_never_shows_a_window() {
        let case = Case::new("once");
        assert_eq!(case.run(1), DONE);
        assert_eq!(case.screen.finished.load(Ordering::Relaxed), 1);
        assert_eq!(case.saved(), Some(json!({"login": 0, "renewed": 1})));

        // The next start of the same account.
        case.screen.views.lock().unwrap().clear();
        assert_eq!(case.run(1), DONE);
        assert!(!case.screen.in_use() && case.screen.views.lock().unwrap().is_empty());
        assert_eq!(case.channel.logins.load(Ordering::Relaxed), 1);
        assert_eq!(case.saved(), Some(json!({"login": 0, "renewed": 2})));
        // The computer is registered once as well.
        assert_eq!(case.service.registered.load(Ordering::Relaxed), 1);
        // Signing out inside the game asks for another ticket: from a new confirmation.
        assert_eq!(case.run(2), ["SignedIn(c)", "Ticket(c)", "Ticket(c)"]);
        assert_eq!(case.saved(), Some(json!({"login": 0, "renewed": 4})));
    }

    #[test]
    fn an_expired_or_refused_login_opens_the_window_again() {
        for error in [
            Error::Expired,
            Error::Refused {
                step: "uni_sauth",
                code: 5,
            },
        ] {
            let case = Case::new(error.step());
            case.run(0);
            case.channel.packets.lock().unwrap().push_back(error);
            assert_eq!(case.run(1), DONE);
            assert_eq!(case.channel.logins.load(Ordering::Relaxed), 2);
            assert_eq!(case.saved(), Some(json!({"login": 1, "renewed": 1})));
        }
    }

    #[test]
    fn a_network_failure_keeps_the_login_and_shows_no_window() {
        let case = Case::new("offline");
        case.run(0);
        case.channel
            .packets
            .lock()
            .unwrap()
            .push_back(Error::Network {
                step: "c.token",
                code: 12007,
            });
        assert_eq!(
            case.run(1),
            [r#"Failed(Network, 12007, Some("c.token"))"#],
            "夜函 itself explains it"
        );
        assert!(!case.screen.in_use());
        // Renewed tokens are kept although the step after that failed.
        assert_eq!(case.saved(), Some(json!({"login": 0, "renewed": 2})));
        assert_eq!(case.run(1), DONE);
    }

    #[test]
    fn a_login_netease_refuses_is_not_tried_for_ever() {
        let case = Case::new("doubtful");
        assert_eq!(case.run(1), DONE);
        case.service.refuse.store(true, Ordering::Relaxed);
        let said = case.run(1);
        assert!(said[1].starts_with("Failed(Channel"), "{said:?}");
        assert_eq!(case.channel.logins.load(Ordering::Relaxed), 1);
        case.service.refuse.store(false, Ordering::Relaxed);
        assert_eq!(case.run(1), DONE);
        assert_eq!(
            case.channel.logins.load(Ordering::Relaxed),
            2,
            "a new login"
        );
        assert_eq!(case.run(1), DONE);
        assert_eq!(case.channel.logins.load(Ordering::Relaxed), 2);

        // The same for an answer of the channel that makes no sense.
        let mut packets = case.channel.packets.lock().unwrap();
        packets.push_back(Error::Unexpected { step: "c.token" });
        drop(packets);
        assert_eq!(case.run(1).len(), 1);
        assert_eq!(case.run(1), DONE);
        assert_eq!(case.channel.logins.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn a_failure_in_the_open_window_is_explained_there() {
        let unexpected = Error::Unexpected { step: "c.page" };
        let case = Case::new("retry");
        *case.screen.again.lock().unwrap() = 1;
        case.channel
            .packets
            .lock()
            .unwrap()
            .push_back(unexpected.clone());
        assert_eq!(case.run(1), DONE);
        let views = case.screen.views.lock().unwrap();
        let explained = views
            .iter()
            .any(|v| matches!(v, View::Choose { note, .. } if note.contains("c.page")));
        assert!(explained);

        // Closing the window instead of trying again ends it.
        let case = Case::new("closed");
        case.channel.packets.lock().unwrap().push_back(unexpected);
        assert_eq!(case.run(1), ["Dismissed"]);
    }

    #[test]
    fn a_forgotten_computer_is_registered_again() {
        let mut case = Case::new("computer");
        case.service.forget_first = true;
        let mut account = Account::load(&case.dir, "c");
        account.computer = Some("OLD".into());
        account.store().unwrap();
        assert_eq!(case.run(1), DONE);
        let stored = Account::load(&case.dir, "c").computer;
        assert_eq!(stored.as_deref(), Some("PC0"));
    }

    fn options(dir: &Path, channel: &str) -> SignInOptions {
        SignInOptions {
            channel: Some(ChannelRef {
                id: channel.into(),
                name: channel.into(),
            }),
            dll: String::new(),
            data_dir: dir.display().to_string(),
            remember: true,
            center: (0, 0),
            light: false,
        }
    }

    #[test]
    fn a_refused_scan_leads_to_a_new_code() {
        let case = Case::new("rescan");
        let options = options(&case.dir, "ewan");
        assert!(!wanted(&options), "there is only the code to scan");
        fresh_scan(&options); // the very first time there is no folder yet
        let db = format!("{GAME_ID}-64-mpay.db");
        let official = "aecglf6ee4aaaarz-g-a50-64-mpay.db".to_owned();
        std::fs::create_dir_all(&case.dir).unwrap();
        for name in [&db, &official] {
            std::fs::write(case.dir.join(name), b"x").unwrap();
        }
        prefer_scan(&options, true);
        fresh_scan(&options);
        assert!(case.dir.join(&db).exists(), "a good login is kept");

        doubt_scan(&options, true);
        fresh_scan(&options);
        assert!(!case.dir.join(&db).exists());
        assert!(case.dir.join(&official).exists());
        let account = Account::load(&case.dir, "ewan");
        assert!(account.scan && !account.scan_doubtful);
    }

    #[test]
    fn a_lost_connection_does_not_cost_the_scan() {
        let (step, code) = ("netease.confirm", 1);
        assert!(login_refused(&Error::Refused { step, code: 1 }));
        assert!(login_refused(&Error::Expired));
        let offline = Error::Network { step, code };
        assert!(!login_refused(&offline));
        assert_eq!(
            format!("{:?}", failed(&offline)),
            r#"Failed(Network, 1, Some("netease.confirm"))"#
        );
        assert!(!login_refused(&Error::Cancelled));
    }

    #[test]
    fn scanning_is_remembered_only_after_it_worked() {
        let case = Case::new("scan");
        let options = options(&case.dir, "xiaomi");
        assert!(wanted(&options));
        prefer_scan(&options, false);
        assert!(!case.dir.exists(), "nothing to write down");
        prefer_scan(&options, true);
        assert!(!wanted(&options));
        prefer_scan(&options, false);
        assert!(wanted(&options));
        let official = SignInOptions {
            channel: None,
            ..options
        };
        assert!(!wanted(&official));
    }

    #[test]
    fn nothing_is_sent_once_the_window_is_closed() {
        let (service, over) = (Service::default(), AtomicBool::new(true));
        let net = Net {
            inner: &service,
            over: &over,
        };
        assert!(net.send(&Request::get("https://a")).is_err());
        assert!(service.sent.lock().unwrap().is_empty());
    }
}
