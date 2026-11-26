//! WorkspaceEdit table tests, placement, removal plans, unknown-field preservation and the CAS
//! re-apply semantics against an in-memory store.

use rea_protocol::edits::{self, Applied, EditErrorCode, EditFailure, Outcome, Place, PreStep, TerminalOps, TerminalStep, Terminals, WorkspaceEdit};
use rea_protocol::{DocStore, StoreError, herdr_app, labels};
use serde_json::{Value, json};
use std::future::Future;
use std::path::PathBuf;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

const SP1: &str = "sp1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a";
const SP2: &str = "sp2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";
const TB1: &str = "tb3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c";
const TB2: &str = "tb4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d";
const TB3: &str = "tb5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e";
const P1: &str = "p6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f";
const P2: &str = "p70707070707070707070707070707070";
const P3: &str = "p81818181818181818181818181818181";
const P4: &str = "p92929292929292929292929292929292";
const S1: &str = "sa3a3a3a3a3a3a3a3a3a3a3a3a3a3a3a3";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/herdr-app").join(name)).unwrap()
}

fn split_doc() -> Value {
    serde_json::from_str(&fixture("desktop-split.json")).unwrap()
}

fn edit(v: Value) -> WorkspaceEdit {
    serde_json::from_value(v).unwrap()
}

fn space<'a>(doc: &'a Value, id: &str) -> &'a Value {
    herdr_app::spaces(doc).iter().find(|s| s["id"] == id).unwrap()
}

fn space_ids(doc: &Value) -> Vec<&str> {
    herdr_app::spaces(doc).iter().map(|s| s["id"].as_str().unwrap()).collect()
}

fn tab_ids(doc: &Value, sp: &str) -> Vec<String> {
    herdr_app::tabs(space(doc, sp)).iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect()
}

type Check = fn(&Value, &Applied);

/// One row: edits on the split fixture, then the expected outcomes or error.
struct Row {
    name: &'static str,
    edits: Value,
    expect: Result<(&'static [Outcome], Check), EditErrorCode>,
}

#[test]
fn table_of_edits() {
    const A: Outcome = Outcome::Applied;
    const N: Outcome = Outcome::Noop;
    let rows = vec![
        Row { name: "space.rename", edits: json!([{"op": "space.rename", "space_id": SP1, "name": "api v2", "expect_name": "api"}]), expect: Ok((&[A], |d, _| assert_eq!(space(d, SP1)["name"], "api v2"))) },
        Row { name: "space.rename stale expect_name", edits: json!([{"op": "space.rename", "space_id": SP1, "name": "x", "expect_name": "old"}]), expect: Err(EditErrorCode::NameChanged) },
        Row { name: "space.rename same name", edits: json!([{"op": "space.rename", "space_id": SP1, "name": "api"}]), expect: Ok((&[N], |_, a| assert!(!a.changed))) },
        Row { name: "space.rename missing", edits: json!([{"op": "space.rename", "space_id": "sp_gone", "name": "x"}]), expect: Err(EditErrorCode::TargetMissing) },
        Row { name: "space.rename sanitizes", edits: json!([{"op": "space.rename", "space_id": SP1, "name": "a\u{202E}b\u{1b}[31m"}]), expect: Ok((&[A], |d, _| assert_eq!(space(d, SP1)["name"], "ab[31m"))) },
        Row { name: "space.rename too long", edits: json!([{"op": "space.rename", "space_id": SP1, "name": "x".repeat(65)}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "space.rename empty name is fine", edits: json!([{"op": "space.rename", "space_id": SP1, "name": ""}]), expect: Ok((&[A], |d, _| assert_eq!(space(d, SP1)["name"], ""))) },
        Row { name: "space.rename bad id", edits: json!([{"op": "space.rename", "space_id": "a/b", "name": "x"}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "space.set_folder", edits: json!([{"op": "space.set_folder", "space_id": SP2, "folder": "/srv"}]), expect: Ok((&[A], |d, _| assert_eq!(space(d, SP2)["folder"], "/srv"))) },
        Row { name: "space.set_folder control chars", edits: json!([{"op": "space.set_folder", "space_id": SP2, "folder": "/a\nb"}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "space.set_folder UNC", edits: json!([{"op": "space.set_folder", "space_id": SP2, "folder": "\\\\attacker.example\\share"}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "space.set_folder forward UNC", edits: json!([{"op": "space.set_folder", "space_id": SP2, "folder": "//attacker/share"}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "space.set_folder relative", edits: json!([{"op": "space.set_folder", "space_id": SP2, "folder": "../../etc"}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "space.set_folder empty means home", edits: json!([{"op": "space.set_folder", "space_id": SP2, "folder": ""}]), expect: Ok((&[A], |d, _| assert_eq!(space(d, SP2)["folder"], ""))) },
        Row { name: "space.set_folder windows", edits: json!([{"op": "space.set_folder", "space_id": SP2, "folder": "C:\\Users\\me"}]), expect: Ok((&[A], |d, _| assert_eq!(space(d, SP2)["folder"], "C:\\Users\\me"))) },
        Row { name: "space.move to front", edits: json!([{"op": "space.move", "space_id": SP2, "index": 0}]), expect: Ok((&[A], |d, _| assert_eq!(space_ids(d), [SP2, SP1]))) },
        Row { name: "space.move clamps to the end", edits: json!([{"op": "space.move", "space_id": SP2, "index": 99}]), expect: Ok((&[N], |d, _| assert_eq!(space_ids(d), [SP1, SP2]))) },
        Row {
            name: "space.remove detach",
            edits: json!([{"op": "space.remove", "space_id": SP2, "terminals": "detach"}]),
            expect: Ok((&[A], |d, a| {
                assert_eq!(space_ids(d), [SP1]);
                assert_eq!(a.removed_terminals, vec![("t1b".to_owned(), Terminals::Detach)]);
                assert_eq!(a.removed_spaces, vec![(SP2.to_owned(), Terminals::Detach)]);
                assert_eq!(a.removed_tabs, vec![(TB3.to_owned(), Terminals::Detach)]);
            })),
        },
        Row { name: "space.remove already gone", edits: json!([{"op": "space.remove", "space_id": "spgone", "terminals": "end"}]), expect: Ok((&[N], |_, a| assert!(!a.changed))) },
        Row { name: "tab.rename", edits: json!([{"op": "tab.rename", "tab_id": TB2, "name": "docs", "expect_name": "notes"}]), expect: Ok((&[A], |d, _| assert_eq!(herdr_app::tabs(space(d, SP1))[1]["name"], "docs"))) },
        Row { name: "tab.rename stale", edits: json!([{"op": "tab.rename", "tab_id": TB2, "name": "docs", "expect_name": "x"}]), expect: Err(EditErrorCode::NameChanged) },
        Row { name: "tab.move within its space", edits: json!([{"op": "tab.move", "tab_id": TB2, "space_id": SP1, "index": 0}]), expect: Ok((&[A], |d, _| assert_eq!(tab_ids(d, SP1), [TB2, TB1]))) },
        Row {
            name: "tab.move to another space relabels its terminals",
            edits: json!([{"op": "tab.move", "tab_id": TB1, "space_id": SP2, "index": 0}]),
            expect: Ok((&[A], |d, a| {
                assert_eq!(tab_ids(d, SP2), [TB1, TB3]);
                assert_eq!(tab_ids(d, SP1), [TB2]);
                let moved: Vec<&str> = a.relabel.iter().map(|(t, s, tab)| {
                    assert_eq!((s.as_str(), tab.as_str()), (SP2, TB1));
                    t.as_str()
                }).collect();
                assert_eq!(moved, ["t1", "t2", "t3"]);
            })),
        },
        Row {
            name: "tab.move of a space's last tab closes that space",
            edits: json!([{"op": "tab.move", "tab_id": TB3, "space_id": SP1, "index": 5}]),
            expect: Ok((&[A], |d, a| {
                assert_eq!(space_ids(d), [SP1]);
                assert_eq!(tab_ids(d, SP1), [TB1, TB2, TB3]);
                assert_eq!(a.removed_spaces, vec![(SP2.to_owned(), Terminals::Detach)]);
                assert!(a.removed_terminals.is_empty(), "its terminal moved along");
            })),
        },
        Row { name: "tab.move to a missing space", edits: json!([{"op": "tab.move", "tab_id": TB1, "space_id": "spx", "index": 0}]), expect: Err(EditErrorCode::TargetMissing) },
        Row {
            name: "tab.remove end",
            edits: json!([{"op": "tab.remove", "tab_id": TB1, "terminals": "end"}]),
            expect: Ok((&[A], |d, a| {
                assert_eq!(tab_ids(d, SP1), [TB2]);
                assert_eq!(a.removed_terminals.iter().map(|(t, m)| (t.as_str(), *m)).collect::<Vec<_>>(), [("t1", Terminals::End), ("t2", Terminals::End), ("t3", Terminals::End)]);
            })),
        },
        Row { name: "tab.remove of the last tab closes the space", edits: json!([{"op": "tab.remove", "tab_id": TB3, "terminals": "detach"}]), expect: Ok((&[A], |d, a| {
            assert_eq!(space_ids(d), [SP1]);
            assert_eq!(a.removed_spaces.len(), 1);
        })) },
        Row {
            name: "pane.close inside a split collapses the column",
            edits: json!([{"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "detach"}]),
            expect: Ok((&[A], |d, a| {
                let root = &herdr_app::tabs(space(d, SP1))[0]["root"];
                assert_eq!(root["children"][1]["id"], P3, "the column gave way to its last pane");
                assert_eq!(root["children"][1]["size"], json!({"weight": 0.5}));
                assert_eq!(a.removed_terminals, vec![("t2".to_owned(), Terminals::Detach)]);
            })),
        },
        Row {
            name: "pane.close gives the share to the next pane",
            edits: json!([{"op": "pane.close", "tab_id": TB1, "pane_id": P1, "terminals": "detach"}]),
            expect: Ok((&[A], |d, _| {
                let root = &herdr_app::tabs(space(d, SP1))[0]["root"];
                assert_eq!(root["children"].as_array().unwrap().len(), 1);
                assert_eq!((root["children"][0]["id"].as_str(), &root["children"][0]["size"]), (Some(S1), &json!({"weight": 1.0})));
            })),
        },
        Row { name: "pane.close of the last pane closes the tab", edits: json!([{"op": "pane.close", "tab_id": TB2, "pane_id": P4, "terminals": "detach"}]), expect: Ok((&[A], |d, a| {
            assert_eq!(tab_ids(d, SP1), [TB1]);
            assert!(a.removed_terminals.is_empty(), "a mod pane has no terminal");
        })) },
        Row { name: "pane.close of a container", edits: json!([{"op": "pane.close", "tab_id": TB1, "pane_id": S1, "terminals": "detach"}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "pane.close of the tab root", edits: json!([{"op": "pane.close", "tab_id": TB1, "pane_id": TB1, "terminals": "detach"}]), expect: Err(EditErrorCode::Invalid) },
        Row { name: "pane.close already gone", edits: json!([{"op": "pane.close", "tab_id": TB1, "pane_id": "pgone", "terminals": "detach"}]), expect: Ok((&[N], |_, a| assert!(!a.changed))) },
        Row { name: "pane.close in a gone tab", edits: json!([{"op": "pane.close", "tab_id": "tbgone", "pane_id": P1, "terminals": "detach"}]), expect: Ok((&[N], |_, _| {})) },
        Row {
            name: "a batch applies in order",
            edits: json!([{"op": "space.rename", "space_id": SP2, "name": "home"}, {"op": "space.move", "space_id": SP2, "index": 0}, {"op": "tab.remove", "tab_id": TB2, "terminals": "detach"}]),
            expect: Ok((&[A, A, A], |d, _| {
                assert_eq!(space_ids(d), [SP2, SP1]);
                assert_eq!(space(d, SP2)["name"], "home");
            })),
        },
        Row { name: "a batch is all or nothing", edits: json!([{"op": "space.rename", "space_id": SP1, "name": "ok"}, {"op": "tab.rename", "tab_id": "tbx", "name": "x"}]), expect: Err(EditErrorCode::TargetMissing) },
    ];
    for row in rows {
        let edits: Vec<WorkspaceEdit> = serde_json::from_value(row.edits.clone()).unwrap_or_else(|e| panic!("{}: {e}", row.name));
        let before = split_doc();
        let mut doc = before.clone();
        match (edits::apply(&mut doc, &edits), row.expect) {
            (Ok(a), Ok((outcomes, check))) => {
                assert_eq!(a.results.iter().map(|r| r.outcome).collect::<Vec<_>>(), outcomes, "{}", row.name);
                assert_eq!(a.changed, doc != before, "{}", row.name);
                herdr_app::validate(&doc).unwrap_or_else(|e| panic!("{}: result invalid: {e}", row.name));
                check(&doc, &a);
            }
            (Err(e), Err(code)) => {
                assert_eq!(e.code, code, "{}: {e}", row.name);
                assert_eq!(doc, before, "{}: nothing changed on error", row.name);
            }
            (got, _) => panic!("{}: unexpected {got:?}", row.name),
        }
    }
}

#[test]
fn edits_refuse_unknown_fields_and_ops() {
    assert!(serde_json::from_value::<WorkspaceEdit>(json!({"op": "space.rename", "space_id": SP1, "name": "x", "value": {}})).is_err());
    assert!(serde_json::from_value::<WorkspaceEdit>(json!({"op": "space.create", "space_id": SP1})).is_err());
    assert!(serde_json::from_value::<WorkspaceEdit>(json!({"op": "space.remove", "space_id": SP1, "terminals": "kill"})).is_err());
    assert!(edits::apply(&mut split_doc(), &[]).is_err(), "an empty batch");
    let e = edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P1, "terminals": "end"}));
    assert!(e.is_removal() && edits::needs_end(std::slice::from_ref(&e)) && edits::is_interactive(std::slice::from_ref(&e)));
    let r = edit(json!({"op": "tab.rename", "tab_id": TB1, "name": "x"}));
    assert!(!edits::is_interactive(std::slice::from_ref(&r)));
    assert_eq!(serde_json::to_value(&r).unwrap(), json!({"op": "tab.rename", "tab_id": TB1, "name": "x"}));
}

#[test]
fn a_document_that_does_not_validate_is_never_rewritten() {
    let mut doc = split_doc();
    doc["spaces"][0]["tabs"][0]["root"]["children"][0]["type"] = json!("grid");
    let before = doc.clone();
    let e = edits::apply(&mut doc, &[edit(json!({"op": "space.rename", "space_id": SP1, "name": "x"}))]).unwrap_err();
    assert_eq!((e.code, e.failing_edit), (EditErrorCode::ReadOnly, None));
    assert_eq!(doc, before);
    let e = edits::apply_place(&mut doc, &Place::Unplaced {}, "t9").unwrap_err();
    assert_eq!(e.code, EditErrorCode::ReadOnly);
}

#[test]
fn unknown_space_and_tab_fields_survive_byte_for_byte() {
    let text = fixture("unknown-fields.json");
    let doc: Value = serde_json::from_str(&text).unwrap();
    let compact = serde_json::to_string(&doc).unwrap();
    let mut edited = doc.clone();
    edits::apply(&mut edited, &[edit(json!({"op": "space.rename", "space_id": SP1, "name": "renamed"})), edit(json!({"op": "tab.rename", "tab_id": TB1, "name": "tab one"}))]).unwrap();
    let out = serde_json::to_string(&edited).unwrap();
    let expected = compact.replacen(r#""name":"work""#, r#""name":"renamed""#, 1).replacen(r#""name":"","root""#, r#""name":"tab one","root""#, 1);
    assert_eq!(out, expected, "only the two names changed, every other byte is the same");
    for key in ["color", "pinned_at"] {
        assert_eq!(serde_json::to_string(&edited["spaces"][0][key]).unwrap(), serde_json::to_string(&doc["spaces"][0][key]).unwrap());
    }
    for key in ["floating", "accent"] {
        assert_eq!(serde_json::to_string(&edited["spaces"][0]["tabs"][0][key]).unwrap(), serde_json::to_string(&doc["spaces"][0]["tabs"][0][key]).unwrap());
    }
    // A split in that tab keeps them too.
    let mut split = doc.clone();
    let place = Place::Split { tab_id: TB1.into(), target_pane_id: "p6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f".into(), direction: edits::Direction::Down, pane_id: format!("p{}", "c5".repeat(16)), container_id: format!("s{}", "d6".repeat(16)) };
    assert_eq!(edits::apply_place(&mut split, &place, "t3").unwrap(), Outcome::Applied);
    assert_eq!(split["spaces"][0]["tabs"][0]["floating"], doc["spaces"][0]["tabs"][0]["floating"]);
    assert_eq!(split["spaces"][0]["color"], "teal");
    // Writing a rename of a space with a missing name inserts it where the desktop puts it.
    let mut no_name = json!({"spaces": [{"id": SP1, "folder": "/x", "zz": 1, "tabs": []}]});
    edits::apply(&mut no_name, &[edit(json!({"op": "space.rename", "space_id": SP1, "name": "n"}))]).unwrap();
    assert_eq!(serde_json::to_string(&no_name).unwrap(), format!(r#"{{"spaces":[{{"id":"{SP1}","name":"n","folder":"/x","zz":1,"tabs":[]}}]}}"#));
}

fn new_id(prefix: &str, byte: &str) -> String {
    format!("{prefix}{}", byte.repeat(16))
}

#[test]
fn placement_templates_and_idempotence() {
    let mut doc = Value::Null;
    let place = Place::NewSpace { space_id: new_id("sp", "01"), name: "web".into(), folder: "/home/u".into(), tab_id: new_id("tb", "02"), tab_name: "".into(), pane_id: new_id("p", "03") };
    assert_eq!(edits::apply_place(&mut doc, &place, "t4").unwrap(), Outcome::Applied);
    assert_eq!(doc, json!({"spaces": [herdr_app::space_template(&new_id("sp", "01"), "web", "/home/u", herdr_app::tab_template(&new_id("tb", "02"), "", herdr_app::pane_template(&new_id("p", "03"), "t4")))]}));
    let once = doc.clone();
    assert_eq!(edits::apply_place(&mut doc, &place, "t4").unwrap(), Outcome::Noop, "a retry after a lost reply");
    assert_eq!(doc, once);
    let other = Place::NewSpace { space_id: new_id("sp", "01"), name: "different".into(), folder: "/".into(), tab_id: new_id("tb", "04"), tab_name: "".into(), pane_id: new_id("p", "05") };
    assert_eq!(edits::apply_place(&mut doc, &other, "t5").unwrap_err().code, EditErrorCode::IdExistsDifferent);
    let placed_twice = Place::NewTab { space_id: new_id("sp", "01"), tab_id: new_id("tb", "06"), tab_name: "".into(), pane_id: new_id("p", "07") };
    assert_eq!(edits::apply_place(&mut doc, &placed_twice, "t4").unwrap(), Outcome::Noop, "t4 already has a pane");
    let tab = Place::NewTab { space_id: new_id("sp", "01"), tab_id: new_id("tb", "06"), tab_name: "logs".into(), pane_id: new_id("p", "07") };
    assert_eq!(edits::apply_place(&mut doc, &tab, "t6").unwrap(), Outcome::Applied);
    assert_eq!(tab_ids(&doc, &new_id("sp", "01")), [new_id("tb", "02"), new_id("tb", "06")]);
    let missing = Place::NewTab { space_id: "spgone".into(), tab_id: new_id("tb", "08"), tab_name: "".into(), pane_id: new_id("p", "09") };
    assert_eq!(edits::apply_place(&mut doc, &missing, "t7").unwrap_err().code, EditErrorCode::TargetMissing);
    let split = Place::Split { tab_id: new_id("tb", "02"), target_pane_id: new_id("p", "03"), direction: edits::Direction::Right, pane_id: new_id("p", "0a"), container_id: new_id("s", "0b") };
    assert_eq!(edits::apply_place(&mut doc, &split, "t8").unwrap(), Outcome::Applied);
    let root = &herdr_app::tabs(space(&doc, &new_id("sp", "01")))[0]["root"];
    assert_eq!(root["children"].as_array().unwrap().len(), 2, "a right split reuses the row");
    assert_eq!(edits::apply_place(&mut doc, &split, "t8").unwrap(), Outcome::Noop);
    let bad_ids = Place::NewSpace { space_id: "mine".into(), name: "".into(), folder: "".into(), tab_id: new_id("tb", "0c"), tab_name: "".into(), pane_id: new_id("p", "0d") };
    assert_eq!(edits::apply_place(&mut doc, &bad_ids, "t9").unwrap_err().code, EditErrorCode::Invalid);
    assert_eq!(edits::apply_place(&mut doc, &Place::Unplaced {}, "t9").unwrap(), Outcome::Noop);
    assert_eq!(edits::apply_place(&mut doc, &split, "x/t9").unwrap_err().code, EditErrorCode::Invalid);
    assert_eq!(serde_json::to_value(&split).unwrap()["split"]["direction"], "right");
    assert!(serde_json::from_value::<Place>(json!({"split": {"tab_id": "a", "target_pane_id": "b", "direction": "left", "pane_id": "c", "container_id": "d"}})).is_err());
}

#[test]
fn removal_plans_park_every_affected_terminal_and_nothing_still_placed() {
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[edit(json!({"op": "space.remove", "space_id": SP1, "terminals": "detach"}))]).unwrap();
    let lab = |space: &str, tab: &str| labels::place(space, tab);
    let live = [
        ("t1".to_owned(), lab(SP1, TB1)),
        ("t7".to_owned(), lab(SP1, "")), // unplaced, labelled with the removed space: adoption would bring it back
        ("t8".to_owned(), lab("", TB2)), // labelled with a removed tab
        ("t9".to_owned(), lab(SP2, TB3)),
        ("t1b".to_owned(), lab(SP1, TB1)), // stale label, but still placed in SP2
        ("t6".to_owned(), lab(SP1, TB3)), // its space goes, its tab lives on in SP2: relabelled, not parked
        ("main".to_owned(), lab(SP1, TB1)), // not an address: never touched
    ];
    let plan = edits::removal_plan(&doc, &a, live.iter().map(|(a, l)| (a.as_str(), l)));
    let got: Vec<(&str, Terminals)> = plan.iter().map(|p| (p.address.as_str(), p.mode)).collect();
    assert_eq!(got, [("t1", Terminals::Detach), ("t2", Terminals::Detach), ("t3", Terminals::Detach), ("t7", Terminals::Detach), ("t8", Terminals::Detach)]);
    let p = edits::plan(&doc, &a, live.iter().map(|(a, l)| (a.as_str(), l)));
    assert_eq!(p.before[0].core_call(), ("terminal.label", json!({"terminal": "t1", "labels": {"herdr.space": "", "herdr.tab": ""}})));
    assert_eq!(p.before.last().unwrap(), &TerminalStep::Label { address: "t6".into(), labels: lab(SP2, TB3) });
    assert_eq!(p.before.len(), 6);
    assert!(p.after.iter().all(|s| matches!(s, TerminalStep::Unkeep { .. })), "keep=false only after the write");
    assert_eq!(p.after[0].core_call(), ("terminal.keep", json!({"terminal": "t1", "keep": false})));
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "detach"})), edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P3, "terminals": "end"}))]).unwrap();
    let plan = edits::removal_plan(&doc, &a, std::iter::empty());
    assert_eq!(plan, vec![PreStep { address: "t2".into(), mode: Terminals::Detach }, PreStep { address: "t3".into(), mode: Terminals::End }]);
    let p = edits::plan(&doc, &a, std::iter::empty());
    assert_eq!(p.after, vec![TerminalStep::Unkeep { address: "t2".into() }, TerminalStep::Kill { address: "t3".into() }]);
    assert_eq!(p.after[1].core_call(), ("terminal.kill", json!({"terminal": "t3"})));
    assert!(p.before.iter().all(|s| matches!(s, TerminalStep::Label { .. })), "nothing irreversible before the write");
}

#[test]
fn relabel_follows_later_edits_of_the_batch() {
    let t1_moved = || edit(json!({"op": "tab.move", "tab_id": TB1, "space_id": SP2, "index": 0}));
    // Moved, then one of its panes closed: t2 is not relabelled (it is parked instead).
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[t1_moved(), edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "detach"}))]).unwrap();
    assert_eq!(a.relabel, vec![("t1".to_owned(), SP2.to_owned(), TB1.to_owned()), ("t3".to_owned(), SP2.to_owned(), TB1.to_owned())]);
    assert_eq!(edits::removal_plan(&doc, &a, std::iter::empty()), vec![PreStep { address: "t2".into(), mode: Terminals::Detach }]);
    // Moved into a space that the batch then removes: nothing to relabel, everything parked.
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[t1_moved(), edit(json!({"op": "space.remove", "space_id": SP2, "terminals": "detach"}))]).unwrap();
    assert!(a.relabel.is_empty(), "{:?}", a.relabel);
    let parked: Vec<String> = edits::removal_plan(&doc, &a, std::iter::empty()).into_iter().map(|p| p.address).collect();
    assert_eq!(parked, ["t1", "t1b", "t2", "t3"]);
    // Moved twice: each address once, at its final place.
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[t1_moved(), edit(json!({"op": "tab.move", "tab_id": TB1, "space_id": SP1, "index": 0}))]).unwrap();
    assert_eq!(a.relabel, vec![("t1".to_owned(), SP1.to_owned(), TB1.to_owned()), ("t2".to_owned(), SP1.to_owned(), TB1.to_owned()), ("t3".to_owned(), SP1.to_owned(), TB1.to_owned())]);
    let p = edits::plan(&doc, &a, std::iter::empty());
    assert_eq!(p.after.len(), 3);
    assert!(p.before.is_empty());
}

#[test]
fn moving_a_spaces_last_tab_parks_or_relabels_its_labelled_terminals() {
    // TB3 is SP2's only tab: moving it removes SP2.
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[edit(json!({"op": "tab.move", "tab_id": TB3, "space_id": SP1, "index": 9}))]).unwrap();
    assert!(a.touches_terminals(), "a tab.move that removes a space needs the terminal steps");
    // PR-09: a tab.move can close a space, so it needs an op_id and a fresh issued_at.
    assert!(edits::is_interactive(&[edit(json!({"op": "tab.move", "tab_id": TB3, "space_id": SP1, "index": 9}))]));
    let live = [
        ("t9".to_owned(), labels::place(SP2, TB3)), // unplaced, mid-adoption into the moved tab
        ("t10".to_owned(), labels::place(SP2, "")), // unplaced, labelled with the removed space only
        ("t1b".to_owned(), labels::place(SP2, TB3)), // placed (moved along)
    ];
    let p = edits::plan(&doc, &a, live.iter().map(|(a, l)| (a.as_str(), l)));
    assert_eq!(p.before, vec![
        TerminalStep::Label { address: "t10".into(), labels: labels::park() },
        TerminalStep::Label { address: "t9".into(), labels: labels::place(SP1, TB3) },
    ]);
    assert_eq!(p.after, vec![TerminalStep::Unkeep { address: "t10".into() }, TerminalStep::Label { address: "t1b".into(), labels: labels::place(SP1, TB3) }]);
}

#[test]
fn a_space_or_tab_closed_as_a_side_effect_closes_with_detach() {
    // PR-37: 'end' on a space's last pane ends that pane's terminal only. Its tab and space close
    // as a side effect, so unplaced terminals that only carry their labels are parked.
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[edit(json!({"op": "pane.close", "tab_id": TB3, "pane_id": "pb4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4", "terminals": "end"}))]).unwrap();
    assert_eq!(space_ids(&doc), [SP1]);
    assert_eq!(a.removed_terminals, vec![("t1b".to_owned(), Terminals::End)]);
    assert_eq!((a.removed_tabs.clone(), a.removed_spaces.clone()), (vec![(TB3.to_owned(), Terminals::Detach)], vec![(SP2.to_owned(), Terminals::Detach)]));
    let live = [("t1b".to_owned(), labels::place(SP2, TB3)), ("t20".to_owned(), labels::place(SP2, "")), ("t21".to_owned(), labels::place(SP2, TB3))];
    let plan = edits::removal_plan(&doc, &a, live.iter().map(|(a, l)| (a.as_str(), l)));
    assert_eq!(plan, vec![
        PreStep { address: "t1b".into(), mode: Terminals::End },
        PreStep { address: "t20".into(), mode: Terminals::Detach },
        PreStep { address: "t21".into(), mode: Terminals::Detach },
    ]);
    // An explicit tab.remove 'end' ends the tab's terminals and those labelled for the tab; its
    // space, closed with it, parks the ones labelled only for the space.
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[edit(json!({"op": "tab.remove", "tab_id": TB3, "terminals": "end"}))]).unwrap();
    let plan = edits::removal_plan(&doc, &a, live.iter().map(|(a, l)| (a.as_str(), l)));
    assert_eq!(plan, vec![
        PreStep { address: "t1b".into(), mode: Terminals::End },
        PreStep { address: "t20".into(), mode: Terminals::Detach },
        PreStep { address: "t21".into(), mode: Terminals::End },
    ]);
    // An explicit space.remove 'end' covers everything labelled for it.
    let mut doc = split_doc();
    let a = edits::apply(&mut doc, &[edit(json!({"op": "space.remove", "space_id": SP2, "terminals": "end"}))]).unwrap();
    assert!(edits::removal_plan(&doc, &a, live.iter().map(|(a, l)| (a.as_str(), l))).iter().all(|p| p.mode == Terminals::End));
}

#[test]
fn terminals_in_floats_and_unknown_fields_leave_with_their_tab_and_are_not_placed() {
    // PR-36: the newer build's tab-level `floating` holds t2; removing the tab removes it too.
    let doc: Value = serde_json::from_str(&fixture("unknown-fields.json")).unwrap();
    let mut d = doc.clone();
    let a = edits::apply(&mut d, &[edit(json!({"op": "tab.remove", "tab_id": TB1, "terminals": "end"}))]).unwrap();
    // Review S8: t2 was shown to no client, so 'end' (confirmed for what the web showed) never
    // reaches it: it is parked, even when its labels name the removed tab.
    assert_eq!(a.removed_terminals, vec![("t1".to_owned(), Terminals::End), ("t2".to_owned(), Terminals::Detach)]);
    assert!(a.detach_only.contains("t2") && !a.detach_only.contains("t1"));
    let live = [("t1".to_owned(), labels::place(SP1, TB1)), ("t2".to_owned(), labels::place(SP1, TB1))];
    assert_eq!(
        edits::removal_plan(&d, &a, live.iter().map(|(a, l)| (a.as_str(), l))),
        vec![PreStep { address: "t1".into(), mode: Terminals::End }, PreStep { address: "t2".into(), mode: Terminals::Detach }]
    );
    let mut d = doc.clone();
    let a = edits::apply(&mut d, &[edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P1, "terminals": "detach"}))]).unwrap();
    assert_eq!(a.removed_terminals, vec![("t1".to_owned(), Terminals::Detach), ("t2".to_owned(), Terminals::Detach)], "the last pane closes the tab with its floating pane");
    let mut d = doc.clone();
    let a = edits::apply(&mut d, &[edit(json!({"op": "space.remove", "space_id": SP1, "terminals": "detach"}))]).unwrap();
    assert_eq!(a.removed_terminals.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["t1", "t2"]);
    // PR-35: a closed pane's terminal also shown in a node-level float is not placed for the
    // desktop (tree blocks only), so it is parked.
    let mut d = split_doc();
    d["spaces"][0]["tabs"][0]["root"]["floating"] = json!([{"id": format!("f{}", "e7".repeat(16)), "content": {"terminal": "t2"}}]);
    herdr_app::validate(&d).unwrap();
    let a = edits::apply(&mut d, &[edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "detach"}))]).unwrap();
    let live = [("t2".to_owned(), labels::place(SP1, TB1))];
    assert_eq!(edits::removal_plan(&d, &a, live.iter().map(|(a, l)| (a.as_str(), l))), vec![PreStep { address: "t2".into(), mode: Terminals::Detach }]);
    assert!(!herdr_app::is_placed(&d, "t2"));
    // A placement never counts a float as a pane: a terminal shown only in a float gets one.
    let place = Place::Split { tab_id: TB1.into(), target_pane_id: P1.into(), direction: edits::Direction::Right, pane_id: new_id("p", "e8"), container_id: new_id("s", "e9") };
    assert_eq!(edits::apply_place(&mut d, &place, "t2").unwrap(), Outcome::Applied);
    assert!(herdr_app::is_placed(&d, "t2"));
}

#[test]
fn tabs_without_a_root_are_empty_tabs() {
    // PR-38: the desktop's empty root, and a tab without one, are editable empty tabs.
    let mut doc = split_doc();
    let empty = new_id("tb", "aa");
    let rootless = new_id("tb", "ab");
    doc["spaces"][1]["tabs"].as_array_mut().unwrap().push(json!({"id": empty, "name": "", "root": {"id": "", "type": "row", "children": []}}));
    doc["spaces"][1]["tabs"].as_array_mut().unwrap().push(json!({"id": rootless, "name": "x"}));
    herdr_app::validate(&doc).unwrap();
    let mut d = doc.clone();
    let a = edits::apply(&mut d, &[edit(json!({"op": "tab.rename", "tab_id": rootless, "name": "y"})), edit(json!({"op": "pane.close", "tab_id": empty, "pane_id": P1, "terminals": "detach"}))]).unwrap();
    assert_eq!(a.results.iter().map(|r| r.outcome).collect::<Vec<_>>(), [Outcome::Applied, Outcome::Noop]);
    let split = Place::Split { tab_id: rootless.clone(), target_pane_id: P1.into(), direction: edits::Direction::Down, pane_id: new_id("p", "ac"), container_id: new_id("s", "ad") };
    assert_eq!(edits::apply_place(&mut d, &split, "t9").unwrap_err().code, EditErrorCode::TargetMissing, "no pane to split, no panic");
    let a = edits::apply(&mut d, &[edit(json!({"op": "tab.remove", "tab_id": empty, "terminals": "end"})), edit(json!({"op": "tab.remove", "tab_id": rootless, "terminals": "end"}))]).unwrap();
    assert!(a.removed_terminals.is_empty());
    assert_eq!(tab_ids(&d, SP2), [TB3]);
}

// ---- CAS re-apply against an in-memory store ---------------------------------------------------

fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

type Racer = Box<dyn FnMut(&mut Value) + Send>;

struct Store {
    value: Value,
    version: u64,
    /// Another writer that lands just before each of our writes.
    racers: Vec<Racer>,
    sets: usize,
}

impl DocStore for Store {
    async fn get(&mut self) -> Result<(Value, u64), StoreError> {
        Ok((self.value.clone(), self.version))
    }
    async fn set(&mut self, version: u64, value: &Value) -> Result<u64, StoreError> {
        self.sets += 1;
        if !self.racers.is_empty() {
            let mut r = self.racers.remove(0);
            r(&mut self.value);
            self.version += 1;
        }
        if version != self.version {
            return Err(StoreError::Conflict);
        }
        self.value = value.clone();
        self.version += 1;
        Ok(self.version)
    }
}

/// The endpoint's terminal side: a live label set, a log of every call, and calls that can fail.
#[derive(Default)]
struct Terms {
    live: Vec<(String, labels::Labels)>,
    calls: Vec<TerminalStep>,
    /// The next `live()` reads fail.
    live_fails: bool,
    /// Steps whose address is listed fail.
    fail_on: Vec<String>,
    /// keep=false and kill fail.
    fail_irreversible: bool,
}

impl TerminalOps for Terms {
    async fn live(&mut self) -> Result<Vec<(String, labels::Labels)>, StoreError> {
        if self.live_fails {
            return Err(StoreError::Unavailable("terminal.list".into()));
        }
        Ok(self.live.clone())
    }
    async fn step(&mut self, step: &TerminalStep) -> Result<(), StoreError> {
        self.calls.push(step.clone());
        if self.fail_on.iter().any(|a| a == step.address()) || (self.fail_irreversible && !matches!(step, TerminalStep::Label { .. })) {
            return Err(StoreError::Other("refused".into()));
        }
        Ok(())
    }
}

fn labels_of(calls: &[TerminalStep], address: &str) -> Vec<labels::Labels> {
    calls.iter().filter_map(|c| match c {
        TerminalStep::Label { address: a, labels } if a == address => Some(labels.clone()),
        _ => None,
    }).collect()
}

#[test]
fn a_conflict_re_applies_the_intent_to_the_fresh_document() {
    let mut s = Store { value: split_doc(), version: 7, racers: vec![Box::new(|v| v["spaces"][1]["name"] = json!("desktop renamed this"))], sets: 0 };
    let done = block_on(edits::edit_with_retries(&mut s, &mut edits::NoTerminalOps, &[edit(json!({"op": "space.rename", "space_id": SP1, "name": "web", "expect_name": "api"}))])).unwrap();
    assert_eq!((done.version, s.sets, done.applied.changed), (9, 2, true));
    assert_eq!(s.value["spaces"][0]["name"], "web");
    assert_eq!(s.value["spaces"][1]["name"], "desktop renamed this", "the other writer's change is kept");
}

#[test]
fn a_conflict_that_renamed_the_target_gives_name_changed() {
    let mut s = Store { value: split_doc(), version: 1, racers: vec![Box::new(|v| v["spaces"][0]["name"] = json!("theirs"))], sets: 0 };
    let e = block_on(edits::edit_with_retries(&mut s, &mut edits::NoTerminalOps, &[edit(json!({"op": "space.rename", "space_id": SP1, "name": "mine", "expect_name": "api"}))])).unwrap_err();
    assert_eq!(e.code(), "name_changed");
    assert_eq!((e.failing_edit(), e.current_version()), (Some(0), Some(2)), "the version the endpoint read last");
    assert_eq!(s.value["spaces"][0]["name"], "theirs");
}

#[test]
fn a_removal_raced_by_the_same_removal_is_a_noop_and_labels_naming_the_gone_space_stay_cleared() {
    let mut s = Store { value: split_doc(), version: 1, racers: vec![Box::new(|v| { v["spaces"].as_array_mut().unwrap().remove(1); })], sets: 0 };
    let mut t = Terms { live: vec![("t1b".into(), labels::place(SP2, TB3))], ..Default::default() };
    let done = block_on(edits::edit_with_retries(&mut s, &mut t, &[edit(json!({"op": "space.remove", "space_id": SP2, "terminals": "detach"}))])).unwrap();
    assert_eq!((done.version, done.applied.changed, s.sets), (2, false, 1), "the second read finds it gone: nothing written");
    // Labels were cleared before the (conflicting) write. The racer removed SP2 and TB3 itself:
    // putting (SP2, TB3) back would make the desktop re-create them, so t1b stays unplaced.
    assert_eq!(labels_of(&t.calls, "t1b"), vec![labels::park()]);
    assert!(t.calls.iter().all(|c| matches!(c, TerminalStep::Label { .. })), "no keep=false or kill without a write: {:?}", t.calls);
}

#[test]
fn nothing_irreversible_runs_when_the_batch_fails_after_a_conflict() {
    // The review's case: [pane.close p2 detach, space.rename S1 expect 'api'] while the desktop
    // renames S1: the re-applied batch fails with name_changed.
    let mut s = Store { value: split_doc(), version: 1, racers: vec![Box::new(|v| v["spaces"][0]["name"] = json!("desktop"))], sets: 0 };
    let mut t = Terms { live: vec![("t2".into(), labels::place(SP1, TB1))], ..Default::default() };
    let batch = [edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "end"})), edit(json!({"op": "space.rename", "space_id": SP1, "name": "x", "expect_name": "api"}))];
    let e = block_on(edits::edit_with_retries(&mut s, &mut t, &batch)).unwrap_err();
    assert_eq!((e.code(), e.failing_edit(), e.current_version()), ("name_changed", Some(1), Some(2)));
    assert!(!t.calls.iter().any(|c| matches!(c, TerminalStep::Kill { .. } | TerminalStep::Unkeep { .. })), "t2 was never killed: {:?}", t.calls);
    assert_eq!(labels_of(&t.calls, "t2"), vec![labels::park(), labels::place(SP1, TB1)], "t2 is still in its pane, labelled as such");
    assert_eq!(s.value["spaces"][0]["tabs"][0]["root"]["children"][1]["children"][0]["content"]["terminal"], "t2");
}

#[test]
fn conflict_exhaustion_and_failing_calls_restore_labels() {
    let batch = [edit(json!({"op": "tab.remove", "tab_id": TB2, "terminals": "detach"})), edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P1, "terminals": "detach"}))];
    let mut s = Store { value: split_doc(), version: 1, racers: (0..3).map(|i| Box::new(move |v: &mut Value| v["spaces"][1]["name"] = json!(format!("r{i}"))) as Racer).collect(), sets: 0 };
    let mut t = Terms::default();
    let e = block_on(edits::edit_with_retries(&mut s, &mut t, &batch)).unwrap_err();
    assert_eq!((e.clone(), e.current_version()), (EditFailure::ConflictExhausted { current_version: 4 }, Some(4)));
    assert_eq!(labels_of(&t.calls, "t1").last(), Some(&labels::place(SP1, TB1)), "restored against the freshest document");
    assert!(!t.calls.iter().any(|c| matches!(c, TerminalStep::Unkeep { .. })));
    // A before-step that fails: earlier label changes are put back, nothing is written.
    let mut s = Store { value: split_doc(), version: 1, racers: vec![], sets: 0 };
    let mut t = Terms { fail_on: vec!["t3".into()], ..Default::default() };
    let batch = [edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "detach"})), edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P3, "terminals": "detach"}))];
    assert!(block_on(edits::edit_with_retries(&mut s, &mut t, &batch)).is_err());
    assert_eq!(s.sets, 0);
    assert_eq!(labels_of(&t.calls, "t2"), vec![labels::park(), labels::place(SP1, TB1)]);
    // The live read fails: nothing at all happened.
    let mut t = Terms { live_fails: true, ..Default::default() };
    assert_eq!(block_on(edits::edit_with_retries(&mut s, &mut t, &batch)).unwrap_err().code(), "core_unavailable");
    assert!(t.calls.is_empty() && s.sets == 0);
}

#[test]
fn a_successful_removal_runs_keep_false_and_kill_after_the_write_and_relabels_moved_terminals() {
    let mut s = Store { value: split_doc(), version: 1, racers: vec![], sets: 0 };
    let mut t = Terms { live: vec![("t9".into(), labels::place(SP2, TB3))], ..Default::default() };
    let batch = [
        edit(json!({"op": "tab.move", "tab_id": TB3, "space_id": SP1, "index": 0})), // empties and removes SP2
        edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "end"})),
    ];
    let done = block_on(edits::edit_with_retries(&mut s, &mut t, &batch)).unwrap();
    assert_eq!((done.version, s.sets, done.after_failed.len()), (2, 1, 0));
    let kill_at = t.calls.iter().position(|c| *c == TerminalStep::Kill { address: "t2".into() }).unwrap();
    assert_eq!(t.calls[..kill_at].iter().filter(|c| matches!(c, TerminalStep::Label { .. })).count(), 2, "t2 cleared and t9 relabelled before the write");
    assert_eq!(labels_of(&t.calls, "t9"), vec![labels::place(SP1, TB3)], "adoption puts t9 into TB3 where it now is");
    assert_eq!(labels_of(&t.calls, "t1b"), vec![labels::place(SP1, TB3)], "moved and placed: relabelled after the write");
    // An after-step that fails is reported; the layout stands.
    let close_p2 = [edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "detach"}))];
    let mut s = Store { value: split_doc(), version: 1, racers: vec![], sets: 0 };
    let mut t = Terms { fail_irreversible: true, ..Default::default() };
    let done = block_on(edits::edit_with_retries(&mut s, &mut t, &close_p2)).unwrap();
    assert_eq!((s.sets, done.after_failed), (1, vec![(TerminalStep::Unkeep { address: "t2".into() }, StoreError::Other("refused".into()))]));
    // A before-step that fails: no write.
    let mut s = Store { value: split_doc(), version: 1, racers: vec![], sets: 0 };
    let mut t = Terms { fail_on: vec!["t2".into()], ..Default::default() };
    assert!(block_on(edits::edit_with_retries(&mut s, &mut t, &close_p2)).is_err());
    assert_eq!(s.sets, 0);
}

#[test]
fn labels_cleared_by_an_earlier_attempt_are_restored_when_the_retry_no_longer_needs_them() {
    // Attempt 1 would close P2; the desktop moved t2 into another pane meanwhile (P2 now shows t9),
    // so attempt 2 parks t9 and t2 gets its labels back.
    let mut s = Store { value: split_doc(), version: 1, racers: vec![Box::new(|v| {
        v["spaces"][0]["tabs"][0]["root"]["children"][1]["children"][0]["content"]["terminal"] = json!("t9");
        v["spaces"][1]["tabs"][0]["root"]["children"][0]["content"]["terminal"] = json!("t2");
    })], sets: 0 };
    let mut t = Terms::default();
    let done = block_on(edits::edit_with_retries(&mut s, &mut t, &[edit(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P2, "terminals": "detach"}))])).unwrap();
    assert_eq!((done.version, s.sets), (3, 2));
    assert_eq!(labels_of(&t.calls, "t2"), vec![labels::park(), labels::place(SP2, TB3)]);
    assert!(t.calls.contains(&TerminalStep::Unkeep { address: "t9".into() }) && !t.calls.contains(&TerminalStep::Unkeep { address: "t2".into() }));
}

#[test]
fn three_conflicts_exhaust_and_nothing_is_written() {
    let mut s = Store { value: split_doc(), version: 1, racers: (0..3).map(|i| Box::new(move |v: &mut Value| v["spaces"][1]["name"] = json!(format!("r{i}"))) as Racer).collect(), sets: 0 };
    let e = block_on(edits::edit_with_retries(&mut s, &mut edits::NoTerminalOps, &[edit(json!({"op": "space.rename", "space_id": SP1, "name": "x"}))])).unwrap_err();
    assert_eq!(e, EditFailure::ConflictExhausted { current_version: 4 });
    assert_eq!((s.sets, s.version), (3, 4));
    assert_eq!(s.value["spaces"][0]["name"], "api");
}

#[test]
fn placement_retries_and_a_lost_reply_resolves_to_noop() {
    let place = Place::NewTab { space_id: SP2.into(), tab_id: new_id("tb", "aa"), tab_name: "".into(), pane_id: new_id("p", "bb") };
    let mut s = Store { value: split_doc(), version: 1, racers: vec![Box::new(|v| v["spaces"][1]["folder"] = json!("/moved"))], sets: 0 };
    let (_, o) = block_on(edits::place_with_retries(&mut s, &place, "t20")).unwrap();
    assert_eq!(o, Outcome::Applied);
    assert_eq!(tab_ids(&s.value, SP2), [TB3.to_owned(), new_id("tb", "aa")]);
    assert_eq!(s.value["spaces"][1]["folder"], "/moved");
    let (_, again) = block_on(edits::place_with_retries(&mut s, &place, "t20")).unwrap();
    assert_eq!(again, Outcome::Noop);
}
