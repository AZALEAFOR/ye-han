//! Schema migrations (`PRAGMA user_version`).
//!
//! Each step N→N+1:
//! 1. if the file held anything before (version > 0 or any schema object), copy it with
//!    the SQLite backup API to `backups/yehan-v{N}-{ts}.db`;
//! 2. run the step's SQL and set `user_version = N+1` in ONE transaction.
//!
//! On error the transaction rolls back (user_version is part of the database
//! header, so it rolls back too): the file stays exactly at version N and the
//! error is returned. Earlier, already committed steps stay committed — each is
//! a complete, consistent version on its own, and its backup exists.

use std::path::Path;

use rusqlite::Connection;

use crate::{backup, StoreError};

pub(crate) struct Migration {
    /// Version after this step.
    pub to: i64,
    pub sql: &'static str,
}

pub(crate) const MIGRATIONS: &[Migration] = &[Migration {
    to: 1,
    sql: include_str!("../migrations/001_initial.sql"),
}];

pub(crate) struct MigrationOutcome {
    pub from: i64,
    pub to: i64,
    /// First backup file name written (None for a brand-new empty database).
    pub backup: Option<String>,
}

pub(crate) fn user_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
}

fn has_schema_objects(conn: &Connection) -> rusqlite::Result<bool> {
    let n: i64 = conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
    Ok(n > 0)
}

/// Bring `conn` up to the last step of `steps`.
pub(crate) fn migrate(
    conn: &mut Connection,
    backup_dir: &Path,
    steps: &[Migration],
    now: i64,
) -> Result<MigrationOutcome, StoreError> {
    let from = user_version(conn).map_err(db)?;
    let worth_keeping = from > 0 || has_schema_objects(conn).map_err(db)?;
    let mut current = from;
    let mut first_backup = None;
    for step in steps.iter().filter(|s| s.to > from) {
        debug_assert_eq!(step.to, current + 1, "migrations must be consecutive");
        if worth_keeping {
            let name = format!("yehan-v{current}-{now}.db");
            let info = backup::backup_to(conn, backup_dir, &name)?;
            tracing::info!(from = current, to = step.to, backup = %info, "migration backup written");
            if first_backup.is_none() {
                first_backup = Some(info);
            }
        }
        let tx = conn.transaction().map_err(db)?;
        let applied = tx
            .execute_batch(step.sql)
            .and_then(|_| tx.pragma_update(None, "user_version", step.to));
        match applied {
            Ok(()) => tx.commit().map_err(db)?,
            Err(e) => {
                drop(tx); // rollback
                tracing::error!(from = current, to = step.to, error = %e, "migration failed, rolled back");
                return Err(StoreError::Db(format!(
                    "数据升级 v{current}→v{} 失败，已回滚：{e}",
                    step.to
                )));
            }
        }
        current = step.to;
    }
    Ok(MigrationOutcome {
        from,
        to: current,
        backup: first_backup,
    })
}

fn db(e: rusqlite::Error) -> StoreError {
    StoreError::Db(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failing_step_rolls_back_and_keeps_backup() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        let mut conn = Connection::open(dir.path().join("t.db")).unwrap();
        migrate(&mut conn, &backups, &MIGRATIONS[..1], 1).unwrap();
        conn.execute(
            "INSERT INTO settings(key, value) VALUES ('motion', '\"full\"')",
            [],
        )
        .unwrap();

        let bad = [
            Migration {
                to: 1,
                sql: MIGRATIONS[0].sql,
            },
            Migration {
                to: 2,
                sql: "CREATE TABLE extra(x INTEGER); INSERT INTO nope VALUES (1);",
            },
        ];
        let err = migrate(&mut conn, &backups, &bad, 5).err().unwrap();
        assert!(matches!(err, StoreError::Db(_)));
        assert_eq!(user_version(&conn).unwrap(), 1);
        let extra: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'extra'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(extra, 0, "half-applied step must not remain");
        assert!(backups.join("yehan-v1-5.db").is_file());

        let good = [
            Migration {
                to: 1,
                sql: MIGRATIONS[0].sql,
            },
            Migration {
                to: 2,
                sql: "CREATE TABLE extra(x INTEGER);",
            },
        ];
        let out = migrate(&mut conn, &backups, &good, 6).unwrap();
        assert_eq!((out.from, out.to), (1, 2));
        assert_eq!(out.backup.as_deref(), Some("yehan-v1-6.db"));
        let value: String = conn
            .query_row("SELECT value FROM settings WHERE key='motion'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(value, "\"full\"");
    }
}
