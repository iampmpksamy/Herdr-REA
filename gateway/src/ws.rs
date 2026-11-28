//! Terminal WebSocket, protocol `rea-terminal.v1` (docs/PROTOCOL-SPECIFICATION.md).
//!
//! Server → browser: binary = terminal output bytes (UTF-8 may split across messages; the
//! browser terminal decodes streams), text = JSON control (`hello`, `exit`, `lost`, `control`,
//! `pong`, `error`). Browser → server: binary = typed bytes (controller only), text = JSON
//! (`resize`, `ping`). Closing the socket detaches; the program keeps running. Input is never
//! buffered for later delivery: anything sent while disconnected is simply not sent.

use crate::api::{self, err, valid_address};
use crate::core::Stream;
use crate::AppState;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

pub const PROTOCOL: &str = "rea-terminal.v1";
const MAX_MESSAGE: usize = 64 * 1024;
const HISTORY: u32 = 2000;
/// Close codes the browser acts on.
const CLOSE_AUTH: u16 = 4401;
const CLOSE_EXIT: u16 = 4000;

/// Which browser connection controls each terminal (types and resizes); the rest observe.
pub struct Terminals {
    limit: std::sync::Arc<Semaphore>,
    max: usize,
    next: AtomicU64,
    controllers: Mutex<HashMap<String, (u64, watch::Sender<bool>)>>,
    open: AtomicUsize,
}

impl Terminals {
    pub fn new(max: usize) -> Self {
        Terminals { limit: std::sync::Arc::new(Semaphore::new(max)), max, next: AtomicU64::new(1), controllers: Mutex::new(HashMap::new()), open: AtomicUsize::new(0) }
    }

    pub fn in_use(&self) -> usize {
        self.open.load(Ordering::Relaxed).min(self.max)
    }

    /// Ok(Some(rx)): this connection controls; the receiver flips when another one takes over.
    fn claim(&self, address: &str, take: bool) -> (u64, Option<watch::Receiver<bool>>) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut c = self.controllers.lock().unwrap();
        if let Some((_, tx)) = c.get(address) {
            if !take && !tx.is_closed() {
                return (id, None);
            }
            let _ = tx.send(true);
        }
        let (tx, rx) = watch::channel(false);
        c.insert(address.to_owned(), (id, tx));
        (id, Some(rx))
    }

    fn release(&self, address: &str, id: u64) {
        let mut c = self.controllers.lock().unwrap();
        if c.get(address).is_some_and(|(owner, _)| *owner == id) {
            c.remove(address);
        }
    }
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

pub async fn attach(State(st): State<AppState>, headers: HeaderMap, Path(address): Path<String>, Query(q): Query<AttachQ>, ws: WebSocketUpgrade) -> Response {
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
    let Ok(permit) = st.terminals.limit.clone().try_acquire_owned() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "busy", "Too many open terminals; close one first").into_response();
    };
    let cols = q.cols.unwrap_or(120).clamp(10, 500);
    let rows = q.rows.unwrap_or(32).clamp(4, 300);
    let mode = q.mode.unwrap_or_default();
    let token = headers.get(axum::http::header::COOKIE).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    ws.protocols([PROTOCOL])
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| run(st, socket, address, cols, rows, mode, q.resumed.unwrap_or(false), session.id, token, permit))
}

fn ctl(v: Value) -> Message {
    Message::Text(Utf8Bytes::from(v.to_string()))
}

#[allow(clippy::too_many_arguments)]
async fn run(st: AppState, mut socket: WebSocket, address: String, cols: u16, rows: u16, mode: String, resumed: bool, session_id: String, cookie_header: String, _permit: OwnedSemaphorePermit) {
    st.terminals.open.fetch_add(1, Ordering::Relaxed);
    let (conn, mut control) = if mode == "observe" { (0, None) } else { st.terminals.claim(&address, mode == "take") };
    let observe = control.is_none();
    let core = match st.core.get().await {
        Ok(c) => c,
        Err(_) => {
            let _ = socket.send(ctl(json!({"type": "lost", "reason": "herdr-core is not reachable"}))).await;
            finish(&st, &address, conn);
            return;
        }
    };
    let attached = core.attach(&address, cols, rows, observe, HISTORY, resumed).await;
    let (channel, mut stream, terminal) = match attached {
        Ok(a) => a,
        Err(e) => {
            let _ = socket.send(ctl(json!({"type": "error", "message": format!("{e}")}))).await;
            let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT, reason: Utf8Bytes::from_static("no such terminal") }))).await;
            finish(&st, &address, conn);
            return;
        }
    };
    let hello = json!({"type": "hello", "protocol": PROTOCOL, "mode": if observe { "observe" } else { "control" },
                       "terminal": {"address": address, "cols": terminal["cols"], "rows": terminal["rows"], "state": terminal["state"]}});
    if socket.send(ctl(hello)).await.is_err() {
        core.detach(channel).await;
        finish(&st, &address, conn);
        return;
    }
    let mut check = tokio::time::interval(Duration::from_secs(30));
    check.tick().await;
    let token = api_token(&st, &cookie_header);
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
                    finish(&st, &address, conn);
                    return;
                }
                Some(Stream::Lost) | None => {
                    // The core went away; the program most likely survives. The browser reattaches.
                    let _ = socket.send(ctl(json!({"type": "lost", "reason": "the connection to herdr-core dropped"}))).await;
                    finish(&st, &address, conn);
                    return;
                }
            },
            msg = socket.recv() => match msg {
                Some(Ok(Message::Binary(bytes))) => {
                    if observe {
                        let _ = socket.send(ctl(json!({"type": "error", "message": "watching only: take control to type"}))).await;
                    } else {
                        core.input(channel, &bytes).await;
                    }
                }
                Some(Ok(Message::Text(text))) => {
                    let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                    match v["type"].as_str() {
                        Some("resize") if !observe => {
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
            changed = async { match control.as_mut() { Some(rx) => rx.changed().await.is_ok(), None => std::future::pending().await } } => {
                if changed {
                    // Another device took control: this one stops typing and resizing.
                    let _ = socket.send(ctl(json!({"type": "control", "mode": "observe", "reason": "taken by another device"}))).await;
                    let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_EXIT + 1, reason: Utf8Bytes::from_static("control taken") }))).await;
                    core.detach(channel).await;
                    finish(&st, &address, 0);
                    return;
                }
            },
            _ = check.tick() => {
                // Revoked, expired or idle-timed-out sessions lose their terminals within 30 s.
                let alive = token.as_deref().is_some_and(|t| st.auth.session(t).ok().flatten().is_some_and(|s| s.id == session_id));
                if !alive {
                    let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_AUTH, reason: Utf8Bytes::from_static("session ended") }))).await;
                    break;
                }
                if socket.send(Message::Ping(Default::default())).await.is_err() { break; }
            }
        }
    }
    core.detach(channel).await;
    finish(&st, &address, conn);
}

fn api_token(st: &AppState, cookie_header: &str) -> Option<String> {
    cookie_header.split(';').find_map(|c| {
        let (k, v) = c.trim().split_once('=')?;
        (k == st.cfg.cookie_name()).then(|| v.to_owned())
    })
}

fn finish(st: &AppState, address: &str, conn: u64) {
    st.terminals.open.fetch_sub(1, Ordering::Relaxed);
    if conn != 0 {
        st.terminals.release(address, conn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_viewer_controls_later_ones_watch_and_take_moves_control() {
        let t = Terminals::new(4);
        let (a, ca) = t.claim("t1", false);
        assert!(ca.is_some());
        let (_, cb) = t.claim("t1", false);
        assert!(cb.is_none(), "a second viewer only watches");
        let (c, cc) = t.claim("t1", true);
        assert!(cc.is_some());
        assert!(*ca.unwrap().borrow(), "the old controller is told");
        t.release("t1", a);
        assert!(t.controllers.lock().unwrap().get("t1").is_some_and(|(id, _)| *id == c), "a stale release keeps the new controller");
        t.release("t1", c);
        assert!(t.claim("t1", false).1.is_some());
    }
}
