-- 夜函 schema v1. Runs inside one transaction (see migrate.rs).
-- Stores ONLY remark/routing metadata and settings. Never credentials.

CREATE TABLE profiles (
    id                TEXT PRIMARY KEY NOT NULL,
    remark            TEXT NOT NULL,
    note              TEXT,
    mode              TEXT NOT NULL CHECK (mode IN ('official', 'channel')),
    channel           TEXT,
    role_platform     TEXT,
    avatar            TEXT NOT NULL,
    sort_order        INTEGER NOT NULL,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    last_selected_at  INTEGER,
    last_confirmed_at INTEGER,
    deleted_at        INTEGER
);

CREATE INDEX profiles_live_order ON profiles (deleted_at, sort_order, created_at);

-- One row per Settings field; value is JSON.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

-- app_version (last writer), created_at.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT
);
