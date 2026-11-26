//! TLS to the Hub with a user-chosen CA file: the sandbox's internal CA (`scripts/m08-sandbox.sh
//! ca-init`, the same shape as Caddy's `tls internal`). Ignored by default:
//!
//! ```sh
//! M08_SANDBOX_ROOT=.tools/m08/s6 scripts/m08-sandbox.sh ca-init s6 > <scratch>/ca.json
//! M08_CA_JSON=<scratch>/ca.json cargo test --manifest-path connector/Cargo.toml --test tls_hub -- --ignored
//! ```
//!
//! An in-process HTTPS + WSS Hub on 127.0.0.1 serves the sandbox leaf. `probe` and the link's
//! dial verify it through the CA file (by IP and by name); the platform verifier (OS roots) and
//! a CA file without the sandbox CA refuse it. Verification is never skipped.

mod common;

use common::*;
use herdr_rea_connector::http::HubUrl;
use herdr_rea_connector::link::{self, Ended, LinkSettings};
use herdr_rea_connector::{pairing, tls};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::handshake::server::{Request as HsRequest, Response as HsResponse};

fn ca_json() -> Value {
    let p = std::env::var("M08_CA_JSON").expect("M08_CA_JSON names the output of m08-sandbox.sh ca-init");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn acceptor(ca: &Value) -> TlsAcceptor {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(ca["chain"].as_str().unwrap()).unwrap().map(Result::unwrap).collect();
    let key = PrivateKeyDer::from_pem_file(ca["key"].as_str().unwrap()).unwrap();
    let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    TlsAcceptor::from(Arc::new(cfg))
}

/// HTTPS: answers GET /api/v2/hub; counts completed TLS handshakes.
async fn rest_hub(ca: &Value, identity: Value) -> (u16, Arc<Mutex<u32>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let acc = acceptor(ca);
    let handshakes = Arc::new(Mutex::new(0u32));
    let h2 = handshakes.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let (acc, identity, h2) = (acc.clone(), identity.clone(), h2.clone());
            tokio::spawn(async move {
                let Ok(mut s) = acc.accept(tcp).await else { return };
                *h2.lock().unwrap() += 1;
                let mut buf = Vec::new();
                let mut tmp = [0u8; 2048];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = s.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let body = if head.starts_with("GET /api/v2/hub ") { identity.to_string() } else { "{}".into() };
                let status = if head.starts_with("GET /api/v2/hub ") { "200 OK" } else { "404 Not Found" };
                let resp = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (port, handshakes)
}

/// WSS: accepts one rea-connector.v1 upgrade on /api/v2/connector, records the request headers.
#[allow(clippy::result_large_err)]
async fn wss_hub(ca: &Value) -> (u16, Arc<Mutex<Vec<(String, String)>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let acc = acceptor(ca);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let (acc, s2) = (acc.clone(), s2.clone());
            tokio::spawn(async move {
                let Ok(tls) = acc.accept(tcp).await else { return };
                let cb = move |req: &HsRequest, mut resp: HsResponse| {
                    let mut h: Vec<(String, String)> = req.headers().iter().map(|(k, v)| (k.as_str().to_owned(), v.to_str().unwrap_or("").to_owned())).collect();
                    h.push((":path".into(), req.uri().path().to_owned()));
                    *s2.lock().unwrap() = h;
                    resp.headers_mut().insert("Sec-WebSocket-Protocol", "rea-connector.v1".parse().unwrap());
                    Ok(resp)
                };
                if let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tls, cb).await {
                    use futures_util::StreamExt;
                    while ws.next().await.is_some() {}
                }
            });
        }
    });
    (port, seen)
}

fn identity() -> Value {
    let (key, _) = rea_protocol::auth::KeyPair::generate();
    json!({"hub_id": rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Hub), "name": "Sandbox Hub", "version": "0.8.0", "hub_pubkey": key.public_b64u(),
           "hub_fpr": key.fingerprint(), "protocols": ["rea-connector.v1"], "connectors_enabled": true, "pairing_open": false, "server_time_ms": now()})
}

fn code(e: &anyhow::Error) -> String {
    pairing::code_of(e)
}

/// A PEM bundle that does not hold the sandbox CA: the system's own bundle, if it has one.
fn other_ca() -> Option<PathBuf> {
    ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt"].iter().map(PathBuf::from).find(|p| p.is_file())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs M08_CA_JSON from scripts/m08-sandbox.sh ca-init"]
async fn the_hub_certificate_is_verified_with_the_ca_file_and_refused_without_it() {
    let ca = ca_json();
    let ca_file = PathBuf::from(ca["ca"].as_str().unwrap());
    let id = identity();
    let (port, handshakes) = rest_hub(&ca, id.clone()).await;

    // probe with the CA file: by IP and by name.
    for host in ["127.0.0.1", "localhost"] {
        let v = pairing::probe(&format!("https://{host}:{port}"), Some(&ca_file), false).await.unwrap_or_else(|e| panic!("{host}: {e:#}"));
        assert_eq!(v["tls"]["verified"], true, "{v}");
        assert_eq!(v["tls"]["spki_sha256"], ca["spki_sha256"], "probe shows the pin of the very certificate it verified");
        assert!(v["tls"]["issuer"].as_str().unwrap().contains("HERDR REA M08 sandbox CA"), "{v}");
        assert_eq!(v["hub"]["hub_id"], id["hub_id"]);
        assert_eq!(v["compatible"], true);
    }
    assert_eq!(*handshakes.lock().unwrap(), 2);

    // The platform verifier (OS roots) does not know the sandbox CA: refused, no request sent.
    // Code `tls` (open item 13: the Ecosystem page names the CA file).
    let e = pairing::probe(&format!("https://127.0.0.1:{port}"), None, false).await.unwrap_err();
    assert_eq!(code(&e), "tls");
    assert!(format!("{e:#}").contains("TLS") && format!("{e:#}").contains("certificate"), "{e:#}");
    // Another CA bundle: refused too.
    if let Some(other) = other_ca() {
        let e = pairing::probe(&format!("https://127.0.0.1:{port}"), Some(&other), false).await.unwrap_err();
        assert_eq!(code(&e), "tls", "{e:#}");
    }
    // The name must match the certificate: a name outside its SANs is refused by the same client
    // configuration (reached on 127.0.0.1, presented as hub.example).
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let name = rustls::pki_types::ServerName::try_from("hub.example").unwrap();
    let r = tokio_rustls::TlsConnector::from(tls::client_config(Some(&ca_file)).unwrap()).connect(name, tcp).await;
    let Err(e) = r else { panic!("a name outside the certificate is refused") };
    let e = e.to_string();
    assert!(e.contains("not valid for name") || e.contains("NotValidForName"), "{e}");
    assert_eq!(*handshakes.lock().unwrap(), 2, "no refused handshake completed");
    // A missing CA file is refused before any connection, with code `tls` (open item 13).
    assert_eq!(code(&pairing::probe(&format!("https://127.0.0.1:{port}"), Some(Path::new("/nonexistent/ca.pem")), false).await.unwrap_err()), "tls");

    // The link dials WSS through the same verified TLS.
    let (wport, seen) = wss_hub(&ca).await;
    let settings = |cfg| LinkSettings { url: HubUrl::parse(&format!("https://localhost:{wport}"), false).unwrap(), tls: cfg, cf_access: None, session: "rea-m08-s6-t1".into() };
    let ws = link::dial(&settings(tls::client_config(Some(&ca_file)).unwrap())).await;
    assert!(ws.is_ok(), "{:?}", ws.as_ref().err());
    let h = seen.lock().unwrap().clone();
    assert!(h.iter().any(|(k, v)| k == ":path" && v == "/api/v2/connector"));
    assert!(h.iter().any(|(k, v)| k.eq_ignore_ascii_case("sec-websocket-protocol") && v == "rea-connector.v1"));
    assert!(h.iter().all(|(k, _)| !k.eq_ignore_ascii_case("origin") && !k.eq_ignore_ascii_case("cookie")));
    drop(ws);
    match link::dial(&settings(tls::client_config(None).unwrap())).await {
        Err(Ended::Tls { code, message }) => assert!(code == "tls" && message.contains("TLS"), "{code} {message}"),
        other => panic!("the platform verifier accepted the sandbox CA: {:?}", other.map(|_| ())),
    }
    println!("S6-EVIDENCE {}", json!({"tls_ca_file_verified": true, "by_ip_and_name": true, "platform_verifier_refused": true, "other_bundle_refused": other_ca().is_some(), "san_mismatch_refused": true, "wss_dial_verified": true, "codes": {"refused_certificate": "tls", "missing_ca_file": "tls"}}));
}
