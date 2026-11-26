//! Signature vectors for every signed string (feature `crypto`). Ed25519 is deterministic, so
//! fixtures/connector/auth-vectors.json pins the exact message bytes and signatures for
//! implementations in other languages; REA_PROTOCOL_BLESS=1 rewrites it.
#![cfg(feature = "crypto")]

use rea_protocol::auth::{self, AuthError, KeyPair};
use rea_protocol::ids;
use serde_json::{Value, json};
use std::path::PathBuf;

const HUB_SEED: [u8; 32] = [0x11; 32];
const DEVICE_SEED: [u8; 32] = [0x22; 32];
const NEXT_SEED: [u8; 32] = [0x33; 32];

fn vectors() -> Value {
    let hub = KeyPair::from_seed(&HUB_SEED);
    let dev = KeyPair::from_seed(&DEVICE_SEED);
    let next = KeyPair::from_seed(&NEXT_SEED);
    let hub_id = "hb_01hzx4p0a8m3k6r9t2w5y7z1c5";
    let device_id = "dv_01hzx4p0a8m3k6r9t2w5y7z1c4";
    let hub_nonce = ids::b64u_encode(&[0xa5; 32]);
    let device_nonce = ids::b64u_encode(&[0x5a; 32]);
    let code = ids::normalize_pairing_code("K7QP2-M9XRD").unwrap();
    let code_hash = ids::pairing_code_hash(&code);
    let ts = 1_764_000_000_000u64;
    let mut cases = vec![];
    let mut add = |name: &str, signer: &KeyPair, signer_name: &str, message: String| {
        cases.push(json!({"name": name, "signer": signer_name, "message": message, "sig": signer.sign(&message)}));
    };
    add("challenge", &hub, "hub", auth::challenge(hub_id, &hub_nonce, ts));
    add("proof", &dev, "device", auth::proof(hub_id, &hub_nonce, device_id, &device_nonce, ts + 1));
    add("welcome", &hub, "hub", auth::welcome(hub_id, &device_nonce, "cs_01hzx4p0a8m3k6r9t2w5y7z1c7", "mc_01hzx4p0a8m3k6r9t2w5y7z1c6"));
    add("pair", &dev, "device", auth::pair(hub_id, &code_hash, &device_nonce, ts, &dev.public_b64u()));
    add("pair_poll", &dev, "device", auth::pair_poll(hub_id, "pr_01hzx4p0a8m3k6r9t2w5y7z1c3", ts + 3000));
    add("rotate_old", &dev, "device", auth::rotate(hub_id, device_id, &next.public_b64u(), ts + 5));
    add("rotate_new", &next, "next", auth::rotate(hub_id, device_id, &next.public_b64u(), ts + 5));
    add("self_revoke", &dev, "device", auth::self_revoke(hub_id, device_id, ts + 9));
    json!({
        "note": "Ed25519 (RFC 8032) over the UTF-8 message; keys, nonces and signatures are base64url without padding.",
        "keys": {
            "hub": {"seed_hex": ids::hex_encode(&HUB_SEED), "pubkey": hub.public_b64u(), "fingerprint": hub.fingerprint()},
            "device": {"seed_hex": ids::hex_encode(&DEVICE_SEED), "pubkey": dev.public_b64u(), "fingerprint": dev.fingerprint()},
            "next": {"seed_hex": ids::hex_encode(&NEXT_SEED), "pubkey": next.public_b64u(), "fingerprint": next.fingerprint()}
        },
        "pairing_code": {"typed": "k7qp2-m9xrd", "normalized": code, "sha256_hex": code_hash},
        "cases": cases
    })
}

#[test]
fn signature_vectors_are_stable_and_verify() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/connector/auth-vectors.json");
    let made = vectors();
    if std::env::var_os("REA_PROTOCOL_BLESS").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&made).unwrap() + "\n").unwrap();
    }
    let committed: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(committed, made, "signed strings or signatures changed");
    let keys = &committed["keys"];
    for case in committed["cases"].as_array().unwrap() {
        let pk = keys[case["signer"].as_str().unwrap()]["pubkey"].as_str().unwrap();
        let (msg, sig) = (case["message"].as_str().unwrap(), case["sig"].as_str().unwrap());
        auth::verify(pk, msg, sig).unwrap_or_else(|e| panic!("{}: {e}", case["name"]));
        assert_eq!(auth::verify(pk, &msg.replacen('\n', "\n ", 1), sig), Err(AuthError::BadSignature), "{}", case["name"]);
        let other = if case["signer"] == "hub" { "device" } else { "hub" };
        assert_eq!(auth::verify(keys[other]["pubkey"].as_str().unwrap(), msg, sig), Err(AuthError::BadSignature));
    }
}

#[test]
fn a_welcome_bound_to_another_nonce_is_rejected() {
    let hub = KeyPair::from_seed(&HUB_SEED);
    let mine = auth::new_nonce();
    let sig2 = hub.sign(&auth::welcome("hb_x", &auth::new_nonce(), "cs_y", "mc_z"));
    assert_eq!(auth::verify(&hub.public_b64u(), &auth::welcome("hb_x", &mine, "cs_y", "mc_z"), &sig2), Err(AuthError::BadSignature));
}

#[test]
fn random_ids_and_codes_have_the_contract_formats() {
    for k in ids::IdKind::ALL {
        assert!(ids::is_id(k, &ids::new_id(k)));
    }
    let code = ids::new_pairing_code();
    assert!(ids::normalize_pairing_code(&code).is_some() && code.len() == 11);
    assert!(ids::is_new_workspace_id(ids::WorkspaceIdKind::Container, &ids::new_workspace_id(ids::WorkspaceIdKind::Container)));
    assert_ne!(ids::new_id(ids::IdKind::Op), ids::new_id(ids::IdKind::Op));
}
