//! TLS to the Hub: rustls (ring provider) with the platform verifier (the OS trust store), or with
//! exactly the CA certificates of a PEM file the user chose (a LAN Caddy CA, the sandbox CA).
//! Verification is never skipped. Plain TCP is used only for `http://` loopback URLs that
//! [`crate::http::HubUrl`] accepted with `--allow-insecure-loopback` (test sandboxes).
//!
//! The same connector serves the REST calls and the WebSocket link, so `probe` can show the
//! certificate the link will trust: issuer, subject, expiry and the SPKI SHA-256 (base64, the
//! `openssl ... | base64` pin format).

use crate::http::HubUrl;
use anyhow::{Context, Result, bail};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use rustls_pki_types::pem::PemObject;
use serde::Serialize;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A failed TLS handshake, with the CLI/status code the desktop's Ecosystem page reads (open
/// item 13): `tls` when the Hub's certificate was refused (an unknown issuer, a name it does not
/// cover, expired...) and `tls_failed` for any other handshake failure (no TLS on that port, a
/// protocol mismatch). A CA file that cannot be used is `tls` too ([`client_config`] errors).
#[derive(Debug)]
pub struct TlsFailure {
    pub certificate: bool,
    pub message: String,
}

impl TlsFailure {
    pub fn code(&self) -> &'static str {
        if self.certificate { "tls" } else { "tls_failed" }
    }

    /// Classifies the error of a TLS handshake (an io::Error that wraps the rustls error).
    fn of(e: &std::io::Error, authority: &str) -> TlsFailure {
        let inner = e.get_ref().and_then(|x| x.downcast_ref::<rustls::Error>());
        let certificate = match inner {
            Some(rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented | rustls::Error::InvalidCertRevocationList(_)) => true,
            Some(_) => false,
            None => e.to_string().to_ascii_lowercase().contains("certificate"),
        };
        TlsFailure { certificate, message: format!("TLS with {authority} failed: {e}") }
    }
}

impl std::fmt::Display for TlsFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TlsFailure {}

/// The code of a failed connection, if it failed in the TLS handshake (see [`TlsFailure`]).
pub fn failure_code(e: &anyhow::Error) -> Option<&'static str> {
    e.chain().find_map(|c| c.downcast_ref::<TlsFailure>()).map(TlsFailure::code)
}

/// The rustls client configuration: the platform verifier, or only the CA file's roots.
pub fn client_config(ca_file: Option<&Path>) -> Result<Arc<ClientConfig>> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().context("TLS protocol versions")?;
    let mut cfg = match ca_file {
        Some(path) => {
            let mut roots = RootCertStore::empty();
            let certs = CertificateDer::pem_file_iter(path).with_context(|| format!("cannot read the CA file {}", crate::paths::display_path(path)))?;
            for c in certs {
                let c = c.context("the CA file holds a malformed certificate")?;
                roots.add(c).context("the CA file holds an unusable certificate")?;
            }
            if roots.is_empty() {
                bail!("the CA file holds no certificate");
            }
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        None => {
            use rustls_platform_verifier::BuilderVerifierExt;
            builder.with_platform_verifier().context("the platform certificate verifier")?.with_no_client_auth()
        }
    };
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

/// What `probe` reports about the Hub's certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PeerInfo {
    pub verified: bool,
    pub issuer: String,
    pub subject: String,
    pub not_after: String,
    pub spki_sha256: String,
}

/// A connection to the Hub: TLS, or plain TCP to a loopback address.
pub enum Stream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

/// Connects to the Hub's host and port and, for https, completes a verified TLS handshake.
pub async fn connect(url: &HubUrl, cfg: &Arc<ClientConfig>) -> Result<(Stream, Option<PeerInfo>)> {
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((url.host_for_connect(), url.port)))
        .await
        .map_err(|_| anyhow::anyhow!("timed out connecting to {}", url.authority()))?
        .with_context(|| format!("cannot connect to {}", url.authority()))?;
    let _ = tcp.set_nodelay(true);
    if !url.tls {
        return Ok((Stream::Plain(tcp), None));
    }
    let name = ServerName::try_from(url.host_for_connect().to_owned()).context("the Hub host is not a valid TLS server name")?;
    let tls = tokio::time::timeout(CONNECT_TIMEOUT, tokio_rustls::TlsConnector::from(cfg.clone()).connect(name, tcp))
        .await
        .map_err(|_| anyhow::anyhow!("timed out in the TLS handshake with {}", url.authority()))?
        .map_err(|e| anyhow::Error::new(TlsFailure::of(&e, &url.authority())))?;
    let peer = tls.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| {
        let mut p = parse_certificate(c.as_ref()).unwrap_or_default();
        p.verified = true;
        p
    });
    Ok((Stream::Tls(Box::new(tls)), peer))
}

impl AsyncRead for Stream {
    fn poll_read(self: Pin<&mut Self>, cx: &mut TaskContext<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut TaskContext<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

// ---- a minimal DER reader for the certificate summary (display only; rustls verified it) ----

/// One TLV: (tag, content, the whole TLV, rest).
type Tlv<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);

fn tlv(b: &[u8]) -> Option<Tlv<'_>> {
    let tag = *b.first()?;
    let first = *b.get(1)? as usize;
    let (len, hdr) = if first < 0x80 {
        (first, 2)
    } else {
        let n = first & 0x7f;
        if n == 0 || n > 4 {
            return None;
        }
        let mut len = 0usize;
        for i in 0..n {
            len = len.checked_mul(256)? + *b.get(2 + i)? as usize;
        }
        (len, 2 + n)
    };
    let end = hdr.checked_add(len)?;
    if end > b.len() {
        return None;
    }
    Some((tag, &b[hdr..end], &b[..end], &b[end..]))
}

fn name_text(name: &[u8]) -> String {
    // Name ::= SEQUENCE OF RelativeDistinguishedName (SET OF AttributeTypeAndValue)
    let mut parts = Vec::new();
    let mut rest = name;
    while let Some((0x31, set, _, r)) = tlv(rest) {
        rest = r;
        let mut inner = set;
        while let Some((0x30, atv, _, r2)) = tlv(inner) {
            inner = r2;
            let Some((0x06, oid, _, after)) = tlv(atv) else { continue };
            let Some((stype, val, _, _)) = tlv(after) else { continue };
            let key = match oid {
                [0x55, 0x04, 0x03] => "CN",
                [0x55, 0x04, 0x0a] => "O",
                [0x55, 0x04, 0x0b] => "OU",
                [0x55, 0x04, 0x06] => "C",
                _ => continue,
            };
            let text = match stype {
                0x1e => String::from_utf16_lossy(&val.chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
                _ => String::from_utf8_lossy(val).into_owned(),
            };
            parts.push(format!("{key}={}", rea_protocol::sanitize::display(&text, 128)));
        }
    }
    parts.join(", ")
}

fn time_text(tag: u8, v: &[u8]) -> String {
    let s = String::from_utf8_lossy(v);
    let full = match tag {
        0x17 if s.len() >= 12 => {
            let yy: u32 = s[0..2].parse().unwrap_or(0);
            format!("{}{}", if yy >= 50 { 1900 + yy } else { 2000 + yy }, &s[2..])
        }
        0x18 => s.into_owned(),
        _ => return String::new(),
    };
    if full.len() < 14 || !full[..14].bytes().all(|c| c.is_ascii_digit()) {
        return String::new();
    }
    format!("{}-{}-{}T{}:{}:{}Z", &full[0..4], &full[4..6], &full[6..8], &full[8..10], &full[10..12], &full[12..14])
}

/// Standard base64 with padding (the pin format people compare with openssl output).
fn base64_std(data: &[u8]) -> String {
    let mut s: String = rea_protocol::ids::b64u_encode(data).chars().map(|c| match c {
        '-' => '+',
        '_' => '/',
        c => c,
    }).collect();
    while !s.len().is_multiple_of(4) {
        s.push('=');
    }
    s
}

/// Issuer, subject, notAfter and the SPKI SHA-256 of a DER certificate.
pub fn parse_certificate(der: &[u8]) -> Option<PeerInfo> {
    let (0x30, cert, _, _) = tlv(der)? else { return None };
    let (0x30, tbs, _, _) = tlv(cert)? else { return None };
    let mut rest = tbs;
    let (tag, _, _, r) = tlv(rest)?;
    if tag == 0xa0 {
        rest = r; // version
    }
    let (_, _, _, r) = tlv(rest)?; // serial
    let (_, _, _, r) = tlv(r)?; // signature algorithm
    let (_, issuer, _, r) = tlv(r)?;
    let (_, validity, _, r) = tlv(r)?;
    let (_, subject, _, r) = tlv(r)?;
    let (_, _, spki, _) = tlv(r)?;
    let (_, _, _, after_before) = tlv(validity)?;
    let (ntag, nval, _, _) = tlv(after_before)?;
    Some(PeerInfo {
        verified: false,
        issuer: name_text(issuer),
        subject: name_text(subject),
        not_after: time_text(ntag, nval),
        spki_sha256: base64_std(&rea_protocol::ids::sha256(spki)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Open item 13: a handshake with a port that does not speak TLS is `tls_failed`, a CA file
    /// that cannot be used `tls` (a refused certificate is `tls` too: connector/tests/tls_hub.rs).
    #[tokio::test]
    async fn handshake_failures_carry_their_code() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                use tokio::io::AsyncWriteExt;
                let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            }
        });
        let url = HubUrl::parse(&format!("https://127.0.0.1:{port}"), false).unwrap();
        let e = connect(&url, &client_config(None).unwrap()).await.err().expect("no TLS there");
        assert_eq!(failure_code(&e), Some("tls_failed"), "{e:#}");
        assert!(format!("{e:#}").starts_with("TLS with 127.0.0.1:"), "{e:#}");
        let refused = TlsFailure::of(&std::io::Error::new(std::io::ErrorKind::InvalidData, rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer)), "h");
        assert_eq!(refused.code(), "tls");
        let missing = std::env::temp_dir().join("rea-no-such-ca.pem");
        assert!(client_config(Some(&missing)).is_err());
        // Not a TLS failure: nothing listens there.
        drop(e);
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cport = closed.local_addr().unwrap().port();
        drop(closed);
        let e = connect(&HubUrl::parse(&format!("https://127.0.0.1:{cport}"), false).unwrap(), &client_config(None).unwrap()).await.err().expect("nothing there");
        assert_eq!(failure_code(&e), None, "{e:#}");
    }

    #[test]
    fn malformed_der_never_panics() {
        for b in [&[][..], &[0x30], &[0x30, 0x85, 1, 2, 3, 4, 5], &[0x30, 0x82, 0xff, 0xff], &[0x30, 0x03, 0x30, 0x01, 0x00]] {
            assert!(parse_certificate(b).is_none());
        }
        assert_eq!(time_text(0x17, b"261128090000Z"), "2026-11-28T09:00:00Z");
        assert_eq!(time_text(0x18, b"20500101000000Z"), "2050-01-01T00:00:00Z");
        assert_eq!(time_text(0x17, b"xx"), "");
        assert_eq!(base64_std(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn a_missing_or_empty_ca_file_is_refused() {
        let _ = rustls::crypto::ring::default_provider();
        assert!(client_config(Some(Path::new("/nonexistent/rea-ca.pem"))).is_err());
        let p = std::env::temp_dir().join(format!("rea-empty-{}.pem", crate::paths::random_hex(4)));
        std::fs::write(&p, "not a pem").unwrap();
        assert!(client_config(Some(&p)).is_err());
        std::fs::remove_file(&p).unwrap();
    }
}
