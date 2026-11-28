//! S8: workspace ops at the connector against the recording fake core: the exact core calls and
//! their order for `terminal.start` (run, then the CAS placement, then the placement labels),
//! `terminal.find` through the `rea.op` label, and removals (labels parked before the write,
//! keep=false or kill only after it, never when the batch fails).

mod common;

use common::*;
use rea_protocol::wire_connector::LocalPolicy;
use serde_json::{Value, json};

fn code(r: &rea_protocol::wire_connector::Response) -> String {
    r.error.as_ref().map(|e| e.code.as_str().to_owned()).unwrap_or_else(|| "ok".into())
}

const SP1: &str = "sp11111111111111111111111111111111";
const SP2: &str = "sp22222222222222222222222222222222";
const TB1: &str = "tb33333333333333333333333333333333";
const TB2: &str = "tb44444444444444444444444444444444";
const P1: &str = "p55555555555555555555555555555555";
const P2: &str = "p66666666666666666666666666666666";

fn id(prefix: &str, byte: &str) -> String {
    format!("{prefix}{}", byte.repeat(16))
}

fn doc() -> Value {
    let tab = |tb: &str, p: &str, t: &str| json!({"id": tb, "name": "", "root": {"id": tb, "type": "row", "children": [{"id": p, "type": "block", "content": {"terminal": t}}]}});
    json!({"spaces": [
        {"id": SP1, "name": "api", "folder": "", "tabs": [tab(TB1, P1, "t1")]},
        {"id": SP2, "name": "logs", "folder": "", "tabs": [tab(TB2, P2, "t9")]},
    ]})
}

fn policy(start: bool, end: bool) -> LocalPolicy {
    let mut p = LocalPolicy::default();
    p.capabilities.start = start;
    p.capabilities.end = end;
    p
}

/// The index of the first call `method` (with `pred`) after `from`.
fn at(calls: &[(String, Value)], from: usize, method: &str, pred: impl Fn(&Value) -> bool) -> Option<usize> {
    calls.iter().enumerate().skip(from).find(|(_, (m, p))| m == method && pred(p)).map(|(i, _)| i)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn terminal_start_runs_then_places_then_labels_and_find_resolves_it_by_op_id() {
    let mut env = start(policy(true, false), "s8start").await;
    env.core.set_doc("herdr-app", doc());
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    let before = env.core.call_count();
    let oid = op_id();
    let (tb, p) = (id("tb", "a1"), id("p", "a2"));
    conn.request(1, "terminal.start", json!({"kind": "shell", "cols": 100, "rows": 30, "place": {"new_tab": {"space_id": SP1, "tab_id": tb, "tab_name": "web", "pane_id": p}}}), Some(&oid), now()).await;
    let r = conn.res(1).await;
    assert!(r.ok, "{r:?}");
    let started = r.result.unwrap();
    let address = started["address"].as_str().unwrap().to_owned();
    assert_eq!((started["placed"].as_bool(), started["space_id"].as_str(), started["tab_id"].as_str()), (Some(true), Some(SP1), Some(tb.as_str())), "{started}");
    let calls = env.core.calls();
    // 1. terminal.run: keep, the rea.* labels and herdr.seen=0, never herdr.space/tab or a
    //    forbidden parameter.
    let run = at(&calls, before, "terminal.run", |_| true).expect("terminal.run");
    let rp = &calls[run].1;
    assert_eq!(rp["keep"], true);
    assert_eq!(rp["labels"], json!({"rea.client": "hub", "rea.op": oid, "rea.by": client().client_id, "herdr.seen": "0"}), "{rp}");
    assert_eq!(rp["size"], json!({"cols": 100, "rows": 30}));
    for k in ["on", "line", "env", "parent", "caller", "wait", "display"] {
        assert!(rp.get(k).is_none(), "terminal.run carries no {k}: {rp}");
    }
    // 2. the CAS placement after the run; 3. the placement labels after the write.
    let set = at(&calls, run, "doc.set", |p| p["name"] == "herdr-app").expect("the placement write");
    let label = at(&calls, set, "terminal.label", |p| p["terminal"] == address.as_str()).expect("the placement labels");
    assert!(run < set && set < label);
    assert_eq!(calls[label].1["labels"], json!({"herdr.space": SP1, "herdr.tab": tb}));
    let (d, _) = env.core.doc("herdr-app");
    assert_eq!(d["spaces"][0]["tabs"][1], json!({"id": tb, "name": "web", "root": {"id": tb, "type": "row", "children": [{"id": p, "type": "block", "content": {"terminal": address}}]}}));
    assert!(at(&calls, before, "terminal.kill", |_| true).is_none());
    // terminal.find: the terminal its op_id made (label rea.op), with its place.
    conn.request(2, "terminal.find", json!({"op_id": oid}), None, now()).await;
    let f = conn.res(2).await;
    assert!(f.ok, "{f:?}");
    let t = &f.result.unwrap()["terminal"];
    assert_eq!((t["address"].as_str(), t["placed"].as_bool(), t["space_id"].as_str(), t["tab_id"].as_str()), (Some(address.as_str()), Some(true), Some(SP1), Some(tb.as_str())), "{t}");
    let list = at(&env.core.calls(), set, "terminal.list", |p| p["labels"] == json!({"rea.op": oid}));
    assert!(list.is_some(), "found through terminal.list{{labels:{{rea.op}}}}");
    conn.request(3, "terminal.find", json!({"op_id": op_id()}), None, now()).await;
    assert_eq!(conn.res(3).await.result.unwrap()["terminal"], Value::Null, "another op_id finds nothing");
    // A replayed start runs nothing (duplicate with the first reply).
    let n = env.core.call_count();
    conn.request(4, "terminal.start", json!({"kind": "shell", "cols": 100, "rows": 30, "place": {"new_tab": {"space_id": SP1, "tab_id": tb, "tab_name": "web", "pane_id": p}}}), Some(&oid), now()).await;
    assert_eq!(code(&conn.res(4).await), "duplicate");
    assert!(env.core.methods_since(n).is_empty());
    // A placement that cannot apply (the space is gone) still answers the running terminal,
    // unplaced: it is never started again.
    let oid2 = op_id();
    conn.request(5, "terminal.start", json!({"kind": "shell", "cols": 80, "rows": 24, "place": {"new_tab": {"space_id": id("sp", "ee"), "tab_id": id("tb", "ef"), "tab_name": "", "pane_id": id("p", "f0")}}}), Some(&oid2), now()).await;
    let r = conn.res(5).await;
    assert!(r.ok, "{r:?}");
    let v = r.result.unwrap();
    assert_eq!((v["placed"].as_bool(), v["space_id"].as_str()), (Some(false), None), "{v}");
    assert_eq!(env.core.calls().iter().filter(|(m, p)| m == "terminal.run" && p["labels"]["rea.op"] == oid2.as_str()).count(), 1);
    // Review S8: and it is never labelled for the space that is gone (a desktop would adopt it
    // and re-create that space).
    let a2 = v["address"].as_str().unwrap().to_owned();
    assert!(env.core.calls().iter().all(|(m, p)| !(m == "terminal.label" && p["terminal"] == a2.as_str())), "no placement labels for {a2}");
    assert!(env.audit().iter().any(|l| l["kind"] == "terminal_started" && l["address"] == address.as_str()));
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_detach_removal_parks_first_and_unkeeps_only_after_the_write() {
    let mut env = start(policy(false, false), "s8detach").await;
    env.core.set_doc("herdr-app", doc());
    // t9 is placed in SP2; t7 is unplaced but labelled for SP2 (adoption would bring SP2 back).
    env.core.add_terminal("t9", json!({"herdr.space": SP2, "herdr.tab": TB2}));
    env.core.add_terminal("t7", json!({"herdr.space": SP2}));
    env.core.add_terminal("t1", json!({"herdr.space": SP1, "herdr.tab": TB1}));
    let (mut conn, _, _) = env.online().await;
    // The arbiter's own reads after going online come first (S12 review round 2).
    env.arbiter_settled().await;
    // A removal is interactive: no op_id, nothing runs.
    let before = env.core.call_count();
    conn.request(1, "workspace.edit", json!({"base_version": null, "edits": [{"op": "space.remove", "space_id": SP2, "terminals": "detach"}]}), None, now()).await;
    assert_eq!(code(&conn.res(1).await), "invalid");
    // PR-09: so is a tab.move (it may close its space).
    conn.request(2, "workspace.edit", json!({"base_version": null, "edits": [{"op": "tab.move", "tab_id": TB2, "space_id": SP1, "index": 0}]}), None, now()).await;
    assert_eq!(code(&conn.res(2).await), "invalid");
    // 'end' needs capability end.
    conn.request(3, "workspace.edit", json!({"base_version": null, "edits": [{"op": "space.remove", "space_id": SP2, "terminals": "end"}]}), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(3).await), "capability_disabled");
    assert!(env.core.methods_since(before).is_empty());
    conn.request(4, "workspace.edit", json!({"base_version": 1, "edits": [{"op": "space.remove", "space_id": SP2, "terminals": "detach"}]}), Some(&op_id()), now()).await;
    let r = conn.res(4).await;
    assert!(r.ok, "{r:?}");
    let calls = env.core.calls();
    let set = at(&calls, before, "doc.set", |p| p["name"] == "herdr-app").expect("the layout write");
    for t in ["t7", "t9"] {
        let park = at(&calls, before, "terminal.label", |p| p["terminal"] == t && p["labels"] == json!({"herdr.space": "", "herdr.tab": ""})).unwrap_or_else(|| panic!("{t} parked"));
        let unkeep = at(&calls, before, "terminal.keep", |p| p["terminal"] == t && p["keep"] == false).unwrap_or_else(|| panic!("{t} keep=false"));
        assert!(park < set && set < unkeep, "{t}: labels before the write ({park} < {set}), keep=false after ({unkeep})");
    }
    assert!(at(&calls, before, "terminal.kill", |_| true).is_none(), "detach never kills");
    assert!(at(&calls, before, "terminal.label", |p| p["terminal"] == "t1").is_none(), "t1 is untouched");
    let (d, _) = env.core.doc("herdr-app");
    assert_eq!(rea_protocol::herdr_app::spaces(&d).len(), 1);
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removal_that_keeps_conflicting_restores_labels_and_ends_nothing() {
    let mut env = start(policy(false, true), "s8exhaust").await;
    env.core.set_doc("herdr-app", doc());
    env.core.add_terminal("t9", json!({"herdr.space": SP2, "herdr.tab": TB2}));
    let (mut conn, _, _) = env.online().await;
    let before = env.core.call_count();
    // Every write loses its race: 3 attempts, then conflict_exhausted.
    env.core.race_next_set.store(3, std::sync::atomic::Ordering::SeqCst);
    conn.request(1, "workspace.edit", json!({"base_version": null, "edits": [{"op": "space.remove", "space_id": SP2, "terminals": "end"}]}), Some(&op_id()), now()).await;
    let r = conn.res(1).await;
    assert_eq!(code(&r), "conflict_exhausted", "{r:?}");
    let calls = env.core.calls();
    assert_eq!(calls[before..].iter().filter(|(m, _)| m == "doc.set").count(), 3);
    assert!(at(&calls, before, "terminal.kill", |_| true).is_none(), "nothing ended for a write that never happened");
    assert!(at(&calls, before, "terminal.keep", |_| true).is_none());
    let last = calls.iter().rposition(|(m, p)| m == "terminal.label" && p["terminal"] == "t9").expect("labels put back");
    assert_eq!(calls[last].1["labels"], json!({"herdr.space": SP2, "herdr.tab": TB2}), "t9 is labelled for its place again");
    let (d, _) = env.core.doc("herdr-app");
    assert_eq!(rea_protocol::herdr_app::spaces(&d).len(), 2, "nothing written");
    env.stop().await;
}

/// TM-25 (review S11): the `terminal.start` gate and the launch use the same login shell, as
/// `agents.detect` does. An agent found only through the shell's rc files passes the gate, and the
/// core gets the desktop's launch wrapper (the agent and its task as arguments of
/// `sh -c <script> sh`, never the bare argv); an agent that shell does not find is refused
/// `invalid`, audited, and never reaches the core; an unknown agent and a one-word task likewise.
/// The answers are the same before and after an `agents.detect` (the Agents page's check).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_start_is_gated_and_launched_by_the_same_login_shell() {
    // A throwaway HOME (never the person's) whose .bashrc sets PATH to bin/ (with a `claude`)
    // alone: the host's /etc/profile.d may add folders that hold real agents (/snap/bin).
    let home = std::env::temp_dir().join(format!("rea-conn-tm25-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join(".bashrc"), format!("export PATH=\"{}\"\n", home.join("bin").display())).unwrap();
    std::fs::write(home.join(".profile"), ". \"$HOME/.bashrc\"\n").unwrap();
    std::fs::write(home.join("bin/claude"), "#!/bin/sh\nexit 0\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(home.join("bin/claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    herdr_rea_connector::agents::set_test_env(vec![
        ("HOME".into(), home.clone().into_os_string()),
        ("SHELL".into(), "/bin/bash".into()),
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("ENV".into(), std::ffi::OsString::new()),
    ]);
    let mut env = start(policy(true, false), "s11tm25").await;
    let (mut conn, _, _) = env.online().await;
    let body = |agent: &str, task: Option<&str>| {
        let mut p = json!({"kind": "agent", "agent_id": agent, "cols": 80, "rows": 24, "place": {"none": {}}});
        if let Some(t) = task {
            p["task"] = json!(t);
        }
        p
    };
    let mut id = 0;
    for round in ["before agents.detect", "after agents.detect"] {
        // Found through .bashrc only: started inside the login shell.
        id += 1;
        let oid = op_id();
        conn.request(id, "terminal.start", body("claude", Some("fix the failing test")), Some(&oid), now()).await;
        let r = conn.res(id).await;
        assert!(r.ok, "{round}: {r:?}");
        let calls = env.core.calls();
        let run = calls.iter().rfind(|(m, p)| m == "terminal.run" && p["labels"]["rea.op"] == oid.as_str()).expect("terminal.run");
        let argv: Vec<String> = serde_json::from_value(run.1["argv"].clone()).unwrap();
        assert_eq!((&argv[..2], &argv[3..]), (&["sh".to_owned(), "-c".to_owned()][..], &["sh".to_owned(), "claude".to_owned(), "fix the failing test".to_owned()][..]), "{round}: {argv:?}");
        assert!(argv[2].contains("-lic") && !argv[2].contains("claude"), "{round}: the script names no agent");
        // Not found by that shell; an unknown agent; a one-word task: refused, nothing run.
        for (agent, task, why) in [("codex", None, "not installed"), ("no-such-agent", None, "unknown agent"), ("claude", Some("update"), "one-word task")] {
            id += 1;
            let n = env.core.call_count();
            conn.request(id, "terminal.start", body(agent, task), Some(&op_id()), now()).await;
            let r = conn.res(id).await;
            assert_eq!(code(&r), "invalid", "{round} {agent}: {r:?}");
            assert!(env.core.methods_since(n).iter().all(|m| m != "terminal.run"), "{round} {agent}: nothing ran");
            let detail = format!("terminal.start agent: {why}");
            assert!(env.audit().iter().any(|l| l["kind"] == "op_refused" && l["result"] == "invalid" && l["detail"] == detail.as_str()), "{round}: {detail} audited");
        }
        if round == "before agents.detect" {
            id += 1;
            conn.request(id, "agents.detect", json!({}), None, now()).await;
            let r = conn.res(id).await;
            assert!(r.ok, "{r:?}");
            let installed = &r.result.unwrap()["installed"];
            assert_eq!((installed["claude"].as_bool(), installed["codex"].as_bool()), (Some(true), Some(false)), "{installed}");
        }
    }
    // The task never reaches the audit.
    assert!(env.audit().iter().all(|l| !l.to_string().contains("fix the failing test")));
    env.stop().await;
    let _ = std::fs::remove_dir_all(home);
}
