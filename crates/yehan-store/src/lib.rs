//! Local data store. OWNER: A05.
//!
//! One SQLite file `yehan.db` in the app data dir. Stores ONLY: profile remark,
//! note, mode, channel, role platform, avatar (also a picture of the player's own),
//! order, timestamps; settings.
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
//!
//! Design decisions
//! - Journal mode: `DELETE` (SQLite's default rollback journal). The database
//!   is always one self-contained file when idle, so copies, restores and the
//!   corrupt-file rename never have to care about `-wal`/`-shm` side files.
//!   Backups still use the SQLite online backup API for consistency.
//! - `PRAGMA foreign_keys = ON`, busy timeout 3 s.
//! - Ids: see [`id`] (ULID layout, Crockford base32, std `RandomState` entropy).
//! - Rows that a newer build may have written with values this build does not
//!   know: an unknown `channel` (or a channel-mode row without one) → the row is
//!   skipped with a warning (it stays in the file untouched); an unknown
//!   `avatar` → shown as `Moon`; an unknown `role_platform` → `None`.
//!   Neither is rewritten unless the user edits that profile.
//! - A player's own avatar picture is a row of `meta` (`avatar:<profile id>`), next to the
//!   built-in `avatar` it covers; its background picture is another (`card:<profile id>`).
//!   No schema change, so 0.1.0 still opens the file for
//!   writing and just shows the built-in one. Another built-in one chosen there takes the
//!   place of the picture: a trigger in the file sees to that ([`PICTURE_COVERS`]).
//! - Remarks must be unique among live profiles of the same provider (same mode
//!   and channel); the same remark on different channels is fine.
//! - A failed migration returns `Err(StoreError::Db)` from `open`; the file is
//!   left at its previous version (the step's transaction rolled back) and the
//!   pre-migration backup is kept.
//! - `restore_backup` and `backup_now` also work in read-only mode: restoring a
//!   backup is the documented way out of `DataHealth::NewerVersion`.
//! - A restore first makes the backup ready in a file of its own, then swaps the
//!   files. The replaced file waits as `yehan.db.replaced` until the restored one is
//!   open. While it exists the restore is not finished, and whoever opens the
//!   database next (this process or the next start) puts it back first.

use std::cell::OnceCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, ErrorCode, OpenFlags, OptionalExtension, Row};
use yehan_core::contract::*;

mod backup;
pub mod id;
mod kv;
mod migrate;
mod transfer;

pub use backup::KEEP_BACKUPS;
pub use kv::MAX_RECENT_CHANNELS;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("数据为只读模式")]
    ReadOnly,
    #[error("找不到该账号")]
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

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Current schema version written by this build.
pub const SCHEMA_VERSION: i64 = 1;

/// Database file name inside the data dir.
pub const DB_FILE: &str = "yehan.db";
/// Backup folder name inside the data dir.
pub const BACKUP_DIR: &str = "backups";
/// Remark length limits (chars, after trim).
pub const REMARK_MAX_CHARS: usize = 24;
/// Note length limit (chars, after trim).
pub const NOTE_MAX_CHARS: usize = 200;
/// Longest own avatar picture as text. The page sends 256 × 256, which stays far below.
pub const AVATAR_IMAGE_MAX: usize = 200_000;
/// The same for the background picture of an account, sent as 1356 × 384.
pub const CARD_IMAGE_MAX: usize = 1_500_000;

const BUSY_TIMEOUT: Duration = Duration::from_secs(3);
/// Virus scanners hold a file for a moment after it was written.
const FILE_TRIES: u32 = 10;
const FILE_PAUSE: Duration = Duration::from_millis(100);
const SIDE_FILES: [&str; 3] = ["-journal", "-wal", "-shm"];
const PROFILE_COLS: &str = "id, remark, note, mode, channel, role_platform, avatar, sort_order, \
     created_at, updated_at, last_selected_at, last_confirmed_at, deleted_at, \
     (SELECT value FROM meta WHERE key = 'avatar:' || profiles.id)";

/// An own avatar picture covers one built-in avatar and goes when that is changed.
/// `update_profile` saves the picture after the row, so this only acts for a version that
/// does not know pictures: the trigger is in the file and runs there too.
const PICTURE_COVERS: &str = "CREATE TRIGGER IF NOT EXISTS avatar_picture_covers
     AFTER UPDATE OF avatar ON profiles WHEN OLD.avatar IS NOT NEW.avatar
     BEGIN DELETE FROM meta WHERE key = 'avatar:' || NEW.id; END";

/// A game client 夜函 started, see [`Store::set_running`].
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RunningClient {
    pub pid: u32,
    /// Process start time; a reused pid has another one.
    pub since: Millis,
    pub selection: Selection,
}

pub struct Store {
    /// Empty only after a failed restore whose old file could not be opened again at
    /// once; `conn()` then tries again. Never filled with a stand-in database: that
    /// would look as if all profiles were gone.
    conn: OnceCell<Connection>,
    dir: PathBuf,
    db_path: PathBuf,
    read_only: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn io(e: std::io::Error) -> StoreError {
    StoreError::Io(e.to_string())
}

enum Probe {
    Ok,
    Corrupt(String),
}

/// Open an existing file and check it. `Err` only for non-corruption errors
/// (e.g. locked by another process) — those must never trigger a rename.
fn probe(path: &Path) -> Result<Probe> {
    let check = || -> rusqlite::Result<Option<String>> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        migrate::user_version(&conn)?;
        let result: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        Ok((result != "ok").then_some(result))
    };
    match check() {
        Ok(None) => Ok(Probe::Ok),
        Ok(Some(msg)) => Ok(Probe::Corrupt(msg)),
        Err(e) => match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase) | Some(ErrorCode::DatabaseCorrupt) => {
                Ok(Probe::Corrupt(e.to_string()))
            }
            _ => Err(StoreError::Db(e.to_string())),
        },
    }
}

/// Rename the corrupt file (and any journal side files) out of the way.
fn preserve_corrupt(db_path: &Path, now: i64) -> Result<String> {
    let dir = db_path.parent().unwrap_or(Path::new("."));
    let mut name = format!("{DB_FILE}.corrupt-{now}");
    let mut k = 1;
    while dir.join(&name).exists() {
        name = format!("{DB_FILE}.corrupt-{now}-{k}");
        k += 1;
    }
    fs::rename(db_path, dir.join(&name)).map_err(io)?;
    for suffix in SIDE_FILES {
        let side = dir.join(format!("{DB_FILE}{suffix}"));
        if side.exists() {
            if let Err(e) = fs::rename(&side, dir.join(format!("{name}{suffix}"))) {
                tracing::warn!(error = %e, "could not move journal side file of corrupt db");
            }
        }
    }
    Ok(name)
}

fn open_rw(path: &Path, extra: OpenFlags) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | extra,
    )?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    // journal_mode returns a row, so query rather than update.
    let _mode: String = conn.query_row("PRAGMA journal_mode = DELETE", [], |r| r.get(0))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(conn)
}

fn open_ro(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(conn)
}

/// Open a database that was already checked and migrated. Never creates one.
fn reopen(path: &Path, read_only: bool) -> Result<Connection> {
    let conn = if read_only {
        open_ro(path)?
    } else {
        open_rw(path, OpenFlags::empty())?
    };
    // SQLite quietly falls back to reading when another program blocks writing.
    if !read_only && conn.is_readonly(rusqlite::MAIN_DB)? {
        return Err(StoreError::Io("数据文件正被其他程序占用".into()));
    }
    // Opening alone does not read the file.
    migrate::user_version(&conn)?;
    Ok(conn)
}

/// Open the file at `path`, which passed `probe` or does not exist yet, and bring it
/// to this build's version. A newer one is opened read-only.
fn connect(path: &Path, backup_dir: &Path, now: i64) -> Result<(Connection, DataHealth)> {
    if path.exists() {
        let conn = open_ro(path)?;
        let found = migrate::user_version(&conn)?;
        if found > SCHEMA_VERSION {
            tracing::warn!(
                found,
                supported = SCHEMA_VERSION,
                "database is newer, opening read-only"
            );
            let health = DataHealth::NewerVersion {
                found,
                supported: SCHEMA_VERSION,
            };
            return Ok((conn, health));
        }
    }
    let mut conn = open_rw(path, OpenFlags::SQLITE_OPEN_CREATE)?;
    let outcome = migrate::migrate(&mut conn, backup_dir, migrate::MIGRATIONS, now)?;
    if outcome.backup.is_some() {
        backup::prune(backup_dir);
    }
    conn.execute(
        "INSERT INTO meta(key, value) VALUES ('app_version', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [env!("CARGO_PKG_VERSION")],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO meta(key, value) VALUES ('created_at', ?1)",
        [now.to_string()],
    )?;
    conn.execute(PICTURE_COVERS, [])?;
    let health = match outcome.backup {
        Some(backup) => DataHealth::Migrated {
            from_version: outcome.from,
            to_version: outcome.to,
            backup,
        },
        None => DataHealth::Healthy,
    };
    Ok((conn, health))
}

// ───────────────────────── files of a restore ─────────────────────────

fn patiently<T>(mut step: impl FnMut() -> Result<T>) -> Result<T> {
    for _ in 1..FILE_TRIES {
        if let Ok(done) = step() {
            return Ok(done);
        }
        std::thread::sleep(FILE_PAUSE);
    }
    step()
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Where the previous database waits until a restore is finished.
fn replaced_path(db_path: &Path) -> PathBuf {
    with_suffix(db_path, ".replaced")
}

fn remove_if_there(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
        _ => Ok(()),
    }
}

/// SQLite would play a left-over journal into whatever file has the name next.
fn remove_side_files(db_path: &Path) -> Result<()> {
    SIDE_FILES
        .iter()
        .try_for_each(|suffix| remove_if_there(&with_suffix(db_path, suffix)))
}

/// Undo a restore that was not finished; nothing to do otherwise.
fn put_back(db_path: &Path) -> Result<()> {
    let replaced = replaced_path(db_path);
    if !replaced.try_exists().map_err(io)? {
        return Ok(());
    }
    // They belong to the restored file.
    remove_side_files(db_path)?;
    fs::rename(&replaced, db_path).map_err(io)?;
    tracing::warn!("unfinished restore undone");
    Ok(())
}

// ───────────────────────── enum <-> text ─────────────────────────

fn enum_text<T: serde::Serialize>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        _ => String::new(),
    }
}

fn enum_parse<T: serde::de::DeserializeOwned>(s: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(s.to_string())).ok()
}

struct RawProfile {
    id: String,
    remark: String,
    note: Option<String>,
    mode: String,
    channel: Option<String>,
    role_platform: Option<String>,
    avatar: String,
    sort_order: i64,
    created_at: i64,
    updated_at: i64,
    last_selected_at: Option<i64>,
    last_confirmed_at: Option<i64>,
    deleted_at: Option<i64>,
    avatar_image: Option<String>,
}

fn raw_from_row(r: &Row<'_>) -> rusqlite::Result<RawProfile> {
    Ok(RawProfile {
        id: r.get(0)?,
        remark: r.get(1)?,
        note: r.get(2)?,
        mode: r.get(3)?,
        channel: r.get(4)?,
        role_platform: r.get(5)?,
        avatar: r.get(6)?,
        sort_order: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
        last_selected_at: r.get(10)?,
        last_confirmed_at: r.get(11)?,
        deleted_at: r.get(12)?,
        avatar_image: r.get(13)?,
    })
}

/// Lenient conversion; `None` = row skipped (logged).
fn to_profile(raw: RawProfile) -> Option<Profile> {
    let Some(mode) = enum_parse::<ServerMode>(&raw.mode) else {
        tracing::warn!(id = %raw.id, "profile with unknown mode skipped");
        return None;
    };
    let channel = match (&raw.channel, mode) {
        (_, ServerMode::Official) => None,
        (Some(c), ServerMode::Channel) => match ChannelId::parse(c) {
            Some(c) => Some(c),
            None => {
                tracing::warn!(id = %raw.id, channel = %c, "profile with unknown channel skipped");
                return None;
            }
        },
        (None, ServerMode::Channel) => {
            tracing::warn!(id = %raw.id, "channel profile without channel skipped");
            return None;
        }
    };
    let avatar = enum_parse::<AvatarKind>(&raw.avatar).unwrap_or_else(|| {
        tracing::warn!(id = %raw.id, avatar = %raw.avatar, "unknown avatar, shown as moon");
        AvatarKind::Moon
    });
    let role_platform = raw.role_platform.as_deref().and_then(|s| {
        let v = enum_parse::<RolePlatform>(s);
        if v.is_none() {
            tracing::warn!(id = %raw.id, role_platform = %s, "unknown role platform ignored");
        }
        v
    });
    Some(Profile {
        id: raw.id,
        remark: raw.remark,
        note: raw.note,
        mode,
        channel,
        role_platform,
        avatar,
        avatar_image: raw.avatar_image.filter(|i| is_picture(i, AVATAR_IMAGE_MAX)),
        sort_order: raw.sort_order,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        last_selected_at: raw.last_selected_at,
        last_confirmed_at: raw.last_confirmed_at,
        deleted_at: raw.deleted_at,
    })
}

fn query_profiles(
    conn: &Connection,
    filter_order: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<Vec<Profile>> {
    let sql = format!("SELECT {PROFILE_COLS} FROM profiles {filter_order}");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(args, raw_from_row)?;
    let mut out = Vec::new();
    for raw in rows {
        if let Some(p) = to_profile(raw?) {
            out.push(p);
        }
    }
    Ok(out)
}

/// Any row (live or removed) by id.
fn fetch_any(conn: &Connection, id: &str) -> Result<Profile> {
    let raw = conn
        .query_row(
            &format!("SELECT {PROFILE_COLS} FROM profiles WHERE id = ?1"),
            [id],
            raw_from_row,
        )
        .optional()?;
    raw.and_then(to_profile).ok_or(StoreError::NotFound)
}

fn fetch_live(conn: &Connection, id: &str) -> Result<Profile> {
    let p = fetch_any(conn, id)?;
    if p.deleted_at.is_some() {
        Err(StoreError::NotFound)
    } else {
        Ok(p)
    }
}

/// Add a validated profile at the end of the list.
fn insert_profile(conn: &Connection, input: &ProfileInput, now: Millis) -> Result<ProfileId> {
    let id = id::new_id(now);
    let order = next_sort_order(conn)?;
    conn.execute(
        "INSERT INTO profiles (id, remark, note, mode, channel, role_platform, avatar,
             sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            id,
            input.remark,
            input.note,
            enum_text(&input.mode),
            input.channel.map(ChannelId::as_str),
            input.role_platform.as_ref().map(enum_text),
            enum_text(&input.avatar),
            order,
            now
        ],
    )?;
    put_picture(conn, "avatar", &id, input.avatar_image.as_deref())?;
    Ok(id)
}

fn next_sort_order(conn: &Connection) -> Result<i64> {
    let max: Option<i64> = conn.query_row(
        "SELECT max(sort_order) FROM profiles WHERE deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(max.map_or(0, |m| m + 1))
}

/// Percent from the left; the middle unless something else was chosen.
fn card_position(stored: Option<&str>) -> u8 {
    stored.and_then(|s| s.parse().ok()).unwrap_or(50).min(100)
}

/// Save (`Some`) or drop (`None`) a picture of a profile (`avatar` or `card`), or which part of
/// the latter is seen (`card_position`).
fn put_picture(conn: &Connection, kind: &str, id: &str, image: Option<&str>) -> Result<()> {
    let key = format!("{kind}:{id}");
    match image {
        Some(image) => conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, image],
        )?,
        None => conn.execute("DELETE FROM meta WHERE key = ?1", [key])?,
    };
    Ok(())
}

// ───────────────────────── validation ─────────────────────────

/// A WebP picture as a `data:` address, which is what the page makes of any picture chosen.
fn is_picture(image: &str, longest: usize) -> bool {
    let Some(data) = image.strip_prefix("data:image/webp;base64,") else {
        return false;
    };
    let body = data.trim_end_matches('=');
    image.len() <= longest
        && data.len() - body.len() <= 2
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
        // "RIFF", then "EBP" of "WEBP" at byte 9.
        && data.starts_with("UklGR")
        && data.get(12..16) == Some("RUJQ")
}

/// Normalised, validated profile input.
fn validate(input: ProfileInput) -> Result<ProfileInput> {
    let remark = input.remark.trim().to_string();
    let n = remark.chars().count();
    if n == 0 {
        return Err(StoreError::Invalid("名字不能为空".into()));
    }
    if n > REMARK_MAX_CHARS {
        return Err(StoreError::Invalid(format!(
            "名字最多 {REMARK_MAX_CHARS} 个字"
        )));
    }
    if remark.chars().any(char::is_control) {
        return Err(StoreError::Invalid("名字不能包含控制字符".into()));
    }
    let note = match input.note {
        None => None,
        Some(n) => {
            let n = n.trim().to_string();
            if n.is_empty() {
                None
            } else {
                if n.chars().count() > NOTE_MAX_CHARS {
                    return Err(StoreError::Invalid(format!(
                        "说明最多 {NOTE_MAX_CHARS} 个字"
                    )));
                }
                if n.chars().any(|c| c.is_control() && c != '\n') {
                    return Err(StoreError::Invalid("说明不能包含控制字符".into()));
                }
                Some(n)
            }
        }
    };
    match (input.mode, input.channel) {
        (ServerMode::Channel, None) => {
            return Err(StoreError::Invalid("渠道服账号必须选择渠道".into()))
        }
        (ServerMode::Official, Some(_)) => {
            return Err(StoreError::Invalid("官服账号不能设置渠道".into()))
        }
        _ => {}
    }
    if input
        .avatar_image
        .as_deref()
        .is_some_and(|i| !is_picture(i, AVATAR_IMAGE_MAX))
    {
        return Err(StoreError::Invalid("这张头像图片用不了，请换一张。".into()));
    }
    Ok(ProfileInput {
        remark,
        note,
        mode: input.mode,
        channel: input.channel,
        role_platform: input.role_platform,
        avatar: input.avatar,
        avatar_image: input.avatar_image,
    })
}

/// Is there another live profile with the same server and name?
fn is_taken(conn: &Connection, input: &ProfileInput, except: Option<&str>) -> Result<bool> {
    let live = query_profiles(conn, "WHERE deleted_at IS NULL", &[])?;
    Ok(live.iter().any(|p| {
        Some(p.id.as_str()) != except
            && p.mode == input.mode
            && p.channel == input.channel
            && p.remark == input.remark
    }))
}

fn check_duplicate(conn: &Connection, input: &ProfileInput, except: Option<&str>) -> Result<()> {
    if is_taken(conn, input, except)? {
        Err(StoreError::Invalid("同一服务器下已有相同名字的账号".into()))
    } else {
        Ok(())
    }
}

/// Clear `settings.last_*_profile` entries that point at `id`
/// (optionally only those that no longer match `still_valid_mode`).
fn clear_last_refs(conn: &Connection, id: &str, keep_mode: Option<ServerMode>) -> Result<()> {
    let s = kv::load(conn)?;
    if s.last_official_profile.as_deref() == Some(id) && keep_mode != Some(ServerMode::Official) {
        kv::put(conn, kv::K_LAST_OFFICIAL_PROFILE, &None::<String>)?;
    }
    if s.last_channel_profile.as_deref() == Some(id) && keep_mode != Some(ServerMode::Channel) {
        kv::put(conn, kv::K_LAST_CHANNEL_PROFILE, &None::<String>)?;
    }
    Ok(())
}

impl Store {
    /// Open or create `<dir>/yehan.db`. Never fails for a corrupt or newer file;
    /// see `DataHealth`. Fails only if `dir` cannot be created, the file is
    /// locked/unreadable for a non-corruption reason, or a migration step fails
    /// (rolled back; the previous file is untouched).
    pub fn open(dir: &Path) -> Result<(Store, DataHealth)> {
        fs::create_dir_all(dir).map_err(io)?;
        let db_path = dir.join(DB_FILE);
        let backup_dir = dir.join(BACKUP_DIR);
        let now = now_ms();
        patiently(|| put_back(&db_path))?;

        let mut recovered = None;
        if db_path.exists() {
            if let Probe::Corrupt(reason) = probe(&db_path)? {
                let preserved = preserve_corrupt(&db_path, now)?;
                tracing::error!(%reason, %preserved, "database unreadable; preserved and recreated");
                recovered = Some(preserved);
            }
        }
        let (conn, health) = connect(&db_path, &backup_dir, now)?;
        let store = Store {
            conn: OnceCell::from(conn),
            dir: dir.to_path_buf(),
            db_path,
            read_only: matches!(health, DataHealth::NewerVersion { .. }),
        };
        let health = match recovered {
            Some(preserved) => DataHealth::RecoveredFromCorrupt { preserved },
            None => health,
        };
        Ok((store, health))
    }

    pub fn path(&self) -> &Path {
        &self.db_path
    }
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    fn conn(&self) -> Result<&Connection> {
        if let Some(conn) = self.conn.get() {
            return Ok(conn);
        }
        put_back(&self.db_path)?;
        let conn = reopen(&self.db_path, self.read_only)?;
        Ok(self.conn.get_or_init(|| conn))
    }

    fn conn_mut(&mut self) -> Result<&mut Connection> {
        self.conn()?;
        let closed = || StoreError::Db("数据库未打开".into());
        self.conn.get_mut().ok_or_else(closed)
    }

    fn ensure_writable(&self) -> Result<()> {
        if self.read_only {
            Err(StoreError::ReadOnly)
        } else {
            Ok(())
        }
    }

    // profiles ------------------------------------------------------------
    /// Live profiles ordered by `sort_order`, then `created_at`.
    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        query_profiles(
            self.conn()?,
            "WHERE deleted_at IS NULL ORDER BY sort_order, created_at, id",
            &[],
        )
    }
    /// Soft-deleted profiles that can be restored (most recently removed first).
    ///
    /// Of several with the same provider and remark only the last one removed, and none while
    /// a live one has them: whoever adds an account again after removing it has it back, and
    /// `restore_profile` would refuse.
    pub fn list_removed(&self) -> Result<Vec<Profile>> {
        query_profiles(
            self.conn()?,
            "WHERE deleted_at IS NOT NULL AND NOT EXISTS (
                 SELECT 1 FROM profiles AS same
                 WHERE same.mode = profiles.mode AND same.channel IS profiles.channel
                     AND same.remark = profiles.remark
                     AND (same.deleted_at IS NULL OR same.deleted_at > profiles.deleted_at
                         OR (same.deleted_at = profiles.deleted_at AND same.id < profiles.id)))
             ORDER BY deleted_at DESC, id",
            &[],
        )
    }
    /// A live profile. Removed (soft-deleted) profiles return `NotFound`.
    pub fn get_profile(&self, id: &str) -> Result<Profile> {
        fetch_live(self.conn()?, id)
    }
    /// Whether any profile, live or removed, has this id, also one this build cannot show.
    pub fn knows(&self, id: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM profiles WHERE id = ?1)";
        Ok(self.conn()?.query_row(sql, [id], |r| r.get(0))?)
    }
    /// Validates input (remark 1..=24 chars trimmed, note <= 200, channel iff mode=Channel).
    pub fn create_profile(&mut self, input: ProfileInput, now: Millis) -> Result<Profile> {
        self.ensure_writable()?;
        let input = validate(input)?;
        let tx = self.conn_mut()?.transaction()?;
        check_duplicate(&tx, &input, None)?;
        let id = insert_profile(&tx, &input, now)?;
        let p = fetch_live(&tx, &id)?;
        tx.commit()?;
        Ok(p)
    }
    /// Replace a live profile's editable fields. If its mode changes, a
    /// `settings.last_*_profile` reference that no longer fits is cleared.
    pub fn update_profile(
        &mut self,
        id: &str,
        input: ProfileInput,
        now: Millis,
    ) -> Result<Profile> {
        self.ensure_writable()?;
        let input = validate(input)?;
        let tx = self.conn_mut()?.transaction()?;
        fetch_live(&tx, id)?;
        check_duplicate(&tx, &input, Some(id))?;
        tx.execute(
            "UPDATE profiles SET
                 remark = ?2, note = ?3, mode = ?4, channel = ?5,
                 role_platform = ?6, avatar = ?7, updated_at = ?8
             WHERE id = ?1",
            params![
                id,
                input.remark,
                input.note,
                enum_text(&input.mode),
                input.channel.map(ChannelId::as_str),
                input.role_platform.as_ref().map(enum_text),
                enum_text(&input.avatar),
                now
            ],
        )?;
        put_picture(&tx, "avatar", id, input.avatar_image.as_deref())?;
        clear_last_refs(&tx, id, Some(input.mode))?;
        let p = fetch_live(&tx, id)?;
        tx.commit()?;
        Ok(p)
    }
    /// Soft delete; also clears it from settings.last_* if referenced.
    pub fn remove_profile(&mut self, id: &str, now: Millis) -> Result<Profile> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        fetch_live(&tx, id)?;
        tx.execute(
            "UPDATE profiles SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        clear_last_refs(&tx, id, None)?;
        let p = fetch_any(&tx, id)?;
        tx.commit()?;
        Ok(p)
    }
    /// Undo a soft delete; the profile goes to the end of the order.
    pub fn restore_profile(&mut self, id: &str, now: Millis) -> Result<Profile> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        let p = fetch_any(&tx, id)?;
        if p.deleted_at.is_none() {
            return Err(StoreError::Invalid("该账号未被移除".into()));
        }
        let restored = ProfileInput {
            remark: p.remark.clone(),
            note: p.note.clone(),
            mode: p.mode,
            channel: p.channel,
            role_platform: p.role_platform,
            avatar: p.avatar,
            avatar_image: None,
        };
        check_duplicate(&tx, &restored, Some(id))?;
        let order = next_sort_order(&tx)?;
        tx.execute(
            "UPDATE profiles SET deleted_at = NULL, sort_order = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, order, now],
        )?;
        let p = fetch_live(&tx, id)?;
        tx.commit()?;
        Ok(p)
    }
    /// Permanently drop soft-deleted rows older than `before`. Returns their ids, so that
    /// the caller can remove what else belongs to them.
    pub fn purge_removed(&mut self, before: Millis) -> Result<Vec<ProfileId>> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        let ids = {
            let mut stmt = tx.prepare(
                "DELETE FROM profiles WHERE deleted_at IS NOT NULL AND deleted_at < ?1 RETURNING id",
            )?;
            let ids = stmt.query_map([before], |r| r.get(0))?;
            ids.collect::<rusqlite::Result<_>>()?
        };
        // Also those that 0.1.0, which does not know them, left behind.
        tx.execute(
            "DELETE FROM meta WHERE (key LIKE 'avatar:%' OR key LIKE 'card:%' OR key LIKE 'card_position:%')
                 AND substr(key, instr(key, ':') + 1) NOT IN (SELECT id FROM profiles)",
            [],
        )?;
        tx.commit()?;
        Ok(ids)
    }
    /// Background pictures of the live profiles that have one.
    pub fn cards(&self) -> Result<Vec<ProfileCard>> {
        let mut stmt = self.conn()?.prepare(
            "SELECT profiles.id, meta.value, place.value FROM profiles
             JOIN meta ON meta.key = 'card:' || profiles.id
             LEFT JOIN meta AS place ON place.key = 'card_position:' || profiles.id
             WHERE deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ProfileCard {
                profile_id: r.get(0)?,
                image: r.get(1)?,
                position: card_position(r.get::<_, Option<String>>(2)?.as_deref()),
            })
        })?;
        let mut cards = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        cards.retain(|c| is_picture(&c.image, CARD_IMAGE_MAX));
        Ok(cards)
    }
    /// Give a live profile a background picture, or take it away (`None`).
    pub fn set_card(&mut self, id: &str, image: Option<&str>) -> Result<()> {
        self.ensure_writable()?;
        if image.is_some_and(|i| !is_picture(i, CARD_IMAGE_MAX)) {
            return Err(StoreError::Invalid("这张背景图用不了，请换一张。".into()));
        }
        let tx = self.conn_mut()?.transaction()?;
        fetch_live(&tx, id)?;
        put_picture(&tx, "card", id, image)?;
        // It was about the picture before.
        put_picture(&tx, "card_position", id, None)?;
        tx.commit()?;
        Ok(())
    }
    /// Which part of a wide background is seen, in percent from the left.
    pub fn set_card_position(&mut self, id: &str, position: u8) -> Result<()> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        fetch_live(&tx, id)?;
        put_picture(
            &tx,
            "card_position",
            id,
            Some(&position.min(100).to_string()),
        )?;
        tx.commit()?;
        Ok(())
    }
    /// The accounts as a file for another computer (its text) and how many they are. Works
    /// in read-only mode too.
    pub fn export_accounts(&self, now: Millis) -> Result<(String, usize)> {
        let mut cards = self.cards()?;
        let accounts: Vec<_> = self
            .list_profiles()?
            .into_iter()
            .map(|p| {
                let card = cards
                    .iter()
                    .position(|c| c.profile_id == p.id)
                    .map(|i| cards.swap_remove(i));
                transfer::Account {
                    card_position: card.as_ref().map(|c| c.position).filter(|&at| at != 50),
                    card: card.map(|c| c.image),
                    input: ProfileInput {
                        remark: p.remark,
                        note: p.note,
                        mode: p.mode,
                        channel: p.channel,
                        role_platform: p.role_platform,
                        avatar: p.avatar,
                        avatar_image: p.avatar_image,
                    },
                }
            })
            .collect();
        Ok((transfer::write(&accounts, now)?, accounts.len()))
    }
    /// Add the accounts of such a file behind the ones that are here, in their order. An
    /// account with the same server and name as one here is left out, and nothing here is
    /// changed. The current data is backed up first if anything is to be added.
    pub fn import_accounts(&mut self, text: &str, now: Millis) -> Result<ImportResult> {
        self.ensure_writable()?;
        let (accounts, unreadable) = transfer::read(text)?;
        let mut result = ImportResult {
            unreadable,
            ..Default::default()
        };
        let mut wanted = Vec::new();
        for transfer::Account {
            input,
            card,
            card_position,
        } in accounts
        {
            let whole = card
                .as_deref()
                .is_none_or(|c| is_picture(c, CARD_IMAGE_MAX));
            match validate(input) {
                Ok(input) if whole => {
                    if is_taken(self.conn()?, &input, None)? {
                        result.skipped += 1;
                    } else {
                        wanted.push((input, card, card_position));
                    }
                }
                _ => result.unreadable += 1,
            }
        }
        if wanted.is_empty() {
            return Ok(result);
        }
        self.backup_now("pre-import", now)?;
        let tx = self.conn_mut()?.transaction()?;
        for (input, card, position) in wanted {
            // Again: the file may name an account twice.
            if is_taken(&tx, &input, None)? {
                result.skipped += 1;
                continue;
            }
            let id = insert_profile(&tx, &input, now)?;
            put_picture(&tx, "card", &id, card.as_deref())?;
            let position = position.map(|at| at.min(100).to_string());
            put_picture(&tx, "card_position", &id, position.as_deref())?;
            result.added += 1;
        }
        tx.commit()?;
        Ok(result)
    }
    /// `ids` = full ordered list of live profile ids.
    pub fn reorder(&mut self, ids: &[ProfileId]) -> Result<()> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        let mut live: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM profiles WHERE deleted_at IS NULL")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut given: Vec<String> = ids.to_vec();
        live.sort();
        given.sort();
        if given.windows(2).any(|w| w[0] == w[1]) {
            return Err(StoreError::Invalid("排序列表含重复账号".into()));
        }
        if live != given {
            return Err(StoreError::Invalid(
                "排序列表必须恰好包含所有现有账号".into(),
            ));
        }
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE profiles SET sort_order = ?2 WHERE id = ?1",
                params![id, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    /// Clients started for an account, so that a restarted 夜函 still knows them.
    pub fn set_running(&mut self, clients: &[RunningClient]) -> Result<()> {
        self.ensure_writable()?;
        let json = serde_json::to_string(clients).map_err(|e| StoreError::Db(e.to_string()))?;
        self.conn()?.execute(
            "INSERT INTO meta(key, value) VALUES ('running_clients', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [json],
        )?;
        Ok(())
    }

    /// Unreadable data counts as "none".
    pub fn running(&self) -> Vec<RunningClient> {
        let sql = "SELECT value FROM meta WHERE key = 'running_clients'";
        self.conn()
            .ok()
            .and_then(|conn| conn.query_row(sql, [], |r| r.get::<_, String>(0)).ok())
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    /// Record that the game reported a sign-in for this profile.
    pub fn mark_confirmed(&mut self, id: &str, at: Millis) -> Result<()> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        fetch_live(&tx, id)?;
        tx.execute(
            "UPDATE profiles SET last_confirmed_at = ?2 WHERE id = ?1",
            params![id, at],
        )?;
        tx.commit()?;
        Ok(())
    }

    // selection & settings -------------------------------------------------
    /// Persist the selection atomically: last_mode, last_*_profile / last_channel_guest,
    /// profile.last_selected_at, recent_channels (push front, dedupe, max 6).
    ///
    /// The profile (if any) must be live and of the selection's mode. In channel
    /// mode the channel is taken from the profile; a conflicting
    /// `selection.channel` is rejected. `selection.channel` is ignored in official mode.
    pub fn record_selection(&mut self, selection: &Selection, now: Millis) -> Result<Settings> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        let profile = match &selection.profile_id {
            Some(pid) => Some(fetch_live(&tx, pid)?),
            None => None,
        };
        if let Some(p) = &profile {
            if p.mode != selection.mode {
                return Err(StoreError::Invalid("账号与所选服务器不一致".into()));
            }
        }
        match selection.mode {
            ServerMode::Official => {
                kv::put(&tx, kv::K_LAST_OFFICIAL_PROFILE, &selection.profile_id)?;
            }
            ServerMode::Channel => {
                let channel = match &profile {
                    Some(p) => {
                        if selection.channel.is_some() && selection.channel != p.channel {
                            return Err(StoreError::Invalid("渠道与账号不一致".into()));
                        }
                        p.channel
                    }
                    None => selection.channel,
                };
                kv::put(&tx, kv::K_LAST_CHANNEL_PROFILE, &selection.profile_id)?;
                if profile.is_none() {
                    kv::put(&tx, kv::K_LAST_CHANNEL_GUEST, &selection.channel)?;
                }
                if let Some(c) = channel {
                    let mut recent = kv::load(&tx)?.recent_channels;
                    kv::push_recent(&mut recent, c);
                    kv::put(&tx, kv::K_RECENT_CHANNELS, &recent)?;
                }
            }
        }
        kv::put(&tx, kv::K_LAST_MODE, &selection.mode)?;
        if let Some(p) = &profile {
            tx.execute(
                "UPDATE profiles SET last_selected_at = ?2 WHERE id = ?1",
                params![p.id, now],
            )?;
        }
        let settings = kv::load(&tx)?;
        tx.commit()?;
        Ok(settings)
    }
    /// Rebuild the selection to restore on start (validates that referenced profiles still exist).
    ///
    /// Official: `last_official_profile` if it is still a live official profile.
    /// Channel: `last_channel_profile` (channel derived from it) if still a live
    /// channel profile, otherwise a guest selection with `last_channel_guest`.
    pub fn restore_selection(&self) -> Result<Selection> {
        let conn = self.conn()?;
        let s = kv::load(conn)?;
        let live = |id: &Option<String>, mode: ServerMode| -> Option<Profile> {
            let p = fetch_live(conn, id.as_deref()?).ok()?;
            (p.mode == mode).then_some(p)
        };
        Ok(match s.last_mode {
            ServerMode::Official => Selection {
                mode: ServerMode::Official,
                profile_id: live(&s.last_official_profile, ServerMode::Official).map(|p| p.id),
                channel: None,
            },
            ServerMode::Channel => match live(&s.last_channel_profile, ServerMode::Channel) {
                Some(p) => Selection {
                    mode: ServerMode::Channel,
                    channel: p.channel,
                    profile_id: Some(p.id),
                },
                None => Selection {
                    mode: ServerMode::Channel,
                    profile_id: None,
                    channel: s.last_channel_guest,
                },
            },
        })
    }
    pub fn settings(&self) -> Result<Settings> {
        kv::load(self.conn()?)
    }
    pub fn update_settings(&mut self, patch: SettingsPatch) -> Result<Settings> {
        self.ensure_writable()?;
        let tx = self.conn_mut()?.transaction()?;
        if let Some(v) = patch.close_behavior {
            kv::put(&tx, kv::K_CLOSE_BEHAVIOR, &v)?;
        }
        if let Some(v) = patch.tray_after_launch {
            kv::put(&tx, kv::K_TRAY_AFTER_LAUNCH, &v)?;
        }
        if let Some(v) = patch.theme {
            kv::put(&tx, kv::K_THEME, &v)?;
        }
        if let Some(v) = patch.motion {
            kv::put(&tx, kv::K_MOTION, &v)?;
        }
        if let Some(v) = patch.observe_client_log {
            kv::put(&tx, kv::K_OBSERVE_CLIENT_LOG, &v)?;
        }
        if let Some(v) = patch.network_check {
            kv::put(&tx, kv::K_NETWORK_CHECK, &v)?;
        }
        if let Some(v) = patch.update_check {
            kv::put(&tx, kv::K_UPDATE_CHECK, &v)?;
        }
        if let Some(v) = patch.first_run_done {
            kv::put(&tx, kv::K_FIRST_RUN_DONE, &v)?;
        }
        let s = kv::load(&tx)?;
        tx.commit()?;
        Ok(s)
    }
    /// Save (Some) or clear (None) the user-chosen game directory.
    /// The value is trimmed; empty clears it.
    pub fn set_game_dir(&mut self, dir: Option<&str>) -> Result<Settings> {
        self.ensure_writable()?;
        let value = dir
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_string);
        if let Some(d) = &value {
            if d.chars().any(char::is_control) || d.chars().count() > 1024 {
                return Err(StoreError::Invalid("游戏目录无效".into()));
            }
        }
        let conn = self.conn()?;
        kv::put(conn, kv::K_GAME_DIR, &value)?;
        kv::load(conn)
    }

    // backups --------------------------------------------------------------
    pub fn backup_dir(&self) -> PathBuf {
        self.dir.join(BACKUP_DIR)
    }
    /// Consistent copy via SQLite backup API into `backups/`. Keeps the newest 10.
    /// `reason` is reduced to `[a-z0-9_]`. Works in read-only mode too.
    pub fn backup_now(&self, reason: &str, now: Millis) -> Result<BackupInfo> {
        let dir = self.backup_dir();
        fs::create_dir_all(&dir).map_err(io)?;
        let name = backup::free_name(&dir, reason, now);
        backup::backup_to(self.conn()?, &dir, &name)?;
        let path = dir.join(&name);
        let info = BackupInfo {
            created_at: backup::name_timestamp(&name).unwrap_or(now),
            schema_version: backup::file_schema_version(&path),
            size_bytes: fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
            file_name: name,
        };
        backup::prune(&dir);
        tracing::info!(file = %info.file_name, "backup written");
        Ok(info)
    }
    /// Newest first.
    pub fn list_backups(&self) -> Result<Vec<BackupInfo>> {
        backup::list(&self.backup_dir())
    }
    /// Replace the live DB with a backup (current file is itself backed up first).
    ///
    /// `file_name` must be a plain file name listed in `backups/`. The backup is
    /// verified before anything is replaced. Allowed in read-only mode (this is
    /// how a user recovers from `NewerVersion`). Returns the health of the restored
    /// database (a backup from before a migration is migrated again).
    ///
    /// After an error the store works on the previous data again. If another program
    /// keeps even that file blocked, every call fails until it can be opened.
    pub fn restore_backup(&mut self, file_name: &str, now: Millis) -> Result<DataHealth> {
        backup::validate_name(file_name)?;
        let src = self.backup_dir().join(file_name);
        if !src.is_file() {
            return Err(StoreError::Invalid(format!("找不到备份：{file_name}")));
        }
        let staged = self.dir.join(format!("{DB_FILE}.restore-{now}"));
        let restored = self
            .prepare_restore(&src, &staged, file_name, now)
            .and_then(|health| {
                let read_only = matches!(health, DataHealth::NewerVersion { .. });
                self.swap_in(&staged, read_only)?;
                Ok(health)
            });
        match &restored {
            Ok(_) => tracing::info!(file = file_name, "backup restored"),
            Err(e) => {
                tracing::warn!(file = file_name, error = %e, "restore failed");
                let cleaned = remove_if_there(&staged).and_then(|()| remove_side_files(&staged));
                if let Err(e) = cleaned {
                    tracing::warn!(error = %e, "could not remove the copy of the backup");
                }
            }
        }
        restored
    }

    /// Make a checked and migrated copy of the backup, and back up the current data.
    fn prepare_restore(
        &self,
        src: &Path,
        staged: &Path,
        file_name: &str,
        now: Millis,
    ) -> Result<DataHealth> {
        // Copy first: the pre-restore backup below may prune `src`.
        fs::copy(src, staged).map_err(io)?;
        if !matches!(probe(staged), Ok(Probe::Ok)) {
            return Err(StoreError::Invalid(format!("备份文件已损坏：{file_name}")));
        }
        self.backup_now("pre-restore", now)?;
        let (conn, health) = connect(staged, &self.backup_dir(), now_ms())?;
        conn.close().map_err(|(_, e)| e)?;
        Ok(health)
    }

    /// Put the prepared file in the place of the current one and open it.
    fn swap_in(&mut self, staged: &Path, read_only: bool) -> Result<()> {
        // Windows does not rename open files.
        if let Some(Err((old, e))) = self.conn.take().map(Connection::close) {
            self.conn = OnceCell::from(old);
            return Err(e.into());
        }
        let replaced = replaced_path(&self.db_path);
        let swap = || {
            // The old file was just read completely, so none of them is still needed.
            patiently(|| remove_side_files(&self.db_path))?;
            patiently(|| fs::rename(&self.db_path, &replaced).map_err(io))?;
            patiently(|| fs::rename(staged, &self.db_path).map_err(io))?;
            // SQLite itself waits for a file that is briefly in use.
            let conn = reopen(&self.db_path, read_only)?;
            // From here on the restore counts.
            patiently(|| fs::remove_file(&replaced).map_err(io))?;
            Ok(conn)
        };
        match swap() {
            Ok(conn) => {
                self.conn = OnceCell::from(conn);
                self.read_only = read_only;
                Ok(())
            }
            Err(e) => {
                if let Err(again) = patiently(|| self.conn().map(drop)) {
                    tracing::error!(error = %again, "previous database not open yet, will try again");
                }
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with(dir: &Path, remark: &str) -> Store {
        let (mut store, _) = Store::open(dir).unwrap();
        store.create_profile(named(remark), 1).unwrap();
        store
    }

    fn named(remark: &str) -> ProfileInput {
        ProfileInput {
            remark: remark.into(),
            note: None,
            mode: ServerMode::Official,
            channel: None,
            role_platform: None,
            avatar: AvatarKind::Moon,
            avatar_image: None,
        }
    }

    fn remarks(store: &Store) -> Vec<String> {
        let all = store.list_profiles().unwrap();
        all.into_iter().map(|p| p.remark).collect()
    }

    #[test]
    fn a_restored_file_that_does_not_open_is_swapped_back() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = store_with(tmp.path(), "原来");
        let staged = tmp.path().join("staged");
        fs::write(
            &staged,
            "not a database, but long enough to be read".repeat(50),
        )
        .unwrap();
        assert!(store.swap_in(&staged, false).is_err());
        assert!(store.conn.get().is_some(), "open again at once");
        assert_eq!(remarks(&store), ["原来"]);
        store.create_profile(named("新的"), 2).unwrap();
        assert!(!replaced_path(&store.db_path).exists());
    }

    #[test]
    fn an_unfinished_restore_is_undone_at_the_next_start() {
        let tmp = tempfile::tempdir().unwrap();
        let store = store_with(tmp.path(), "原来");
        let db = store.db_path.clone();
        drop(store);
        // Stopped before, then after the restored file got its place.
        for restored in [false, true] {
            fs::rename(&db, replaced_path(&db)).unwrap();
            if restored {
                let other = tempfile::tempdir().unwrap();
                drop(store_with(other.path(), "备份"));
                fs::copy(other.path().join(DB_FILE), &db).unwrap();
            }
            let (store, health) = Store::open(tmp.path()).unwrap();
            assert_eq!(health, DataHealth::Healthy);
            assert_eq!(remarks(&store), ["原来"]);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_blocked_old_file_is_an_error_and_not_an_empty_list() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let mut store = store_with(tmp.path(), "原来");
        // As left behind when neither swapping back nor opening worked.
        drop(store.conn.take());
        let replaced = replaced_path(&store.db_path);
        fs::rename(&store.db_path, &replaced).unwrap();
        let block = |path: &Path| {
            let mut options = fs::OpenOptions::new();
            options.read(true).share_mode(0).open(path).unwrap()
        };
        let holder = block(&replaced);
        assert!(store.list_profiles().is_err());
        assert!(store.create_profile(named("新的"), 2).is_err());
        assert!(!store.db_path.exists(), "no new database in its place");
        drop(holder);

        put_back(&store.db_path).unwrap();
        let holder = block(&store.db_path);
        assert!(store.list_profiles().is_err());
        drop(holder);
        assert_eq!(remarks(&store), ["原来"]);
        store.create_profile(named("新的"), 2).unwrap();
    }
}
