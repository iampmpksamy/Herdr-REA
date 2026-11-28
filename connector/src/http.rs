//! The Hub URL and the connector's few REST calls (`GET /api/v2/hub`, pairing requests and polls,
//! self-revoke): a small HTTP/1.1 client over the same verified TLS connector the WebSocket link
//! uses ([`crate::tls`]). Requests never carry an Origin or a Cookie. Responses are capped at
//! 1 MiB and read with Content-Length, chunked encoding or until the server closes.
//!
//! A deviation from the contract's `ureq 3`: one TLS path for REST and the link, so `probe`
//! reports the very certificate the link trusts, with fewer dependencies.

use crate::tls::{self, PeerInfo};
use anyhow::{Context, Result, bail};
use rustls::ClientConfig;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;

/// A Hub base URL: `https://host[:port][/prefix]`, or `http://` to 127.0.0.1, ::1 or localhost
/// with `--allow-insecure-loopback` only. No user info, query or fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubUrl {
    pub tls: bool,
    /// As written in the URL (an IPv6 literal keeps its brackets).
    pub host: String,
    pub port: u16,
    /// The path prefix without a trailing '/' ("" for the root).
    pub base: String,
}

impl HubUrl {
    pub fn parse(s: &str, allow_insecure_loopback: bool) -> Result<HubUrl> {
        let s = s.trim();
        if s.len() > 2048 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
            bail!("the Hub URL is not a URL");
        }
        let (scheme, rest) = s.split_once("://").context("the Hub URL needs https://")?;
        let tls = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => bail!("the Hub URL must start with https://"),
        };
        if rest.contains(['?', '#', '@', '\\']) {
            bail!("the Hub URL must not hold user info, a query or a fragment");
        }
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (h, after) = v6.split_once(']').context("bad IPv6 host")?;
            if h.is_empty() || !h.bytes().all(|c| c.is_ascii_hexdigit() || c == b':' || c == b'.') {
                bail!("bad IPv6 host");
            }
            let port = match after.strip_prefix(':') {
                Some(p) => Some(p),
                None if after.is_empty() => None,
                None => bail!("bad Hub URL authority"),
            };
            (format!("[{}]", h.to_ascii_lowercase()), port)
        } else {
            let (h, p) = match authority.rsplit_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            };
            if h.is_empty() || h.len() > 253 || !h.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-') || h.starts_with(['.', '-']) {
                bail!("bad Hub host");
            }
            (h.to_ascii_lowercase(), p)
        };
        let port = match port {
            Some(p) => p.parse::<u16>().ok().filter(|p| *p != 0).context("bad Hub port")?,
            None if tls => 443,
            None => 80,
        };
        let base = path.trim_end_matches('/');
        if !base.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-' | b'_' | b'.' | b'~')) || base.split('/').any(|c| c == ".." || c == ".") || base.contains("//") {
            bail!("bad Hub URL path");
        }
        let url = HubUrl { tls, host, port, base: base.to_owned() };
        let plain_ok = allow_insecure_loopback && url.is_loopback();
        if !(tls || plain_ok) {
            bail!("plain http is only allowed to 127.0.0.1, ::1 or localhost with --allow-insecure-loopback");
        }
        Ok(url)
    }

    pub fn is_loopback(&self) -> bool {
        matches!(self.host.as_str(), "127.0.0.1" | "localhost" | "[::1]")
    }

    /// The host for a socket connect and TLS SNI (no brackets).
    pub fn host_for_connect(&self) -> &str {
        self.host.trim_start_matches('[').trim_end_matches(']')
    }

    /// `host[:port]` with the default port left out (the Host header).
    pub fn authority(&self) -> String {
        let default = if self.tls { 443 } else { 80 };
        if self.port == default { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }

    /// The request path for an API path (`/api/v2/hub`).
    pub fn path(&self, p: &str) -> String {
        format!("{}{p}", self.base)
    }

    /// The URL as stored in device.json and shown to people.
    pub fn canonical(&self) -> String {
        format!("{}://{}{}", if self.tls { "https" } else { "http" }, self.authority(), self.base)
    }

    /// The WebSocket URL of an API path.
    pub fn ws(&self, p: &str) -> String {
        format!("{}://{}{}", if self.tls { "wss" } else { "ws" }, self.authority(), self.path(p))
    }
}

/// One HTTP answer.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub peer: Option<PeerInfo>,
}

impl Response {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).context("the Hub answered something that is not the expected JSON")
    }

    /// The `{error:{code}}` of an error answer, if any.
    pub fn error_code(&self) -> Option<String> {
        serde_json::from_slice::<rea_protocol::wire_pairing::ApiError>(&self.body).ok().map(|e| rea_protocol::sanitize::display(&e.error.code, 64))
    }
}

fn header_ok(name: &str, value: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') && value.bytes().all(|c| c == b' ' || c.is_ascii_graphic())
}

/// One request on a fresh connection (`Connection: close`).
pub async fn request(url: &HubUrl, cfg: &Arc<ClientConfig>, method: &str, path: &str, body: Option<&[u8]>, extra: &[(&'static str, String)]) -> Result<Response> {
    tokio::time::timeout(REQUEST_TIMEOUT, request_inner(url, cfg, method, path, body, extra)).await.map_err(|_| anyhow::anyhow!("the Hub did not answer {method} {path} in time"))?
}

async fn request_inner(url: &HubUrl, cfg: &Arc<ClientConfig>, method: &str, path: &str, body: Option<&[u8]>, extra: &[(&'static str, String)]) -> Result<Response> {
    let (mut stream, peer) = tls::connect(url, cfg).await?;
    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: herdr-rea-connector/{}\r\nAccept: application/json\r\nConnection: close\r\n",
        url.path(path),
        url.authority(),
        crate::VERSION
    );
    for (k, v) in extra {
        if !header_ok(k, v) {
            bail!("a request header is not header-safe");
        }
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(b) = body {
        head.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if let Some(b) = body {
        stream.write_all(b).await?;
    }
    stream.flush().await?;
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 8192];
    let (status, chunked, length, head_len) = loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            bail!("the Hub closed the connection before answering");
        }
        buf.extend_from_slice(&tmp[..n]);
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut resp = httparse::Response::new(&mut headers);
        match resp.parse(&buf).context("the Hub answered something that is not HTTP")? {
            httparse::Status::Complete(len) => {
                let status = resp.code.context("no status")?;
                let mut chunked = false;
                let mut length = None;
                for h in resp.headers.iter() {
                    if h.name.eq_ignore_ascii_case("transfer-encoding") && String::from_utf8_lossy(h.value).to_ascii_lowercase().contains("chunked") {
                        chunked = true;
                    }
                    if h.name.eq_ignore_ascii_case("content-length") {
                        length = Some(std::str::from_utf8(h.value).ok().and_then(|v| v.trim().parse::<usize>().ok()).context("bad Content-Length")?);
                    }
                }
                break (status, chunked, length, len);
            }
            httparse::Status::Partial if buf.len() > MAX_HEAD => bail!("the Hub's answer headers are too large"),
            httparse::Status::Partial => {}
        }
    };
    let mut rest = buf.split_off(head_len);
    let body =if method == "HEAD" || status == 204 || status == 304 {
        Vec::new()
    } else if chunked {
        loop {
            if let Some(b) = decode_chunked(&rest)? {
                break b;
            }
            if rest.len() > MAX_BODY + MAX_HEAD {
                bail!("the Hub's answer is too large");
            }
            let n = stream.read(&mut tmp).await?;
            if n == 0 {
                bail!("the Hub closed the connection inside a chunked answer");
            }
            rest.extend_from_slice(&tmp[..n]);
        }
    } else if let Some(len) = length {
        if len > MAX_BODY {
            bail!("the Hub's answer is too large");
        }
        while rest.len() < len {
            let n = stream.read(&mut tmp).await?;
            if n == 0 {
                bail!("the Hub closed the connection early");
            }
            rest.extend_from_slice(&tmp[..n]);
        }
        rest.truncate(len);
        rest
    } else {
        loop {
            if rest.len() > MAX_BODY {
                bail!("the Hub's answer is too large");
            }
            match stream.read(&mut tmp).await {
                Ok(0) => break rest,
                Ok(n) => rest.extend_from_slice(&tmp[..n]),
                // A TLS peer that closes without close_notify: what we have is the body.
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break rest,
                Err(e) => return Err(e.into()),
            }
        }
    };
    let _ = stream_shutdown(stream).await;
    Ok(Response { status, body, peer })
}

async fn stream_shutdown(mut s: tls::Stream) -> std::io::Result<()> {
    s.shutdown().await
}

/// Decodes a complete chunked body; Ok(None) while more bytes are needed.
fn decode_chunked(mut b: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    loop {
        let Some(eol) = b.windows(2).position(|w| w == b"\r\n") else { return Ok(None) };
        let size_text = std::str::from_utf8(&b[..eol]).context("bad chunk size")?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16).context("bad chunk size")?;
        if size > MAX_BODY || out.len() + size > MAX_BODY {
            bail!("the Hub's answer is too large");
        }
        let data_start = eol + 2;
        if size == 0 {
            return Ok(Some(out));
        }
        if b.len() < data_start + size + 2 {
            return Ok(None);
        }
        out.extend_from_slice(&b[data_start..data_start + size]);
        b = &b[data_start + size + 2..];
    }
}

/// GET with a JSON answer.
pub async fn get(url: &HubUrl, cfg: &Arc<ClientConfig>, path: &str, extra: &[(&'static str, String)]) -> Result<Response> {
    request(url, cfg, "GET", path, None, extra).await
}

/// POST of a JSON body.
pub async fn post<T: Serialize>(url: &HubUrl, cfg: &Arc<ClientConfig>, path: &str, body: &T, extra: &[(&'static str, String)]) -> Result<Response> {
    let b = serde_json::to_vec(body)?;
    request(url, cfg, "POST", path, Some(&b), extra).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_urls_are_strict() {
        let u = HubUrl::parse("https://Hub.Example.com/", false).unwrap();
        assert_eq!((u.host.as_str(), u.port, u.base.as_str(), u.tls), ("hub.example.com", 443, "", true));
        assert_eq!(u.ws("/api/v2/connector"), "wss://hub.example.com/api/v2/connector");
        let u = HubUrl::parse("https://nas.lan:8443/rea", false).unwrap();
        assert_eq!((u.authority(), u.path("/api/v2/hub")), ("nas.lan:8443".to_owned(), "/rea/api/v2/hub".to_owned()));
        let u = HubUrl::parse("http://127.0.0.1:8792", true).unwrap();
        assert_eq!(u.ws("/api/v2/connector"), "ws://127.0.0.1:8792/api/v2/connector");
        let u = HubUrl::parse("https://[::1]:9/", false).unwrap();
        assert_eq!((u.host_for_connect(), u.authority()), ("::1", "[::1]:9".to_owned()));
        for bad in [
            "http://hub.example.com",
            "http://127.0.0.1:80",
            "ftp://x",
            "https://user:pw@hub",
            "https://hub/?q=1",
            "https://hub/#f",
            "https://hub/../x",
            "https://hub:0",
            "https://hub:99999",
            "https://-hub",
            "https://hub\u{202E}",
            "https://hub path",
            "https://",
            "hub.example.com",
        ] {
            assert!(HubUrl::parse(bad, false).is_err(), "{bad}");
        }
        assert!(HubUrl::parse("http://10.0.0.5:80", true).is_err(), "only loopback may be plain");
    }

    #[test]
    fn chunked_bodies_decode() {
        assert_eq!(decode_chunked(b"5\r\nhello\r\n6;x=y\r\n world\r\n0\r\n\r\n").unwrap().unwrap(), b"hello world");
        assert_eq!(decode_chunked(b"5\r\nhel").unwrap(), None);
        assert!(decode_chunked(b"zz\r\n").is_err());
        assert!(decode_chunked(b"fffffffff\r\n").is_err());
    }
}
