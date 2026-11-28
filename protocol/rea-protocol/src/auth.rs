//! Ed25519 identities and the exact signed strings (feature `crypto`).
//!
//! Every signed string is its parts joined with `\n`; timestamps are decimal Unix ms; nonces,
//! public keys and signatures are b64u (base64url, no padding). Verification is strict
//! (`verify_strict`: no small-order keys, canonical signatures only).
//!
//! | string | signer | parts |
//! |---|---|---|
//! | [`challenge`] | Hub | `rea-connector.v1/challenge`, hub_id, hub_nonce, ts |
//! | [`proof`] | device | `rea-connector.v1/proof`, hub_id, hub_nonce, device_id, device_nonce, ts |
//! | [`welcome`] | Hub | `rea-connector.v1/welcome`, hub_id, device_nonce, session_id, machine_id |
//! | [`pair`] | device | `rea-pair.v1`, hub_id, hex(SHA-256(normalized code)), nonce, ts, pubkey |
//! | [`pair_poll`] | device | `rea-pair-poll.v1`, hub_id, request_id, ts |
//! | [`rotate`] | old and new device key | `rea-rotate.v1`, hub_id, device_id, new_pubkey, ts |
//! | [`self_revoke`] | device | `rea-self-revoke.v1`, hub_id, device_id, ts |
//! | [`revoked`] | Hub | `rea-connector.v1/revoked`, hub_id, device_id, device_nonce |
//! | [`pair_approved`] | Hub | `rea-pair-approved.v1`, hub_id, request_id, device pubkey, device_id, machine_id |
//! | [`pair_final`] | Hub | `rea-pair-final.v1`, hub_id, request_id, device pubkey, state |

use crate::{ids, limits};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

pub fn challenge(hub_id: &str, hub_nonce: &str, ts: u64) -> String {
    ["rea-connector.v1/challenge", hub_id, hub_nonce, &ts.to_string()].join("\n")
}

pub fn proof(hub_id: &str, hub_nonce: &str, device_id: &str, device_nonce: &str, ts: u64) -> String {
    ["rea-connector.v1/proof", hub_id, hub_nonce, device_id, device_nonce, &ts.to_string()].join("\n")
}

pub fn welcome(hub_id: &str, device_nonce: &str, session_id: &str, machine_id: &str) -> String {
    ["rea-connector.v1/welcome", hub_id, device_nonce, session_id, machine_id].join("\n")
}

/// `code_hash_hex` is [`ids::pairing_code_hash`] of the normalized code.
pub fn pair(hub_id: &str, code_hash_hex: &str, nonce: &str, ts: u64, pubkey: &str) -> String {
    ["rea-pair.v1", hub_id, code_hash_hex, nonce, &ts.to_string(), pubkey].join("\n")
}

pub fn pair_poll(hub_id: &str, request_id: &str, ts: u64) -> String {
    ["rea-pair-poll.v1", hub_id, request_id, &ts.to_string()].join("\n")
}

pub fn rotate(hub_id: &str, device_id: &str, new_pubkey: &str, ts: u64) -> String {
    ["rea-rotate.v1", hub_id, device_id, new_pubkey, &ts.to_string()].join("\n")
}

pub fn self_revoke(hub_id: &str, device_id: &str, ts: u64) -> String {
    ["rea-self-revoke.v1", hub_id, device_id, &ts.to_string()].join("\n")
}

/// The Hub's signed answer to the proof of a revoked device (amendment from the S6 review:
/// a bare close 4403 before the welcome proves nothing, so the connector keeps its keys).
pub fn revoked(hub_id: &str, device_id: &str, device_nonce: &str) -> String {
    ["rea-connector.v1/revoked", hub_id, device_id, device_nonce].join("\n")
}

/// The Hub's signature on a `200 approved` pairing poll answer (S7, open item S6R-11): binds the
/// approval to this Hub, this request, the requesting key and the ids the connector stores.
/// Ed25519 is deterministic, so a re-served approval carries the same signature.
pub fn pair_approved(hub_id: &str, request_id: &str, device_pubkey: &str, device_id: &str, machine_id: &str) -> String {
    ["rea-pair-approved.v1", hub_id, request_id, device_pubkey, device_id, machine_id].join("\n")
}

/// The Hub's signature on a final pairing poll answer (`denied`, `expired`, `claimed`), bound to
/// the request and its key: only a verified one lets the connector delete its pending key.
pub fn pair_final(hub_id: &str, request_id: &str, device_pubkey: &str, state: &str) -> String {
    ["rea-pair-final.v1", hub_id, request_id, device_pubkey, state].join("\n")
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("not a b64u Ed25519 public key")]
    BadKey,
    #[error("not a b64u Ed25519 signature")]
    BadSignatureEncoding,
    #[error("bad signature")]
    BadSignature,
    #[error("timestamp outside the allowed skew")]
    Stale,
}

/// A device or Hub signing key. The seed is zeroized on drop (ed25519-dalek `zeroize`).
pub struct KeyPair(SigningKey);

impl std::fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeyPair({})", self.fingerprint())
    }
}

impl KeyPair {
    /// From a stored 32-byte seed (OS keystore, hub.key).
    pub fn from_seed(seed: &[u8; 32]) -> KeyPair {
        KeyPair(SigningKey::from_bytes(seed))
    }

    /// A fresh key and its seed (to store in the keystore before anything is sent).
    pub fn generate() -> (KeyPair, [u8; 32]) {
        let mut seed = [0u8; 32];
        rand::fill(&mut seed[..]);
        (KeyPair::from_seed(&seed), seed)
    }

    pub fn public_bytes(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }

    /// b64u of the 32-byte public key (the wire form of `pubkey`).
    pub fn public_b64u(&self) -> String {
        ids::b64u_encode(&self.public_bytes())
    }

    /// fpr(pubkey): what both screens show at pairing.
    pub fn fingerprint(&self) -> String {
        ids::fingerprint(&self.public_bytes())
    }

    /// b64u of the 64-byte signature of `message`.
    pub fn sign(&self, message: &str) -> String {
        ids::b64u_encode(&self.0.sign(message.as_bytes()).to_bytes())
    }
}

pub fn parse_public(pubkey_b64u: &str) -> Result<VerifyingKey, AuthError> {
    let bytes: [u8; 32] = ids::b64u_decode_len(pubkey_b64u).ok_or(AuthError::BadKey)?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| AuthError::BadKey)
}

/// Verifies a b64u signature of `message` by a b64u public key.
pub fn verify(pubkey_b64u: &str, message: &str, sig_b64u: &str) -> Result<(), AuthError> {
    let key = parse_public(pubkey_b64u)?;
    let sig: [u8; 64] = ids::b64u_decode_len(sig_b64u).ok_or(AuthError::BadSignatureEncoding)?;
    key.verify_strict(message.as_bytes(), &Signature::from_bytes(&sig)).map_err(|_| AuthError::BadSignature)
}

/// A fresh 32-byte nonce, b64u.
pub fn new_nonce() -> String {
    let mut n = [0u8; limits::NONCE_BYTES];
    rand::fill(&mut n[..]);
    ids::b64u_encode(&n)
}

/// Whether a b64u nonce decodes to exactly 32 bytes.
pub fn is_nonce(s: &str) -> bool {
    ids::b64u_decode_len::<{ limits::NONCE_BYTES }>(s).is_some()
}

/// `|ts - now| <= skew`.
pub fn check_ts(ts: u64, now_ms: u64, skew_ms: u64) -> Result<(), AuthError> {
    if ts.abs_diff(now_ms) <= skew_ms { Ok(()) } else { Err(AuthError::Stale) }
}

// ---- typed handshake helpers --------------------------------------------------------------------
//
// The string builders above join their parts as given. These helpers check every part's format
// first (ids by kind, 32-byte nonces, the timestamp window), so a field can never contain the '\n'
// separator and split into two (review finding PR-30). Endpoints use these instead of calling
// `verify` on a hand-built string. A part that is not well formed fails like a bad signature.

use crate::wire_connector::{AuthChallenge, AuthProof, Welcome};

fn well_formed(ok: bool) -> Result<(), AuthError> {
    if ok { Ok(()) } else { Err(AuthError::BadSignature) }
}

/// Hub side: a fresh, signed auth.challenge.
pub fn sign_challenge(hub_key: &KeyPair, hub_id: &str, now_ms: u64) -> AuthChallenge {
    let hub_nonce = new_nonce();
    let hub_sig = hub_key.sign(&challenge(hub_id, &hub_nonce, now_ms));
    AuthChallenge { v: 1, hub_id: hub_id.to_owned(), hub_nonce, ts: now_ms, hub_sig }
}

/// Connector side: the challenge must name the pinned Hub, carry a 32-byte nonce and a timestamp
/// within [`limits::AUTH_SKEW_MS`] of `now_ms`, and be signed by the pinned Hub key. Any failure
/// means "server identity changed": the connector closes 4401 and sends nothing more.
pub fn verify_challenge(pinned_hub_id: &str, pinned_hub_pubkey: &str, c: &AuthChallenge, now_ms: u64) -> Result<(), AuthError> {
    well_formed(c.v == 1 && c.hub_id == pinned_hub_id && ids::is_id(ids::IdKind::Hub, &c.hub_id) && is_nonce(&c.hub_nonce))?;
    verify(pinned_hub_pubkey, &challenge(&c.hub_id, &c.hub_nonce, c.ts), &c.hub_sig)?;
    check_ts(c.ts, now_ms, limits::AUTH_SKEW_MS)
}

/// Connector side: the auth.proof answering a verified challenge (a fresh device_nonce, which
/// the welcome must then be bound to).
pub fn sign_proof(device_key: &KeyPair, hub_id: &str, hub_nonce: &str, device_id: &str, now_ms: u64) -> Result<AuthProof, AuthError> {
    well_formed(ids::is_id(ids::IdKind::Hub, hub_id) && is_nonce(hub_nonce) && ids::is_id(ids::IdKind::Device, device_id))?;
    let device_nonce = new_nonce();
    let sig = device_key.sign(&proof(hub_id, hub_nonce, device_id, &device_nonce, now_ms));
    Ok(AuthProof { device_id: device_id.to_owned(), device_nonce, ts: now_ms, sig })
}

/// Hub side: the proof must be well formed, within the timestamp window and signed by
/// `device_pubkey` over this socket's `hub_nonce`. (Single use, the 60 s nonce lifetime, revoked
/// and expired devices, and the previous key are the Hub's checks.)
pub fn verify_proof(device_pubkey: &str, hub_id: &str, hub_nonce: &str, p: &AuthProof, now_ms: u64) -> Result<(), AuthError> {
    well_formed(ids::is_id(ids::IdKind::Hub, hub_id) && is_nonce(hub_nonce) && ids::is_id(ids::IdKind::Device, &p.device_id) && is_nonce(&p.device_nonce))?;
    verify(device_pubkey, &proof(hub_id, hub_nonce, &p.device_id, &p.device_nonce, p.ts), &p.sig)?;
    check_ts(p.ts, now_ms, limits::AUTH_SKEW_MS)
}

/// Hub side: hub_sig2 over this connector's device_nonce.
pub fn sign_welcome(hub_key: &KeyPair, hub_id: &str, device_nonce: &str, session_id: &str, machine_id: &str) -> String {
    hub_key.sign(&welcome(hub_id, device_nonce, session_id, machine_id))
}

/// Connector side: the welcome must carry a connector session id and a machine id, and hub_sig2
/// must sign them together with this connector's own `device_nonce` (it binds the live Hub to
/// this handshake: a recorded welcome does not verify).
pub fn verify_welcome(pinned_hub_pubkey: &str, hub_id: &str, device_nonce: &str, w: &Welcome) -> Result<(), AuthError> {
    well_formed(ids::is_id(ids::IdKind::ConnectorSession, &w.session_id) && ids::is_id(ids::IdKind::Machine, &w.machine_id) && is_nonce(device_nonce))?;
    verify(pinned_hub_pubkey, &welcome(hub_id, device_nonce, &w.session_id, &w.machine_id), &w.hub_sig2)
}

/// Hub side: `{t:'revoked', sig}` answering the auth.proof of a revoked device, bound to that
/// proof's device_nonce (send it, then close 4403).
pub fn sign_revoked(hub_key: &KeyPair, hub_id: &str, device_id: &str, device_nonce: &str) -> String {
    hub_key.sign(&revoked(hub_id, device_id, device_nonce))
}

/// Connector side: a `revoked` before the welcome counts only when the pinned Hub signed it over
/// this connector's own device_nonce (a recorded or forged one does not verify).
pub fn verify_revoked(pinned_hub_pubkey: &str, hub_id: &str, device_id: &str, device_nonce: &str, sig: &str) -> Result<(), AuthError> {
    well_formed(ids::is_id(ids::IdKind::Hub, hub_id) && ids::is_id(ids::IdKind::Device, device_id) && is_nonce(device_nonce))?;
    verify(pinned_hub_pubkey, &revoked(hub_id, device_id, device_nonce), sig)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex32(s: &str) -> [u8; 32] {
        ids::hex_decode(s).unwrap().try_into().unwrap()
    }

    /// RFC 8032 section 7.1, TEST 1 and TEST 2.
    #[test]
    fn rfc8032_vectors() {
        let k = KeyPair::from_seed(&hex32("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"));
        assert_eq!(ids::hex_encode(&k.public_bytes()), "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let sig = k.0.sign(b"").to_bytes();
        assert_eq!(ids::hex_encode(&sig), "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
        let k2 = KeyPair::from_seed(&hex32("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb"));
        assert_eq!(ids::hex_encode(&k2.public_bytes()), "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
        let sig2 = k2.0.sign(&[0x72]).to_bytes();
        assert_eq!(ids::hex_encode(&sig2), "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00");
    }

    #[test]
    fn signed_strings_are_exact() {
        assert_eq!(challenge("hb_x", "Tm9uY2U", 1700000000000), "rea-connector.v1/challenge\nhb_x\nTm9uY2U\n1700000000000");
        assert_eq!(proof("hb_x", "hn", "dv_y", "dn", 5), "rea-connector.v1/proof\nhb_x\nhn\ndv_y\ndn\n5");
        assert_eq!(welcome("hb_x", "dn", "cs_z", "mc_m"), "rea-connector.v1/welcome\nhb_x\ndn\ncs_z\nmc_m");
        assert_eq!(pair("hb_x", "ab12", "n", 7, "pk"), "rea-pair.v1\nhb_x\nab12\nn\n7\npk");
        assert_eq!(pair_poll("hb_x", "pr_r", 8), "rea-pair-poll.v1\nhb_x\npr_r\n8");
        assert_eq!(rotate("hb_x", "dv_y", "npk", 9), "rea-rotate.v1\nhb_x\ndv_y\nnpk\n9");
        assert_eq!(self_revoke("hb_x", "dv_y", 10), "rea-self-revoke.v1\nhb_x\ndv_y\n10");
        assert_eq!(revoked("hb_x", "dv_y", "dn"), "rea-connector.v1/revoked\nhb_x\ndv_y\ndn");
        assert_eq!(pair_approved("hb_x", "pr_r", "pk", "dv_y", "mc_m"), "rea-pair-approved.v1\nhb_x\npr_r\npk\ndv_y\nmc_m");
        assert_eq!(pair_final("hb_x", "pr_r", "pk", "denied"), "rea-pair-final.v1\nhb_x\npr_r\npk\ndenied");
    }

    #[test]
    fn a_signed_revocation_is_bound_to_the_hub_device_and_nonce() {
        let hub_id = ids::encode_id(ids::IdKind::Hub, [3; 16]);
        let dev_id = ids::encode_id(ids::IdKind::Device, [4; 16]);
        let (hub, _) = KeyPair::generate();
        let nonce = new_nonce();
        let sig = sign_revoked(&hub, &hub_id, &dev_id, &nonce);
        assert!(verify_revoked(&hub.public_b64u(), &hub_id, &dev_id, &nonce, &sig).is_ok());
        assert!(verify_revoked(&hub.public_b64u(), &hub_id, &dev_id, &new_nonce(), &sig).is_err(), "another handshake");
        let (impostor, _) = KeyPair::generate();
        assert!(verify_revoked(&impostor.public_b64u(), &hub_id, &dev_id, &nonce, &sig).is_err(), "another Hub key");
        let other_dev = ids::encode_id(ids::IdKind::Device, [5; 16]);
        assert!(verify_revoked(&hub.public_b64u(), &hub_id, &other_dev, &nonce, &sig).is_err(), "another device");
        assert!(verify_revoked(&hub.public_b64u(), &hub_id, &dev_id, "a\nb", &sig).is_err());
    }

    #[test]
    fn sign_and_verify_reject_tampering_other_keys_and_bad_encodings() {
        let (dev, seed) = KeyPair::generate();
        assert_eq!(KeyPair::from_seed(&seed).public_b64u(), dev.public_b64u());
        let msg = proof("hb_x", &new_nonce(), "dv_y", &new_nonce(), 42);
        let sig = dev.sign(&msg);
        assert!(verify(&dev.public_b64u(), &msg, &sig).is_ok());
        assert_eq!(verify(&dev.public_b64u(), &format!("{msg}0"), &sig), Err(AuthError::BadSignature));
        let (other, _) = KeyPair::generate();
        assert_eq!(verify(&other.public_b64u(), &msg, &sig), Err(AuthError::BadSignature));
        assert_eq!(verify("short", &msg, &sig), Err(AuthError::BadKey));
        assert_eq!(verify(&dev.public_b64u(), &msg, &format!("{sig}A")), Err(AuthError::BadSignatureEncoding));
        // A small-order public key (the identity point) is refused by strict verification.
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert!(verify(&ids::b64u_encode(&identity), &msg, &sig).is_err());
        assert!(is_nonce(&new_nonce()) && !is_nonce("AAAA"));
        assert!(check_ts(1_000, 121_001, 120_000).is_err() && check_ts(1_000, 121_000, 120_000).is_ok() && check_ts(121_000, 1_000, 120_000).is_ok());
        assert!(dev.fingerprint().len() == 19 && format!("{dev:?}").starts_with("KeyPair("));
    }

    /// PR-30: the typed helpers check every part, so a '\n' inside a field never verifies.
    #[test]
    fn typed_handshake_helpers_check_formats_identity_and_binding() {
        let hub_id = ids::encode_id(ids::IdKind::Hub, [3; 16]);
        let dev_id = ids::encode_id(ids::IdKind::Device, [4; 16]);
        let (hub, _) = KeyPair::generate();
        let (dev, _) = KeyPair::generate();
        let now = 1_800_000_000_000;
        let c = sign_challenge(&hub, &hub_id, now);
        assert!(verify_challenge(&hub_id, &hub.public_b64u(), &c, now + 1_000).is_ok());
        let (impostor, _) = KeyPair::generate();
        assert_eq!(verify_challenge(&hub_id, &impostor.public_b64u(), &c, now), Err(AuthError::BadSignature), "another Hub key");
        let other_hub = ids::encode_id(ids::IdKind::Hub, [5; 16]);
        assert!(verify_challenge(&other_hub, &hub.public_b64u(), &c, now).is_err(), "another hub_id");
        assert_eq!(verify_challenge(&hub_id, &hub.public_b64u(), &c, now + 120_001), Err(AuthError::Stale));
        let split = AuthChallenge { hub_nonce: format!("{}\nx", c.hub_nonce), ..c.clone() };
        assert!(verify_challenge(&hub_id, &hub.public_b64u(), &split, now).is_err());

        let p = sign_proof(&dev, &hub_id, &c.hub_nonce, &dev_id, now).unwrap();
        assert!(verify_proof(&dev.public_b64u(), &hub_id, &c.hub_nonce, &p, now).is_ok());
        assert!(verify_proof(&dev.public_b64u(), &hub_id, &new_nonce(), &p, now).is_err(), "another socket's nonce");
        assert!(sign_proof(&dev, &hub_id, "a\nb", &dev_id, now).is_err());
        let bad = AuthProof { device_nonce: "a\nb".into(), ..p.clone() };
        assert!(verify_proof(&dev.public_b64u(), &hub_id, &c.hub_nonce, &bad, now).is_err());

        let session_id = ids::encode_id(ids::IdKind::ConnectorSession, [6; 16]);
        let machine_id = ids::encode_id(ids::IdKind::Machine, [7; 16]);
        let w = Welcome {
            session_id: session_id.clone(),
            machine_id: machine_id.clone(),
            hub_epoch: "1".into(),
            server_time_ms: now,
            heartbeat_ms: limits::HEARTBEAT_MS,
            limits: Default::default(),
            hub_sig2: sign_welcome(&hub, &hub_id, &p.device_nonce, &session_id, &machine_id),
        };
        assert!(verify_welcome(&hub.public_b64u(), &hub_id, &p.device_nonce, &w).is_ok());
        assert!(verify_welcome(&hub.public_b64u(), &hub_id, &new_nonce(), &w).is_err(), "a welcome bound to another nonce");
        assert!(verify_welcome(&impostor.public_b64u(), &hub_id, &p.device_nonce, &w).is_err());
        let odd = Welcome { machine_id: "mc_x\nmc_y".into(), ..w.clone() };
        assert!(verify_welcome(&hub.public_b64u(), &hub_id, &p.device_nonce, &odd).is_err());
    }
}
