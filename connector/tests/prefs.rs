//! S12: shared preferences at the connector, against the fake Hub and the real daemon loop:
//! the Hub's values reach settings.json within 2 s only for the topics this computer shares
//! (only their own bytes change), local edits are published with the rev they were made from,
//! edits made while the Hub is unreachable wait in prefs-pending.json and go out on reconnect,
//! a rev mismatch is listed as a conflict until the person chooses (both ways), and device-local
//! keys and favorites never leave or enter settings.json.

mod common;

use common::*;
use futures_util::SinkExt;
use herdr_rea_connector::prefs::Use;
use herdr_rea_connector::{daemon, paths, policy};
use rea_protocol::wire_connector::{ConnectorMsg, HubMsg, LocalPolicy, PrefChange, PrefResult, PrefsPush, PrefsResult, close};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

fn sync(prefs: bool, theme: bool, fonts: bool, terminal: bool) -> LocalPolicy {
    let mut p = LocalPolicy::default();
    p.sync.prefs = prefs;
    p.sync.theme = theme;
    p.sync.fonts = fonts;
    p.sync.terminal = terminal;
    p
}

fn push(pairs: &[(&str, Value, u64)]) -> HubMsg {
    HubMsg::Prefs(PrefsPush { values: pairs.iter().map(|(k, v, _)| ((*k).to_owned(), v.clone())).collect(), revs: pairs.iter().map(|(k, _, r)| ((*k).to_owned(), *r)).collect() })
}

fn settings_text(env: &Env) -> String {
    std::fs::read_to_string(env.home.app_home.join("settings.json")).unwrap_or_default()
}

fn settings(env: &Env) -> Value {
    serde_json::from_str(&settings_text(env)).unwrap_or(Value::Null)
}

fn write_settings(env: &Env, v: Value) {
    std::fs::write(env.home.app_home.join("settings.json"), serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
}

async fn until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    f()
}

/// The next prefs.local (other messages skipped).
async fn prefs_local(conn: &mut HubConn, secs: u64) -> Vec<PrefChange> {
    let msgs = conn.until(secs, |m| matches!(m, ConnectorMsg::PrefsLocal(_))).await;
    match msgs.into_iter().last() {
        Some(ConnectorMsg::PrefsLocal(p)) => p.changes,
        _ => unreachable!(),
    }
}

/// No prefs.local within `ms` (pings and the rest are skipped).
async fn no_prefs_local(conn: &mut HubConn, ms: u64) -> Vec<PrefChange> {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        let left = end.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, conn.recv(5)).await {
            Ok(Some(ConnectorMsg::PrefsLocal(p))) => return p.changes,
            Ok(Some(_)) => continue,
            _ => break,
        }
    }
    Vec::new()
}

fn result(key: &str, ok: bool, rev: u64, current: Option<Value>) -> HubMsg {
    HubMsg::PrefsResult(PrefsResult { results: vec![PrefResult { key: key.into(), ok, rev, current }] })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_hubs_values_reach_settings_json_within_2_s_only_where_shared() {
    let start = "{\n  \"zoom\": 1.5,\n  \"x-mod.pref\": {\"keep\": [1, 2.50, \"\\u00e9\"]},\n  \"theme\": \"graphite\",\n  \"font_size\": 13.0\n}\n";
    let mut env = start_with(FakeHub::new().await, sync(true, true, false, false), "s12apply", Some(start)).await;
    let (mut conn, _, _) = env.online().await;
    // In step first: the Hub holds this computer's theme (a first value set here that the Hub did
    // not hold would be published, and a different one listed as a conflict).
    conn.send(&push(&[("theme", json!("graphite"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    // The theme is shared here, fonts are not; zoom and font_size never are.
    let t0 = Instant::now();
    conn.send(&push(&[("theme", json!("ink"), 2), ("font", json!("Mono"), 1), ("zoom", json!(3), 7), ("font_size", json!(20), 2)])).await;
    assert!(until(2_000, || settings(&env)["theme"] == "ink").await, "the theme arrives within 2 s: {}", settings_text(&env));
    let ms = t0.elapsed().as_millis();
    eprintln!("theme applied after {ms} ms");
    assert_eq!(settings_text(&env), start.replace("\"graphite\"", "\"ink\""), "only the theme's own bytes changed");
    let applied: Value = paths::read_json(&env.home.prefs_applied_json(), 1 << 20).unwrap().unwrap();
    assert_eq!((applied["revs"]["theme"].as_u64(), applied["revs"].get("font"), applied["revs"].get("zoom")), (Some(2), None, None));
    assert!(env.audit().iter().any(|l| l["kind"] == "prefs_applied" && l["detail"] == "theme"));
    // Opted out of the theme: a later change stays on the Hub.
    policy::save(&env.home, &sync(true, false, false, false)).unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    conn.send(&push(&[("theme", json!("moss"), 3), ("font", json!("Mono"), 1)])).await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(settings(&env)["theme"], "ink", "opted out: not applied");
    // Preferences off as a whole (the master switch), theme on: still nothing.
    policy::save(&env.home, &sync(false, true, true, true)).unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    conn.send(&push(&[("theme", json!("paper"), 4), ("font", json!("Mono"), 1)])).await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(settings(&env)["theme"], "ink");
    assert!(settings(&env).get("font").is_none());
    // Opted in again: the Hub's latest values apply (this computer kept the one applied last).
    policy::save(&env.home, &sync(true, true, true, false)).unwrap();
    assert!(until(2_500, || settings(&env)["theme"] == "paper" && settings(&env)["font"] == "Mono").await, "{}", settings_text(&env));
    assert_eq!(settings(&env)["zoom"], json!(1.5));
    assert_eq!(settings(&env)["font_size"], json!(13.0));
    assert_eq!(env.stop().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_edits_are_published_offline_edits_wait_and_a_rev_mismatch_is_listed_until_resolved() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, false, false), "s12conflict", Some("{\n  \"theme\": \"graphite\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("graphite"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_200).await.is_empty(), "the same value on both sides: nothing to publish");
    // An edit here is published against rev 1.
    write_settings(&env, json!({"theme": "moss"}));
    let sent = prefs_local(&mut conn, 5).await;
    assert_eq!(sent, vec![PrefChange { key: "theme".into(), value: json!("moss"), base_rev: 1 }]);
    conn.send(&result("theme", true, 2, None)).await;
    assert!(until(2_000, || env.status()["pending_prefs"] == 0).await);

    // The Hub becomes unreachable (it says it is disabled: the connector waits 5 minutes).
    conn.ws.close(Some(CloseFrame { code: CloseCode::from(close::DISABLED), reason: "".into() })).await.unwrap();
    assert!(until(5_000, || env.status()["state"] == "server_disabled").await, "{}", env.status());
    write_settings(&env, json!({"theme": "paper"}));
    assert!(until(3_000, || env.status()["pending_prefs"] == 1).await, "recorded offline: {}", env.status());
    let pending: Value = paths::read_json(&env.home.prefs_pending_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(pending, json!([{"key": "theme", "value": "paper", "base_rev": 2}]));
    write_settings(&env, json!({"theme": "sepia"}));
    assert!(until(3_000, || paths::read_json::<Value>(&env.home.prefs_pending_json(), 1 << 20).unwrap().unwrap()[0]["value"] == "sepia").await, "the latest wins, one per key");

    // Back online: the Hub changed the theme meanwhile (rev 3).
    daemon::post_inbox(&env.home, "sync-now", None).unwrap();
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("ink"), 3)])).await;
    let sent = prefs_local(&mut conn, 5).await;
    assert_eq!(sent, vec![PrefChange { key: "theme".into(), value: json!("sepia"), base_rev: 2 }]);
    conn.send(&result("theme", false, 3, Some(json!("ink")))).await;
    assert!(until(2_000, || env.status()["conflicts"] == json!([{"key": "theme", "local": "sepia", "server": "ink", "server_rev": 3}])).await, "{}", env.status());
    assert_eq!(settings(&env)["theme"], "sepia", "never chosen silently: this computer's value stays");
    assert!(no_prefs_local(&mut conn, 1_200).await.is_empty(), "a conflict is not sent again by itself");

    // "Use server".
    daemon::post_prefs_resolve(&env.home, "theme", Use::Server).unwrap();
    assert!(until(3_000, || settings(&env)["theme"] == "ink" && env.status()["conflicts"] == json!([])).await, "{}", env.status());

    // Another conflict, resolved the other way: "Use this computer".
    write_settings(&env, json!({"theme": "moss"}));
    let sent = prefs_local(&mut conn, 5).await;
    assert_eq!(sent, vec![PrefChange { key: "theme".into(), value: json!("moss"), base_rev: 3 }]);
    conn.send(&result("theme", false, 4, Some(json!("paper")))).await;
    assert!(until(2_000, || env.status()["conflicts"].as_array().is_some_and(|c| c.len() == 1)).await);
    daemon::post_prefs_resolve(&env.home, "theme", Use::Local).unwrap();
    let sent = prefs_local(&mut conn, 5).await;
    assert_eq!(sent, vec![PrefChange { key: "theme".into(), value: json!("moss"), base_rev: 4 }]);
    conn.send(&result("theme", true, 5, None)).await;
    assert!(until(2_000, || env.status()["conflicts"] == json!([]) && env.status()["pending_prefs"] == 0).await, "{}", env.status());
    assert_eq!(settings(&env)["theme"], "moss");
    let kinds: Vec<String> = env.audit().iter().map(|l| format!("{}/{}", l["kind"].as_str().unwrap_or(""), l["result"].as_str().unwrap_or(""))).collect();
    for k in ["prefs_published/ok", "prefs_conflict/listed", "prefs_resolved/server", "prefs_resolved/local"] {
        assert!(kinds.contains(&k.to_owned()), "{k} in {kinds:?}");
    }
    // Audit lines carry keys, never values.
    assert!(env.audit().iter().all(|l| !l.to_string().contains("sepia") && !l.to_string().contains("moss")));
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_local_keys_never_leave_and_favorites_never_enter_settings_json() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, true, true), "s12local", Some("{\n  \"theme\": \"ink\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    let m = rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Machine);
    let fav = json!([format!("{m}:sp00000000000000000000000000000001")]);
    conn.send(&push(&[("theme", json!("ink"), 1), ("favorites", fav.clone(), 2), ("zoom", json!(2), 1), ("telemetry", json!(true), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_200).await.is_empty());
    // Review S12 round 1: right after the push (before this test writes them itself), the Hub's
    // device-local values are nowhere in settings.json.
    let s = settings(&env);
    assert!(s.get("zoom").is_none() && s.get("telemetry").is_none() && s.get("favorites").is_none(), "{s}");
    // Every device-local key changes here: none is published.
    write_settings(&env, json!({"theme": "ink", "zoom": 2.5, "font_size": 20, "telemetry": true, "clipboard_write": false, "option_as_alt": "on", "terminal_scroll_speed": 2.0, "sounds": {"enabled": false, "done": "/tmp/x.mp3"}, "core": "/opt/core"}));
    let leaked = no_prefs_local(&mut conn, 2_000).await;
    assert!(leaked.is_empty(), "{leaked:?}");
    assert_eq!(env.status()["pending_prefs"], 0);
    let s = settings(&env);
    assert!(s.get("favorites").is_none(), "favorites stay on the Hub");
    assert_eq!((s["zoom"].clone(), s.get("telemetry").cloned()), (json!(2.5), Some(json!(true))), "this computer's own device-local edits stay as written");
    assert_eq!(env.status()["conflicts"], json!([]), "and none of them was published (a refused one would be listed)");
    let applied: Value = paths::read_json(&env.home.prefs_applied_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(applied["values"]["favorites"], fav, "kept for the desktop's Shared preferences page");
    // A value the desktop would refuse never comes in either.
    conn.send(&push(&[("theme", json!("../../outside"), 2), ("font_weight", json!(5000), 1)])).await;
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    assert_eq!(settings(&env)["theme"], "ink");
    assert!(settings(&env).get("font_weight").is_none());
    assert_eq!(env.stop().await, 0);
}

// ---- review S12 round 1 ----------------------------------------------------------------------

/// Finding 1 (TM-11): a refusal whose `current` the desktop would refuse (a path, a wrong type)
/// is never listed as a conflict, so "Use server" has nothing to write; settings.json keeps this
/// computer's value.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_carrying_a_value_the_desktop_refuses_is_never_listed_or_written() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, true, false), "s12tm11", Some("{\n  \"theme\": \"graphite\",\n  \"font_weight\": 400\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("graphite"), 1), ("font_weight", json!(400), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    write_settings(&env, json!({"theme": "moss", "font_weight": 500}));
    let sent = prefs_local(&mut conn, 5).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    conn.send(&HubMsg::PrefsResult(PrefsResult {
        results: vec![
            PrefResult { key: "theme".into(), ok: false, rev: 2, current: Some(json!("../../outside")) },
            PrefResult { key: "font_weight".into(), ok: false, rev: 2, current: Some(json!("bold")) },
        ],
    }))
    .await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(env.status()["conflicts"], json!([]), "{}", env.status());
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty(), "not sent again in this session");
    for key in ["theme", "font_weight"] {
        daemon::post_prefs_resolve(&env.home, key, Use::Server).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(settings(&env), json!({"theme": "moss", "font_weight": 500}), "nothing of the Hub's answer was written");
    assert!(env.audit().iter().any(|l| l["kind"] == "hub_protocol_error" && l["result"] == "ignored"));
    assert!(!env.audit().iter().any(|l| l["kind"] == "prefs_conflict" || l["kind"] == "prefs_resolved"));
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
}

/// Finding 3: a Hub change that could not be written (settings.json invalid at the time) lands
/// within 2 s of the file being fixed, without another push; status says why it waited.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_that_could_not_be_written_lands_once_the_file_is_fixed() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, false, false), "s12retry", Some("{\n  \"theme\": \"ink\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("ink"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    let path = env.home.app_home.join("settings.json");
    std::fs::write(&path, "{\n  \"theme\": \"ink\",\n").unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    conn.send(&push(&[("theme", json!("paper"), 2)])).await;
    assert!(until(2_000, || env.status()["prefs_error"].as_str().is_some_and(|e| e.contains("settings.json"))).await, "{}", env.status());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\n  \"theme\": \"ink\",\n", "an invalid file is never edited");
    // Fixed (as the person or the desktop would): the Hub's value lands, no further push.
    std::fs::write(&path, "{\n  \"theme\": \"ink\"\n}\n").unwrap();
    let t0 = Instant::now();
    assert!(until(2_000, || settings(&env)["theme"] == "paper").await, "{}", settings_text(&env));
    eprintln!("landed {} ms after the fix", t0.elapsed().as_millis());
    assert!(until(1_000, || env.status()["prefs_error"].is_null() && env.status()["pending_prefs"] == 0).await, "{}", env.status());
    assert!(no_prefs_local(&mut conn, 800).await.is_empty(), "the Hub's own value is not published back");
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
}

/// Finding 13 (d): a conflict resolved while the Hub is unreachable (daemon offline_prefs):
/// "Use server" writes settings.json and clears status at once; "Use this computer" leaves the
/// edit pending for the next connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_conflict_is_resolved_while_offline() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, true, false), "s12offres", Some("{\n  \"theme\": \"graphite\",\n  \"font\": \"Mono\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("graphite"), 1), ("font", json!("Mono"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    write_settings(&env, json!({"theme": "moss", "font": "Iosevka"}));
    let sent = prefs_local(&mut conn, 5).await;
    assert_eq!(sent.len(), 2);
    conn.send(&HubMsg::PrefsResult(PrefsResult {
        results: vec![
            PrefResult { key: "font".into(), ok: false, rev: 2, current: Some(json!("Other")) },
            PrefResult { key: "theme".into(), ok: false, rev: 2, current: Some(json!("ink")) },
        ],
    }))
    .await;
    assert!(until(2_000, || env.status()["conflicts"].as_array().is_some_and(|c| c.len() == 2)).await, "{}", env.status());
    conn.ws.close(Some(CloseFrame { code: CloseCode::from(close::DISABLED), reason: "".into() })).await.unwrap();
    assert!(until(5_000, || env.status()["state"] == "server_disabled").await, "{}", env.status());
    daemon::post_prefs_resolve(&env.home, "theme", Use::Server).unwrap();
    assert!(until(3_000, || settings(&env)["theme"] == "ink" && env.status()["conflicts"].as_array().is_some_and(|c| c.len() == 1)).await, "{} {}", settings_text(&env), env.status());
    daemon::post_prefs_resolve(&env.home, "font", Use::Local).unwrap();
    assert!(until(3_000, || env.status()["conflicts"] == json!([]) && env.status()["pending_prefs"] == 1).await, "{}", env.status());
    assert_eq!(settings(&env)["font"], "Iosevka");
    let pending: Value = paths::read_json(&env.home.prefs_pending_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(pending, json!([{"key": "font", "value": "Iosevka", "base_rev": 2}]), "sent against the Hub's rev at the next connection");
    let kinds: Vec<String> = env.audit().iter().map(|l| format!("{}/{}/{}", l["kind"].as_str().unwrap_or(""), l["result"].as_str().unwrap_or(""), l["detail"].as_str().unwrap_or(""))).collect();
    assert!(kinds.contains(&"prefs_resolved/server/theme".to_owned()) && kinds.contains(&"prefs_resolved/local/font".to_owned()), "{kinds:?}");
    assert_eq!(env.stop().await, 0);
}

/// Finding 10: a topic turned off while the daemon was stopped (`policy set`) loses its pending
/// edits and conflicts when the daemon starts; they are never sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_topic_turned_off_while_stopped_drops_its_edits_at_start() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, true, false), "s12start", Some("{\n  \"theme\": \"graphite\",\n  \"font\": \"Mono\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("graphite"), 1), ("font", json!("Mono"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    write_settings(&env, json!({"theme": "moss", "font": "Iosevka"}));
    let sent = prefs_local(&mut conn, 5).await;
    assert_eq!(sent.len(), 2);
    conn.send(&result("theme", false, 2, Some(json!("ink")))).await;
    assert!(until(2_000, || env.status()["conflicts"].as_array().is_some_and(|c| c.len() == 1)).await, "{}", env.status());
    // Stopped (the font edit is still unanswered: it stays pending), then the theme and fonts are
    // turned off.
    let _ = env.ctl.send(herdr_rea_connector::link::Control::Shutdown("stop")).await;
    assert_eq!(env.ended(5).await, 0);
    let pending: Value = paths::read_json(&env.home.prefs_pending_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(pending.as_array().map(Vec::len), Some(2), "{pending}");
    policy::save(&env.home, &sync(true, false, false, false)).unwrap();
    env.restart().await;
    assert!(until(3_000, || paths::read_json::<Value>(&env.home.prefs_pending_json(), 1 << 20).ok().flatten() == Some(json!([]))).await, "dropped at start");
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("ink"), 2), ("font", json!("Mono"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_500).await.is_empty(), "never sent");
    assert_eq!((env.status()["conflicts"].clone(), env.status()["pending_prefs"].clone()), (json!([]), json!(0)));
    assert_eq!(settings(&env), json!({"theme": "moss", "font": "Iosevka"}), "not shared: the Hub's values are not applied either");
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
}

/// Open item 25 (e): a `prefs resolve` that arrives while the connector dials, in a session that
/// then fails, is made offline at once instead of being dropped with that session.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resolve_sent_while_dialling_is_not_lost() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, false, false), "s12dial", Some("{\n  \"theme\": \"graphite\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("graphite"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    write_settings(&env, json!({"theme": "moss"}));
    assert_eq!(prefs_local(&mut conn, 5).await.len(), 1);
    conn.send(&result("theme", false, 2, Some(json!("ink")))).await;
    assert!(until(2_000, || env.status()["conflicts"].as_array().is_some_and(|c| c.len() == 1)).await, "{}", env.status());
    // The link drops; the connector dials again and the Hub does not answer yet.
    conn.ws.close(Some(CloseFrame { code: CloseCode::from(close::RESTART), reason: "".into() })).await.unwrap();
    drop(conn);
    assert!(until(30_000, || env.status()["state"] == "connecting").await, "{}", env.status());
    daemon::post_prefs_resolve(&env.home, "theme", Use::Server).unwrap();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(settings(&env)["theme"], "moss", "held by the session that dials");
    // The dial fails (the Hub takes the connection and drops it): the choice is made offline.
    let (tcp, _) = tokio::time::timeout(Duration::from_secs(10), env.hub.listener.accept()).await.expect("the connector dials").unwrap();
    drop(tcp);
    assert!(until(5_000, || settings(&env)["theme"] == "ink" && env.status()["conflicts"] == json!([])).await, "{} {}", settings_text(&env), env.status());
    assert!(env.audit().iter().any(|l| l["kind"] == "prefs_resolved" && l["result"] == "server" && l["detail"] == "theme"));
    assert_eq!(env.stop().await, 0);
}

// ---- review S12 round 2 ----------------------------------------------------------------------

/// Restores a directory's permissions when dropped (a failed assertion must not leave the test
/// home undeletable).
#[cfg(unix)]
struct Mode(std::path::PathBuf, u32);

#[cfg(unix)]
impl Drop for Mode {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(self.1));
    }
}

/// Finding 9: a Hub value whose write failed while settings.json itself never changes afterwards
/// (here the directory refused the temp file) is written by the session's 2 s retry alone: no
/// watcher event, no new push.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_write_is_retried_by_the_tick_while_the_file_never_changes() {
    use std::os::unix::fs::PermissionsExt;
    let mut env = start_with(FakeHub::new().await, sync(true, true, false, false), "s12tick", Some("{\n  \"theme\": \"ink\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("ink"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    let dir = env.home.app_home.clone();
    let path = dir.join("settings.json");
    let signature = |p: &std::path::Path| std::fs::metadata(p).map(|m| (m.len(), m.modified().unwrap())).unwrap();
    let before = signature(&path);
    // The app home refuses new files (the connector's own files live in connector/, which stays
    // writable): the temp file beside settings.json cannot be created.
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o7777;
    let guard = Mode(dir.clone(), mode);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    conn.send(&push(&[("theme", json!("paper"), 2)])).await;
    assert!(until(3_000, || env.status()["prefs_error"].as_str().is_some_and(|e| e.contains("cannot write"))).await, "{}", env.status());
    assert_eq!(settings(&env)["theme"], "ink");
    // The directory takes files again; settings.json is not touched (the failed attempt left it
    // as it was), so no watcher event comes: only the tick can apply the value.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(signature(&path), before, "settings.json unchanged since before the failed write");
    drop(guard);
    let t0 = Instant::now();
    assert!(until(4_000, || settings(&env)["theme"] == "paper").await, "{} {}", settings_text(&env), env.status());
    eprintln!("landed {} ms after the directory took files again", t0.elapsed().as_millis());
    assert!(until(1_000, || env.status()["prefs_error"].is_null()).await, "{}", env.status());
    assert!(env.audit().iter().any(|l| l["kind"] == "prefs_applied" && l["detail"] == "theme"));
    assert!(no_prefs_local(&mut conn, 800).await.is_empty(), "the Hub's own value is not published back");
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
}

/// Finding 3: with the daemon running, a `prefs resolve` it cannot apply answers `not_applied`
/// with the daemon's reason as soon as the daemon tried (it used to wait 5 s and say `not_done`),
/// the conflict stays, and once the file is fixed the same choice works.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resolve_the_daemon_cannot_apply_answers_why() {
    let mut env = start_with(FakeHub::new().await, sync(true, true, false, false), "s12why", Some("{\n  \"theme\": \"graphite\"\n}\n")).await;
    let (mut conn, _, _) = env.online().await;
    conn.send(&push(&[("theme", json!("graphite"), 1)])).await;
    assert!(no_prefs_local(&mut conn, 1_000).await.is_empty());
    write_settings(&env, json!({"theme": "moss"}));
    assert_eq!(prefs_local(&mut conn, 5).await.len(), 1);
    conn.send(&result("theme", false, 2, Some(json!("ink")))).await;
    assert!(until(2_000, || env.status()["conflicts"].as_array().is_some_and(|c| c.len() == 1)).await, "{}", env.status());
    // settings.json cannot be read as one JSON object: "Use server" cannot be written.
    std::fs::write(env.home.app_home.join("settings.json"), "{\n  \"theme\": \"moss\",\n").unwrap();
    assert!(until(2_000, || env.status()["prefs_error"].is_string()).await, "{}", env.status());
    // The CLI sees a running daemon (this test holds its lock, as the daemon process would) and
    // goes through the inbox.
    let _lock = daemon::Lock::acquire(&env.home).unwrap().expect("the lock");
    let cli = |args: &[&str]| {
        let home = env.home.app_home.clone();
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        tokio::task::spawn_blocking(move || {
            let t = Instant::now();
            let out = std::process::Command::new(env!("CARGO_BIN_EXE_herdr-rea-connector"))
                .arg("--home")
                .arg(&home)
                .args(["--session", "rea-m08-s12-why", "--hc"])
                .arg(home.join("no-such-hc"))
                .args(&args)
                .arg("--json")
                .env_remove("HC_SESSION")
                .env_remove("HC_SOCKET")
                .env_remove("HC_TERMINAL_ID")
                .env_remove("HERDR_APP_HOME")
                .env("XDG_CONFIG_HOME", home.join("xdg-config"))
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .unwrap();
            let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
            (out.status.code().unwrap_or(-1), v, t.elapsed())
        })
    };
    let (rc, v, took) = cli(&["prefs", "resolve", "--key", "theme", "--use", "server"]).await.unwrap();
    assert_eq!((rc, v["error"]["code"].as_str()), (1, Some("not_applied")), "{v}");
    assert!(v["error"]["message"].as_str().is_some_and(|m| m.contains("settings.json")), "the daemon's reason: {v}");
    assert!(took < Duration::from_millis(3_000), "answered once the daemon tried, not after the 5 s wait: {took:?}");
    assert_eq!(env.status()["conflicts"].as_array().map(Vec::len), Some(1), "the conflict stays");
    let noted = &env.status()["prefs_resolved"];
    assert_eq!((noted[0]["key"].as_str(), noted[0]["use"].as_str(), noted[0]["ok"].as_bool(), noted[0]["code"].as_str()), (Some("theme"), Some("server"), Some(false), Some("not_applied")), "{noted}");
    // Fixed: the same choice is applied by the daemon.
    write_settings(&env, json!({"theme": "moss"}));
    assert!(until(2_000, || env.status()["prefs_error"].is_null()).await, "{}", env.status());
    let (rc, v, _) = cli(&["prefs", "resolve", "--key", "theme", "--use", "server"]).await.unwrap();
    assert_eq!((rc, v["resolved"].clone(), v["by"].as_str()), (0, json!(true), Some("daemon")), "{v}");
    assert_eq!(settings(&env)["theme"], "ink");
    assert!(until(2_000, || env.status()["prefs_resolved"].as_array().is_some_and(|a| a.len() == 2 && a[1]["ok"] == true)).await, "{}", env.status());
    drop(_lock);
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
}

/// S13: after the hello snapshot the connector offers this computer's shared preferences once
/// (`prefs.offer`: only the topics it shares, `null` where not set here, never zoom or font size),
/// before any push of the Hub, for the migration review of a machine not reviewed yet. A computer
/// that shares nothing offers nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_shared_preferences_are_offered_once_after_the_hello_snapshot() {
    let start = "{\n  \"theme\": \"graphite\",\n  \"font\": \"Mono\",\n  \"zoom\": 1.5,\n  \"font_size\": 13.0\n}\n";
    let mut env = start_with(FakeHub::new().await, sync(true, true, false, false), "s13offer", Some(start)).await;
    let (mut conn, _, snap) = env.online().await;
    assert!(!snap.iter().any(|m| matches!(m, ConnectorMsg::PrefsOffer(_))), "not inside the snapshot");
    let msgs = conn.until(5, |m| matches!(m, ConnectorMsg::PrefsOffer(_))).await;
    let Some(ConnectorMsg::PrefsOffer(o)) = msgs.last() else { unreachable!() };
    assert_eq!(Value::Object(o.values.clone()), json!({"theme": "graphite", "appearance": null, "colors": null}), "theme topic only; zoom and font_size never");
    assert!(no_prefs_local(&mut conn, 800).await.is_empty(), "nothing is published before the Hub's push");
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
    // Nothing shared: no offer at all.
    let mut env = start_with(FakeHub::new().await, sync(false, true, true, true), "s13nooffer", Some(start)).await;
    let (mut conn, _, _) = env.online().await;
    let end = Instant::now() + Duration::from_millis(1_500);
    while Instant::now() < end {
        let left = end.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, conn.recv(5)).await {
            Ok(Some(ConnectorMsg::PrefsOffer(o))) => panic!("offered {o:?} with sync.prefs off"),
            Ok(Some(_)) => continue,
            _ => break,
        }
    }
    let _ = conn.ws.send(Message::Close(None)).await;
    assert_eq!(env.stop().await, 0);
}
