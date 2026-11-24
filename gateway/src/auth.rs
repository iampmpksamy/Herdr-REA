//! Single-owner authentication: first-run setup guarded by a local token, Argon2id passwords,
//! server-side sessions (only a SHA-256 of the token is stored), per-session CSRF tokens,
//! expiry, idle timeout, revocation and login rate limiting. No default credentials exist.

use anyhow::{Context, Result, bail};
use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use base64::Engine;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const SCHEMA_VERSION: i64 = 1;
pub const MIN_PASSWORD: usize = 12;
pub const MAX_PASSWORD: usize = 1024;
/// Failed logins allowed per address in WINDOW, and for everyone together.
const PER_IP_FAILURES: usize = 5;
const GLOBAL_FAILURES: usize = 30;
const WINDOW: u64 = 600;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::fill(&mut buf[..]);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

fn digest(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Equal-length comparison without early exit (tokens and CSRF values).
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn hash_password(password: &str) -> Result<String> {
    Ok(Argon2::default().hash_password(password.as_bytes()).map_err(|e| anyhow::anyhow!("hash: {e}"))?.to_string())
}

pub fn verify_password(password: &str, phc: &str) -> bool {
    PasswordHash::new(phc).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

pub fn password_problem(password: &str) -> Option<&'static str> {
    if password.chars().count() < MIN_PASSWORD {
        Some("Use at least 12 characters")
    } else if password.len() > MAX_PASSWORD {
        Some("That password is too long")
    } else {
        None
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionInfo {
    pub id: String,
    pub created: u64,
    pub last_seen: u64,
    pub expires: u64,
    pub user_agent: String,
    pub address: String,
    pub current: bool,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub username: String,
    pub csrf: String,
}

pub struct Auth {
    db: Mutex<Connection>,
    setup_token_path: PathBuf,
    failures: Mutex<HashMap<IpAddr, Vec<u64>>>,
    global_failures: Mutex<Vec<u64>>,
    max_age: u64,
    idle: u64,
    /// A real Argon2id hash verified against when the username is wrong, so timing does not
    /// tell an attacker whether the owner's name was right.
    dummy_hash: String,
}

impl Auth {
    pub fn open(data_dir: &Path, max_age: u64, idle: u64) -> Result<Auth> {
        std::fs::create_dir_all(data_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(data_dir, std::fs::Permissions::from_mode(0o700)).context("data folder must be private")?;
        }
        let db_path = data_dir.join("gateway.db");
        let conn = Connection::open(&db_path)?;
        // Owner-only, like its folder (SQLite gives -wal/-shm the database file's mode).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o600))?;
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrate(&conn)?;
        Ok(Auth {
            db: Mutex::new(conn),
            setup_token_path: data_dir.join("setup-token"),
            failures: Mutex::new(HashMap::new()),
            global_failures: Mutex::new(Vec::new()),
            max_age,
            idle,
            dummy_hash: hash_password(&random_token(24))?,
        })
    }

    pub fn needs_setup(&self) -> Result<bool> {
        let n: i64 = self.db.lock().unwrap().query_row("SELECT COUNT(*) FROM owner", [], |r| r.get(0))?;
        Ok(n == 0)
    }

    /// First run: writes a one-time setup token readable only by the gateway's user. Whoever
    /// can read it (the person who deployed the gateway) can create the owner account; someone
    /// who merely reaches the web page first cannot.
    pub fn ensure_setup_token(&self) -> Result<Option<PathBuf>> {
        if !self.needs_setup()? {
            let _ = std::fs::remove_file(&self.setup_token_path);
            return Ok(None);
        }
        if !self.setup_token_path.exists() {
            let token = random_token(24);
            write_private(&self.setup_token_path, format!("{token}\n").as_bytes())?;
        }
        Ok(Some(self.setup_token_path.clone()))
    }

    pub fn setup(&self, token: &str, username: &str, password: &str) -> Result<()> {
        let expected = std::fs::read_to_string(&self.setup_token_path).unwrap_or_default();
        if expected.trim().is_empty() || !same(expected.trim(), token.trim()) {
            bail!("setup token");
        }
        let hash = hash_password(password)?;
        let db = self.db.lock().unwrap();
        // Inside the lock: two racing setups cannot both create an owner.
        let n: i64 = db.query_row("SELECT COUNT(*) FROM owner", [], |r| r.get(0))?;
        if n > 0 {
            bail!("already set up");
        }
        db.execute("INSERT INTO owner (id, username, hash, created) VALUES (1, ?1, ?2, ?3)", params![username, hash, now() as i64])?;
        audit(&db, "setup", username)?;
        drop(db);
        let _ = std::fs::remove_file(&self.setup_token_path);
        Ok(())
    }

    /// Ok(None): too many failures from this address or overall (answer 429 without checking).
    pub fn rate_limited(&self, ip: IpAddr) -> bool {
        let cutoff = now().saturating_sub(WINDOW);
        let mut per = self.failures.lock().unwrap();
        let list = per.entry(ip).or_default();
        list.retain(|t| *t > cutoff);
        let mut global = self.global_failures.lock().unwrap();
        global.retain(|t| *t > cutoff);
        list.len() >= PER_IP_FAILURES || global.len() >= GLOBAL_FAILURES
    }

    fn failed(&self, ip: IpAddr) {
        self.failures.lock().unwrap().entry(ip).or_default().push(now());
        self.global_failures.lock().unwrap().push(now());
    }

    /// Returns (token for the cookie, session) on success.
    pub fn login(&self, username: &str, password: &str, ip: IpAddr, user_agent: &str) -> Result<Option<(String, Session)>> {
        let owner: Option<(String, String)> = self
            .db
            .lock()
            .unwrap()
            .query_row("SELECT username, hash FROM owner WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let ok = match &owner {
            Some((name, hash)) => {
                let pw = verify_password(password, hash);
                same(name, username) && pw
            }
            None => {
                verify_password(password, &self.dummy_hash);
                false
            }
        };
        if !ok {
            self.failed(ip);
            audit(&self.db.lock().unwrap(), "login_failed", &ip.to_string())?;
            return Ok(None);
        }
        let username = owner.unwrap().0;
        let token = random_token(32);
        let csrf = random_token(32);
        let id = digest(&token);
        let t = now();
        let ua: String = user_agent.chars().take(200).collect();
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO sessions (id, csrf, created, last_seen, expires, user_agent, address, revoked) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, 0)",
            params![id, csrf, t as i64, (t + self.max_age) as i64, ua, ip.to_string()],
        )?;
        audit(&db, "login", &ip.to_string())?;
        // Old rows go once a day's worth of their lifetime has passed.
        db.execute("DELETE FROM sessions WHERE expires < ?1", params![(t.saturating_sub(86400)) as i64])?;
        Ok(Some((token, Session { id, username, csrf })))
    }

    /// The live session for a cookie token, refreshing its idle clock.
    pub fn session(&self, token: &str) -> Result<Option<Session>> {
        let id = digest(token);
        let t = now();
        let db = self.db.lock().unwrap();
        let row: Option<(String, i64, i64, i64)> = db
            .query_row("SELECT csrf, last_seen, expires, revoked FROM sessions WHERE id = ?1", params![id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?;
        let Some((csrf, last_seen, expires, revoked)) = row else { return Ok(None) };
        if revoked != 0 || t as i64 >= expires || t.saturating_sub(last_seen as u64) > self.idle {
            return Ok(None);
        }
        if t.saturating_sub(last_seen as u64) >= 30 {
            db.execute("UPDATE sessions SET last_seen = ?1 WHERE id = ?2", params![t as i64, id])?;
        }
        let username: String = db.query_row("SELECT username FROM owner WHERE id = 1", [], |r| r.get(0))?;
        Ok(Some(Session { id, username, csrf }))
    }

    pub fn revoke(&self, id: &str) -> Result<bool> {
        let db = self.db.lock().unwrap();
        let n = db.execute("UPDATE sessions SET revoked = 1 WHERE id = ?1 AND revoked = 0", params![id])?;
        audit(&db, "revoke", &id[..12.min(id.len())])?;
        Ok(n > 0)
    }

    pub fn revoke_others(&self, keep: &str) -> Result<usize> {
        let db = self.db.lock().unwrap();
        Ok(db.execute("UPDATE sessions SET revoked = 1 WHERE id != ?1 AND revoked = 0", params![keep])?)
    }

    pub fn sessions(&self, current: &str) -> Result<Vec<SessionInfo>> {
        let t = now() as i64;
        let db = self.db.lock().unwrap();
        let mut q = db.prepare("SELECT id, created, last_seen, expires, user_agent, address FROM sessions WHERE revoked = 0 AND expires > ?1 ORDER BY last_seen DESC")?;
        let rows = q.query_map(params![t], |r| {
            let id: String = r.get(0)?;
            Ok(SessionInfo {
                current: id == current,
                id,
                created: r.get::<_, i64>(1)? as u64,
                last_seen: r.get::<_, i64>(2)? as u64,
                expires: r.get::<_, i64>(3)? as u64,
                user_agent: r.get(4)?,
                address: r.get(5)?,
            })
        })?;
        Ok(rows.filter_map(Result::ok).filter(|s| (now().saturating_sub(s.last_seen)) <= self.idle).collect())
    }

    /// Changes the password after checking the current one; every other session is revoked.
    pub fn change_password(&self, session_id: &str, current: &str, new: &str) -> Result<bool> {
        let hash: String = self.db.lock().unwrap().query_row("SELECT hash FROM owner WHERE id = 1", [], |r| r.get(0))?;
        if !verify_password(current, &hash) {
            return Ok(false);
        }
        let new_hash = hash_password(new)?;
        let db = self.db.lock().unwrap();
        db.execute("UPDATE owner SET hash = ?1 WHERE id = 1", params![new_hash])?;
        db.execute("UPDATE sessions SET revoked = 1 WHERE id != ?1", params![session_id])?;
        audit(&db, "password_changed", "")?;
        Ok(true)
    }

    pub fn audit_tail(&self, n: usize) -> Result<Vec<(u64, String, String)>> {
        let db = self.db.lock().unwrap();
        let mut q = db.prepare("SELECT ts, event, detail FROM audit ORDER BY rowid DESC LIMIT ?1")?;
        let rows = q.query_map(params![n as i64], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?, r.get(2)?)))?;
        Ok(rows.filter_map(Result::ok).collect())
    }
}

/// A consistent copy of gateway.db while the gateway runs (SQLite's online backup), written
/// owner-only. Restore = stop the gateway, put the copy in place as gateway.db, start it.
pub fn backup(data_dir: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        bail!("{} exists; choose a new file", to.display());
    }
    let src = Connection::open_with_flags(data_dir.join("gateway.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    write_private(to, b"")?;
    let mut dst = Connection::open(to)?;
    let b = rusqlite::backup::Backup::new(&src, &mut dst)?;
    b.run_to_completion(256, std::time::Duration::from_millis(10), None)?;
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if v > SCHEMA_VERSION {
        bail!("gateway.db is from a newer gateway (schema {v}); refusing to change it");
    }
    if v < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE owner (id INTEGER PRIMARY KEY CHECK (id = 1), username TEXT NOT NULL, hash TEXT NOT NULL, created INTEGER NOT NULL);
             CREATE TABLE sessions (id TEXT PRIMARY KEY, csrf TEXT NOT NULL, created INTEGER NOT NULL, last_seen INTEGER NOT NULL,
                                    expires INTEGER NOT NULL, user_agent TEXT NOT NULL, address TEXT NOT NULL, revoked INTEGER NOT NULL);
             CREATE TABLE audit (ts INTEGER NOT NULL, event TEXT NOT NULL, detail TEXT NOT NULL);
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    Ok(())
}

fn audit(db: &Connection, event: &str, detail: &str) -> Result<()> {
    db.execute("INSERT INTO audit (ts, event, detail) VALUES (?1, ?2, ?3)", params![now() as i64, event, detail])?;
    Ok(())
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rea-gw-auth-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn setup_needs_the_local_token_and_happens_once() {
        let d = temp("setup");
        let a = Auth::open(&d, 3600, 600).unwrap();
        let path = a.ensure_setup_token().unwrap().unwrap();
        let token = std::fs::read_to_string(&path).unwrap();
        assert!(a.setup("wrong", "owner", "correct horse battery").is_err());
        a.setup(token.trim(), "owner", "correct horse battery").unwrap();
        assert!(!path.exists(), "the token is single-use");
        assert!(a.setup(token.trim(), "intruder", "another long password").is_err());
        assert!(!a.needs_setup().unwrap());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn sessions_expire_revoke_and_store_no_token() {
        let d = temp("sessions");
        let a = Auth::open(&d, 3600, 600).unwrap();
        let t = std::fs::read_to_string(a.ensure_setup_token().unwrap().unwrap()).unwrap();
        a.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(a.login("owner", "wrong password!!", ip, "ua").unwrap().is_none());
        assert!(a.login("nobody", "correct horse battery", ip, "ua").unwrap().is_none());
        let (token, s) = a.login("owner", "correct horse battery", ip, "ua").unwrap().unwrap();
        assert_eq!(a.session(&token).unwrap().unwrap().id, s.id);
        // The database holds a digest, never the cookie value.
        let stored: i64 = a.db.lock().unwrap().query_row("SELECT COUNT(*) FROM sessions WHERE id = ?1", params![token], |r| r.get(0)).unwrap();
        assert_eq!(stored, 0);
        assert!(a.revoke(&s.id).unwrap());
        assert!(a.session(&token).unwrap().is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn backup_is_a_working_copy() {
        let d = temp("backup");
        let a = Auth::open(&d, 3600, 600).unwrap();
        let t = std::fs::read_to_string(a.ensure_setup_token().unwrap().unwrap()).unwrap();
        a.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let copy = d.join("copy.db");
        backup(&d, &copy).unwrap();
        assert!(backup(&d, &copy).is_err(), "never overwrites");
        let restored = d.join("restored");
        std::fs::create_dir_all(&restored).unwrap();
        std::fs::copy(&copy, restored.join("gateway.db")).unwrap();
        let b = Auth::open(&restored, 3600, 600).unwrap();
        assert!(!b.needs_setup().unwrap());
        assert!(b.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "x").unwrap().is_some());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn repeated_failures_are_rate_limited() {
        let d = temp("rate");
        let a = Auth::open(&d, 3600, 600).unwrap();
        let ip: IpAddr = "10.0.0.9".parse().unwrap();
        for _ in 0..PER_IP_FAILURES {
            assert!(!a.rate_limited(ip));
            let _ = a.login("x", "y", ip, "ua");
        }
        assert!(a.rate_limited(ip));
        assert!(!a.rate_limited("10.0.0.10".parse().unwrap()));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn password_change_checks_the_old_one_and_ends_other_sessions() {
        let d = temp("pw");
        let a = Auth::open(&d, 3600, 600).unwrap();
        let t = std::fs::read_to_string(a.ensure_setup_token().unwrap().unwrap()).unwrap();
        a.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let (t1, s1) = a.login("owner", "correct horse battery", ip, "one").unwrap().unwrap();
        let (t2, _) = a.login("owner", "correct horse battery", ip, "two").unwrap().unwrap();
        assert!(!a.change_password(&s1.id, "not it at all", "a brand new passphrase").unwrap());
        assert!(a.change_password(&s1.id, "correct horse battery", "a brand new passphrase").unwrap());
        assert!(a.session(&t1).unwrap().is_some());
        assert!(a.session(&t2).unwrap().is_none());
        assert!(a.login("owner", "a brand new passphrase", ip, "x").unwrap().is_some());
        let _ = std::fs::remove_dir_all(d);
    }
}
