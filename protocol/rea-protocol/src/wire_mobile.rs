//! `rea-mobile.v1` (M10, ADR-21): what a phone, tablet or watch sends the Hub and gets back.
//!
//! | call | body | answers |
//! |---|---|---|
//! | `POST /api/v2/mobile/pairing/requests` | [`MobilePairRequest`] | 201 [`crate::wire_pairing::PairCreated`]; 404 `not_found` (mobile devices off, or no window open); 403 `cookie_refused` / `origin_refused`; 413 `too_large` (over 4 KiB); 400 `invalid`; 429 `rate_limited`; 401 `bad_signature` or `stale_timestamp`; 403 `bad_code`; 409 `nonce_seen` or `key_in_use` |
//! | `POST /api/v2/mobile/pairing/requests/{id}/poll` | [`MobilePairPoll`] | 200 [`MobilePollAnswer`] `pending` or `approved`; 410 `denied`, `expired` or `claimed`; 401, 409 `replayed`, 429 as for desktops |
//! | `POST /api/v2/mobile/self/revoke` | [`MobileSelfRevoke`] | 200 `{revoked: true, already}`; 401 `bad_signature` or `stale_timestamp`; 404 `not_found` |
//! | any admitted route | | with `Authorization:` [`Credential`]; see the Hub's `mobile.rs` for the list and the answers |
//! | `POST /api/v2/mobile/hello` | [`MobileHello`] | 200 [`MobileHelloAnswer`] |
//!
//! The pairing routes are device routes: no cookie, no `Origin`, bodies of 4 KiB or less.
//! Bodies the Hub receives refuse unknown fields; answers the app receives accept new ones.

use crate::{ids, limits, sanitize};
use serde::{Deserialize, Serialize};

/// The `Authorization` scheme of a signed mobile request.
pub const AUTH_SCHEME: &str = "Rea-Mobile";
/// The only scope a mobile device holds.
pub const SCOPE: &str = "mobile";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    Phone,
    Tablet,
    /// Wear OS (M11).
    Watch,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Form::Phone => "phone",
            Form::Tablet => "tablet",
            Form::Watch => "watch",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MobileOs {
    Android,
}

impl MobileOs {
    pub fn name(self) -> &'static str {
        match self {
            MobileOs::Android => "android",
        }
    }
}

/// Where the device says its key lives. Only hardware-backed stores exist here: the app refuses
/// to pair with a software key. (Self-reported; shown to the owner, not a proof.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MobileKeyStore {
    /// Android Keystore, trusted execution environment.
    AndroidTee,
    /// Android Keystore, StrongBox secure element.
    AndroidStrongbox,
}

impl MobileKeyStore {
    pub fn name(self) -> &'static str {
        match self {
            MobileKeyStore::AndroidTee => "android-tee",
            MobileKeyStore::AndroidStrongbox => "android-strongbox",
        }
    }
}

fn short(what: &str, s: &str) -> Result<(), String> {
    if s.is_empty() || s.chars().count() > limits::SHORT_TEXT_MAX_CHARS || sanitize::has_controls(s) {
        return Err(format!("{what} must be 1 to {} characters without control characters", limits::SHORT_TEXT_MAX_CHARS));
    }
    Ok(())
}

/// `POST /api/v2/mobile/pairing/requests` (4 KiB or less).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobilePairRequest {
    /// The code as typed; the Hub normalizes it and compares hashes.
    pub code: String,
    /// b64u of the 65-byte uncompressed P-256 point.
    pub pubkey: String,
    /// b64u of 32 random bytes, unique.
    pub nonce: String,
    pub ts: u64,
    pub name: String,
    pub form: Form,
    pub os: MobileOs,
    pub os_version: String,
    pub model: String,
    pub app_version: String,
    pub key_store: MobileKeyStore,
    /// ECDSA P-256 (`r || s`, b64u) over `auth_mobile::pair`.
    pub sig: String,
}

impl MobilePairRequest {
    /// Hub side, before the signature: every field well formed and bounded.
    pub fn check(&self) -> Result<(), String> {
        if ids::normalize_pairing_code(&self.code).is_none() {
            return Err("code is not a pairing code".into());
        }
        if ids::b64u_decode_len::<{ limits::MOBILE_PUBKEY_BYTES }>(&self.pubkey).is_none_or(|b| b[0] != 4) {
            return Err("pubkey is a 65-byte uncompressed P-256 point, b64u".into());
        }
        if ids::b64u_decode_len::<{ limits::NONCE_BYTES }>(&self.nonce).is_none() {
            return Err("nonce is 32 bytes, b64u".into());
        }
        if self.name.trim().is_empty() || self.name.chars().count() > limits::DEVICE_NAME_MAX_CHARS || sanitize::has_controls(&self.name) {
            return Err(format!("name must be 1 to {} characters without control characters", limits::DEVICE_NAME_MAX_CHARS));
        }
        short("os_version", &self.os_version)?;
        short("model", &self.model)?;
        short("app_version", &self.app_version)
    }
}

/// `POST /api/v2/mobile/pairing/requests/{id}/poll`: device-signed over `auth_mobile::pair_poll`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobilePairPoll {
    pub ts: u64,
    pub sig: String,
}

/// What a mobile poll answers (200 `pending` / `approved`, 410 the final states). Every answer
/// but `pending` carries the Hub's Ed25519 signature (`auth_mobile::pair_approved`,
/// `auth_mobile::pair_final`): the app acts only on an answer the Hub it pinned signed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum MobilePollAnswer {
    Pending {},
    Approved {
        device_id: String,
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

impl MobilePollAnswer {
    pub fn state(&self) -> &'static str {
        match self {
            MobilePollAnswer::Pending {} => "pending",
            MobilePollAnswer::Approved { .. } => "approved",
            MobilePollAnswer::Denied { .. } => "denied",
            MobilePollAnswer::Expired { .. } => "expired",
            MobilePollAnswer::Claimed { .. } => "claimed",
        }
    }

    pub fn hub_sig(&self) -> Option<&str> {
        match self {
            MobilePollAnswer::Pending {} => None,
            MobilePollAnswer::Approved { hub_sig, .. } | MobilePollAnswer::Denied { hub_sig } | MobilePollAnswer::Expired { hub_sig } | MobilePollAnswer::Claimed { hub_sig } => hub_sig.as_deref(),
        }
    }
}

/// `POST /api/v2/mobile/self/revoke` ("Forget this Hub"): device-signed over
/// `auth_mobile::self_revoke`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobileSelfRevoke {
    pub device_id: String,
    pub ts: u64,
    pub sig: String,
}

/// `POST /api/v2/mobile/hello` (a signed request): the device's fresh nonce.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobileHello {
    /// b64u of 32 random bytes.
    pub nonce: String,
}

/// The Hub's answer: its Ed25519 signature over `auth_mobile::hello` (this Hub, this device, the
/// device's nonce, `ts`), and what the app shows about its own pairing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileHelloAnswer {
    pub hub_id: String,
    pub hub_name: String,
    pub hub_version: String,
    pub device_id: String,
    pub device_name: String,
    pub ts: u64,
    pub hub_sig: String,
    /// When this credential lapses if it is not used again.
    pub expires_at: u64,
    /// Step-up valid until (Unix ms); 0 when not stepped up.
    pub reauth_until: u64,
}

/// The value of `Authorization` on a signed mobile request:
/// `Rea-Mobile v=1,device=<dv_ id>,ts=<Unix ms>,nonce=<b64u 32 bytes>,sig=<b64u 64 bytes>`.
/// Exactly these five parts in this order, separated by single commas, with one space after the
/// scheme and no other whitespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    pub device_id: String,
    pub ts: u64,
    pub nonce: String,
    pub sig: String,
}

impl Credential {
    /// Whether an `Authorization` value uses the mobile scheme (any case), whatever follows.
    pub fn is_scheme(value: &str) -> bool {
        value.split_whitespace().next().is_some_and(|s| s.eq_ignore_ascii_case(AUTH_SCHEME))
    }

    /// Parses a header value; None for anything but the exact form (and for parts that are not a
    /// device id, a decimal timestamp without sign or leading zeros, a 32-byte nonce and a
    /// 64-byte signature).
    pub fn parse(value: &str) -> Option<Credential> {
        if value.len() > limits::MOBILE_CREDENTIAL_MAX {
            return None;
        }
        let (scheme, rest) = value.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case(AUTH_SCHEME) {
            return None;
        }
        let mut parts = rest.split(',');
        let mut take = |key: &str| -> Option<&str> { parts.next()?.strip_prefix(key)?.strip_prefix('=') };
        let (v, device, ts, nonce, sig) = (take("v")?, take("device")?, take("ts")?, take("nonce")?, take("sig")?);
        if parts.next().is_some() || v != "1" {
            return None;
        }
        let canonical_ts = !ts.is_empty() && ts.len() <= 15 && ts.bytes().all(|b| b.is_ascii_digit()) && (ts == "0" || !ts.starts_with('0'));
        if !canonical_ts
            || !ids::is_id(ids::IdKind::Device, device)
            || ids::b64u_decode_len::<{ limits::NONCE_BYTES }>(nonce).is_none()
            || ids::b64u_decode_len::<{ limits::MOBILE_SIG_BYTES }>(sig).is_none()
        {
            return None;
        }
        Some(Credential { device_id: device.to_owned(), ts: ts.parse().ok()?, nonce: nonce.to_owned(), sig: sig.to_owned() })
    }

    pub fn to_header(&self) -> String {
        format!("{AUTH_SCHEME} v=1,device={},ts={},nonce={},sig={}", self.device_id, self.ts, self.nonce, self.sig)
    }
}

#[cfg(feature = "mobile")]
mod signed {
    use super::*;
    use crate::auth::{self, AuthError, KeyPair};
    use crate::auth_mobile::{self, MobileKey};

    impl MobilePairRequest {
        /// App side (tests and tools): a signed request for `hub_id` with a fresh nonce.
        #[allow(clippy::too_many_arguments)]
        pub fn signed(device: &MobileKey, hub_id: &str, code: &str, now_ms: u64, name: &str, form: Form, os_version: &str, model: &str, app_version: &str, key_store: MobileKeyStore) -> Result<MobilePairRequest, String> {
            let normalized = ids::normalize_pairing_code(code).ok_or("not a pairing code")?;
            if !ids::is_id(ids::IdKind::Hub, hub_id) {
                return Err("not a Hub id".into());
            }
            let nonce = auth::new_nonce();
            let pubkey = device.public_b64u();
            let sig = device.sign(&auth_mobile::pair(hub_id, &ids::pairing_code_hash(&normalized), &nonce, now_ms, &pubkey));
            let r = MobilePairRequest {
                code: normalized,
                pubkey,
                nonce,
                ts: now_ms,
                name: sanitize::display(name, limits::DEVICE_NAME_MAX_CHARS),
                form,
                os: MobileOs::Android,
                os_version: sanitize::display(os_version, limits::SHORT_TEXT_MAX_CHARS),
                model: sanitize::display(model, limits::SHORT_TEXT_MAX_CHARS),
                app_version: sanitize::display(app_version, limits::SHORT_TEXT_MAX_CHARS),
                key_store,
                sig,
            };
            r.check()?;
            Ok(r)
        }

        /// Hub side: the well-formed request is signed by its own key for this Hub, and fresh.
        pub fn verify(&self, hub_id: &str, now_ms: u64) -> Result<(), AuthError> {
            let normalized = ids::normalize_pairing_code(&self.code).ok_or(AuthError::BadSignature)?;
            if self.check().is_err() || !ids::is_id(ids::IdKind::Hub, hub_id) {
                return Err(AuthError::BadSignature);
            }
            auth_mobile::verify(&self.pubkey, &auth_mobile::pair(hub_id, &ids::pairing_code_hash(&normalized), &self.nonce, self.ts, &self.pubkey), &self.sig)?;
            auth::check_ts(self.ts, now_ms, limits::AUTH_SKEW_MS)
        }
    }

    impl MobilePairPoll {
        pub fn signed(device: &MobileKey, hub_id: &str, request_id: &str, now_ms: u64) -> MobilePairPoll {
            MobilePairPoll { ts: now_ms, sig: device.sign(&auth_mobile::pair_poll(hub_id, request_id, now_ms)) }
        }

        /// Hub side: signed by the request's key, fresh, for a well-formed request id.
        pub fn verify(&self, device_pubkey: &str, hub_id: &str, request_id: &str, now_ms: u64) -> Result<(), AuthError> {
            if !ids::is_id(ids::IdKind::PairingRequest, request_id) {
                return Err(AuthError::BadSignature);
            }
            auth_mobile::verify(device_pubkey, &auth_mobile::pair_poll(hub_id, request_id, self.ts), &self.sig)?;
            auth::check_ts(self.ts, now_ms, limits::AUTH_SKEW_MS)
        }
    }

    impl MobilePollAnswer {
        fn signed_string(&self, hub_id: &str, request_id: &str, device_pubkey: &str) -> Option<String> {
            match self {
                MobilePollAnswer::Pending {} => None,
                MobilePollAnswer::Approved { device_id, .. } => Some(auth_mobile::pair_approved(hub_id, request_id, device_pubkey, device_id)),
                other => Some(auth_mobile::pair_final(hub_id, request_id, device_pubkey, other.state())),
            }
        }

        /// Hub side: the answer with `hub_sig` set (pending stays unsigned).
        pub fn signed(self, hub_key: &KeyPair, hub_id: &str, request_id: &str, device_pubkey: &str) -> MobilePollAnswer {
            let Some(msg) = self.signed_string(hub_id, request_id, device_pubkey) else { return self };
            let sig = Some(hub_key.sign(&msg));
            match self {
                MobilePollAnswer::Approved { device_id, scopes, expires_at, .. } => MobilePollAnswer::Approved { device_id, scopes, expires_at, hub_sig: sig },
                MobilePollAnswer::Denied { .. } => MobilePollAnswer::Denied { hub_sig: sig },
                MobilePollAnswer::Expired { .. } => MobilePollAnswer::Expired { hub_sig: sig },
                MobilePollAnswer::Claimed { .. } => MobilePollAnswer::Claimed { hub_sig: sig },
                p => p,
            }
        }

        /// App side: signed by the pinned Hub key (Ed25519) for this Hub, request and device key.
        /// `pending` never verifies.
        pub fn verify(&self, pinned_hub_pubkey: &str, hub_id: &str, request_id: &str, device_pubkey: &str) -> Result<(), AuthError> {
            let ids_ok = match self {
                MobilePollAnswer::Approved { device_id, .. } => ids::is_id(ids::IdKind::Device, device_id),
                _ => true,
            };
            let well_formed = ids_ok && ids::is_id(ids::IdKind::Hub, hub_id) && ids::is_id(ids::IdKind::PairingRequest, request_id) && auth_mobile::public_bytes(device_pubkey).is_some();
            if !well_formed {
                return Err(AuthError::BadSignature);
            }
            let msg = self.signed_string(hub_id, request_id, device_pubkey).ok_or(AuthError::BadSignature)?;
            auth::verify(pinned_hub_pubkey, &msg, self.hub_sig().ok_or(AuthError::BadSignature)?)
        }
    }

    impl MobileSelfRevoke {
        pub fn signed(device: &MobileKey, hub_id: &str, device_id: &str, now_ms: u64) -> MobileSelfRevoke {
            MobileSelfRevoke { device_id: device_id.to_owned(), ts: now_ms, sig: device.sign(&auth_mobile::self_revoke(hub_id, device_id, now_ms)) }
        }

        /// Hub side: signed by the device's key, fresh.
        pub fn verify(&self, device_pubkey: &str, hub_id: &str, now_ms: u64) -> Result<(), AuthError> {
            if !ids::is_id(ids::IdKind::Device, &self.device_id) {
                return Err(AuthError::BadSignature);
            }
            auth_mobile::verify(device_pubkey, &auth_mobile::self_revoke(hub_id, &self.device_id, self.ts), &self.sig)?;
            auth::check_ts(self.ts, now_ms, limits::AUTH_SKEW_MS)
        }
    }

    impl Credential {
        /// App side (tests and tools): the credential for one request.
        pub fn signed(device: &MobileKey, hub_id: &str, device_id: &str, method: &str, target: &str, body: &[u8], now_ms: u64) -> Credential {
            let nonce = auth::new_nonce();
            let sig = device.sign(&auth_mobile::request(hub_id, device_id, method, target, &ids::sha256_hex(body), now_ms, &nonce));
            Credential { device_id: device_id.to_owned(), ts: now_ms, nonce, sig }
        }

        /// Hub side: the credential signs this request (`method`, `target`, the body's hash) for
        /// this Hub with `device_pubkey`. Every part is checked for its format first, so none can
        /// hold the separator. The time window, single use of the nonce and the device's state
        /// are the Hub's checks.
        pub fn verify(&self, device_pubkey: &str, hub_id: &str, method: &str, target: &str, body_sha256_hex: &str) -> Result<(), AuthError> {
            let well_formed = ids::is_id(ids::IdKind::Hub, hub_id)
                && ids::is_id(ids::IdKind::Device, &self.device_id)
                && auth_mobile::is_method(method)
                && auth_mobile::is_target(target)
                && auth_mobile::is_sha256_hex(body_sha256_hex)
                && auth::is_nonce(&self.nonce);
            if !well_formed {
                return Err(AuthError::BadSignature);
            }
            auth_mobile::verify(device_pubkey, &auth_mobile::request(hub_id, &self.device_id, method, target, body_sha256_hex, self.ts, &self.nonce), &self.sig)
        }
    }

    impl MobileHelloAnswer {
        /// App side: the Hub it pinned signed this answer over the nonce the app just sent.
        pub fn verify(&self, pinned_hub_pubkey: &str, hub_id: &str, device_id: &str, nonce: &str) -> Result<(), AuthError> {
            let well_formed = self.hub_id == hub_id && self.device_id == device_id && ids::is_id(ids::IdKind::Hub, hub_id) && ids::is_id(ids::IdKind::Device, device_id) && auth::is_nonce(nonce);
            if !well_formed {
                return Err(AuthError::BadSignature);
            }
            auth::verify(pinned_hub_pubkey, &auth_mobile::hello(hub_id, device_id, nonce, self.ts), &self.hub_sig)
        }
    }
}

#[cfg(all(test, feature = "mobile"))]
mod tests {
    use super::*;
    use crate::auth::{self, KeyPair};
    use crate::auth_mobile::{self, MobileKey};
    use serde_json::json;

    fn hub_id() -> String {
        ids::encode_id(ids::IdKind::Hub, [1; 16])
    }

    fn pair_request(k: &MobileKey, now: u64) -> MobilePairRequest {
        MobilePairRequest::signed(k, &hub_id(), "k7qp2-m9xrd", now, "Tab A8\u{202E}", Form::Tablet, "14", "SM-X205", "0.10.0", MobileKeyStore::AndroidTee).unwrap()
    }

    #[test]
    fn a_pair_request_round_trips_signs_and_verifies() {
        let k = MobileKey::generate();
        let now = 1_800_000_000_000;
        let r = pair_request(&k, now);
        assert_eq!((r.code.as_str(), r.name.as_str()), ("K7QP2M9XRD", "Tab A8"));
        let wire = serde_json::to_value(&r).unwrap();
        assert_eq!((wire["form"].as_str(), wire["os"].as_str(), wire["key_store"].as_str()), (Some("tablet"), Some("android"), Some("android-tee")));
        let back: MobilePairRequest = serde_json::from_value(wire.clone()).unwrap();
        assert!(back.verify(&hub_id(), now + 5_000).is_ok());
        assert!(back.verify(&ids::encode_id(ids::IdKind::Hub, [2; 16]), now).is_err(), "another Hub");
        assert_eq!(back.verify(&hub_id(), now + 121_000), Err(auth::AuthError::Stale));
        let mut other_name = back.clone();
        other_name.name = "Mine".into();
        assert!(other_name.verify(&hub_id(), now).is_ok(), "the name is not signed (the owner may rename at approval)");
        let mut other_key = back.clone();
        other_key.pubkey = MobileKey::generate().public_b64u();
        assert!(other_key.verify(&hub_id(), now).is_err());
        let mut extra = wire.clone();
        extra["core"] = json!({"id": "x"});
        assert!(serde_json::from_value::<MobilePairRequest>(extra).is_err(), "unknown fields are refused");
        let mut software = wire;
        software["key_store"] = json!("file");
        assert!(serde_json::from_value::<MobilePairRequest>(software).is_err(), "only hardware-backed stores");
        // An Ed25519 key is not a mobile key.
        let mut ed = back;
        ed.pubkey = KeyPair::generate().0.public_b64u();
        assert!(ed.check().is_err() && ed.verify(&hub_id(), now).is_err());
    }

    #[test]
    fn polls_answers_and_self_revoke_are_bound() {
        let (hub, _) = KeyPair::generate();
        let k = MobileKey::generate();
        let now = 1_800_000_000_000;
        let req = ids::encode_id(ids::IdKind::PairingRequest, [3; 16]);
        let p = MobilePairPoll::signed(&k, &hub_id(), &req, now);
        assert!(p.verify(&k.public_b64u(), &hub_id(), &req, now).is_ok());
        assert!(p.verify(&k.public_b64u(), &hub_id(), &ids::encode_id(ids::IdKind::PairingRequest, [4; 16]), now).is_err());
        assert!(p.verify(&MobileKey::generate().public_b64u(), &hub_id(), &req, now).is_err());

        let device_id = ids::encode_id(ids::IdKind::Device, [5; 16]);
        let pk = k.public_b64u();
        let approved = MobilePollAnswer::Approved { device_id: device_id.clone(), scopes: vec![SCOPE.into()], expires_at: 9, hub_sig: None };
        assert!(approved.verify(&hub.public_b64u(), &hub_id(), &req, &pk).is_err(), "unsigned");
        let signed = approved.clone().signed(&hub, &hub_id(), &req, &pk);
        assert!(signed.verify(&hub.public_b64u(), &hub_id(), &req, &pk).is_ok());
        let back: MobilePollAnswer = serde_json::from_value(serde_json::to_value(&signed).unwrap()).unwrap();
        assert_eq!(back, signed);
        assert!(signed.verify(&KeyPair::generate().0.public_b64u(), &hub_id(), &req, &pk).is_err(), "another Hub key");
        assert!(signed.verify(&hub.public_b64u(), &hub_id(), &req, &MobileKey::generate().public_b64u()).is_err(), "another device key");
        if let MobilePollAnswer::Approved { hub_sig, .. } = &signed {
            let foreign = MobilePollAnswer::Approved { device_id: ids::encode_id(ids::IdKind::Device, [6; 16]), scopes: vec![], expires_at: 9, hub_sig: hub_sig.clone() };
            assert!(foreign.verify(&hub.public_b64u(), &hub_id(), &req, &pk).is_err(), "a foreign id with a copied signature");
            // A desktop approval's signature is over another string.
            let desktop = hub.sign(&auth::pair_approved(&hub_id(), &req, &pk, &device_id, &ids::encode_id(ids::IdKind::Machine, [7; 16])));
            let crossed = MobilePollAnswer::Approved { device_id: device_id.clone(), scopes: vec![], expires_at: 9, hub_sig: Some(desktop) };
            assert!(crossed.verify(&hub.public_b64u(), &hub_id(), &req, &pk).is_err());
        }
        for f in [MobilePollAnswer::Denied { hub_sig: None }, MobilePollAnswer::Expired { hub_sig: None }, MobilePollAnswer::Claimed { hub_sig: None }] {
            let s = f.clone().signed(&hub, &hub_id(), &req, &pk);
            assert!(s.verify(&hub.public_b64u(), &hub_id(), &req, &pk).is_ok(), "{}", s.state());
        }
        let pending = MobilePollAnswer::Pending {}.signed(&hub, &hub_id(), &req, &pk);
        assert!(pending.hub_sig().is_none() && pending.verify(&hub.public_b64u(), &hub_id(), &req, &pk).is_err());

        let s = MobileSelfRevoke::signed(&k, &hub_id(), &device_id, now);
        assert!(s.verify(&pk, &hub_id(), now).is_ok());
        assert!(s.verify(&MobileKey::generate().public_b64u(), &hub_id(), now).is_err());
        assert_eq!(s.verify(&pk, &hub_id(), now + 120_001), Err(auth::AuthError::Stale));
    }

    #[test]
    fn a_credential_signs_one_request_and_nothing_else() {
        let k = MobileKey::generate();
        let pk = k.public_b64u();
        let device_id = ids::encode_id(ids::IdKind::Device, [5; 16]);
        let body = br#"{"nonce":"x"}"#;
        let c = Credential::signed(&k, &hub_id(), &device_id, "POST", "/api/v2/mobile/hello", body, 1_800_000_000_000);
        let h = ids::sha256_hex(body);
        assert!(c.verify(&pk, &hub_id(), "POST", "/api/v2/mobile/hello", &h).is_ok());
        assert!(c.verify(&pk, &hub_id(), "GET", "/api/v2/mobile/hello", &h).is_err(), "another method");
        assert!(c.verify(&pk, &hub_id(), "POST", "/api/v2/mobile/hello?x=1", &h).is_err(), "another query");
        assert!(c.verify(&pk, &hub_id(), "POST", "/api/v2/mobile/reauth", &h).is_err(), "another route");
        assert!(c.verify(&pk, &hub_id(), "POST", "/api/v2/mobile/hello", &ids::sha256_hex(b"{}")).is_err(), "another body");
        assert!(c.verify(&pk, &ids::encode_id(ids::IdKind::Hub, [2; 16]), "POST", "/api/v2/mobile/hello", &h).is_err(), "another Hub");
        assert!(c.verify(&MobileKey::generate().public_b64u(), &hub_id(), "POST", "/api/v2/mobile/hello", &h).is_err(), "another key");
        for (what, other) in [
            ("ts", Credential { ts: c.ts + 1, ..c.clone() }),
            ("nonce", Credential { nonce: auth::new_nonce(), ..c.clone() }),
            ("device", Credential { device_id: ids::encode_id(ids::IdKind::Device, [6; 16]), ..c.clone() }),
        ] {
            assert!(other.verify(&pk, &hub_id(), "POST", "/api/v2/mobile/hello", &h).is_err(), "another {what}");
        }
        assert!(c.verify(&pk, &hub_id(), "POST", "/api/v2/mobile/hello\nx", &h).is_err());
        // The header form round-trips; anything else does not parse.
        let header = c.to_header();
        assert_eq!(Credential::parse(&header), Some(c.clone()));
        assert_eq!(Credential::parse(&header.replacen("Rea-Mobile", "rea-mobile", 1)), Some(c.clone()), "the scheme's case does not matter");
        assert!(Credential::is_scheme(&header) && Credential::is_scheme("REA-MOBILE x") && !Credential::is_scheme("Bearer x") && !Credential::is_scheme(""));
        let bad = [
            header.replacen("v=1", "v=2", 1),
            header.replacen("Rea-Mobile ", "Rea-Mobile  ", 1),
            header.replacen(",ts=", ", ts=", 1),
            header.replacen(",ts=", ",ts=0", 1),
            header.replacen(",ts=", ",ts=+", 1),
            format!("{header},extra=1"),
            format!("{header},"),
            header.replacen("device=dv_", "device=mc_", 1),
            header.replacen("Rea-Mobile", "Bearer", 1),
            header[..header.len() - 2].to_owned(),
            format!("Rea-Mobile v=1,ts={},device={},nonce={},sig={}", c.ts, c.device_id, c.nonce, c.sig),
            format!("{header}{}", "A".repeat(limits::MOBILE_CREDENTIAL_MAX)),
        ];
        for b in bad {
            assert_eq!(Credential::parse(&b), None, "{b}");
        }
    }

    #[test]
    fn a_hello_answer_proves_the_pinned_hub() {
        let (hub, _) = KeyPair::generate();
        let device_id = ids::encode_id(ids::IdKind::Device, [5; 16]);
        let nonce = auth::new_nonce();
        let ts = 1_800_000_000_000;
        let a = MobileHelloAnswer {
            hub_id: hub_id(),
            hub_name: "Hub".into(),
            hub_version: "0.10.0".into(),
            device_id: device_id.clone(),
            device_name: "Tab".into(),
            ts,
            hub_sig: hub.sign(&auth_mobile::hello(&hub_id(), &device_id, &nonce, ts)),
            expires_at: 1,
            reauth_until: 0,
        };
        assert!(a.verify(&hub.public_b64u(), &hub_id(), &device_id, &nonce).is_ok());
        assert!(a.verify(&hub.public_b64u(), &hub_id(), &device_id, &auth::new_nonce()).is_err(), "a recorded answer");
        assert!(a.verify(&KeyPair::generate().0.public_b64u(), &hub_id(), &device_id, &nonce).is_err(), "another Hub key");
        let moved = MobileHelloAnswer { ts: ts + 1, ..a.clone() };
        assert!(moved.verify(&hub.public_b64u(), &hub_id(), &device_id, &nonce).is_err());
    }
}
