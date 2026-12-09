//! The Hub's Ed25519 identity (M08, contract pairing_flow step 0): a 32-byte seed in
//! `<data>/hub.key`, mode 0600, created once. Connectors pin its public key at pairing and check
//! the Hub's signed challenge and welcome against it on every connect.
//!
//! The seed never leaves this file and this process: no API returns it, the export excludes it,
//! and it is never logged. It is part of backups of the data folder (treat those as sensitive).

use anyhow::{Context, Result, bail};
use rea_protocol::auth::KeyPair;
use rea_protocol::ids;
use std::path::{Path, PathBuf};

pub const FILE: &str = "hub.key";
const SEED_LEN: usize = 32;

pub struct HubKey {
    key: KeyPair,
    pub path: PathBuf,
    /// b64u of the public key (the wire form).
    pub public_b64u: String,
    /// fpr(pubkey): what the Hub page and the connector's probe show.
    pub fingerprint: String,
}

impl std::fmt::Debug for HubKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HubKey({})", self.fingerprint)
    }
}

impl HubKey {
    fn from_seed(seed: &[u8; SEED_LEN], path: PathBuf) -> HubKey {
        let key = KeyPair::from_seed(seed);
        HubKey { public_b64u: key.public_b64u(), fingerprint: key.fingerprint(), key, path }
    }

    /// Loads `<data_dir>/hub.key`; a missing key is an error (an existing Hub never re-keys).
    pub fn load(data_dir: &Path) -> Result<HubKey> {
        let path = data_dir.join(FILE);
        if std::fs::symlink_metadata(&path).is_err() {
            bail!("{} is missing: restore it from the backup of the data folder (paired devices trust only that key)", path.display());
        }
        Ok(HubKey::load_or_create(data_dir)?.0)
    }

    /// Loads `<data_dir>/hub.key`, or creates it (0600, never overwriting) when absent.
    /// Returns the key and whether it was created now.
    pub fn load_or_create(data_dir: &Path) -> Result<(HubKey, bool)> {
        let path = data_dir.join(FILE);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                if !meta.file_type().is_file() {
                    bail!("{} is not a regular file", path.display());
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if meta.permissions().mode() & 0o077 != 0 {
                        // Someone loosened it: tighten it back before reading.
                        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).context("make hub.key private")?;
                        tracing::warn!("{} was readable by others; it is 0600 again", path.display());
                    }
                }
                let bytes = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
                let seed: [u8; SEED_LEN] = bytes.as_slice().try_into().map_err(|_| anyhow::anyhow!("{} is not a 32-byte Ed25519 seed ({} bytes)", path.display(), bytes.len()))?;
                Ok((HubKey::from_seed(&seed, path), false))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let (_, seed) = KeyPair::generate();
                write_new_private(&path, &seed).with_context(|| format!("create {}", path.display()))?;
                Ok((HubKey::from_seed(&seed, path), true))
            }
            Err(e) => Err(e).with_context(|| format!("stat {}", path.display())),
        }
    }

    pub fn public_bytes(&self) -> [u8; 32] {
        self.key.public_bytes()
    }

    /// The signing key, for the crate's typed handshake helpers (challenge, welcome, revoked,
    /// pairing answers). The seed itself is never exposed.
    pub fn pair(&self) -> &KeyPair {
        &self.key
    }

    /// b64u Ed25519 signature of a signed string (challenge, welcome).
    pub fn sign(&self, message: &str) -> String {
        self.key.sign(message)
    }

    /// Whether `pubkey` (raw bytes, as stored in the `hub` row) is this key.
    pub fn matches(&self, pubkey: &[u8]) -> bool {
        pubkey == self.public_bytes()
    }
}

/// The Hub's identity and owner settings as the running process uses them (the `hub` row is the
/// durable copy; settings changes write both).
pub struct Hub {
    pub id: String,
    pub key: HubKey,
    name: std::sync::RwLock<String>,
    connectors_enabled: std::sync::atomic::AtomicBool,
    /// M10: the owner's "phones and tablets" toggle (`hub.mobile_enabled`).
    mobile_enabled: std::sync::atomic::AtomicBool,
}

impl Hub {
    pub fn new(id: String, name: String, connectors_enabled: bool, key: HubKey) -> Hub {
        Hub { id, key, name: std::sync::RwLock::new(name), connectors_enabled: std::sync::atomic::AtomicBool::new(connectors_enabled), mobile_enabled: std::sync::atomic::AtomicBool::new(false) }
    }

    pub fn name(&self) -> String {
        self.name.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn set_name(&self, name: &str) {
        *self.name.write().unwrap_or_else(|p| p.into_inner()) = name.to_owned();
    }

    /// The owner toggle (the environment flag is separate: both must be on).
    pub fn connectors_enabled(&self) -> bool {
        self.connectors_enabled.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn set_connectors_enabled(&self, on: bool) {
        self.connectors_enabled.store(on, std::sync::atomic::Ordering::SeqCst)
    }

    /// M10: the owner toggle for phones and tablets (`REA_HUB_MOBILE` is separate: both must be on).
    pub fn mobile_enabled(&self) -> bool {
        self.mobile_enabled.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn set_mobile_enabled(&self, on: bool) {
        self.mobile_enabled.store(on, std::sync::atomic::Ordering::SeqCst)
    }
}

/// fpr() of a stored raw public key.
pub fn fingerprint_of(pubkey: &[u8]) -> String {
    ids::fingerprint(pubkey)
}

/// Creates `path` with mode 0600 and writes `bytes`; refuses to replace an existing file.
pub fn write_new_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rea-gw-hubkey-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_key_is_created_once_private_and_stable() {
        let d = temp("create");
        let (a, created) = HubKey::load_or_create(&d).unwrap();
        assert!(created);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(std::fs::read(d.join(FILE)).unwrap().len(), 32);
        let (b, created) = HubKey::load_or_create(&d).unwrap();
        assert!(!created);
        assert_eq!(a.public_b64u, b.public_b64u);
        assert!(rea_protocol::ids::is_fingerprint(&a.fingerprint));
        assert_eq!(fingerprint_of(&a.public_bytes()), a.fingerprint);
        // Signatures verify with the published key (what connectors pin).
        let msg = rea_protocol::auth::challenge("hb_x", "n", 1);
        assert!(rea_protocol::auth::verify(&a.public_b64u, &msg, &b.sign(&msg)).is_ok());
        assert_eq!(format!("{a:?}"), format!("HubKey({})", a.fingerprint), "Debug shows the fingerprint only");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_loosened_key_is_made_private_and_a_bad_one_refused() {
        let d = temp("perm");
        let _ = HubKey::load_or_create(&d).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(d.join(FILE), std::fs::Permissions::from_mode(0o644)).unwrap();
            let _ = HubKey::load_or_create(&d).unwrap();
            assert_eq!(std::fs::metadata(d.join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_file(d.join(FILE)).unwrap();
        write_new_private(&d.join(FILE), b"short").unwrap();
        assert!(HubKey::load_or_create(&d).is_err(), "a truncated seed is refused, never replaced");
        assert_eq!(std::fs::read(d.join(FILE)).unwrap(), b"short");
        let _ = std::fs::remove_dir_all(d);
    }
}
