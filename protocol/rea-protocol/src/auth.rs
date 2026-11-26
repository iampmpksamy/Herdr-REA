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
}
