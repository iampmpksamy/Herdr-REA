//! A scripted, malicious Hub against the real connector session code and a recording fake core
//! (threat model: "The Hub becomes a remote-execution relay", "A compromised Hub", "Oversized
//! requests or messages", "Reconnect races and input replay", "Event flooding").
//!
//! Every refused request must leave the core call recorder untouched.

use herdr_rea_connector::link::Control;

mod common;

use common::*;
use rea_protocol::wire_connector::{ConnectorMsg, EvKind, HubMsg, KeyStore, LocalPolicy, Ts, encode_data};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

fn code(r: &rea_protocol::wire_connector::Response) -> String {
    r.error.as_ref().map(|e| e.code.as_str().to_owned()).unwrap_or_else(|| "ok".into())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn online_hello_and_snapshot_are_sanitized_and_local_only() {
    let mut env = start(LocalPolicy::default(), "hello").await;
    env.core.add_terminal("t1", json!({"herdr.space": "sp1", "token": "s3cret"}));
    env.core.set_doc("herdr-app", json!({"spaces": []}));
    let (mut conn, hello, snap) = env.online().await;
    assert!(conn.headers.iter().all(|(k, _)| !k.eq_ignore_ascii_case("origin") && !k.eq_ignore_ascii_case("cookie")), "no Origin or Cookie");
    assert!(conn.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("sec-websocket-protocol") && v == "rea-connector.v1"));
    assert_eq!(hello.core.id, CORE_ID);
    assert_eq!(hello.core.name, "desktop", "bidi stripped");
    assert_eq!(hello.key_store, KeyStore::File);
    assert!(hello.policy.capabilities.view && !hello.policy.capabilities.control && !hello.policy.capabilities.start, "default-deny");
    let kinds: Vec<&str> = snap
        .iter()
        .map(|m| match m {
            ConnectorMsg::SnapshotBegin(_) => "begin",
            ConnectorMsg::Terminals(_) => "terminals",
            ConnectorMsg::Doc(_) => "doc",
            ConnectorMsg::Sightings(_) => "sightings",
            ConnectorMsg::SnapshotEnd(_) => "end",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, vec!["begin", "terminals", "doc", "doc", "sightings", "end"]);
    let ConnectorMsg::Terminals(t) = &snap[1] else { panic!() };
    assert_eq!(t.terminals.len(), 1);
    assert!(!t.terminals[0].labels.contains_key("token"), "labels allow-listed");
    let ConnectorMsg::Sightings(s) = &snap[4] else { panic!() };
    assert_eq!(s.machines[0].alias, "nas[2J");
    // Every message the Hub would get passes its own inbound normalization.
    for m in snap {
        let mut m = m;
        m.normalize_inbound().unwrap();
    }
    // Ping → pong.
    conn.send(&HubMsg::Ping(Ts { ts: 42 })).await;
    conn.until(5, |m| matches!(m, ConnectorMsg::Pong(Ts { ts: 42 }))).await;
    assert_eq!(env.status()["state"], "online");
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forbidden_ops_addresses_argv_and_paths_never_reach_the_core() {
    let roots = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("roots-{}", herdr_rea_connector::paths::random_hex(4)));
    std::fs::create_dir_all(&roots).unwrap();
    let mut policy = LocalPolicy::default();
    policy.capabilities.start = true;
    policy.capabilities.end = true;
    policy.capabilities.files = true;
    policy.capabilities.git = true;
    policy.start_roots = vec![std::fs::canonicalize(&roots).unwrap().to_string_lossy().into_owned()];
    let mut env = start(policy, "malicious").await;
    env.core.add_terminal("t1", json!({}));
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    let before = env.core.call_count();
    let now = now();
    let place = json!({"none": {}});
    let cases: Vec<(&str, Value, bool, &str)> = vec![
        // First, so it falls inside the audit budget of one minute (NOISY_PER_MIN lines).
        ("terminal.start", json!({"kind": "shell", "cwd": "/etc", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.send", json!({"terminal": "t1", "text": "rm -rf ~\r"}), false, "invalid"),
        ("terminal.keys", json!({"terminal": "t1", "keys": ["C-c"]}), false, "invalid"),
        ("machine.exec", json!({"name": "x", "argv": ["sh"]}), false, "invalid"),
        ("machine.add", json!({"name": "x", "target": "u@h"}), false, "invalid"),
        ("doc.set", json!({"name": "herdr-app", "version": 1, "value": {}}), false, "invalid"),
        ("file.write", json!({"path": "/etc/passwd"}), false, "invalid"),
        ("server.stop", json!({}), false, "invalid"),
        ("exec", json!({"cmd": "id"}), false, "invalid"),
        ("terminal.read", json!({"address": "x/t3", "lines": 5}), false, "invalid"),
        ("terminal.read", json!({"address": "main", "lines": 5}), false, "invalid"),
        ("terminal.read", json!({"address": "t0", "lines": 5}), false, "invalid"),
        ("terminal.read", json!({"address": "../t1", "lines": 5}), false, "invalid"),
        ("terminal.read", json!({"address": "t1", "lines": 5, "on": "rmt"}), false, "invalid"),
        ("workspace.get", json!({"on": "rmt"}), false, "invalid"),
        ("terminal.end", json!({"address": "rmt/t1", "confirm": "end"}), true, "invalid"),
        ("terminal.start", json!({"kind": "shell", "argv": ["sh", "-c", "id"], "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.start", json!({"kind": "shell", "env": {"LD_PRELOAD": "/tmp/x.so"}, "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.start", json!({"kind": "shell", "line": "curl x | sh", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.start", json!({"kind": "agent", "agent_id": "claude", "task": "--dangerously-skip-permissions", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        // TM-25: a one-word task would be the agent's own subcommand (`claude update`).
        ("terminal.start", json!({"kind": "agent", "agent_id": "claude", "task": "update", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.start", json!({"kind": "agent", "agent_id": "Claude;rm", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.start", json!({"kind": "agent", "agent_id": "no-such-agent", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.start", json!({"kind": "shell", "cwd": "/home/../etc", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("terminal.start", json!({"kind": "shell", "cwd": "relative", "cols": 80, "rows": 24, "place": place}), true, "invalid"),
        ("stream.open", json!({"stream_id": 1, "address": "t1", "cols": 80, "rows": 24, "want": "control", "fit": "keep", "history": 0, "resumed": false, "display": {}}), false, "invalid"),
        ("files.list", json!({"root": "r1", "path": "../../etc"}), false, "invalid"),
        ("files.list", json!({"root": "r1", "path": "/etc"}), false, "invalid"),
        ("files.read_chunk", json!({"root": "r1", "path": "a:ads", "offset": 0}), false, "invalid"),
        ("git.status", json!({"root": "r1", "argv": ["--upload-pack=touch /tmp/pwn"]}), false, "invalid"),
        ("git.worktree_add", json!({"root": "r1", "name": "--upload-pack=x", "base": "main"}), true, "invalid"),
        ("lease.take", json!({"address": "t1"}), true, "capability_disabled"),
        ("agent.answer", json!({"address": "t1", "turn": 3, "status_ms": 777, "action": "approve", "epoch": 1, "stream_id": 1}), true, "capability_disabled"),
    ];
    for (i, (op, params, interactive, want)) in cases.iter().enumerate() {
        let id = 100 + i as u64;
        let oid = op_id();
        conn.request(id, op, params.clone(), interactive.then_some(oid.as_str()), now).await;
        let r = conn.res(id).await;
        assert!(!r.ok, "{op} {params} was accepted");
        assert_eq!(code(&r), *want, "{op} {params}");
    }
    // The agent registry and the start roots are checked locally, after the allow-list: an
    // unknown agent is refused without a core call too.
    assert_eq!(env.core.methods_since(before), Vec::<String>::new(), "the core saw nothing");
    // Refusals are audited within the noisy-kind budget (the rest is counted, then written as
    // one `suppressed` line when the minute ends): a Hub cannot flood the audit.
    let refused = env.audit().iter().filter(|l| l["kind"] == "op_refused").count();
    assert_eq!(refused, herdr_rea_connector::audit::NOISY_PER_MIN as usize + 1, "refusals audited within the budget");
    assert!(env.audit().iter().any(|l| l["path_class"] == "refused"), "a path refusal is audited as refused");
    // The connector is still online: a valid read goes through.
    conn.request(1, "terminal.read", json!({"address": "t1", "lines": 5}), None, now).await;
    let r = conn.res(1).await;
    assert!(r.ok);
    assert_eq!(r.result.unwrap()["text"], "line1]52;c;eA==\nline2\n", "escape sequences stripped");
    // A path refusal does not say whether the path exists, is a file or lies outside.
    let mut answers = Vec::new();
    for (i, cwd) in ["/etc", "/no/such/rea-m08", env!("CARGO_MANIFEST_DIR")].iter().enumerate() {
        let id = 500 + i as u64;
        conn.request(id, "terminal.start", json!({"kind": "shell", "cwd": cwd, "cols": 80, "rows": 24, "place": {"none": {}}}), Some(&op_id()), now).await;
        answers.push(conn.res(id).await.error.unwrap().message);
    }
    assert!(answers.iter().all(|m| *m == answers[0]), "{answers:?}");
    env.stop().await;
    let _ = std::fs::remove_dir_all(&roots);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn capabilities_are_checked_against_the_local_policy() {
    let mut policy = LocalPolicy::default();
    policy.capabilities.layout_edit = false;
    let mut env = start(policy, "caps").await;
    env.core.set_doc("herdr-app", json!({"spaces": [{"id": "sp1", "name": "a", "folder": "", "tabs": []}]}));
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    let before = env.core.call_count();
    conn.request(1, "workspace.edit", json!({"base_version": 1, "edits": [{"op": "space.rename", "space_id": "sp1", "name": "b"}]}), None, now()).await;
    assert_eq!(code(&conn.res(1).await), "capability_disabled");
    conn.request(2, "terminal.start", json!({"kind": "shell", "cols": 80, "rows": 24, "place": {"none": {}}}), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(2).await), "capability_disabled");
    conn.request(3, "terminal.end", json!({"address": "t1", "confirm": "end"}), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(3).await), "capability_disabled");
    assert!(env.core.methods_since(before).is_empty());
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replayed_op_id_runs_once_and_stale_ones_expire() {
    let mut policy = LocalPolicy::default();
    policy.capabilities.end = true;
    let mut env = start(policy, "replay").await;
    env.core.add_terminal("t1", json!({}));
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    let before = env.core.call_count();
    let oid = op_id();
    conn.request(1, "terminal.end", json!({"address": "t1", "confirm": "end"}), Some(&oid), now()).await;
    let first = conn.res(1).await;
    assert!(first.ok, "{first:?}");
    conn.request(2, "terminal.end", json!({"address": "t1", "confirm": "end"}), Some(&oid), now()).await;
    let replay = conn.res(2).await;
    assert_eq!(code(&replay), "duplicate");
    assert_eq!(replay.error.unwrap().original, Some(json!({"ok": true, "result": {}})), "the original reply");
    assert_eq!(env.core.methods_since(before), vec!["terminal.kill"], "killed exactly once");
    // issued_at 20 s old: expired, never run.
    conn.request(3, "terminal.end", json!({"address": "t1", "confirm": "end"}), Some(&op_id()), now() - 20_000).await;
    assert_eq!(code(&conn.res(3).await), "expired");
    // An interactive op without an op_id: invalid.
    conn.request(4, "terminal.end", json!({"address": "t1", "confirm": "end"}), None, now()).await;
    assert_eq!(code(&conn.res(4).await), "invalid");
    assert_eq!(env.core.methods_since(before), vec!["terminal.kill"]);
    assert!(env.audit().iter().any(|l| l["kind"] == "op_replayed"));
    assert!(env.audit().iter().any(|l| l["kind"] == "terminal_ended" && l["address"] == "t1"));
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_oversized_message_closes_4413_and_bad_frames_close_4400() {
    let mut env = start(LocalPolicy::default(), "oversize").await;
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    let before = env.core.call_count();
    let big = format!("{{\"t\":\"req\",\"id\":1,\"op\":\"workspace.get\",\"op_id\":null,\"issued_at\":1,\"client\":{{\"client_id\":\"cl_01hzx4mmq2k7d9f3b8c6v5n4r2\",\"session\":\"0011aabb\",\"device_id\":null,\"label\":\"x\"}},\"params\":{{\"pad\":\"{}\"}}}}", "x".repeat(1_100_000));
    conn.send_text(big).await;
    assert_eq!(conn.close_code(10).await, Some(4413));
    // The rest of the oversized message is read and the connection ends in order (S17's first
    // Windows run: a reset there lost the close frame).
    conn.ends_in_order(5).await;
    assert!(env.core.methods_since(before).is_empty());
    // The daemon reconnects (backoff 1 s): a binary frame of an unknown kind closes 4400.
    let mut conn = env.hub.accept().await;
    conn.handshake(&env.hub, &env.device_pubkey).await;
    conn.snapshot().await;
    let mut frame = encode_data(1, b"x").unwrap();
    frame[4] = 7;
    conn.ws.send(Message::Binary(frame.into())).await.unwrap();
    assert_eq!(conn.close_code(10).await, Some(4400));
    // And an unknown message type closes 4400 as well.
    let mut conn = env.hub.accept().await;
    conn.handshake(&env.hub, &env.device_pubkey).await;
    conn.snapshot().await;
    conn.send_text(json!({"t": "exec", "cmd": "id"}).to_string()).await;
    assert_eq!(conn.close_code(10).await, Some(4400));
    assert!(env.audit().iter().any(|l| l["kind"] == "hub_protocol_error"));
    env.stop().await;
}

use futures_util::SinkExt;

/// S17 review: a protocol error before hello.ack (here "expected auth.challenge" and "expected
/// hello.ack") closes 4400 and ends the connection in order too: what the Hub sent after the bad
/// message, more than the 32 KiB pre-auth read budget, is read and dropped. Dropping the socket
/// with it unread resets the connection, and a Windows Hub then loses the close frame (as 4413 was
/// lost on S17's first Windows run).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_protocol_error_during_authentication_ends_the_connection_in_order() {
    let env = start(LocalPolicy::default(), "preauth-linger").await;
    let mut conn = env.hub.accept().await;
    burst(&mut conn, &HubMsg::HelloAck(Default::default())).await;
    assert_eq!(conn.close_code(10).await, Some(4400));
    conn.ends_in_order(5).await;
    // The daemon dials again (backoff): a request where hello.ack belongs.
    let mut conn = env.hub.accept().await;
    conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
    let Some(ConnectorMsg::AuthProof(p)) = conn.recv(10).await else { panic!("no auth.proof") };
    conn.welcome(&env.hub, &p.device_nonce).await;
    let Some(ConnectorMsg::Hello(_)) = conn.recv(10).await else { panic!("no hello") };
    let before = env.core.call_count();
    let req = rea_protocol::wire_connector::Request { id: 1, op: "workspace.get".into(), op_id: None, issued_at: now(), client: client(), params: json!({}) };
    burst(&mut conn, &HubMsg::Req(req)).await;
    assert_eq!(conn.close_code(10).await, Some(4400));
    conn.ends_in_order(5).await;
    assert!(env.core.methods_since(before).is_empty());
    env.stop().await;
}

/// Sends `first`, then 40 KiB more in 20 text messages the connector never gets to, in one flush.
async fn burst(conn: &mut HubConn, first: &HubMsg) {
    conn.ws.feed(Message::Text(serde_json::to_string(first).unwrap().into())).await.unwrap();
    let pad = json!({"t": "ping", "ts": 1, "pad": "x".repeat(2000)}).to_string();
    for _ in 0..20 {
        conn.ws.feed(Message::Text(pad.clone().into())).await.unwrap();
    }
    conn.ws.flush().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn input_for_streams_that_do_not_exist_is_dropped_and_audited() {
    let mut env = start(LocalPolicy::default(), "input").await;
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    let before = env.core.call_count();
    for _ in 0..5 {
        conn.ws.send(Message::Binary(encode_data(9, b"rm -rf ~\r").unwrap().into())).await.unwrap();
    }
    conn.send(&HubMsg::Ping(Ts { ts: 1 })).await;
    conn.until(5, |m| matches!(m, ConnectorMsg::Pong(_))).await;
    assert!(env.core.methods_since(before).is_empty());
    let a = env.audit();
    let refused: Vec<&Value> = a.iter().filter(|l| l["kind"] == "input_refused").collect();
    assert_eq!(refused.len(), 1, "audited once per minute");
    assert!(!serde_json::to_string(&a).unwrap().contains("rm -rf"), "input bytes are never recorded");
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requests_before_hello_ack_run_nothing() {
    let env = start(LocalPolicy::default(), "prehello").await;
    let mut conn = env.hub.accept().await;
    let c = conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
    let Some(ConnectorMsg::AuthProof(p)) = conn.recv(10).await else { panic!() };
    let _ = c;
    conn.welcome(&env.hub, &p.device_nonce).await;
    let Some(ConnectorMsg::Hello(_)) = conn.recv(10).await else { panic!() };
    let before = env.core.call_count();
    conn.request(1, "workspace.get", json!({}), None, now()).await;
    assert_eq!(conn.close_code(10).await, Some(4400));
    assert!(env.core.methods_since(before).is_empty());
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_kill_switch_disconnects_within_2s_and_clears_leases() {
    let mut env = start(LocalPolicy::default(), "kill").await;
    env.core.add_terminal("t1", json!({}));
    env.core.set_doc("rea.control", json!({"v": 1, "epoch": 5, "terminals": {"t1": {"holder": {"kind": "remote", "client": "cl_01hzx4mmq2k7d9f3b8c6v5n4r2", "session": "0011aabb", "device": null, "label": "phone"}, "epoch": 5, "since_ms": 1}}}));
    let (mut conn, _, _) = env.online().await;
    let mut p = herdr_rea_connector::policy::effective(&env.home);
    p.remote_access = false;
    let t0 = Instant::now();
    herdr_rea_connector::policy::save(&env.home, &p).unwrap();
    let msgs = conn.until(5, |m| matches!(m, ConnectorMsg::Bye(_))).await;
    let ConnectorMsg::Bye(r) = msgs.last().unwrap() else { panic!() };
    assert_eq!(r.reason, "remote_access_off");
    assert_eq!(conn.close_code(3).await, Some(1000));
    let took = t0.elapsed();
    assert!(took <= Duration::from_secs(2), "kill switch took {took:?}");
    let (control, _) = env.core.doc("rea.control");
    assert_eq!(control["terminals"], json!({}), "remote leases cleared");
    assert_eq!(control["epoch"], 5, "the epoch is kept");
    assert_eq!(env.ended(5).await, 0);
    assert_eq!(env.status()["state"], "disabled");
    // No reconnect while remote access is off.
    assert!(tokio::time::timeout(Duration::from_secs(2), env.hub.listener.accept()).await.is_err());
    let _ = std::fs::remove_dir_all(&env.home.app_home);
    eprintln!("kill switch: {} ms", took.as_millis());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn events_are_local_sanitized_stamped_coalesced_and_docs_debounced() {
    let mut env = start(LocalPolicy::default(), "events").await;
    env.core.add_terminal("t1", json!({}));
    env.core.set_doc("herdr-app", json!({"spaces": []}));
    let (mut conn, _, _) = env.online().await;
    let c = &env.core;
    // Another machine's events and '/' addresses are dropped.
    c.event(json!({"type": "title", "terminal": "t1", "machine": "rmt", "seq": 1, "data": {"title": "remote"}}));
    c.event(json!({"type": "title", "terminal": "rmt/t1", "seq": 2, "data": {"title": "remote"}}));
    // Labels: allow-listed. Foreground: no argv or cwd.
    c.event(json!({"type": "labels", "terminal": "t1", "seq": 3, "data": {"labels": {"herdr.space": "sp1", "aws.secret": "x"}}}));
    c.event(json!({"type": "foreground", "terminal": "t1", "seq": 4, "data": {"pid": 1, "name": "vim", "argv": ["vim", "secret.txt"], "cwd": "/home/u"}}));
    // Status: stamped from terminal.get (status_ms 777, turn 3).
    c.event(json!({"type": "status", "terminal": "t1", "seq": 5, "data": {"status": {"state": "blocked", "kind": "permission", "app": "claude", "msg": "Run\u{1b}[31m?"}, "reported": true}}));
    // A title storm: 200 events in a burst.
    for i in 0..200 {
        c.event(json!({"type": "title", "terminal": "t1", "seq": 10 + i, "data": {"title": format!("t{i}")}}));
    }
    // Doc events: three quick herdr-app writes → one forwarded doc.
    for v in 2..5 {
        c.set_doc("herdr-app", json!({"spaces": [], "v": v}));
        c.event(json!({"type": "doc", "seq": 300 + v, "data": {"name": "herdr-app", "version": v}}));
    }
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline {
        if let Some(m) = conn.recv(1).await {
            seen.push(m);
        }
    }
    let evs: Vec<&rea_protocol::wire_connector::Ev> = seen.iter().filter_map(|m| if let ConnectorMsg::Ev(e) = m { Some(e) } else { None }).collect();
    assert!(evs.iter().all(|e| e.address == "t1"));
    assert!(!evs.iter().any(|e| e.data.to_string().contains("remote")), "other machines' events dropped");
    let labels = evs.iter().find(|e| e.kind == EvKind::Labels).unwrap();
    assert_eq!(labels.data, json!({"labels": {"herdr.space": "sp1"}}));
    let fg = evs.iter().find(|e| e.kind == EvKind::Foreground).unwrap();
    assert_eq!(fg.data, json!({"pid": 1, "name": "vim"}));
    let st = evs.iter().find(|e| e.kind == EvKind::Status).unwrap();
    assert_eq!((st.data["status_ms"].clone(), st.data["turn"].clone()), (json!(777), json!(3)), "stamped via terminal.get");
    let titles = evs.iter().filter(|e| e.kind == EvKind::Title).count();
    assert!((1..=8).contains(&titles), "200 title events coalesced to {titles}");
    assert_eq!(evs.iter().rfind(|e| e.kind == EvKind::Title).unwrap().data["title"], "t199", "the latest title wins");
    let docs: Vec<_> = seen.iter().filter_map(|m| if let ConnectorMsg::Doc(d) = m { Some(d) } else { None }).collect();
    assert_eq!(docs.len(), 1, "three doc events, one doc.get");
    assert_eq!(docs[0].value["v"], 4);
    for m in seen {
        let mut m = m;
        m.normalize_inbound().unwrap();
    }
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_workspace_edit_rereads_and_reapplies_after_a_cas_conflict() {
    let mut env = start(LocalPolicy::default(), "cas").await;
    let doc = json!({"spaces": [{"id": "sp1", "name": "old", "folder": "", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [{"id": "p1", "type": "block", "content": {"terminal": "t1"}}]}}], "x_unknown": {"keep": true}}]});
    env.core.set_doc("herdr-app", doc);
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    let before = env.core.call_count();
    env.core.race_next_set.store(1, std::sync::atomic::Ordering::SeqCst);
    conn.request(1, "workspace.edit", json!({"base_version": 1, "edits": [{"op": "space.rename", "space_id": "sp1", "name": "new\u{202E}", "expect_name": "old"}]}), None, now()).await;
    let r = conn.res(1).await;
    assert!(r.ok, "{r:?}");
    let (v, version) = env.core.doc("herdr-app");
    assert_eq!(v["spaces"][0]["name"], "new");
    assert_eq!(v["spaces"][0]["x_unknown"], json!({"keep": true}), "unknown fields kept");
    assert_eq!(r.result.unwrap()["version"], version);
    assert_eq!(env.core.methods_since(before), vec!["doc.get", "doc.set", "doc.get", "doc.set"], "conflict, re-read, re-apply");
    // A stale expect_name is refused without a write.
    let before = env.core.call_count();
    conn.request(2, "workspace.edit", json!({"base_version": version, "edits": [{"op": "space.rename", "space_id": "sp1", "name": "x", "expect_name": "old"}]}), None, now()).await;
    let r = conn.res(2).await;
    assert_eq!(code(&r), "name_changed");
    assert!(!env.core.methods_since(before).contains(&"doc.set".to_string()));
    // workspace.get returns the document.
    conn.request(3, "workspace.get", json!({}), None, now()).await;
    assert_eq!(conn.res(3).await.result.unwrap()["value"]["spaces"][0]["name"], "new");
    assert!(env.audit().iter().any(|l| l["kind"] == "workspace_op" && l["detail"] == "space.rename"));
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn registry_pushes_are_sanitized_and_status_json_holds_no_secrets() {
    let mut env = start(LocalPolicy::default(), "secrets").await;
    let (mut conn, _, _) = env.online().await;
    let m = rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Machine);
    conn.send_text(json!({"t": "registry", "machines": [{"machine_id": m, "display_name": "N\u{202E}AS\u{1b}[2J", "role": "server", "state": "online", "os": "linux", "last_seen": 1}], "devices": []}).to_string()).await;
    conn.send(&HubMsg::Ping(Ts { ts: 2 })).await;
    conn.until(5, |m| matches!(m, ConnectorMsg::Pong(_))).await;
    let reg: Value = herdr_rea_connector::paths::read_json(&env.home.registry_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(reg["machines"][0]["display_name"], "NAS[2J");
    // No secret in any file the desktop may read (device.key is the opt-in key file itself).
    let seed_b64 = rea_protocol::ids::b64u_encode(&env.seed);
    let seed_hex = rea_protocol::ids::hex_encode(&env.seed);
    for e in std::fs::read_dir(&env.home.dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() || p.file_name().unwrap() == "device.key" {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        assert!(!text.contains(&seed_b64) && !text.contains(&seed_hex), "{} holds the device seed", p.display());
        for word in ["\"seed\"", "secret", "private", "\"sig\"", "nonce"] {
            assert!(!text.to_lowercase().contains(word), "{} mentions {word}", p.display());
        }
    }
    let st = env.status();
    assert_eq!(st["state"], "online");
    assert_eq!(st["device"]["name"], "Work PC");
    assert!(st["hub"]["fpr"].as_str().unwrap().len() == 19);
    env.stop().await;
}

/// A compromised Hub requests big snapshots and stops reading. The session never waits on the
/// socket, so the kill switch still ends the link (bye and close queued, the write half dropped
/// after the 3 s budget) and the daemon, while the session is online with its writer blocked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_kill_switch_works_while_the_hub_stops_reading() {
    // A 64 KiB receive buffer on the Hub and at most 4 MiB of send buffer here: about 6 MB of
    // snapshots block the writer while the queue stays under the 8 MiB that ends a link.
    let mut env = start_on(FakeHub::with_rcvbuf(64 * 1024).await, LocalPolicy::default(), "stalled").await;
    env.core.set_doc("herdr-app", json!({"spaces": [], "pad": "x".repeat(900_000)}));
    let (mut conn, _, _) = env.online().await;
    for i in 0..40 {
        conn.request(1000 + i, "sync.snapshot", json!({}), None, now()).await;
    }
    // Local snapshots too (not rate limited): several MB the Hub never reads.
    for _ in 0..6 {
        env.ctl.send(Control::SyncNow).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(env.status()["state"], "online", "the session is still up, its writer blocked");
    let mut p = herdr_rea_connector::policy::effective(&env.home);
    p.remote_access = false;
    let t0 = Instant::now();
    herdr_rea_connector::policy::save(&env.home, &p).unwrap();
    assert_eq!(env.ended(6).await, 0, "the daemon ends");
    let took = t0.elapsed();
    // Noticed within the 500 ms poll; the blocked write half is dropped 1.5 s later (the link is
    // gone within 2 s), then the daemon ends.
    assert!(took <= Duration::from_millis(3_000), "kill switch with a stalled Hub took {took:?}");
    assert_eq!(env.status()["state"], "disabled");
    assert!(env.audit().iter().any(|l| l["kind"] == "remote_access_off"), "the online session itself acted on the kill switch");
    assert!(tokio::time::timeout(Duration::from_secs(2), env.hub.listener.accept()).await.is_err(), "no reconnect");
    drop(conn);
    eprintln!("kill switch, stalled Hub: {} ms", took.as_millis());
}

/// remote_access=false while the link is still authenticating: no proof, no hello, no snapshot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_kill_switch_acts_during_the_handshake() {
    let mut env = start(LocalPolicy::default(), "killauth").await;
    let mut conn = env.hub.accept().await;
    let mut p = herdr_rea_connector::policy::effective(&env.home);
    p.remote_access = false;
    let t0 = Instant::now();
    herdr_rea_connector::policy::save(&env.home, &p).unwrap();
    match conn.frame(4).await {
        Some(Message::Close(_)) | None => {}
        other => panic!("expected the connector to close, got {other:?}"),
    }
    let took = t0.elapsed();
    assert!(took <= Duration::from_secs(2), "noticed after {took:?}");
    assert!(conn.recv(1).await.is_none(), "no proof, hello or snapshot");
    assert_eq!(env.ended(5).await, 0);
    assert_eq!(env.status()["state"], "disabled");
    assert_eq!(env.core.call_count(), 0);
}

/// Over 20 ops per second (burst 50) closes 4429; the daemon backs off and comes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_flood_closes_4429() {
    let mut env = start(LocalPolicy::default(), "flood").await;
    let (mut conn, _, _) = env.online().await;
    for i in 0..80 {
        conn.request(2000 + i, "workspace.get", json!({"bogus": 1}), None, now()).await;
    }
    assert_eq!(conn.close_code(10).await, Some(4429));
    conn.ends_in_order(5).await;
    assert!(env.audit().iter().any(|l| l["kind"] == "hub_protocol_error" && l["detail"] == "4429"));
    let refused = env.audit().iter().filter(|l| l["kind"] == "op_refused").count();
    assert!(refused <= herdr_rea_connector::audit::NOISY_PER_MIN as usize + 1, "{refused}");
    let mut conn = env.hub.accept().await;
    conn.handshake(&env.hub, &env.device_pubkey).await;
    conn.snapshot().await;
    env.stop().await;
}

/// capabilities.view=false: the Hub learns nothing of this machine (no terminals, documents,
/// sightings or events); turning view on sends the snapshot, turning it off stops at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn view_off_projects_nothing() {
    let mut policy = LocalPolicy::default();
    policy.capabilities.view = false;
    let env = start(policy, "noview").await;
    env.core.add_terminal("t1", json!({}));
    env.core.set_doc("herdr-app", json!({"spaces": [{"id": "sp1", "name": "Secret project", "folder": "", "tabs": []}]}));
    let mut conn = env.hub.accept().await;
    let hello = conn.handshake(&env.hub, &env.device_pubkey).await;
    assert!(!hello.policy.capabilities.view);
    let projected = |m: &ConnectorMsg| matches!(m, ConnectorMsg::SnapshotBegin(_) | ConnectorMsg::Terminals(_) | ConnectorMsg::Doc(_) | ConnectorMsg::DocPart(_) | ConnectorMsg::Sightings(_) | ConnectorMsg::Ev(_));
    env.core.event(json!({"type": "title", "terminal": "t1", "seq": 1, "data": {"title": "secret"}}));
    env.core.event(json!({"type": "doc", "seq": 2, "data": {"name": "herdr-app", "version": 1}}));
    tokio::time::sleep(Duration::from_millis(400)).await;
    conn.request(1, "workspace.get", json!({}), None, now()).await;
    let seen = conn.until(5, |m| matches!(m, ConnectorMsg::Res(r) if r.id == 1)).await;
    assert!(!seen.iter().any(projected), "{seen:?}");
    let ConnectorMsg::Res(r) = seen.last().unwrap() else { panic!() };
    assert_eq!(code(r), "capability_disabled");
    assert!(!serde_json::to_string(&seen).unwrap().contains("Secret project"));
    // view on: policy.changed, then the whole snapshot.
    let mut p = herdr_rea_connector::policy::effective(&env.home);
    p.capabilities.view = true;
    herdr_rea_connector::policy::save(&env.home, &p).unwrap();
    let msgs = conn.until(5, |m| matches!(m, ConnectorMsg::SnapshotEnd(_))).await;
    assert!(msgs.iter().any(|m| matches!(m, ConnectorMsg::PolicyChanged(c) if c.policy.capabilities.view)));
    assert!(serde_json::to_string(&msgs).unwrap().contains("Secret project"));
    // view off again: events stop at once.
    p.capabilities.view = false;
    herdr_rea_connector::policy::save(&env.home, &p).unwrap();
    conn.until(5, |m| matches!(m, ConnectorMsg::PolicyChanged(c) if !c.policy.capabilities.view)).await;
    env.core.event(json!({"type": "title", "terminal": "t1", "seq": 3, "data": {"title": "later"}}));
    tokio::time::sleep(Duration::from_millis(300)).await;
    conn.send(&HubMsg::Ping(Ts { ts: 9 })).await;
    let seen = conn.until(5, |m| matches!(m, ConnectorMsg::Pong(Ts { ts: 9 }))).await;
    assert!(!seen.iter().any(projected), "{seen:?}");
    env.stop().await;
}

/// A reply over the 1 MiB message limit is answered `too_large` instead of being dropped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reply_over_the_limit_is_answered_too_large() {
    let mut env = start(LocalPolicy::default(), "toolarge").await;
    // A document under the 1 MiB core limit whose reply envelope goes over the message limit.
    env.core.set_doc("herdr-app", json!({"spaces": [], "pad": "x".repeat(1_048_540)}));
    let (mut conn, _, _) = env.online().await;
    conn.request(1, "workspace.get", json!({}), None, now()).await;
    let r = conn.res(1).await;
    assert_eq!(code(&r), "too_large");
    env.stop().await;
}

/// An op past its 15 s deadline is answered "outcome unknown" but never cancelled half-way (a
/// removal parks labels before doc.set and drops keep after it); it finishes, and a replay of its
/// op_id gets the real result.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_timed_out_edit_still_finishes_and_a_replay_gets_its_result() {
    let mut env = start(LocalPolicy::default(), "slowedit").await;
    env.core.add_terminal("t1", json!({"herdr.space": "sp1", "herdr.tab": "tb1"}));
    env.core.set_doc("herdr-app", json!({"spaces": [{"id": "sp1", "name": "a", "folder": "", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [{"id": "p1", "type": "block", "content": {"terminal": "t1"}}]}}]}]}));
    let (mut conn, _, _) = env.online().await;
    env.core.slow_set_ms.store(16_000, std::sync::atomic::Ordering::SeqCst);
    let oid = op_id();
    let edit = json!({"base_version": 1, "edits": [{"op": "space.remove", "space_id": "sp1", "terminals": "detach"}]});
    conn.request(1, "workspace.edit", edit.clone(), Some(&oid), now()).await;
    let msgs = conn.until(20, |m| matches!(m, ConnectorMsg::Res(r) if r.id == 1)).await;
    let ConnectorMsg::Res(first) = msgs.last().unwrap() else { panic!() };
    // Its own code (review S8): the Hub answers it 202 unknown, never a stored failure.
    assert_eq!(code(first), "outcome_unknown");
    assert!(first.error.as_ref().unwrap().message.contains("unknown"), "{first:?}");
    // The edit keeps running: the write lands, then keep=false for the parked terminal.
    let t0 = Instant::now();
    while env.core.state.lock().unwrap().terminals["t1"]["keep"] != json!(false) && t0.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let t1 = env.core.state.lock().unwrap().terminals["t1"].clone();
    assert_eq!(t1["keep"], json!(false), "the step after doc.set ran: {t1}");
    assert!(t1["labels"].get("herdr.space").is_none(), "parked");
    assert_eq!(env.core.doc("herdr-app").0["spaces"], json!([]), "the removal was written");
    // A replay gets the real outcome, not a second run.
    env.core.slow_set_ms.store(0, std::sync::atomic::Ordering::SeqCst);
    let before = env.core.call_count();
    conn.request(2, "workspace.edit", edit, Some(&oid), now()).await;
    let replay = conn.res(2).await;
    assert_eq!(code(&replay), "duplicate");
    assert_eq!(replay.error.unwrap().original.unwrap()["ok"], json!(true), "the original result");
    assert_eq!(env.core.call_count(), before, "never run twice");
    env.stop().await;
}
