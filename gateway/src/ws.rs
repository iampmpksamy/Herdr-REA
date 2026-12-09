//! Terminal WebSocket, protocol `rea-terminal.v1` (docs/PROTOCOL-SPECIFICATION.md), kept for M07
//! clients next to `rea-terminal.v2` (attach_v2.rs).
//!
//! Server → browser: binary = terminal output bytes (UTF-8 may split across messages; the
//! browser terminal decodes streams), text = JSON control (`hello`, `exit`, `lost`, `control`,
//! `pong`, `error`). Browser → server: binary = typed bytes (controller only), text = JSON
//! (`resize`, `ping`). Closing the socket detaches; the program keeps running. Input is never
//! buffered for later delivery: anything sent while disconnected is simply not sent.
//!
//! M08 (slice S5): who controls is decided by the Hub's LeaseBook (leases.rs) on `rea.control`,
//! keyed by the canonical `(core_id, tN)` from `terminal.get`, not by the address typed. M07 kept
//! its own map keyed by that address, so `/attach/t3` and `/attach/<name of t3>` both controlled
//! the same terminal (the alias bypass); now they are one terminal, and v1 and v2 clients share
//! one lease. v1 behaviour is unchanged otherwise: the first viewer controls, `mode=take` moves
//! control (the old controller gets `control` and close 4001), `mode=observe` watches, and a
//! v1 controller's lease ends when its socket closes (and one a crashed Hub left is removed by
//! the next Hub process: leases.rs). The session is re-checked every 30 s with the same guard as
//! the upgrade (Origin included: the M07 tick re-checked only the session, through a separate
//! first-match cookie parser); the re-check refreshes the session's idle clock only when input was
//! typed since the last one (an open page alone is not activity, TM-12).

use crate::api::{self, err, valid_address};
use crate::attach_v2::Target;
use crate::core::{AttachOpts, Stream};
use crate::endpoint::{self, LocalEndpoint};
use crate::leases::{self, ClientIdent, Want};
use crate::{AppState, proxy};
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rea_protocol::wire_connector::StreamMode;
use rea_protocol::{ids, sanitize};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub const PROTOCOL: &str = "rea-terminal.v1";
const MAX_MESSAGE: usize = 64 * 1024;
const HISTORY: u32 = 2000;
/// Close codes the browser acts on.
const CLOSE_AUTH: u16 = 4401;
const CLOSE_EXIT: u16 = 4000;

/// How many terminal sockets (v1 and v2) are open, and the limit on them.
pub struct Terminals {
    limit: Arc<Semaphore>,
    max: usize,
    open: Arc<AtomicUsize>,
}

/// Counts one open terminal socket until dropped.
pub struct OpenGuard(Arc<AtomicUsize>);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Terminals {
    pub fn new(max: usize) -> Self {
        Terminals { limit: Arc::new(Semaphore::new(max)), max, open: Arc::new(AtomicUsize::new(0)) }
    }

    pub fn in_use(&self) -> usize {
        self.open.load(Ordering::Relaxed).min(self.max)
    }

    pub fn limit(&self) -> Arc<Semaphore> {
        self.limit.clone()
    }

    pub fn opened(&self) -> OpenGuard {
        self.open.fetch_add(1, Ordering::Relaxed);
        OpenGuard(self.open.clone())
    }
}

/// The socket's upgrade guard again, for the 30 s re-check: no device credential, the exact
/// Origin, and the same live session (the same cookie parser as the upgrade). Revoked, expired
/// and idle sessions fail it. Only `active` (input was typed since the last re-check) refreshes
/// the session's idle clock: an open page by itself never keeps a session alive (TM-12).
pub fn still_valid(st: &AppState, headers: &HeaderMap, session_id: &str, active: bool) -> bool {
    // M10: a mobile device's socket (its upgrade was a verified signed request) stays while its
    // device is live; it has no cookie session and no Origin.
    if let Some(ok) = crate::mobile::socket_still_valid(st, headers, session_id) {
        return ok;
    }
    if api::device_credential(headers) || !api::origin_ok(st, headers) {
        return false;
    }
    let s = if active { api::session(st, headers) } else { api::session_peek(st, headers) };
    s.is_ok_and(|s| s.id == session_id)
}

/// A short label for a lease holder from the browser's User-Agent ("Firefox · Linux").
pub fn client_label(headers: &HeaderMap, v1: bool) -> String {
    // M10: a phone or tablet is labelled by its device name ("Tab A8 · tablet").
    if let Some(l) = crate::mobile::label(headers) {
        return l;
    }
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    let browser = [("Edg/", "Edge"), ("Firefox/", "Firefox"), ("Chrome/", "Chrome"), ("Safari/", "Safari"), ("node", "Node")].iter().find(|(k, _)| ua.contains(k)).map(|(_, n)| *n).unwrap_or("Browser");
    let os = [("Android", "Android"), ("iPhone", "iPhone"), ("iPad", "iPad"), ("Windows", "Windows"), ("Mac OS X", "macOS"), ("Linux", "Linux")].iter().find(|(k, _)| ua.contains(k)).map(|(_, n)| *n);
    let mut label = match os {
        Some(os) => format!("{browser} · {os}"),
        None => browser.to_owned(),
    };
    if v1 {
        label.push_str(" (v1)");
    }
    sanitize::holder_label(&label)
}

#[derive(Deserialize)]
pub struct AttachQ {
    cols: Option<u16>,
    rows: Option<u16>,
    /// "observe": watch only; "take": become the controller, moving the current one to watching.
    mode: Option<String>,
    /// Back after a dropped connection (the core keeps the size until this viewer is active).
    resumed: Option<bool>,
}

pub async fn attach(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(address): Path<String>, Query(q): Query<AttachQ>, ws: WebSocketUpgrade) -> Response {
    // A cross-site page can open a WebSocket with the person's cookie: the Origin must be ours.
    if !api::origin_ok(&st, &headers) {
        return err(StatusCode::FORBIDDEN, "bad_origin", "WebSocket from an origin this gateway does not serve").into_response();
    }
    let session = match api::session(&st, &headers) {
        Ok(s) => s,
        Err(e) => return e.into_response(),
    };
    if !valid_address(&address) {
        return err(StatusCode::BAD_REQUEST, "bad_request", "Not a terminal address").into_response();
    }
    let Ok(permit) = st.terminals.limit().try_acquire_owned() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "busy", "Too many open terminals; close one first").into_response();
    };
    let cols = q.cols.unwrap_or(120).clamp(10, 500);
    let rows = q.rows.unwrap_or(32).clamp(4, 300);
    let mode = q.mode.unwrap_or_default();
    let ip = proxy::of(&st.cfg, peer, &headers).to_string();
    ws.protocols([PROTOCOL])
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| run(st, socket, address, cols, rows, mode, q.resumed.unwrap_or(false), session.id, headers, ip, permit))
}

fn ctl(v: Value) -> Message {
    Message::Text(Utf8Bytes::from(v.to_string()))
}

/// Why a v1 address did not resolve.
enum Unresolved {
    CoreDown,
    NoTerminal(String),
}

/// Any v1 address (`tN`, a name, `<alias>/tN`, `<alias>/<name>`) to the canonical terminal.
async fn resolve(st: &AppState, address: &str) -> Result<Target, Unresolved> {
    let hub = st.core.get().await.map_err(|_| Unresolved::CoreDown)?;
    let ep = match address.split_once('/') {
        None => LocalEndpoint { core_id: hub.core_id().to_owned(), machine_id: st.watch.hub().map(|(_, m)| m).unwrap_or_default(), core: hub, on: None },
        Some((alias, rest)) if ids::is_machine_alias(alias) && !rest.contains('/') => {
            let core_id = st.watch.alias_core(alias).ok_or_else(|| Unresolved::NoTerminal(format!("unknown machine {alias}")))?;
            endpoint::resolve_core(st, &core_id).await.map_err(|e| Unresolved::NoTerminal(e.message()))?
        }
        Some(_) => return Err(Unresolved::NoTerminal("not a terminal address".into())),
    };
    let record = ep.core.get(address).await.map_err(|e| Unresolved::NoTerminal(format!("{e}")))?;
    let record = match &ep.on {
        Some(a) => crate::corewatch::localize(&record, a),
        None => record,
    };
    let canonical = record.get("address").and_then(Value::as_str).filter(|a| ids::is_terminal_address(a)).map(str::to_owned).ok_or_else(|| Unresolved::NoTerminal("no such terminal".into()))?;
    let leases = st.leases.core_with(&ep.core_id, ep.on.clone());
    Ok(Target { ep, address: canonical, leases, record })
}

#[allow(clippy::too_many_arguments)]
async fn run(st: AppState, mut socket: WebSocket, address: String, cols: u16, rows: u16, mode: String, resumed: bool, session_id: String, headers: HeaderMap, ip: String, _permit: OwnedSemaphorePermit) {
    let _open = st.terminals.opened();
    // `<core_id>/tN` of a desktop: relayed over its connector link (S7).
    if let Some((core_id, t)) = address.split_once('/').filter(|(c, t)| ids::is_core_id(c) && ids::is_terminal_address(t))
        && let Some(route) = endpoint::connector_for_core(&st, core_id)
    {
        match route {
            Ok(link) => {
                let proto = crate::relay::Proto::V1 { cols, rows, mode, resumed };
                crate::relay::run(st, socket, link, core_id.to_owned(), t.to_owned(), proto, session_id, headers, ip).await;
            }
            Err(e) => {
                let _ = socket.send(ctl(json!({"type": "lost", "reason": e.message()}))).await;
                let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT, reason: Utf8Bytes::from_static("machine unavailable") }))).await;
            }
        }
        return;
    }
    let t = match resolve(&st, &address).await {
        Ok(t) => t,
        Err(Unresolved::CoreDown) => {
            let _ = socket.send(ctl(json!({"type": "lost", "reason": "herdr-core is not reachable"}))).await;
            return;
        }
        Err(Unresolved::NoTerminal(m)) => {
            let _ = socket.send(ctl(json!({"type": "error", "message": m}))).await;
            let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT, reason: Utf8Bytes::from_static("no such terminal") }))).await;
            return;
        }
    };
    // v1 has no client id: one is made up per connection (it can never resume a lease; its
    // suffix lets a later Hub process remove an entry this one could not release).
    let who = ClientIdent { client: leases::v1_client_id(), session: ids::session_tag(&session_id), label: client_label(&headers, true), v1: true, ip };
    let want = match mode.as_str() {
        "observe" => Want::Observe,
        "take" => Want::Take,
        _ => Want::Auto,
    };
    let created = t.record.get("created_ms").and_then(Value::as_u64);
    let decision = match st.leases.decide(&t.leases, &t.address, &who, want, None, created).await {
        Ok(d) => d,
        Err(e) => {
            let _ = socket.send(ctl(json!({"type": "error", "message": e.to_string()}))).await;
            let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT, reason: Utf8Bytes::from_static("lease") }))).await;
            return;
        }
    };
    let observe = decision.mode == StreamMode::Observe;
    let epoch = decision.epoch;
    let core = t.ep.core.clone();
    // v1 asks for no resize notifications.
    let attached = core.attach(&t.ep.target(&t.address), cols, rows, AttachOpts { observe, resumed, history: HISTORY, resize_notifications: false }).await;
    let (channel, mut stream, terminal) = match attached {
        Ok(a) => (a.channel, a.stream, a.result["terminal"].clone()),
        Err(e) => {
            if decision.wrote {
                st.leases.announce(&t.leases, &t.address, epoch);
            }
            let _ = socket.send(ctl(json!({"type": "error", "message": format!("{e}")}))).await;
            let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT, reason: Utf8Bytes::from_static("no such terminal") }))).await;
            return;
        }
    };
    if !observe {
        if let Some(e) = epoch {
            t.leases.claim(&t.address, e);
        }
        st.leases.control_opened(&t.leases, &t.address, &who);
    }
    if decision.wrote {
        // After this viewer is attached as controller: the previous one is told now.
        st.leases.announce(&t.leases, &t.address, epoch);
    }
    let hello = json!({"type": "hello", "protocol": PROTOCOL, "mode": if observe { "observe" } else { "control" },
                       "terminal": {"address": address, "ref": format!("{}/{}", t.ep.core_id, t.address), "cols": terminal["cols"], "rows": terminal["rows"], "state": terminal["state"]}});
    if socket.send(ctl(hello)).await.is_err() {
        finish(&st, &t, &who, channel, observe, epoch).await;
        return;
    }
    let mut lease_rx = t.leases.subscribe();
    lease_rx.mark_unchanged();
    let mut shutdown = st.shutdown.subscribe();
    let mut check = tokio::time::interval(Duration::from_secs(30));
    check.tick().await;
    let mut active = false;
    // Input and resizes go through only with the current epoch; the core channel is kept until a
    // take of this terminal is announced (the taker controls by then).
    let current = |t: &Target| !observe && epoch.is_some_and(|e| t.leases.is_current(&t.address, &who, e));
    let holds = |t: &Target| !observe && epoch.is_some_and(|e| t.leases.holds(&t.address, &who, e));
    if !observe && !holds(&t) {
        lease_rx.mark_changed();
    }
    loop {
        tokio::select! {
            item = stream.recv() => match item {
                Some(Stream::Data(bytes)) => {
                    let n = bytes.len();
                    if socket.send(Message::Binary(bytes.into())).await.is_err() { break; }
                    // Credit only what reached the browser: a slow browser slows the core, not memory.
                    core.credit(channel, n).await;
                }
                Some(Stream::Closed(why)) => {
                    let _ = socket.send(ctl(json!({"type": "exit", "reason": why.get("reason").cloned().unwrap_or(Value::Null),
                                                   "exit_code": why.get("exit_code").cloned().unwrap_or(Value::Null)}))).await;
                    let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT, reason: Utf8Bytes::from_static("ended") }))).await;
                    break;
                }
                // Only observers that ask for them get core RESIZE frames; v1 never asks.
                Some(Stream::Resize { .. }) => {}
                Some(Stream::Lost) | None => {
                    // The core went away; the program most likely survives. The browser reattaches.
                    let _ = socket.send(ctl(json!({"type": "lost", "reason": "the connection to herdr-core dropped"}))).await;
                    break;
                }
            },
            msg = socket.recv() => match msg {
                Some(Ok(Message::Binary(bytes))) => {
                    if current(&t) {
                        core.input(channel, &bytes).await;
                        active = true;
                    } else {
                        st.leases.refused(&who.ip);
                        let _ = socket.send(ctl(json!({"type": "error", "message": "watching only: take control to type"}))).await;
                    }
                }
                Some(Ok(Message::Text(text))) => {
                    let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                    match v["type"].as_str() {
                        Some("resize") if current(&t) => {
                            let c = v["cols"].as_u64().unwrap_or(0) as u16;
                            let r = v["rows"].as_u64().unwrap_or(0) as u16;
                            if (10..=500).contains(&c) && (4..=300).contains(&r) { core.resize(channel, c, r).await; }
                        }
                        Some("ping") => { let _ = socket.send(ctl(json!({"type": "pong"}))).await; }
                        _ => {}
                    }
                }
                Some(Ok(Message::Ping(p))) => { let _ = socket.send(Message::Pong(p)).await; }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            },
            changed = lease_rx.changed() => {
                if changed.is_ok() && !observe && !holds(&t) {
                    // Another viewer took control: this one stops typing and resizing (v1 closes).
                    let _ = socket.send(ctl(json!({"type": "control", "mode": "observe", "reason": "taken by another device"}))).await;
                    let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT + 1, reason: Utf8Bytes::from_static("control taken") }))).await;
                    break;
                }
            },
            _ = shutdown.changed() => {
                let _ = socket.send(ctl(json!({"type": "lost", "reason": "the Hub is restarting"}))).await;
                let _ = socket.send(Message::Close(Some(CloseFrame { code: 1001, reason: Utf8Bytes::from_static("hub restart") }))).await;
                break;
            },
            _ = check.tick() => {
                // Revoked, expired or idle-timed-out sessions lose their terminals within 30 s.
                if !still_valid(&st, &headers, &session_id, std::mem::take(&mut active)) {
                    let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_AUTH, reason: Utf8Bytes::from_static("session ended") }))).await;
                    break;
                }
                if socket.send(Message::Ping(Default::default())).await.is_err() { break; }
            }
        }
    }
    finish(&st, &t, &who, channel, observe, epoch).await;
}

async fn finish(st: &AppState, t: &Target, who: &ClientIdent, channel: u32, observe: bool, epoch: Option<u64>) {
    t.ep.core.detach(channel).await;
    if !observe
        && let Some(e) = epoch
    {
        st.leases.control_closed(&t.leases, &t.address, who, e).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn holder_labels_come_from_the_user_agent() {
        let mut h = HeaderMap::new();
        assert_eq!(client_label(&h, false), "Browser");
        h.insert(header::USER_AGENT, HeaderValue::from_static("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0"));
        assert_eq!(client_label(&h, false), "Firefox · Linux");
        h.insert(header::USER_AGENT, HeaderValue::from_static("Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 Chrome/140.0 Mobile Safari/537.36"));
        assert_eq!(client_label(&h, true), "Chrome · Android (v1)");
    }

    #[test]
    fn the_open_count_follows_the_guards() {
        let t = Terminals::new(2);
        let a = t.opened();
        let b = t.opened();
        assert_eq!(t.in_use(), 2);
        drop(a);
        assert_eq!(t.in_use(), 1);
        drop(b);
        assert_eq!(t.in_use(), 0);
        assert!(t.limit().try_acquire_owned().is_ok());
    }

    #[test]
    fn the_re_check_needs_the_origin_and_the_same_session() {
        let dir = crate::db::tests::temp("ws-recheck");
        let st = crate::State::for_tests(&dir, false);
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_str(&format!("{}={token}", st.cfg.cookie_name())).unwrap());
        assert!(!still_valid(&st, &h, &s.id, false), "no Origin");
        h.insert(header::ORIGIN, HeaderValue::from_static("http://127.0.0.1:8787"));
        assert!(still_valid(&st, &h, &s.id, false));
        assert!(still_valid(&st, &h, &s.id, true));
        assert!(!still_valid(&st, &h, "another-session", false));
        h.insert(header::ORIGIN, HeaderValue::from_static("https://evil.example"));
        assert!(!still_valid(&st, &h, &s.id, false), "another Origin");
        h.insert(header::ORIGIN, HeaderValue::from_static("http://127.0.0.1:8787"));
        h.insert("x-rea-device", HeaderValue::from_static("dv_x"));
        assert!(!still_valid(&st, &h, &s.id, false), "a device credential");
        h.remove("x-rea-device");
        st.auth.revoke(&s.id).unwrap();
        assert!(!still_valid(&st, &h, &s.id, false), "revoked");
        assert!(!still_valid(&st, &h, &s.id, true), "revoked");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TM-12: an open socket's 30 s re-check does not keep an idle session alive; a session idle
    /// past `session_idle` (600 s in tests) is refused by it, and only typed input counts.
    #[test]
    fn the_re_check_does_not_refresh_the_idle_clock() {
        let dir = crate::db::tests::temp("ws-idle");
        let st = crate::State::for_tests(&dir, false);
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_str(&format!("{}={token}", st.cfg.cookie_name())).unwrap());
        h.insert(header::ORIGIN, HeaderValue::from_static("http://127.0.0.1:8787"));
        let last_seen = |st: &crate::AppState| -> i64 { st.db.lock().query_row("SELECT last_seen FROM sessions WHERE id = ?1", [&s.id], |r| r.get(0)).unwrap() };
        let set_last_seen = |st: &crate::AppState, v: i64| st.db.lock().execute("UPDATE sessions SET last_seen = ?1 WHERE id = ?2", rusqlite::params![v, s.id]).unwrap();
        let now = crate::auth::now() as i64;
        // Idle for 5 minutes: the re-check passes but leaves the clock alone (20 re-checks).
        set_last_seen(&st, now - 300);
        for _ in 0..20 {
            assert!(still_valid(&st, &h, &s.id, false));
        }
        assert_eq!(last_seen(&st), now - 300, "an open page is not activity");
        // Idle past session_idle: the re-check refuses it (the socket closes with 4401).
        set_last_seen(&st, now - 601);
        assert!(!still_valid(&st, &h, &s.id, false));
        // Typed input since the last re-check is activity.
        set_last_seen(&st, now - 300);
        assert!(still_valid(&st, &h, &s.id, true));
        assert!(last_seen(&st) >= now, "input refreshed it");
        let _ = std::fs::remove_dir_all(dir);
    }
}
