//! Linux: the freedesktop Secret Service (GNOME Keyring, KWallet) through oo7, on the session bus.
//! Items live in the default collection with the attributes {application:'herdr-rea-connector',
//! hub_id, home_tag, slot}. Every call is bounded by a timeout so a hung or prompting service
//! never blocks a CLI command past its 15 s budget.

use super::{Secret, Slot};
use anyhow::{Context, Result, anyhow, bail};
use oo7::dbus::{Collection, Service};
use std::time::Duration;
use zeroize::Zeroizing;

pub(crate) const APPLICATION: &str = super::SECRET_SERVICE_APPLICATION;
const TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) fn attributes<'a>(hub_id: &'a str, home_tag: &'a str, slot: Slot) -> [(&'static str, &'a str); 4] {
    [("application", APPLICATION), ("hub_id", hub_id), ("home_tag", home_tag), ("slot", slot.name())]
}

async fn bounded<T>(what: &str, f: impl Future<Output = Result<T, oo7::dbus::Error>>) -> Result<T> {
    match tokio::time::timeout(TIMEOUT, f).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(anyhow!("no_secure_store: the Secret Service failed to {what}: {e}")),
        Err(_) => Err(anyhow!("no_secure_store: the Secret Service did not answer ({what})")),
    }
}

async fn collection() -> Result<Collection> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() && std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        bail!("no_secure_store: no session bus for the Secret Service");
    }
    let service = bounded("connect", Service::new()).await?;
    let c = bounded("open the default collection", service.default_collection()).await?;
    if bounded("check the lock", c.is_locked()).await? {
        bounded("unlock the default collection", c.unlock(None)).await.context("the keyring is locked")?;
    }
    Ok(c)
}

/// Whether a usable Secret Service answers.
pub async fn check() -> Result<()> {
    collection().await.map(|_| ())
}

pub async fn put(hub_id: &str, home_tag: &str, slot: Slot, secret: &[u8]) -> Result<()> {
    let c = collection().await?;
    let attrs = attributes(hub_id, home_tag, slot);
    bounded("store a key", c.create_item(slot.label(), &attrs, oo7::Secret::blob(secret), true, None)).await?;
    Ok(())
}

pub async fn get(hub_id: &str, home_tag: &str, slot: Slot) -> Result<Option<Secret>> {
    let c = collection().await?;
    let attrs = attributes(hub_id, home_tag, slot);
    let items = bounded("search", c.search_items(&attrs)).await?;
    let Some(item) = items.first() else { return Ok(None) };
    if bounded("check the item lock", item.is_locked()).await? {
        bounded("unlock the item", item.unlock(None)).await?;
    }
    let s = bounded("read a key", item.secret()).await?;
    Ok(Some(Zeroizing::new(s.as_bytes().to_vec())))
}

/// Every slot of this Hub and home with one collection open and one search (forget,
/// revocation: four separate deletes could take 4 × 4 bounded D-Bus calls).
pub async fn delete_all(hub_id: &str, home_tag: &str) -> Result<()> {
    let c = collection().await?;
    let attrs = [("application", APPLICATION), ("hub_id", hub_id), ("home_tag", home_tag)];
    for item in bounded("search", c.search_items(&attrs)).await? {
        bounded("delete a key", item.delete(None)).await?;
    }
    Ok(())
}

pub async fn delete(hub_id: &str, home_tag: &str, slot: Slot) -> Result<()> {
    let c = collection().await?;
    let attrs = attributes(hub_id, home_tag, slot);
    for item in bounded("search", c.search_items(&attrs)).await? {
        bounded("delete a key", item.delete(None)).await?;
    }
    Ok(())
}
