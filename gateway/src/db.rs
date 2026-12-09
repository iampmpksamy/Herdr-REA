//! gateway.db: schema version 3 (M08 made 2, M10 makes 3), the migrations with an automatic,
//! verified backup, the Hub row and the online backup command. `migrate()` moved here from auth.rs.
//!
//! Rules (contract data_model "gateway.db MIGRATION v2"; the same for v3):
//! - A database from a newer gateway (user_version > 3) is refused before anything is written.
//! - Before migrating a v1 or v2 database, an online SQLite backup is written to
//!   `<data>/backups/gateway-v<n>-<UTC yyyymmddThhmmssZ>.db` (0600) with its SHA-256 beside it
//!   (`.db.sha256`, 0600). The backup is re-opened read-only and checked (integrity, the old
//!   version, same owner) before the migration starts; any failure aborts with the database
//!   unchanged.
//! - The migration runs in one transaction.
//! - Rollback: stop the Hub, put the backup in place as gateway.db, start the image that wrote it
//!   (0.7.0 for v1, 0.8.x or 0.9.x for v2). An older gateway refuses a newer user_version, so it
//!   can never run on a migrated database.
//! - v3 (M10, ADR-21) only adds: the `mobile_devices` and `mobile_nonces` tables, two columns on
//!   `pairing_requests` and one on `hub`. No existing row changes.

use crate::hubkey::{self, HubKey};
use anyhow::{Context, Result, bail};
use rea_protocol::ids::{self, IdKind};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

pub const SCHEMA_VERSION: i64 = 3;
pub const DB_FILE: &str = "gateway.db";
pub const BACKUP_DIR: &str = "backups";

/// The 0.7.0 schema (user_version 1), verbatim.
const V1: &str = "
CREATE TABLE owner (id INTEGER PRIMARY KEY CHECK (id = 1), username TEXT NOT NULL, hash TEXT NOT NULL, created INTEGER NOT NULL);
CREATE TABLE sessions (id TEXT PRIMARY KEY, csrf TEXT NOT NULL, created INTEGER NOT NULL, last_seen INTEGER NOT NULL,
                       expires INTEGER NOT NULL, user_agent TEXT NOT NULL, address TEXT NOT NULL, revoked INTEGER NOT NULL);
CREATE TABLE audit (ts INTEGER NOT NULL, event TEXT NOT NULL, detail TEXT NOT NULL);
";

/// Version 2 (contract data_model), applied on top of V1. Times in new tables are Unix ms;
/// sessions and audit keep their 0.7.0 seconds, and `sessions.reauth_until` is Unix ms.
const V2: &str = "
CREATE TABLE hub (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  hub_id TEXT NOT NULL,
  name TEXT NOT NULL,
  pubkey BLOB NOT NULL,
  connectors_enabled INTEGER NOT NULL DEFAULT 0,
  created INTEGER NOT NULL,
  rev INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE devices (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('desktop','server','mobile')),
  name TEXT NOT NULL,
  os TEXT NOT NULL, arch TEXT NOT NULL, app_version TEXT NOT NULL, connector_version TEXT NOT NULL,
  pubkey BLOB NOT NULL UNIQUE, pubkey_fpr TEXT NOT NULL,
  prev_pubkey BLOB, prev_valid_until INTEGER,
  key_store TEXT NOT NULL CHECK (key_store IN ('credman','secret-service','file')),
  scopes TEXT NOT NULL DEFAULT '[\"connector\"]',
  capabilities TEXT NOT NULL DEFAULT '{}',
  created INTEGER NOT NULL, approved INTEGER NOT NULL, approved_by_session TEXT NOT NULL,
  key_rotated INTEGER, expires INTEGER NOT NULL,
  last_seen INTEGER, last_ip TEXT NOT NULL DEFAULT '',
  revoked INTEGER, revoked_reason TEXT,
  rev INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE pairing_windows (
  id TEXT PRIMARY KEY,
  code_hash TEXT NOT NULL,
  created INTEGER NOT NULL, expires INTEGER NOT NULL,
  failures INTEGER NOT NULL DEFAULT 0,
  closed INTEGER, opened_by_session TEXT NOT NULL
);
CREATE TABLE pairing_requests (
  id TEXT PRIMARY KEY,
  window_id TEXT NOT NULL REFERENCES pairing_windows(id),
  pubkey BLOB NOT NULL, pubkey_fpr TEXT NOT NULL,
  nonce TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL, kind TEXT NOT NULL, os TEXT NOT NULL, arch TEXT NOT NULL,
  app_version TEXT NOT NULL, connector_version TEXT NOT NULL, key_store TEXT NOT NULL,
  core_id TEXT NOT NULL, core_name TEXT NOT NULL, core_version TEXT NOT NULL,
  source_ip TEXT NOT NULL, created INTEGER NOT NULL, expires INTEGER NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('pending','approved','denied','expired','claimed')),
  deny_reason TEXT, device_id TEXT REFERENCES devices(id), machine_id TEXT
);
CREATE TABLE machines (
  id TEXT PRIMARY KEY,
  display_name TEXT NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('hub-container','desktop','server','nas-host','ssh-server')),
  route TEXT NOT NULL CHECK (route IN ('hub-core','hub-ssh','connector','none')),
  owner_device TEXT REFERENCES devices(id),
  hub_alias TEXT,
  host_key_fpr TEXT,
  core_id TEXT,
  core_name TEXT, core_version TEXT, os TEXT, arch TEXT, hostname TEXT, app_version TEXT,
  capabilities TEXT NOT NULL DEFAULT '{}', roots TEXT NOT NULL DEFAULT '[]',
  state TEXT NOT NULL DEFAULT 'offline', state_since INTEGER, why TEXT,
  identity_note TEXT,
  reviewed INTEGER NOT NULL DEFAULT 0,
  created INTEGER NOT NULL, last_seen INTEGER,
  rev INTEGER NOT NULL DEFAULT 1, deleted INTEGER
);
CREATE UNIQUE INDEX machines_core ON machines(core_id) WHERE deleted IS NULL AND core_id IS NOT NULL;
CREATE TABLE machine_cores (
  core_id TEXT PRIMARY KEY, machine_id TEXT NOT NULL REFERENCES machines(id),
  first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL, retired INTEGER
);
CREATE TABLE machine_sightings (
  id TEXT PRIMARY KEY,
  seen_by TEXT NOT NULL REFERENCES machines(id),
  alias TEXT NOT NULL, core_id TEXT, host TEXT, target TEXT, version TEXT, state TEXT,
  last_seen INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'new' CHECK (status IN ('new','linked','ignored','imported')),
  linked_machine TEXT REFERENCES machines(id),
  UNIQUE (seen_by, alias)
);
CREATE TABLE workspace_cache (
  machine_id TEXT PRIMARY KEY REFERENCES machines(id),
  core_id TEXT NOT NULL, version INTEGER NOT NULL,
  value TEXT NOT NULL, sha256 TEXT NOT NULL, fetched INTEGER NOT NULL
);
CREATE TABLE op_log (
  op_id TEXT PRIMARY KEY, actor TEXT NOT NULL, machine_id TEXT, kind TEXT NOT NULL,
  created INTEGER NOT NULL, status TEXT NOT NULL, result TEXT, payload_sha256 TEXT NOT NULL
);
CREATE TABLE prefs (
  key TEXT PRIMARY KEY, value TEXT NOT NULL, rev INTEGER NOT NULL,
  updated INTEGER NOT NULL, updated_by TEXT NOT NULL
);
ALTER TABLE sessions ADD COLUMN reauth_until INTEGER NOT NULL DEFAULT 0;
ALTER TABLE audit ADD COLUMN actor TEXT NOT NULL DEFAULT 'owner';
ALTER TABLE audit ADD COLUMN machine_id TEXT;
ALTER TABLE audit ADD COLUMN ip TEXT NOT NULL DEFAULT '';
CREATE INDEX audit_ts ON audit(ts);
";

/// Version 3 (M10, ADR-21), applied on top of V2: phones, tablets and watches. Additive only.
/// `mobile_devices` is separate from `devices` on purpose: another key type (ECDSA P-256, the
/// 65-byte uncompressed point), another credential (signed requests), no machine and no link.
/// `mobile_nonces` holds each accepted request nonce until it can no longer pass the time check.
/// A mobile pairing request is a `pairing_requests` row of kind `mobile` (so the window's rules
/// cover it): `mobile` is its JSON `{form, os_version, model}` and `mobile_device_id` the device
/// its approval created (`device_id` and `machine_id` stay NULL).
const V3: &str = "
CREATE TABLE mobile_devices (
  id TEXT PRIMARY KEY,
  form TEXT NOT NULL CHECK (form IN ('phone','tablet','watch')),
  name TEXT NOT NULL,
  os TEXT NOT NULL, os_version TEXT NOT NULL, model TEXT NOT NULL, app_version TEXT NOT NULL,
  alg TEXT NOT NULL CHECK (alg = 'p256'),
  pubkey BLOB NOT NULL UNIQUE CHECK (length(pubkey) = 65), pubkey_fpr TEXT NOT NULL,
  key_store TEXT NOT NULL,
  scopes TEXT NOT NULL DEFAULT '[\"mobile\"]',
  created INTEGER NOT NULL, approved INTEGER NOT NULL, approved_by_session TEXT NOT NULL,
  expires INTEGER NOT NULL,
  last_seen INTEGER, last_ip TEXT NOT NULL DEFAULT '',
  reauth_until INTEGER NOT NULL DEFAULT 0,
  revoked INTEGER, revoked_reason TEXT,
  rev INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE mobile_nonces (
  device_id TEXT NOT NULL REFERENCES mobile_devices(id),
  nonce TEXT NOT NULL,
  expires INTEGER NOT NULL,
  PRIMARY KEY (device_id, nonce)
) WITHOUT ROWID;
CREATE INDEX mobile_nonces_expires ON mobile_nonces(expires);
ALTER TABLE pairing_requests ADD COLUMN mobile TEXT;
ALTER TABLE pairing_requests ADD COLUMN mobile_device_id TEXT REFERENCES mobile_devices(id);
ALTER TABLE hub ADD COLUMN mobile_enabled INTEGER NOT NULL DEFAULT 0;
";

pub fn now_s() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The shared database connection. Calls are short; Argon2 and core calls happen outside it.
pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock must not take every later request down with it.
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// For tests and tools: a database around an already-migrated connection.
    pub fn from_connection(conn: Connection) -> Arc<Db> {
        Arc::new(Db { conn: Mutex::new(conn) })
    }
}

/// What a start did to the schema.
#[derive(Clone, Debug)]
pub struct Migration {
    pub from: i64,
    pub to: i64,
    /// The verified pre-migration copy (v1 → v2 only; a fresh database has nothing to keep).
    pub backup: Option<PathBuf>,
    pub backup_sha256: Option<String>,
}

#[derive(Clone, Debug)]
pub struct HubRow {
    pub hub_id: String,
    pub name: String,
    pub pubkey: Vec<u8>,
    pub connectors_enabled: bool,
    /// M10: the owner's "phones and tablets" toggle.
    pub mobile_enabled: bool,
}

pub struct Opened {
    pub db: Arc<Db>,
    pub key: HubKey,
    pub key_created: bool,
    pub hub: HubRow,
    pub migration: Option<Migration>,
}

/// One audit row. Never: passwords, codes, keys, tokens, document bodies, input bytes, file
/// contents, task text (contract data_model "New audit events").
pub struct Audit<'a> {
    pub event: &'a str,
    pub detail: &'a str,
    /// `owner`, `device:<dv_>`, `system`.
    pub actor: &'a str,
    pub machine_id: Option<&'a str>,
    pub ip: &'a str,
}

pub fn audit(db: &Connection, a: &Audit<'_>) -> Result<()> {
    db.execute(
        "INSERT INTO audit (ts, event, detail, actor, machine_id, ip) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![now_s() as i64, a.event, a.detail, a.actor, a.machine_id, a.ip],
    )?;
    Ok(())
}

/// HERDR REA M09 (S1): the Hub's name when neither `REA_HUB_NAME` nor a host name gives one.
/// The CasaOS tile sets `REA_HUB_NAME` to the same text at the 0.9.0 upgrade (S7, owner decision).
pub const DEFAULT_HUB_NAME: &str = "OpTermix Hub";

/// The machine's host name (default Hub name): the kernel's, else `HOSTNAME`, else
/// `DEFAULT_HUB_NAME`.
pub fn host_name() -> String {
    let raw = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_default();
    name_or_default(&raw)
}

/// HERDR REA M09 (S1): a raw host name as a Hub name: trimmed and sanitized, else
/// `DEFAULT_HUB_NAME` when nothing shown is left.
fn name_or_default(raw: &str) -> String {
    let n = rea_protocol::sanitize::display(raw.trim(), rea_protocol::limits::DEVICE_NAME_MAX_CHARS);
    if n.trim().is_empty() { DEFAULT_HUB_NAME.to_owned() } else { n.trim().to_owned() }
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).with_context(|| format!("chmod {:o} {}", mode, path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

pub fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
}

/// Opens (and if needed creates or migrates) `<data_dir>/gateway.db`, and loads or creates the
/// Hub identity. `hub_name` is `REA_HUB_NAME` when set: it names a new Hub and renames an
/// existing one.
pub fn open(data_dir: &Path, hub_name: Option<&str>) -> Result<Opened> {
    std::fs::create_dir_all(data_dir)?;
    set_mode(data_dir, 0o700).context("the data folder must be private")?;
    let db_path = data_dir.join(DB_FILE);
    let mut conn = Connection::open(&db_path)?;
    // Owner-only, like its folder (SQLite gives -wal/-shm the database file's mode).
    set_mode(&db_path, 0o600)?;
    // Refuse a newer schema before anything (not even the journal mode) is written.
    let v = user_version(&conn)?;
    if v > SCHEMA_VERSION {
        bail!("gateway.db is from a newer gateway (schema {v}); refusing to change it");
    }
    let mut migration = None;
    let mut backup = None;
    if (1..SCHEMA_VERSION).contains(&v) {
        let (path, sha) = backup_before_migrating(&conn, data_dir, v).context("backup before migrating failed; gateway.db was not changed")?;
        backup = Some((path, sha));
    }
    // A new or v1 database gets the Hub identity now; a Hub that has one (v2 on) never re-keys.
    let (key, key_created) = if v < 2 { HubKey::load_or_create(data_dir)? } else { (HubKey::load(data_dir)?, false) };
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    if v < SCHEMA_VERSION {
        let name = hub_name.map(str::to_owned).unwrap_or_else(host_name);
        migrate(&mut conn, v, &key, &name, backup.as_ref())?;
        migration = Some(Migration { from: v, to: SCHEMA_VERSION, backup: backup.as_ref().map(|b| b.0.clone()), backup_sha256: backup.map(|b| b.1) });
    }
    let mut hub = hub_row(&conn)?.context("gateway.db has no hub row")?;
    if !key.matches(&hub.pubkey) {
        bail!(
            "hub.key does not match this database's Hub identity ({} vs {}): restore the hub.key that belongs to gateway.db; paired devices trust only that key",
            key.fingerprint,
            hubkey::fingerprint_of(&hub.pubkey)
        );
    }
    if let Some(n) = hub_name
        && n != hub.name
    {
        conn.execute("UPDATE hub SET name = ?1, rev = rev + 1 WHERE id = 1", params![n])?;
        hub = hub_row(&conn)?.context("hub row")?;
    }
    Ok(Opened { db: Db::from_connection(conn), key, key_created, hub, migration })
}

fn migrate(conn: &mut Connection, from: i64, key: &HubKey, name: &str, backup: Option<&(PathBuf, String)>) -> Result<()> {
    let tx = conn.transaction()?;
    if from < 1 {
        tx.execute_batch(V1)?;
    }
    if from < 2 {
        tx.execute_batch(V2)?;
        tx.execute(
            "INSERT INTO hub (id, hub_id, name, pubkey, connectors_enabled, created, rev) VALUES (1, ?1, ?2, ?3, 0, ?4, 1)",
            params![ids::new_id(IdKind::Hub), name, key.public_bytes().to_vec(), now_ms() as i64],
        )?;
    }
    if from < 3 {
        tx.execute_batch(V3)?;
    }
    let detail = match backup {
        Some((p, sha)) => format!("schema {from} -> {SCHEMA_VERSION}; backup {} sha256 {sha}", p.file_name().and_then(|n| n.to_str()).unwrap_or("?")),
        None => format!("schema {from} -> {SCHEMA_VERSION}; new database"),
    };
    audit(&tx, &Audit { event: "db_migrated", detail: &detail, actor: "system", machine_id: None, ip: "" })?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

pub fn hub_row(conn: &Connection) -> Result<Option<HubRow>> {
    Ok(conn
        .query_row("SELECT hub_id, name, pubkey, connectors_enabled, mobile_enabled FROM hub WHERE id = 1", [], |r| {
            Ok(HubRow { hub_id: r.get(0)?, name: r.get(1)?, pubkey: r.get(2)?, connectors_enabled: r.get::<_, i64>(3)? != 0, mobile_enabled: r.get::<_, i64>(4)? != 0 })
        })
        .optional()?)
}

/// `yyyymmddThhmmssZ` in UTC, without a date library (civil-from-days, H. Hinnant).
pub fn utc_stamp(unix_s: u64) -> String {
    let days = (unix_s / 86_400) as i64;
    let secs = unix_s % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", secs / 3600, (secs / 60) % 60, secs % 60)
}

/// The automatic pre-migration backup: an online copy, made self-contained (rollback journal),
/// re-opened read-only and checked, then hashed. Returns its path and SHA-256 (hex).
fn backup_before_migrating(src: &Connection, data_dir: &Path, from: i64) -> Result<(PathBuf, String)> {
    let dir = data_dir.join(BACKUP_DIR);
    std::fs::create_dir_all(&dir)?;
    set_mode(&dir, 0o700)?;
    let stamp = utc_stamp(now_s());
    let mut path = dir.join(format!("gateway-v{from}-{stamp}.db"));
    let mut n = 1;
    while std::fs::symlink_metadata(&path).is_ok() {
        path = dir.join(format!("gateway-v{from}-{stamp}-{n}.db"));
        n += 1;
    }
    let result = (|| -> Result<String> {
        copy_online(src, &path)?;
        let check = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let ok: String = check.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if ok != "ok" {
            bail!("the backup failed its integrity check: {ok}");
        }
        if user_version(&check)? != from {
            bail!("the backup is not schema {from}");
        }
        let owners = |c: &Connection| -> Result<i64> { Ok(c.query_row("SELECT COUNT(*) FROM owner", [], |r| r.get(0))?) };
        if owners(&check)? != owners(src)? {
            bail!("the backup does not hold the owner");
        }
        drop(check);
        let sha = ids::sha256_hex(&std::fs::read(&path)?);
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("backup.db");
        let side = path.with_file_name(format!("{name}.sha256"));
        hubkey::write_new_private(&side, format!("{sha}  {name}\n").as_bytes())?;
        Ok(sha)
    })();
    match result {
        Ok(sha) => Ok((path, sha)),
        Err(e) => {
            // An unverified copy is not a backup: never leave one that looks like it.
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}

/// An online copy of `src` into the new file `to` (0600, never overwriting), in rollback-journal
/// mode so the copy is one self-contained file.
fn copy_online(src: &Connection, to: &Path) -> Result<()> {
    hubkey::write_new_private(to, b"")?;
    let mut dst = Connection::open(to)?;
    {
        let b = rusqlite::backup::Backup::new(src, &mut dst)?;
        b.run_to_completion(256, std::time::Duration::from_millis(10), None)?;
    }
    dst.pragma_update(None, "journal_mode", "DELETE")?;
    dst.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// Where `backup <file>` puts the copy of the Hub identity key: `<file>.hub.key`.
pub fn key_backup_path(to: &Path) -> PathBuf {
    let mut name = to.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".hub.key");
    to.with_file_name(name)
}

/// `optermix-hub backup <file>`: a consistent copy of gateway.db while the Hub runs, and a
/// copy of `hub.key` beside it as `<file>.hub.key`, both written owner-only (0600) and never over
/// an existing file. A schema-2 database opens only next to the key it was made with, so a
/// restore puts both back: stop the Hub, copy `<file>` to gateway.db and `<file>.hub.key` to
/// hub.key (0600, owned by the Hub's user), start it. The key copy is as sensitive as hub.key
/// itself (TM-26). Returns the key copy's path, or None when the data folder has no hub.key yet
/// (a 0.7.0 database: its migration creates the key).
pub fn backup(data_dir: &Path, to: &Path) -> Result<Option<PathBuf>> {
    let key_to = key_backup_path(to);
    for p in [to, key_to.as_path()] {
        if std::fs::symlink_metadata(p).is_ok() {
            bail!("{} exists; choose a new file", p.display());
        }
    }
    let src = Connection::open_with_flags(data_dir.join(DB_FILE), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // The key as the Hub would load it (a regular 32-byte file), read before anything is written.
    let key = match std::fs::symlink_metadata(data_dir.join(hubkey::FILE)) {
        Ok(_) => {
            HubKey::load(data_dir)?;
            Some(std::fs::read(data_dir.join(hubkey::FILE))?)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if user_version(&src)? >= 2 {
                bail!("{} is missing: this database cannot be restored without it", data_dir.join(hubkey::FILE).display());
            }
            None
        }
        Err(e) => return Err(e.into()),
    };
    copy_online(&src, to)?;
    let Some(key) = key else { return Ok(None) };
    if let Err(e) = hubkey::write_new_private(&key_to, &key) {
        // Never leave a database copy that looks complete without its key.
        let _ = std::fs::remove_file(to);
        return Err(e).with_context(|| format!("write {}", key_to.display()));
    }
    Ok(Some(key_to))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// HERDR REA M09 (S1): the default Hub name is OpTermix's and a valid `REA_HUB_NAME`.
    #[test]
    fn the_default_hub_name_is_optermix_hub() {
        assert_eq!(DEFAULT_HUB_NAME, "OpTermix Hub");
        assert_eq!(crate::config::parse_hub_name(DEFAULT_HUB_NAME).unwrap(), DEFAULT_HUB_NAME);
        assert!(!host_name().trim().is_empty());
        // The fallback branch itself: nothing shown is left of an empty or invisible host name.
        for raw in ["", "  \n", "\u{202e}"] {
            assert_eq!(name_or_default(raw), DEFAULT_HUB_NAME, "{raw:?}");
        }
        assert_eq!(name_or_default("box"), "box");
        assert_eq!(name_or_default("  box\n"), "box");
    }

    pub fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rea-gw-db-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// What 0.7.0 (schema 1) does when it opens a database: auth.rs `Auth::open` + `migrate()`
    /// of commit 0918a49, verbatim in effect. Used to prove the backup restores for rollback.
    pub fn open_like_070(data_dir: &Path) -> Result<Connection> {
        let conn = Connection::open(data_dir.join(DB_FILE))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if v > 1 {
            bail!("gateway.db is from a newer gateway (schema {v}); refusing to change it");
        }
        if v < 1 {
            conn.execute_batch(&format!("BEGIN; {V1} PRAGMA user_version = 1; COMMIT;"))?;
        }
        Ok(conn)
    }

    /// A v1 database as 0.7.0 leaves it: owner, two sessions (one revoked), audit rows.
    pub fn v1_fixture(data_dir: &Path) -> (String, Vec<String>) {
        std::fs::create_dir_all(data_dir).unwrap();
        let c = open_like_070(data_dir).unwrap();
        let hash = crate::auth::hash_password("correct horse battery").unwrap();
        c.execute("INSERT INTO owner (id, username, hash, created) VALUES (1, 'owner', ?1, 1700000000)", params![hash]).unwrap();
        let s1 = "a".repeat(64);
        let s2 = "b".repeat(64);
        let far = (now_s() + 3600) as i64;
        for (id, revoked) in [(&s1, 0), (&s2, 1)] {
            c.execute(
                "INSERT INTO sessions (id, csrf, created, last_seen, expires, user_agent, address, revoked) VALUES (?1, 'csrf', ?2, ?2, ?3, 'ua', '127.0.0.1', ?4)",
                params![id, now_s() as i64, far, revoked],
            )
            .unwrap();
        }
        for (ts, e, d) in [(1700000000i64, "setup", "owner"), (1700000001, "login", "127.0.0.1"), (1700000002, "login_failed", "10.0.0.9")] {
            c.execute("INSERT INTO audit (ts, event, detail) VALUES (?1, ?2, ?3)", params![ts, e, d]).unwrap();
        }
        drop(c);
        (hash, vec![s1, s2])
    }

    fn file_sha(p: &Path) -> String {
        ids::sha256_hex(&std::fs::read(p).unwrap())
    }

    #[test]
    fn a_v1_database_migrates_to_the_current_schema_keeping_owner_sessions_and_audit() {
        let d = temp("v1");
        let (hash, sessions) = v1_fixture(&d);
        let o = open(&d, None).unwrap();
        let m = o.migration.clone().unwrap();
        assert_eq!((m.from, m.to), (1, SCHEMA_VERSION));
        let c = o.db.lock();
        assert_eq!(user_version(&c).unwrap(), SCHEMA_VERSION);
        let (name, h): (String, String) = c.query_row("SELECT username, hash FROM owner WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((name.as_str(), h.as_str()), ("owner", hash.as_str()));
        let rows: Vec<(String, i64, i64)> =
            c.prepare("SELECT id, revoked, reauth_until FROM sessions ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(rows, vec![(sessions[0].clone(), 0, 0), (sessions[1].clone(), 1, 0)]);
        let audit: Vec<(i64, String, String, String, String)> = c
            .prepare("SELECT ts, event, detail, actor, ip FROM audit ORDER BY rowid")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(audit[..3].iter().map(|a| (a.0, a.1.as_str(), a.2.as_str(), a.3.as_str())).collect::<Vec<_>>(), vec![
            (1700000000, "setup", "owner", "owner"),
            (1700000001, "login", "127.0.0.1", "owner"),
            (1700000002, "login_failed", "10.0.0.9", "owner")
        ]);
        assert_eq!(audit[3].1, "db_migrated");
        assert!(audit[3].2.contains(m.backup_sha256.as_deref().unwrap()), "the migration audit names the backup's hash");
        // Every v2 and v3 table exists, and the Hub row matches hub.key.
        for t in ["hub", "devices", "pairing_windows", "pairing_requests", "machines", "machine_cores", "machine_sightings", "workspace_cache", "op_log", "prefs", "mobile_devices", "mobile_nonces"] {
            let n: i64 = c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", params![t], |r| r.get(0)).unwrap();
            assert_eq!(n, 1, "{t}");
        }
        assert!(ids::is_id(IdKind::Hub, &o.hub.hub_id) && o.key.matches(&o.hub.pubkey) && !o.hub.connectors_enabled && !o.hub.mobile_enabled);
        drop(c);
        // The backup: 0600 in a 0700 folder, its hash beside it, schema 1.
        let b = m.backup.unwrap();
        let fname = b.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(fname.starts_with("gateway-v1-") && fname.ends_with("Z.db") && fname.len() == "gateway-v1-20261126T040000Z.db".len(), "{fname}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&b).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(b.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(d.join("hub.key")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let side = std::fs::read_to_string(b.with_file_name(format!("{fname}.sha256"))).unwrap();
        assert_eq!(side, format!("{}  {fname}\n", file_sha(&b)));
        assert_eq!(m.backup_sha256.as_deref(), Some(file_sha(&b).as_str()));
        // A second start changes nothing and makes no second backup.
        drop(o);
        let again = open(&d, None).unwrap();
        assert!(again.migration.is_none() && !again.key_created);
        assert_eq!(std::fs::read_dir(d.join(BACKUP_DIR)).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn restoring_the_v1_backup_lets_the_070_schema_code_open_it() {
        let d = temp("rollback");
        let (hash, _) = v1_fixture(&d);
        let o = open(&d, None).unwrap();
        let b = o.migration.clone().unwrap().backup.unwrap();
        drop(o);
        // 0.7.0 refuses the migrated database ...
        let err = open_like_070(&d).unwrap_err().to_string();
        assert!(err.contains(&format!("newer gateway (schema {SCHEMA_VERSION})")), "{err}");
        // ... and opens the restored backup, owner and password intact.
        let r = d.join("restored");
        std::fs::create_dir_all(&r).unwrap();
        std::fs::copy(&b, r.join(DB_FILE)).unwrap();
        let c = open_like_070(&r).unwrap();
        assert_eq!(user_version(&c).unwrap(), 1);
        let h: String = c.query_row("SELECT hash FROM owner WHERE id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(h, hash);
        assert!(crate::auth::verify_password("correct horse battery", &h));
        let n: i64 = c.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
        drop(c);
        // And the new Hub migrates the restored copy again (roll forward works too).
        let again = open(&r, None).unwrap();
        assert_eq!(again.migration.unwrap().from, 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_newer_database_is_refused_untouched() {
        let d = temp("newer");
        std::fs::create_dir_all(&d).unwrap();
        {
            let c = Connection::open(d.join(DB_FILE)).unwrap();
            c.execute_batch(&format!("CREATE TABLE future (x INTEGER); PRAGMA user_version = {};", SCHEMA_VERSION + 1)).unwrap();
        }
        let before = file_sha(&d.join(DB_FILE));
        let err = open(&d, None).err().unwrap().to_string();
        assert!(err.contains(&format!("newer gateway (schema {})", SCHEMA_VERSION + 1)), "{err}");
        assert_eq!(file_sha(&d.join(DB_FILE)), before, "not a byte changed");
        assert!(!d.join(BACKUP_DIR).exists(), "no backup made");
        assert!(!d.join("hub.key").exists(), "no Hub key made");
        assert!(!d.join("gateway.db-wal").exists(), "the journal mode was not switched");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_new_database_is_created_at_the_current_schema_with_a_hub_row() {
        let d = temp("fresh");
        let o = open(&d, Some("Home Hub")).unwrap();
        let m = o.migration.clone().unwrap();
        assert_eq!((m.from, m.to), (0, SCHEMA_VERSION));
        assert!(m.backup.is_none() && o.key_created);
        assert_eq!(o.hub.name, "Home Hub");
        drop(o);
        // REA_HUB_NAME renames an existing Hub; unset keeps the stored name.
        assert_eq!(open(&d, Some("Renamed")).unwrap().hub.name, "Renamed");
        assert_eq!(open(&d, None).unwrap().hub.name, "Renamed");
        let _ = std::fs::remove_dir_all(d);
    }

    /// A 0.8.x / 0.9.x database (schema 2) with a paired desktop, as it is on disk.
    pub fn v2_fixture(data_dir: &Path) -> (String, Vec<u8>) {
        std::fs::create_dir_all(data_dir).unwrap();
        let (key, _) = HubKey::load_or_create(data_dir).unwrap();
        let c = Connection::open(data_dir.join(DB_FILE)).unwrap();
        c.pragma_update(None, "journal_mode", "WAL").unwrap();
        c.execute_batch(&format!("BEGIN; {V1} {V2} PRAGMA user_version = 2; COMMIT;")).unwrap();
        let hub_id = ids::new_id(IdKind::Hub);
        c.execute("INSERT INTO owner (id, username, hash, created) VALUES (1, 'owner', 'h', 1700000000)", []).unwrap();
        c.execute("INSERT INTO hub (id, hub_id, name, pubkey, connectors_enabled, created, rev) VALUES (1, ?1, 'Old Hub', ?2, 1, 1, 4)", params![hub_id, key.public_bytes().to_vec()]).unwrap();
        c.execute(
            "INSERT INTO devices (id, kind, name, os, arch, app_version, connector_version, pubkey, pubkey_fpr, key_store, created, approved, approved_by_session, expires)
             VALUES ('dv_a', 'desktop', 'PC', 'linux', 'x86_64', '0.9.1', '0.9.1', x'0102', 'F', 'secret-service', 1, 1, 's', 9)",
            [],
        )
        .unwrap();
        c.execute("INSERT INTO pairing_windows (id, code_hash, created, expires, failures, closed, opened_by_session) VALUES ('pw_a', 'h', 1, 2, 0, 3, 's')", []).unwrap();
        c.execute(
            "INSERT INTO pairing_requests (id, window_id, pubkey, pubkey_fpr, nonce, name, kind, os, arch, app_version, connector_version, key_store, core_id, core_name, core_version, source_ip, created, expires, state, device_id)
             VALUES ('pr_a', 'pw_a', x'0102', 'F', 'n', 'PC', 'desktop', 'linux', 'x86_64', '0.9.1', '0.9.1', 'secret-service', 'c', 'c', '1', '', 1, 2, 'claimed', 'dv_a')",
            [],
        )
        .unwrap();
        (hub_id, key.public_bytes().to_vec())
    }

    /// M10: a schema-2 Hub (0.8.x, 0.9.x) moves to schema 3 with a verified backup; its Hub
    /// identity, devices and pairing history are unchanged, and nothing mobile is on.
    #[test]
    fn a_v2_database_migrates_to_v3_keeping_the_hub_devices_and_pairing_rows() {
        let d = temp("v2");
        let (hub_id, pubkey) = v2_fixture(&d);
        let key_before = file_sha(&d.join("hub.key"));
        let o = open(&d, None).unwrap();
        let m = o.migration.clone().unwrap();
        assert_eq!((m.from, m.to), (2, 3));
        assert!(!o.key_created && file_sha(&d.join("hub.key")) == key_before, "the Hub key is the same file");
        assert_eq!((o.hub.hub_id.as_str(), o.hub.name.as_str(), o.hub.pubkey.as_slice(), o.hub.connectors_enabled, o.hub.mobile_enabled), (hub_id.as_str(), "Old Hub", pubkey.as_slice(), true, false));
        let c = o.db.lock();
        assert_eq!(user_version(&c).unwrap(), 3);
        let dev: (String, String, i64) = c.query_row("SELECT id, key_store, rev FROM devices", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(dev, ("dv_a".to_owned(), "secret-service".to_owned(), 1));
        let req: (String, Option<String>, Option<String>, Option<String>) = c.query_row("SELECT state, device_id, mobile, mobile_device_id FROM pairing_requests WHERE id = 'pr_a'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(req, ("claimed".to_owned(), Some("dv_a".to_owned()), None, None));
        let n: i64 = c.query_row("SELECT (SELECT COUNT(*) FROM mobile_devices) + (SELECT COUNT(*) FROM mobile_nonces)", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        let fk: i64 = c.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 0);
        // A mobile key is 65 bytes, one form of three, one algorithm.
        let ins = |form: &str, alg: &str, key: Vec<u8>| {
            c.execute(
                "INSERT INTO mobile_devices (id, form, name, os, os_version, model, app_version, alg, pubkey, pubkey_fpr, key_store, created, approved, approved_by_session, expires)
                 VALUES (?1, ?2, 'Tab', 'android', '14', 'SM-X205', '0.10.0', ?3, ?4, 'F', 'android-tee', 1, 1, 's', 9)",
                params![format!("dv_{}", key.len() + form.len() + alg.len()), form, alg, key],
            )
        };
        assert!(ins("tablet", "p256", vec![4u8; 65]).is_ok());
        assert!(ins("tablet", "p256", vec![4u8; 65]).is_err(), "a key belongs to one device");
        assert!(ins("tablet", "p256", vec![4u8; 32]).is_err(), "not an Ed25519-sized key");
        assert!(ins("laptop", "p256", vec![5u8; 65]).is_err() && ins("phone", "ed25519", vec![6u8; 65]).is_err());
        drop(c);
        // The backup is the schema-2 database: 0.9.x opens it as it was.
        let b = m.backup.unwrap();
        let fname = b.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(fname.starts_with("gateway-v2-") && fname.ends_with("Z.db"), "{fname}");
        let bc = Connection::open_with_flags(&b, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(user_version(&bc).unwrap(), 2);
        let cols: i64 = bc.query_row("SELECT COUNT(*) FROM pragma_table_info('hub') WHERE name = 'mobile_enabled'", [], |r| r.get(0)).unwrap();
        assert_eq!(cols, 0, "the backup has no v3 column");
        drop(bc);
        drop(o);
        // A second start migrates nothing; a schema-2 Hub without its hub.key is refused, not re-keyed.
        assert!(open(&d, None).unwrap().migration.is_none());
        let d2 = temp("v2-nokey");
        v2_fixture(&d2);
        std::fs::remove_file(d2.join("hub.key")).unwrap();
        let err = open(&d2, None).err().unwrap().to_string();
        assert!(err.contains("hub.key is missing"), "{err}");
        assert!(!d2.join("hub.key").exists());
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::remove_dir_all(d2);
    }

    #[test]
    fn a_missing_or_foreign_hub_key_is_refused() {
        let d = temp("foreign");
        let hub_id = open(&d, None).unwrap().hub.hub_id;
        let good = std::fs::read(d.join("hub.key")).unwrap();
        std::fs::remove_file(d.join("hub.key")).unwrap();
        let err = open(&d, None).err().unwrap().to_string();
        assert!(err.contains("hub.key is missing"), "{err}");
        assert!(!d.join("hub.key").exists(), "an existing Hub never makes a new key");
        hubkey::write_new_private(&d.join("hub.key"), &[7u8; 32]).unwrap();
        let err = open(&d, None).err().unwrap().to_string();
        assert!(err.contains("hub.key does not match"), "{err}");
        // The stored identity is unchanged (no silent re-keying), and the right key works again.
        std::fs::remove_file(d.join("hub.key")).unwrap();
        hubkey::write_new_private(&d.join("hub.key"), &good).unwrap();
        assert_eq!(open(&d, None).unwrap().hub.hub_id, hub_id);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_failed_backup_aborts_the_migration() {
        let d = temp("nobackup");
        v1_fixture(&d);
        // A file where the backups folder should be: the backup cannot be written.
        std::fs::write(d.join(BACKUP_DIR), b"not a folder").unwrap();
        let before = file_sha(&d.join(DB_FILE));
        let err = format!("{:#}", open(&d, None).err().unwrap());
        assert!(err.contains("backup before migrating failed"), "{err}");
        let c = Connection::open_with_flags(d.join(DB_FILE), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(user_version(&c).unwrap(), 1, "still schema 1");
        drop(c);
        assert_eq!(file_sha(&d.join(DB_FILE)), before);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn utc_stamps_are_exact() {
        assert_eq!(utc_stamp(0), "19700101T000000Z");
        assert_eq!(utc_stamp(1_764_000_000), "20251124T160000Z");
        assert_eq!(utc_stamp(951_782_400), "20000229T000000Z");
        assert_eq!(utc_stamp(4_102_444_799), "20991231T235959Z");
    }

    #[test]
    fn the_online_backup_never_overwrites_and_restores() {
        let d = temp("online");
        let _ = open(&d, None).unwrap();
        let copy = d.join("copy.db");
        let key_copy = backup(&d, &copy).unwrap().unwrap();
        assert_eq!(key_copy, d.join("copy.db.hub.key"));
        assert!(backup(&d, &copy).is_err(), "never overwrites");
        let c = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(user_version(&c).unwrap(), SCHEMA_VERSION);
        // The key copy: the same 32 bytes, owner-only.
        assert_eq!(std::fs::read(&key_copy).unwrap(), std::fs::read(d.join("hub.key")).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&key_copy).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // A key copy already there: refused before the database copy is written.
        let other = d.join("other.db");
        std::fs::write(key_backup_path(&other), b"x").unwrap();
        assert!(backup(&d, &other).is_err() && !other.exists());
        let _ = std::fs::remove_dir_all(d);
    }

    /// Review finding (restore drill): backup, lose the data folder, start fresh (a new hub.key),
    /// then restore. The database copy alone is refused next to the new key; with its key copy
    /// the Hub starts with its old identity and owner.
    #[test]
    fn a_backup_restores_after_the_data_folder_is_lost() {
        let d = temp("drill");
        let o = open(&d, None).unwrap();
        let (hub_id, fpr) = (o.hub.hub_id.clone(), o.key.fingerprint.clone());
        o.db.lock().execute("INSERT INTO owner (id, username, hash, created) VALUES (1, 'owner', 'h', 1)", []).unwrap();
        drop(o);
        let saved = temp("drill-saved");
        std::fs::create_dir_all(&saved).unwrap();
        let copy = saved.join("gateway.db");
        let key_copy = backup(&d, &copy).unwrap().unwrap();
        // Loss, then a fresh start: a new identity.
        std::fs::remove_dir_all(&d).unwrap();
        let fresh = open(&d, None).unwrap();
        assert_ne!(fresh.key.fingerprint, fpr);
        drop(fresh);
        for f in ["gateway.db", "gateway.db-wal", "gateway.db-shm"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        std::fs::copy(&copy, d.join("gateway.db")).unwrap();
        let err = format!("{:#}", open(&d, None).err().expect("refused"));
        assert!(err.contains("hub.key does not match"), "the database alone: {err}");
        std::fs::remove_file(d.join("hub.key")).unwrap();
        std::fs::copy(&key_copy, d.join("hub.key")).unwrap();
        let back = open(&d, None).unwrap();
        assert_eq!((back.hub.hub_id.as_str(), back.key.fingerprint.as_str()), (hub_id.as_str(), fpr.as_str()));
        let n: i64 = back.db.lock().query_row("SELECT COUNT(*) FROM owner", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::remove_dir_all(saved);
    }
}
