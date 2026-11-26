//! `device.json` and `pairing.json`: what the connector knows about its Hub. Neither holds a
//! secret; the device key lives in the key store ([`crate::keystore`]).

use crate::paths::{self, Home};
use anyhow::{Result, bail};
use rea_protocol::wire_connector::KeyStore;
use rea_protocol::{ids, sanitize};
use serde::{Deserialize, Serialize};

/// `connector/device.json` (contract pairing_flow 5), written when the Hub approved this device.
///
/// Beyond the contract's fields it keeps, all optional and none secret: `device_name` (status.json
/// shows it), `key_created_at` (the 30-day rotation clock) and `insecure_loopback` (the pairing
/// used plain http to a loopback Hub with `--allow-insecure-loopback`; test sandboxes only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceFile {
    pub v: u32,
    pub hub_url: String,
    pub hub_id: String,
    pub hub_pubkey: String,
    pub hub_name: String,
    pub device_id: String,
    pub machine_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
    pub key_store: KeyStore,
    pub paired_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_created_at: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub insecure_loopback: bool,
}

/// `connector/pairing.json` while a request waits for the owner's approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairingFile {
    pub v: u32,
    pub hub_url: String,
    pub hub_id: String,
    pub hub_pubkey: String,
    pub hub_name: String,
    pub request_id: String,
    pub fingerprint: String,
    pub expires_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
    pub key_store: KeyStore,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub insecure_loopback: bool,
}

fn check_hub(hub_id: &str, hub_pubkey: &str) -> Result<()> {
    if !ids::is_id(ids::IdKind::Hub, hub_id) || ids::b64u_decode_len::<32>(hub_pubkey).is_none() {
        bail!("the pinned Hub identity is malformed");
    }
    Ok(())
}

impl DeviceFile {
    pub fn load(home: &Home) -> Result<Option<DeviceFile>> {
        let Some(d) = paths::read_json::<DeviceFile>(&home.device_json(), 64 * 1024)? else { return Ok(None) };
        check_hub(&d.hub_id, &d.hub_pubkey)?;
        if !ids::is_id(ids::IdKind::Device, &d.device_id) || !ids::is_id(ids::IdKind::Machine, &d.machine_id) || d.v != 1 {
            bail!("device.json is malformed");
        }
        Ok(Some(d))
    }

    pub fn save(&self, home: &Home) -> Result<()> {
        paths::write_json(&home.device_json(), self)
    }

    /// fpr of the pinned Hub key.
    pub fn hub_fpr(&self) -> String {
        ids::b64u_decode_len::<32>(&self.hub_pubkey).map(|k| ids::fingerprint(&k)).unwrap_or_default()
    }

    pub fn display_name(&self) -> String {
        sanitize::display(self.device_name.as_deref().unwrap_or(""), rea_protocol::limits::DEVICE_NAME_MAX_CHARS)
    }
}

impl PairingFile {
    pub fn load(home: &Home) -> Result<Option<PairingFile>> {
        let Some(p) = paths::read_json::<PairingFile>(&home.pairing_json(), 64 * 1024)? else { return Ok(None) };
        check_hub(&p.hub_id, &p.hub_pubkey)?;
        if !ids::is_id(ids::IdKind::PairingRequest, &p.request_id) || p.v != 1 {
            bail!("pairing.json is malformed");
        }
        Ok(Some(p))
    }

    pub fn save(&self, home: &Home) -> Result<()> {
        paths::write_json(&home.pairing_json(), self)
    }
}
