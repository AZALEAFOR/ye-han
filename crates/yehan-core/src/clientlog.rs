//! Classify lines of the game's own `log.txt` into coarse client stages. OWNER: A04.
//!
//! Observed markers (local evidence, docs/qa/reference.md):
//! - `[NeoXWindow::Initialize]`                      → Booting
//! - `hotfix_mgr` / `[patch_main] set_state`        → Patching
//! - `[init_unisdk] result=success`                  → SdkReady
//! - `Call script game.on_exit()`                    → Exiting
//! Unknown lines return `None`. Never extract or return identifiers from lines.

use crate::contract::ClientStage;

pub fn classify_line(line: &str) -> Option<ClientStage> {
    let _ = line;
    unimplemented!("A04")
}
