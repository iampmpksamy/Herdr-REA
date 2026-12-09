//! `rea-terminal.v2` for Hub-owned terminals (M08 slice S5; contract client_sync_api TERMINAL
//! STREAM, controller_lease, docs/SESSION-CONTINUITY.md).
//!
//! `GET /api/v2/attach/{core_id}/{address}?cols&rows&mode=auto|observe|take&fit=keep|reflow
//! &resumed=0|1&client_id=cl_…[&epoch=N]`, exact Origin and the owner's cookie (re-checked every
//! 30 s, with the Origin; close 4401). Only canonical `tN` (or `<alias>/tN` on a Hub-SSH machine).
//!
//! - The mode comes from the LeaseBook: `auto` grants when the terminal is free (Hub-owned cores
//!   have no desktop), keeps the lease on `resumed=1` with the current `epoch`, else observes;
//!   `take` writes a new epoch; `observe` never writes.
//! - Only the holder's stream is non-observe on the core, so only it sizes the PTY: `fit=keep`
//!   attaches at the PTY's current size (nothing reflows), `fit=reflow` at the client's and
//!   forwards its `resize`. Observers ask for core RESIZE frames (`{type:'size'}`).
//! - Demotion and promotion are in place: the new core channel is attached first (`resumed`,
//!   `history:0`), then the old one detached, so a terminal being taken over never has no
//!   controller (spike obs-1: it would reflow to the headless size). The socket stays open.
//! - Input (binary, 64 KiB or less), `resize` and `fit:reflow` are forwarded only while this
//!   stream holds the current `(client, epoch)` (controller_lease ENFORCEMENT 2); anything else is
//!   dropped and counted (`input_refused`). A stream whose lease was taken keeps its core channel
//!   (and so the PTY its size) until the take is announced, but nothing it sends is forwarded
//!   meanwhile. Nothing is ever buffered or replayed. `terminal.send`/`keys`/`interrupt` are not
//!   reachable from here.
//! - A frame over 65 KiB closes the socket with 4413; the session re-check does not count as
//!   activity for the idle timeout (typed input does).

use crate::api;
use crate::core::{AttachOpts, Stream};
use crate::endpoint::{self, LocalEndpoint};
use crate::leases::{ClientIdent, CoreLeases, Want};
use crate::{AppState, proxy, ws};
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use rea_protocol::wire_connector::{Fit, StreamMode};
use rea_protocol::wire_terminal::{AttachMode, AttachQuery, ClientMsg, ControlReason, LostReason, ServerMsg, TerminalInfo, accept_attach_address, close, input_allowed};
use rea_protocol::{TERMINAL_PROTOCOL, ids, limits};
use serde_json::Value;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::OwnedSemaphorePermit;

/// A resolved terminal: its route, canonical address, lease book and current record.
pub struct Target {
    pub ep: LocalEndpoint,
    pub address: String,
    pub leases: Arc<CoreLeases>,
    pub record: Value,
}

/// `<core_id>/<tN>` (or `<core_id>/<alias>/tN` on a Hub-SSH machine) to a Hub-owned terminal.
pub async fn resolve(st: &AppState, core_id: &str, address: &str) -> Result<Target, (u16, &'static str, String)> {
    let not_found = || (close::NO_TERMINAL, "not_found", "No such terminal".to_owned());
    let hub = st.core.get().await.map_err(|_| (1011, "machine_offline", "The Hub core is not reachable".to_owned()))?;
    let ep = if hub.core_id() == core_id {
        let machine_id = st.watch.hub().map(|(_, m)| m).unwrap_or_default();
        LocalEndpoint { core: hub, core_id: core_id.to_owned(), machine_id, on: None }
    } else {
        endpoint::resolve_core(st, core_id).await.map_err(|e| match e {
            endpoint::RouteError::NotFound | endpoint::RouteError::Gone => not_found(),
            e => (1011, e.code(), e.message()),
        })?
    };
    let local = match (ids::parse_hub_ssh_address(address), &ep.on) {
        (Some((alias, t)), Some(on)) if alias == on => t.to_owned(),
        (None, _) if ids::is_terminal_address(address) => address.to_owned(),
        _ => return Err(not_found()),
    };
    let record = ep.get(&local).await.map_err(|_| not_found())?;
    let record = match &ep.on {
        Some(a) => crate::corewatch::localize(&record, a),
        None => record,
    };
    if record.get("address").and_then(Value::as_str) != Some(local.as_str()) || record.get("state").and_then(Value::as_str) == Some("finished") {
        return Err(not_found());
    }
    let leases = st.leases.core_with(&ep.core_id, ep.on.clone());
    Ok(Target { ep, address: local, leases, record })
}

pub async fn attach(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path((core_id, address)): Path<(String, String)>, RawQuery(query): RawQuery, ws: WebSocketUpgrade) -> Response {
    // A cross-site page can open a WebSocket with the person's cookie: the Origin must be ours.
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
    let q = match AttachQuery::parse(query.as_deref().unwrap_or("")) {
        Ok(q) => q,
        Err(m) => return api::err(StatusCode::BAD_REQUEST, "invalid", m).into_response(),
    };
    if !ids::is_core_id(&core_id) || !accept_attach_address(&address) {
        return api::err(StatusCode::NOT_FOUND, "not_found", "Only <core_id>/tN (or <core_id>/<alias>/tN) is accepted").into_response();
    }
    let Ok(permit) = st.terminals.limit().try_acquire_owned() else {
        return api::err(StatusCode::SERVICE_UNAVAILABLE, "busy", "Too many open terminals; close one first").into_response();
    };
    let ip = proxy::of(&st.cfg, peer, &headers).to_string();
    ws.protocols([TERMINAL_PROTOCOL])
        .max_message_size(limits::CLIENT_INPUT_MAX + 1024)
        .max_frame_size(limits::CLIENT_INPUT_MAX + 1024)
        .on_upgrade(move |socket| run(st, socket, core_id, address, q, session.id, headers, ip, permit))
}

fn text(m: &ServerMsg) -> Message {
    Message::Text(Utf8Bytes::from(serde_json::to_string(m).expect("serializable")))
}

async fn close_with(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let _ = socket.send(Message::Close(Some(CloseFrame { code, reason: Utf8Bytes::from_static(reason) }))).await;
}

struct Live {
    channel: u32,
    stream: tokio::sync::mpsc::UnboundedReceiver<Stream>,
    mode: StreamMode,
    epoch: Option<u64>,
    fit: Fit,
    client: (u16, u16),
    pty: (u16, u16),
    /// (holder label, epoch) last told to this client.
    told: (Option<String>, Option<u64>),
}

fn size_of(v: &Value) -> Option<(u16, u16)> {
    let c = v.get("cols")?.as_u64().and_then(|n| u16::try_from(n).ok())?;
    let r = v.get("rows")?.as_u64().and_then(|n| u16::try_from(n).ok())?;
    Some((c, r))
}

/// Whether this stream may forward input and resizes now: control mode with the current epoch.
fn current(t: &Target, who: &ClientIdent, live: &Live) -> bool {
    live.mode == StreamMode::Control && live.epoch.is_some_and(|e| t.leases.is_current(&t.address, who, e))
}

#[allow(clippy::too_many_arguments)]
async fn run(st: AppState, mut socket: WebSocket, core_id: String, address: String, q: AttachQuery, session_id: String, headers: HeaderMap, ip: String, _permit: OwnedSemaphorePermit) {
    let _open = st.terminals.opened();
    // A desktop's terminal: relayed over its connector link (S7).
    if let Some(route) = endpoint::connector_for_core(&st, &core_id) {
        match route {
            Ok(link) if ids::is_terminal_address(&address) => {
                crate::relay::run(st, socket, link, core_id, address, crate::relay::Proto::V2(q), session_id, headers, ip).await;
            }
            Ok(_) => {
                let _ = socket.send(text(&ServerMsg::Error { code: "not_found".into(), message: "Only <core_id>/tN on a desktop".into() })).await;
                close_with(&mut socket, close::NO_TERMINAL, "no such terminal").await;
            }
            Err(e) => {
                let _ = socket.send(text(&ServerMsg::Error { code: e.code().into(), message: e.message() })).await;
                if matches!(e, endpoint::RouteError::Offline(_)) {
                    let _ = socket.send(text(&ServerMsg::Lost { reason: LostReason::MachineOffline })).await;
                }
                close_with(&mut socket, 1011, "machine unavailable").await;
            }
        }
        return;
    }
    let t = match resolve(&st, &core_id, &address).await {
        Ok(t) => t,
        Err((code, err, msg)) => {
            let _ = socket.send(text(&ServerMsg::Error { code: err.into(), message: msg })).await;
            close_with(&mut socket, code, "no such terminal").await;
            return;
        }
    };
    let who = ClientIdent { client: q.client_id.clone(), session: ids::session_tag(&session_id), label: ws::client_label(&headers, false), v1: false, ip };
    let want = match q.mode {
        AttachMode::Auto => Want::Auto,
        AttachMode::Observe => Want::Observe,
        AttachMode::Take => Want::Take,
    };
    let created = t.record.get("created_ms").and_then(Value::as_u64);
    let resume = if q.resumed { q.epoch } else { None };
    let decision = match st.leases.decide(&t.leases, &t.address, &who, want, resume, created).await {
        Ok(d) => d,
        Err(e) => {
            let _ = socket.send(text(&ServerMsg::Error { code: e.code().into(), message: e.to_string() })).await;
            close_with(&mut socket, 1011, "lease").await;
            return;
        }
    };
    let pty = size_of(&t.record).unwrap_or((q.cols, q.rows));
    let control = decision.mode == StreamMode::Control;
    let size = if control && q.fit == Fit::Keep { pty } else { (q.cols, q.rows) };
    let target = t.ep.target(&t.address);
    let opts = AttachOpts { observe: !control, resumed: q.resumed, history: limits::HISTORY_MAX, resize_notifications: true };
    let att = match t.ep.core.attach(&target, size.0, size.1, opts).await {
        Ok(a) => a,
        Err(e) => {
            if decision.wrote {
                st.leases.announce(&t.leases, &t.address, decision.epoch);
            }
            let _ = socket.send(text(&ServerMsg::Error { code: "not_found".into(), message: format!("{e}") })).await;
            close_with(&mut socket, close::NO_TERMINAL, "no such terminal").await;
            return;
        }
    };
    let term = att.result.get("terminal").cloned().unwrap_or(Value::Null);
    let mut live = Live {
        channel: att.channel,
        stream: att.stream,
        mode: decision.mode,
        epoch: decision.epoch,
        fit: q.fit,
        client: (q.cols, q.rows),
        pty: size_of(&term).unwrap_or(pty),
        told: (decision.holder.clone(), decision.epoch),
    };
    if control {
        if let Some(e) = live.epoch {
            t.leases.claim(&t.address, e);
        }
        st.leases.control_opened(&t.leases, &t.address, &who);
    }
    if decision.wrote {
        // After this stream is attached as controller: the previous holder is demoted now.
        st.leases.announce(&t.leases, &t.address, decision.epoch);
    }
    let info = TerminalInfo {
        core_id: t.ep.core_id.clone(),
        address: t.address.clone(),
        machine_id: t.ep.machine_id.clone(),
        cols: live.pty.0,
        rows: live.pty.1,
        state: term.get("state").and_then(Value::as_str).unwrap_or("live").to_owned(),
        pid: term.get("pid").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok()),
        created_ms: term.get("created_ms").and_then(Value::as_u64).or(created).unwrap_or(0),
    };
    let hello = ServerMsg::Hello { protocol: TERMINAL_PROTOCOL.into(), terminal: info, mode: live.mode, lease: t.leases.info(&t.address, Some(&who)), fit: live.fit };
    if socket.send(text(&hello)).await.is_err() {
        finish(&st, &t, &who, &live).await;
        return;
    }
    let mut lease_rx = t.leases.subscribe();
    lease_rx.mark_unchanged();
    let mut shutdown = st.shutdown.subscribe();
    let mut check = tokio::time::interval(Duration::from_millis(limits::SESSION_REVALIDATE_MS));
    check.tick().await;
    // Typed input since the last re-check (only that refreshes the session's idle clock).
    let mut active = false;
    // M10: a phone's or tablet's socket closes when its device is revoked, not at the next tick.
    let mobile = crate::mobile::socket_device(&headers);
    let mut cut = st.mobile.changes();
    // A change announced between the decision and the subscription.
    reconcile(&st, &t, &who, &mut live, &mut socket).await;
    loop {
        tokio::select! {
            _ = cut.changed(), if mobile.is_some() => {
                if !ws::still_valid(&st, &headers, &session_id, false) {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
            }
            item = live.stream.recv() => match item {
                Some(Stream::Data(bytes)) => {
                    let n = bytes.len();
                    if socket.send(Message::Binary(bytes.into())).await.is_err() { break; }
                    // Credit only what reached the browser: a slow browser slows the core, not memory.
                    t.ep.core.credit(live.channel, n).await;
                }
                Some(Stream::Resize { cols, rows }) => {
                    live.pty = (cols, rows);
                    if socket.send(text(&ServerMsg::Size { cols, rows })).await.is_err() { break; }
                }
                Some(Stream::Closed(v)) => {
                    let _ = socket.send(text(&ServerMsg::Exit { code: v.get("exit_code").and_then(Value::as_i64) })).await;
                    close_with(&mut socket, close::ENDED, "ended").await;
                    break;
                }
                Some(Stream::Lost) | None => {
                    let _ = socket.send(text(&ServerMsg::Lost { reason: LostReason::CoreLost })).await;
                    close_with(&mut socket, 1011, "core lost").await;
                    break;
                }
            },
            msg = socket.recv() => match msg {
                // M10: nothing is taken from a revoked phone (input, a take), whatever is queued.
                Some(Ok(_)) if crate::mobile::socket_cut(&st, mobile.as_deref()) => {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
                Some(Ok(Message::Binary(bytes))) => {
                    if current(&t, &who, &live) && input_allowed(live.mode, bytes.len()) {
                        t.ep.core.input(live.channel, &bytes).await;
                        active = true;
                    } else {
                        st.leases.refused(&who.ip);
                    }
                }
                Some(Ok(Message::Text(raw))) => {
                    let parsed = serde_json::from_str::<ClientMsg>(raw.as_str()).map_err(|e| e.to_string()).and_then(|m| m.check().map(|_| m));
                    match parsed {
                        Ok(m) => {
                            if !on_client(&st, &t, &who, &mut live, &mut socket, m).await { break; }
                        }
                        Err(e) => { let _ = socket.send(text(&ServerMsg::Error { code: "invalid".into(), message: e })).await; }
                    }
                }
                Some(Ok(Message::Ping(p))) => { let _ = socket.send(Message::Pong(p)).await; }
                Some(Ok(Message::Close(_))) | None => break,
                // A frame or message over 65 KiB (TM-20), or a broken frame.
                Some(Err(_)) => { close_with(&mut socket, close::TOO_LARGE, "too large").await; break; }
                Some(Ok(_)) => {}
            },
            changed = lease_rx.changed() => {
                if changed.is_err() { break; }
                if !reconcile(&st, &t, &who, &mut live, &mut socket).await { break; }
            }
            _ = shutdown.changed() => {
                let _ = socket.send(text(&ServerMsg::Lost { reason: LostReason::HubRestart })).await;
                close_with(&mut socket, 1001, "hub restart").await;
                break;
            }
            _ = check.tick() => {
                // Revoked, expired or idle sessions (or a request no longer from our Origin) lose
                // their terminals within 30 s.
                if !ws::still_valid(&st, &headers, &session_id, std::mem::take(&mut active)) {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
                if socket.send(Message::Ping(Default::default())).await.is_err() { break; }
            }
        }
    }
    finish(&st, &t, &who, &live).await;
}

async fn finish(st: &AppState, t: &Target, who: &ClientIdent, live: &Live) {
    t.ep.core.detach(live.channel).await;
    if live.mode == StreamMode::Control
        && let Some(e) = live.epoch
    {
        st.leases.control_closed(&t.leases, &t.address, who, e).await;
    }
}

/// Re-attaches this stream on the same socket with another mode: the new core channel first,
/// then the old one closed (input typed meanwhile is dropped, never buffered).
async fn switch(t: &Target, live: &mut Live, control: bool) -> anyhow::Result<()> {
    let size = if control && live.fit == Fit::Keep { live.pty } else { live.client };
    let att = t.ep.core.attach(&t.ep.target(&t.address), size.0, size.1, AttachOpts { observe: !control, resumed: true, history: 0, resize_notifications: true }).await?;
    let old = std::mem::replace(&mut live.channel, att.channel);
    live.stream = att.stream;
    t.ep.core.detach(old).await;
    if let Some(sz) = att.result.get("terminal").and_then(size_of) {
        live.pty = sz;
    }
    Ok(())
}

async fn promote(st: &AppState, t: &Target, who: &ClientIdent, live: &mut Live, socket: &mut WebSocket, epoch: u64) -> bool {
    if let Err(e) = switch(t, live, true).await {
        let _ = socket.send(text(&ServerMsg::Error { code: "not_found".into(), message: format!("{e}") })).await;
        return false;
    }
    live.mode = StreamMode::Control;
    live.epoch = Some(epoch);
    st.leases.control_opened(&t.leases, &t.address, who);
    let lease = t.leases.info(&t.address, Some(who));
    live.told = (lease.holder.as_ref().map(|h| h.label.clone()), lease.epoch);
    socket.send(text(&ServerMsg::Control { mode: StreamMode::Control, lease, reason: ControlReason::Granted })).await.is_ok()
}

async fn demote(st: &AppState, t: &Target, who: &ClientIdent, live: &mut Live, socket: &mut WebSocket, reason: ControlReason) -> bool {
    let epoch = live.epoch;
    if let Err(e) = switch(t, live, false).await {
        let _ = socket.send(text(&ServerMsg::Error { code: "not_found".into(), message: format!("{e}") })).await;
        return false;
    }
    live.mode = StreamMode::Observe;
    if let Some(e) = epoch {
        st.leases.control_closed(&t.leases, &t.address, who, e).await;
    }
    let lease = t.leases.info(&t.address, Some(who));
    live.epoch = lease.epoch;
    live.told = (lease.holder.as_ref().map(|h| h.label.clone()), lease.epoch);
    socket.send(text(&ServerMsg::Control { mode: StreamMode::Observe, lease, reason })).await.is_ok()
}

/// Brings this stream's mode in line with the lease: a controller whose (client, epoch) is no
/// longer current and whose replacement was announced is demoted in place; an observer of this
/// client whose grant no stream claimed yet (a take through `POST .../lease`) is promoted, then
/// announces it; observers hear of announced holder changes.
async fn reconcile(st: &AppState, t: &Target, who: &ClientIdent, live: &mut Live, socket: &mut WebSocket) -> bool {
    match live.mode {
        StreamMode::Control => {
            if live.epoch.is_some_and(|e| t.leases.holds(&t.address, who, e)) {
                return true;
            }
            let reason = if t.leases.mirror().doc.entry(&t.address).is_some() { ControlReason::Taken } else { ControlReason::Expired };
            demote(st, t, who, live, socket, reason).await
        }
        StreamMode::Observe => {
            let truth = t.leases.mirror();
            if let Some(e) = truth.doc.entry(&t.address)
                && e.holder.same_client(&who.client, &who.session)
                && t.leases.claim(&t.address, e.epoch)
            {
                let epoch = e.epoch;
                let ok = promote(st, t, who, live, socket, epoch).await;
                if live.mode == StreamMode::Control {
                    // This stream controls now: the take is announced (the previous holder demotes).
                    st.leases.announce(&t.leases, &t.address, Some(epoch));
                }
                return ok;
            }
            let shown = t.leases.shown();
            let entry = shown.doc.entry(&t.address);
            let now = (entry.map(|e| e.holder.label.clone()), entry.map(|e| e.epoch));
            if now == live.told {
                return true;
            }
            live.told = now;
            live.epoch = entry.map(|e| e.epoch);
            let reason = if entry.is_some() { ControlReason::Taken } else { ControlReason::Released };
            socket.send(text(&ServerMsg::Control { mode: StreamMode::Observe, lease: t.leases.info(&t.address, Some(who)), reason })).await.is_ok()
        }
    }
}

async fn on_client(st: &AppState, t: &Target, who: &ClientIdent, live: &mut Live, socket: &mut WebSocket, m: ClientMsg) -> bool {
    match m {
        ClientMsg::Ping {} => socket.send(text(&ServerMsg::Pong {})).await.is_ok(),
        // A resize reaches the PTY only from the current holder (a stale controller's is refused
        // like its input: it would override the new holder's size).
        ClientMsg::Resize { cols, rows } => {
            live.client = (cols, rows);
            if live.mode == StreamMode::Control && live.fit == Fit::Reflow {
                if current(t, who, live) {
                    t.ep.core.resize(live.channel, cols, rows).await;
                } else {
                    st.leases.refused(&who.ip);
                }
            }
            true
        }
        ClientMsg::Fit { mode } => {
            live.fit = mode;
            if live.mode == StreamMode::Control && mode == Fit::Reflow {
                if current(t, who, live) {
                    t.ep.core.resize(live.channel, live.client.0, live.client.1).await;
                } else {
                    st.leases.refused(&who.ip);
                }
            }
            true
        }
        ClientMsg::Take {} => {
            if current(t, who, live) {
                return true;
            }
            match st.leases.take(&t.leases, &t.address, who).await {
                Ok(epoch) => {
                    t.leases.claim(&t.address, epoch);
                    let ok = if live.mode == StreamMode::Control {
                        // Same stream, a stale epoch: take again in place.
                        live.epoch = Some(epoch);
                        let lease = t.leases.info(&t.address, Some(who));
                        live.told = (lease.holder.as_ref().map(|h| h.label.clone()), lease.epoch);
                        socket.send(text(&ServerMsg::Control { mode: StreamMode::Control, lease, reason: ControlReason::Granted })).await.is_ok()
                    } else {
                        promote(st, t, who, live, socket, epoch).await
                    };
                    // Announced after this stream controls: the previous holder is demoted now.
                    st.leases.announce(&t.leases, &t.address, Some(epoch));
                    ok
                }
                Err(e) => socket.send(text(&ServerMsg::Error { code: e.code().into(), message: e.to_string() })).await.is_ok(),
            }
        }
        ClientMsg::Release {} => {
            let Some(epoch) = live.epoch.filter(|_| live.mode == StreamMode::Control) else {
                return socket.send(text(&ServerMsg::Error { code: "not_holder".into(), message: "Only the holder releases".into() })).await.is_ok();
            };
            match st.leases.release(&t.leases, &t.address, who, epoch).await {
                Ok(_) => demote(st, t, who, live, socket, ControlReason::Released).await,
                Err(e) => socket.send(text(&ServerMsg::Error { code: e.code().into(), message: e.to_string() })).await.is_ok(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// Spike j: `terminal.send`, `terminal.keys` and `terminal.interrupt` inject input whatever the
    /// attach roles, so no client route may reach them. The Hub never names them as a core method
    /// and never requires them of its core; terminal input goes only through a stream's DATA,
    /// gated on the lease.
    #[test]
    fn no_route_reaches_send_keys_or_interrupt() {
        let sources = [
            include_str!("api.rs"),
            include_str!("api_v2.rs"),
            include_str!("attach_v2.rs"),
            include_str!("ws.rs"),
            include_str!("sync_ws.rs"),
            include_str!("workspace_ops.rs"),
            include_str!("workspace.rs"),
            include_str!("endpoint.rs"),
            include_str!("corewatch.rs"),
            include_str!("leases.rs"),
            include_str!("machines.rs"),
            include_str!("pairing.rs"),
            include_str!("devices.rs"),
            include_str!("main.rs"),
            include_str!("link.rs"),
            include_str!("relay.rs"),
        ];
        for method in ["terminal.send", "terminal.keys", "terminal.interrupt", "terminal.put"] {
            let literal = format!("\"{method}");
            for (i, src) in sources.iter().enumerate() {
                // The test's own list above is the only place these names appear in quotes.
                let hits = src.matches(&literal).count();
                let allowed = if i == 2 { 1 } else { 0 };
                assert_eq!(hits, allowed, "{method} named as a call in source #{i}");
            }
            assert!(!crate::core::USES.iter().any(|m| m.starts_with(method)), "{method} is not required of the core");
        }
    }
}
