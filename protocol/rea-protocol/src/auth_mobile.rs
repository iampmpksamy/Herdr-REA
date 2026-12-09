//! Mobile devices (M10, ADR-21; feature `mobile`): ECDSA P-256 signatures of phones, tablets and
//! watches, and the exact signed strings of `rea-mobile.v1`.
//!
//! A mobile key lives in Android Keystore and cannot leave the device. On the wire its public key
//! is the 65-byte uncompressed point (`04 || X || Y`) and a signature is the 64-byte `r || s`,
//! both b64u. The compressed point and DER signatures are refused, so one key has one encoding
//! (the Hub's `pubkey UNIQUE` relies on it). A high `s` is accepted: Android Keystore does not
//! normalize it, and a second encoding of a signature gains nothing (a request is accepted once
//! by its nonce, which the signature covers).
//!
//! Every signed string is its parts joined with `\n`, as in [`crate::auth`]. The prefixes differ
//! from the desktop strings, so a signature never means two things.
//!
//! | string | signer | parts |
//! |---|---|---|
//! | [`pair`] | device (P-256) | `rea-mobile-pair.v1`, hub_id, hex(SHA-256(normalized code)), nonce, ts, pubkey |
//! | [`pair_poll`] | device | `rea-mobile-pair-poll.v1`, hub_id, request_id, ts |
//! | [`request`] | device | `rea-mobile-req.v1`, hub_id, device_id, METHOD, path and query, hex(SHA-256(body)), ts, nonce |
//! | [`self_revoke`] | device | `rea-mobile-self-revoke.v1`, hub_id, device_id, ts |
//! | [`pair_approved`] | Hub (Ed25519) | `rea-mobile-pair-approved.v1`, hub_id, request_id, device pubkey, device_id |
//! | [`pair_final`] | Hub | `rea-mobile-pair-final.v1`, hub_id, request_id, device pubkey, state |
//! | [`hello`] | Hub | `rea-mobile-hello.v1`, hub_id, device_id, nonce, ts |

use crate::auth::AuthError;
use crate::{ids, limits};
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};

/// `code_hash_hex` is [`ids::pairing_code_hash`] of the normalized code.
pub fn pair(hub_id: &str, code_hash_hex: &str, nonce: &str, ts: u64, pubkey: &str) -> String {
    ["rea-mobile-pair.v1", hub_id, code_hash_hex, nonce, &ts.to_string(), pubkey].join("\n")
}

pub fn pair_poll(hub_id: &str, request_id: &str, ts: u64) -> String {
    ["rea-mobile-pair-poll.v1", hub_id, request_id, &ts.to_string()].join("\n")
}

/// One API request or WebSocket upgrade. `target` is the path and query exactly as sent on the
/// request line; `body_sha256_hex` is of the body as sent (of nothing for a request without one).
pub fn request(hub_id: &str, device_id: &str, method: &str, target: &str, body_sha256_hex: &str, ts: u64, nonce: &str) -> String {
    ["rea-mobile-req.v1", hub_id, device_id, method, target, body_sha256_hex, &ts.to_string(), nonce].join("\n")
}

pub fn self_revoke(hub_id: &str, device_id: &str, ts: u64) -> String {
    ["rea-mobile-self-revoke.v1", hub_id, device_id, &ts.to_string()].join("\n")
}

/// The Hub's signature on an `approved` pairing poll answer: this Hub, this request, the
/// requesting key and the device id the app stores.
pub fn pair_approved(hub_id: &str, request_id: &str, device_pubkey: &str, device_id: &str) -> String {
    ["rea-mobile-pair-approved.v1", hub_id, request_id, device_pubkey, device_id].join("\n")
}

/// The Hub's signature on a final pairing poll answer (`denied`, `expired`, `claimed`).
pub fn pair_final(hub_id: &str, request_id: &str, device_pubkey: &str, state: &str) -> String {
    ["rea-mobile-pair-final.v1", hub_id, request_id, device_pubkey, state].join("\n")
}

/// The Hub's proof of identity to a paired device, over the device's fresh nonce.
pub fn hello(hub_id: &str, device_id: &str, nonce: &str, ts: u64) -> String {
    ["rea-mobile-hello.v1", hub_id, device_id, nonce, &ts.to_string()].join("\n")
}

/// The 65 bytes of a b64u public key: an uncompressed point (`04`), nothing else.
pub fn public_bytes(pubkey_b64u: &str) -> Option<[u8; limits::MOBILE_PUBKEY_BYTES]> {
    ids::b64u_decode_len::<{ limits::MOBILE_PUBKEY_BYTES }>(pubkey_b64u).filter(|b| b[0] == 4)
}

pub fn parse_public(pubkey_b64u: &str) -> Result<VerifyingKey, AuthError> {
    let bytes = public_bytes(pubkey_b64u).ok_or(AuthError::BadKey)?;
    // Refuses a point that is not on the curve (and the identity, which has no such encoding).
    VerifyingKey::from_sec1_bytes(&bytes).map_err(|_| AuthError::BadKey)
}

/// Verifies a b64u `r || s` signature (ECDSA P-256 with SHA-256) of `message` by a b64u public key.
pub fn verify(pubkey_b64u: &str, message: &str, sig_b64u: &str) -> Result<(), AuthError> {
    let key = parse_public(pubkey_b64u)?;
    let raw: [u8; limits::MOBILE_SIG_BYTES] = ids::b64u_decode_len(sig_b64u).ok_or(AuthError::BadSignatureEncoding)?;
    // Refuses r or s of zero or not below the group order.
    let sig = Signature::from_slice(&raw).map_err(|_| AuthError::BadSignatureEncoding)?;
    key.verify(message.as_bytes(), &sig).map_err(|_| AuthError::BadSignature)
}

/// Whether `method` is one a mobile request may sign.
pub fn is_method(method: &str) -> bool {
    matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE")
}

/// Whether `target` can be a signed path and query: starts with `/`, printable ASCII without
/// spaces (so it cannot hold the `\n` separator), within the length limit.
pub fn is_target(target: &str) -> bool {
    target.starts_with('/') && target.len() <= limits::MOBILE_TARGET_MAX && target.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// Whether `s` is the hex of a SHA-256 digest (64 lowercase hex characters).
pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// A P-256 key pair in memory: for tests and tools that play a phone. A real phone's key is in
/// Android Keystore and never in a process.
pub struct MobileKey(SigningKey);

impl std::fmt::Debug for MobileKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MobileKey({})", self.fingerprint())
    }
}

impl MobileKey {
    pub fn generate() -> MobileKey {
        loop {
            let mut secret = [0u8; 32];
            rand::fill(&mut secret[..]);
            // A scalar of zero or not below the group order is refused (about 2^-32 of draws).
            if let Ok(k) = SigningKey::from_slice(&secret) {
                return MobileKey(k);
            }
        }
    }

    /// The uncompressed point, 65 bytes.
    pub fn public_bytes(&self) -> [u8; limits::MOBILE_PUBKEY_BYTES] {
        let p = self.0.verifying_key().to_sec1_point(false);
        p.as_bytes().try_into().expect("an uncompressed P-256 point is 65 bytes")
    }

    pub fn public_b64u(&self) -> String {
        ids::b64u_encode(&self.public_bytes())
    }

    /// fpr(pubkey): what the phone and the web app show at pairing.
    pub fn fingerprint(&self) -> String {
        ids::fingerprint(&self.public_bytes())
    }

    /// b64u of the 64-byte `r || s` signature of `message`.
    pub fn sign(&self, message: &str) -> String {
        let sig: Signature = self.0.sign(message.as_bytes());
        ids::b64u_encode(&sig.to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_strings_are_exact() {
        assert_eq!(pair("hb_x", "ab12", "n", 7, "pk"), "rea-mobile-pair.v1\nhb_x\nab12\nn\n7\npk");
        assert_eq!(pair_poll("hb_x", "pr_r", 8), "rea-mobile-pair-poll.v1\nhb_x\npr_r\n8");
        assert_eq!(request("hb_x", "dv_y", "GET", "/api/v2/machines?x=1", "e3b0", 9, "n"), "rea-mobile-req.v1\nhb_x\ndv_y\nGET\n/api/v2/machines?x=1\ne3b0\n9\nn");
        assert_eq!(self_revoke("hb_x", "dv_y", 10), "rea-mobile-self-revoke.v1\nhb_x\ndv_y\n10");
        assert_eq!(pair_approved("hb_x", "pr_r", "pk", "dv_y"), "rea-mobile-pair-approved.v1\nhb_x\npr_r\npk\ndv_y");
        assert_eq!(pair_final("hb_x", "pr_r", "pk", "denied"), "rea-mobile-pair-final.v1\nhb_x\npr_r\npk\ndenied");
        assert_eq!(hello("hb_x", "dv_y", "n", 11), "rea-mobile-hello.v1\nhb_x\ndv_y\nn\n11");
    }

    /// RFC 6979 A.2.5 (P-256, SHA-256, message "sample"): the public key and a signature a
    /// conforming signer produces must verify, in the wire encodings.
    #[test]
    fn rfc6979_p256_sha256_vector_verifies() {
        let x = "60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb6";
        let y = "7903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299";
        let r = "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716";
        let s = "f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8";
        let mut point = vec![4u8];
        point.extend(ids::hex_decode(x).unwrap());
        point.extend(ids::hex_decode(y).unwrap());
        let mut sig = ids::hex_decode(r).unwrap();
        sig.extend(ids::hex_decode(s).unwrap());
        let (pk, sig) = (ids::b64u_encode(&point), ids::b64u_encode(&sig));
        assert_eq!(verify(&pk, "sample", &sig), Ok(()));
        assert_eq!(verify(&pk, "sample.", &sig), Err(AuthError::BadSignature));
    }

    #[test]
    fn verify_refuses_tampering_other_keys_and_other_encodings() {
        let k = MobileKey::generate();
        let msg = request("hb_x", "dv_y", "POST", "/api/v2/mobile/hello", &ids::sha256_hex(b"{}"), 42, "n");
        let sig = k.sign(&msg);
        assert_eq!(verify(&k.public_b64u(), &msg, &sig), Ok(()));
        assert_eq!(verify(&k.public_b64u(), &format!("{msg}0"), &sig), Err(AuthError::BadSignature));
        assert_eq!(verify(&MobileKey::generate().public_b64u(), &msg, &sig), Err(AuthError::BadSignature));
        // A high-s twin of the signature also verifies (Android Keystore may produce either).
        let raw: [u8; 64] = ids::b64u_decode_len(&sig).unwrap();
        let parsed = Signature::from_slice(&raw).unwrap();
        let twin = Signature::from_scalars(parsed.r(), -*parsed.s()).unwrap();
        assert_eq!(verify(&k.public_b64u(), &msg, &ids::b64u_encode(&twin.to_bytes())), Ok(()));
        // Encodings: only the 65-byte uncompressed point and the 64-byte r || s.
        let compressed = k.0.verifying_key().to_sec1_point(true);
        assert_eq!(verify(&ids::b64u_encode(compressed.as_bytes()), &msg, &sig), Err(AuthError::BadKey));
        let mut hybrid = k.public_bytes();
        hybrid[0] = 6;
        assert_eq!(verify(&ids::b64u_encode(&hybrid), &msg, &sig), Err(AuthError::BadKey));
        let mut off_curve = k.public_bytes();
        off_curve[64] ^= 1;
        assert_eq!(verify(&ids::b64u_encode(&off_curve), &msg, &sig), Err(AuthError::BadKey));
        assert_eq!(verify(&ids::b64u_encode(&[0u8; 32]), &msg, &sig), Err(AuthError::BadKey), "an Ed25519-sized key");
        assert_eq!(verify(&k.public_b64u(), &msg, &ids::b64u_encode(parsed.to_der().as_bytes())), Err(AuthError::BadSignatureEncoding), "DER");
        assert_eq!(verify(&k.public_b64u(), &msg, &ids::b64u_encode(&[0u8; 64])), Err(AuthError::BadSignatureEncoding), "r = s = 0");
        assert!(k.fingerprint().len() == 19 && format!("{k:?}").starts_with("MobileKey("));
    }

    /// An Ed25519 device key and signature never pass as a mobile credential, nor the reverse.
    #[test]
    fn desktop_and_mobile_credentials_do_not_cross() {
        let (desktop, _) = crate::auth::KeyPair::generate();
        let phone = MobileKey::generate();
        let msg = request("hb_x", "dv_y", "GET", "/api/v2/machines", &ids::sha256_hex(b""), 1, "n");
        assert!(verify(&desktop.public_b64u(), &msg, &desktop.sign(&msg)).is_err());
        assert!(crate::auth::verify(&phone.public_b64u(), &msg, &phone.sign(&msg)).is_err());
        assert!(crate::auth::verify(&desktop.public_b64u(), &msg, &phone.sign(&msg)).is_err());
    }

    #[test]
    fn methods_targets_and_hashes_are_checked() {
        assert!(is_method("GET") && is_method("DELETE") && !is_method("get") && !is_method("CONNECT") && !is_method("GET\nx"));
        assert!(is_target("/api/v2/machines?machine=mc_x&a=%20b"));
        for bad in ["", "api/v2", "/a b", "/a\nb", "/a\tb", "/é", "/a\u{7f}"] {
            assert!(!is_target(bad), "{bad:?}");
        }
        assert!(!is_target(&format!("/{}", "a".repeat(limits::MOBILE_TARGET_MAX))));
        assert!(is_sha256_hex(&ids::sha256_hex(b"")) && !is_sha256_hex("E3B0") && !is_sha256_hex(&"g".repeat(64)));
    }
}
