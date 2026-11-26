//! Pairing (contract pairing_flow 2, 3, 5, 10): `probe`, the signed pairing request of `pair`,
//! the daemon's signed polls until the owner approves or denies, and device self-revoke.
//!
//! The device key is generated here and stored in the key store slot `pending` before anything is
//! sent; only its public half and signatures leave the machine. pairing.json and device.json hold
//! no secret. The pairing code is sent once, normalized, and never stored.

use crate::audit::{Audit, Line};
use crate::core_link::{CoreApi, CoreConnector};
use crate::http::{self, HubUrl};
use crate::keystore::{self, CfAccess, Keys, Slot};
use crate::link::Control;
use crate::paths::{self, Home};
use crate::state::{DeviceFile, PairingFile};
use crate::status::{DeviceView, HubView, State, Status, StatusWriter};
use crate::{policy, tls};
use anyhow::{Result, anyhow, bail};
use rea_protocol::auth::KeyPair;
use rea_protocol::wire_connector::{CoreRef, KeyStore, Os};
use rea_protocol::wire_pairing::{DeviceKind, HubIdentity, PairCreated, PairPoll, PairRequest, PollAnswer, SelfRevoke};
use rea_protocol::{ids, limits, sanitize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::mpsc;

/// An error with a stable code for `--json` output.
#[derive(Debug)]
pub struct Coded {
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for Coded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Coded {}

pub fn coded(code: &str, message: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Coded { code: code.into(), message: message.into() })
}

/// The code of an error (`Coded`, or `no_secure_store:` prefixed messages), else `error`.
pub fn code_of(e: &anyhow::Error) -> String {
    if let Some(c) = e.downcast_ref::<Coded>() {
        return c.code.clone();
    }
    let s = format!("{e:#}");
    if s.contains("no_secure_store") { "no_secure_store".into() } else { "error".into() }
}

/// The CA file, canonical. One that cannot be found is code `tls`, like one that cannot be used
/// (open item 13: the desktop's Ecosystem page names the CA file for both).
fn ca_path(ca: Option<&Path>) -> Result<Option<PathBuf>> {
    ca.map(|p| std::fs::canonicalize(p).map_err(|e| coded("tls", format!("cannot find the CA file {}: {e}", paths::display_path(p))))).transpose()
}

/// A failed request to the Hub: `tls` / `tls_failed` when the TLS handshake failed
/// ([`tls::TlsFailure`]), else `unreachable`.
pub fn unreachable(e: anyhow::Error) -> anyhow::Error {
    coded(tls::failure_code(&e).unwrap_or("unreachable"), format!("{e:#}"))
}

/// `GET /api/v2/hub`, checked.
pub async fn hub_identity(url: &HubUrl, cfg: &std::sync::Arc<rustls::ClientConfig>, extra: &[(&'static str, String)]) -> Result<(HubIdentity, Option<tls::PeerInfo>)> {
    let r = http::get(url, cfg, "/api/v2/hub", extra).await.map_err(unreachable)?;
    if r.status != 200 {
        return Err(coded("bad_hub", format!("GET /api/v2/hub answered {}", r.status)));
    }
    let mut h: HubIdentity = r.json().map_err(|e| coded("bad_hub", e.to_string()))?;
    h.check_and_sanitize().map_err(|e| coded("bad_hub", e))?;
    Ok((h, r.peer))
}

/// `probe`: the Hub's identity, its certificate and whether this connector can pair with it.
pub async fn probe(url: &str, ca_file: Option<&Path>, allow_insecure_loopback: bool) -> Result<Value> {
    let url = HubUrl::parse(url, allow_insecure_loopback).map_err(|e| coded("bad_url", e.to_string()))?;
    let ca = ca_path(ca_file)?;
    let cfg = tls::client_config(ca.as_deref()).map_err(|e| coded("tls", format!("{e:#}")))?;
    let (h, peer) = hub_identity(&url, &cfg, &[]).await?;
    let compatible = h.speaks_connector_v1();
    Ok(json!({
        "ok": true,
        "hub": {"hub_id": h.hub_id, "name": h.name, "version": h.version, "hub_fpr": h.hub_fpr, "protocols": h.protocols,
                "connectors_enabled": h.connectors_enabled, "pairing_open": h.pairing_open},
        "tls": peer.map(|p| json!(p)).unwrap_or(json!({"verified": false, "plain_http_loopback": true})),
        "compatible": compatible,
        "url": url.canonical(),
    }))
}

/// What `pair` needs.
pub struct PairArgs<'a, K: CoreConnector> {
    pub home: &'a Home,
    pub url: &'a str,
    pub code: &'a str,
    pub name: &'a str,
    pub ca_file: Option<&'a Path>,
    pub file_store: bool,
    pub allow_insecure_loopback: bool,
    pub connector: K,
}

/// `pair`: probe, read the local core, make and store the key, send the signed request, write
/// pairing.json and status.json. Starting the daemon is the caller's next step.
pub async fn pair<K: CoreConnector>(a: PairArgs<'_, K>) -> Result<Value> {
    let url = HubUrl::parse(a.url, a.allow_insecure_loopback).map_err(|e| coded("bad_url", e.to_string()))?;
    if ids::normalize_pairing_code(a.code).is_none() {
        return Err(coded("bad_code", "the pairing code is 10 characters like K7QP2-M9XRD"));
    }
    let name = sanitize::display(a.name.trim(), limits::DEVICE_NAME_MAX_CHARS);
    if name.is_empty() {
        return Err(coded("bad_name", "the device name is empty"));
    }
    a.home.ensure()?;
    if DeviceFile::load(a.home).ok().flatten().is_some() {
        return Err(coded("already_paired", "this computer is already paired; run forget first"));
    }
    let ca = ca_path(a.ca_file)?;
    let cfg = tls::client_config(ca.as_deref()).map_err(|e| coded("tls", format!("{e:#}")))?;
    let (hub, _) = hub_identity(&url, &cfg, &[]).await?;
    if !hub.speaks_connector_v1() {
        return Err(coded("update_needed", "the Hub does not speak rea-connector.v1"));
    }
    if !hub.connectors_enabled || !hub.pairing_open {
        return Err(coded("pairing_closed", "open 'Pair a computer' on the Hub first"));
    }
    // The local core's identity (it refuses another generation, an old version, missing methods).
    let core = tokio::time::timeout(Duration::from_secs(5), a.connector.connect()).await.map_err(|_| coded("core_unavailable", "the local core did not answer"))?.map_err(|e| coded("core_unavailable", format!("{e:#}")))?;
    let hello = core.hello().clone();
    let core_ref = CoreRef {
        id: hello.pointer("/core/id").and_then(Value::as_str).filter(|i| ids::is_core_id(i)).ok_or_else(|| coded("core_unavailable", "the core has no id"))?.to_owned(),
        name: hello.pointer("/core/name").and_then(Value::as_str).unwrap_or("").to_owned(),
        version: hello.get("version").and_then(Value::as_str).unwrap_or("").to_owned(),
    };
    drop(core);
    let kind = if a.file_store { KeyStore::File } else { keystore::platform_kind() };
    let keys = Keys::new(kind, &hub.hub_id, a.home);
    keys.check_available().await.map_err(|e| coded("no_secure_store", format!("{e:#}")))?;
    let (key, seed) = KeyPair::generate();
    let seed = zeroize::Zeroizing::new(seed);
    keys.put(Slot::Pending, seed.as_slice()).await.map_err(|e| coded("no_secure_store", format!("{e:#}")))?;
    let os = if cfg!(windows) { Os::Windows } else { Os::Linux };
    let req = PairRequest::signed(&key, &hub.hub_id, a.code, paths::now_ms(), &name, DeviceKind::Desktop, os, std::env::consts::ARCH, crate::VERSION, crate::VERSION, kind, core_ref)
        .map_err(|e| coded("invalid", e))?;
    let r = match http::post(&url, &cfg, "/api/v2/pairing/requests", &req, &[]).await {
        Ok(r) => r,
        Err(e) => {
            let _ = keys.delete(Slot::Pending).await;
            return Err(unreachable(e));
        }
    };
    if r.status != 201 && r.status != 200 {
        let _ = keys.delete(Slot::Pending).await;
        let code = r.error_code().unwrap_or_else(|| match r.status {
            404 => "pairing_closed".into(),
            409 => "nonce_seen".into(),
            429 => "rate_limited".into(),
            _ => "refused".into(),
        });
        return Err(coded(&code, format!("the Hub refused the pairing request ({})", r.status)));
    }
    let created: PairCreated = r.json().map_err(|e| coded("bad_hub", e.to_string()))?;
    if let Err(e) = created.check(&hub.hub_id, &hub.hub_pubkey, &key.public_bytes()) {
        let _ = keys.delete(Slot::Pending).await;
        return Err(coded("bad_hub", e));
    }
    let pairing = PairingFile {
        v: 1,
        hub_url: url.canonical(),
        hub_id: hub.hub_id.clone(),
        hub_pubkey: hub.hub_pubkey.clone(),
        hub_name: hub.name.clone(),
        request_id: created.request_id.clone(),
        fingerprint: created.fingerprint.clone(),
        expires_at: created.expires_at,
        ca_file: ca.map(|p| p.to_string_lossy().into_owned()),
        key_store: kind,
        device_name: Some(name.clone()),
        insecure_loopback: !url.tls,
    };
    pairing.save(a.home)?;
    let mut st = Status::new(State::PairingPending);
    st.fingerprint = Some(created.fingerprint.clone());
    st.expires_at = Some(created.expires_at);
    st.hub = Some(HubView { url: url.canonical(), id: hub.hub_id.clone(), name: hub.name.clone(), version: hub.version.clone(), fpr: hub.hub_fpr.clone() });
    st.device = Some(DeviceView { id: String::new(), name: name.clone() });
    st.save(a.home)?;
    Audit::new(a.home).write(&Line::new("pairing_requested", "ok").detail(keystore::kind_name(kind)));
    Ok(json!({"ok": true, "request_id": created.request_id, "fingerprint": created.fingerprint, "expires_at": created.expires_at, "key_store": keystore::kind_name(kind)}))
}

/// How the daemon's pairing wait ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Collected {
    Approved,
    Stopped,
    Final(State),
}

/// pairing.json still names `request_id` (a later `pair` replaced neither it nor its key).
fn still_ours(home: &Home, request_id: &str) -> bool {
    PairingFile::load(home).ok().flatten().is_some_and(|p| p.request_id == request_id)
}

/// Removes the pending key and pairing.json, but only while pairing.json still names this
/// request: a newer `pair` owns them otherwise.
async fn cleanup(home: &Home, keys: &Keys, request_id: &str) {
    if still_ours(home, request_id) {
        let _ = keys.delete(Slot::Pending).await;
        let _ = paths::remove(&home.pairing_json());
    }
}

/// The daemon's signed polls every 3 s until approval, denial or expiry.
///
/// Every answer but `pending` carries the Hub's signature (`hub_sig`, open item S6R-11): over
/// [`rea_protocol::auth::pair_approved`] for an approval (this Hub, this request, this pending key,
/// the device and machine ids) and [`rea_protocol::auth::pair_final`] for denied, expired and
/// claimed, verified against the Hub key pinned in pairing.json. An approval is acted on only when
/// it verifies (an unverified one is ignored, audited once, and polling goes on), so nothing on the
/// path can hand the connector foreign ids. A final answer that verifies removes the pending key
/// and pairing.json at once; one that does not only stops the polling (the key and pairing.json
/// stay until the request expires or the user acts: `pair` again, `forget`), so an impostor's 410
/// cannot destroy a request the owner may still approve. pairing.json is re-read on every poll;
/// when a newer `pair` replaced it, this wait ends without touching anything.
pub async fn collect(home: &Home, status: &mut StatusWriter, control: &mut mpsc::Receiver<Control>, audit: &Audit) -> Collected {
    let p = match PairingFile::load(home) {
        Ok(Some(p)) => p,
        _ => return Collected::Final(State::Local),
    };
    let keys = Keys::new(p.key_store, &p.hub_id, home);
    let key = match keys.key(Slot::Pending).await {
        Ok(Some(k)) => k,
        Ok(None) => {
            let _ = paths::remove(&home.pairing_json());
            status.set(State::Error, Some(("no_key", "the pending device key is missing; pair again")));
            return Collected::Final(State::Error);
        }
        Err(e) => {
            status.set(State::Error, Some(("no_secure_store", &format!("{e:#}"))));
            return Collected::Final(State::Error);
        }
    };
    let (url, cfg) = match (HubUrl::parse(&p.hub_url, p.insecure_loopback), tls::client_config(p.ca_file.as_deref().map(Path::new))) {
        (Ok(u), Ok(c)) => (u, c),
        (Err(e), _) => {
            status.set(State::Error, Some(("bad_url", &format!("pairing.json names an unusable Hub: {e:#}"))));
            return Collected::Final(State::Error);
        }
        // The CA file chosen at `pair` is gone or unusable (open item 13: code `tls`, as the
        // paired daemon says).
        (_, Err(e)) => {
            status.set(State::Error, Some(("tls", &format!("{e:#}"))));
            return Collected::Final(State::Error);
        }
    };
    let cf: Vec<(&'static str, String)> = CfAccess::load(&keys).await.and_then(|c| c.headers()).map(Vec::from).unwrap_or_default();
    status.status.fingerprint = Some(p.fingerprint.clone());
    status.status.expires_at = Some(p.expires_at);
    status.set(State::PairingPending, None);
    let mut unverified_audited = false;
    loop {
        if !still_ours(home, &p.request_id) {
            crate::info!("pairing.json names another request now; this wait ends");
            return Collected::Stopped;
        }
        if paths::now_ms() > p.expires_at {
            cleanup(home, &keys, &p.request_id).await;
            status.set(State::Expired, Some(("expired", "the pairing request expired")));
            return Collected::Final(State::Expired);
        }
        let poll = PairPoll::signed(&key, &p.hub_id, &p.request_id, paths::now_ms());
        match http::post(&url, &cfg, &format!("/api/v2/pairing/requests/{}/poll", p.request_id), &poll, &cf).await {
            Ok(r) if r.status == 200 => match r.json::<PollAnswer>().ok().filter(|a| a.check().is_ok()) {
                Some(PollAnswer::Pending {}) => status.set(State::PairingPending, None),
                Some(a @ PollAnswer::Approved { .. }) if a.verify(&p.hub_pubkey, &p.hub_id, &p.request_id, &key.public_b64u()).is_err() => unverified(&mut unverified_audited, audit),
                Some(PollAnswer::Approved { device_id, machine_id, .. }) => {
                    if !still_ours(home, &p.request_id) {
                        return Collected::Stopped;
                    }
                    // The Hub answers 'approved' once: save it before anything that can fail.
                    // device.json first, then the key promote (retried); if the promote still
                    // fails, the daemon's next start finishes it (pending → current).
                    let now = paths::now_ms();
                    let device = DeviceFile {
                        v: 1,
                        hub_url: p.hub_url.clone(),
                        hub_id: p.hub_id.clone(),
                        hub_pubkey: p.hub_pubkey.clone(),
                        hub_name: p.hub_name.clone(),
                        device_id,
                        machine_id,
                        ca_file: p.ca_file.clone(),
                        key_store: p.key_store,
                        paired_at: now,
                        device_name: p.device_name.clone(),
                        key_created_at: Some(now),
                        insecure_loopback: p.insecure_loopback,
                    };
                    if let Err(e) = device.save(home) {
                        status.set(State::Error, Some(("io", &format!("{e:#}"))));
                        return Collected::Final(State::Error);
                    }
                    let mut promoted = keys.promote(Slot::Pending, Slot::Current).await;
                    for _ in 0..2 {
                        if promoted.is_ok() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        promoted = keys.promote(Slot::Pending, Slot::Current).await;
                    }
                    if let Err(e) = promoted {
                        audit.write(&Line::new("pairing_approved", "key_not_promoted"));
                        status.set(State::Error, Some(("no_secure_store", &format!("approved, but the key store failed: {e:#}"))));
                        return Collected::Final(State::Error);
                    }
                    let _ = paths::remove(&home.pairing_json());
                    let _ = policy::write_default_if_absent(home);
                    audit.write(&Line::new("pairing_approved", "ok"));
                    status.status.fingerprint = None;
                    status.status.expires_at = None;
                    status.set(State::Connecting, None);
                    return Collected::Approved;
                }
                Some(other) => return final_answer(home, &keys, &p, &key, status, audit, other).await,
                None => {}
            },
            Ok(r) if r.status == 410 => {
                let answer = r.json::<PollAnswer>().unwrap_or(PollAnswer::Expired { hub_sig: None });
                return final_answer(home, &keys, &p, &key, status, audit, answer).await;
            }
            Ok(r) if r.status == 401 => {
                status.set(State::Error, Some(("bad_signature", "the Hub refused this computer's poll signature")));
                return Collected::Final(State::Error);
            }
            // Still waiting: a poll that failed says why in status.json (`tls`, `tls_failed` or
            // `unreachable`, open item 13) and the next one is tried; one that got through
            // clears it.
            Ok(_) => status.set(State::PairingPending, None),
            Err(e) => {
                let code = tls::failure_code(&e).unwrap_or("unreachable");
                status.set(State::PairingPending, Some((code, &format!("{e:#}"))));
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(limits::PAIRING_POLL_MS)) => {}
            Some(c) = control.recv() => {
                if matches!(c, Control::Shutdown(_)) {
                    return Collected::Stopped;
                }
                if let Control::Policy(p) = c && !p.remote_access {
                    return Collected::Stopped;
                }
            }
        }
    }
}

/// An approval the pinned Hub did not sign: ignored (polling goes on), audited once per wait.
fn unverified(audited: &mut bool, audit: &Audit) {
    if !*audited {
        *audited = true;
        crate::warn!("ignored an approval the pinned Hub did not sign; still waiting");
        audit.write(&Line::new("pairing_answer_unverified", "ignored"));
    }
}

/// A final answer. Signed by the pinned Hub: the pending key and pairing.json are removed now.
/// Unsigned (or badly signed): polling stops; the key and pairing.json stay until the request
/// expires (the next start cleans up) or the user pairs again or forgets.
async fn final_answer(home: &Home, keys: &Keys, p: &PairingFile, key: &KeyPair, status: &mut StatusWriter, audit: &Audit, answer: PollAnswer) -> Collected {
    let verified = answer.verify(&p.hub_pubkey, &p.hub_id, &p.request_id, &key.public_b64u()).is_ok();
    if verified {
        cleanup(home, keys, &p.request_id).await;
    }
    refused(status, audit, &answer, verified)
}

fn refused(status: &mut StatusWriter, audit: &Audit, answer: &PollAnswer, verified: bool) -> Collected {
    let (st, why) = match answer {
        PollAnswer::Denied { .. } => (State::Denied, "denied"),
        // Approved once already, and that answer was lost: nothing local can use it.
        PollAnswer::Claimed { .. } => (State::Error, "claimed"),
        _ => (State::Expired, "expired"),
    };
    audit.write(&Line::new("pairing_final", why).detail(if verified { "signed" } else { "unsigned" }));
    if why == "claimed" {
        status.set(st, Some(("claimed", "the Hub approved this computer but the approval did not arrive; remove it on the Hub and pair again")));
    } else {
        status.set(st, None);
    }
    Collected::Final(st)
}

/// `forget`: tells the Hub (best effort, signed), then deletes the keys and device.json.
pub async fn self_revoke(device: &DeviceFile, keys: &Keys) -> Result<u16> {
    let url = HubUrl::parse(&device.hub_url, device.insecure_loopback)?;
    let cfg = tls::client_config(device.ca_file.as_deref().map(Path::new))?;
    let key = match keys.key(Slot::Current).await? {
        Some(k) => k,
        None => keys.key(Slot::Next).await?.ok_or_else(|| anyhow!("no device key"))?,
    };
    let body = SelfRevoke::signed(&key, &device.hub_id, &device.device_id, paths::now_ms());
    let cf: Vec<(&'static str, String)> = CfAccess::load(keys).await.and_then(|c| c.headers()).map(Vec::from).unwrap_or_default();
    let r = http::post(&url, &cfg, "/api/v2/device/self/revoke", &body, &cf).await?;
    if r.status >= 500 {
        bail!("the Hub answered {}", r.status);
    }
    Ok(r.status)
}
