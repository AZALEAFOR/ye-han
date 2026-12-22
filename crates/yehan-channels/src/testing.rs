//! Offline stand-ins for the network, the window, the clock and chance.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use crate::cookies::Cookie;
use crate::device::Device;
use crate::host::{Event, Host, Page, PageId, Reply, View};
use crate::http::{Http, HttpError, Request, Response};
use crate::{Cx, Error, Result};

/// 2026-12-22 08:00:00 UTC.
pub const NOW_MS: i64 = 1_798_099_200_000;

type Handler = Box<dyn Fn(&Request) -> Response + Send + Sync>;

/// Answers requests whose URL contains a given text. The newest matching rule wins;
/// anything unexpected fails like a dead connection.
#[derive(Default)]
pub struct FakeHttp {
    rules: Mutex<Vec<(String, Handler)>>,
    seen: Mutex<Vec<Request>>,
}

impl FakeHttp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on(&self, url_part: &str, status: u16, body: &str) {
        let answer = Response {
            status,
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
        };
        self.on_call(url_part, move |_| answer.clone());
    }

    pub fn on_call(
        &self,
        url_part: &str,
        answer: impl Fn(&Request) -> Response + Send + Sync + 'static,
    ) {
        let rule: (String, Handler) = (url_part.to_owned(), Box::new(answer));
        self.rules.lock().unwrap().push(rule);
    }

    /// Accept the game exchange for any session and name the user `username`.
    pub fn accept_uni_sauth(&self, username: &str) {
        let login = crate::codec::b64(serde_json::json!({ "username": username }).to_string());
        let answer = serde_json::json!({"code": 200, "unisdk_login_json": login});
        self.on("/sdk/uni_sauth", 200, &answer.to_string());
    }

    pub fn requests(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }

    /// The requests to one address, oldest first.
    pub fn sent_to(&self, url_part: &str) -> Vec<Request> {
        let all = self.requests();
        all.into_iter()
            .filter(|r| r.url.contains(url_part))
            .collect()
    }
}

impl Http for FakeHttp {
    fn send(&self, request: &Request) -> std::result::Result<Response, HttpError> {
        self.seen.lock().unwrap().push(request.clone());
        let rules = self.rules.lock().unwrap();
        let rule = rules
            .iter()
            .rev()
            .find(|(p, _)| request.url.contains(p.as_str()));
        rule.map(|(_, answer)| answer(request))
            .ok_or(HttpError { os: 12029 })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    View(View),
    Browse(Page),
    Navigate(String),
    Open(String),
    Close(PageId),
    Run(PageId, String),
    Clear,
    Toast(String),
}

/// Plays back events and writes down what was shown. When the events run out the player
/// "closes the window".
#[derive(Default)]
pub struct FakeHost {
    events: Mutex<VecDeque<Event>>,
    shown: Mutex<Vec<Shown>>,
    pub cookies: Mutex<Vec<Cookie>>,
}

impl FakeHost {
    pub fn push(&self, event: Event) {
        self.events.lock().unwrap().push_back(event);
    }

    pub fn reply(&self, action: &str, values: &[(&str, &str)]) {
        self.push(Event::Reply(Reply {
            action: action.to_owned(),
            values: values
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }));
    }

    pub fn shown(&self) -> Vec<Shown> {
        self.shown.lock().unwrap().clone()
    }

    fn note(&self, s: Shown) {
        self.shown.lock().unwrap().push(s);
    }
}

impl Host for FakeHost {
    fn show(&self, view: View) {
        self.note(Shown::View(view));
    }
    fn browse(&self, page: Page) {
        self.note(Shown::Browse(page));
    }
    fn next(&self, _timeout: Option<Duration>) -> Result<Option<Event>> {
        let event = self.events.lock().unwrap().pop_front();
        event.map(Some).ok_or(Error::Cancelled)
    }
    fn navigate(&self, url: &str) {
        self.note(Shown::Navigate(url.to_owned()));
    }
    fn open_page(&self, url: &str) -> PageId {
        self.note(Shown::Open(url.to_owned()));
        let opened = self
            .shown()
            .iter()
            .filter(|s| matches!(s, Shown::Open(_)))
            .count();
        PageId(opened as u32)
    }
    fn close_page(&self, page: PageId) {
        self.note(Shown::Close(page));
    }
    fn run(&self, page: PageId, script: &str) -> Result<String> {
        self.note(Shown::Run(page, script.to_owned()));
        Ok("null".into())
    }
    fn cookies(&self, _url: &str) -> Result<Vec<Cookie>> {
        Ok(self.cookies.lock().unwrap().clone())
    }
    fn clear_site_data(&self) {
        self.note(Shown::Clear);
    }
    fn toast(&self, text: &str) {
        self.note(Shown::Toast(text.to_owned()));
    }
}

/// Everything a `Cx` needs, with a fixed clock and "random" bytes 0, 1, 2, …
pub struct Bench<'a> {
    pub http: &'a FakeHttp,
    pub host: FakeHost,
    pub device: Device,
}

impl<'a> Bench<'a> {
    pub fn new(http: &'a FakeHttp) -> Self {
        Bench {
            http,
            host: FakeHost::default(),
            device: Device {
                udid: "0123456789abcdef".into(),
                imei: "123456789012345".into(),
            },
        }
    }

    pub fn cx(&self) -> Cx<'_> {
        Cx {
            http: self.http,
            host: &self.host,
            device: &self.device,
            now_ms: || NOW_MS,
            random: |buf| {
                for (i, b) in buf.iter_mut().enumerate() {
                    *b = i as u8;
                }
            },
        }
    }
}
