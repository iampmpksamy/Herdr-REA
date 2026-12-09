//! Browser terminal streams to a desktop's terminal, relayed over its connector link (M08 slice
//! S7; docs/SESSION-CONTINUITY.md "Attaching from a browser"): `rea-terminal.v2`
//! (`/api/v2/attach/{core_id}/tN`) and `rea-terminal.v1` (`/api/v1/attach/<core_id>/tN`).
//!
//! The connector is the lease arbiter of its core and decides the mode (`stream.open`): `observe`
//! asks to watch; `auto` asks for control (the connector's auto rule grants it only when nobody
//! holds the terminal and the desktop does not show it, or this client started it, or this client
//! resumes its current epoch); `take` first takes the lease (`lease.take`, an interactive op
//! with its own op id) and then opens with that epoch. A machine whose policy has `control` off
//! is only ever watched. In-place demotion and promotion come from the connector as
//! `stream.mode` (v2 `control`; v1 closes with 4001 as in M07). The connector's arbiter (slice
//! S10) grants, takes, releases and expires leases and gates input and resize again on its own
//! view of `rea.control`.
//!
//! Output is relayed as it arrives and credited back only after the browser socket accepted it
//! (handed to the link in batches of 64 KiB, or when nothing more is queued; the link coalesces
//! them into one `stream.credit` per 128 KiB), so a slow browser slows the terminal's core
//! channel, never the Hub's memory, and a busy one never floods the connector. Input goes to the connector only while
//! the stream is in control mode; anything else is dropped and counted (`input_refused`), and the
//! connector checks the lease again. Nothing is buffered or replayed. The session is re-checked
//! every 30 s like every terminal socket.
//!
//! Input and resizes of a control stream share the link's outbound budget (200 messages per
//! second, burst 1000, with credit): what does not fit is dropped, never queued or replayed, and
//! the browser is told (`{type:'error', code:'input_dropped'}`, at most once a second per stream;
//! counted as `input_dropped` in `GET /api/v2/sync/status`), so a person who pastes faster than
//! the link carries sees that part of it did not reach the terminal.

use crate::link::{CREDIT_BATCH, Link, LinkError, RelayEvent};
use crate::{AppState, db, ws};
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket};
use axum::http::HeaderMap;
use rea_protocol::wire_connector::{ClosedReason, ErrorCode, Fit, ModeReason, StreamMode, StreamOpenParams, Want};
use rea_protocol::wire_sync::{HolderKindView, LeaseHolder, LeaseInfo};
use rea_protocol::wire_terminal::{AttachMode, AttachQuery, ClientMsg, ControlReason, LostReason, ServerMsg, TerminalInfo, close, input_allowed};
use rea_protocol::{TERMINAL_PROTOCOL, ids, limits};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// Which protocol the browser speaks.
pub enum Proto {
    V2(AttachQuery),
    /// v1: `{cols, rows, mode, resumed}` (no client id, no fit, no epoch).
    V1 { cols: u16, rows: u16, mode: String, resumed: bool },
}

fn text(m: &ServerMsg) -> Message {
    Message::Text(Utf8Bytes::from(serde_json::to_string(m).expect("serializable")))
}

fn ctl(v: Value) -> Message {
    Message::Text(Utf8Bytes::from(v.to_string()))
}

async fn close_with(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let _ = socket.send(Message::Close(Some(CloseFrame { code, reason: Utf8Bytes::from_static(reason) }))).await;
}

fn control_reason(r: ModeReason) -> ControlReason {
    match r {
        ModeReason::Taken => ControlReason::Taken,
        ModeReason::Released => ControlReason::Released,
        ModeReason::Expired => ControlReason::Expired,
        ModeReason::Granted => ControlReason::Granted,
        ModeReason::LocalTake => ControlReason::LocalTake,
    }
}

fn lease_info(mode: StreamMode, holder: Option<&str>, epoch: Option<u64>, enforced: bool) -> LeaseInfo {
    LeaseInfo { holder: holder.map(|l| LeaseHolder { label: l.to_owned(), kind: HolderKindView::Remote, you: mode == StreamMode::Control }), epoch, enforced }
}

/// The error frame (v2) or message (v1) for a failed open, and the close code.
fn open_failure(e: &LinkError) -> (String, String, u16, &'static str) {
    match e {
        LinkError::Remote(b) if b.code == ErrorCode::NotFound || b.code == ErrorCode::Invalid => ("not_found".into(), b.message.clone(), close::NO_TERMINAL, "no such terminal"),
        LinkError::Remote(b) if b.code == ErrorCode::CapabilityDisabled => ("capability_disabled".into(), b.message.clone(), close::FORBIDDEN, "not allowed on this machine"),
        LinkError::Busy => ("busy".into(), "Too many streams on this machine".into(), close::RATE, "busy"),
        other => {
            let (_, code, message, _) = other.rest();
            (code, message, 1011, "machine offline")
        }
    }
}

/// What the browser is told when input or a resize did not fit the link's budget.
const DROPPED: &str = "Some input did not reach the terminal: the link to that computer was busy. Nothing is queued or sent later; type it again.";

/// Counts one dropped input or resize; true when the browser was told less than a second ago.
fn dropped(link: &Link, told: &mut Option<std::time::Instant>) -> bool {
    link.stats.lock().unwrap_or_else(|p| p.into_inner()).input_dropped += 1;
    if told.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return true;
    }
    *told = Some(std::time::Instant::now());
    false
}

/// One relayed stream until either side ends it.
#[allow(clippy::too_many_arguments)]
pub async fn run(st: AppState, mut socket: WebSocket, link: Arc<Link>, core_id: String, address: String, proto: Proto, session_id: String, headers: HeaderMap, ip: String) {
    let v1 = matches!(proto, Proto::V1 { .. });
    let (cols, rows, mode, fit, resumed, client_id, epoch) = match &proto {
        Proto::V2(q) => (q.cols, q.rows, q.mode, q.fit, q.resumed, q.client_id.clone(), if q.resumed { q.epoch } else { None }),
        Proto::V1 { cols, rows, mode, resumed } => {
            let m = match mode.as_str() {
                "observe" => AttachMode::Observe,
                "take" => AttachMode::Take,
                _ => AttachMode::Auto,
            };
            (*cols, *rows, m, Fit::Reflow, *resumed, crate::leases::v1_client_id(), None)
        }
    };
    let client = crate::link::client_ref(&client_id, &session_id, &ws::client_label(&headers, v1));
    let policy = link.policy();
    let can_control = policy.remote_access && policy.capabilities.control;
    let mut want = match mode {
        AttachMode::Observe => Want::Observe,
        _ if !can_control => Want::Observe,
        _ => Want::Control,
    };
    let mut open_epoch = epoch;
    if mode == AttachMode::Take && can_control {
        let op_id = ids::new_id(ids::IdKind::Op);
        match link.request("lease.take", Some(&op_id), db::now_ms(), &client, json!({"address": address})).await {
            Ok(v) => open_epoch = v.get("epoch").and_then(Value::as_u64),
            Err(e) => {
                let (_, code, message, _) = e.rest();
                if !v1 {
                    let _ = socket.send(text(&ServerMsg::Error { code, message })).await;
                }
                want = Want::Observe;
            }
        }
    } else if mode != AttachMode::Observe && !can_control && !v1 {
        let _ = socket.send(text(&ServerMsg::Error { code: "capability_disabled".into(), message: "Control is off on this machine: watching only".into() })).await;
    }
    let params = StreamOpenParams { stream_id: 0, address: address.clone(), cols, rows, want, fit, history: limits::HISTORY_MAX, resumed, epoch: open_epoch };
    let (sid, opened, mut rx) = match link.open_stream(&client, params).await {
        Ok(x) => x,
        Err(e) => {
            let (code, message, close_code, why) = open_failure(&e);
            if v1 {
                let _ = socket.send(ctl(json!({"type": "error", "message": message}))).await;
                close_with(&mut socket, close::ENDED, why).await;
            } else {
                let _ = socket.send(text(&ServerMsg::Error { code, message })).await;
                close_with(&mut socket, close_code, why).await;
            }
            return;
        }
    };
    let mut mode = opened.mode;
    let mut lease_epoch = opened.epoch;
    let mut fit = fit;
    let mut client_size = (cols, rows);
    let term = &opened.terminal;
    let hello = if v1 {
        ctl(json!({"type": "hello", "protocol": ws::PROTOCOL, "mode": if mode == StreamMode::Control { "control" } else { "observe" },
                   "terminal": {"address": address, "ref": format!("{core_id}/{}", term.address), "cols": term.cols, "rows": term.rows, "state": term.state}}))
    } else {
        let info = TerminalInfo { core_id: core_id.clone(), address: term.address.clone(), machine_id: link.machine_id.clone(), cols: term.cols, rows: term.rows, state: term.state.clone(), pid: term.pid, created_ms: term.created_ms };
        let holder = opened.holder.as_ref().map(|h| h.label.clone()).or_else(|| (mode == StreamMode::Control).then(|| client.label.clone()));
        // `enforced` is the link's (desktop lease support and app 0.8.0 or later), as in every
        // later `control` frame of this stream.
        text(&ServerMsg::Hello { protocol: TERMINAL_PROTOCOL.into(), terminal: info, mode, lease: lease_info(mode, holder.as_deref(), lease_epoch, link.enforced), fit })
    };
    if socket.send(hello).await.is_err() {
        link.close_stream(sid);
        return;
    }
    let mut shutdown = st.shutdown.subscribe();
    let mut check = tokio::time::interval(Duration::from_millis(limits::SESSION_REVALIDATE_MS));
    check.tick().await;
    let mut active = false;
    let mut uncredited = 0usize;
    let refused = |st: &AppState, link: &Link| {
        st.leases.refused(&ip);
        link.stats.lock().unwrap_or_else(|p| p.into_inner()).input_refused += 1;
    };
    // Input or a resize over the link's outbound budget: dropped (never queued), counted, and
    // the browser told at most once a second.
    let mut dropped_told: Option<std::time::Instant> = None;
    // M10: a phone's or tablet's socket closes when its device is revoked, not at the next tick.
    let mobile = crate::mobile::socket_device(&headers);
    let mut cut = st.mobile.changes();
    loop {
        tokio::select! {
            _ = cut.changed(), if mobile.is_some() => {
                if !ws::still_valid(&st, &headers, &session_id, false) {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
            }
            ev = rx.recv() => match ev {
                Some(RelayEvent::Data(bytes)) => {
                    let n = bytes.len();
                    if socket.send(Message::Binary(bytes.into())).await.is_err() { break; }
                    // Credit only what reached the browser.
                    uncredited += n;
                    if uncredited >= CREDIT_BATCH || rx.is_empty() {
                        link.credit(sid, uncredited);
                        uncredited = 0;
                    }
                }
                Some(RelayEvent::Size(c, r)) => {
                    if !v1 && socket.send(text(&ServerMsg::Size { cols: c, rows: r })).await.is_err() { break; }
                }
                Some(RelayEvent::Mode(m)) => {
                    let was = mode;
                    mode = m.mode;
                    lease_epoch = m.epoch;
                    if v1 {
                        if was == StreamMode::Control && mode == StreamMode::Observe {
                            let _ = socket.send(ctl(json!({"type": "control", "mode": "observe", "reason": "taken by another device"}))).await;
                            close_with(&mut socket, close::V1_DEMOTED, "control taken").await;
                            break;
                        }
                    } else {
                        let holder = m.holder.as_ref().map(|h| h.label.clone());
                        let lease = lease_info(mode, holder.as_deref(), lease_epoch, link.enforced);
                        if socket.send(text(&ServerMsg::Control { mode, lease, reason: control_reason(m.reason) })).await.is_err() { break; }
                    }
                }
                Some(RelayEvent::Closed(reason, code)) => {
                    match reason {
                        ClosedReason::Exit | ClosedReason::Removed => {
                            if v1 {
                                let _ = socket.send(ctl(json!({"type": "exit", "reason": null, "exit_code": code}))).await;
                            } else {
                                let _ = socket.send(text(&ServerMsg::Exit { code })).await;
                            }
                            close_with(&mut socket, close::ENDED, "ended").await;
                        }
                        ClosedReason::Policy => {
                            let _ = socket.send(text(&ServerMsg::Error { code: "capability_disabled".into(), message: "Remote access was turned off on this machine".into() })).await;
                            close_with(&mut socket, close::FORBIDDEN, "policy").await;
                        }
                        ClosedReason::Revoked => {
                            let _ = socket.send(text(&ServerMsg::Lost { reason: LostReason::MachineRevoked })).await;
                            close_with(&mut socket, close::FORBIDDEN, "revoked").await;
                        }
                        ClosedReason::Lost | ClosedReason::Error => {
                            let r = if reason == ClosedReason::Lost { LostReason::ProgramLost } else { LostReason::CoreLost };
                            let _ = socket.send(text(&ServerMsg::Lost { reason: r })).await;
                            close_with(&mut socket, 1011, "lost").await;
                        }
                    }
                    return;
                }
                Some(RelayEvent::Lost(reason)) => {
                    if v1 {
                        let _ = socket.send(ctl(json!({"type": "lost", "reason": "the desktop link dropped"}))).await;
                    } else {
                        let _ = socket.send(text(&ServerMsg::Lost { reason })).await;
                    }
                    let code = match reason {
                        LostReason::MachineRevoked => close::FORBIDDEN,
                        LostReason::HubRestart => 1001,
                        _ => 1011,
                    };
                    close_with(&mut socket, code, "lost").await;
                    return;
                }
                None => {
                    let _ = socket.send(text(&ServerMsg::Lost { reason: LostReason::MachineOffline })).await;
                    close_with(&mut socket, 1011, "lost").await;
                    return;
                }
            },
            msg = socket.recv() => match msg {
                // M10: nothing is taken from a revoked phone (input, a take), whatever is queued.
                Some(Ok(_)) if crate::mobile::socket_cut(&st, mobile.as_deref()) => {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
                Some(Ok(Message::Binary(bytes))) => {
                    if input_allowed(mode, bytes.len()) {
                        if link.input(sid, &bytes) {
                            active = true;
                        } else if !dropped(&link, &mut dropped_told) && !v1 {
                            let _ = socket.send(text(&ServerMsg::Error { code: "input_dropped".into(), message: DROPPED.into() })).await;
                        }
                    } else {
                        refused(&st, &link);
                        if v1 {
                            let _ = socket.send(ctl(json!({"type": "error", "message": "watching only: take control to type"}))).await;
                        }
                    }
                }
                Some(Ok(Message::Text(raw))) => {
                    if v1 {
                        let Ok(v) = serde_json::from_str::<Value>(raw.as_str()) else { continue };
                        match v["type"].as_str() {
                            Some("resize") if mode == StreamMode::Control => {
                                let c = v["cols"].as_u64().unwrap_or(0) as u16;
                                let r = v["rows"].as_u64().unwrap_or(0) as u16;
                                if (limits::COLS_MIN..=limits::COLS_MAX).contains(&c) && (limits::ROWS_MIN..=limits::ROWS_MAX).contains(&r) {
                                    link.resize(sid, c, r);
                                }
                            }
                            Some("ping") => { let _ = socket.send(ctl(json!({"type": "pong"}))).await; }
                            _ => {}
                        }
                        continue;
                    }
                    let parsed = serde_json::from_str::<ClientMsg>(raw.as_str()).map_err(|e| e.to_string()).and_then(|m| m.check().map(|_| m));
                    let m = match parsed {
                        Ok(m) => m,
                        Err(e) => { let _ = socket.send(text(&ServerMsg::Error { code: "invalid".into(), message: e })).await; continue; }
                    };
                    match m {
                        ClientMsg::Ping {} => { let _ = socket.send(text(&ServerMsg::Pong {})).await; }
                        ClientMsg::Resize { cols: c, rows: r } => {
                            client_size = (c, r);
                            if mode == StreamMode::Control && fit == Fit::Reflow {
                                if !link.resize(sid, c, r) && !dropped(&link, &mut dropped_told) {
                                    let _ = socket.send(text(&ServerMsg::Error { code: "input_dropped".into(), message: DROPPED.into() })).await;
                                }
                            } else if mode != StreamMode::Control {
                                refused(&st, &link);
                            }
                        }
                        ClientMsg::Fit { mode: f } => {
                            fit = f;
                            if mode == StreamMode::Control && f == Fit::Reflow {
                                link.resize(sid, client_size.0, client_size.1);
                            }
                        }
                        ClientMsg::Take {} => {
                            if mode == StreamMode::Control { continue; }
                            if !link.policy().capabilities.control {
                                let _ = socket.send(text(&ServerMsg::Error { code: "capability_disabled".into(), message: "Control is off on this machine".into() })).await;
                                continue;
                            }
                            // The connector writes the take and promotes this stream in place
                            // (stream.mode granted), demoting the previous holder's.
                            let op_id = ids::new_id(ids::IdKind::Op);
                            if let Err(e) = link.request("lease.take", Some(&op_id), db::now_ms(), &client, json!({"address": address})).await {
                                let (_, code, message, _) = e.rest();
                                let _ = socket.send(text(&ServerMsg::Error { code, message })).await;
                            }
                        }
                        ClientMsg::Release {} => {
                            let Some(e) = lease_epoch.filter(|_| mode == StreamMode::Control) else {
                                let _ = socket.send(text(&ServerMsg::Error { code: "not_holder".into(), message: "Only the holder releases".into() })).await;
                                continue;
                            };
                            if let Err(e) = link.request("lease.release", None, db::now_ms(), &client, json!({"address": address, "epoch": e})).await {
                                let (_, code, message, _) = e.rest();
                                let _ = socket.send(text(&ServerMsg::Error { code, message })).await;
                            }
                        }
                    }
                }
                Some(Ok(Message::Ping(p))) => { let _ = socket.send(Message::Pong(p)).await; }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(_)) => { close_with(&mut socket, close::TOO_LARGE, "too large").await; break; }
                Some(Ok(_)) => {}
            },
            _ = shutdown.changed() => {
                let _ = socket.send(text(&ServerMsg::Lost { reason: LostReason::HubRestart })).await;
                close_with(&mut socket, 1001, "hub restart").await;
                break;
            }
            _ = check.tick() => {
                if !ws::still_valid(&st, &headers, &session_id, std::mem::take(&mut active)) {
                    close_with(&mut socket, close::AUTH, "session ended").await;
                    break;
                }
                if socket.send(Message::Ping(Default::default())).await.is_err() { break; }
            }
        }
    }
    link.close_stream(sid);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Input or a resize that does not fit the link's outbound budget is counted every time, and
    /// the browser is told at most once a second (never queued: the caller drops it).
    #[test]
    fn dropped_input_is_counted_and_told_at_most_once_a_second() {
        let (link, _out, _cmd) = crate::link::tests::test_link("dv_x", "mc_x", "0f1e2d3c4b5a69788796a5b4c3d2e1f0", 8, None);
        let mut told = None;
        assert!(!dropped(&link, &mut told), "the first drop is told");
        assert!(dropped(&link, &mut told) && dropped(&link, &mut told), "then quiet for a second");
        assert_eq!(link.stats.lock().unwrap().input_dropped, 3);
        told = Some(std::time::Instant::now() - Duration::from_millis(1100));
        assert!(!dropped(&link, &mut told), "told again after a second");
        assert_eq!(link.stats.lock().unwrap().input_dropped, 4);
    }
}
