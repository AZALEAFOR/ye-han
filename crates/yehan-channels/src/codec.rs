//! Encodings that have to match the upstream Python byte for byte.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use serde_json::Value;
use sha2::Sha256;

pub fn b64(data: impl AsRef<[u8]>) -> String {
    STANDARD.encode(data)
}

/// Accepts missing padding and line breaks, like lenient servers produce.
pub fn unb64(text: &str) -> Option<Vec<u8>> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '=')
        .collect();
    base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(clean)
        .ok()
}

pub fn hex(data: impl AsRef<[u8]>) -> String {
    data.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

pub fn md5_hex(data: impl AsRef<[u8]>) -> String {
    hex(Md5::digest(data.as_ref()))
}

pub fn sha256_hex(data: impl AsRef<[u8]>) -> String {
    hex(Sha256::digest(data.as_ref()))
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("any key length works");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// `urllib.parse.quote_plus`: what `requests` and `urlencode` do with form values.
pub fn quote_plus(text: &str) -> String {
    escape(text, true)
}

/// `urllib.parse.quote(text, safe="")`.
pub fn quote(text: &str) -> String {
    escape(text, false)
}

fn escape(text: &str, plus: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            b' ' if plus => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `urllib.parse.unquote_plus`; invalid sequences stay as they are.
pub fn unquote_plus(text: &str) -> String {
    let src = text.as_bytes();
    let mut out = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let byte = (src[i] == b'%')
            .then(|| src.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match byte {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(if src[i] == b'+' { b' ' } else { src[i] });
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `urllib.parse.urlencode` for a list of pairs.
pub fn form<K: AsRef<str>, V: AsRef<str>>(pairs: &[(K, V)]) -> String {
    let parts: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", quote_plus(k.as_ref()), quote_plus(v.as_ref())))
        .collect();
    parts.join("&")
}

/// The first value of `key` in a query or fragment string, decoded.
pub fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|part| {
        let (k, v) = part.split_once('=')?;
        (unquote_plus(k) == key).then(|| unquote_plus(v))
    })
}

/// `json.dumps(value)` with Python's default separators and ASCII escapes.
pub fn py_json(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, ", ", ": ", &mut out);
    out
}

/// `json.dumps(value, separators=(",", ":"))`, still with ASCII escapes.
pub fn py_json_compact(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, ",", ":", &mut out);
    out
}

fn write_json(value: &Value, comma: &str, colon: &str, out: &mut String) {
    match value {
        Value::String(s) => write_str(s, out),
        Value::Array(list) => {
            out.push('[');
            for (i, v) in list.iter().enumerate() {
                if i > 0 {
                    out.push_str(comma);
                }
                write_json(v, comma, colon, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(comma);
                }
                write_str(k, out);
                out.push_str(colon);
                write_json(v, comma, colon, out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// `str(value)` for the simple values that appear in sign-in data.
pub fn py_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        other => py_json(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_looks_like_python() {
        let v = json!({"z": "小/\"\n", "a": [1, true, null, "\u{1F319}"], "e": {}});
        assert_eq!(
            py_json(&v),
            r#"{"z": "\u5c0f/\"\n", "a": [1, true, null, "\ud83c\udf19"], "e": {}}"#
        );
        assert_eq!(py_json_compact(&json!({"a": [1, 2]})), r#"{"a":[1,2]}"#);
        assert_eq!(py_str(&json!(null)), "None");
        assert_eq!(py_str(&json!(3)), "3");
    }

    #[test]
    fn form_values_survive() {
        let raw = "a b+c&d=é/%";
        assert_eq!(quote_plus(raw), "a+b%2Bc%26d%3D%C3%A9%2F%25");
        assert_eq!(unquote_plus(&quote_plus(raw)), raw);
        assert_eq!(quote("a b"), "a%20b");
        let q = form(&[("k", raw), ("x", "1")]);
        assert_eq!(query_value(&q, "k").as_deref(), Some(raw));
        assert_eq!(query_value(&q, "y"), None);
        assert_eq!(unquote_plus("100%"), "100%");
    }

    #[test]
    fn digests() {
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(hmac_sha256(
                b"key",
                b"The quick brown fox jumps over the lazy dog"
            )),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        assert_eq!(unhex("00ff").unwrap(), [0, 255]);
        assert!(unhex("0").is_none());
        assert_eq!(unb64("YWI").unwrap(), b"ab");
        assert_eq!(unb64("YWI=\n").unwrap(), b"ab");
    }
}
