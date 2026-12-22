//! Cookies an adapter carries between the login window and its own requests.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::http::Response;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    /// Without leading dot.
    pub domain: String,
    /// Sent to this exact host only.
    #[serde(default)]
    pub host_only: bool,
    pub path: String,
    pub secure: bool,
    /// Seconds since 1970; `None`: until the browser closes.
    pub expires: Option<i64>,
}

impl std::fmt::Debug for Cookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cookie({} @ {}{})", self.name, self.domain, self.path)
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct Jar(pub Vec<Cookie>);

impl Jar {
    /// Replaces a cookie with the same name, domain and path.
    pub fn put(&mut self, cookie: Cookie) {
        self.0.retain(|c| {
            (&c.name, &c.domain, &c.path) != (&cookie.name, &cookie.domain, &cookie.path)
        });
        self.0.push(cookie);
    }

    /// Take over the `Set-Cookie` headers of an answer to `url`; removes expired ones.
    pub fn absorb(&mut self, url: &str, answer: &Response, now: i64) {
        let Ok(url) = Url::parse(url) else { return };
        for (name, value) in &answer.headers {
            if name.eq_ignore_ascii_case("set-cookie") {
                if let Some(cookie) = parse(value, &url, now) {
                    self.put(cookie);
                }
            }
        }
        self.0.retain(|c| c.expires.is_none_or(|e| e > now));
    }

    /// The cookies a browser would send to `url`, longest path first.
    pub fn matching(&self, url: &str, now: i64) -> Vec<&Cookie> {
        let Ok(url) = Url::parse(url) else {
            return Vec::new();
        };
        let host = url.host_str().unwrap_or("");
        let mut list: Vec<&Cookie> = self
            .0
            .iter()
            .filter(|c| c.expires.is_none_or(|e| e > now))
            .filter(|c| !c.secure || url.scheme() == "https")
            .filter(|c| {
                if c.host_only {
                    host == c.domain
                } else {
                    in_domain(host, &c.domain)
                }
            })
            .filter(|c| in_path(url.path(), &c.path))
            .collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        list
    }

    /// Value for a `Cookie` header; `None` when nothing matches.
    pub fn header(&self, url: &str, now: i64) -> Option<String> {
        let list = self.matching(url, now);
        let parts: Vec<String> = list
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        (!parts.is_empty()).then(|| parts.join("; "))
    }

    pub fn value(&self, url: &str, name: &str, now: i64) -> Option<&str> {
        let list = self.matching(url, now);
        list.into_iter()
            .find(|c| c.name == name)
            .map(|c| c.value.as_str())
    }
}

fn in_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

fn in_path(path: &str, base: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| base.ends_with('/') || rest.starts_with('/'))
}

fn parse(text: &str, url: &Url, now: i64) -> Option<Cookie> {
    let mut parts = text.split(';').map(str::trim);
    let (name, value) = parts.next()?.split_once('=')?;
    let host = url.host_str()?;
    let default_path = match url.path().rfind('/') {
        Some(i) if i > 0 => &url.path()[..i],
        _ => "/",
    };
    let mut cookie = Cookie {
        name: name.trim().to_owned(),
        value: value.trim().to_owned(),
        domain: host.to_owned(),
        host_only: true,
        path: default_path.to_owned(),
        secure: false,
        expires: None,
    };
    let mut max_age = None;
    for part in parts {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        match key.trim().to_ascii_lowercase().as_str() {
            "domain" if !value.is_empty() => {
                let domain = value.trim().trim_start_matches('.').to_ascii_lowercase();
                // A site must not set cookies for others or for a whole top level domain.
                if !in_domain(host, &domain) || !domain.contains('.') {
                    return None;
                }
                cookie.domain = domain;
                cookie.host_only = false;
            }
            "path" if value.starts_with('/') => cookie.path = value.trim().to_owned(),
            "secure" => cookie.secure = true,
            "max-age" => max_age = value.trim().parse::<i64>().ok(),
            "expires" => cookie.expires = http_date(value.trim()),
            _ => {}
        }
    }
    if let Some(age) = max_age {
        cookie.expires = Some(if age <= 0 { 0 } else { now.saturating_add(age) });
    }
    Some(cookie)
}

/// `Wed, 21 Oct 2026 07:28:00 GMT` and the variant with dashes; `None` if unreadable.
fn http_date(text: &str) -> Option<i64> {
    const MONTHS: &str = "janfebmaraprmayjunjulaugsepoctnovdec";
    let clean = text.replace('-', " ");
    let mut it = clean.split_whitespace().skip(1);
    let day: i64 = it.next()?.parse().ok()?;
    let month = it.next()?.get(..3)?.to_ascii_lowercase();
    let month = MONTHS.find(&month)? as i64 / 3 + 1;
    let mut year: i64 = it.next()?.parse().ok()?;
    if year < 100 {
        year += if year < 70 { 2000 } else { 1900 };
    }
    let mut clock = it.next()?.split(':').map(|n| n.parse::<i64>().ok());
    let (h, m, s) = (clock.next()??, clock.next()??, clock.next()??);
    // Days since 1970 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400 + h * 3600 + m * 60 + s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(cookies: &[&str]) -> Response {
        let headers = cookies
            .iter()
            .map(|c| ("Set-Cookie".to_owned(), c.to_string()))
            .collect();
        Response {
            headers,
            ..Response::default()
        }
    }

    #[test]
    fn follows_browser_rules() {
        let url = "https://joint.vivo.com.cn/h5/union/get?x=1";
        let mut jar = Jar::default();
        jar.absorb(
            url,
            &answer(&[
                "a=1; Domain=.vivo.com.cn; Path=/; Secure",
                "b=x=y; Path=/h5",
                "c=3",
                "evil=1; Domain=com.cn2",
                "old=1; Max-Age=0; Path=/",
                "d=4; Path=/; Expires=Wed, 21 Oct 2026 07:28:00 GMT",
            ]),
            1_000,
        );
        assert_eq!(jar.header(url, 1_000).unwrap(), "c=3; b=x=y; a=1; d=4");
        assert_eq!(
            jar.header("https://other.vivo.com.cn/", 1_000).unwrap(),
            "a=1"
        );
        assert_eq!(
            jar.header("http://joint.vivo.com.cn/", 1_000).unwrap(),
            "d=4"
        );
        assert_eq!(jar.header("https://notvivo.com.cn/", 1_000), None);
        assert_eq!(jar.value(url, "d", 1_792_567_679), Some("4"));
        assert_eq!(jar.value(url, "d", 1_792_567_680), None);
        jar.absorb(
            url,
            &answer(&["a=; Domain=vivo.com.cn; Path=/; Max-Age=0"]),
            1_000,
        );
        assert_eq!(jar.value(url, "a", 1_000), None);
    }
}
