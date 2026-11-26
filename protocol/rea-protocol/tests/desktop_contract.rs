//! The contract with the desktop's own serde shapes. This test compiles the desktop's real
//! src/layout.rs (Node, Content, split, remove) and a copy of the three mirror.rs document
//! structs, then checks that
//! - every fixtures/herdr-app/*.json decodes as the desktop's Document and re-encodes with its
//!   unknown space and tab fields intact;
//! - the desktop-made documents equal the committed fixtures (REA_PROTOCOL_BLESS=1 rewrites them);
//! - this crate's templates, placements and pane removal produce exactly what the desktop's own
//!   model operations produce;
//! - anything `herdr_app::validate` accepts, the desktop decodes.

#[allow(dead_code, unused_imports, clippy::all)]
#[path = "../../../src/layout.rs"]
mod layout;

use layout::{Axis, Content, Kind, Node};
use rea_protocol::edits::{self, Direction, Outcome, Place, WorkspaceEdit};
use rea_protocol::herdr_app;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

// ---- src/mirror.rs, copied field for field (keep in step with it) ----------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub spaces: Vec<SharedSpace>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedSpace {
    id: String,
    name: String,
    folder: String,
    tabs: Vec<SharedTab>,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SharedTab {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default = "empty_root")]
    root: Node,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

fn empty_root() -> Node {
    Node::container("", Axis::Row, vec![])
}

// ---- the desktop's model operations, as model.rs performs them ----------------------------------

/// model.rs `pane()`.
fn pane(id: &str, address: &str) -> Node {
    Node::block(id, Content::Terminal { terminal: address.to_owned() })
}

/// model.rs `Tab::with_pane`: the root is a row with the tab's id.
fn tab(id: &str, name: &str, p: Node) -> SharedTab {
    SharedTab { id: id.into(), name: name.into(), root: Node::container(id, Axis::Row, vec![p]), rest: Default::default() }
}

fn space(id: &str, name: &str, folder: &str, tabs: Vec<SharedTab>) -> SharedSpace {
    SharedSpace { id: id.into(), name: name.into(), folder: folder.into(), tabs, rest: Default::default() }
}

/// What `doc.set` carries: the desktop's json!/to_value of its Document.
fn desktop_value(d: &Document) -> Value {
    serde_json::to_value(d).unwrap()
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/herdr-app").join(name)
}

fn check_fixture(name: &str, made: &Value) {
    let path = fixture_path(name);
    if std::env::var_os("REA_PROTOCOL_BLESS").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(made).unwrap() + "\n").unwrap();
    }
    let committed: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(&committed, made, "{name} differs from what the desktop writes");
}

const SP1: &str = "sp1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a";
const SP2: &str = "sp2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";
const TB1: &str = "tb3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c";
const TB2: &str = "tb4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d";
const TB3: &str = "tb5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e";
const P1: &str = "p6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f";
const P2: &str = "p70707070707070707070707070707070";
const P3: &str = "p81818181818181818181818181818181";
const P4: &str = "p92929292929292929292929292929292";
const P5: &str = "pb4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4";
const S1: &str = "sa3a3a3a3a3a3a3a3a3a3a3a3a3a3a3a3";

fn desktop_basic() -> Document {
    Document { spaces: vec![space(SP1, "api", "/home/user/src/api", vec![tab(TB1, "", pane(P1, "t1"))])] }
}

/// Space 1: a tab split right (t2 beside t1), then that pane split down (t3), plus a mod tab;
/// space 2: one terminal. Exactly the Node::split calls model.rs makes.
fn desktop_split() -> Document {
    let mut t1 = tab(TB1, "server", pane(P1, "t1"));
    assert!(t1.root.split(P1, Axis::Row, pane(P2, "t2"), "s-unused".into()));
    assert!(t1.root.split(P2, Axis::Column, pane(P3, "t3"), S1.into()));
    let notes = SharedTab {
        id: TB2.into(),
        name: "notes".into(),
        root: Node::container(TB2, Axis::Row, vec![Node::block(P4, Content::Mod { name: "viewer".into(), props: json!({"path": "README.md"}) })]),
        rest: Default::default(),
    };
    Document { spaces: vec![space(SP1, "api", "/home/user/src/api", vec![t1, notes]), space(SP2, "", "/home/user", vec![tab(TB3, "", pane(P5, "t1b"))])] }
}

#[test]
fn committed_fixtures_are_what_the_desktop_writes() {
    check_fixture("desktop-basic.json", &desktop_value(&desktop_basic()));
    check_fixture("desktop-split.json", &desktop_value(&desktop_split()));
}

#[test]
fn every_fixture_decodes_as_the_desktop_document_and_keeps_its_unknown_fields() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/herdr-app");
    let mut n = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        herdr_app::validate(&value).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let doc: Document = serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{}: the desktop cannot decode it: {e}", path.display()));
        let again = desktop_value(&doc);
        for (i, s) in value["spaces"].as_array().unwrap().iter().enumerate() {
            for (k, v) in s.as_object().unwrap() {
                if !["id", "name", "folder", "tabs"].contains(&k.as_str()) {
                    assert_eq!(&again["spaces"][i][k], v, "{}: space field {k}", path.display());
                }
            }
            for (j, t) in s["tabs"].as_array().unwrap().iter().enumerate() {
                for (k, v) in t.as_object().unwrap() {
                    if !["id", "name", "root"].contains(&k.as_str()) {
                        assert_eq!(&again["spaces"][i]["tabs"][j][k], v, "{}: tab field {k}", path.display());
                    }
                }
            }
        }
        n += 1;
    }
    assert!(n >= 5);
}

#[test]
fn templates_and_placements_match_the_desktop_model() {
    // new space (window.rs new_space → Tab::new + add_space)
    let ids = |p: &str, b: &str| format!("{p}{}", b.repeat(16));
    let (sp, tb, p) = (ids("sp", "01"), ids("tb", "02"), ids("p", "03"));
    let mut doc = Value::Null;
    let place = Place::NewSpace { space_id: sp.clone(), name: "web".into(), folder: "/w".into(), tab_id: tb.clone(), tab_name: "".into(), pane_id: p.clone() };
    assert_eq!(edits::apply_place(&mut doc, &place, "t4").unwrap(), Outcome::Applied);
    let mut desk = Document { spaces: vec![space(&sp, "web", "/w", vec![tab(&tb, "", pane(&p, "t4"))])] };
    assert_eq!(doc, desktop_value(&desk));
    // new tab (add_tab_unselected: at the end)
    let (tb2, p2) = (ids("tb", "04"), ids("p", "05"));
    edits::apply_place(&mut doc, &Place::NewTab { space_id: sp.clone(), tab_id: tb2.clone(), tab_name: "logs".into(), pane_id: p2.clone() }, "t5").unwrap();
    desk.spaces[0].tabs.push(tab(&tb2, "logs", pane(&p2, "t5")));
    assert_eq!(doc, desktop_value(&desk));
    // splits: right reuses the row and halves weights; down wraps in a column container
    let (p3, s3, p4, s4, p5, s5) = (ids("p", "06"), ids("s", "07"), ids("p", "08"), ids("s", "09"), ids("p", "0a"), ids("s", "0b"));
    for (target, dir, new, cont, addr) in [(&p, Direction::Right, &p3, &s3, "t6"), (&p3, Direction::Down, &p4, &s4, "t7"), (&p4, Direction::Down, &p5, &s5, "t8")] {
        edits::apply_place(&mut doc, &Place::Split { tab_id: tb.clone(), target_pane_id: target.clone(), direction: dir, pane_id: new.clone(), container_id: cont.clone() }, addr).unwrap();
        let axis = if dir == Direction::Right { Axis::Row } else { Axis::Column };
        assert!(desk.spaces[0].tabs[0].root.split(target, axis, pane(new, addr), cont.clone()));
        assert_eq!(doc, desktop_value(&desk), "after splitting {target}");
    }
    let made: Document = serde_json::from_value(doc.clone()).unwrap();
    assert_eq!(made, desk);
}

/// model.rs remove_pane: Node::remove, then the tab (and its space) close when no pane is left.
fn desktop_remove_pane(d: &mut Document, pane_id: &str) {
    for si in 0..d.spaces.len() {
        for ti in 0..d.spaces[si].tabs.len() {
            let t = &mut d.spaces[si].tabs[ti];
            if t.root.find(pane_id).is_some() {
                t.root.remove(pane_id);
                if t.root.panes().is_empty() {
                    d.spaces[si].tabs.remove(ti);
                    if d.spaces[si].tabs.is_empty() {
                        d.spaces.remove(si);
                    }
                }
                return;
            }
        }
    }
}

#[test]
fn pane_close_matches_the_desktop_remove_pane() {
    for order in [vec![P2, P3, P1], vec![P1, P3, P2], vec![P3, P1, P2], vec![P4], vec![P5]] {
        let mut desk = desktop_split();
        let mut doc = desktop_value(&desk);
        for id in &order {
            let tab_id = herdr_app::spaces(&doc).iter().flat_map(herdr_app::tabs).find(|t| herdr_app::find(&t["root"], id).is_some()).map(|t| t["id"].as_str().unwrap().to_owned()).unwrap();
            let e: WorkspaceEdit = serde_json::from_value(json!({"op": "pane.close", "tab_id": tab_id, "pane_id": id, "terminals": "detach"})).unwrap();
            edits::apply(&mut doc, &[e]).unwrap();
            desktop_remove_pane(&mut desk, id);
            assert_eq!(doc, desktop_value(&desk), "closing {order:?} at {id}");
        }
    }
}

#[test]
fn a_resized_layout_splits_with_the_desktop_f32_arithmetic() {
    // Weights the person dragged (not binary fractions) halve exactly as the desktop's f32 does.
    let mut t = tab(TB1, "", pane(P1, "t1"));
    t.root.split(P1, Axis::Row, pane(P2, "t2"), "x".into());
    if let Kind::Row { children } = &mut t.root.kind {
        children[0].size = Some(layout::Size::Weight { weight: 0.6123 });
        children[1].size = Some(layout::Size::Weight { weight: 0.3877 });
    }
    let mut desk = Document { spaces: vec![space(SP1, "", "", vec![t])] };
    let mut doc = desktop_value(&desk);
    edits::apply_place(&mut doc, &Place::Split { tab_id: TB1.into(), target_pane_id: P1.into(), direction: Direction::Right, pane_id: P3.into(), container_id: S1.into() }, "t3").unwrap();
    desk.spaces[0].tabs[0].root.split(P1, Axis::Row, pane(P3, "t3"), S1.into());
    assert_eq!(doc, desktop_value(&desk));
    let e: WorkspaceEdit = serde_json::from_value(json!({"op": "pane.close", "tab_id": TB1, "pane_id": P3, "terminals": "detach"})).unwrap();
    edits::apply(&mut doc, &[e]).unwrap();
    desktop_remove_pane(&mut desk, P3);
    assert_eq!(doc, desktop_value(&desk));
    let back: Document = serde_json::from_value(doc).unwrap();
    assert_eq!(back, desk, "the desktop reads back exactly its own f32 weights");
}

#[test]
fn whatever_validates_the_desktop_decodes() {
    // Mutations of a valid document: each either fails validation or decodes on the desktop.
    let base = desktop_value(&desktop_split());
    let pointers = ["/spaces/0/name", "/spaces/0/tabs/0/root/children/0/size", "/spaces/0/tabs/0/root/children/0/content", "/spaces/0/tabs/0/root/children/1/children", "/spaces/0/tabs/0/root/type", "/spaces/0/tabs/1/root/children/0/content/props", "/spaces/0/tabs/0/root/children/0/hidden", "/spaces/1/tabs/0/root", "/spaces/0/tabs"];
    let values = [json!(null), json!(true), json!(1.5), json!(-3), json!("x"), json!([]), json!({}), json!({"px": 10}), json!({"weight": "a"}), json!({"terminal": 5}), json!({"mod": "m", "props": null}), json!({"tab": "active", "pane": {"lone": true}}), json!({"agent": "focused", "x": 1}), json!([{"id": "z", "type": "block", "content": {"terminal": "t9"}}])];
    let (mut accepted, mut refused) = (0, 0);
    for ptr in pointers {
        for v in &values {
            let mut doc = base.clone();
            let Some(slot) = doc.pointer_mut(ptr) else { continue };
            *slot = v.clone();
            match herdr_app::validate(&doc) {
                Ok(_) => {
                    accepted += 1;
                    serde_json::from_value::<Document>(doc.clone()).unwrap_or_else(|e| panic!("{ptr} = {v}: validated but the desktop cannot decode: {e}"));
                }
                Err(_) => refused += 1,
            }
        }
    }
    assert!(accepted > 5 && refused > 20, "accepted {accepted}, refused {refused}");
    // And the malicious fixtures the desktop could still decode are refused anyway (read-only).
    let dup = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/malicious/herdr-app-duplicate-ids.json")).unwrap();
    assert!(serde_json::from_str::<Document>(&dup).is_ok() && herdr_app::validate_text(&dup).is_err());
}
