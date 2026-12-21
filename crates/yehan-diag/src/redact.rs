//! Line redaction. Order matters and is chosen so the result is idempotent:
//! 1. URL query/fragment  → `?<redacted>` (scheme://authority/path is kept)
//! 2. e-mail              → `<email>`
//! 3. `X:\Users\<name>`   → `X:\Users\<user>` (also `/` separators; a name
//!    with spaces is covered when a separator follows it)
//! 4. tokens              → `<token>`: runs of `[A-Za-z0-9+/_-]` of length >= 24
//!    (plus up to two `=` of base64 padding)
//!    that contain both a letter and a digit. Runs containing `/`, `-` or `_`
//!    count only if some segment between them is >= 16 chars or the run is
//!    UUID-like (>= 4 hex groups), so URL paths (`/api/v1/users/profile`) and
//!    names like `1-x86_64-pc-windows-msvc` survive while base64/hex is caught.
//! 5. digit runs          → CN mobile (`1[3-9]` + 9 digits, exactly 11) `<phone>`,
//!    other runs of >= 7 digits `<n>`; shorter runs (versions, times, pids) stay.
//!
//! All classes are ASCII-only, so Chinese text is never touched.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};

static URL_QUERY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([A-Za-z][A-Za-z0-9+.\-]*://[^\s?#]*)[?#]\S*").expect("url regex")
});
static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")
        .expect("email regex")
});
static USER_DIR: LazyLock<Regex> = LazyLock::new(|| {
    // First alternative: a name with spaces, only when a separator follows;
    // otherwise the name ends at the first whitespace.
    Regex::new(r#"(?i)([A-Z]:[\\/]+Users[\\/]+)(?:[^\\/\r\n"'<>|:*?]+([\\/])|[^\\/\s"'<>|:*?]+)"#)
        .expect("user dir regex")
});
static TOKEN_CANDIDATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9+/_\-]{24,}={0,2}").expect("token regex"));
static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+").expect("digit regex"));

fn is_token(s: &str) -> bool {
    let has_digit = s.bytes().any(|b| b.is_ascii_digit());
    let has_alpha = s.bytes().any(|b| b.is_ascii_alphabetic());
    if !(has_digit && has_alpha) {
        return false;
    }
    let segs: Vec<&str> = s.split(['/', '-', '_']).collect();
    if segs.len() == 1 || segs.iter().any(|g| g.len() >= 16) {
        return true;
    }
    // UUID-like: several dash/underscore separated hex groups.
    segs.len() >= 4
        && segs
            .iter()
            .all(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn is_cn_mobile(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 11 && b[0] == b'1' && (b'3'..=b'9').contains(&b[1])
}

fn apply<'a>(cur: Cow<'a, str>, f: impl FnOnce(&str) -> Cow<'_, str>) -> Cow<'a, str> {
    let next = match f(&cur) {
        Cow::Borrowed(_) => None,
        Cow::Owned(s) if s != *cur => Some(s),
        Cow::Owned(_) => None,
    };
    match next {
        Some(s) => Cow::Owned(s),
        None => cur,
    }
}

/// See the module docs; public contract in `crate::redact`.
///
/// The pipeline is repeated until nothing changes (bounded), which makes the
/// function idempotent even for contrived inputs where one placeholder splits
/// a run into pieces that a later pass would classify differently.
pub fn redact(line: &str) -> Cow<'_, str> {
    let mut cur = pass(Cow::Borrowed(line));
    for _ in 0..4 {
        match pass(Cow::Borrowed(&cur)) {
            Cow::Borrowed(_) => break,
            Cow::Owned(next) => cur = Cow::Owned(next),
        }
    }
    cur
}

fn pass(s: Cow<'_, str>) -> Cow<'_, str> {
    let s = apply(s, |t| URL_QUERY.replace_all(t, "${1}?<redacted>"));
    let s = apply(s, |t| EMAIL.replace_all(t, "<email>"));
    let s = apply(s, |t| USER_DIR.replace_all(t, "${1}<user>${2}"));
    let s = apply(s, |t| {
        TOKEN_CANDIDATE.replace_all(t, |c: &Captures<'_>| {
            let m = &c[0];
            if is_token(m) {
                "<token>".to_string()
            } else {
                m.to_string()
            }
        })
    });
    apply(s, |t| {
        DIGITS.replace_all(t, |c: &Captures<'_>| {
            let d = &c[0];
            if is_cn_mobile(d) {
                "<phone>".to_string()
            } else if d.len() >= 7 {
                "<n>".to_string()
            } else {
                d.to_string()
            }
        })
    })
}
