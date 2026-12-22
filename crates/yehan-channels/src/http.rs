//! HTTP for the channel protocols, on WinHTTP. Certificates are checked by Windows and
//! cookies are never kept behind the adapter's back: use `cookies::Jar`.

use crate::Error;

pub const DEFAULT_TIMEOUT_MS: u32 = 15_000;

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub follow_redirects: bool,
    /// For the whole answer to start; long polls need more than the default.
    pub timeout_ms: u32,
}

impl Request {
    fn new(method: &'static str, url: &str) -> Self {
        Request {
            method,
            url: url.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
            follow_redirects: true,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    pub fn get(url: &str) -> Self {
        Self::new("GET", url)
    }

    pub fn post(url: &str) -> Self {
        Self::new("POST", url)
    }

    /// Append URL-encoded parameters.
    pub fn query<K: AsRef<str>, V: AsRef<str>>(mut self, pairs: &[(K, V)]) -> Self {
        let separator = if self.url.contains('?') { '&' } else { '?' };
        self.url.push(separator);
        self.url.push_str(&crate::codec::form(pairs));
        self
    }

    /// `application/x-www-form-urlencoded` body.
    pub fn form<K: AsRef<str>, V: AsRef<str>>(self, pairs: &[(K, V)]) -> Self {
        self.header("Content-Type", "application/x-www-form-urlencoded")
            .body(crate::codec::form(pairs))
    }

    /// Replaces a header of the same name.
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    pub fn no_redirects(mut self) -> Self {
        self.follow_redirects = false;
        self
    }

    pub fn timeout_ms(mut self, ms: u32) -> Self {
        self.timeout_ms = ms;
        self
    }

    pub fn header_value(&self, name: &str) -> Option<&str> {
        find(&self.headers, name)
    }
}

fn find<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let header = headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
    header.map(|(_, v)| v.as_str())
}

/// Gzip is already unpacked. `Set-Cookie` appears once per cookie.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        find(&self.headers, name)
    }
}

/// The connection failed; `os` is the WinHTTP or Windows error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("网络请求失败（{os}）")]
pub struct HttpError {
    pub os: u32,
}

impl HttpError {
    pub fn at(self, step: &'static str) -> Error {
        Error::Network {
            step,
            code: self.os,
        }
    }
}

pub trait Http: Send + Sync {
    fn send(&self, request: &Request) -> Result<Response, HttpError>;
}

#[cfg(windows)]
pub use win::WinHttp;

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED, ERROR_INVALID_PARAMETER};
    use windows_sys::Win32::Networking::WinHttp::*;

    use super::{Http, HttpError, Request, Response};

    /// Answers larger than this are not what we asked for.
    const MAX_BODY: usize = 4 * 1024 * 1024;

    pub struct WinHttp;

    struct Handle(*mut c_void);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: owned WinHTTP handle.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn last() -> HttpError {
        // SAFETY: reads the thread's last error.
        HttpError {
            os: unsafe { GetLastError() },
        }
    }

    fn open(h: *mut c_void) -> Result<Handle, HttpError> {
        if h.is_null() {
            Err(last())
        } else {
            Ok(Handle(h))
        }
    }

    fn check(ok: i32) -> Result<(), HttpError> {
        if ok != 0 {
            Ok(())
        } else {
            Err(last())
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn set_option(h: &Handle, option: u32, value: u32) -> Result<(), HttpError> {
        // SAFETY: the option takes a DWORD, passed with its size.
        check(unsafe { WinHttpSetOption(h.0, option, (&value as *const u32).cast(), 4) })
    }

    fn headers_of(request: &Handle) -> Result<(u16, Vec<(String, String)>), HttpError> {
        let mut size = 0u32;
        // SAFETY: first call asks for the size in bytes, second fills that buffer.
        let raw = unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut size,
                std::ptr::null_mut(),
            );
            let mut raw = vec![0u16; size as usize / 2 + 1];
            check(WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                raw.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
            ))?;
            raw.truncate(size as usize / 2);
            String::from_utf16_lossy(&raw)
        };
        let mut lines = raw.split("\r\n");
        let status = lines
            .next()
            .and_then(|l| l.split(' ').nth(1)?.parse().ok())
            .unwrap_or(0);
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
            .collect();
        Ok((status, headers))
    }

    impl Http for WinHttp {
        fn send(&self, r: &Request) -> Result<Response, HttpError> {
            let mut body = Vec::new();
            let answer = self.stream(r, &mut |_, data| {
                body.extend_from_slice(data);
                body.len() <= MAX_BODY
            })?;
            Ok(Response { body, ..answer })
        }
    }

    impl WinHttp {
        /// Like `send`, but hands the body to `on_data` piece by piece, together with the
        /// status and headers, and returns the answer without it. `false` ends the transfer
        /// with an error.
        pub fn stream(
            &self,
            r: &Request,
            on_data: &mut dyn FnMut(&Response, &[u8]) -> bool,
        ) -> Result<Response, HttpError> {
            let bad = HttpError {
                os: ERROR_INVALID_PARAMETER,
            };
            let url = url::Url::parse(&r.url).map_err(|_| bad)?;
            let secure = match url.scheme() {
                "https" => true,
                "http" => false,
                _ => return Err(bad),
            };
            let host = wide(url.host_str().ok_or(bad)?);
            let port = url.port_or_known_default().ok_or(bad)?;
            // Everything after the host exactly as the adapter wrote it: some channels
            // sign the query and would notice a different encoding.
            let rest = r.url.split_once("://").map_or("", |(_, rest)| rest);
            let target = rest.find(['/', '?']).map_or("/", |i| &rest[i..]);
            let target = target.split('#').next().unwrap_or("/");
            let target = if target.starts_with('?') {
                format!("/{target}")
            } else {
                target.to_owned()
            };
            if target.chars().any(char::is_control) {
                return Err(bad);
            }
            let mut headers = String::new();
            for (name, value) in &r.headers {
                if name.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                    return Err(bad);
                }
                headers.push_str(&format!("{name}: {value}\r\n"));
            }
            let agent = wide(r.header_value("User-Agent").unwrap_or("okhttp/3.12.1"));
            let (verb, target, headers) = (wide(r.method), wide(&target), wide(&headers));
            // SAFETY: every string is NUL-terminated and outlives its call; handles are
            // closed in reverse order; buffers are passed with their exact lengths.
            unsafe {
                let session = open(WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                ))?;
                let wait = r.timeout_ms as i32;
                check(WinHttpSetTimeouts(session.0, 8000, 8000, 15000, wait))?;
                let connection = open(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
                let request = open(WinHttpOpenRequest(
                    connection.0,
                    verb.as_ptr(),
                    target.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    WINHTTP_FLAG_ESCAPE_DISABLE | if secure { WINHTTP_FLAG_SECURE } else { 0 },
                ))?;
                let mut off = WINHTTP_DISABLE_COOKIES;
                if !r.follow_redirects {
                    off |= WINHTTP_DISABLE_REDIRECTS;
                }
                set_option(&request, WINHTTP_OPTION_DISABLE_FEATURE, off)?;
                // Sends Accept-Encoding and unpacks; older Windows simply gets plain text.
                let _ = set_option(
                    &request,
                    WINHTTP_OPTION_DECOMPRESSION,
                    WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
                );
                if headers.len() > 1 {
                    check(WinHttpAddRequestHeaders(
                        request.0,
                        headers.as_ptr(),
                        u32::MAX,
                        WINHTTP_ADDREQ_FLAG_ADD,
                    ))?;
                }
                check(WinHttpSendRequest(
                    request.0,
                    std::ptr::null(),
                    0,
                    r.body.as_ptr().cast(),
                    r.body.len() as u32,
                    r.body.len() as u32,
                    0,
                ))?;
                check(WinHttpReceiveResponse(request.0, std::ptr::null_mut()))?;
                let (status, headers) = headers_of(&request)?;
                let answer = Response {
                    status,
                    headers,
                    body: Vec::new(),
                };
                let mut chunk = [0u8; 16 * 1024];
                loop {
                    let mut read = 0u32;
                    check(WinHttpReadData(
                        request.0,
                        chunk.as_mut_ptr().cast(),
                        chunk.len() as u32,
                        &mut read,
                    ))?;
                    if read == 0 {
                        break;
                    }
                    if !on_data(&answer, &chunk[..read as usize]) {
                        return Err(HttpError {
                            os: ERROR_CANCELLED,
                        });
                    }
                }
                Ok(answer)
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        use super::*;

        /// Answers one connection with `answer` and returns what was asked.
        fn serve(answer: &'static [u8]) -> (String, std::thread::JoinHandle<String>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let thread = std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = s.read(&mut buf).unwrap();
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length: ")?
                                .parse()
                                .ok()
                        })
                        .unwrap_or(0usize);
                    if body.len() >= length {
                        s.write_all(answer).unwrap();
                        return text;
                    }
                }
            });
            (base, thread)
        }

        #[test]
        fn sends_and_reads_exactly_what_is_meant() {
            let (base, server) = serve(
                b"HTTP/1.1 302 Found\r\nLocation: /next\r\nSet-Cookie: a=1; Path=/\r\nSet-Cookie: b=2\r\nContent-Length: 2\r\n\r\nhi",
            );
            let r = Request::post(&format!("{base}/p/a%2Fb?x=%7E&y=1|2#frag"))
                .header("X-Sign", "s+/=")
                .header("X-Empty", "")
                .header("User-Agent", "Phone 1")
                .body("名=1")
                .no_redirects();
            let a = WinHttp.send(&r).unwrap();
            assert_eq!((a.status, a.text().as_str()), (302, "hi"));
            assert_eq!(a.header("location"), Some("/next"));
            let cookies = a.headers.iter().filter(|(n, _)| n == "Set-Cookie").count();
            assert_eq!(cookies, 2);
            let asked = server.join().unwrap();
            assert!(
                asked.starts_with("POST /p/a%2Fb?x=%7E&y=1|2 HTTP/1.1"),
                "{asked}"
            );
            assert!(asked.contains("X-Sign: s+/=\r\n"));
            let empty = asked.lines().find(|l| l.starts_with("X-Empty:")).unwrap();
            assert_eq!(empty.trim_end(), "X-Empty:");
            assert!(asked.contains("User-Agent: Phone 1\r\n"));
            assert!(asked.ends_with("\r\n\r\n名=1"));
        }

        #[test]
        fn a_long_body_arrives_in_pieces_and_can_be_stopped() {
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789";
            let (base, _server) = serve(answer);
            let mut got = Vec::new();
            let a = WinHttp.stream(&Request::get(&base), &mut |head, data| {
                assert_eq!(
                    (head.status, head.header("content-length")),
                    (200, Some("10"))
                );
                got.extend_from_slice(data);
                true
            });
            assert_eq!((got.as_slice(), a.unwrap().body.len()), (&answer[39..], 0));
            let (base, _server) = serve(answer);
            let stopped = WinHttp.stream(&Request::get(&base), &mut |_, _| false);
            assert_eq!(stopped.err().map(|e| e.os), Some(ERROR_CANCELLED));
        }

        #[test]
        fn header_injection_and_odd_schemes_are_refused() {
            let r = Request::get("http://127.0.0.1:9/").header("A", "b\r\nC: d");
            assert!(WinHttp.send(&r).is_err());
            assert!(WinHttp.send(&Request::get("file:///c:/x")).is_err());
        }
    }
}
