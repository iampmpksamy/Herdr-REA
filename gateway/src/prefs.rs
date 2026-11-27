//! Shared preferences (M08 slice S12; contract data_model `prefs`, client_sync_api "AGENTS, INBOX,
//! PREFS", conflict_and_offline "HUB-OWNED RECORDS").
//!
//! - One `prefs` row per allow-listed key (`rea_protocol::prefs`): the value (JSON text), a rev of
//!   its own, when and by whom it last changed (`owner:<session8>` or `device:<dv_>`).
//! - Every write is a compare-and-set per key on `base_rev` (0 for a key never written). A key whose
//!   base matches is written and gets rev + 1; a mismatch keeps the Hub's value and answers
//!   `{ok:false, rev, current}`, so the person chooses ("Use mine" / "Keep server"). A write of the
//!   value the Hub already holds succeeds whatever its base (nothing to choose between); the rev
//!   stays. Two keys changed at once never conflict with each other.
//! - `PATCH /api/v2/prefs` refuses the whole request with `422` when any key is not shared (a
//!   device-local key such as `zoom`, or any other name) or any value is not one the desktop
//!   accepts; nothing is written then. It carries an `op_id` (`op_log`: a repeat gets the stored
//!   answer).
//! - A connector publishes its desktop's edits with `{t:'prefs.local'}` and gets
//!   `{t:'prefs.result'}`; a change it may not make (not a settings key, a bad value) is answered
//!   `ok:false` with the Hub's value and never stored. A database error is never answered as a
//!   conflict: the link closes (1001 `internal`) and the connector sends its edits again in its
//!   next session, where the CAS decides (review S12 round 2).
//! - Every change is audited (`prefs_changed`, keys only), published on the sync bus (topic
//!   `prefs`, the raw value and its rev) and pushed to every connector link (`{t:'prefs'}`, all
//!   keys). The bus events are published under the database lock of their commit, so clients see
//!   them in commit order; each link's push is sent by its own actor (after its hello.ack or
//!   hold) and reads the preferences when it goes out, so a link never gets an older state after
//!   a newer one (review S12 round 1).
//! - A machine the owner has not reviewed yet (a newly paired desktop) neither gets the
//!   preferences nor changes them: its `prefs.local` is answered `ok:false` with the Hub's values
//!   and nothing is stored, until the review (MIGRATION: "differing prefs" are part of it; the
//!   Hub learns no preferences of an unreviewed machine yet, so S13's review preview has no
//!   source for them: contract-amendments "S12 review round 3", open item 25 (g)).
//! - Refused changes are answered, not logged one by one: the link logs one summary for its
//!   first refusal and one line for its first message before the review (review S12 round 3).
//!   An answer or push the link cannot queue (the connector is not reading) closes the link.

// Guards return the finished error Response for an early return (as in api_v2.rs).
#![allow(clippy::result_large_err)]

use crate::api_v2::{change, fail, internal, owner, parse};
use crate::db::{self, Audit};
use crate::workspace_ops::{OpState, op_begin, op_finish, read_body};
use crate::{AppState, proxy};
use anyhow::Result;
use axum::Json;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use rea_protocol::prefs as rp;
use rea_protocol::wire_connector::{PrefChange, PrefResult, PrefsLocal, PrefsResult};
use rea_protocol::wire_sync::{PrefsPatch, PrefsState, Topic};
use rea_protocol::{ids, limits};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::net::SocketAddr;

/// Who changes preferences.
#[derive(Clone, Copy, Debug)]
pub enum Actor<'a> {
    /// The owner, through a browser session (its 8-hex tag).
    Owner { session_tag: &'a str, ip: &'a str },
    /// A paired desktop through its connector link.
    Device { device_id: &'a str, machine_id: &'a str, ip: &'a str },
}

impl Actor<'_> {
    fn updated_by(&self) -> String {
        match self {
            Actor::Owner { session_tag, .. } => format!("owner:{session_tag}"),
            Actor::Device { device_id, .. } => format!("device:{device_id}"),
        }
    }
}

/// One key that changed: its new value and rev.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    pub key: String,
    pub value: Value,
    pub rev: u64,
}

/// The allow-listed preferences as the Hub holds them (rows of other keys are never shown).
pub fn state(db: &Connection) -> PrefsState {
    let mut out = PrefsState::default();
    let Ok(mut q) = db.prepare("SELECT key, value, rev FROM prefs ORDER BY key") else { return out };
    let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)));
    for (k, v, rev) in rows.into_iter().flatten().flatten() {
        if rp::is_synced_pref(&k) {
            out.values.insert(k.clone(), serde_json::from_str(&v).unwrap_or(Value::Null));
            out.revs.insert(k, rev.max(0) as u64);
        }
    }
    out
}

fn current(db: &Connection, key: &str) -> Result<(Value, u64)> {
    let row: Option<(String, i64)> = db.query_row("SELECT value, rev FROM prefs WHERE key = ?1", params![key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(match row {
        Some((v, rev)) => (serde_json::from_str(&v).unwrap_or(Value::Null), rev.max(0) as u64),
        None => (Value::Null, 0),
    })
}

/// Applies already-checked changes, each a compare-and-set on its own key, in one transaction.
/// Returns one result per change (in order) and the keys that changed; audits `prefs_changed`
/// (keys only) when any did.
pub fn apply(db: &mut Connection, changes: &[PrefChange], actor: Actor<'_>, now: u64) -> Result<(Vec<PrefResult>, Vec<Changed>)> {
    let tx = db.transaction()?;
    let mut results = Vec::with_capacity(changes.len());
    let mut changed = Vec::new();
    for c in changes {
        let (cur, rev) = current(&tx, &c.key)?;
        if rp::same(&c.key, &c.value, &cur) {
            // Nothing to choose between: the Hub already holds this preference.
            results.push(PrefResult { key: c.key.clone(), ok: true, rev, current: None });
        } else if c.base_rev == rev {
            let next = rev + 1;
            tx.execute(
                "INSERT INTO prefs (key, value, rev, updated, updated_by) VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, rev = excluded.rev, updated = excluded.updated, updated_by = excluded.updated_by",
                params![c.key, c.value.to_string(), next as i64, now as i64, actor.updated_by()],
            )?;
            results.push(PrefResult { key: c.key.clone(), ok: true, rev: next, current: None });
            changed.push(Changed { key: c.key.clone(), value: c.value.clone(), rev: next });
        } else {
            results.push(PrefResult { key: c.key.clone(), ok: false, rev, current: Some(cur) });
        }
    }
    if !changed.is_empty() {
        let keys = changed.iter().map(|c| c.key.as_str()).collect::<Vec<_>>().join(",");
        let (who, machine, ip) = match actor {
            Actor::Owner { ip, .. } => ("owner".to_owned(), None, ip),
            Actor::Device { device_id, machine_id, ip } => (format!("device:{device_id}"), Some(machine_id), ip),
        };
        db::audit(&tx, &Audit { event: "prefs_changed", detail: &keys, actor: &who, machine_id: machine, ip })?;
    }
    tx.commit()?;
    Ok((results, changed))
}

/// Applies the changes ([`apply`]) and publishes what changed: the sync bus events (topic `prefs`,
/// the raw value and its rev) under the same database lock as the commit, so two writers' events
/// reach clients in commit order; then every connector link is asked for a push (`{t:'prefs'}`
/// with every key, read by the link's actor when it is sent).
pub fn commit(st: &AppState, changes: &[PrefChange], actor: Actor<'_>, now: u64) -> Result<(Vec<PrefResult>, Vec<Changed>)> {
    let mut db = st.db.lock();
    let (results, changed) = apply(&mut db, changes, actor, now)?;
    for c in &changed {
        st.bus.upsert(Topic::Prefs, &c.key, Some(c.rev), c.value.clone(), None);
    }
    drop(db);
    if !changed.is_empty() {
        crate::link::push_prefs_all(st);
    }
    Ok((results, changed))
}

/// The Hub's value of a key a change names (`null`, rev 0 for a key outside the allow-list).
fn current_of(db: &Connection, key: &str) -> Result<(Value, u64)> {
    if rp::is_synced_pref(key) { current(db, key) } else { Ok((Value::Null, 0)) }
}

/// The Hub's answer to a `prefs.local` it does not take (a machine not reviewed yet): every change
/// `ok:false` with the Hub's value, nothing stored. Err: the database could not be read (never
/// answered as a value the Hub does not hold).
pub fn refuse_all(st: &AppState, msg: &PrefsLocal) -> Result<PrefsResult> {
    let db = st.db.lock();
    let mut results = Vec::with_capacity(msg.changes.len());
    for c in &msg.changes {
        let (cur, rev) = current_of(&db, &c.key)?;
        results.push(PrefResult { key: c.key.clone(), ok: false, rev, current: Some(cur) });
    }
    Ok(PrefsResult { results })
}

/// A connector's `prefs.local`: its desktop's own edits of settings keys, each against the rev it
/// last applied. A change it may not make is answered `ok:false` with the Hub's value (the desktop
/// then lists it as a conflict); nothing of it is stored. Returns the answer and how many changes
/// were refused: nothing is logged here (review S12 round 3: one warning per refused change let a
/// paired connector write about 70 lines a second into the Hub's log; the link logs one summary,
/// once per link). Err: the database failed (nothing was written, one transaction); the caller
/// closes the link instead of answering, so no change is reported as a conflict that never
/// happened (review S12 round 2).
pub fn from_device(st: &AppState, device_id: &str, machine_id: &str, ip: &str, msg: &PrefsLocal) -> Result<(PrefsResult, usize)> {
    let mut seen = std::collections::HashSet::new();
    let mut ok_changes = Vec::new();
    let mut refused = Vec::new();
    for (i, c) in msg.changes.iter().enumerate() {
        let fine = seen.insert(c.key.clone()) && rp::is_settings_key(&c.key) && rp::check_value(&c.key, &c.value).is_ok();
        if fine {
            ok_changes.push((i, c.clone()));
        } else {
            refused.push(i);
        }
    }
    let refused_count = refused.len();
    let now = db::now_ms();
    let mut results: Vec<Option<PrefResult>> = vec![None; msg.changes.len()];
    let changes: Vec<PrefChange> = ok_changes.iter().map(|(_, c)| c.clone()).collect();
    if !changes.is_empty() {
        let (rs, _) = commit(st, &changes, Actor::Device { device_id, machine_id, ip }, now)?;
        for ((i, _), r) in ok_changes.iter().zip(rs) {
            results[*i] = Some(r);
        }
    }
    // Refused changes get the Hub's value as it is now (after this message's own changes).
    let db = st.db.lock();
    for i in refused {
        let key = &msg.changes[i].key;
        let (cur, rev) = current_of(&db, key)?;
        results[i] = Some(PrefResult { key: key.clone(), ok: false, rev, current: Some(cur) });
    }
    drop(db);
    Ok((PrefsResult { results: results.into_iter().flatten().collect() }, refused_count))
}

// ---- HTTP --------------------------------------------------------------------------------------

/// `GET /api/v2/prefs` → `{values, revs}`.
pub async fn get_prefs(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    let s = state(&st.db.lock());
    Json(s).into_response()
}

/// `PATCH /api/v2/prefs {op_id, changes:[{key, value, base_rev}]}` → `{results:[{key, ok, rev,
/// current?}]}`; `422` for any key that is not shared or any value the desktop would refuse.
pub async fn patch_prefs(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Body) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let body = match read_body(&headers, body, limits::API_BODY_MAX).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let req: PrefsPatch = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if let Err((key, why)) = rp::check_changes(&req.changes, false) {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", why, if key.is_empty() { Value::Null } else { json!({"key": key}) });
    }
    // Preferences are not in the never-replayed list: no issued_at, only the op_id's answer.
    match op_begin(&st, &req.op_id, "owner", "", "prefs", &body, db::now_ms()) {
        Err(r) => return r,
        Ok(OpState::Done(code, v)) => return (code, Json(v)).into_response(),
        Ok(OpState::Run) => {}
    }
    let tag = ids::session_tag(&s.id);
    let ip = proxy::of(&st.cfg, peer, &headers).to_string();
    let r = commit(&st, &req.changes, Actor::Owner { session_tag: &tag, ip: &ip }, db::now_ms());
    match r {
        Ok((results, _)) => {
            let body = json!({"results": results});
            op_finish(&st, &req.op_id, StatusCode::OK, &body);
            (StatusCode::OK, Json(body)).into_response()
        }
        Err(e) => {
            let body = json!({"error": {"code": "internal", "message": "Something went wrong on the Hub"}});
            op_finish(&st, &req.op_id, StatusCode::INTERNAL_SERVER_ERROR, &body);
            internal(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let dir = crate::db::tests::temp(&format!("prefs-{}", ids::new_id(ids::IdKind::Op)));
        let opened = crate::db::open(&dir, None).unwrap();
        let conn = std::mem::replace(&mut *opened.db.lock(), Connection::open_in_memory().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        conn
    }

    fn ch(key: &str, value: Value, base_rev: u64) -> PrefChange {
        PrefChange { key: key.into(), value, base_rev }
    }

    const OWNER: Actor<'static> = Actor::Owner { session_tag: "0123abcd", ip: "127.0.0.1" };

    #[test]
    fn each_key_has_its_own_rev_and_a_stale_base_keeps_the_hub_value() {
        let mut db = db();
        let (r, changed) = apply(&mut db, &[ch("theme", json!("ink"), 0), ch("font", json!("Mono"), 0)], OWNER, 1).unwrap();
        assert!(r.iter().all(|x| x.ok && x.rev == 1), "{r:?}");
        assert_eq!(changed.len(), 2);
        // A second change of theme on rev 1; font is untouched (keys never conflict with each other).
        let (r, _) = apply(&mut db, &[ch("theme", json!("moss"), 1)], OWNER, 2).unwrap();
        assert_eq!((r[0].ok, r[0].rev), (true, 2));
        // A stale base: the Hub keeps its value and says what it is.
        let dev = Actor::Device { device_id: "dv_x", machine_id: "mc_x", ip: "" };
        let (r, changed) = apply(&mut db, &[ch("theme", json!("paper"), 1), ch("font", json!("Other"), 1)], dev, 3).unwrap();
        assert_eq!((r[0].ok, r[0].rev, r[0].current.clone()), (false, 2, Some(json!("moss"))));
        assert_eq!((r[1].ok, r[1].rev), (true, 2), "font's own base was current");
        assert_eq!(changed, vec![Changed { key: "font".into(), value: json!("Other"), rev: 2 }]);
        let s = state(&db);
        assert_eq!((s.values["theme"].clone(), s.revs["theme"], s.revs["font"]), (json!("moss"), 2, 2));
        let by: String = db.query_row("SELECT updated_by FROM prefs WHERE key = 'font'", [], |r| r.get(0)).unwrap();
        assert_eq!(by, "device:dv_x");
        // The value the Hub holds already: ok whatever the base, no new rev, nothing audited.
        let audits: i64 = db.query_row("SELECT COUNT(*) FROM audit WHERE event = 'prefs_changed'", [], |r| r.get(0)).unwrap();
        let (r, changed) = apply(&mut db, &[ch("theme", json!("moss"), 0)], OWNER, 4).unwrap();
        assert_eq!((r[0].ok, r[0].rev, changed.len()), (true, 2, 0));
        let after: i64 = db.query_row("SELECT COUNT(*) FROM audit WHERE event = 'prefs_changed'", [], |r| r.get(0)).unwrap();
        assert_eq!(audits, after);
        // Audit rows name keys only, never values.
        let details: Vec<String> = db.prepare("SELECT detail FROM audit WHERE event = 'prefs_changed'").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect();
        assert!(details.iter().all(|d| !d.contains("moss") && !d.contains("Mono")), "{details:?}");
        assert!(details.contains(&"theme,font".to_owned()));
    }

    #[test]
    fn null_is_not_set_and_the_default_is_the_same_preference() {
        let mut db = db();
        let (r, changed) = apply(&mut db, &[ch("terminal_line_height", json!(1.0), 0)], OWNER, 1).unwrap();
        assert_eq!((r[0].ok, r[0].rev, changed.len()), (true, 0, 0), "1.0 is the desktop's default: nothing to store");
        let (r, _) = apply(&mut db, &[ch("terminal_line_height", json!(1.2), 0)], OWNER, 2).unwrap();
        assert_eq!((r[0].ok, r[0].rev), (true, 1));
        let (r, _) = apply(&mut db, &[ch("terminal_line_height", Value::Null, 1)], OWNER, 3).unwrap();
        assert_eq!((r[0].ok, r[0].rev), (true, 2));
        assert_eq!(state(&db).values["terminal_line_height"], Value::Null);
    }

    /// A connector's prefs.local: settings keys only, checked one by one; a refused change is
    /// answered with the Hub's value and nothing of it is stored; every link gets the new prefs.
    #[tokio::test]
    async fn a_device_publishes_settings_keys_only_and_every_link_hears_of_it() {
        let dir = crate::db::tests::temp("prefs-device");
        let st = crate::State::for_tests(&dir, true);
        let (l1, mut out1, mut c1) = crate::link::tests::test_link("dv_a", "mc_a", &"a".repeat(32), 64, None);
        let (l2, mut out2, mut c2) = crate::link::tests::test_link("dv_b", "mc_b", &"b".repeat(32), 64, Some("core_identity_changed"));
        let (l1c, l2c) = (l1.clone(), l2.clone());
        st.links.register_for_tests(l1);
        st.links.register_for_tests(l2);
        let (_seq, mut bus) = st.bus.subscribe();
        apply(&mut st.db.lock(), &[ch("favorites", json!([]), 0)], OWNER, 1).unwrap();
        let msg = PrefsLocal {
            changes: vec![
                ch("theme", json!("moss"), 0),
                ch("zoom", json!(2.0), 0),
                ch("favorites", json!([]), 1),
                ch("font_weight", json!(1000), 0),
                ch("font", json!("Mono"), 0),
                ch("font", json!("Other"), 0),
            ],
        };
        let (r, refused) = from_device(&st, "dv_a", "mc_a", "10.0.0.1", &msg).unwrap();
        assert_eq!(refused, 4, "zoom, favorites, the bad weight and font named twice");
        let got: Vec<(String, bool, u64)> = r.results.iter().map(|x| (x.key.clone(), x.ok, x.rev)).collect();
        assert_eq!(
            got,
            vec![
                ("theme".into(), true, 1),
                ("zoom".into(), false, 0),
                ("favorites".into(), false, 1),
                ("font_weight".into(), false, 0),
                ("font".into(), true, 1),
                ("font".into(), false, 1),
            ]
        );
        assert_eq!(r.results[2].current, Some(json!([])), "favorites is the Hub's own: answered with its value");
        let s = state(&st.db.lock());
        assert_eq!((s.values.get("theme"), s.values.get("font"), s.values.contains_key("zoom"), s.values.contains_key("font_weight")), (Some(&json!("moss")), Some(&json!("Mono")), false, false));
        let (who, machine): (String, Option<String>) = st.db.lock().query_row("SELECT actor, machine_id FROM audit WHERE event = 'prefs_changed' ORDER BY rowid DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((who.as_str(), machine.as_deref()), ("device:dv_a", Some("mc_a")));
        // Both links (the held one too: preferences are the owner's) get every key, through their
        // own actor (nothing is queued before it runs).
        for ((link, out), cmd) in [(&l1c, &mut out1), (&l2c, &mut out2)].into_iter().zip([&mut c1, &mut c2]) {
            assert!(out.try_recv().is_err(), "the push waits for the link's actor");
            assert_eq!(crate::link::tests::deliver_for_tests(&st, link, cmd), 1);
            let crate::link::Out::Text(t) = out.try_recv().expect("a prefs push") else { panic!("text") };
            let v: Value = serde_json::from_str(&t).unwrap();
            assert_eq!((v["t"].as_str(), v["values"]["theme"].as_str(), v["revs"]["font"].as_u64()), (Some("prefs"), Some("moss"), Some(1)), "{v}");
        }
        // The sync bus: one event per changed key, the raw value and its rev.
        let mut events = Vec::new();
        while let Ok(e) = bus.try_recv() {
            events.push(serde_json::from_str::<Value>(&e.text).unwrap());
        }
        let keys: Vec<(&str, Option<u64>, &Value)> = events.iter().map(|e| (e["key"].as_str().unwrap(), e["rev"].as_u64(), &e["value"])).collect();
        assert_eq!(keys, vec![("theme", Some(1), &json!("moss")), ("font", Some(1), &json!("Mono"))]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Review S12 round 1 (finding 7): writers racing on one key publish their bus events in
    /// commit order (the events go out under the commit's database lock), so a client never
    /// takes an older value after a newer one.
    #[test]
    fn concurrent_writers_publish_in_commit_order() {
        let dir = crate::db::tests::temp("prefs-order");
        let st = crate::State::for_tests(&dir, true);
        let from = st.bus.head();
        let writers: Vec<_> = (0..6)
            .map(|_| {
                let st = st.clone();
                std::thread::spawn(move || {
                    let mut done = 0;
                    while done < 25 {
                        let s = state(&st.db.lock());
                        let (rev, value) = (s.revs.get("font_weight").copied().unwrap_or(0), s.values.get("font_weight").cloned());
                        let next = if value == Some(json!(400)) { json!(500) } else { json!(400) };
                        let (_, changed) = commit(&st, &[ch("font_weight", next, rev)], OWNER, db::now_ms()).unwrap();
                        if !changed.is_empty() {
                            done += 1;
                        }
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        let cursor = rea_protocol::wire_sync::Cursor { epoch: st.bus.epoch().to_owned(), seq: from };
        let revs: Vec<u64> = st.bus.since(&cursor, st.bus.head()).unwrap().iter().filter(|e| e.topic == Topic::Prefs).map(|e| serde_json::from_str::<Value>(&e.text).unwrap()["rev"].as_u64().unwrap()).collect();
        assert_eq!(revs.len(), 150);
        assert!(revs.windows(2).all(|w| w[0] + 1 == w[1]), "revs in seq order: {revs:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rows_of_keys_outside_the_allow_list_are_never_shown() {
        let db = db();
        db.execute("INSERT INTO prefs (key, value, rev, updated, updated_by) VALUES ('zoom', '2', 1, 1, 'owner:x')", []).unwrap();
        db.execute("INSERT INTO prefs (key, value, rev, updated, updated_by) VALUES ('theme', '\"ink\"', 3, 1, 'owner:x')", []).unwrap();
        let s = state(&db);
        assert_eq!(s.values.len(), 1);
        assert_eq!(s.revs.get("theme"), Some(&3));
        assert!(!s.values.contains_key("zoom"));
    }
}
