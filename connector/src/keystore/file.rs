//! The opt-in file key store: `connector/device.key`, mode 0600, `{v:1, hub_id, home_tag,
//! slots:{<slot>: b64u}}`. Weaker than the OS store (any process of the user can read it, and
//! backups copy it); the desktop shows a badge when it is in use. Only `--key-store file` selects
//! it.

use super::{Secret, Slot};
use crate::paths;
use anyhow::{Result, bail};
use rea_protocol::ids;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileStore {
    v: u32,
    hub_id: String,
    home_tag: String,
    slots: BTreeMap<String, String>,
}

impl Drop for FileStore {
    fn drop(&mut self) {
        for v in self.slots.values_mut() {
            v.zeroize();
        }
    }
}

fn load(path: &Path, hub_id: &str, home_tag: &str) -> Result<FileStore> {
    match paths::read_json::<FileStore>(path, 64 * 1024)? {
        None => Ok(FileStore { v: 1, hub_id: hub_id.into(), home_tag: home_tag.into(), slots: BTreeMap::new() }),
        // Another Hub or home: its items are not ours (and are never returned).
        Some(s) if s.hub_id != hub_id || s.home_tag != home_tag => Ok(FileStore { v: 1, hub_id: hub_id.into(), home_tag: home_tag.into(), slots: BTreeMap::new() }),
        Some(s) => Ok(s),
    }
}

fn save(path: &Path, s: &FileStore) -> Result<()> {
    let text = Zeroizing::new(serde_json::to_vec(s)?);
    paths::write_atomic(path, &text)
}

pub fn put(path: &Path, hub_id: &str, home_tag: &str, slot: Slot, secret: &[u8]) -> Result<()> {
    if secret.len() > 4096 {
        bail!("secret too large");
    }
    let mut s = load(path, hub_id, home_tag)?;
    s.slots.insert(slot.name().into(), ids::b64u_encode(secret));
    save(path, &s)
}

pub fn get(path: &Path, hub_id: &str, home_tag: &str, slot: Slot) -> Result<Option<Secret>> {
    let s = load(path, hub_id, home_tag)?;
    Ok(s.slots.get(slot.name()).and_then(|v| ids::b64u_decode(v)).map(Zeroizing::new))
}

pub fn delete(path: &Path, hub_id: &str, home_tag: &str, slot: Slot) -> Result<()> {
    let mut s = load(path, hub_id, home_tag)?;
    if s.slots.remove(slot.name()).is_none() {
        return Ok(());
    }
    if s.slots.is_empty() { paths::remove(path) } else { save(path, &s) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keystore::Keys;
    use rea_protocol::wire_connector::KeyStore;

    #[tokio::test]
    async fn file_slots_round_trip_and_stay_per_home() {
        let home = paths::Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-ks-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        let hub = ids::encode_id(ids::IdKind::Hub, [1; 16]);
        let k = Keys::new(KeyStore::File, &hub, &home);
        assert!(k.get(Slot::Current).await.unwrap().is_none());
        k.put(Slot::Pending, &[7; 32]).await.unwrap();
        k.promote(Slot::Pending, Slot::Current).await.unwrap();
        assert!(k.get(Slot::Pending).await.unwrap().is_none());
        assert_eq!(k.get(Slot::Current).await.unwrap().unwrap().as_slice(), &[7; 32]);
        assert!(k.key(Slot::Current).await.unwrap().is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(home.device_key()).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Another Hub id sees nothing.
        let other = Keys::new(KeyStore::File, &ids::encode_id(ids::IdKind::Hub, [2; 16]), &home);
        assert!(other.get(Slot::Current).await.unwrap().is_none());
        k.delete_all().await.unwrap();
        assert!(!home.device_key().exists());
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }
}
