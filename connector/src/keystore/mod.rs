//! Where the device's secrets live: the OS store (Secret Service on Linux, Credential Manager on
//! Windows), or, only when the user chose `--key-store file`, a 0600 `device.key` file.
//!
//! Slots: `current` (the device key in use), `next` (a rotation in progress), `pending` (a key
//! whose pairing request waits for approval) and `cf-access` (a Cloudflare Access service token).
//! Items are keyed by Hub id and the home tag, so two app homes never share a key:
//! - Linux: a Secret Service item with attributes {application:'herdr-rea-connector', hub_id,
//!   home_tag, slot}, labelled 'OpTermix device key' (0.8.0 wrote 'Herdr REA device key'; only
//!   the attributes find an item, so 0.8.0 items keep working under their old label);
//! - Windows: the generic credential 'herdr-rea-connector/<hub_id>/<home_tag>/<slot>'.
//!
//! A seed is read into a zeroizing buffer and turned into a [`KeyPair`] at once. Nothing here is
//! ever logged or written to status.json.

pub mod file;
#[cfg(target_os = "linux")]
pub mod secret_service;
#[cfg(windows)]
pub mod credman;

use crate::paths::Home;
use anyhow::{Result, bail};
use rea_protocol::auth::KeyPair;
use rea_protocol::wire_connector::KeyStore;
use std::path::PathBuf;
use zeroize::Zeroizing;

pub type Secret = Zeroizing<Vec<u8>>;

/// The kept key-store ids (owner decision 2026-11-29, M09): renaming any of them would orphan
/// every 0.8.0 device's keys and force a re-pair. Pinned by `m09_keystore_ids_stay` (runs on
/// Linux, so a rename fails the Linux unit tests too).
/// Secret Service attribute `application` (Linux).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const SECRET_SERVICE_APPLICATION: &str = "herdr-rea-connector";
/// Credential Manager TargetName prefix and UserName (Windows).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const CREDMAN_PREFIX: &str = "herdr-rea-connector";
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const CREDMAN_USER_NAME: &str = "herdr-rea-connector";

/// The Credential Manager TargetName of a slot: `herdr-rea-connector/<hub_id>/<home_tag>/<slot>`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn credman_target(hub_id: &str, home_tag: &str, slot: Slot) -> String {
    format!("{CREDMAN_PREFIX}/{hub_id}/{home_tag}/{}", slot.name())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Current,
    Next,
    Pending,
    CfAccess,
}

impl Slot {
    pub const ALL: [Slot; 4] = [Slot::Current, Slot::Next, Slot::Pending, Slot::CfAccess];

    pub fn name(self) -> &'static str {
        match self {
            Slot::Current => "current",
            Slot::Next => "next",
            Slot::Pending => "pending",
            Slot::CfAccess => "cf-access",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Slot::CfAccess => "OpTermix Cloudflare Access token",
            _ => "OpTermix device key",
        }
    }
}

/// The OS store this platform pairs with by default.
pub fn platform_kind() -> KeyStore {
    if cfg!(windows) { KeyStore::Credman } else { KeyStore::SecretService }
}

pub fn kind_name(k: KeyStore) -> &'static str {
    match k {
        KeyStore::Credman => "credman",
        KeyStore::SecretService => "secret-service",
        KeyStore::File => "file",
    }
}

/// One home's items for one Hub.
#[derive(Clone, Debug)]
pub struct Keys {
    pub kind: KeyStore,
    pub hub_id: String,
    pub home_tag: String,
    file: PathBuf,
}

impl Keys {
    pub fn new(kind: KeyStore, hub_id: &str, home: &Home) -> Keys {
        Keys { kind, hub_id: hub_id.to_owned(), home_tag: home.home_tag(), file: home.device_key() }
    }

    /// Whether this store can be used here (the Secret Service answers; Credential Manager is
    /// always there; the file store always works).
    pub async fn check_available(&self) -> Result<()> {
        match self.kind {
            KeyStore::File => Ok(()),
            #[cfg(target_os = "linux")]
            KeyStore::SecretService => secret_service::check().await,
            #[cfg(windows)]
            KeyStore::Credman => Ok(()),
            _ => bail!("no_secure_store: {} is not available on this system", kind_name(self.kind)),
        }
    }

    pub async fn put(&self, slot: Slot, secret: &[u8]) -> Result<()> {
        match self.kind {
            KeyStore::File => file::put(&self.file, &self.hub_id, &self.home_tag, slot, secret),
            #[cfg(target_os = "linux")]
            KeyStore::SecretService => secret_service::put(&self.hub_id, &self.home_tag, slot, secret).await,
            #[cfg(windows)]
            KeyStore::Credman => credman::put(&self.target(slot), secret),
            _ => bail!("no_secure_store"),
        }
    }

    pub async fn get(&self, slot: Slot) -> Result<Option<Secret>> {
        match self.kind {
            KeyStore::File => file::get(&self.file, &self.hub_id, &self.home_tag, slot),
            #[cfg(target_os = "linux")]
            KeyStore::SecretService => secret_service::get(&self.hub_id, &self.home_tag, slot).await,
            #[cfg(windows)]
            KeyStore::Credman => credman::get(&self.target(slot)),
            _ => bail!("no_secure_store"),
        }
    }

    pub async fn delete(&self, slot: Slot) -> Result<()> {
        match self.kind {
            KeyStore::File => file::delete(&self.file, &self.hub_id, &self.home_tag, slot),
            #[cfg(target_os = "linux")]
            KeyStore::SecretService => secret_service::delete(&self.hub_id, &self.home_tag, slot).await,
            #[cfg(windows)]
            KeyStore::Credman => credman::delete(&self.target(slot)),
            _ => bail!("no_secure_store"),
        }
    }

    /// Every slot of this Hub and home (forget, revocation).
    pub async fn delete_all(&self) -> Result<()> {
        #[cfg(target_os = "linux")]
        if self.kind == KeyStore::SecretService {
            return secret_service::delete_all(&self.hub_id, &self.home_tag).await;
        }
        let mut first_err = None;
        for s in Slot::ALL {
            if let Err(e) = self.delete(s).await {
                first_err.get_or_insert(e);
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// A device key from a slot (a 32-byte Ed25519 seed).
    pub async fn key(&self, slot: Slot) -> Result<Option<KeyPair>> {
        let Some(secret) = self.get(slot).await? else { return Ok(None) };
        let seed: Zeroizing<[u8; 32]> = Zeroizing::new(secret.as_slice().try_into().map_err(|_| anyhow::anyhow!("the {} key is malformed", slot.name()))?);
        Ok(Some(KeyPair::from_seed(&seed)))
    }

    /// `next` → `current` (rotation), `pending` → `current` (pairing approved): writes the
    /// target first, then deletes the source.
    pub async fn promote(&self, from: Slot, to: Slot) -> Result<()> {
        let Some(secret) = self.get(from).await? else { bail!("no {} key", from.name()) };
        self.put(to, &secret).await?;
        self.delete(from).await
    }

    #[cfg(windows)]
    fn target(&self, slot: Slot) -> String {
        credman_target(&self.hub_id, &self.home_tag, slot)
    }
}

/// The Cloudflare Access service token (keystore slot `cf-access`), `{client_id, client_secret}`.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct CfAccess {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for CfAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CfAccess").field("client_id", &self.client_id).finish_non_exhaustive()
    }
}

impl CfAccess {
    pub async fn load(keys: &Keys) -> Option<CfAccess> {
        let s = keys.get(Slot::CfAccess).await.ok().flatten()?;
        serde_json::from_slice(&s).ok()
    }

    /// The two request headers, when both values are header-safe.
    pub fn headers(&self) -> Option<[(&'static str, String); 2]> {
        let ok = |s: &str| !s.is_empty() && s.len() <= 512 && s.bytes().all(|b| b.is_ascii_graphic());
        (ok(&self.client_id) && ok(&self.client_secret)).then(|| [("CF-Access-Client-Id", self.client_id.clone()), ("CF-Access-Client-Secret", self.client_secret.clone())])
    }
}

#[cfg(test)]
mod m09_label_tests {
    use super::Slot;

    #[test]
    fn m09_labels_name_optermix_and_slot_names_stay() {
        // HERDR REA M09 (S5): only the shown label changed; items are found by the slot name
        // attribute, which must stay so 0.8.0 items keep working.
        for s in Slot::ALL {
            assert!(s.label().starts_with("OpTermix "), "{}", s.label());
        }
        assert_eq!(Slot::Next.label(), "OpTermix device key");
        assert_eq!(Slot::CfAccess.label(), "OpTermix Cloudflare Access token");
        let names: Vec<_> = Slot::ALL.iter().map(|s| s.name()).collect();
        assert_eq!(names, ["current", "next", "pending", "cf-access"]);
    }

    #[test]
    fn m09_keystore_ids_stay() {
        // Owner decision 2026-11-29: the key-store names stay, so paired 0.8.0 devices keep their
        // keys. These literals must never follow the product rename.
        assert_eq!(super::SECRET_SERVICE_APPLICATION, "herdr-rea-connector");
        assert_eq!(super::CREDMAN_USER_NAME, "herdr-rea-connector");
        assert_eq!(super::credman_target("hub-1", "tag-2", Slot::Current), "herdr-rea-connector/hub-1/tag-2/current");
        assert_eq!(super::credman_target("h", "t", Slot::CfAccess), "herdr-rea-connector/h/t/cf-access");
        #[cfg(target_os = "linux")]
        {
            assert_eq!(super::secret_service::APPLICATION, "herdr-rea-connector");
            let attrs = super::secret_service::attributes("hub-1", "tag-2", Slot::Pending);
            assert_eq!(attrs, [("application", "herdr-rea-connector"), ("hub_id", "hub-1"), ("home_tag", "tag-2"), ("slot", "pending")]);
        }
    }
}
