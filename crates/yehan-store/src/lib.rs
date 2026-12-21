//! Local data store. OWNER: A05.
//!
//! One SQLite file `yehan.db` in the app data dir. Stores ONLY: profile remark,
//! note, mode, channel, role platform, avatar, order, timestamps; settings.
//! Never credentials, tokens, QR data, URLs with query strings or account ids.
//!
//! Safety rules
//! - Schema versioned with `PRAGMA user_version`; each migration runs in one
//!   transaction after copying the file to `backups/`.
//! - A newer schema than supported → open read-only (`DataHealth::NewerVersion`),
//!   every write returns `StoreError::ReadOnly`.
//! - Unreadable/corrupt file → renamed to `yehan.db.corrupt-<ts>` (never deleted),
//!   fresh DB created, `DataHealth::RecoveredFromCorrupt`.
//! - Selection + last-used fields are written in one transaction.

use std::path::{Path, PathBuf};

use yehan_core::contract::*;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("数据为只读模式")]
    ReadOnly,
    #[error("找不到该档案")]
    NotFound,
    #[error("输入无效：{0}")]
    Invalid(String),
    #[error("数据库错误：{0}")]
    Db(String),
    #[error("文件错误：{0}")]
    Io(String),
}

impl StoreError {
    pub fn code(&self) -> &'static str {
        match self {
            StoreError::ReadOnly => "read_only",
            StoreError::NotFound => "profile_not_found",
            StoreError::Invalid(_) => "invalid_input",
            StoreError::Db(_) => "db_error",
            StoreError::Io(_) => "io_error",
        }
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Current schema version written by this build.
pub const SCHEMA_VERSION: i64 = 1;

pub struct Store {
    // A05: private fields (connection, paths, read_only flag).
}

impl Store {
    /// Open or create `<dir>/yehan.db`. Never fails for a corrupt or newer file;
    /// see `DataHealth`. Fails only if `dir` cannot be created.
    pub fn open(dir: &Path) -> Result<(Store, DataHealth)> {
        let _ = dir;
        unimplemented!("A05")
    }

    pub fn path(&self) -> &Path {
        unimplemented!("A05")
    }
    pub fn is_read_only(&self) -> bool {
        unimplemented!("A05")
    }

    // profiles ------------------------------------------------------------
    /// Live profiles ordered by `sort_order`, then `created_at`.
    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        unimplemented!("A05")
    }
    /// Soft-deleted profiles (most recently removed first).
    pub fn list_removed(&self) -> Result<Vec<Profile>> {
        unimplemented!("A05")
    }
    pub fn get_profile(&self, id: &str) -> Result<Profile> {
        let _ = id;
        unimplemented!("A05")
    }
    /// Validates input (remark 1..=24 chars trimmed, note <= 200, channel iff mode=Channel).
    pub fn create_profile(&mut self, input: ProfileInput, now: Millis) -> Result<Profile> {
        let _ = (input, now);
        unimplemented!("A05")
    }
    pub fn update_profile(&mut self, id: &str, input: ProfileInput, now: Millis) -> Result<Profile> {
        let _ = (id, input, now);
        unimplemented!("A05")
    }
    /// Soft delete; also clears it from settings.last_* if referenced.
    pub fn remove_profile(&mut self, id: &str, now: Millis) -> Result<Profile> {
        let _ = (id, now);
        unimplemented!("A05")
    }
    pub fn restore_profile(&mut self, id: &str, now: Millis) -> Result<Profile> {
        let _ = (id, now);
        unimplemented!("A05")
    }
    /// Permanently drop soft-deleted rows older than `before`.
    pub fn purge_removed(&mut self, before: Millis) -> Result<usize> {
        let _ = before;
        unimplemented!("A05")
    }
    /// `ids` = full ordered list of live profile ids.
    pub fn reorder(&mut self, ids: &[ProfileId]) -> Result<()> {
        let _ = ids;
        unimplemented!("A05")
    }
    pub fn mark_confirmed(&mut self, id: &str, at: Millis) -> Result<()> {
        let _ = (id, at);
        unimplemented!("A05")
    }

    // selection & settings -------------------------------------------------
    /// Persist the selection atomically: last_mode, last_*_profile / last_channel_guest,
    /// profile.last_selected_at, recent_channels (push front, dedupe, max 6).
    pub fn record_selection(&mut self, selection: &Selection, now: Millis) -> Result<Settings> {
        let _ = (selection, now);
        unimplemented!("A05")
    }
    /// Rebuild the selection to restore on start (validates that referenced profiles still exist).
    pub fn restore_selection(&self) -> Result<Selection> {
        unimplemented!("A05")
    }
    pub fn settings(&self) -> Result<Settings> {
        unimplemented!("A05")
    }
    pub fn update_settings(&mut self, patch: SettingsPatch) -> Result<Settings> {
        let _ = patch;
        unimplemented!("A05")
    }
    /// Save (Some) or clear (None) the user-chosen game directory.
    pub fn set_game_dir(&mut self, dir: Option<&str>) -> Result<Settings> {
        let _ = dir;
        unimplemented!("A05")
    }

    // backups --------------------------------------------------------------
    pub fn backup_dir(&self) -> PathBuf {
        unimplemented!("A05")
    }
    /// Consistent copy via SQLite backup API into `backups/`. Keeps the newest 10.
    pub fn backup_now(&self, reason: &str, now: Millis) -> Result<BackupInfo> {
        let _ = (reason, now);
        unimplemented!("A05")
    }
    pub fn list_backups(&self) -> Result<Vec<BackupInfo>> {
        unimplemented!("A05")
    }
    /// Replace the live DB with a backup (current file is itself backed up first).
    pub fn restore_backup(&mut self, file_name: &str, now: Millis) -> Result<DataHealth> {
        let _ = (file_name, now);
        unimplemented!("A05")
    }
}
