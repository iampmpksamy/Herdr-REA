//! Paired devices (M08, contract pairing_flow steps 4, 8-10; data_model `devices`): listing,
//! rename, revoke and self-revoke, device-signature checks with the previous key during a
//! rotation, and rotation storage (`prev_pubkey`, `prev_valid_until`).
//!
//! The database holds public keys only. A device credential is an Ed25519 signature; it is
//! accepted only on the connector link and the device-signed pairing/self-revoke routes, never
//! on a client API (api.rs `session` refuses `Authorization` and `x-rea-device*` headers).
//! Times are Unix ms.

use crate::db::{self, Audit, Db};
use anyhow::Result;
use axum::http::StatusCode;
use rea_protocol::wire_connector::DeviceRotate;
use rea_protocol::wire_sync::Device;
use rea_protocol::{auth, ids, limits, sanitize};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// What other parts of the Hub (the sync bus, the connector links) learn from pairing and devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// A window opened or closed, or a request arrived or changed state.
    Pairing,
    /// A device row changed (name, rotation, approval).
    Device(String),
    /// A device was revoked: its live link must get `{t:'revoked'}` and close 4403.
    Revoked(String),
    /// A machine row changed because of pairing or a device (created or re-linked by an
    /// approval, `revoked` with its device): for the sync bus's `machines` topic.
    Machine(String),
    /// The Hub row changed (name, connectors toggle).
    Hub,
}

#[derive(Clone, Debug)]
pub struct DeviceRow {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub app_version: String,
    pub connector_version: String,
    pub pubkey: Vec<u8>,
    pub pubkey_fpr: String,
    pub prev_pubkey: Option<Vec<u8>>,
    pub prev_valid_until: Option<u64>,
    pub key_store: String,
    pub scopes: String,
    pub created: u64,
    pub approved: u64,
    pub key_rotated: Option<u64>,
    pub expires: u64,
    pub last_seen: Option<u64>,
    pub last_ip: String,
    pub revoked: Option<u64>,
    pub revoked_reason: Option<String>,
    pub rev: u64,
}

const COLUMNS: &str = "id, kind, name, os, arch, app_version, connector_version, pubkey, pubkey_fpr, prev_pubkey, prev_valid_until, key_store, scopes, created, approved, key_rotated, expires, last_seen, last_ip, revoked, revoked_reason, rev";

fn opt_u64(r: &Row<'_>, i: usize) -> rusqlite::Result<Option<u64>> {
    Ok(r.get::<_, Option<i64>>(i)?.map(|v| v.max(0) as u64))
}

impl DeviceRow {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<DeviceRow> {
        Ok(DeviceRow {
            id: r.get(0)?,
            kind: r.get(1)?,
            name: r.get(2)?,
            os: r.get(3)?,
            arch: r.get(4)?,
            app_version: r.get(5)?,
            connector_version: r.get(6)?,
            pubkey: r.get(7)?,
            pubkey_fpr: r.get(8)?,
            prev_pubkey: r.get(9)?,
            prev_valid_until: opt_u64(r, 10)?,
            key_store: r.get(11)?,
            scopes: r.get(12)?,
            created: r.get::<_, i64>(13)?.max(0) as u64,
            approved: r.get::<_, i64>(14)?.max(0) as u64,
            key_rotated: opt_u64(r, 15)?,
            expires: r.get::<_, i64>(16)?.max(0) as u64,
            last_seen: opt_u64(r, 17)?,
            last_ip: r.get(18)?,
            revoked: opt_u64(r, 19)?,
            revoked_reason: r.get(20)?,
            rev: r.get::<_, i64>(21)?.max(0) as u64,
        })
    }

    pub fn view(&self, machine_id: Option<String>, online: bool) -> Device {
        Device {
            device_id: self.id.clone(),
            kind: self.kind.clone(),
            name: self.name.clone(),
            os: self.os.clone(),
            arch: self.arch.clone(),
            app_version: self.app_version.clone(),
            connector_version: self.connector_version.clone(),
            key_store: self.key_store.clone(),
            pubkey_fpr: self.pubkey_fpr.clone(),
            scopes: serde_json::from_str(&self.scopes).unwrap_or_default(),
            created: self.created,
            approved: self.approved,
            last_seen: self.last_seen,
            last_ip: self.last_ip.clone(),
            online: online && self.revoked.is_none(),
            expires: self.expires,
            key_rotated: self.key_rotated,
            revoked: self.revoked,
            revoked_reason: self.revoked_reason.clone(),
            machine_id,
            rev: self.rev,
            form: None,
            model: None,
        }
    }
}

pub fn get(db: &Connection, id: &str) -> Result<Option<DeviceRow>> {
    Ok(db.query_row(&format!("SELECT {COLUMNS} FROM devices WHERE id = ?1"), params![id], DeviceRow::from_row).optional()?)
}

pub fn machine_of(db: &Connection, device_id: &str) -> Result<Option<String>> {
    Ok(db.query_row("SELECT id FROM machines WHERE owner_device = ?1 AND deleted IS NULL ORDER BY created LIMIT 1", params![device_id], |r| r.get(0)).optional()?)
}

/// Why a device request or check failed; each maps to one HTTP answer (and, on the connector
/// link, to one close code: Revoked → 4403, the others → 4401).
#[derive(Debug)]
pub enum DeviceError {
    NotFound,
    Revoked,
    Expired,
    BadSignature,
    Stale,
    Invalid(String),
    KeyInUse,
    /// `base_rev` is not the current rev: the current record.
    RevMismatch(Box<Device>),
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for DeviceError {
    fn from(e: anyhow::Error) -> Self {
        DeviceError::Internal(e)
    }
}

impl From<rusqlite::Error> for DeviceError {
    fn from(e: rusqlite::Error) -> Self {
        DeviceError::Internal(e.into())
    }
}

impl DeviceError {
    pub fn status(&self) -> StatusCode {
        match self {
            DeviceError::NotFound => StatusCode::NOT_FOUND,
            DeviceError::Revoked => StatusCode::FORBIDDEN,
            DeviceError::Expired | DeviceError::BadSignature | DeviceError::Stale => StatusCode::UNAUTHORIZED,
            DeviceError::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            DeviceError::KeyInUse | DeviceError::RevMismatch(_) => StatusCode::CONFLICT,
            DeviceError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            DeviceError::NotFound => "not_found",
            DeviceError::Revoked => "revoked",
            DeviceError::Expired => "credential_expired",
            DeviceError::BadSignature => "bad_signature",
            DeviceError::Stale => "stale_timestamp",
            DeviceError::Invalid(_) => "invalid",
            DeviceError::KeyInUse => "key_in_use",
            DeviceError::RevMismatch(_) => "rev_mismatch",
            DeviceError::Internal(_) => "internal",
        }
    }

    /// The rea-connector.v1 close code for an authentication failure.
    pub fn close_code(&self) -> u16 {
        match self {
            DeviceError::Revoked => rea_protocol::wire_connector::close::REVOKED,
            _ => rea_protocol::wire_connector::close::AUTH,
        }
    }
}

/// Which stored key verified a signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyUsed {
    Current,
    /// The key before a rotation, accepted until `prev_valid_until`.
    Previous,
}

/// Verifies a b64u signature of `message` by the device's current key, or its previous key
/// while that is still valid. Revocation and expiry are the caller's choice ([`check_live`]).
pub fn check_signature(d: &DeviceRow, message: &str, sig: &str, now: u64) -> Result<KeyUsed, DeviceError> {
    if auth::verify(&ids::b64u_encode(&d.pubkey), message, sig).is_ok() {
        return Ok(KeyUsed::Current);
    }
    if let (Some(prev), Some(until)) = (&d.prev_pubkey, d.prev_valid_until)
        && now < until
        && auth::verify(&ids::b64u_encode(prev), message, sig).is_ok()
    {
        return Ok(KeyUsed::Previous);
    }
    Err(DeviceError::BadSignature)
}

/// A device may authenticate: not revoked (4403), not expired (4401 credential_expired).
pub fn check_live(d: &DeviceRow, now: u64) -> Result<(), DeviceError> {
    if d.revoked.is_some() {
        return Err(DeviceError::Revoked);
    }
    if now >= d.expires {
        return Err(DeviceError::Expired);
    }
    Ok(())
}

pub struct Devices {
    db: Arc<Db>,
    /// Device ids with a live, authenticated connector link (set by the link actor, S7).
    pub online: Mutex<HashSet<String>>,
    pub notices: broadcast::Sender<Notice>,
}

impl Devices {
    pub fn new(db: Arc<Db>, notices: broadcast::Sender<Notice>) -> Devices {
        Devices { db, online: Mutex::new(HashSet::new()), notices }
    }

    fn notify(&self, n: Notice) {
        let _ = self.notices.send(n);
    }

    fn is_online(&self, id: &str) -> bool {
        self.online.lock().unwrap_or_else(|p| p.into_inner()).contains(id)
    }

    pub fn get(&self, id: &str) -> Result<Option<DeviceRow>> {
        get(&self.db.lock(), id)
    }

    pub fn view(&self, id: &str) -> Result<Option<Device>> {
        let db = self.db.lock();
        let Some(d) = get(&db, id)? else { return Ok(None) };
        let m = machine_of(&db, id)?;
        Ok(Some(d.view(m, self.is_online(id))))
    }

    pub fn list(&self) -> Result<Vec<Device>> {
        let db = self.db.lock();
        let rows: Vec<DeviceRow> = db.prepare(&format!("SELECT {COLUMNS} FROM devices ORDER BY created"))?.query_map([], DeviceRow::from_row)?.collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(|d| Ok(d.view(machine_of(&db, &d.id)?, self.is_online(&d.id)))).collect()
    }

    /// Owner rename (`PATCH /api/v2/devices/{id}`), compare-and-set on `rev`.
    pub fn rename(&self, id: &str, name: &str, base_rev: u64, ip: &str) -> Result<Device, DeviceError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > limits::DEVICE_NAME_MAX_CHARS || sanitize::has_controls(name) {
            return Err(DeviceError::Invalid("a device name is 1 to 64 printable characters".into()));
        }
        let db = self.db.lock();
        let d = get(&db, id)?.ok_or(DeviceError::NotFound)?;
        if d.rev != base_rev {
            let m = machine_of(&db, id)?;
            return Err(DeviceError::RevMismatch(Box::new(d.view(m, self.is_online(id)))));
        }
        db.execute("UPDATE devices SET name = ?1, rev = rev + 1 WHERE id = ?2 AND rev = ?3", params![name, id, base_rev as i64])?;
        db::audit(&db, &Audit { event: "device_renamed", detail: id, actor: "owner", machine_id: None, ip })?;
        let d = get(&db, id)?.ok_or(DeviceError::NotFound)?;
        let m = machine_of(&db, id)?;
        drop(db);
        self.notify(Notice::Device(id.to_owned()));
        Ok(d.view(m, self.is_online(id)))
    }

    /// Revokes a device (owner, or the device itself): `revoked`, `revoked_reason`, its machine
    /// becomes `revoked`, an audit row, and a [`Notice::Revoked`] for the live link. Returns
    /// false when it was already revoked (nothing changes; idempotent).
    pub fn revoke(&self, id: &str, reason: &str, actor: &str, ip: &str, now: u64) -> Result<bool, DeviceError> {
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        let d = get(&tx, id)?.ok_or(DeviceError::NotFound)?;
        if d.revoked.is_some() {
            return Ok(false);
        }
        tx.execute("UPDATE devices SET revoked = ?1, revoked_reason = ?2, rev = rev + 1 WHERE id = ?3", params![now as i64, reason, id])?;
        let machine = machine_of(&tx, id)?;
        tx.execute("UPDATE machines SET state = 'revoked', state_since = ?1, rev = rev + 1 WHERE owner_device = ?2 AND deleted IS NULL", params![now as i64, id])?;
        db::audit(&tx, &Audit { event: "device_revoked", detail: &format!("{id} {reason}"), actor, machine_id: machine.as_deref(), ip })?;
        tx.commit()?;
        drop(db);
        self.online.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
        self.notify(Notice::Revoked(id.to_owned()));
        if let Some(m) = machine {
            self.notify(Notice::Machine(m));
        }
        Ok(true)
    }

    /// `POST /api/v2/device/self/revoke` (`herdr-rea-connector forget`): signed by the device's
    /// key (or its previous key during a rotation). An expired device may still revoke itself.
    pub fn self_revoke(&self, hub_id: &str, device_id: &str, ts: u64, sig: &str, ip: &str, now: u64) -> Result<bool, DeviceError> {
        if !ids::is_id(ids::IdKind::Device, device_id) {
            return Err(DeviceError::Invalid("not a device id".into()));
        }
        auth::check_ts(ts, now, limits::AUTH_SKEW_MS).map_err(|_| DeviceError::Stale)?;
        let d = self.get(device_id)?.ok_or(DeviceError::NotFound)?;
        check_signature(&d, &auth::self_revoke(hub_id, device_id, ts), sig, now)?;
        self.revoke(device_id, "self", &format!("device:{device_id}"), ip, now)
    }

    /// Step 1 of a rotation (`{t:'device.rotate', new_pubkey, ts, sig_old, sig_new}` on the link):
    /// both signatures over `auth::rotate(hub_id, device_id, new_pubkey, ts)`. Stores
    /// pubkey = new, prev_pubkey = old until now + 24 h, expires = now + 90 days. A repeat of the
    /// same rotation (the ack was lost) succeeds without changing anything again.
    pub fn rotate(&self, hub_id: &str, device_id: &str, rot: &DeviceRotate, now: u64) -> Result<(), DeviceError> {
        let DeviceRotate { new_pubkey, ts, sig_old, sig_new } = rot;
        let (new_pubkey, ts, sig_old, sig_new) = (new_pubkey.as_str(), *ts, sig_old.as_str(), sig_new.as_str());
        let new_raw: [u8; 32] = ids::b64u_decode_len(new_pubkey).ok_or_else(|| DeviceError::Invalid("new_pubkey must be b64u of 32 bytes".into()))?;
        auth::check_ts(ts, now, limits::AUTH_SKEW_MS).map_err(|_| DeviceError::Stale)?;
        let msg = auth::rotate(hub_id, device_id, new_pubkey, ts);
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        let d = get(&tx, device_id)?.ok_or(DeviceError::NotFound)?;
        check_live(&d, now)?;
        auth::verify(new_pubkey, &msg, sig_new).map_err(|_| DeviceError::BadSignature)?;
        if d.pubkey == new_raw {
            // Already rotated to this key: sig_old must be the previous key's, still valid.
            match (&d.prev_pubkey, d.prev_valid_until) {
                (Some(prev), Some(until)) if now < until && auth::verify(&ids::b64u_encode(prev), &msg, sig_old).is_ok() => return Ok(()),
                _ => return Err(DeviceError::BadSignature),
            }
        }
        auth::verify(&ids::b64u_encode(&d.pubkey), &msg, sig_old).map_err(|_| DeviceError::BadSignature)?;
        let taken: i64 = tx.query_row("SELECT COUNT(*) FROM devices WHERE pubkey = ?1 OR prev_pubkey = ?1", params![new_raw.to_vec()], |r| r.get(0))?;
        if taken > 0 {
            return Err(DeviceError::KeyInUse);
        }
        tx.execute(
            "UPDATE devices SET prev_pubkey = pubkey, prev_valid_until = ?1, pubkey = ?2, pubkey_fpr = ?3, key_rotated = ?4, expires = ?5, rev = rev + 1 WHERE id = ?6",
            params![(now + limits::PREV_KEY_VALID_MS) as i64, new_raw.to_vec(), ids::fingerprint(&new_raw), now as i64, (now + limits::CREDENTIAL_LIFETIME_MS) as i64, device_id],
        )?;
        let machine = machine_of(&tx, device_id)?;
        db::audit(&tx, &Audit { event: "device_rotated", detail: device_id, actor: &format!("device:{device_id}"), machine_id: machine.as_deref(), ip: "" })?;
        tx.commit()?;
        drop(db);
        self.notify(Notice::Device(device_id.to_owned()));
        Ok(())
    }

    /// Step 2 (`{t:'rotate.done'}`, sent on a link authenticated with the new key): the previous
    /// key stops working at once.
    pub fn rotate_done(&self, device_id: &str) -> Result<(), DeviceError> {
        let db = self.db.lock();
        let n = db.execute("UPDATE devices SET prev_pubkey = NULL, prev_valid_until = NULL, rev = rev + 1 WHERE id = ?1 AND prev_pubkey IS NOT NULL", params![device_id])?;
        drop(db);
        if n > 0 {
            self.notify(Notice::Device(device_id.to_owned()));
        }
        Ok(())
    }

    /// For the connector link (S7): a signature by a live device, with its row and which key
    /// verified it.
    pub fn verify(&self, device_id: &str, message: &str, sig: &str, now: u64) -> Result<(DeviceRow, KeyUsed), DeviceError> {
        let d = self.get(device_id)?.ok_or(DeviceError::NotFound)?;
        check_live(&d, now)?;
        let used = check_signature(&d, message, sig, now)?;
        Ok((d, used))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rea_protocol::auth::KeyPair;

    pub(crate) fn insert_device(db: &Connection, id: &str, key: &KeyPair, now: u64) {
        db.execute(
            "INSERT INTO devices (id, kind, name, os, arch, app_version, connector_version, pubkey, pubkey_fpr, key_store, created, approved, approved_by_session, expires)
             VALUES (?1, 'desktop', 'PC', 'linux', 'x86_64', '0.8.0', '0.8.0', ?2, ?3, 'secret-service', ?4, ?4, 'sess', ?5)",
            params![id, key.public_bytes().to_vec(), key.fingerprint(), now as i64, (now + limits::CREDENTIAL_LIFETIME_MS) as i64],
        )
        .unwrap();
        db.execute(
            "INSERT INTO machines (id, display_name, role, route, owner_device, core_id, created, state) VALUES (?1, 'PC', 'desktop', 'connector', ?2, ?3, ?4, 'offline')",
            params![ids::encode_id(ids::IdKind::Machine, [9; 16]), id, "0123456789abcdef0123456789abcdef", now as i64],
        )
        .unwrap();
    }

    fn setup(name: &str) -> (std::path::PathBuf, Devices, String, KeyPair, broadcast::Receiver<Notice>) {
        let d = crate::db::tests::temp(&format!("dev-{name}"));
        let o = crate::db::open(&d, None).unwrap();
        let (tx, rx) = broadcast::channel(16);
        let devs = Devices::new(o.db.clone(), tx);
        let (key, _) = KeyPair::generate();
        let id = ids::encode_id(ids::IdKind::Device, [1; 16]);
        insert_device(&o.db.lock(), &id, &key, 1_000_000);
        (d, devs, id, key, rx)
    }

    const HUB: &str = "hb_00000000000000000000000001";

    fn rot(new_pubkey: &str, ts: u64, sig_old: &str, sig_new: &str) -> DeviceRotate {
        DeviceRotate { new_pubkey: new_pubkey.into(), ts, sig_old: sig_old.into(), sig_new: sig_new.into() }
    }

    #[test]
    fn signature_checks_refuse_other_keys_tampering_revoked_and_expired() {
        let (d, devs, id, key, _) = setup("sig");
        let now = 1_000_000;
        let msg = auth::self_revoke(HUB, &id, now);
        let sig = key.sign(&msg);
        assert_eq!(devs.verify(&id, &msg, &sig, now).unwrap().1, KeyUsed::Current);
        let (other, _) = KeyPair::generate();
        assert!(matches!(devs.verify(&id, &msg, &other.sign(&msg), now), Err(DeviceError::BadSignature)), "another key");
        assert!(matches!(devs.verify(&id, &auth::self_revoke(HUB, &id, now + 1), &sig, now), Err(DeviceError::BadSignature)), "another message");
        assert!(matches!(devs.verify(&id, &auth::self_revoke("hb_00000000000000000000000002", &id, now), &sig, now), Err(DeviceError::BadSignature)), "another Hub");
        assert!(matches!(devs.verify(&id, &msg, "not-b64u!", now), Err(DeviceError::BadSignature)));
        assert!(matches!(devs.verify(&ids::encode_id(ids::IdKind::Device, [2; 16]), &msg, &sig, now), Err(DeviceError::NotFound)));
        let expired = now + limits::CREDENTIAL_LIFETIME_MS;
        let e = devs.verify(&id, &msg, &sig, expired).unwrap_err();
        assert!(matches!(e, DeviceError::Expired) && e.close_code() == 4401 && e.code() == "credential_expired");
        assert!(devs.revoke(&id, "owner", "owner", "127.0.0.1", now).unwrap());
        let e = devs.verify(&id, &msg, &sig, now).unwrap_err();
        assert!(matches!(e, DeviceError::Revoked) && e.close_code() == 4403);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn self_revoke_needs_a_fresh_device_signature_and_is_idempotent() {
        let (d, devs, id, key, mut rx) = setup("self");
        let now = 2_000_000;
        let (other, _) = KeyPair::generate();
        assert!(matches!(devs.self_revoke(HUB, &id, now, &other.sign(&auth::self_revoke(HUB, &id, now)), "1.2.3.4", now), Err(DeviceError::BadSignature)));
        let old = now - limits::AUTH_SKEW_MS - 1;
        assert!(matches!(devs.self_revoke(HUB, &id, old, &key.sign(&auth::self_revoke(HUB, &id, old)), "1.2.3.4", now), Err(DeviceError::Stale)));
        assert!(matches!(devs.self_revoke(HUB, "dv_x", now, "x", "1.2.3.4", now), Err(DeviceError::Invalid(_))));
        let sig = key.sign(&auth::self_revoke(HUB, &id, now));
        assert!(devs.self_revoke(HUB, &id, now, &sig, "1.2.3.4", now).unwrap());
        assert_eq!(rx.try_recv().unwrap(), Notice::Revoked(id.clone()));
        assert_eq!(rx.try_recv().unwrap(), Notice::Machine(ids::encode_id(ids::IdKind::Machine, [9; 16])), "the machines topic hears of it");
        assert!(!devs.self_revoke(HUB, &id, now, &sig, "1.2.3.4", now).unwrap(), "already revoked");
        let v = devs.view(&id).unwrap().unwrap();
        assert_eq!(v.revoked_reason.as_deref(), Some("self"));
        let db = devs.db.lock();
        let state: String = db.query_row("SELECT state FROM machines WHERE owner_device = ?1", params![id], |r| r.get(0)).unwrap();
        assert_eq!(state, "revoked");
        let (actor, ip): (String, String) = db.query_row("SELECT actor, ip FROM audit WHERE event = 'device_revoked'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((actor.as_str(), ip.as_str()), (format!("device:{id}").as_str(), "1.2.3.4"));
        drop(db);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn rotation_keeps_the_old_key_for_a_day_and_needs_both_signatures() {
        let (d, devs, id, old, _) = setup("rotate");
        let now = 3_000_000;
        let (new, _) = KeyPair::generate();
        let np = new.public_b64u();
        let msg = auth::rotate(HUB, &id, &np, now);
        assert!(matches!(devs.rotate(HUB, &id, &rot(&np, now, "", &new.sign(&msg)), now), Err(DeviceError::BadSignature)), "missing sig_old");
        assert!(matches!(devs.rotate(HUB, &id, &rot(&np, now, &old.sign(&msg), &old.sign(&msg)), now), Err(DeviceError::BadSignature)), "sig_new by the old key");
        let (third, _) = KeyPair::generate();
        assert!(matches!(devs.rotate(HUB, &id, &rot(&np, now, &third.sign(&msg), &new.sign(&msg)), now), Err(DeviceError::BadSignature)), "sig_old by a stranger");
        devs.rotate(HUB, &id, &rot(&np, now, &old.sign(&msg), &new.sign(&msg)), now).unwrap();
        // A repeat of the same rotation (lost ack) is accepted and changes nothing.
        let rev = devs.get(&id).unwrap().unwrap().rev;
        devs.rotate(HUB, &id, &rot(&np, now, &old.sign(&msg), &new.sign(&msg)), now).unwrap();
        assert_eq!(devs.get(&id).unwrap().unwrap().rev, rev);
        let row = devs.get(&id).unwrap().unwrap();
        assert_eq!(row.pubkey, new.public_bytes().to_vec());
        assert_eq!(row.expires, now + limits::CREDENTIAL_LIFETIME_MS);
        assert_eq!(row.pubkey_fpr, new.fingerprint());
        // Either key works until prev_valid_until; then only the new one.
        let probe = auth::self_revoke(HUB, &id, now);
        assert_eq!(devs.verify(&id, &probe, &new.sign(&probe), now).unwrap().1, KeyUsed::Current);
        assert_eq!(devs.verify(&id, &probe, &old.sign(&probe), now + 1).unwrap().1, KeyUsed::Previous);
        let later = now + limits::PREV_KEY_VALID_MS;
        assert!(matches!(devs.verify(&id, &probe, &old.sign(&probe), later), Err(DeviceError::BadSignature)));
        // rotate.done ends the old key at once.
        devs.rotate_done(&id).unwrap();
        assert!(matches!(devs.verify(&id, &probe, &old.sign(&probe), now + 1), Err(DeviceError::BadSignature)));
        // A key another device holds is refused.
        let other_id = ids::encode_id(ids::IdKind::Device, [3; 16]);
        let (k4, _) = KeyPair::generate();
        devs.db.lock()
            .execute(
                "INSERT INTO devices (id, kind, name, os, arch, app_version, connector_version, pubkey, pubkey_fpr, key_store, created, approved, approved_by_session, expires) VALUES (?1, 'desktop', 'B', 'linux', 'x', '1', '1', ?2, 'f', 'file', 1, 1, 's', ?3)",
                params![other_id, k4.public_bytes().to_vec(), (now * 10) as i64],
            )
            .unwrap();
        let m2 = auth::rotate(HUB, &id, &k4.public_b64u(), now);
        assert!(matches!(devs.rotate(HUB, &id, &rot(&k4.public_b64u(), now, &new.sign(&m2), &k4.sign(&m2)), now), Err(DeviceError::KeyInUse)));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn rename_is_compare_and_set_and_refuses_control_characters() {
        let (d, devs, id, _, _) = setup("rename");
        let v = devs.rename(&id, " Studio ", 1, "127.0.0.1").unwrap();
        assert_eq!((v.name.as_str(), v.rev), ("Studio", 2));
        assert!(matches!(devs.rename(&id, "Again", 1, "127.0.0.1"), Err(DeviceError::RevMismatch(cur)) if cur.rev == 2 && cur.name == "Studio"));
        assert!(matches!(devs.rename(&id, "a\u{202e}b", 2, "127.0.0.1"), Err(DeviceError::Invalid(_))));
        assert!(matches!(devs.rename(&id, "", 2, "127.0.0.1"), Err(DeviceError::Invalid(_))));
        assert_eq!(devs.list().unwrap().len(), 1);
        assert!(devs.list().unwrap()[0].machine_id.is_some());
        let _ = std::fs::remove_dir_all(d);
    }
}
