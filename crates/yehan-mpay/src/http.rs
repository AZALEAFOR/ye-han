//! Minimal HTTPS client on WinHTTP for the few JSON calls of a channel sign-in.
//! One fixed host; certificates are checked by Windows.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;

pub const HOST: &str = "service.mkey.163.com";
const MAX_BODY: usize = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("网络请求失败（{0}）")]
    Os(u32),
    #[error("服务器返回 {0}")]
    Status(u32),
    #[error("服务器返回了无法识别的内容")]
    Body,
}

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Self, HttpError> {
        if h.is_null() {
            // SAFETY: reads the thread's last error.
            Err(HttpError::Os(unsafe { GetLastError() }))
        } else {
            Ok(Self(h))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: owned WinHTTP handle.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(ok: i32) -> Result<(), HttpError> {
    if ok != 0 {
        Ok(())
    } else {
        // SAFETY: reads the thread's last error.
        Err(HttpError::Os(unsafe { GetLastError() }))
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// `application/x-www-form-urlencoded`.
pub fn encode(pairs: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (k, v) in pairs {
        if !out.is_empty() {
            out.push('&');
        }
        for (i, part) in [k, v].into_iter().enumerate() {
            if i == 1 {
                out.push('=');
            }
            for b in part.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                        out.push(b as char)
                    }
                    _ => out.push_str(&format!("%{b:02X}")),
                }
            }
        }
    }
    out
}

pub fn get(path: &str, query: &[(&str, &str)]) -> Result<serde_json::Value, HttpError> {
    request("GET", &format!("{path}?{}", encode(query)), None)
}

pub fn post(path: &str, form: &[(&str, &str)]) -> Result<serde_json::Value, HttpError> {
    request("POST", path, Some(encode(form)))
}

fn request(verb: &str, target: &str, body: Option<String>) -> Result<serde_json::Value, HttpError> {
    let (agent, host, verb, target) = (wide("yehan"), wide(HOST), wide(verb), wide(target));
    // SAFETY: every string is NUL-terminated and outlives its call; handles are closed
    // in reverse order by `Handle`; buffers are passed with their exact lengths.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 8000, 8000, 15000, 15000))?;
        let connection = Handle::new(WinHttpConnect(
            session.0,
            host.as_ptr(),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let headers = wide("Content-Type: application/x-www-form-urlencoded\r\n");
        let (headers_ptr, headers_len) = match body {
            Some(_) => (headers.as_ptr(), u32::MAX),
            None => (std::ptr::null(), 0),
        };
        let body = body.unwrap_or_default().into_bytes();
        check(WinHttpSendRequest(
            request.0,
            headers_ptr,
            headers_len,
            body.as_ptr().cast(),
            body.len() as u32,
            body.len() as u32,
            0,
        ))?;
        check(WinHttpReceiveResponse(request.0, std::ptr::null_mut()))?;
        let mut status = 0u32;
        let mut size = 4u32;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
        ))?;
        let mut data = Vec::new();
        let mut chunk = [0u8; 8192];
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
            data.extend_from_slice(&chunk[..read as usize]);
            if data.len() > MAX_BODY {
                return Err(HttpError::Body);
            }
        }
        let json = serde_json::from_slice(&data).map_err(|_| HttpError::Body);
        // NetEase answers errors with a JSON body and a 4xx status: keep its code.
        match json {
            Ok(v) if status == 200 || serde_json::Value::get(&v, "code").is_some() => Ok(v),
            _ if status != 200 => Err(HttpError::Status(status)),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_encoding_keeps_values_intact() {
        assert_eq!(
            encode(&[("a", "1+2&3=4"), ("名", "x y")]),
            "a=1%2B2%263%3D4&%E5%90%8D=x%20y"
        );
        assert_eq!(encode(&[]), "");
    }
}
