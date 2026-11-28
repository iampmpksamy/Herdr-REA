//! Workspace edits: the client-facing `WorkspaceEdit` grammar (contract client_sync_api), the
//! internal placement edits of `terminal.start`, and their application to the raw `herdr-app`
//! value the receiving endpoint just read.
//!
//! Rules (contract conflict_and_offline):
//! - An edit changes only the fields it names; every other key (unknown space and tab fields,
//!   untouched nodes) stays as it was, so it re-serializes byte for byte.
//! - A batch is all-or-nothing. The document must validate before (else `read_only`, nothing is
//!   ever rewritten) and after (else `invalid`).
//! - Re-applying after a CAS conflict re-runs the same intent on the fresh value:
//!   rename/move/set_folder need the target (else `target_missing`) and a matching `expect_name`
//!   (else `name_changed`); removing something already gone is a `noop`; creating an id that exists
//!   with identical content is a `noop`, with other content `id_exists_different`.
//! - Removals that keep terminals running are preceded by the label half of the desktop's Park
//!   step on every affected terminal ([`plan`]), so desktop adoption never brings the space back.
//!   Nothing irreversible (keep=false, kill) happens before the layout write succeeds, and labels
//!   cleared for a write that did not happen are put back ([`edit_with_retries`]).
//!
//! Indexes (`space.move`, `tab.move`) are 0-based positions in the resulting list, clamped to its end.

use crate::herdr_app::{self, Axis};
use crate::wire_connector::ErrorCode;
use crate::{DocStore, StoreError, ids, labels, limits, paths, sanitize};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

/// Edits in one batch.
pub const MAX_EDITS: usize = 64;

/// What happens to the terminals of a removed space, tab or pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Terminals {
    /// Park: clear herdr.space/herdr.tab and keep=false; the programs keep running unplaced.
    Detach,
    /// terminal.kill after explicit confirmation (capability `end`).
    End,
}

/// A client's intent on one machine's layout, tagged by `op`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum WorkspaceEdit {
    #[serde(rename = "space.rename")]
    SpaceRename {
        space_id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect_name: Option<String>,
    },
    #[serde(rename = "space.set_folder")]
    SpaceSetFolder { space_id: String, folder: String },
    #[serde(rename = "space.move")]
    SpaceMove { space_id: String, index: usize },
    #[serde(rename = "space.remove")]
    SpaceRemove { space_id: String, terminals: Terminals },
    #[serde(rename = "tab.rename")]
    TabRename {
        tab_id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect_name: Option<String>,
    },
    #[serde(rename = "tab.move")]
    TabMove { tab_id: String, space_id: String, index: usize },
    #[serde(rename = "tab.remove")]
    TabRemove { tab_id: String, terminals: Terminals },
    #[serde(rename = "pane.close")]
    PaneClose { tab_id: String, pane_id: String, terminals: Terminals },
}

impl WorkspaceEdit {
    /// The `op` tag (audit records only this and ids).
    pub fn kind(&self) -> &'static str {
        match self {
            WorkspaceEdit::SpaceRename { .. } => "space.rename",
            WorkspaceEdit::SpaceSetFolder { .. } => "space.set_folder",
            WorkspaceEdit::SpaceMove { .. } => "space.move",
            WorkspaceEdit::SpaceRemove { .. } => "space.remove",
            WorkspaceEdit::TabRename { .. } => "tab.rename",
            WorkspaceEdit::TabMove { .. } => "tab.move",
            WorkspaceEdit::TabRemove { .. } => "tab.remove",
            WorkspaceEdit::PaneClose { .. } => "pane.close",
        }
    }

    /// The removal's terminal mode (None for non-removals).
    pub fn terminals(&self) -> Option<Terminals> {
        match self {
            WorkspaceEdit::SpaceRemove { terminals, .. } | WorkspaceEdit::TabRemove { terminals, .. } | WorkspaceEdit::PaneClose { terminals, .. } => Some(*terminals),
            _ => None,
        }
    }

    pub fn is_removal(&self) -> bool {
        self.terminals().is_some()
    }

    /// Parameter checks that need no document: ids by pattern, names and folders.
    pub fn check(&self) -> Result<(), String> {
        let id = |what: &str, v: &str| if ids::is_doc_id(v) { Ok(()) } else { Err(format!("{what} {v:?} is not a valid id")) };
        match self {
            WorkspaceEdit::SpaceRename { space_id, name, expect_name } => {
                id("space_id", space_id)?;
                clean_name(name)?;
                expect_name.as_deref().map(clean_expect).transpose()?;
            }
            WorkspaceEdit::SpaceSetFolder { space_id, folder } => {
                id("space_id", space_id)?;
                check_folder(folder)?;
            }
            WorkspaceEdit::SpaceMove { space_id, .. } | WorkspaceEdit::SpaceRemove { space_id, .. } => id("space_id", space_id)?,
            WorkspaceEdit::TabRename { tab_id, name, expect_name } => {
                id("tab_id", tab_id)?;
                clean_name(name)?;
                expect_name.as_deref().map(clean_expect).transpose()?;
            }
            WorkspaceEdit::TabMove { tab_id, space_id, .. } => {
                id("tab_id", tab_id)?;
                id("space_id", space_id)?;
            }
            WorkspaceEdit::TabRemove { tab_id, .. } => id("tab_id", tab_id)?,
            WorkspaceEdit::PaneClose { tab_id, pane_id, .. } => {
                id("tab_id", tab_id)?;
                id("pane_id", pane_id)?;
            }
        }
        Ok(())
    }
}

/// A batch that can remove anything is interactive: op_id and a fresh issued_at are required.
/// Besides the removals, that is any `tab.move`: moving a space's last tab to another space
/// closes that space (PR-09), and which space a tab is in is only known from the document.
pub fn is_interactive(edits: &[WorkspaceEdit]) -> bool {
    edits.iter().any(|e| e.is_removal() || matches!(e, WorkspaceEdit::TabMove { .. }))
}

/// A batch that ends terminals also needs capability `end`.
pub fn needs_end(edits: &[WorkspaceEdit]) -> bool {
    edits.iter().any(|e| e.terminals() == Some(Terminals::End))
}

/// The non-empty folders a batch sets (`space.set_folder`): the desktop starts that space's new
/// terminals there, so they need capability `start` and must lie under `policy.start_roots`.
pub fn folders(edits: &[WorkspaceEdit]) -> impl Iterator<Item = &str> {
    edits.iter().filter_map(|e| match e {
        WorkspaceEdit::SpaceSetFolder { folder, .. } if !folder.is_empty() => Some(folder.as_str()),
        _ => None,
    })
}

/// Names are stored sanitized and must be 64 characters or fewer after sanitizing (empty is fine:
/// the desktop then names the space after its folder, the tab after its number).
pub fn clean_name(name: &str) -> Result<String, String> {
    let clean = sanitize::display(name, usize::MAX);
    if clean.chars().count() > limits::WORKSPACE_NAME_MAX_CHARS {
        return Err(format!("names are {} characters or fewer", limits::WORKSPACE_NAME_MAX_CHARS));
    }
    Ok(clean)
}

fn clean_expect(name: &str) -> Result<(), String> {
    if name.len() > 4 * limits::DISPLAY_NAME_MAX_CHARS { Err("expect_name is too long".into()) } else { Ok(()) }
}

/// Empty (the desktop's home folder) or an absolute local path: no UNC or device paths, no
/// `..`, no ':' streams (see [`paths::check_path`]). The desktop starts new terminals of the space
/// there, so the endpoint also requires a non-empty folder under `policy.start_roots`
/// ([`crate::wire_connector::Op::start_paths`]).
fn check_folder(folder: &str) -> Result<(), String> {
    paths::check_folder(folder)
}

/// `expect_name` compares what the client was shown (sanitized) with what is there now.
fn same_name(current: &str, expected: &str) -> bool {
    sanitize::name(current) == sanitize::name(expected)
}

/// Split direction of a placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Right,
    Down,
}

impl Direction {
    pub fn axis(self) -> Axis {
        match self {
            Direction::Right => Axis::Row,
            Direction::Down => Axis::Column,
        }
    }
}

/// Where `terminal.start` places its new terminal (contract `place`). Every created id has the
/// client format `^(sp|tb|p|s)[0-9a-f]{32}$`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Place {
    NewSpace { space_id: String, name: String, folder: String, tab_id: String, tab_name: String, pane_id: String },
    NewTab { space_id: String, tab_id: String, tab_name: String, pane_id: String },
    Split { tab_id: String, target_pane_id: String, direction: Direction, pane_id: String, container_id: String },
    /// Not placed: the terminal runs unplaced.
    #[serde(rename = "none")]
    Unplaced {},
}

impl Place {
    pub fn check(&self) -> Result<(), String> {
        use ids::WorkspaceIdKind as K;
        let new = |kind: K, what: &str, v: &str| if ids::is_new_workspace_id(kind, v) { Ok(()) } else { Err(format!("{what} {v:?} is not a new {} id", kind.prefix())) };
        let existing = |what: &str, v: &str| if ids::is_doc_id(v) { Ok(()) } else { Err(format!("{what} {v:?} is not a valid id")) };
        match self {
            Place::NewSpace { space_id, name, folder, tab_id, tab_name, pane_id } => {
                new(K::Space, "space_id", space_id)?;
                new(K::Tab, "tab_id", tab_id)?;
                new(K::Pane, "pane_id", pane_id)?;
                clean_name(name)?;
                clean_name(tab_name)?;
                check_folder(folder)?;
            }
            Place::NewTab { space_id, tab_id, tab_name, pane_id } => {
                existing("space_id", space_id)?;
                new(K::Tab, "tab_id", tab_id)?;
                new(K::Pane, "pane_id", pane_id)?;
                clean_name(tab_name)?;
            }
            Place::Split { tab_id, target_pane_id, pane_id, container_id, .. } => {
                existing("tab_id", tab_id)?;
                existing("target_pane_id", target_pane_id)?;
                new(K::Pane, "pane_id", pane_id)?;
                new(K::Container, "container_id", container_id)?;
            }
            Place::Unplaced {} => {}
        }
        Ok(())
    }

    /// The space and tab a placed terminal is labelled with afterwards.
    pub fn target(&self, doc: &Value) -> Option<(String, String)> {
        match self {
            Place::NewSpace { space_id, tab_id, .. } | Place::NewTab { space_id, tab_id, .. } => Some((space_id.clone(), tab_id.clone())),
            Place::Split { tab_id, .. } => herdr_app::tab_index(doc, tab_id).map(|(si, _)| (herdr_app::node_id(&herdr_app::spaces(doc)[si]).to_owned(), tab_id.clone())),
            Place::Unplaced {} => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Applied,
    Noop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditResult {
    pub edit_index: usize,
    pub outcome: Outcome,
}

/// Error codes of a refused edit (wire values of the 409/422/423 answers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditErrorCode {
    Invalid,
    NameChanged,
    TargetMissing,
    IdExistsDifferent,
    /// The document itself does not validate; it is never rewritten.
    ReadOnly,
}

impl EditErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            EditErrorCode::Invalid => "invalid",
            EditErrorCode::NameChanged => "name_changed",
            EditErrorCode::TargetMissing => "target_missing",
            EditErrorCode::IdExistsDifferent => "id_exists_different",
            EditErrorCode::ReadOnly => "read_only",
        }
    }

    /// The rea-connector.v1 error code.
    pub fn wire(self) -> ErrorCode {
        match self {
            EditErrorCode::Invalid => ErrorCode::Invalid,
            EditErrorCode::NameChanged => ErrorCode::NameChanged,
            EditErrorCode::TargetMissing => ErrorCode::TargetMissing,
            EditErrorCode::IdExistsDifferent => ErrorCode::IdExistsDifferent,
            EditErrorCode::ReadOnly => ErrorCode::ReadOnly,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}: {message}", code.as_str())]
pub struct EditError {
    pub code: EditErrorCode,
    /// The edit that failed (None: the document or the batch as a whole).
    pub failing_edit: Option<usize>,
    pub message: String,
}

impl EditError {
    fn at(i: usize, code: EditErrorCode, message: impl Into<String>) -> Self {
        EditError { code, failing_edit: Some(i), message: message.into() }
    }
}

/// What a successful batch did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub results: Vec<EditResult>,
    /// Whether anything changed (otherwise nothing is written).
    pub changed: bool,
    /// Spaces and tabs that are gone, with the terminal mode their edit asked for.
    pub removed_spaces: Vec<(String, Terminals)>,
    pub removed_tabs: Vec<(String, Terminals)>,
    /// Terminals that were in removed panes, tabs or spaces.
    pub removed_terminals: Vec<(String, Terminals)>,
    /// Terminals that left only through fields this build does not know (a newer build's
    /// tab-level `floating`): no client was shown them, so 'end' never reaches them; they are
    /// parked (review S8, PR-36).
    pub detach_only: BTreeSet<String>,
    /// (address, space, tab): terminals of tabs that moved to another space, each once, at the
    /// place it has in the resulting document. Only terminals still placed there are listed (a
    /// later edit of the batch may have closed or moved them again). Relabel them after the write.
    pub relabel: Vec<(String, String, String)>,
}

impl Applied {
    /// Whether the batch removes or moves anything terminals are labelled with, so the endpoint
    /// needs the live label set and a [`plan`]. Decided from what the batch did, not from its op
    /// kinds: a `tab.move` of a space's last tab removes that space.
    pub fn touches_terminals(&self) -> bool {
        !self.removed_spaces.is_empty() || !self.removed_tabs.is_empty() || !self.removed_terminals.is_empty() || !self.relabel.is_empty()
    }
}

/// Rebuilds `relabel` from the final document: each address once, only if still placed, at its
/// final space and tab.
fn settle_relabel(doc: &Value, report: &mut Applied) {
    let mut seen = BTreeSet::new();
    for (address, _, _) in std::mem::take(&mut report.relabel) {
        if !seen.insert(address.clone()) {
            continue;
        }
        if let Some(at) = herdr_app::locate_terminal(doc, &address) {
            report.relabel.push((address, at.space_id, at.tab_id));
        }
    }
}

type Step = Result<Outcome, (EditErrorCode, String)>;

const SPACE_KEYS: [&str; 4] = ["id", "name", "folder", "tabs"];
const TAB_KEYS: [&str; 3] = ["id", "name", "root"];

/// Sets `key`, keeping its place (or the desktop's field order when it is new).
fn set_ordered(m: &mut Map<String, Value>, key: &str, value: Value, order: &[&str]) {
    if let Some(slot) = m.get_mut(key) {
        *slot = value;
        return;
    }
    let before = order.iter().position(|k| *k == key).map(|p| &order[..p]).unwrap_or(&[]);
    let at = m.keys().enumerate().filter(|(_, k)| before.contains(&k.as_str())).map(|(i, _)| i + 1).max().unwrap_or(0);
    m.shift_insert(at, key.into(), value);
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn tabs_mut(space: &mut Value) -> &mut Vec<Value> {
    let m = space.as_object_mut().expect("a validated space");
    if !m.get("tabs").is_some_and(Value::is_array) {
        set_ordered(m, "tabs", Value::Array(vec![]), &SPACE_KEYS);
    }
    m.get_mut("tabs").and_then(Value::as_array_mut).expect("tabs")
}

/// Every terminal that leaves the document with a tab: its tree and floating blocks with the
/// edit's `mode`, and terminal content in tab fields this build does not know (a newer build's
/// tab-level `floating`, PR-36) with Detach: no client showed those, so 'end' was never confirmed
/// for them (review S8).
fn tab_terminals(tab: &Value, mode: Terminals, report: &mut Applied) {
    let shown: Vec<String> = tab.get("root").map(herdr_app::terminals_in).unwrap_or_default();
    let unknown: Vec<String> = herdr_app::unknown_field_terminals(tab, &TAB_KEYS).into_iter().filter(|a| !shown.contains(a)).collect();
    report.removed_terminals.extend(shown.into_iter().map(|a| (a, mode)));
    unknown_terminals(unknown, report);
}

fn unknown_terminals(unknown: Vec<String>, report: &mut Applied) {
    for a in unknown {
        report.detach_only.insert(a.clone());
        report.removed_terminals.push((a, Terminals::Detach));
    }
}

/// Every terminal that leaves the document with a space (its tabs', and terminal content in
/// space fields this build does not know, with Detach).
fn space_terminals(space: &Value, mode: Terminals, report: &mut Applied) {
    for t in herdr_app::tabs(space) {
        tab_terminals(t, mode, report);
    }
    unknown_terminals(herdr_app::unknown_field_terminals(space, &SPACE_KEYS), report);
}

/// Whether any space, tab, node or floating block uses `id`.
pub fn id_in_use(doc: &Value, id: &str) -> bool {
    herdr_app::spaces(doc).iter().any(|s| {
        herdr_app::node_id(s) == id
            || herdr_app::tabs(s).iter().any(|t| herdr_app::node_id(t) == id || t.get("root").is_some_and(|r| herdr_app::uses_id(r, id)))
    })
}

fn rename(target: &mut Value, keys: &[&str], name: &str, expect: Option<&str>) -> Step {
    let current = str_field(target, "name").to_owned();
    if let Some(exp) = expect
        && !same_name(&current, exp)
    {
        return Err((EditErrorCode::NameChanged, "the name changed since it was shown".into()));
    }
    let new = clean_name(name).map_err(|m| (EditErrorCode::Invalid, m))?;
    if current == new {
        return Ok(Outcome::Noop);
    }
    set_ordered(target.as_object_mut().expect("object"), "name", Value::String(new), keys);
    Ok(Outcome::Applied)
}

fn remove_space_at(doc: &mut Value, si: usize, mode: Terminals, report: &mut Applied) {
    let space = herdr_app::spaces_mut(doc).remove(si);
    for t in herdr_app::tabs(&space) {
        report.removed_tabs.push((herdr_app::node_id(t).to_owned(), mode));
    }
    space_terminals(&space, mode, report);
    report.removed_spaces.push((herdr_app::node_id(&space).to_owned(), mode));
}

/// Removes a tab; a space left with no tab closes with it (model.rs `remove_tab`). That space is
/// a side effect, so it closes with Detach whatever `mode` is: 'end' was confirmed for the tab,
/// not for unplaced terminals that only carry the space's label (PR-37).
fn remove_tab_at(doc: &mut Value, si: usize, ti: usize, mode: Terminals, report: &mut Applied) {
    let space = &mut herdr_app::spaces_mut(doc)[si];
    let tab = tabs_mut(space).remove(ti);
    report.removed_tabs.push((herdr_app::node_id(&tab).to_owned(), mode));
    tab_terminals(&tab, mode, report);
    if herdr_app::tabs(space).is_empty() {
        remove_space_at(doc, si, Terminals::Detach, report);
    }
}

fn apply_one(doc: &mut Value, edit: &WorkspaceEdit, report: &mut Applied) -> Step {
    use EditErrorCode::*;
    let missing = |what: &str, id: &str| Err((TargetMissing, format!("no {what} {id:?}")));
    match edit {
        WorkspaceEdit::SpaceRename { space_id, name, expect_name } => {
            let Some(si) = herdr_app::space_index(doc, space_id) else { return missing("space", space_id) };
            rename(&mut herdr_app::spaces_mut(doc)[si], &SPACE_KEYS, name, expect_name.as_deref())
        }
        WorkspaceEdit::SpaceSetFolder { space_id, folder } => {
            let Some(si) = herdr_app::space_index(doc, space_id) else { return missing("space", space_id) };
            let space = &mut herdr_app::spaces_mut(doc)[si];
            if str_field(space, "folder") == folder && space.get("folder").is_some() {
                return Ok(Outcome::Noop);
            }
            set_ordered(space.as_object_mut().expect("object"), "folder", Value::String(folder.clone()), &SPACE_KEYS);
            Ok(Outcome::Applied)
        }
        WorkspaceEdit::SpaceMove { space_id, index } => {
            let Some(si) = herdr_app::space_index(doc, space_id) else { return missing("space", space_id) };
            let spaces = herdr_app::spaces_mut(doc);
            let to = (*index).min(spaces.len() - 1);
            if to == si {
                return Ok(Outcome::Noop);
            }
            let s = spaces.remove(si);
            spaces.insert(to, s);
            Ok(Outcome::Applied)
        }
        WorkspaceEdit::SpaceRemove { space_id, terminals } => {
            let Some(si) = herdr_app::space_index(doc, space_id) else { return Ok(Outcome::Noop) };
            remove_space_at(doc, si, *terminals, report);
            Ok(Outcome::Applied)
        }
        WorkspaceEdit::TabRename { tab_id, name, expect_name } => {
            let Some((si, ti)) = herdr_app::tab_index(doc, tab_id) else { return missing("tab", tab_id) };
            rename(&mut tabs_mut(&mut herdr_app::spaces_mut(doc)[si])[ti], &TAB_KEYS, name, expect_name.as_deref())
        }
        WorkspaceEdit::TabMove { tab_id, space_id, index } => {
            let Some((si, ti)) = herdr_app::tab_index(doc, tab_id) else { return missing("tab", tab_id) };
            let Some(di) = herdr_app::space_index(doc, space_id) else { return missing("space", space_id) };
            if si == di {
                let tabs = tabs_mut(&mut herdr_app::spaces_mut(doc)[si]);
                let to = (*index).min(tabs.len() - 1);
                if to == ti {
                    return Ok(Outcome::Noop);
                }
                let t = tabs.remove(ti);
                tabs.insert(to, t);
                return Ok(Outcome::Applied);
            }
            let tab = tabs_mut(&mut herdr_app::spaces_mut(doc)[si]).remove(ti);
            let moved: Vec<String> = tab.get("root").map(herdr_app::terminals_in).unwrap_or_default();
            let dest = tabs_mut(&mut herdr_app::spaces_mut(doc)[di]);
            let to = (*index).min(dest.len());
            dest.insert(to, tab);
            report.relabel.extend(moved.into_iter().map(|a| (a, space_id.clone(), tab_id.clone())));
            // The source space closes when its last tab leaves (as model.rs remove_tab does).
            if herdr_app::tabs(&herdr_app::spaces(doc)[si]).is_empty() {
                remove_space_at(doc, si, Terminals::Detach, report);
            }
            Ok(Outcome::Applied)
        }
        WorkspaceEdit::TabRemove { tab_id, terminals } => {
            let Some((si, ti)) = herdr_app::tab_index(doc, tab_id) else { return Ok(Outcome::Noop) };
            remove_tab_at(doc, si, ti, *terminals, report);
            Ok(Outcome::Applied)
        }
        WorkspaceEdit::PaneClose { tab_id, pane_id, terminals } => {
            let Some((si, ti)) = herdr_app::tab_index(doc, tab_id) else { return Ok(Outcome::Noop) };
            let tab = &mut tabs_mut(&mut herdr_app::spaces_mut(doc)[si])[ti];
            let Some(root) = tab.get_mut("root") else { return Ok(Outcome::Noop) };
            if herdr_app::node_id(root) == pane_id {
                return Err((Invalid, "a tab's root is not a pane".into()));
            }
            match herdr_app::find(root, pane_id) {
                None if herdr_app::has_float(root, pane_id) => return Err((Invalid, "floating blocks are not closed by pane.close".into())),
                None => return Ok(Outcome::Noop),
                Some(n) if !herdr_app::is_pane(n) => return Err((Invalid, format!("{pane_id:?} is not a pane"))),
                Some(_) => {}
            }
            let removed = herdr_app::remove(root, pane_id).expect("found above");
            report.removed_terminals.extend(herdr_app::terminals_in(&removed).into_iter().map(|a| (a, *terminals)));
            // The tab (and maybe its space) closes as a side effect of its last pane: with
            // Detach, so 'end' reaches only the confirmed pane's terminals (PR-37).
            if herdr_app::panes(root).is_empty() {
                remove_tab_at(doc, si, ti, Terminals::Detach, report);
            }
            Ok(Outcome::Applied)
        }
    }
}

/// Applies a batch to `doc` (all or nothing). `doc` is left unchanged on any error.
pub fn apply(doc: &mut Value, edits: &[WorkspaceEdit]) -> Result<Applied, EditError> {
    if edits.is_empty() || edits.len() > MAX_EDITS {
        return Err(EditError { code: EditErrorCode::Invalid, failing_edit: None, message: format!("a batch holds 1 to {MAX_EDITS} edits") });
    }
    for (i, e) in edits.iter().enumerate() {
        e.check().map_err(|m| EditError::at(i, EditErrorCode::Invalid, m))?;
    }
    herdr_app::validate(doc).map_err(|e| EditError { code: EditErrorCode::ReadOnly, failing_edit: None, message: e.to_string() })?;
    let mut work = doc.clone();
    let mut report = Applied::default();
    for (i, e) in edits.iter().enumerate() {
        let outcome = apply_one(&mut work, e, &mut report).map_err(|(code, m)| EditError::at(i, code, m))?;
        report.changed |= outcome == Outcome::Applied;
        report.results.push(EditResult { edit_index: i, outcome });
    }
    if report.changed {
        herdr_app::validate(&work).map_err(|e| EditError { code: EditErrorCode::Invalid, failing_edit: None, message: format!("the result would not be valid: {e}") })?;
        settle_relabel(&work, &mut report);
        *doc = work;
    }
    Ok(report)
}

/// Places `address` (a live terminal just started) as `place` says. Idempotent: a retry after a
/// lost reply finds its own creation and answers `noop`; a terminal that is already in a pane is
/// never placed twice.
pub fn apply_place(doc: &mut Value, place: &Place, address: &str) -> Result<Outcome, EditError> {
    use EditErrorCode::*;
    let fail = |code, m: String| EditError::at(0, code, m);
    place.check().map_err(|m| fail(Invalid, m))?;
    if !ids::is_terminal_address(address) {
        return Err(fail(Invalid, format!("{address:?} is not a terminal address")));
    }
    herdr_app::validate(doc).map_err(|e| EditError { code: ReadOnly, failing_edit: None, message: e.to_string() })?;
    let mut work = doc.clone();
    let pane = herdr_app::pane_template;
    let outcome = match place {
        Place::Unplaced {} => Outcome::Noop,
        Place::NewSpace { space_id, name, folder, tab_id, tab_name, pane_id } => {
            let name = clean_name(name).map_err(|m| fail(Invalid, m))?;
            let tab_name = clean_name(tab_name).map_err(|m| fail(Invalid, m))?;
            let template = herdr_app::space_template(space_id, &name, folder, herdr_app::tab_template(tab_id, &tab_name, pane(pane_id, address)));
            if let Some(si) = herdr_app::space_index(&work, space_id) {
                if herdr_app::spaces(&work)[si] == template {
                    Outcome::Noop
                } else {
                    return Err(fail(IdExistsDifferent, format!("space {space_id:?} exists with other content")));
                }
            } else if id_in_use(&work, tab_id) || id_in_use(&work, pane_id) {
                return Err(fail(IdExistsDifferent, "a tab or pane id is already in use".into()));
            } else if herdr_app::is_placed(&work, address) {
                Outcome::Noop
            } else {
                herdr_app::spaces_mut(&mut work).push(template);
                Outcome::Applied
            }
        }
        Place::NewTab { space_id, tab_id, tab_name, pane_id } => {
            let Some(si) = herdr_app::space_index(&work, space_id) else { return Err(fail(TargetMissing, format!("no space {space_id:?}"))) };
            let tab_name = clean_name(tab_name).map_err(|m| fail(Invalid, m))?;
            let template = herdr_app::tab_template(tab_id, &tab_name, pane(pane_id, address));
            if let Some((tsi, ti)) = herdr_app::tab_index(&work, tab_id) {
                if tsi == si && herdr_app::tabs(&herdr_app::spaces(&work)[si])[ti] == template {
                    Outcome::Noop
                } else {
                    return Err(fail(IdExistsDifferent, format!("tab {tab_id:?} exists with other content")));
                }
            } else if id_in_use(&work, tab_id) || id_in_use(&work, pane_id) {
                return Err(fail(IdExistsDifferent, "a tab or pane id is already in use".into()));
            } else if herdr_app::is_placed(&work, address) {
                Outcome::Noop
            } else {
                tabs_mut(&mut herdr_app::spaces_mut(&mut work)[si]).push(template);
                Outcome::Applied
            }
        }
        Place::Split { tab_id, target_pane_id, direction, pane_id, container_id } => {
            let Some((si, ti)) = herdr_app::tab_index(&work, tab_id) else { return Err(fail(TargetMissing, format!("no tab {tab_id:?}"))) };
            if id_in_use(&work, pane_id) {
                let mine = herdr_app::locate_terminal(&work, address).is_some_and(|l| l.pane_id == *pane_id && l.tab_id == *tab_id);
                return if mine { Ok(Outcome::Noop) } else { Err(fail(IdExistsDifferent, format!("pane {pane_id:?} exists with other content"))) };
            }
            if id_in_use(&work, container_id) {
                return Err(fail(IdExistsDifferent, format!("{container_id:?} is already in use")));
            }
            let tab = &herdr_app::tabs(&herdr_app::spaces(&work)[si])[ti];
            let has_target = tab.get("root").is_some_and(|root| herdr_app::find(root, target_pane_id).is_some_and(herdr_app::is_pane) && herdr_app::node_id(root) != target_pane_id);
            if !has_target {
                return Err(fail(TargetMissing, format!("no pane {target_pane_id:?} in tab {tab_id:?}")));
            }
            if herdr_app::is_placed(doc, address) {
                Outcome::Noop
            } else {
                let tab = &mut tabs_mut(&mut herdr_app::spaces_mut(&mut work)[si])[ti];
                let root = tab.get_mut("root").expect("the target pane is in it");
                herdr_app::split(root, target_pane_id, direction.axis(), pane(pane_id, address), container_id);
                Outcome::Applied
            }
        }
    };
    if outcome == Outcome::Applied {
        herdr_app::validate(&work).map_err(|e| fail(Invalid, format!("the result would not be valid: {e}")))?;
        *doc = work;
    }
    Ok(outcome)
}

/// A terminal that leaves the layout, and what happens to it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PreStep {
    pub address: String,
    pub mode: Terminals,
}

/// One terminal call around a layout write.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TerminalStep {
    /// `terminal.label{terminal, labels}` (herdr.space and herdr.tab only).
    Label { address: String, labels: labels::Labels },
    /// `terminal.keep{terminal, keep:false}`: the second half of the desktop's Park step.
    Unkeep { address: String },
    /// `terminal.kill{terminal}` ('end', after explicit confirmation).
    Kill { address: String },
}

impl TerminalStep {
    pub fn address(&self) -> &str {
        match self {
            TerminalStep::Label { address, .. } | TerminalStep::Unkeep { address } | TerminalStep::Kill { address } => address,
        }
    }

    /// The exact core call.
    pub fn core_call(&self) -> (&'static str, Value) {
        match self {
            TerminalStep::Label { address, labels } => ("terminal.label", serde_json::json!({"terminal": address, "labels": labels})),
            TerminalStep::Unkeep { address } => ("terminal.keep", serde_json::json!({"terminal": address, "keep": false})),
            TerminalStep::Kill { address } => ("terminal.kill", serde_json::json!({"terminal": address})),
        }
    }
}

/// What an endpoint does to terminals around one layout write (contract workspace.edit step 2),
/// split so nothing irreversible happens before the write succeeds:
/// - `before`: herdr.space/herdr.tab cleared on every terminal that leaves the layout (adoption
///   then leaves it alone), or set to the final place of its tab for an unplaced terminal whose
///   labelled space goes away while its tab survives elsewhere;
/// - `after` (only once the write succeeded): keep=false ('detach'), kill ('end'), and the
///   labels of placed terminals whose tab moved to another space.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditPlan {
    pub before: Vec<TerminalStep>,
    pub after: Vec<TerminalStep>,
}

/// Splits the affected terminals into those that leave the layout (address → mode) and unplaced
/// ones to relabel to the surviving place of their tab (address → (space, tab)).
#[allow(clippy::type_complexity)]
fn classify<'a>(after: &Value, report: &Applied, live: impl IntoIterator<Item = (&'a str, &'a labels::Labels)>) -> (BTreeMap<String, Terminals>, BTreeMap<String, (String, String)>) {
    let mut gone: BTreeMap<String, Terminals> = BTreeMap::new();
    let add = |plan: &mut BTreeMap<String, Terminals>, a: &str, m: Terminals| {
        if ids::is_terminal_address(a) {
            let e = plan.entry(a.to_owned()).or_insert(m);
            *e = (*e).max(m);
        }
    };
    for (a, m) in &report.removed_terminals {
        add(&mut gone, a, *m);
    }
    let in_removed_pane: BTreeSet<String> = gone.keys().cloned().collect();
    // Shown to no client (only in fields this build does not know): parked, never ended, even
    // when its labels name a tab or space removed with 'end' (review S8). One the batch also
    // removed from a shown pane with 'end' is ended as confirmed.
    // (Terminals from unknown fields are always listed with Detach, so an 'end' entry is a shown one.)
    let shown_end: BTreeSet<&str> = report.removed_terminals.iter().filter(|(_, m)| *m == Terminals::End).map(|(a, _)| a.as_str()).collect();
    let cap = |plan: &mut BTreeMap<String, Terminals>| {
        for a in &report.detach_only {
            if !shown_end.contains(a.as_str())
                && let Some(m) = plan.get_mut(a)
            {
                *m = Terminals::Detach;
            }
        }
    };
    let mut moved: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (addr, l) in live {
        let space = l.get(labels::SPACE).filter(|s| !s.is_empty());
        let tab = l.get(labels::TAB).filter(|s| !s.is_empty());
        let mode = report.removed_spaces.iter().filter(|(id, _)| space == Some(id)).chain(report.removed_tabs.iter().filter(|(id, _)| tab == Some(id))).map(|(_, m)| *m).max();
        let Some(mode) = mode else { continue };
        // Its space goes, but its tab lives on elsewhere (a tab.move took it): adoption would
        // re-create the space around a second copy of that tab id, so point it at the tab.
        let survives = tab.and_then(|t| herdr_app::tab_index(after, t).map(|(si, _)| (herdr_app::node_id(&herdr_app::spaces(after)[si]).to_owned(), t.clone())));
        match survives {
            Some(place) if mode == Terminals::Detach && !in_removed_pane.contains(addr) && ids::is_terminal_address(addr) => {
                moved.insert(addr.to_owned(), place);
            }
            _ => add(&mut gone, addr, mode),
        }
    }
    cap(&mut gone);
    let placed = herdr_app::placed_terminals(after);
    gone.retain(|a, _| !placed.contains(a));
    moved.retain(|a, _| !placed.contains(a) && !gone.contains_key(a));
    (gone, moved)
}

/// The terminals a batch takes out of the layout (contract workspace.edit step 2): those in
/// removed panes, tabs or spaces, plus live terminals labelled with a removed space or tab, minus
/// anything still placed in the resulting document and minus unplaced terminals whose tab
/// survives in another space (those are relabelled, see [`plan`]). `end` wins over `detach` for a
/// terminal both name.
pub fn removal_plan<'a>(after: &Value, report: &Applied, live: impl IntoIterator<Item = (&'a str, &'a labels::Labels)>) -> Vec<PreStep> {
    classify(after, report, live).0.into_iter().map(|(address, mode)| PreStep { address, mode }).collect()
}

/// The terminal steps around the write of `after` (see [`EditPlan`]).
pub fn plan<'a>(after: &Value, report: &Applied, live: impl IntoIterator<Item = (&'a str, &'a labels::Labels)>) -> EditPlan {
    let (gone, moved) = classify(after, report, live);
    let mut p = EditPlan::default();
    for (address, mode) in &gone {
        p.before.push(TerminalStep::Label { address: address.clone(), labels: labels::park() });
        p.after.push(match mode {
            Terminals::Detach => TerminalStep::Unkeep { address: address.clone() },
            Terminals::End => TerminalStep::Kill { address: address.clone() },
        });
    }
    for (address, (space, tab)) in moved {
        p.before.push(TerminalStep::Label { address, labels: labels::place(&space, &tab) });
    }
    for (address, space, tab) in &report.relabel {
        p.after.push(TerminalStep::Label { address: address.clone(), labels: labels::place(space, tab) });
    }
    p
}

/// Why a CAS edit loop ended without writing.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditFailure {
    /// The batch does not apply to the document at `current_version`.
    #[error("{error}")]
    Edit { error: EditError, current_version: u64 },
    #[error("conflict_exhausted: the layout kept changing")]
    ConflictExhausted { current_version: u64 },
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl EditFailure {
    /// The rea-connector.v1 error code.
    pub fn wire_code(&self) -> ErrorCode {
        match self {
            EditFailure::Edit { error, .. } => error.code.wire(),
            EditFailure::ConflictExhausted { .. } => ErrorCode::ConflictExhausted,
            EditFailure::Store(StoreError::Unavailable(_)) => ErrorCode::CoreUnavailable,
            EditFailure::Store(_) => ErrorCode::Internal,
        }
    }

    /// The rea-connector.v1 / API error code as text.
    pub fn code(&self) -> &'static str {
        self.wire_code().as_str()
    }

    /// The edit that failed (REST 409 `failing_edit`).
    pub fn failing_edit(&self) -> Option<usize> {
        match self {
            EditFailure::Edit { error, .. } => error.failing_edit,
            _ => None,
        }
    }

    /// The document version the endpoint last read (REST 409 `current_version`).
    pub fn current_version(&self) -> Option<u64> {
        match self {
            EditFailure::Edit { current_version, .. } | EditFailure::ConflictExhausted { current_version } => Some(*current_version),
            EditFailure::Store(_) => None,
        }
    }
}

/// The endpoint's terminal calls (the connector's core link; tests use a recorder).
pub trait TerminalOps {
    /// Live local terminals with their allow-listed labels (terminal.list), read once for each
    /// attempt whose batch [touches terminals](Applied::touches_terminals).
    fn live(&mut self) -> impl Future<Output = Result<Vec<(String, labels::Labels)>, StoreError>> + Send;
    /// Runs one step (its [`TerminalStep::core_call`]).
    fn step(&mut self, step: &TerminalStep) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// No live terminals and no calls: for tests and endpoints without terminals. Never use it for a
/// batch that removes or moves anything on a core with terminals.
pub struct NoTerminalOps;

impl TerminalOps for NoTerminalOps {
    async fn live(&mut self) -> Result<Vec<(String, labels::Labels)>, StoreError> {
        Ok(Vec::new())
    }
    async fn step(&mut self, _step: &TerminalStep) -> Result<(), StoreError> {
        Ok(())
    }
}

/// A successful workspace.edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edited {
    /// The version written, or the version read when nothing changed.
    pub version: u64,
    pub applied: Applied,
    /// Steps that failed after the layout was written (after-steps, and labels put back on
    /// terminals an earlier, conflicting attempt had cleared). The layout stands; audit these.
    pub after_failed: Vec<(TerminalStep, StoreError)>,
}

/// herdr.space/herdr.tab of a live terminal as they were before an attempt changed them.
fn placement_labels(l: &labels::Labels) -> labels::Labels {
    let get = |k: &str| l.get(k).cloned().unwrap_or_default();
    labels::Labels::from([(labels::SPACE.into(), get(labels::SPACE)), (labels::TAB.into(), get(labels::TAB))])
}

/// The labels to put back on a terminal whose labels an attempt changed, judged against `doc`
/// (the latest document): its place there if it is placed; else, if it was labelled for a tab
/// (or only a space) that still exists, that place; else nothing. Labels that name a space or tab
/// that is gone are never put back: the desktop would re-create it.
fn restored_labels(doc: &Value, address: &str, original: Option<&labels::Labels>) -> Option<labels::Labels> {
    if let Some(at) = herdr_app::locate_terminal(doc, address) {
        return Some(labels::place(&at.space_id, &at.tab_id));
    }
    let l = original?;
    let space = l.get(labels::SPACE).filter(|s| !s.is_empty());
    match l.get(labels::TAB).filter(|s| !s.is_empty()) {
        Some(tab) => herdr_app::tab_index(doc, tab).map(|(si, _)| labels::place(herdr_app::node_id(&herdr_app::spaces(doc)[si]), tab)),
        None => space.filter(|s| herdr_app::space_index(doc, s).is_some()).map(|s| labels::place(s, "")),
    }
}

/// Puts back the labels the before-steps changed on terminals the outcome no longer takes out of
/// the layout (`skip`: those it does), see [`restored_labels`].
async fn restore<T: TerminalOps>(ops: &mut T, touched: &BTreeMap<String, Option<labels::Labels>>, doc: &Value, skip: &BTreeSet<String>) -> Vec<(TerminalStep, StoreError)> {
    let mut failed = Vec::new();
    for (address, original) in touched {
        if skip.contains(address) {
            continue;
        }
        let Some(labels) = restored_labels(doc, address, original.as_ref()) else { continue };
        let step = TerminalStep::Label { address: address.clone(), labels };
        if let Err(e) = ops.step(&step).await {
            failed.push((step, e));
        }
    }
    failed
}

/// The endpoint's workspace.edit loop, at most 3 attempts:
/// 1. doc.get; apply the batch to the fresh value (a re-apply of the same intent after a conflict);
/// 2. when it [touches terminals](Applied::touches_terminals): read the live labels, [`plan`],
///    run the `before` steps (labels only);
/// 3. doc.set at the version read; on `conflict` go back to 1;
/// 4. after a successful write: run the `after` steps (keep=false, kill, relabel of moved
///    terminals) and put back labels an earlier attempt changed that this one did not need.
///
/// Whenever it ends without writing (an edit fails on the fresh document, a store or terminal call
/// fails, 3 conflicts), labels the attempts changed are put back: the place each terminal has in
/// the latest document, or the place it was labelled for if that still exists (never a space or
/// tab that is gone). Nothing irreversible ran. A doc.set failure other than
/// `conflict` or `unavailable` may have written, so labels are left as they are then.
pub async fn edit_with_retries<S, T>(store: &mut S, ops: &mut T, edits: &[WorkspaceEdit]) -> Result<Edited, EditFailure>
where
    S: DocStore + Send,
    T: TerminalOps + Send,
{
    // Address → its herdr.space/herdr.tab before any attempt changed them (None: not live).
    let mut touched: BTreeMap<String, Option<labels::Labels>> = BTreeMap::new();
    let none = BTreeSet::new();
    let mut last: Option<(Value, u64)> = None;
    for _ in 0..limits::EDIT_CAS_ATTEMPTS {
        let (value, version) = match store.get().await {
            Ok(v) => v,
            Err(e) => {
                if let Some((doc, _)) = &last {
                    restore(ops, &touched, doc, &none).await;
                }
                return Err(e.into());
            }
        };
        let mut next = value.clone();
        let report = match apply(&mut next, edits) {
            Ok(r) => r,
            Err(error) => {
                restore(ops, &touched, &value, &none).await;
                return Err(EditFailure::Edit { error, current_version: version });
            }
        };
        if !report.changed {
            let after_failed = restore(ops, &touched, &value, &none).await;
            return Ok(Edited { version, applied: report, after_failed });
        }
        let plan = if report.touches_terminals() {
            let live = match ops.live().await {
                Ok(l) => l,
                Err(e) => {
                    restore(ops, &touched, &value, &none).await;
                    return Err(e.into());
                }
            };
            let p = plan(&next, &report, live.iter().map(|(a, l)| (a.as_str(), l)));
            for step in &p.before {
                touched.entry(step.address().to_owned()).or_insert_with(|| live.iter().find(|(a, _)| a == step.address()).map(|(_, l)| placement_labels(l)));
            }
            p
        } else {
            EditPlan::default()
        };
        for step in &plan.before {
            if let Err(e) = ops.step(step).await {
                restore(ops, &touched, &value, &none).await;
                return Err(e.into());
            }
        }
        match store.set(version, &next).await {
            Ok(v) => {
                let current: BTreeSet<String> = plan.before.iter().map(|s| s.address().to_owned()).collect();
                let mut after_failed = restore(ops, &touched, &next, &current).await;
                for step in &plan.after {
                    if let Err(e) = ops.step(step).await {
                        after_failed.push((step.clone(), e));
                    }
                }
                return Ok(Edited { version: v, applied: report, after_failed });
            }
            Err(StoreError::Conflict) => last = Some((value, version)),
            Err(e @ StoreError::Unavailable(_)) => {
                restore(ops, &touched, &value, &none).await;
                return Err(e.into());
            }
            Err(e) => return Err(e.into()),
        }
    }
    // Put labels back against the freshest document there is.
    let (doc, version) = match store.get().await {
        Ok(fresh) => fresh,
        Err(_) => last.unwrap_or((Value::Null, 0)),
    };
    restore(ops, &touched, &doc, &none).await;
    Err(EditFailure::ConflictExhausted { current_version: version })
}

/// The placement step of terminal.start (CAS, at most 3 attempts).
pub async fn place_with_retries<S: DocStore + Send>(store: &mut S, place: &Place, address: &str) -> Result<(u64, Outcome), EditFailure> {
    let mut version = 0;
    for _ in 0..limits::EDIT_CAS_ATTEMPTS {
        let (value, v) = store.get().await?;
        version = v;
        let mut next = value;
        let outcome = apply_place(&mut next, place, address).map_err(|error| EditFailure::Edit { error, current_version: v })?;
        if outcome == Outcome::Noop {
            return Ok((v, outcome));
        }
        match store.set(v, &next).await {
            Ok(written) => return Ok((written, outcome)),
            Err(StoreError::Conflict) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(EditFailure::ConflictExhausted { current_version: version })
}
