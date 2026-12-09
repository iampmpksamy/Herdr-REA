//! The connector's few REST calls (contract pairing_flow), shared by the Hub's public pairing
//! routes and the connector:
//!
//! | call | body | answers |
//! |---|---|---|
//! | `GET /api/v2/hub` | | 200 [`HubIdentity`] |
//! | `POST /api/v2/pairing/requests` | [`PairRequest`] | 201 [`PairCreated`]; 404 `not_found` (connectors off, or no window open); 403 `cookie_refused` / `origin_refused` (a browser's `Cookie` or `Origin`); 413 `too_large` (over 4 KiB); 400 `invalid`; 429 `rate_limited`; 401 `bad_signature` or `stale_timestamp`; 403 `bad_code`; 409 `nonce_seen` or `key_in_use` |
//! | `POST /api/v2/pairing/requests/{id}/poll` | [`PairPoll`] | 200 [`PollAnswer`] `pending` or `approved` (also again for a `claimed` request while its device is live with the request's key: a lost answer can be fetched again); 410 [`PollAnswer`] `denied` (with `reason`), `expired` or `claimed`; 401 `bad_signature` or `stale_timestamp`; 409 `replayed` (`ts` not newer than the last accepted poll: sign every poll, retries included, with a fresh increasing `ts`); 429 `rate_limited` (less than 1 s after the previous poll of this request); 404, 403, 413 and 400 as above |
//! | `POST /api/v2/device/self/revoke` | [`SelfRevoke`] | 200 `{revoked: true, already}`; 401 `bad_signature` or `stale_timestamp`; 404 `not_found` (unknown device, or connectors off); 422 `invalid` (not a device id); 403, 413 and 400 as above |
//!
//! 409 `replayed` and 429 are worth retrying with a new signature after the poll interval
//! (`limits::PAIRING_POLL_MS`). Errors keep the v1 shape [`ApiError`] `{error:{code, message}}`;
//! a 410 poll answer carries it next to the [`PollAnswer`] fields.
//!
//! Bodies the Hub receives refuse unknown fields. [`HubIdentity`] and [`PollAnswer`], which the
//! connector receives, accept fields a newer Hub adds (a public identity endpoint must stay
//! readable across versions) but every field the connector uses is checked.

use crate::wire_connector::{CoreRef, KeyStore, Os};
use crate::{ids, limits, sanitize};
use serde::{Deserialize, Serialize};

/// `GET /api/v2/hub` (public, always available).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubIdentity {
    pub hub_id: String,
    pub name: String,
    pub version: String,
    /// b64u of the 32-byte Ed25519 public key.
    pub hub_pubkey: String,
    /// fpr(hub_pubkey).
    pub hub_fpr: String,
    pub protocols: Vec<String>,
    pub connectors_enabled: bool,
    /// M10: phones and tablets may pair and sign requests (a 0.9.x Hub does not send it).
    #[serde(default)]
    pub mobile_enabled: bool,
    pub pairing_open: bool,
    pub server_time_ms: u64,
}

impl HubIdentity {
    /// Connector side: a Hub id, a 32-byte key whose fingerprint is `hub_fpr`, and display text
    /// sanitized (name 256 characters, version 64, at most 16 protocols).
    pub fn check_and_sanitize(&mut self) -> Result<(), String> {
        if !ids::is_id(ids::IdKind::Hub, &self.hub_id) {
            return Err("hub_id is not a Hub id".into());
        }
        let key: [u8; 32] = ids::b64u_decode_len(&self.hub_pubkey).ok_or("hub_pubkey is not a 32-byte b64u key")?;
        if ids::fingerprint(&key) != self.hub_fpr {
            return Err("hub_fpr is not the fingerprint of hub_pubkey".into());
        }
        self.name = sanitize::name(&self.name);
        self.version = sanitize::display(&self.version, limits::SHORT_TEXT_MAX_CHARS);
        self.protocols.truncate(16);
        self.protocols.iter_mut().for_each(|p| *p = sanitize::display(p, limits::SHORT_TEXT_MAX_CHARS));
        Ok(())
    }

    /// Whether this Hub speaks rea-connector.v1.
    pub fn speaks_connector_v1(&self) -> bool {
        self.protocols.iter().any(|p| p == crate::CONNECTOR_PROTOCOL)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Desktop,
    Server,
    /// A phone, tablet or watch (M10). Never accepted in a [`PairRequest`]: mobile devices pair
    /// with `wire_mobile::MobilePairRequest` on their own route.
    Mobile,
}

/// `POST /api/v2/pairing/requests` (4 KiB or less).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairRequest {
    /// The code as typed; the Hub normalizes it ([`ids::normalize_pairing_code`]) and compares
    /// hashes.
    pub code: String,
    pub pubkey: String,
    /// b64u of 32 random bytes, unique (the Hub refuses a nonce it saw: 409 `nonce_seen`).
    pub nonce: String,
    pub ts: u64,
    pub name: String,
    pub kind: DeviceKind,
    pub os: Os,
    pub arch: String,
    pub app_version: String,
    pub connector_version: String,
    pub key_store: KeyStore,
    pub core: CoreRef,
    /// Ed25519 over [`crate::auth::pair`]: hub_id, hex(SHA-256(normalized code)), nonce, ts,
    /// pubkey.
    pub sig: String,
}

fn short(what: &str, s: &str) -> Result<(), String> {
    if s.is_empty() || s.chars().count() > limits::SHORT_TEXT_MAX_CHARS || sanitize::has_controls(s) {
        return Err(format!("{what} must be 1 to {} characters without control characters", limits::SHORT_TEXT_MAX_CHARS));
    }
    Ok(())
}

impl PairRequest {
    /// Hub side, before the signature: every field well formed and bounded.
    pub fn check(&self) -> Result<(), String> {
        if ids::normalize_pairing_code(&self.code).is_none() {
            return Err("code is not a pairing code".into());
        }
        if ids::b64u_decode_len::<32>(&self.pubkey).is_none() || ids::b64u_decode_len::<{ limits::NONCE_BYTES }>(&self.nonce).is_none() {
            return Err("pubkey and nonce are 32 bytes, b64u".into());
        }
        if self.name.trim().is_empty() || self.name.chars().count() > limits::DEVICE_NAME_MAX_CHARS || sanitize::has_controls(&self.name) {
            return Err(format!("name must be 1 to {} characters without control characters", limits::DEVICE_NAME_MAX_CHARS));
        }
        short("arch", &self.arch)?;
        short("app_version", &self.app_version)?;
        short("connector_version", &self.connector_version)?;
        if !ids::is_core_id(&self.core.id) {
            return Err("core.id is not a core id".into());
        }
        if self.core.name.chars().count() > limits::DISPLAY_NAME_MAX_CHARS || sanitize::has_controls(&self.core.name) {
            return Err("core.name is not a display name".into());
        }
        short("core.version", &self.core.version)?;
        if self.kind == DeviceKind::Mobile {
            return Err("a phone or tablet pairs on the mobile route (rea-mobile.v1)".into());
        }
        Ok(())
    }
}

/// 201 answer to a pairing request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairCreated {
    pub request_id: String,
    /// fpr(pubkey): the same fingerprint both screens show.
    pub fingerprint: String,
    pub expires_at: u64,
    pub hub_id: String,
    pub hub_pubkey: String,
}

impl PairCreated {
    /// Connector side: the answer must name the Hub it pinned and the key it sent.
    pub fn check(&self, hub_id: &str, hub_pubkey: &str, device_pubkey: &[u8; 32]) -> Result<(), String> {
        if !ids::is_id(ids::IdKind::PairingRequest, &self.request_id) {
            return Err("request_id is not a pairing request id".into());
        }
        if self.hub_id != hub_id || self.hub_pubkey != hub_pubkey {
            return Err("the answer names another Hub".into());
        }
        if self.fingerprint != ids::fingerprint(device_pubkey) {
            return Err("the answer carries another key's fingerprint".into());
        }
        Ok(())
    }
}

/// `POST /api/v2/pairing/requests/{id}/poll`: device-signed over [`crate::auth::pair_poll`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairPoll {
    pub ts: u64,
    pub sig: String,
}

/// What a poll answers (200 `pending` / `approved`, 410 the final states).
///
/// `hub_sig` (S7, open item S6R-11): the Hub signs `approved` over [`crate::auth::pair_approved`]
/// and the final states over [`crate::auth::pair_final`] with its pinned key, so an impostor on
/// the path can neither hand the connector foreign ids nor make it delete its pending key. The
/// connector acts on an unsigned or badly signed answer only as far as stopping its polls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum PollAnswer {
    Pending {},
    Approved {
        device_id: String,
        machine_id: String,
        scopes: Vec<String>,
        expires_at: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub_sig: Option<String>,
    },
    Denied {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub_sig: Option<String>,
    },
    Expired {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub_sig: Option<String>,
    },
    Claimed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub_sig: Option<String>,
    },
}

impl PollAnswer {
    /// Connector side: an approval carries a device id and a machine id.
    pub fn check(&self) -> Result<(), String> {
        if let PollAnswer::Approved { device_id, machine_id, .. } = self
            && !(ids::is_id(ids::IdKind::Device, device_id) && ids::is_id(ids::IdKind::Machine, machine_id))
        {
            return Err("the approval carries a malformed device or machine id".into());
        }
        Ok(())
    }

    /// The `state` value.
    pub fn state(&self) -> &'static str {
        match self {
            PollAnswer::Pending {} => "pending",
            PollAnswer::Approved { .. } => "approved",
            PollAnswer::Denied { .. } => "denied",
            PollAnswer::Expired { .. } => "expired",
            PollAnswer::Claimed { .. } => "claimed",
        }
    }

    /// The Hub's signature, when the answer carries one.
    pub fn hub_sig(&self) -> Option<&str> {
        match self {
            PollAnswer::Pending {} => None,
            PollAnswer::Approved { hub_sig, .. } | PollAnswer::Denied { hub_sig } | PollAnswer::Expired { hub_sig } | PollAnswer::Claimed { hub_sig } => hub_sig.as_deref(),
        }
    }

    /// The answer without its signature (tests and comparisons).
    pub fn unsigned(&self) -> PollAnswer {
        match self.clone() {
            PollAnswer::Approved { device_id, machine_id, scopes, expires_at, .. } => PollAnswer::Approved { device_id, machine_id, scopes, expires_at, hub_sig: None },
            PollAnswer::Denied { .. } => PollAnswer::Denied { hub_sig: None },
            PollAnswer::Expired { .. } => PollAnswer::Expired { hub_sig: None },
            PollAnswer::Claimed { .. } => PollAnswer::Claimed { hub_sig: None },
            p => p,
        }
    }
}

/// `POST /api/v2/device/self/revoke`: device-signed over [`crate::auth::self_revoke`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelfRevoke {
    pub device_id: String,
    pub ts: u64,
    pub sig: String,
}

/// `{error:{code, message}}` (the v1 error shape).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub error: ApiErrorBody,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

#[cfg(feature = "crypto")]
mod signed {
    use super::*;
    use crate::auth::{self, AuthError, KeyPair};

    impl PairRequest {
        /// Connector side: a signed request for `hub_id` with a fresh nonce. `code` must be a
        /// pairing code (it is sent normalized).
        #[allow(clippy::too_many_arguments)]
        pub fn signed(device: &KeyPair, hub_id: &str, code: &str, now_ms: u64, name: &str, kind: DeviceKind, os: Os, arch: &str, app_version: &str, connector_version: &str, key_store: KeyStore, core: CoreRef) -> Result<PairRequest, String> {
            let normalized = ids::normalize_pairing_code(code).ok_or("not a pairing code")?;
            if !ids::is_id(ids::IdKind::Hub, hub_id) {
                return Err("not a Hub id".into());
            }
            let nonce = auth::new_nonce();
            let pubkey = device.public_b64u();
            let sig = device.sign(&auth::pair(hub_id, &ids::pairing_code_hash(&normalized), &nonce, now_ms, &pubkey));
            let r = PairRequest {
                code: normalized,
                pubkey,
                nonce,
                ts: now_ms,
                name: sanitize::display(name, limits::DEVICE_NAME_MAX_CHARS),
                kind,
                os,
                arch: sanitize::display(arch, limits::SHORT_TEXT_MAX_CHARS),
                app_version: sanitize::display(app_version, limits::SHORT_TEXT_MAX_CHARS),
                connector_version: sanitize::display(connector_version, limits::SHORT_TEXT_MAX_CHARS),
                key_store,
                core: CoreRef { id: core.id, name: sanitize::name(&core.name), version: sanitize::display(&core.version, limits::SHORT_TEXT_MAX_CHARS) },
                sig,
            };
            r.check()?;
            Ok(r)
        }

        /// Hub side: the well-formed request is signed by its own pubkey for this Hub, and fresh.
        pub fn verify(&self, hub_id: &str, now_ms: u64) -> Result<(), AuthError> {
            let normalized = ids::normalize_pairing_code(&self.code).ok_or(AuthError::BadSignature)?;
            if self.check().is_err() {
                return Err(AuthError::BadSignature);
            }
            auth::verify(&self.pubkey, &auth::pair(hub_id, &ids::pairing_code_hash(&normalized), &self.nonce, self.ts, &self.pubkey), &self.sig)?;
            auth::check_ts(self.ts, now_ms, limits::AUTH_SKEW_MS)
        }
    }

    impl PairPoll {
        pub fn signed(device: &KeyPair, hub_id: &str, request_id: &str, now_ms: u64) -> PairPoll {
            PairPoll { ts: now_ms, sig: device.sign(&auth::pair_poll(hub_id, request_id, now_ms)) }
        }

        /// Hub side: signed by the request's pubkey, fresh, for a well-formed request id.
        pub fn verify(&self, device_pubkey: &str, hub_id: &str, request_id: &str, now_ms: u64) -> Result<(), AuthError> {
            if !ids::is_id(ids::IdKind::PairingRequest, request_id) {
                return Err(AuthError::BadSignature);
            }
            auth::verify(device_pubkey, &auth::pair_poll(hub_id, request_id, self.ts), &self.sig)?;
            auth::check_ts(self.ts, now_ms, limits::AUTH_SKEW_MS)
        }
    }

    impl PollAnswer {
        /// The string the Hub signs for this answer (None for `pending`, which is never signed).
        fn signed_string(&self, hub_id: &str, request_id: &str, device_pubkey: &str) -> Option<String> {
            match self {
                PollAnswer::Pending {} => None,
                PollAnswer::Approved { device_id, machine_id, .. } => Some(auth::pair_approved(hub_id, request_id, device_pubkey, device_id, machine_id)),
                other => Some(auth::pair_final(hub_id, request_id, device_pubkey, other.state())),
            }
        }

        /// Hub side: the answer with `hub_sig` set (pending stays unsigned).
        pub fn signed(self, hub_key: &KeyPair, hub_id: &str, request_id: &str, device_pubkey: &str) -> PollAnswer {
            let Some(msg) = self.signed_string(hub_id, request_id, device_pubkey) else { return self };
            let sig = Some(hub_key.sign(&msg));
            match self {
                PollAnswer::Approved { device_id, machine_id, scopes, expires_at, .. } => PollAnswer::Approved { device_id, machine_id, scopes, expires_at, hub_sig: sig },
                PollAnswer::Denied { .. } => PollAnswer::Denied { hub_sig: sig },
                PollAnswer::Expired { .. } => PollAnswer::Expired { hub_sig: sig },
                PollAnswer::Claimed { .. } => PollAnswer::Claimed { hub_sig: sig },
                p => p,
            }
        }

        /// Connector side: the answer is signed by the pinned Hub key for this Hub, this request
        /// and this device key. Every part is checked for its format first (no part can hold the
        /// separator); `pending` never verifies (it needs no signature to be acted on).
        pub fn verify(&self, pinned_hub_pubkey: &str, hub_id: &str, request_id: &str, device_pubkey: &str) -> Result<(), AuthError> {
            let well_formed = ids::is_id(ids::IdKind::Hub, hub_id) && ids::is_id(ids::IdKind::PairingRequest, request_id) && ids::b64u_decode_len::<32>(device_pubkey).is_some() && self.check().is_ok();
            if !well_formed {
                return Err(AuthError::BadSignature);
            }
            let msg = self.signed_string(hub_id, request_id, device_pubkey).ok_or(AuthError::BadSignature)?;
            let sig = self.hub_sig().ok_or(AuthError::BadSignature)?;
            auth::verify(pinned_hub_pubkey, &msg, sig)
        }
    }

    impl SelfRevoke {
        pub fn signed(device: &KeyPair, hub_id: &str, device_id: &str, now_ms: u64) -> SelfRevoke {
            SelfRevoke { device_id: device_id.to_owned(), ts: now_ms, sig: device.sign(&auth::self_revoke(hub_id, device_id, now_ms)) }
        }

        /// Hub side: signed by the device's key (current, or previous before prev_valid_until).
        pub fn verify(&self, device_pubkey: &str, hub_id: &str, now_ms: u64) -> Result<(), AuthError> {
            if !ids::is_id(ids::IdKind::Device, &self.device_id) {
                return Err(AuthError::BadSignature);
            }
            auth::verify(device_pubkey, &auth::self_revoke(hub_id, &self.device_id, self.ts), &self.sig)?;
            auth::check_ts(self.ts, now_ms, limits::AUTH_SKEW_MS)
        }
    }
}

#[cfg(all(test, feature = "crypto"))]
mod tests {
    use super::*;
    use crate::auth::KeyPair;
    use serde_json::json;

    fn core() -> CoreRef {
        CoreRef { id: "0f1e2d3c4b5a69788796a5b4c3d2e1f0".into(), name: "desk".into(), version: "0.1.22".into() }
    }

    #[test]
    fn pairing_bodies_round_trip_sign_and_verify() {
        let hub_id = ids::encode_id(ids::IdKind::Hub, [1; 16]);
        let (dev, _) = KeyPair::generate();
        let now = 1_800_000_000_000;
        let r = PairRequest::signed(&dev, &hub_id, "k7qp2-m9xrd", now, "Work PC\u{202E}", DeviceKind::Desktop, Os::Linux, "x86_64", "0.8.0", "0.8.0", KeyStore::SecretService, core()).unwrap();
        assert_eq!((r.code.as_str(), r.name.as_str()), ("K7QP2M9XRD", "Work PC"));
        let wire = serde_json::to_value(&r).unwrap();
        assert_eq!(wire["key_store"], "secret-service");
        let back: PairRequest = serde_json::from_value(wire.clone()).unwrap();
        assert!(back.verify(&hub_id, now + 5_000).is_ok());
        assert!(back.verify(&ids::encode_id(ids::IdKind::Hub, [2; 16]), now).is_err(), "another Hub");
        assert!(back.verify(&hub_id, now + 121_000).is_err(), "stale");
        let mut extra = wire;
        extra["admin"] = json!(true);
        assert!(serde_json::from_value::<PairRequest>(extra).is_err());
        assert!(PairRequest::signed(&dev, &hub_id, "nope", now, "x", DeviceKind::Desktop, Os::Linux, "x", "1", "1", KeyStore::File, core()).is_err());

        let request_id = ids::encode_id(ids::IdKind::PairingRequest, [3; 16]);
        let p = PairPoll::signed(&dev, &hub_id, &request_id, now);
        assert!(p.verify(&dev.public_b64u(), &hub_id, &request_id, now).is_ok());
        assert!(p.verify(&dev.public_b64u(), &hub_id, &ids::encode_id(ids::IdKind::PairingRequest, [4; 16]), now).is_err());
        let device_id = ids::encode_id(ids::IdKind::Device, [5; 16]);
        let s = SelfRevoke::signed(&dev, &hub_id, &device_id, now);
        assert!(s.verify(&dev.public_b64u(), &hub_id, now).is_ok());
        let (other, _) = KeyPair::generate();
        assert!(s.verify(&other.public_b64u(), &hub_id, now).is_err());
    }

    /// S7 (open item S6R-11): poll answers carry the Hub's signature over the request, the
    /// device key and (for an approval) the ids; anything else does not verify.
    #[test]
    fn poll_answers_are_signed_by_the_hub_and_bound_to_the_request_and_key() {
        let (hub, _) = KeyPair::generate();
        let hub_id = ids::encode_id(ids::IdKind::Hub, [1; 16]);
        let req = ids::encode_id(ids::IdKind::PairingRequest, [2; 16]);
        let (dev, _) = KeyPair::generate();
        let pk = dev.public_b64u();
        let approved = PollAnswer::Approved {
            device_id: ids::encode_id(ids::IdKind::Device, [3; 16]),
            machine_id: ids::encode_id(ids::IdKind::Machine, [4; 16]),
            scopes: vec!["connector".into()],
            expires_at: 9,
            hub_sig: None,
        };
        assert!(approved.verify(&hub.public_b64u(), &hub_id, &req, &pk).is_err(), "unsigned");
        let signed = approved.clone().signed(&hub, &hub_id, &req, &pk);
        assert!(signed.verify(&hub.public_b64u(), &hub_id, &req, &pk).is_ok());
        assert_eq!(signed.clone().signed(&hub, &hub_id, &req, &pk), signed, "deterministic: a re-served approval is identical");
        let wire = serde_json::to_value(&signed).unwrap();
        assert_eq!(wire["state"], "approved");
        let back: PollAnswer = serde_json::from_value(wire).unwrap();
        assert!(back.verify(&hub.public_b64u(), &hub_id, &req, &pk).is_ok());
        let (impostor, _) = KeyPair::generate();
        assert!(approved.clone().signed(&impostor, &hub_id, &req, &pk).verify(&hub.public_b64u(), &hub_id, &req, &pk).is_err(), "another Hub key");
        assert!(signed.verify(&hub.public_b64u(), &hub_id, &ids::encode_id(ids::IdKind::PairingRequest, [5; 16]), &pk).is_err(), "another request");
        assert!(signed.verify(&hub.public_b64u(), &hub_id, &req, &KeyPair::generate().0.public_b64u()).is_err(), "another device key");
        if let PollAnswer::Approved { hub_sig, .. } = &signed {
            let foreign = PollAnswer::Approved { device_id: ids::encode_id(ids::IdKind::Device, [6; 16]), machine_id: ids::encode_id(ids::IdKind::Machine, [4; 16]), scopes: vec![], expires_at: 9, hub_sig: hub_sig.clone() };
            assert!(foreign.verify(&hub.public_b64u(), &hub_id, &req, &pk).is_err(), "foreign ids with a copied signature");
        }
        for final_state in [PollAnswer::Denied { hub_sig: None }, PollAnswer::Expired { hub_sig: None }, PollAnswer::Claimed { hub_sig: None }] {
            let s = final_state.clone().signed(&hub, &hub_id, &req, &pk);
            assert!(s.verify(&hub.public_b64u(), &hub_id, &req, &pk).is_ok(), "{}", s.state());
            assert_eq!(s.unsigned(), final_state);
            let other = match &s {
                PollAnswer::Denied { hub_sig } => PollAnswer::Expired { hub_sig: hub_sig.clone() },
                PollAnswer::Expired { hub_sig } | PollAnswer::Claimed { hub_sig } => PollAnswer::Denied { hub_sig: hub_sig.clone() },
                _ => unreachable!(),
            };
            assert!(other.verify(&hub.public_b64u(), &hub_id, &req, &pk).is_err(), "a signature moved to another state");
        }
        let pending = PollAnswer::Pending {}.signed(&hub, &hub_id, &req, &pk);
        assert_eq!(pending, PollAnswer::Pending {});
        assert!(pending.verify(&hub.public_b64u(), &hub_id, &req, &pk).is_err());
    }

    #[test]
    fn answers_are_checked_on_the_connector() {
        let (hub, _) = KeyPair::generate();
        let hub_id = ids::encode_id(ids::IdKind::Hub, [1; 16]);
        let mut h: HubIdentity = serde_json::from_value(json!({"hub_id": hub_id, "name": "NAS\u{1b}[2J", "version": "0.8.0", "hub_pubkey": hub.public_b64u(),
            "hub_fpr": hub.fingerprint(), "protocols": ["rea-connector.v1", "rea-sync.v1"], "connectors_enabled": true, "pairing_open": true,
            "server_time_ms": 1, "newer_field": {"x": 1}})).unwrap();
        h.check_and_sanitize().unwrap();
        assert_eq!(h.name, "NAS[2J");
        assert!(h.speaks_connector_v1());
        let mut wrong = h.clone();
        wrong.hub_fpr = "0000-0000-0000-0000".into();
        assert!(wrong.check_and_sanitize().is_err());
        let a: PollAnswer = serde_json::from_value(json!({"state": "approved", "device_id": ids::encode_id(ids::IdKind::Device, [1; 16]),
            "machine_id": ids::encode_id(ids::IdKind::Machine, [1; 16]), "scopes": ["connector"], "expires_at": 9})).unwrap();
        assert!(a.check().is_ok());
        assert_eq!(serde_json::from_value::<PollAnswer>(json!({"state": "pending"})).unwrap(), PollAnswer::Pending {});
        assert_eq!(serde_json::from_value::<PollAnswer>(json!({"state": "claimed"})).unwrap(), PollAnswer::Claimed { hub_sig: None });
        let bad: PollAnswer = serde_json::from_value(json!({"state": "approved", "device_id": "dv_x", "machine_id": "mc_y", "scopes": [], "expires_at": 9})).unwrap();
        assert!(bad.check().is_err());
        let e: ApiError = serde_json::from_value(json!({"error": {"code": "nonce_seen", "message": "x"}})).unwrap();
        assert_eq!(e.error.code, "nonce_seen");
    }
}
