//! `settings` table: one row per `Settings` field, JSON-encoded value.
//! Missing keys use `Settings::default()`; invalid values are logged and
//! replaced by the default; unknown keys (written by a newer build) are ignored.

use rusqlite::{params, Connection};
use serde::de::DeserializeOwned;
use serde::Serialize;
use yehan_core::contract::{ChannelId, Settings};

use crate::StoreError;

pub(crate) const K_GAME_DIR: &str = "game_dir";
pub(crate) const K_CLOSE_BEHAVIOR: &str = "close_behavior";
pub(crate) const K_TRAY_AFTER_LAUNCH: &str = "tray_after_launch";
pub(crate) const K_THEME: &str = "theme";
pub(crate) const K_MOTION: &str = "motion";
pub(crate) const K_OBSERVE_CLIENT_LOG: &str = "observe_client_log";
pub(crate) const K_NETWORK_CHECK: &str = "network_check";
pub(crate) const K_UPDATE_CHECK: &str = "update_check";
pub(crate) const K_LAST_MODE: &str = "last_mode";
pub(crate) const K_LAST_OFFICIAL_PROFILE: &str = "last_official_profile";
pub(crate) const K_LAST_CHANNEL_PROFILE: &str = "last_channel_profile";
pub(crate) const K_LAST_CHANNEL_GUEST: &str = "last_channel_guest";
pub(crate) const K_RECENT_CHANNELS: &str = "recent_channels";
pub(crate) const K_FIRST_RUN_DONE: &str = "first_run_done";

/// Maximum length of `recent_channels`.
pub const MAX_RECENT_CHANNELS: usize = 6;

pub(crate) fn put<T: Serialize>(conn: &Connection, key: &str, value: &T) -> Result<(), StoreError> {
    let json = serde_json::to_string(value).map_err(|e| StoreError::Db(e.to_string()))?;
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, json],
    )
    .map_err(|e| StoreError::Db(e.to_string()))?;
    Ok(())
}

fn parse<T: DeserializeOwned>(key: &str, raw: &str, slot: &mut T) {
    match serde_json::from_str::<T>(raw) {
        Ok(v) => *slot = v,
        Err(e) => tracing::warn!(key, error = %e, "invalid stored setting, using default"),
    }
}

pub(crate) fn load(conn: &Connection) -> Result<Settings, StoreError> {
    let mut s = Settings::default();
    let mut stmt = conn
        .prepare("SELECT key, value FROM settings")
        .map_err(|e| StoreError::Db(e.to_string()))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| StoreError::Db(e.to_string()))?;
    for row in rows {
        let (key, raw) = row.map_err(|e| StoreError::Db(e.to_string()))?;
        let raw = raw.as_str();
        match key.as_str() {
            K_GAME_DIR => parse(&key, raw, &mut s.game_dir),
            K_CLOSE_BEHAVIOR => parse(&key, raw, &mut s.close_behavior),
            K_TRAY_AFTER_LAUNCH => parse(&key, raw, &mut s.tray_after_launch),
            K_THEME => parse(&key, raw, &mut s.theme),
            K_MOTION => parse(&key, raw, &mut s.motion),
            K_OBSERVE_CLIENT_LOG => parse(&key, raw, &mut s.observe_client_log),
            K_NETWORK_CHECK => parse(&key, raw, &mut s.network_check),
            K_UPDATE_CHECK => parse(&key, raw, &mut s.update_check),
            K_LAST_MODE => parse(&key, raw, &mut s.last_mode),
            K_LAST_OFFICIAL_PROFILE => parse(&key, raw, &mut s.last_official_profile),
            K_LAST_CHANNEL_PROFILE => parse(&key, raw, &mut s.last_channel_profile),
            K_LAST_CHANNEL_GUEST => parse(&key, raw, &mut s.last_channel_guest),
            K_RECENT_CHANNELS => s.recent_channels = parse_recent(raw),
            K_FIRST_RUN_DONE => parse(&key, raw, &mut s.first_run_done),
            _ => {} // unknown key from a newer build: ignore, keep stored
        }
    }
    Ok(s)
}

/// Lenient: unknown channel strings are dropped individually.
fn parse_recent(raw: &str) -> Vec<ChannelId> {
    match serde_json::from_str::<Vec<serde_json::Value>>(raw) {
        Ok(items) => {
            let mut out: Vec<ChannelId> = Vec::new();
            for item in items {
                match item.as_str().and_then(ChannelId::parse) {
                    Some(c) if !out.contains(&c) => out.push(c),
                    Some(_) => {}
                    None => {
                        tracing::warn!(value = %item, "unknown channel in recent_channels, skipped")
                    }
                }
            }
            out.truncate(MAX_RECENT_CHANNELS);
            out
        }
        Err(e) => {
            tracing::warn!(error = %e, "invalid recent_channels, using default");
            Vec::new()
        }
    }
}

pub(crate) fn push_recent(list: &mut Vec<ChannelId>, channel: ChannelId) {
    list.retain(|c| *c != channel);
    list.insert(0, channel);
    list.truncate(MAX_RECENT_CHANNELS);
}
