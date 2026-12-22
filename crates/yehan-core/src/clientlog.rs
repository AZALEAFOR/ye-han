//! Classify lines of the game's own log into coarse client stages. OWNER: lead.
//!
//! Observed markers (real client runs on 2026-12-22, docs/qa/login-results.md):
//! - `[NeoXWindow::Initialize]`                            → Booting
//! - `hotfix_mgr` / `[patch_main] set_state`              → Patching
//! - `create csb path -…, UILogin`                        → LoginPage
//! - `[_login_callback] enter, code=0`                    → SignedIn
//! - `create csb path -…, UIChoosePlatform`               → ChoosePlatform
//! - `create csb path -…, UIHall`                         → Lobby
//! - `Call script game.on_exit()`                         → Exiting
//!
//! Patch lines keep coming after the login page is up, so the state machine only lets
//! stages move forward. Unknown lines return `None`. Never extract or return anything
//! else from a line: it may contain identifiers.

use crate::contract::ClientStage;

const PAGE: &str = "create csb path";
const SIGN_IN: &str = "[_login_callback] enter, code=0,";

/// Interface pages, by the exact class name that ends the marker.
const PAGES: [(&str, ClientStage); 3] = [
    (", UILogin-", ClientStage::LoginPage),
    (", UIChoosePlatform-", ClientStage::ChoosePlatform),
    (", UIHall-", ClientStage::Lobby),
];

const MARKERS: [(&str, ClientStage); 5] = [
    (SIGN_IN, ClientStage::SignedIn),
    ("Call script game.on_exit()", ClientStage::Exiting),
    ("[NeoXWindow::Initialize]", ClientStage::Booting),
    ("[patch_main] set_state", ClientStage::Patching),
    ("hotfix_mgr", ClientStage::Patching),
];

pub fn classify_line(line: &str) -> Option<ClientStage> {
    let table: &[(&str, ClientStage)] = if line.contains(PAGE) {
        &PAGES
    } else {
        &MARKERS
    };
    table
        .iter()
        .find(|(marker, _)| line.contains(marker))
        .map(|(_, stage)| *stage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_lines() {
        let page = |file: &str, class: &str| {
            format!("[14:47:09.005] M [SCRIPT] 2026-12-22 14:47:09,004 - UISystem - INFO - ---------create csb path -ui/dm65ui/res/{file}.csb, {class}---------")
        };
        for (line, stage) in [
            (
                "[14:47:04.7] M [NeoXWindow::Initialize] 1280x720".to_string(),
                Some(ClientStage::Booting),
            ),
            (
                "2026-12-22 01:15:07,483 - hotfix_mgr.py - INFO - check".into(),
                Some(ClientStage::Patching),
            ),
            (page("login", "UILogin"), Some(ClientStage::LoginPage)),
            (page("login_notice_new", "UINotice"), None),
            (
                page("login_choose_platform", "UIChoosePlatform"),
                Some(ClientStage::ChoosePlatform),
            ),
            (page("hall_new", "UIHall"), Some(ClientStage::Lobby)),
            (page("hall_x", "UIHallActivity"), None),
            (
                "- SDKManagerNew - INFO - [_login_callback] enter, code=0, need_relogin=False"
                    .into(),
                Some(ClientStage::SignedIn),
            ),
            (
                "- SDKManagerNew - INFO - [_login_callback] enter, code=1, need_relogin=False"
                    .into(),
                None,
            ),
            (
                "M Call script game.on_exit()".into(),
                Some(ClientStage::Exiting),
            ),
            ("anything else".into(), None),
            (String::new(), None),
        ] {
            assert_eq!(classify_line(&line), stage, "{line}");
        }
    }
}
