//! `rea-sync.v1` (M08 slice S5; contract client_sync_api REALTIME, docs/SYNC-PROTOCOL.md):
//! `GET /api/v2/events`, exact Origin and the owner's cookie (re-checked every 30 s with the
//! Origin; close 4401).
//!
//! - The client sends `{type:'subscribe', since:{epoch, seq}|null, topics:[…]}` (again at any
//!   time). Without `since` it gets a snapshot. With `since` of this Hub's epoch whose events are
//!   all still in the ring (4096 events or 8 MiB) it gets exactly the missed events; otherwise
//!   `{type:'resync', reason:'epoch'|'gap'|'overflow'}` and a snapshot. A snapshot's `seq` is where
//!   the live events continue: nothing is lost or sent twice between them (bus.rs).
//! - Live events are sent in seq order, only those of the subscribed topics (a client that
//!   subscribes to some topics sees gaps in `seq`: `cursor_step_filtered`). A socket more than
//!   1 MiB behind (or one the broadcast had to skip) gets `resync` `overflow` and a snapshot.
//! - `{type:'heartbeat', epoch, seq}` every 15 s, and as the answer to `{type:'ping'}`.
//! - `holder.you` in lease and terminal events is true for the receiving socket's own Hub
//!   session.
//! - Close codes: 4401 (session or Origin no longer valid), 4400 (a message that is not
//!   `subscribe` or `ping`), 4413 (a message over 64 KiB), 4429 (more than 10 messages a second
//!   (burst 20), more than 5 `subscribe` in a row (one more every 2 s: each may build a snapshot),
//!   or a ninth socket of one Hub session / the 65th in all), 1001 (the Hub is stopping).
//! - The 30 s session re-check never refreshes the session's idle clock: a page left open does not
//!   keep a session alive (TM-12).
//!
//! Also here: the forwarder that turns S4's pairing, device and Hub notices into bus events.

use crate::api;
use crate::bus::{self, Stored};
use crate::corewatch;
use crate::devices::Notice;
use crate::{AppState, db, machines, ws};
use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use rea_protocol::wire_sync::{ClientMsg, Heartbeat, HubInfo, HubMsg, PairingState, PairingWindowView, PrefsState, Resync, ResyncReason, SCHEMA, Snapshot, Subscribe, Topic, close};
use rea_protocol::{SYNC_PROTOCOL, ids, limits};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

/// The largest client message (subscribe, ping).
const MAX_CLIENT_MESSAGE: usize = 64 * 1024;
/// Open sync sockets per Hub session, and in all.
const SOCKETS_PER_SESSION: usize = 8;
const SOCKETS_TOTAL: usize = 64;

/// A token bucket: `cap` at once, `per_sec` more every second.
struct Bucket {
    tokens: f64,
    cap: f64,
    per_sec: f64,
    at: Instant,
}

impl Bucket {
    fn new(cap: f64, per_sec: f64) -> Bucket {
        Bucket { tokens: cap, cap, per_sec, at: Instant::now() }
    }

    fn take_at(&mut self, now: Instant) -> bool {
        let dt = now.saturating_duration_since(self.at).as_secs_f64();
        self.at = now;
        self.tokens = (self.tokens + dt * self.per_sec).min(self.cap);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// A socket's rate limits (4429): any message 10/s with a burst of 20; `subscribe` (which may
/// build a snapshot under the database lock) 5 in a row, then one every 2 s.
struct Limits {
    messages: Bucket,
    subscribes: Bucket,
}

impl Limits {
    fn new() -> Limits {
        Limits { messages: Bucket::new(20.0, 10.0), subscribes: Bucket::new(5.0, 0.5) }
    }

    /// Whether one more client message (a subscribe when `subscribe`) is allowed now.
    fn admit(&mut self, subscribe: bool, now: Instant) -> bool {
        self.messages.take_at(now) && (!subscribe || self.subscribes.take_at(now))
    }
}

pub async fn events(State(st): State<AppState>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    // M10: a verified mobile upgrade has no Origin (mobile.rs `guard` refuses one).
    if crate::mobile::current().is_none() && !api::origin_ok(&st, &headers) {
        return api::err(StatusCode::FORBIDDEN, "bad_origin", "WebSocket from an origin this Hub does not serve").into_response();
    }
    if api::bearer_credential(&headers) {
        return api::device_credential_refused().into_response();
    }
    let session = match api::session(&st, &headers) {
        Ok(s) => s,
        Err(e) => return e.into_response(),
    };
    let slot = st.bus.sockets.open(&session.id, SOCKETS_PER_SESSION, SOCKETS_TOTAL);
    ws.protocols([SYNC_PROTOCOL]).max_message_size(MAX_CLIENT_MESSAGE).max_frame_size(MAX_CLIENT_MESSAGE).on_upgrade(move |mut socket| async move {
        // Over the cap: the browser sees close 4429 (a refused handshake has no code).
        let Some(slot) = slot else { return close_with(&mut socket, close::RATE, "too many sockets").await };
        run(st, socket, session.id, headers).await;
        drop(slot);
    })
}

fn msg(m: &HubMsg) -> Message {
    Message::Text(Utf8Bytes::from(serde_json::to_string(m).expect("serializable")))
}

async fn close_with(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let _ = socket.send(Message::Close(Some(CloseFrame { code, reason: Utf8Bytes::from_static(reason) }))).await;
}

/// An event's text for one socket: `holder.you` set when the holder is this socket's session.
pub fn for_session<'a>(e: &'a Stored, tag: &str) -> Cow<'a, str> {
    if e.holder_session.as_deref() != Some(tag) {
        return Cow::Borrowed(&e.text);
    }
    let Ok(mut v) = serde_json::from_str::<Value>(&e.text) else { return Cow::Borrowed(&e.text) };
    for p in ["/value/holder/you", "/value/lease/holder/you"] {
        if let Some(x) = v.pointer_mut(p) {
            *x = Value::Bool(true);
        }
    }
    Cow::Owned(v.to_string())
}

/// The full state, as of bus seq `seq`, for a socket of session `tag`.
pub fn snapshot(st: &AppState, seq: u64, tag: &str) -> Snapshot {
    let machines = machines::list(&st.db.lock()).unwrap_or_default().iter().map(machines::MachineRow::view).collect();
    let mut devices = st.devices.list().unwrap_or_default();
    devices.extend(st.mobile.list(db::now_ms()).unwrap_or_default());
    let mut terminals = Vec::new();
    for (core_id, address) in st.watch.terminal_refs() {
        let (mut info, holder) = st.leases.info(&core_id, &address);
        if let Some(h) = info.holder.as_mut() {
            h.you = holder.as_deref() == Some(tag);
        }
        if let Some(v) = st.watch.view(&core_id, &address, info) {
            terminals.push(v);
        }
    }
    let leases = st
        .leases
        .views()
        .into_iter()
        .map(|(mut v, session)| {
            if let Some(h) = v.holder.as_mut() {
                h.you = session == tag;
            }
            v
        })
        .collect();
    Snapshot {
        schema: SCHEMA,
        epoch: st.bus.epoch().to_owned(),
        seq,
        server_time_ms: db::now_ms(),
        hub: hub_info(st),
        machines,
        devices,
        workspaces: st.watch.workspaces(),
        terminals,
        leases,
        inbox: st.watch.inbox(),
        prefs: prefs(st),
        pairing: pairing(st),
        sync: json!({"hub_core_online": st.watch.hub().is_some_and(|(c, _)| st.watch.online(&c))}),
    }
}

fn hub_info(st: &AppState) -> HubInfo {
    HubInfo { hub_id: st.hub.id.clone(), name: st.hub.name(), version: env!("CARGO_PKG_VERSION").to_owned(), connectors_enabled: crate::api_v2::connectors_active(st) }
}

fn prefs(st: &AppState) -> PrefsState {
    crate::prefs::state(&st.db.lock())
}

fn pairing(st: &AppState) -> PairingState {
    let v = st.pairing.pending(db::now_ms()).unwrap_or(Value::Null);
    let window = v.get("window").filter(|w| w.get("open").and_then(Value::as_bool) == Some(true)).and_then(|w| {
        Some(PairingWindowView { window_id: w.get("window_id")?.as_str()?.to_owned(), expires_at: w.get("expires_at")?.as_u64()? })
    });
    PairingState { window, requests: v.get("requests").and_then(Value::as_array).cloned().unwrap_or_default() }
}

struct Sub {
    topics: Vec<Topic>,
    last: u64,
    rx: broadcast::Receiver<Arc<Stored>>,
}

/// Serves one `subscribe`: the missed events, or `resync` (when resuming) and a snapshot.
///
/// M10 (ADR-21): `mobile` is the device of a phone's or tablet's socket. Such a socket never gets
/// the `devices` and `pairing` topics (the owner's device list and pairing requests are not on
/// the mobile route list either): its snapshot names only its own device and no window.
async fn subscribe(st: &AppState, socket: &mut WebSocket, s: &Subscribe, tag: &str, mobile: Option<&str>) -> Option<Sub> {
    let mut topics = if s.topics.is_empty() { Topic::ALL.to_vec() } else { s.topics.clone() };
    if mobile.is_some() {
        topics.retain(|t| !matches!(t, Topic::Devices | Topic::Pairing));
    }
    let (head, rx) = st.bus.subscribe();
    let replay = match &s.since {
        None => Err(None),
        Some(c) => match st.bus.since(c, head) {
            Ok(evs) if evs.iter().map(|e| e.text.len()).sum::<usize>() <= limits::CLIENT_SOCKET_CAP => Ok(evs),
            Ok(_) => Err(Some(ResyncReason::Overflow)),
            Err(r) => Err(Some(r)),
        },
    };
    match replay {
        Ok(evs) => {
            for e in evs.iter().filter(|e| topics.contains(&e.topic)) {
                if socket.send(Message::Text(Utf8Bytes::from(for_session(e, tag).into_owned()))).await.is_err() {
                    return None;
                }
            }
        }
        Err(reason) => {
            if let Some(reason) = reason
                && socket.send(msg(&HubMsg::Resync(Resync { reason }))).await.is_err()
            {
                return None;
            }
            let mut snap = snapshot(st, head, tag);
            if let Some(device) = mobile {
                snap.devices.retain(|d| d.device_id == device);
                snap.pairing = PairingState::default();
            }
            if socket.send(msg(&HubMsg::Snapshot(Box::new(snap)))).await.is_err() {
                return None;
            }
        }
    }
    Some(Sub { topics, last: head, rx })
}

async fn run(st: AppState, mut socket: WebSocket, session_id: String, headers: HeaderMap) {
    let tag = ids::session_tag(&session_id);
    // M10: a phone's or tablet's socket (its upgrade was a verified signed request).
    let mobile = crate::mobile::socket_device(&headers);
    let mut sub: Option<Sub> = None;
    let mut heartbeat = tokio::time::interval(Duration::from_millis(limits::SYNC_HEARTBEAT_MS));
    heartbeat.tick().await;
    let mut check = tokio::time::interval(Duration::from_millis(limits::SESSION_REVALIDATE_MS));
    check.tick().await;
    let mut shutdown = st.shutdown.subscribe();
    let mut limits = Limits::new();
    // M10: a phone's or tablet's socket closes when its device is revoked, not at the next tick.
    let mut cut = st.mobile.changes();
    loop {
        tokio::select! {
            _ = cut.changed(), if mobile.is_some() => {
                if !ws::still_valid(&st, &headers, &session_id, false) {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
            }
            m = socket.recv() => match m {
                // M10: a revoked phone gets no further snapshot.
                Some(Ok(_)) if crate::mobile::socket_cut(&st, mobile.as_deref()) => {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
                Some(Ok(Message::Text(raw))) => match serde_json::from_str::<ClientMsg>(raw.as_str()) {
                    Ok(m) if !limits.admit(matches!(m, ClientMsg::Subscribe(_)), Instant::now()) => {
                        close_with(&mut socket, close::RATE, "rate").await;
                        break;
                    }
                    Ok(ClientMsg::Subscribe(s)) => match subscribe(&st, &mut socket, &s, &tag, mobile.as_deref()).await {
                        Some(x) => sub = Some(x),
                        None => break,
                    },
                    Ok(ClientMsg::Ping(_)) => {
                        let seq = sub.as_ref().map(|s| s.last).unwrap_or_else(|| st.bus.head());
                        if socket.send(msg(&HubMsg::Heartbeat(Heartbeat { epoch: st.bus.epoch().to_owned(), seq }))).await.is_err() { break; }
                    }
                    Err(_) => { close_with(&mut socket, 4400, "bad message").await; break; }
                },
                Some(Ok(Message::Binary(_))) => { close_with(&mut socket, 4400, "bad message").await; break; }
                Some(Ok(Message::Ping(p))) => { let _ = socket.send(Message::Pong(p)).await; }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(_)) => { close_with(&mut socket, close::TOO_LARGE, "too large").await; break; }
                Some(Ok(_)) => {}
            },
            ev = async { match sub.as_mut() { Some(s) => s.rx.recv().await, None => std::future::pending().await } } => {
                let Some(s) = sub.as_mut() else { continue };
                let overflow = match ev {
                    Ok(e) => {
                        if !bus::deliver(s.last, e.seq, e.topic, &s.topics) {
                            s.last = s.last.max(e.seq);
                            continue;
                        }
                        if st.bus.backlog_bytes(e.seq) > limits::CLIENT_SOCKET_CAP {
                            true
                        } else {
                            if socket.send(Message::Text(Utf8Bytes::from(for_session(&e, &tag).into_owned()))).await.is_err() { break; }
                            s.last = e.seq;
                            false
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => true,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                if overflow {
                    let topics = s.topics.clone();
                    if socket.send(msg(&HubMsg::Resync(Resync { reason: ResyncReason::Overflow }))).await.is_err() { break; }
                    match subscribe(&st, &mut socket, &Subscribe { since: None, topics }, &tag, mobile.as_deref()).await {
                        Some(x) => sub = Some(x),
                        None => break,
                    }
                }
            },
            _ = heartbeat.tick() => {
                let seq = sub.as_ref().map(|s| s.last).unwrap_or_else(|| st.bus.head());
                if socket.send(msg(&HubMsg::Heartbeat(Heartbeat { epoch: st.bus.epoch().to_owned(), seq }))).await.is_err() { break; }
            },
            _ = check.tick() => {
                if !ws::still_valid(&st, &headers, &session_id, false) {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
            },
            _ = shutdown.changed() => {
                close_with(&mut socket, close::GOING_AWAY, "hub stopping").await;
                break;
            }
        }
    }
}

// ---- notices → bus ------------------------------------------------------------------------------

fn publish_pairing(st: &AppState) {
    st.bus.upsert(Topic::Pairing, "pairing", None, serde_json::to_value(pairing(st)).expect("serializable"), None);
}

fn publish_device(st: &AppState, id: &str) {
    // M10: a mobile device's id is in `mobile_devices` (never in both tables).
    let view = match st.devices.view(id) {
        Ok(None) => st.mobile.view(id, db::now_ms()),
        other => other,
    };
    match view {
        Ok(Some(d)) => {
            let rev = d.rev;
            st.bus.upsert(Topic::Devices, id, Some(rev), serde_json::to_value(d).expect("serializable"), None);
        }
        Ok(None) => {
            st.bus.delete(Topic::Devices, id);
        }
        Err(e) => tracing::warn!("device {id}: {e:#}"),
    }
}

fn publish_hub(st: &AppState) {
    st.bus.upsert(Topic::Sync, "hub", None, serde_json::to_value(hub_info(st)).expect("serializable"), None);
}

/// Pairing, device, machine and Hub notices (S4) as `pairing`, `devices`, `machines` and `sync`
/// events.
pub fn spawn_notices(st: AppState) {
    let mut rx = st.notices.subscribe();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(Notice::Pairing) => publish_pairing(&st),
                Ok(Notice::Device(id) | Notice::Revoked(id)) => publish_device(&st, &id),
                Ok(Notice::Machine(id)) => corewatch::publish_machine(&st, &id),
                Ok(Notice::Hub) => publish_hub(&st),
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // Some notices were missed: republish what they could have changed.
                    publish_pairing(&st);
                    publish_hub(&st);
                    for d in st.devices.list().unwrap_or_default() {
                        publish_device(&st, &d.device_id);
                    }
                }
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Bus;

    #[test]
    fn you_is_set_only_for_the_holders_session() {
        let bus = Bus::new();
        bus.upsert(Topic::Leases, "c/t1", Some(5), json!({"ref": "c/t1", "holder": {"label": "x", "kind": "remote", "you": false}, "epoch": 5, "enforced": true}), Some("0011aabb".into()));
        bus.upsert(Topic::Terminals, "c/t1", None, json!({"ref": "c/t1", "lease": {"holder": {"label": "x", "kind": "remote", "you": false}, "epoch": 5, "enforced": true}}), Some("0011aabb".into()));
        let c = rea_protocol::wire_sync::Cursor { epoch: bus.epoch().into(), seq: 0 };
        let evs = bus.since(&c, 2).unwrap();
        let mine: Value = serde_json::from_str(&for_session(&evs[0], "0011aabb")).unwrap();
        let other: Value = serde_json::from_str(&for_session(&evs[0], "ffffffff")).unwrap();
        assert_eq!((mine["value"]["holder"]["you"].as_bool(), other["value"]["holder"]["you"].as_bool()), (Some(true), Some(false)));
        let t: Value = serde_json::from_str(&for_session(&evs[1], "0011aabb")).unwrap();
        assert_eq!(t["value"]["lease"]["holder"]["you"].as_bool(), Some(true));
        assert!(matches!(for_session(&evs[1], "ffffffff"), Cow::Borrowed(_)), "shared text, no copy");
    }

    /// TM-21/SYNC-PROTOCOL 4429: a client sending faster than 10 messages a second (burst 20),
    /// or subscribing (a snapshot each) more than 5 times in a row, is closed with 4429.
    #[test]
    fn a_socket_over_its_rate_is_refused() {
        let t0 = Instant::now();
        let mut l = Limits::new();
        assert!((0..20).all(|_| l.admit(false, t0)), "a burst of 20");
        assert!(!l.admit(false, t0), "the 21st at once is refused (4429)");
        assert!(l.admit(false, t0 + Duration::from_millis(100)), "10 a second come back");
        let mut l = Limits::new();
        assert!((0..5).all(|_| l.admit(true, t0)), "5 subscribes in a row");
        assert!(!l.admit(true, t0 + Duration::from_millis(500)), "a 6th within 2 s is refused");
        assert!(l.admit(true, t0 + Duration::from_millis(2_600)), "one every 2 s");
        // A steady 5 pings a second is never refused.
        let mut l = Limits::new();
        assert!((0..600).all(|i| l.admit(false, t0 + Duration::from_millis(200 * i))));
    }

    #[test]
    fn a_snapshot_of_a_fresh_hub_has_every_section() {
        let dir = crate::db::tests::temp("sync-snap");
        let st = crate::State::for_tests(&dir, false);
        st.bus.upsert(Topic::Sync, "x", None, json!(1), None);
        let s = snapshot(&st, st.bus.head(), "0011aabb");
        let v = serde_json::to_value(HubMsg::Snapshot(Box::new(s))).unwrap();
        for k in ["schema", "epoch", "seq", "server_time_ms", "hub", "machines", "devices", "workspaces", "terminals", "leases", "inbox", "prefs", "pairing", "sync"] {
            assert!(v.get(k).is_some(), "{k}");
        }
        assert_eq!((v["type"].as_str(), v["seq"].as_u64(), v["epoch"].as_str()), (Some("snapshot"), Some(1), Some(st.bus.epoch())));
        assert_eq!(v["hub"]["hub_id"], json!(st.hub.id));
        let _ = std::fs::remove_dir_all(dir);
    }
}
