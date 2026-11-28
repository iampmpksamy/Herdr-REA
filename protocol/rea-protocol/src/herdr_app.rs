//! The `herdr-app` layout document: validation and node templates.
//!
//! The desktop owns the shape (src/mirror.rs `Document`/`SharedSpace`/`SharedTab` and
//! src/layout.rs `Node`). Endpoints never decode it into their own types: they validate the raw
//! value, edit it in place ([`crate::edits`]) and write it back, so fields they don't know survive.
//!
//! [`validate`] accepts a document only if (a) the desktop's serde types decode it, (b) every node
//! type and block content is one this build knows, (c) ids match `^[A-Za-z0-9_.:-]{1,80}$` and
//! are unique, and (d) it is within the size, depth (JSON nesting, 64) and node-count limits. Anything else makes
//! that machine's workspace read-only on the web; no endpoint ever rewrites it.
//!
//! The tree operations ([`split`], [`remove`]) are ports of layout.rs `Node::split` and
//! `Node::remove` (including the f32 weight arithmetic), so a layout edited here is the layout
//! the desktop itself would have produced.

use crate::{ids, limits};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashSet};

/// The layout node types this build knows (layout.rs `Kind`).
pub const NODE_TYPES: [&str; 4] = ["block", "row", "column", "stack"];

/// Why a document is not editable.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DocError {
    #[error("the document is {0} bytes; the limit is {limit}", limit = limits::DOC_MAX_BYTES)]
    TooLarge(usize),
    #[error("the document nests deeper than {limit} levels", limit = limits::HERDR_APP_MAX_DEPTH)]
    TooDeep,
    #[error("the document has more than {limit} nodes", limit = limits::HERDR_APP_MAX_NODES)]
    TooManyNodes,
    #[error("{path}: {msg}")]
    Shape { path: String, msg: String },
    #[error("{path}: unknown node type {kind:?}")]
    UnknownNodeType { path: String, kind: String },
    #[error("{path}: unknown block content")]
    UnknownContent { path: String },
    #[error("{path}: id {id:?} is outside ^[A-Za-z0-9_.:-]{{1,80}}$")]
    BadId { path: String, id: String },
    #[error("{path}: duplicate id {id:?}")]
    DuplicateId { path: String, id: String },
    #[error("{path}: terminal {address:?} is not a canonical address")]
    BadAddress { path: String, address: String },
}

impl DocError {
    /// A stable code for `read_only_reason`.
    pub fn code(&self) -> &'static str {
        match self {
            DocError::TooLarge(_) => "too_large",
            DocError::TooDeep => "too_deep",
            DocError::TooManyNodes => "too_many_nodes",
            DocError::Shape { .. } => "bad_shape",
            DocError::UnknownNodeType { .. } => "unknown_node_type",
            DocError::UnknownContent { .. } => "unknown_content",
            DocError::BadId { .. } => "bad_id",
            DocError::DuplicateId { .. } => "duplicate_id",
            DocError::BadAddress { .. } => "bad_address",
        }
    }
}

/// What a valid document holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocStats {
    /// Serialized size.
    pub bytes: usize,
    pub spaces: usize,
    pub tabs: usize,
    /// Layout nodes, floating blocks included.
    pub nodes: usize,
    pub max_node_depth: usize,
    /// Terminal addresses in panes and floating blocks, in document order.
    pub terminals: Vec<String>,
}

/// Whether arrays and objects nest deeper than `limit` (the outermost container is level 1;
/// scalars add nothing, as in serde_json's parse limit). Iterative.
pub fn json_depth_exceeds(v: &Value, limit: usize) -> bool {
    let mut stack = vec![(v, 1usize)];
    while let Some((v, d)) = stack.pop() {
        let inner: Box<dyn Iterator<Item = &Value>> = match v {
            Value::Array(a) => Box::new(a.iter()),
            Value::Object(o) => Box::new(o.values()),
            _ => continue,
        };
        if d > limit {
            return true;
        }
        stack.extend(inner.map(|x| (x, d + 1)));
    }
    false
}

/// The compact serialized size of a value, counted without building the text (no allocation
/// proportional to the value, so an oversized document costs no extra memory to measure).
pub fn serialized_len(v: &Value) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(buf.len());
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut c = Count(0);
    match serde_json::to_writer(&mut c, v) {
        Ok(()) => c.0,
        Err(_) => usize::MAX,
    }
}

/// Validates a document as read from the core (`doc.get` value; null means never written).
pub fn validate(doc: &Value) -> Result<DocStats, DocError> {
    if json_depth_exceeds(doc, limits::HERDR_APP_MAX_DEPTH) {
        return Err(DocError::TooDeep);
    }
    let bytes = serialized_len(doc);
    if bytes > limits::DOC_MAX_BYTES {
        return Err(DocError::TooLarge(bytes));
    }
    let mut v = Validator { stats: DocStats { bytes, ..Default::default() }, ..Default::default() };
    match doc {
        Value::Null => {}
        Value::Object(m) => {
            if let Some(spaces) = m.get("spaces") {
                let spaces = spaces.as_array().ok_or_else(|| shape("/spaces", "spaces is not an array"))?;
                for (i, s) in spaces.iter().enumerate() {
                    v.space(&format!("/spaces/{i}"), s)?;
                }
            }
        }
        _ => return Err(shape("", "the document is not an object")),
    }
    // A tab id names one tab's nodes only: the desktop's tab_of/space_of would resolve a node
    // that reuses another tab's id to that tab (PR-38).
    if let Some((path, id)) = v.rootless.iter().find(|(_, id)| v.nodes.contains(id)) {
        return Err(DocError::DuplicateId { path: format!("{path}/id"), id: id.clone() });
    }
    Ok(v.stats)
}

/// The desktop's empty root (mirror.rs `empty_root`, written back for a tab that had none):
/// `{"id":"","type":"row","children":[]}`.
pub fn is_empty_root(root: &Value) -> bool {
    node_id(root).is_empty() && node_type(root) == Some("row") && root.get("children").and_then(Value::as_array).is_some_and(Vec::is_empty)
}

/// Validates document text before parsing it (size first, then shape).
pub fn validate_text(text: &str) -> Result<(Value, DocStats), DocError> {
    if text.len() > limits::DOC_MAX_BYTES {
        return Err(DocError::TooLarge(text.len()));
    }
    let value: Value = serde_json::from_str(text).map_err(|e| {
        if e.to_string().contains("recursion limit") { DocError::TooDeep } else { shape("", &format!("not JSON: {e}")) }
    })?;
    let stats = validate(&value)?;
    Ok((value, stats))
}

fn shape(path: &str, msg: &str) -> DocError {
    DocError::Shape { path: path.to_owned(), msg: msg.to_owned() }
}

#[derive(Default)]
struct Validator {
    stats: DocStats,
    spaces: HashSet<String>,
    tabs: HashSet<String>,
    nodes: HashSet<String>,
    /// (path, id) of tabs whose root does not carry their id (no root, or the desktop's empty
    /// root): no node anywhere may use those ids either (PR-38).
    rootless: Vec<(String, String)>,
}

/// Field checks for the desktop's serde types. `Opt*` accept null (an `Option`), the others don't.
#[derive(Clone, Copy)]
enum Check {
    Str,
    OptStr,
    OptNum,
    Bool,
    OptBool,
    OptU16,
    OptSize,
    OptBackground,
    OptLine,
    OptPadding,
    OptFocus,
    OptTheme,
    OptColors,
    OptPair,
    StrVec,
    OptClonedFrom,
    OptDivider,
    OptTitlebar,
    OptHeader,
    OptPaneFrame,
    Num,
    Any,
}

/// layout.rs `Node` fields besides id, type, the kind's own fields and floating.
const NODE_FIELDS: &[(&str, Check)] = &[
    ("cloned_from", Check::OptClonedFrom),
    ("size", Check::OptSize),
    ("min", Check::OptNum),
    ("max", Check::OptNum),
    ("hidden", Check::Bool),
    ("title", Check::OptStr),
    ("background", Check::OptBackground),
    ("border", Check::OptLine),
    ("radius", Check::OptNum),
    ("shadow", Check::OptStr),
    ("padding", Check::OptPadding),
    ("focus", Check::OptFocus),
    // Look (flattened)
    ("theme", Check::OptTheme),
    ("colors", Check::OptColors),
    ("font", Check::OptStr),
    ("font_size", Check::OptNum),
    ("font_weight", Check::OptU16),
    ("font_weight_bold", Check::OptU16),
    ("terminal_line_height", Check::OptNum),
    ("terminal_cell_width", Check::OptNum),
    ("terminal_scroll_speed", Check::OptNum),
    ("ui_font", Check::OptStr),
    ("terminal_padding", Check::OptPair),
    ("terminal_opacity", Check::OptNum),
    ("gap", Check::OptNum),
    ("divider", Check::OptDivider),
    ("movable", Check::OptBool),
    ("closable", Check::OptBool),
    ("resizable", Check::OptBool),
    ("titlebar", Check::OptTitlebar),
    ("traffic_lights", Check::OptPair),
    ("preview", Check::OptStr),
    ("terminal_menu", Check::OptStr),
    ("link_handlers", Check::StrVec),
    ("toast", Check::OptStr),
    ("window_drag", Check::Bool),
    ("window_blur", Check::Bool),
];

fn check_fields(path: &str, m: &Map<String, Value>, fields: &[(&str, Check)]) -> Result<(), DocError> {
    for (key, check) in fields {
        if let Some(v) = m.get(*key) {
            check_value(&format!("{path}/{key}"), v, *check)?;
        }
    }
    Ok(())
}

fn check_value(path: &str, v: &Value, check: Check) -> Result<(), DocError> {
    let bad = |what: &str| Err(shape(path, &format!("expected {what}")));
    let opt = |v: &Value| v.is_null();
    match check {
        Check::Any => Ok(()),
        Check::Str => if v.is_string() { Ok(()) } else { bad("a string") },
        Check::OptStr => if opt(v) || v.is_string() { Ok(()) } else { bad("a string or null") },
        Check::Num => if v.is_number() { Ok(()) } else { bad("a number") },
        Check::OptNum => if opt(v) || v.is_number() { Ok(()) } else { bad("a number or null") },
        Check::Bool => if v.is_boolean() { Ok(()) } else { bad("true or false") },
        Check::OptBool => if opt(v) || v.is_boolean() { Ok(()) } else { bad("true, false or null") },
        Check::OptU16 => if opt(v) || v.as_u64().is_some_and(|n| n <= u16::MAX as u64) { Ok(()) } else { bad("an integer 0..65535") },
        Check::OptPair => {
            if opt(v) || v.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(Value::is_number)) { Ok(()) } else { bad("[number, number]") }
        }
        Check::StrVec => if v.as_array().is_some_and(|a| a.iter().all(Value::is_string)) { Ok(()) } else { bad("an array of strings") },
        Check::OptColors => {
            if opt(v) || v.as_object().is_some_and(|o| o.values().all(Value::is_string)) { Ok(()) } else { bad("an object of color strings") }
        }
        Check::OptTheme => {
            if opt(v) || v.is_string() || v.as_object().is_some_and(|o| o.get("light").is_some_and(Value::is_string) && o.get("dark").is_some_and(Value::is_string)) {
                Ok(())
            } else {
                bad("a theme name or {light, dark}")
            }
        }
        Check::OptTitlebar => if opt(v) || matches!(v.as_str(), Some("system" | "none")) { Ok(()) } else { bad("\"system\" or \"none\"") },
        Check::OptSize => {
            if opt(v) {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("{px} or {weight}") };
            // Untagged: Px first, then Weight.
            if o.get("px").is_some_and(Value::is_number) || o.get("weight").is_some_and(Value::is_number) { Ok(()) } else { bad("{px} or {weight}") }
        }
        Check::OptPadding => {
            if opt(v) || v.is_number() || v.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(Value::is_number)) { Ok(()) } else { bad("a number or [number, number]") }
        }
        Check::OptBackground => {
            if opt(v) || v.is_string() {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("a background") };
            let gradient = o.get("gradient").and_then(Value::as_array).is_some_and(|g| g.len() == 2 && g.iter().all(Value::is_string)) && o.get("angle").is_none_or(Value::is_number);
            let image = o.get("image").is_some_and(Value::is_string) && o.get("fit").is_none_or(|f| matches!(f.as_str(), Some("cover" | "contain")));
            if gradient || image { Ok(()) } else { bad("a color, {gradient, angle?} or {image, fit?}") }
        }
        Check::OptLine => {
            if opt(v) {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("{width?, color?}") };
            check_fields(path, o, &[("width", Check::Num), ("color", Check::Str)])
        }
        Check::OptDivider => {
            if opt(v) {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("a divider") };
            check_fields(path, o, &[("width", Check::Num), ("color", Check::Str), ("hover", Check::OptStr), ("active", Check::OptStr)])
        }
        Check::OptFocus => {
            if opt(v) {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("a focus look") };
            check_fields(path, o, &[("border", Check::OptLine), ("background", Check::OptStr)])
        }
        Check::OptClonedFrom => {
            if opt(v) {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("{name, version}") };
            if o.get("name").is_some_and(Value::is_string) && o.get("version").is_some_and(Value::is_string) { Ok(()) } else { bad("{name, version}") }
        }
        Check::OptHeader => {
            if opt(v) {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("a header") };
            let content_ok = match o.get("content") {
                Some(Value::String(_)) => true,
                Some(Value::Object(c)) => c.get("mod").is_some_and(Value::is_string),
                _ => false,
            };
            if !content_ok {
                return bad("a header with content \"tabs\" or {mod}");
            }
            check_fields(path, o, &[("reveal", Check::OptStr), ("height", Check::OptNum), ("position", Check::OptStr)])
        }
        Check::OptPaneFrame => {
            if opt(v) {
                return Ok(());
            }
            let Some(o) = v.as_object() else { return bad("a pane frame") };
            check_fields(
                path,
                o,
                &[
                    ("header", Check::OptHeader),
                    ("background", Check::OptBackground),
                    ("shadow", Check::OptStr),
                    ("border", Check::OptLine),
                    ("focus", Check::OptLine),
                    ("veil", Check::OptNum),
                    ("radius", Check::OptNum),
                    ("gap", Check::OptNum),
                    ("lone", Check::Bool),
                ],
            )
        }
    }
}

impl Validator {
    fn space(&mut self, path: &str, s: &Value) -> Result<(), DocError> {
        let m = s.as_object().ok_or_else(|| shape(path, "a space is not an object"))?;
        check_fields(path, m, &[("id", Check::Str), ("name", Check::Str), ("folder", Check::Str)])?;
        let id = m.get("id").and_then(Value::as_str).unwrap_or("");
        if !ids::is_doc_id(id) {
            return Err(DocError::BadId { path: format!("{path}/id"), id: id.to_owned() });
        }
        if !self.spaces.insert(id.to_owned()) {
            return Err(DocError::DuplicateId { path: format!("{path}/id"), id: id.to_owned() });
        }
        self.stats.spaces += 1;
        if let Some(tabs) = m.get("tabs") {
            let tabs = tabs.as_array().ok_or_else(|| shape(&format!("{path}/tabs"), "tabs is not an array"))?;
            for (i, t) in tabs.iter().enumerate() {
                self.tab(&format!("{path}/tabs/{i}"), t)?;
            }
        }
        Ok(())
    }

    fn tab(&mut self, path: &str, t: &Value) -> Result<(), DocError> {
        let m = t.as_object().ok_or_else(|| shape(path, "a tab is not an object"))?;
        check_fields(path, m, &[("id", Check::Str), ("name", Check::Str)])?;
        let id = m.get("id").and_then(Value::as_str).unwrap_or("");
        if !ids::is_doc_id(id) {
            return Err(DocError::BadId { path: format!("{path}/id"), id: id.to_owned() });
        }
        if !self.tabs.insert(id.to_owned()) {
            return Err(DocError::DuplicateId { path: format!("{path}/id"), id: id.to_owned() });
        }
        self.stats.tabs += 1;
        let root_path = format!("{path}/root");
        match m.get("root") {
            // The desktop reads a tab without a root as an empty tab (mirror.rs `empty_root`) and
            // writes it back as `{"id":"","type":"row","children":[]}`: both are an empty tab here,
            // so its own normalisation never makes a machine read-only (PR-38).
            None => {
                self.rootless.push((path.to_owned(), id.to_owned()));
                Ok(())
            }
            Some(r) if is_empty_root(r) => {
                self.count()?;
                let o = r.as_object().expect("an object");
                check_fields(&root_path, o, NODE_FIELDS)?;
                // Its floating blocks are checked like any node's: unknown content or a reused
                // id makes the machine read-only here too (review S8, TM-17).
                self.floats(&root_path, o)?;
                self.rootless.push((path.to_owned(), id.to_owned()));
                Ok(())
            }
            Some(r) => {
                // Contract data_model: a tab's root is a `row` container that carries the tab's
                // id (model.rs Tab::with_pane); the desktop never makes another shape. An unknown
                // type is left to `node` (unknown_node_type).
                if let Some(k) = node_type(r)
                    && k != "row"
                    && NODE_TYPES.contains(&k)
                {
                    return Err(shape(&root_path, "a tab's root is a row"));
                }
                self.node(&root_path, r)?;
                if node_id(r) != id {
                    return Err(shape(&format!("{root_path}/id"), "a tab's root carries the tab's id"));
                }
                Ok(())
            }
        }
    }

    fn count(&mut self) -> Result<(), DocError> {
        self.stats.nodes += 1;
        if self.stats.nodes > limits::HERDR_APP_MAX_NODES { Err(DocError::TooManyNodes) } else { Ok(()) }
    }

    /// Node ids are unique across the document. A tab's root carries the tab's own id
    /// (model.rs Tab::with_pane), so no other node can use a tab's id either (a tab without a
    /// root is checked at the end of [`validate`]).
    fn unique_node(&mut self, path: &str, id: &str) -> Result<(), DocError> {
        if !ids::is_doc_id(id) {
            return Err(DocError::BadId { path: format!("{path}/id"), id: id.to_owned() });
        }
        if !self.nodes.insert(id.to_owned()) {
            return Err(DocError::DuplicateId { path: format!("{path}/id"), id: id.to_owned() });
        }
        Ok(())
    }

    /// Recursion is bounded: the JSON depth check ran first, so nodes nest at most ~30 levels.
    fn node(&mut self, path: &str, n: &Value) -> Result<(), DocError> {
        self.count()?;
        let depth = path.matches("/children/").count() + 1;
        self.stats.max_node_depth = self.stats.max_node_depth.max(depth);
        let m = n.as_object().ok_or_else(|| shape(path, "a node is not an object"))?;
        let kind = match m.get("type") {
            Some(Value::String(k)) => k.as_str(),
            Some(_) => return Err(shape(&format!("{path}/type"), "type is not a string")),
            None => return Err(shape(path, "a node has no type")),
        };
        if !NODE_TYPES.contains(&kind) {
            return Err(DocError::UnknownNodeType { path: path.to_owned(), kind: kind.to_owned() });
        }
        check_fields(path, m, &[("id", Check::Str)])?;
        let id = m.get("id").and_then(Value::as_str).unwrap_or("");
        self.unique_node(path, id)?;
        check_fields(path, m, NODE_FIELDS)?;
        match kind {
            "block" => {
                let c = m.get("content").ok_or_else(|| shape(path, "a block has no content"))?;
                self.content(&format!("{path}/content"), c)?;
            }
            _ => {
                let children = m.get("children").and_then(Value::as_array).ok_or_else(|| shape(path, "a container has no children array"))?;
                if kind == "stack" {
                    check_fields(path, m, &[("active", Check::OptStr), ("header", Check::OptHeader)])?;
                }
                for (i, c) in children.iter().enumerate() {
                    self.node(&format!("{path}/children/{i}"), c)?;
                }
            }
        }
        self.floats(path, m)
    }

    /// A node's `floating` blocks.
    fn floats(&mut self, path: &str, m: &serde_json::Map<String, Value>) -> Result<(), DocError> {
        if let Some(f) = m.get("floating") {
            let floats = f.as_array().ok_or_else(|| shape(&format!("{path}/floating"), "floating is not an array"))?;
            for (i, fl) in floats.iter().enumerate() {
                self.float(&format!("{path}/floating/{i}"), fl)?;
            }
        }
        Ok(())
    }

    fn float(&mut self, path: &str, f: &Value) -> Result<(), DocError> {
        self.count()?;
        let m = f.as_object().ok_or_else(|| shape(path, "a floating block is not an object"))?;
        let id = m.get("id").and_then(Value::as_str).ok_or_else(|| shape(path, "a floating block has no id"))?;
        self.unique_node(path, id)?;
        let c = m.get("content").ok_or_else(|| shape(path, "a floating block has no content"))?;
        self.content(&format!("{path}/content"), c)?;
        if let Some(e) = m.get("edge")
            && !matches!(e.as_str(), Some("top" | "right" | "bottom" | "left"))
        {
            return Err(shape(&format!("{path}/edge"), "expected top, right, bottom or left"));
        }
        if let Some(a) = m.get("align")
            && !matches!(a.as_str(), Some("start" | "center" | "end"))
        {
            return Err(shape(&format!("{path}/align"), "expected start, center or end"));
        }
        check_fields(path, m, &[("peek", Check::OptNum), ("hidden", Check::Bool)])
    }

    /// layout.rs `Content` (untagged). Only the exact known key sets are accepted, so content a
    /// newer build added never slips through as a look-alike.
    fn content(&mut self, path: &str, c: &Value) -> Result<(), DocError> {
        let m = c.as_object().ok_or_else(|| DocError::UnknownContent { path: path.to_owned() })?;
        let only = |allowed: &[&str]| m.keys().all(|k| allowed.contains(&k.as_str()));
        let unknown = || DocError::UnknownContent { path: path.to_owned() };
        if let Some(t) = m.get("terminal") {
            if !only(&["terminal"]) {
                return Err(unknown());
            }
            let addr = t.as_str().ok_or_else(|| shape(&format!("{path}/terminal"), "expected a string"))?;
            if !ids::is_terminal_address(addr) {
                return Err(DocError::BadAddress { path: format!("{path}/terminal"), address: addr.to_owned() });
            }
            self.stats.terminals.push(addr.to_owned());
            Ok(())
        } else if m.contains_key("mod") {
            if !only(&["mod", "props"]) {
                return Err(unknown());
            }
            check_fields(path, m, &[("mod", Check::Str), ("props", Check::Any)])
        } else if m.contains_key("tab") || m.contains_key("context") {
            if !only(&["tab", "context", "pane"]) || (m.contains_key("tab") && m.contains_key("context")) {
                return Err(unknown());
            }
            check_fields(path, m, &[("tab", Check::Str), ("context", Check::Str), ("pane", Check::OptPaneFrame)])
        } else if m.contains_key("agent") {
            if !only(&["agent"]) {
                return Err(unknown());
            }
            check_fields(path, m, &[("agent", Check::Str)])
        } else {
            Err(unknown())
        }
    }
}

// ---- templates (what the desktop writes) ------------------------------------------------------

/// A terminal pane: model.rs `pane()` → `{"id","type":"block","content":{"terminal"}}`.
pub fn pane_template(pane_id: &str, address: &str) -> Value {
    json!({"id": pane_id, "type": "block", "content": {"terminal": address}})
}

/// A tab with one pane: model.rs `Tab::with_pane` → its root is a `row` whose id is the tab's.
pub fn tab_template(tab_id: &str, name: &str, pane: Value) -> Value {
    json!({"id": tab_id, "name": name, "root": {"id": tab_id, "type": "row", "children": [pane]}})
}

/// A space with one tab: mirror.rs `SharedSpace` field order (id, name, folder, tabs).
pub fn space_template(space_id: &str, name: &str, folder: &str, tab: Value) -> Value {
    json!({"id": space_id, "name": name, "folder": folder, "tabs": [tab]})
}

/// Split direction: right is a row, down is a column (window.rs split).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
}

impl Axis {
    pub fn type_name(self) -> &'static str {
        match self {
            Axis::Row => "row",
            Axis::Column => "column",
        }
    }
}

// ---- reading -----------------------------------------------------------------------------------

pub fn node_type(n: &Value) -> Option<&str> {
    n.get("type").and_then(Value::as_str)
}

pub fn node_id(n: &Value) -> &str {
    n.get("id").and_then(Value::as_str).unwrap_or("")
}

fn axis_of(n: &Value) -> Option<Axis> {
    match node_type(n) {
        Some("row") => Some(Axis::Row),
        Some("column") => Some(Axis::Column),
        _ => None,
    }
}

fn is_rowcol(n: &Value) -> bool {
    axis_of(n).is_some()
}

/// Children of a row, column or stack (empty for a block).
pub fn children(n: &Value) -> &[Value] {
    match node_type(n) {
        Some("row" | "column" | "stack") => n.get("children").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]),
        _ => &[],
    }
}

pub fn children_mut(n: &mut Value) -> Option<&mut Vec<Value>> {
    match node_type(n) {
        Some("row" | "column" | "stack") => n.get_mut("children").and_then(Value::as_array_mut),
        _ => None,
    }
}

/// The terminal a block shows.
pub fn terminal_of(n: &Value) -> Option<&str> {
    if node_type(n) != Some("block") {
        return None;
    }
    n.get("content")?.get("terminal")?.as_str()
}

/// A pane: a block showing a terminal or a mod (layout.rs `is_pane`).
pub fn is_pane(n: &Value) -> bool {
    node_type(n) == Some("block") && n.get("content").and_then(Value::as_object).is_some_and(|c| c.contains_key("terminal") || c.contains_key("mod"))
}

/// Terminal blocks under `n` in tree order, floating blocks not included: what the desktop
/// counts as placed (layout.rs `Node::terminals`, model.rs `pane_of`). A terminal shown only in a
/// floating block is unplaced to the desktop, which adopts it from its labels (PR-35).
pub fn tree_terminals(n: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![n];
    while let Some(v) = stack.pop() {
        if let Some(t) = terminal_of(v) {
            out.push(t.to_owned());
        }
        stack.extend(children(v).iter().rev());
    }
    out
}

/// Terminal addresses anywhere inside the fields of `obj` this build does not know (any key not
/// in `known`): `{"terminal":"tN"}`-shaped content of a newer build (a tab-level `floating`,
/// say). They leave the document with their tab or space, so removals count them (PR-36).
pub fn unknown_field_terminals(obj: &Value, known: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let Some(m) = obj.as_object() else { return out };
    let mut stack: Vec<&Value> = m.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(_, v)| v).collect();
    stack.reverse();
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(o) => {
                if let Some(t) = o.get("terminal").and_then(Value::as_str).filter(|t| ids::is_terminal_address(t)) {
                    out.push(t.to_owned());
                }
                stack.extend(o.values().rev());
            }
            Value::Array(a) => stack.extend(a.iter().rev()),
            _ => {}
        }
    }
    out
}

/// Every terminal under `n`: blocks in tree order, then floating blocks, depth first. This is
/// what leaves the document with `n`; [`tree_terminals`] is what the desktop counts as placed.
pub fn terminals_in(n: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![n];
    while let Some(v) = stack.pop() {
        if let Some(t) = terminal_of(v) {
            out.push(t.to_owned());
        }
        for f in v.get("floating").and_then(Value::as_array).into_iter().flatten() {
            if let Some(t) = f.get("content").and_then(|c| c.get("terminal")).and_then(Value::as_str) {
                out.push(t.to_owned());
            }
        }
        stack.extend(children(v).iter().rev());
    }
    out
}

/// Pane blocks under `n` in tree order (layout.rs `panes`).
pub fn panes(n: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    let mut stack = vec![n];
    while let Some(v) = stack.pop() {
        if is_pane(v) {
            out.push(v);
        }
        stack.extend(children(v).iter().rev());
    }
    out
}

/// layout.rs `find`: self or a descendant by id (floating blocks are not searched).
pub fn find<'a>(n: &'a Value, id: &str) -> Option<&'a Value> {
    if node_id(n) == id {
        return Some(n);
    }
    children(n).iter().find_map(|c| find(c, id))
}

fn find_mut<'a>(n: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if node_id(n) == id {
        return Some(n);
    }
    children_mut(n)?.iter_mut().find_map(|c| find_mut(c, id))
}

fn path_to(n: &Value, id: &str) -> Option<Vec<String>> {
    if node_id(n) == id {
        return Some(vec![id.to_owned()]);
    }
    children(n).iter().find_map(|c| path_to(c, id)).map(|mut p| {
        p.insert(0, node_id(n).to_owned());
        p
    })
}

/// Whether `id` names a floating block anywhere under `n`.
pub fn has_float(n: &Value, id: &str) -> bool {
    n.get("floating").and_then(Value::as_array).is_some_and(|f| f.iter().any(|x| node_id(x) == id)) || children(n).iter().any(|c| has_float(c, id))
}

/// Whether `id` is used by any node or floating block under `n`.
pub fn uses_id(n: &Value, id: &str) -> bool {
    find(n, id).is_some() || has_float(n, id)
}

/// The spaces of a document (none when null or absent).
pub fn spaces(doc: &Value) -> &[Value] {
    doc.get("spaces").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// The spaces array, created (`{"spaces":[]}`) when the document is null or has none.
/// The only top-level key an endpoint ever adds is the document's own `spaces`.
pub fn spaces_mut(doc: &mut Value) -> &mut Vec<Value> {
    if !doc.is_object() {
        *doc = json!({"spaces": []});
    }
    let m = doc.as_object_mut().expect("object");
    if !m.get("spaces").is_some_and(Value::is_array) {
        m.insert("spaces".into(), json!([]));
    }
    m.get_mut("spaces").and_then(Value::as_array_mut).expect("spaces array")
}

pub fn tabs(space: &Value) -> &[Value] {
    space.get("tabs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

pub fn space_index(doc: &Value, space_id: &str) -> Option<usize> {
    spaces(doc).iter().position(|s| node_id(s) == space_id)
}

/// (space index, tab index) of a tab.
pub fn tab_index(doc: &Value, tab_id: &str) -> Option<(usize, usize)> {
    spaces(doc).iter().enumerate().find_map(|(si, s)| tabs(s).iter().position(|t| node_id(t) == tab_id).map(|ti| (si, ti)))
}

/// Where a terminal is placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub space_id: String,
    pub tab_id: String,
    pub pane_id: String,
}

/// The pane showing `address`, if any. Tree blocks only, as the desktop's `pane_of` (PR-35): a
/// terminal shown only in a floating block is not placed.
pub fn locate_terminal(doc: &Value, address: &str) -> Option<Location> {
    for s in spaces(doc) {
        for t in tabs(s) {
            let Some(root) = t.get("root") else { continue };
            let mut stack = vec![root];
            while let Some(n) = stack.pop() {
                if terminal_of(n) == Some(address) {
                    return Some(Location { space_id: node_id(s).into(), tab_id: node_id(t).into(), pane_id: node_id(n).into() });
                }
                stack.extend(children(n).iter().rev());
            }
        }
    }
    None
}

/// Every terminal placed in a pane of the document (the auto-control rule's "in a pane", and
/// what the desktop never adopts): tree blocks only (PR-35).
pub fn placed_terminals(doc: &Value) -> BTreeSet<String> {
    spaces(doc).iter().flat_map(tabs).filter_map(|t| t.get("root")).flat_map(tree_terminals).collect()
}

pub fn is_placed(doc: &Value, address: &str) -> bool {
    locate_terminal(doc, address).is_some()
}

// ---- layout.rs tree operations on raw values ----------------------------------------------------

/// The key order of layout.rs `Node` up to `size`, so a size written here lands where the
/// desktop's serializer puts it.
const BEFORE_SIZE: [&str; 7] = ["id", "cloned_from", "type", "content", "children", "active", "header"];

/// A size `{"weight": w}` as the desktop's `to_value` writes an f32 (`f as f64`).
fn weight_value(w: f32) -> Value {
    json!({"weight": f64::from(w)})
}

/// layout.rs `remove_inner` weight rule: None counts 1.0, px has no share.
fn weight_share(size: Option<&Value>) -> Option<f32> {
    match size {
        None | Some(Value::Null) => Some(1.0),
        Some(s) if s.get("px").is_some_and(Value::is_number) => None,
        Some(s) => s.get("weight").and_then(Value::as_f64).map(|w| w as f32),
    }
}

/// Sets (or clears) a node's size, keeping the desktop's key order.
fn set_size(node: &mut Value, size: Option<Value>) {
    let Some(m) = node.as_object_mut() else { return };
    match size {
        None | Some(Value::Null) => {
            m.shift_remove("size");
        }
        Some(s) => {
            if let Some(slot) = m.get_mut("size") {
                *slot = s;
                return;
            }
            let at = m.keys().enumerate().filter(|(_, k)| BEFORE_SIZE.contains(&k.as_str())).map(|(i, _)| i + 1).max().unwrap_or(m.len());
            m.shift_insert(at, "size".into(), s);
        }
    }
}

/// layout.rs `Node::split`: puts `new` beside `target` along `axis` (after it). Reuses the parent
/// if it already runs along that axis (the target's share is halved between the two), else wraps
/// the target in a container `container_id` that takes the target's slot size.
pub fn split(root: &mut Value, target: &str, axis: Axis, new: Value, container_id: &str) -> bool {
    let parent = path_to(root, target).filter(|p| p.len() >= 2).map(|p| p[p.len() - 2].clone());
    if let Some(parent) = parent
        && let Some(p) = find_mut(root, &parent)
        && axis_of(p) == Some(axis)
    {
        let c = children_mut(p).expect("container");
        let i = c.iter().position(|n| node_id(n) == target).expect("child");
        let size = c[i].get("size").filter(|s| !s.is_null());
        let is_px = size.is_some_and(|s| s.get("px").is_some_and(Value::is_number));
        let share = match size {
            Some(s) if !is_px => s.get("weight").and_then(Value::as_f64).map(|w| w as f32).unwrap_or(1.0),
            _ => 1.0,
        };
        if !is_px {
            set_size(&mut c[i], Some(weight_value(share / 2.0)));
        }
        let mut new = new;
        set_size(&mut new, Some(weight_value(share / 2.0)));
        c.insert(i + 1, new);
        return true;
    }
    let Some(t) = find_mut(root, target) else { return false };
    let mut old = std::mem::take(t);
    let slot_size = old.as_object_mut().and_then(|m| m.shift_remove("size")).filter(|s| !s.is_null());
    let mut wrapper = json!({"id": container_id, "type": axis.type_name(), "children": [old, new]});
    set_size(&mut wrapper, slot_size);
    *t = wrapper;
    true
}

/// layout.rs `remove_inner`: removes the node `id`; in a row or column its share goes back to the
/// neighbour it was split from (the one before it, else the next); a stack moves `active` to the
/// child that slides into the slot.
fn remove_inner(node: &mut Value, id: &str) -> Option<Value> {
    let kind = node_type(node).map(str::to_owned);
    let c = children_mut(node)?;
    if let Some(i) = c.iter().position(|n| node_id(n) == id) {
        let removed = c.remove(i);
        if matches!(kind.as_deref(), Some("row" | "column"))
            && let Some(gone) = weight_share(removed.get("size"))
            && let Some(n) = c.get_mut(i.saturating_sub(1))
            && let Some(w) = weight_share(n.get("size"))
        {
            set_size(n, Some(weight_value(w + gone)));
        }
        if kind.as_deref() == Some("stack") && node.get("active").and_then(Value::as_str) == Some(id) {
            let c = children(node);
            let next = c.get(i).or(c.last()).map(|n| node_id(n).to_owned());
            let m = node.as_object_mut().expect("object");
            match next {
                Some(n) => {
                    m.insert("active".into(), Value::String(n));
                }
                None => {
                    m.shift_remove("active");
                }
            }
        }
        return Some(removed);
    }
    children_mut(node)?.iter_mut().find_map(|n| remove_inner(n, id))
}

/// layout.rs `collapse`: rows and columns emptied by removals vanish, ones left with one child
/// give way to it (which takes the slot's size); stacks keep their children; the root stays.
fn collapse(node: &mut Value) {
    let in_stack = node_type(node) == Some("stack");
    let Some(c) = children_mut(node) else { return };
    for n in c.iter_mut() {
        collapse(n);
    }
    if in_stack {
        return;
    }
    c.retain(|n| !(is_rowcol(n) && children(n).is_empty()));
    for n in c.iter_mut() {
        if is_rowcol(n) && children(n).len() == 1 {
            let size = n.get("size").cloned().filter(|s| !s.is_null());
            let mut only = children_mut(n).expect("container").remove(0);
            set_size(&mut only, size);
            *n = only;
        }
    }
}

/// layout.rs `Node::remove`: removes `id` from under `root` and simplifies the tree.
pub fn remove(root: &mut Value, id: &str) -> Option<Value> {
    let removed = remove_inner(root, id)?;
    collapse(root);
    Some(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({"spaces":[{"id":"sp1","name":"work","folder":"/w","tabs":[{"id":"tb1","name":"","root":
            {"id":"tb1","type":"row","children":[{"id":"p1","type":"block","content":{"terminal":"t1"}}]}}]}]})
    }

    #[test]
    fn a_desktop_document_validates() {
        let s = validate(&doc()).unwrap();
        assert_eq!((s.spaces, s.tabs, s.nodes, s.max_node_depth), (1, 1, 2, 2));
        assert_eq!(s.terminals, vec!["t1"]);
        assert_eq!(validate(&Value::Null).unwrap().spaces, 0);
        assert!(validate(&json!({})).is_ok());
        assert!(validate(&json!({"spaces":[], "newer_top_level": 1})).is_ok());
    }

    #[test]
    fn serialized_len_counts_without_building_the_text() {
        // PR-31: the count equals the compact text length, multi-byte characters included.
        for v in [doc(), Value::Null, json!({"a": "é😀\n\"", "n": [1.5, -2, true]}), json!({"big": "x".repeat(2 * limits::DOC_MAX_BYTES)})] {
            assert_eq!(serialized_len(&v), serde_json::to_vec(&v).unwrap().len());
        }
        let big = json!({"spaces": [], "pad": "x".repeat(limits::DOC_MAX_BYTES)});
        assert_eq!(validate(&big).unwrap_err().code(), "too_large");
    }

    #[test]
    fn unknown_types_content_and_ids_are_rejected() {
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["children"][0]["type"] = json!("grid");
        assert_eq!(validate(&d).unwrap_err().code(), "unknown_node_type");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["children"][0]["content"] = json!({"browser": "x"});
        assert_eq!(validate(&d).unwrap_err().code(), "unknown_content");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["children"][0]["content"] = json!({"terminal": "t1", "mod": "x"});
        assert_eq!(validate(&d).unwrap_err().code(), "unknown_content");
        let mut d = doc();
        d["spaces"][0]["id"] = json!("a/b");
        assert_eq!(validate(&d).unwrap_err().code(), "bad_id");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["children"][0]["content"]["terminal"] = json!("x/t3");
        assert_eq!(validate(&d).unwrap_err().code(), "bad_address");
        let mut d = doc();
        d["spaces"][0]["name"] = json!(5);
        assert_eq!(validate(&d).unwrap_err().code(), "bad_shape");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["hidden"] = json!(null);
        assert_eq!(validate(&d).unwrap_err().code(), "bad_shape", "a bool field does not take null");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["title"] = json!(null);
        assert!(validate(&d).is_ok(), "an Option field takes null");
        let mut d = doc();
        let p = d["spaces"][0]["tabs"][0]["root"]["children"][0].clone();
        d["spaces"][0]["tabs"][0]["root"]["children"].as_array_mut().unwrap().push(p);
        assert_eq!(validate(&d).unwrap_err().code(), "duplicate_id");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["children"][0]["id"] = json!("tb1");
        assert_eq!(validate(&d).unwrap_err().code(), "duplicate_id", "a node reusing its tab root's id");
    }

    /// `levels` node levels: a block under columns, under the tab's root row.
    fn chain(levels: usize) -> Value {
        let mut node = json!({"id":"x0","type":"block","content":{"terminal":"t1"}});
        for i in 1..levels {
            node = if i + 1 == levels { json!({"id": "t", "type": "row", "children": [node]}) } else { json!({"id": format!("x{i}"), "type": "column", "children": [node]}) };
        }
        json!({"spaces":[{"id":"s","tabs":[{"id":"t","root": node}]}]})
    }

    #[test]
    fn tab_roots_follow_the_desktop() {
        // PR-38: the root is a row carrying the tab's id; no other node may use a tab's id.
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["type"] = json!("column");
        assert_eq!(validate(&d).unwrap_err().code(), "bad_shape", "a column root");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["id"] = json!("other");
        assert_eq!(validate(&d).unwrap_err().code(), "bad_shape", "a root without the tab's id");
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["type"] = json!("grid");
        assert_eq!(validate(&d).unwrap_err().code(), "unknown_node_type", "an unknown root type stays unknown_node_type");
        // Two tabs; a pane of the second uses the first tab's id.
        let second = |pane_id: &str| json!({"id":"tb2","name":"","root":{"id":"tb2","type":"row","children":[{"id": pane_id,"type":"block","content":{"terminal":"t2"}}]}});
        let mut d = doc();
        d["spaces"][0]["tabs"].as_array_mut().unwrap().push(second("tb1"));
        assert_eq!(validate(&d).unwrap_err().code(), "duplicate_id");
        // The desktop's empty root, and a tab with no root: an empty tab, editable.
        let mut d = doc();
        d["spaces"][0]["tabs"].as_array_mut().unwrap().push(json!({"id":"tb3","name":"","root":{"id":"","type":"row","children":[]}}));
        d["spaces"][0]["tabs"].as_array_mut().unwrap().push(json!({"id":"tb4","name":"x"}));
        let s = validate(&d).unwrap();
        assert_eq!((s.tabs, s.nodes), (3, 3));
        // ... whose ids no node may use either.
        let mut e = d.clone();
        e["spaces"][0]["tabs"].as_array_mut().unwrap().push(second("tb4"));
        assert_eq!(validate(&e).unwrap_err().code(), "duplicate_id", "a pane named after a tab without a root");
        let mut e = d.clone();
        e["spaces"][0]["tabs"].as_array_mut().unwrap().insert(0, second("tb3"));
        assert_eq!(validate(&e).unwrap_err().code(), "duplicate_id", "a pane before the empty tab it names");
        // Review S8: an empty root's floating blocks are validated like any node's.
        let mut e = d.clone();
        e["spaces"][0]["tabs"][1]["root"]["floating"] = json!([{"id":"f1","content":{"newkind":{}}}]);
        assert_eq!(validate(&e).unwrap_err().code(), "unknown_content", "unknown content in an empty root's float");
        e["spaces"][0]["tabs"][1]["root"]["floating"] = json!([{"id":"tb1","content":{"terminal":"t5"}}]);
        assert_eq!(validate(&e).unwrap_err().code(), "duplicate_id", "a float reusing a node id");
        e["spaces"][0]["tabs"][1]["root"]["floating"] = json!("x");
        assert_eq!(validate(&e).unwrap_err().code(), "bad_shape");
        e["spaces"][0]["tabs"][1]["root"]["floating"] = json!([{"id":"f1","content":{"terminal":"t5"}}]);
        assert!(validate(&e).is_ok(), "a known float on an empty root");
        // An empty root with children is an ordinary root with a bad id.
        let mut e = d;
        e["spaces"][0]["tabs"][1]["root"]["children"] = json!([{"id":"p9","type":"block","content":{"terminal":"t9"}}]);
        assert_eq!(validate(&e).unwrap_err().code(), "bad_id");
    }

    #[test]
    fn floating_terminals_are_not_placed() {
        // PR-35: the desktop counts tree blocks only (Node::terminals, pane_of).
        let mut d = doc();
        d["spaces"][0]["tabs"][0]["root"]["floating"] = json!([{"id":"f1","content":{"terminal":"t2"}}]);
        assert!(validate(&d).is_ok());
        assert_eq!(placed_terminals(&d).into_iter().collect::<Vec<_>>(), ["t1"]);
        assert!(is_placed(&d, "t1") && !is_placed(&d, "t2") && locate_terminal(&d, "t2").is_none());
        let root = &d["spaces"][0]["tabs"][0]["root"];
        assert_eq!((tree_terminals(root), terminals_in(root)), (vec!["t1".to_owned()], vec!["t2".to_owned(), "t1".to_owned()]), "a node's floats come before its children");
        // PR-36: terminal content inside fields this build does not know.
        let mut t = d["spaces"][0]["tabs"][0].clone();
        t["floating"] = json!([{"pane":{"id":"q","type":"block","content":{"terminal":"t3"}},"rect":[0.1]}, {"terminal": "x/t4"}, {"terminal": 5}]);
        assert_eq!(unknown_field_terminals(&t, &["id", "name", "root"]), ["t3"]);
        assert!(unknown_field_terminals(&t, &["id", "name", "root", "floating"]).is_empty());
    }

    #[test]
    fn limits_on_depth_nodes_and_size() {
        // A block at node level k has its content object at JSON level 2k + 5.
        let ok = validate(&chain(29)).unwrap();
        assert_eq!(ok.max_node_depth, 29);
        assert!(!json_depth_exceeds(&chain(29), 64) && json_depth_exceeds(&chain(30), 64));
        assert_eq!(validate(&chain(30)).unwrap_err().code(), "too_deep");
        assert_eq!(validate(&chain(500)).unwrap_err().code(), "too_deep");
        // Empty rows keep 20,001 nodes under the 1 MiB size limit.
        let kids: Vec<Value> = (0..20_001).map(|i| json!({"id": format!("n{i}"), "type": "row", "children": []})).collect();
        let d = json!({"spaces":[{"id":"s","tabs":[{"id":"t","root": {"id":"t","type":"row","children": kids}}]}]});
        assert_eq!(validate(&d).unwrap_err().code(), "too_many_nodes");
        let big = json!({"spaces":[{"id":"s","x": "a".repeat(limits::DOC_MAX_BYTES)}]});
        assert_eq!(validate(&big).unwrap_err().code(), "too_large");
    }

    #[test]
    fn templates_have_the_desktop_shapes() {
        let pane = pane_template("p1", "t1");
        assert_eq!(serde_json::to_string(&pane).unwrap(), r#"{"id":"p1","type":"block","content":{"terminal":"t1"}}"#);
        let space = space_template("sp1", "work", "/w", tab_template("tb1", "", pane));
        assert_eq!(space, doc()["spaces"][0]);
        assert_eq!(
            serde_json::to_string(&space).unwrap(),
            r#"{"id":"sp1","name":"work","folder":"/w","tabs":[{"id":"tb1","name":"","root":{"id":"tb1","type":"row","children":[{"id":"p1","type":"block","content":{"terminal":"t1"}}]}}]}"#
        );
    }

    #[test]
    fn split_reuses_a_same_axis_parent_and_wraps_otherwise() {
        let mut root = json!({"id":"tb","type":"row","children":[pane_template("a","t1")]});
        assert!(split(&mut root, "a", Axis::Row, pane_template("b", "t2"), "unused"));
        assert_eq!(serde_json::to_string(&root["children"][1]).unwrap(), r#"{"id":"b","type":"block","content":{"terminal":"t2"},"size":{"weight":0.5}}"#);
        assert_eq!(root["children"][0]["size"], json!({"weight": 0.5}));
        assert!(split(&mut root, "b", Axis::Column, pane_template("c", "t3"), "s1"));
        let wrapper = &root["children"][1];
        assert_eq!(node_id(wrapper), "s1");
        assert_eq!(wrapper["type"], "column");
        assert_eq!(wrapper["size"], json!({"weight": 0.5}), "the wrapper takes the slot size");
        assert!(wrapper["children"][0].get("size").is_none());
        assert!(!split(&mut root, "missing", Axis::Row, pane_template("d", "t4"), "s2"));
        assert_eq!(terminals_in(&root), vec!["t1", "t2", "t3"]);
    }

    #[test]
    fn remove_gives_the_share_back_and_collapses() {
        let mut root = json!({"id":"tb","type":"row","children":[pane_template("a","t1")]});
        split(&mut root, "a", Axis::Row, pane_template("b", "t2"), "x");
        split(&mut root, "b", Axis::Column, pane_template("c", "t3"), "s1");
        remove(&mut root, "c");
        assert_eq!(node_id(&root["children"][1]), "b", "a column left with one child gives way to it");
        assert_eq!(root["children"][1]["size"], json!({"weight": 0.5}));
        remove(&mut root, "a");
        assert_eq!(root["children"].as_array().unwrap().len(), 1);
        assert_eq!(root["children"][0]["size"], json!({"weight": 1.0}));
        assert_eq!(node_id(&root), "tb", "the root never gives way");
    }
}
