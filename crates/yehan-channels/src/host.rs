//! What an adapter can put in front of the player. One window; at any time it shows
//! either a web page of the channel (`browse`) or one of 夜函's own views (`show`).

use std::time::Duration;

use crate::cookies::Cookie;
use crate::{Error, Result};

/// The page opened with `browse` is `MAIN`; `open_page` puts further ones on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageId(pub u32);

pub const MAIN: PageId = PageId(0);

/// A web page of the channel, in a browser of its own for this account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub url: String,
    /// `None`: the browser's own.
    pub user_agent: Option<String>,
    /// Run in every document before the page's scripts. They talk to the adapter with
    /// `window.chrome.webview.postMessage("text")`, which arrives as `Event::Message`.
    pub scripts: Vec<String>,
    /// Address schemes of the channel's phone app (`auth`, `honorid`). Navigations to
    /// them are stopped and reported as `Event::Scheme`.
    pub schemes: Vec<&'static str>,
    /// Keep the browser's cookies for the next login of this account.
    pub keep_cookies: bool,
    /// Size of the page area in CSS pixels.
    pub size: (u32, u32),
    /// Quiet buttons above the page, `(action, label)`, e.g. another way to log in.
    /// They arrive as `Event::Reply` without values.
    pub links: Vec<(&'static str, String)>,
}

impl Page {
    pub fn new(url: impl Into<String>) -> Self {
        Page {
            url: url.into(),
            user_agent: None,
            scripts: Vec::new(),
            schemes: Vec::new(),
            keep_cookies: true,
            size: (480, 680),
            links: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    /// Digits; shows the phone keypad layout hint only, no formatting.
    Phone,
    Password,
    /// A short code with a button next to it that replies with this action
    /// (e.g. `"send_code"`) without checking the other fields being filled in.
    Code {
        action: &'static str,
        label: &'static str,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub id: &'static str,
    pub label: String,
    pub kind: FieldKind,
    pub value: String,
    pub max_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Qr {
    /// 夜函 draws the code for this text.
    Text(String),
    /// The channel sent a picture.
    Image { mime: &'static str, base64: String },
}

/// 夜函's own views, in its own style. Texts are plain Chinese, no markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    /// Something is going on; no input.
    Busy(String),
    Form {
        title: String,
        /// One or two sentences of help below the title.
        note: String,
        fields: Vec<Field>,
        /// Label of the main button; it replies with the action `"submit"`.
        submit: String,
        /// Further quiet buttons: `(action, label)`, e.g. to change the way to log in.
        links: Vec<(&'static str, String)>,
        /// What was wrong with the previous try. Shown near the main button.
        error: Option<String>,
        /// The button with this action stays off for so many seconds.
        cooldown: Option<(&'static str, u32)>,
    },
    /// Pick one of several accounts; replies with the action `"choose"` and `id`.
    Choose {
        title: String,
        note: String,
        options: Vec<Choice>,
    },
    Qr {
        title: String,
        note: String,
        code: Qr,
        links: Vec<(&'static str, String)>,
    },
}

/// The player pressed something in a `View`. The view shows itself as busy until the
/// adapter shows the next one.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Reply {
    pub action: String,
    pub values: Vec<(String, String)>,
}

impl Reply {
    pub fn value(&self, id: &str) -> &str {
        let field = self.values.iter().find(|(k, _)| k == id);
        field.map_or("", |(_, v)| v.as_str())
    }
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reply({})", self.action)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    Reply(Reply),
    /// The page is at this address now (also after in-page changes and redirects).
    Url {
        page: PageId,
        url: String,
    },
    /// A navigation to one of `Page::schemes`.
    Scheme {
        page: PageId,
        url: String,
    },
    /// Loading finished; `ok` is false for errors.
    Loaded {
        page: PageId,
        url: String,
        ok: bool,
    },
    /// `postMessage` from a script. ANY page can send these: check everything.
    /// `url` is the page that sent it.
    Message {
        page: PageId,
        url: String,
        text: String,
    },
    /// A page on top was closed by the player or by itself.
    PageClosed {
        page: PageId,
    },
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Addresses and messages can carry tokens.
        match self {
            Self::Reply(r) => write!(f, "{r:?}"),
            Self::Url { page, .. } => write!(f, "Url({})", page.0),
            Self::Scheme { page, .. } => write!(f, "Scheme({})", page.0),
            Self::Loaded { page, ok, .. } => write!(f, "Loaded({}, {ok})", page.0),
            Self::Message { page, .. } => write!(f, "Message({})", page.0),
            Self::PageClosed { page } => write!(f, "PageClosed({})", page.0),
        }
    }
}

pub trait Host: Send + Sync {
    /// Replace the window's content by one of 夜函's views.
    fn show(&self, view: View);

    /// Replace the window's content by a web page. Closes earlier pages.
    fn browse(&self, page: Page);

    /// The next event. `Ok(None)` after `timeout`; `Err(Cancelled)` as soon as the player
    /// has closed the window. `None` waits as long as it takes.
    fn next(&self, timeout: Option<Duration>) -> Result<Option<Event>>;

    /// Send the main page elsewhere.
    fn navigate(&self, url: &str);

    /// Another page on top of the current one, as the phone app would open it, with the
    /// same user agent, scripts and schemes.
    fn open_page(&self, url: &str) -> PageId;
    fn close_page(&self, page: PageId);

    /// Run a script and return its result as JSON text (`"null"` if it has none).
    fn run(&self, page: PageId, script: &str) -> Result<String>;

    /// The browser's cookies for this address, including HttpOnly ones.
    fn cookies(&self, url: &str) -> Result<Vec<Cookie>>;

    /// Forget everything the pages stored (cookies, storage).
    fn clear_site_data(&self);

    /// A short message over the page, for some seconds.
    fn toast(&self, text: &str);
}

/// Show a view and wait for the answer.
pub fn ask(host: &dyn Host, view: View) -> Result<Reply> {
    host.show(view);
    loop {
        if let Some(Event::Reply(reply)) = host.next(None)? {
            return Ok(reply);
        }
    }
}

/// Let the player pick; a single option is taken without asking.
pub fn choose(host: &dyn Host, title: &str, note: &str, options: Vec<Choice>) -> Result<String> {
    match options.as_slice() {
        [] => Err(Error::Unexpected { step: "choose" }),
        [only] => Ok(only.id.clone()),
        _ => {
            let known: Vec<String> = options.iter().map(|o| o.id.clone()).collect();
            let view = View::Choose {
                title: title.to_owned(),
                note: note.to_owned(),
                options,
            };
            let reply = ask(host, view)?;
            let id = reply.value("id").to_owned();
            known
                .contains(&id)
                .then_some(id)
                .ok_or(Error::Unexpected { step: "choose" })
        }
    }
}
