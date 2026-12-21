//! Classify lines of the game's own `log.txt` into coarse client stages. OWNER: A04.
//!
//! Observed markers (local evidence, docs/qa/reference.md):
//! - `[NeoXWindow::Initialize]`                      → Booting
//! - `hotfix_mgr` / `[patch_main] set_state`        → Patching
//! - `[init_unisdk] result=success`                  → SdkReady
//! - `Call script game.on_exit()`                    → Exiting
//!
//! Unknown lines return `None`. Never extract or return identifiers from lines.
//!
//! Matching is plain substring search on the borrowed line, so leading timestamps
//! (`[01:15:06.281] M ...`) and the embedded Python log prefix
//! (`2026-12-22 01:15:07,483 - init.py - INFO - ...`) need no parsing, and nothing is
//! allocated or copied out of the line.

use crate::contract::ClientStage;

const BOOTING: &str = "[NeoXWindow::Initialize]";
const UNISDK: &str = "[init_unisdk]";
const UNISDK_OK: &str = "result=success";
const HOTFIX: &str = "hotfix_mgr";
const PATCH_STATE: &str = "[patch_main] set_state";
const EXITING: &str = "Call script game.on_exit()";

pub fn classify_line(line: &str) -> Option<ClientStage> {
    // `[init_unisdk]` is checked first: a failed SDK init (`result=fail`) must not fall
    // through to any other marker that might share the line.
    if let Some(pos) = line.find(UNISDK) {
        let rest = &line[pos + UNISDK.len()..];
        return rest
            .trim_start()
            .starts_with(UNISDK_OK)
            .then_some(ClientStage::SdkReady);
    }
    if line.contains(EXITING) {
        return Some(ClientStage::Exiting);
    }
    if line.contains(BOOTING) {
        return Some(ClientStage::Booting);
    }
    if line.contains(PATCH_STATE) || line.contains(HOTFIX) {
        return Some(ClientStage::Patching);
    }
    None
}
