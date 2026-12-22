//! 夜函's views as messages for `login.html` (types in `src/login/protocol.ts`).

use qrcode::{EcLevel, QrCode};
use serde_json::{json, Value};
use yehan_channels::host::{FieldKind, Qr, View};

fn links(list: &[(&'static str, String)]) -> Value {
    list.iter()
        .map(|(action, label)| json!({ "action": action, "label": label }))
        .collect()
}

/// Width in modules and one character per module, row by row.
fn matrix(text: &str) -> Value {
    match QrCode::with_error_correction_level(text, EcLevel::M) {
        Ok(code) => {
            let dark = |c: qrcode::Color| if c == qrcode::Color::Dark { '1' } else { '0' };
            let width = code.width();
            let cells: String = code.into_colors().into_iter().map(dark).collect();
            json!({ "kind": "matrix", "width": width, "cells": cells })
        }
        Err(_) => json!({ "kind": "none" }),
    }
}

pub fn to_json(view: &View) -> Value {
    match view {
        View::Busy(text) => json!({ "kind": "busy", "text": text }),
        View::Form {
            title,
            note,
            fields,
            submit,
            links: more,
            error,
            cooldown,
        } => {
            let fields: Vec<Value> = fields
                .iter()
                .map(|f| {
                    let (kind, button) = match f.kind {
                        FieldKind::Text => ("text", Value::Null),
                        FieldKind::Phone => ("phone", Value::Null),
                        FieldKind::Password => ("password", Value::Null),
                        FieldKind::Code { action, label } => {
                            ("code", json!({ "action": action, "label": label }))
                        }
                    };
                    json!({
                        "id": f.id, "label": f.label, "kind": kind, "button": button,
                        "value": f.value, "maxLength": f.max_len,
                    })
                })
                .collect();
            let cooldown =
                cooldown.map(|(action, seconds)| json!({ "action": action, "seconds": seconds }));
            json!({
                "kind": "form", "title": title, "note": note, "fields": fields,
                "submit": submit, "links": links(more), "error": error, "cooldown": cooldown,
            })
        }
        View::Choose {
            title,
            note,
            options,
        } => {
            let options: Vec<Value> = options
                .iter()
                .map(|o| json!({ "id": o.id, "label": o.label, "detail": o.detail }))
                .collect();
            json!({ "kind": "choose", "title": title, "note": note, "options": options })
        }
        View::Qr {
            title,
            note,
            code,
            links: more,
        } => {
            let code = match code {
                Qr::Text(text) => matrix(text),
                Qr::Image { mime, base64 } => {
                    json!({ "kind": "image", "src": format!("data:{mime};base64,{base64}") })
                }
            };
            json!({
                "kind": "qr", "title": title, "note": note, "code": code, "links": links(more),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_text_becomes_a_square_matrix() {
        let m = matrix("https://example.com/?ticket=abc");
        let width = m["width"].as_u64().unwrap() as usize;
        let cells = m["cells"].as_str().unwrap();
        assert_eq!(cells.len(), width * width);
        // The finder pattern in the top left corner.
        assert_eq!(&cells[..8], "11111110");
        assert_eq!(matrix(&"x".repeat(5000))["kind"], "none");
    }
}
