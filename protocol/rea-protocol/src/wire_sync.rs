//! rea-sync.v1 (contract client_sync_api REALTIME) and the /api/v2 bodies that turn into ops.
//!
//! The Hub sends a snapshot first, then events totally ordered by `(epoch, seq)`; a client drops
//! any event at or below the last seq it applied and resyncs on a gap or an epoch change.
//! `epoch` is a string (a random per-process token): it never loses precision in JavaScript.
//! Client → Hub messages and request bodies refuse unknown fields; Hub → client types are lenient.

use crate::edits::{Place, WorkspaceEdit};
use crate::wire_connector::{AnswerAction, Foreground, PrefChange, StartKind, Status, TerminalFacts};
use crate::{ids, labels, sanitize};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// WebSocket close codes of the sync stream.
pub mod close {
    pub const AUTH: u16 = 4401;
    pub const FORBIDDEN: u16 = 4403;
    pub const TOO_LARGE: u16 = 4413;
    pub const RATE: u16 = 4429;
    pub const GOING_AWAY: u16 = 1001;
}

pub const SCHEMA: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    Machines,
    Devices,
    Workspaces,
    Terminals,
    Leases,
    Inbox,
    Prefs,
    Pairing,
    Sync,
}

impl Topic {
    pub const ALL: [Topic; 9] = [Topic::Machines, Topic::Devices, Topic::Workspaces, Topic::Terminals, Topic::Leases, Topic::Inbox, Topic::Prefs, Topic::Pairing, Topic::Sync];

    pub fn as_str(self) -> &'static str {
        match self {
            Topic::Machines => "machines",
            Topic::Devices => "devices",
            Topic::Workspaces => "workspaces",
            Topic::Terminals => "terminals",
            Topic::Leases => "leases",
            Topic::Inbox => "inbox",
            Topic::Prefs => "prefs",
            Topic::Pairing => "pairing",
            Topic::Sync => "sync",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub epoch: String,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subscribe {
    pub since: Option<Cursor>,
    pub topics: Vec<Topic>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

/// Client → Hub.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClientMsg {
    #[serde(rename = "subscribe")]
    Subscribe(Subscribe),
    #[serde(rename = "ping")]
    Ping(Empty),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubInfo {
    pub hub_id: String,
    pub name: String,
    pub version: String,
    pub connectors_enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    HubContainer,
    Desktop,
    Server,
    NasHost,
    SshServer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    HubCore,
    HubSsh,
    Connector,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineState {
    Online,
    Offline,
    Connecting,
    NeedsLogin,
    Unreachable,
    IdentityConflict,
    Revoked,
    NoRoute,
    PendingReview,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootView {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub machine_id: String,
    pub display_name: String,
    pub role: Role,
    pub route: Route,
    pub core_id: Option<String>,
    pub core_name: Option<String>,
    pub core_version: Option<String>,
    pub os: Option<String>,
    pub arch: Option<String>,
    pub hostname: Option<String>,
    pub owner_device: Option<String>,
    pub state: MachineState,
    pub state_since: Option<u64>,
    pub why: Option<String>,
    pub last_seen: Option<u64>,
    pub capabilities: Value,
    pub roots: Vec<RootView>,
    pub reviewed: bool,
    pub lease_enforced: bool,
    pub app_version: Option<String>,
    pub rev: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub device_id: String,
    pub kind: String,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub app_version: String,
    pub connector_version: String,
    pub key_store: String,
    pub pubkey_fpr: String,
    pub scopes: Vec<String>,
    pub created: u64,
    pub approved: u64,
    pub last_seen: Option<u64>,
    pub last_ip: String,
    pub online: bool,
    pub expires: u64,
    pub key_rotated: Option<u64>,
    pub revoked: Option<u64>,
    pub revoked_reason: Option<String>,
    pub machine_id: Option<String>,
    pub rev: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSummary {
    pub core_id: String,
    pub version: u64,
    pub stale: bool,
    pub editable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HolderKindView {
    Remote,
    Desktop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseHolder {
    pub label: String,
    pub kind: HolderKindView,
    /// The receiving client holds it.
    pub you: bool,
}

/// The lease as a client sees it (TerminalView.lease, rea-terminal.v2 hello/control).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseInfo {
    pub holder: Option<LeaseHolder>,
    pub epoch: Option<u64>,
    /// False on machines whose desktop does not follow rea.control ("Shared input").
    pub enforced: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalView {
    /// `<core_id>/<address>`.
    #[serde(rename = "ref")]
    pub terminal_ref: String,
    pub machine_id: String,
    pub core_id: String,
    pub address: String,
    pub name: Option<String>,
    pub state: String,
    pub pid: Option<u32>,
    pub created_ms: u64,
    pub cwd: String,
    pub title: String,
    pub argv0: Option<String>,
    pub foreground: Option<Foreground>,
    pub status: Option<Status>,
    pub status_ms: Option<u64>,
    pub turn: u64,
    pub reported: bool,
    pub labels: labels::Labels,
    pub space_id: Option<String>,
    pub tab_id: Option<String>,
    pub pane_id: Option<String>,
    pub cols: u16,
    pub rows: u16,
    pub reason: Option<String>,
    pub exit_code: Option<i64>,
    pub lease: LeaseInfo,
}

impl TerminalView {
    /// A view of a connector-reported terminal on `machine_id`, placed as the machine's
    /// `herdr-app` says. Every display string is sanitized and capped again and the labels are
    /// allow-listed again ([`TerminalFacts::sanitized`]): the Hub never relies on the connector
    /// having done it.
    pub fn from_facts(f: &TerminalFacts, machine_id: &str, core_id: &str, layout: &Value, lease: LeaseInfo) -> TerminalView {
        let f = &f.sanitized();
        let at = crate::herdr_app::locate_terminal(layout, &f.address);
        TerminalView {
            terminal_ref: format!("{core_id}/{}", f.address),
            machine_id: machine_id.into(),
            core_id: core_id.into(),
            address: f.address.clone(),
            name: f.name.clone(),
            state: f.state.clone(),
            pid: f.pid,
            created_ms: f.created_ms,
            cwd: f.cwd.clone(),
            title: f.title.clone(),
            argv0: f.argv0.clone(),
            foreground: f.foreground.clone(),
            status: f.status.clone(),
            status_ms: f.status_ms,
            turn: f.turn,
            reported: f.reported,
            labels: f.labels.clone(),
            space_id: at.as_ref().map(|l| l.space_id.clone()),
            tab_id: at.as_ref().map(|l| l.tab_id.clone()),
            pane_id: at.map(|l| l.pane_id),
            cols: f.cols,
            rows: f.rows,
            reason: f.reason.clone(),
            exit_code: f.exit_code,
            lease,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InboxKind {
    Permission,
    Question,
    Auth,
    Error,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxItem {
    pub id: String,
    #[serde(rename = "ref")]
    pub terminal_ref: String,
    pub machine_id: String,
    pub space_id: Option<String>,
    pub app: Option<String>,
    pub kind: InboxKind,
    pub msg: String,
    pub title: String,
    pub since: u64,
    pub turn: u64,
    pub actions: Vec<String>,
}

/// `'ib' + hex(SHA-256(core_id + '/' + address + '@' + status_ms)[0..16])`.
pub fn inbox_id(core_id: &str, address: &str, status_ms: u64) -> String {
    format!("ib{}", ids::hex_encode(&ids::sha256(format!("{core_id}/{address}@{status_ms}").as_bytes())[..16]))
}

/// What, if anything, a terminal needs from the person: blocked (with its kind), error, or done
/// with an unseen turn (`herdr.seen` < turn; no label counts as 0). Only a live terminal needs
/// anything: a finished or lost one keeps its last report, but there is nothing left to answer.
pub fn inbox_kind(f: &TerminalFacts) -> Option<InboxKind> {
    if f.state != "live" {
        return None;
    }
    let s = f.status.as_ref()?;
    match s.state.as_str() {
        "blocked" => Some(match s.kind.as_deref() {
            Some("permission") => InboxKind::Permission,
            Some("auth") => InboxKind::Auth,
            _ => InboxKind::Question,
        }),
        "error" => Some(InboxKind::Error),
        "done" if labels::seen(&f.labels).unwrap_or(0) < f.turn => Some(InboxKind::Done),
        _ => None,
    }
}

/// The inbox item for a terminal. Actions (M08 slice S11): `open` always; `mark_seen` where it
/// clears the item, a `done` turn not seen yet (a blocked prompt or an error stays until the
/// agent's own report changes, on the desktop as here, so a Mark seen there would change
/// nothing); `approve` and `deny` only for a blocked prompt a verified adapter answers. Never an
/// "Always" action.
pub fn inbox_item(f: &TerminalFacts, machine_id: &str, core_id: &str, space_id: Option<&str>, verified_adapter: bool) -> Option<InboxItem> {
    let kind = inbox_kind(f)?;
    let s = f.status.as_ref()?;
    let since = f.status_ms.unwrap_or(0);
    let mut actions = vec!["open".to_owned()];
    if kind == InboxKind::Done {
        actions.push("mark_seen".to_owned());
    }
    // Every blocked kind (permission, question, auth) when a verified adapter matched it; the
    // adapter match (app, version range, 7501 kind) is the caller's `verified_adapter` (PR-13).
    if verified_adapter && matches!(kind, InboxKind::Permission | InboxKind::Question | InboxKind::Auth) {
        actions.extend(["approve".to_owned(), "deny".to_owned()]);
    }
    Some(InboxItem {
        id: inbox_id(core_id, &f.address, since),
        terminal_ref: format!("{core_id}/{}", f.address),
        machine_id: machine_id.into(),
        space_id: space_id.map(Into::into),
        app: s.app.clone(),
        kind,
        msg: sanitize::msg(s.msg.as_deref().unwrap_or("")),
        title: s.title.clone().unwrap_or_else(|| f.title.clone()),
        since,
        turn: f.turn,
        actions,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseView {
    #[serde(rename = "ref")]
    pub terminal_ref: String,
    pub holder: Option<LeaseHolder>,
    pub epoch: Option<u64>,
    pub enforced: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PrefsState {
    pub values: Map<String, Value>,
    pub revs: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingWindowView {
    pub window_id: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PairingState {
    pub window: Option<PairingWindowView>,
    pub requests: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub schema: u32,
    pub epoch: String,
    pub seq: u64,
    pub server_time_ms: u64,
    pub hub: HubInfo,
    pub machines: Vec<Machine>,
    pub devices: Vec<Device>,
    pub workspaces: BTreeMap<String, WorkspaceSummary>,
    pub terminals: Vec<TerminalView>,
    pub leases: Vec<LeaseView>,
    pub inbox: Vec<InboxItem>,
    pub prefs: PrefsState,
    pub pairing: PairingState,
    pub sync: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventOp {
    Upsert,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub epoch: String,
    pub seq: u64,
    pub ts: u64,
    pub topic: Topic,
    pub op: EventOp,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResyncReason {
    Gap,
    Epoch,
    Overflow,
    Schema,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resync {
    pub reason: ResyncReason,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heartbeat {
    pub epoch: String,
    pub seq: u64,
}

/// Hub → client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HubMsg {
    #[serde(rename = "snapshot")]
    Snapshot(Box<Snapshot>),
    #[serde(rename = "event")]
    Event(Event),
    #[serde(rename = "resync")]
    Resync(Resync),
    #[serde(rename = "heartbeat")]
    Heartbeat(Heartbeat),
}

/// The client's cursor rule: what to do with one incoming event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorStep {
    Apply,
    /// At or below the last applied seq: drop it.
    Drop,
    /// A gap or another epoch: ask for a snapshot.
    Resync,
}

pub fn cursor_step(last: &Cursor, epoch: &str, seq: u64) -> CursorStep {
    if epoch != last.epoch {
        CursorStep::Resync
    } else if seq <= last.seq {
        CursorStep::Drop
    } else if seq == last.seq + 1 {
        CursorStep::Apply
    } else {
        CursorStep::Resync
    }
}

/// The cursor rule for a subscription to only some topics: `seq` is the Hub's global sequence,
/// so the events of the other topics leave gaps that are not losses (one socket delivers in
/// order; the Hub itself sends `resync` whenever it drops anything). Another epoch still resyncs
/// and a seq at or below the last one is still dropped. A client that subscribes to every topic
/// uses [`cursor_step`].
pub fn cursor_step_filtered(last: &Cursor, epoch: &str, seq: u64) -> CursorStep {
    if epoch != last.epoch {
        CursorStep::Resync
    } else if seq <= last.seq {
        CursorStep::Drop
    } else {
        CursorStep::Apply
    }
}

// ---- preferences ------------------------------------------------------------------------------

/// The only keys accepted from settings.json.
pub const PREFS_FROM_SETTINGS: [&str; 13] = [
    "theme",
    "appearance",
    "colors",
    "font",
    "font_weight",
    "font_weight_bold",
    "font_ligatures",
    "terminal_line_height",
    "terminal_cell_width",
    "ui_font",
    "copy_on_select",
    "pane_scrollbars",
    "minimum_contrast",
];
/// Hub-only: a JSON array of `<machine_id>:<space_id>`.
pub const PREF_FAVORITES: &str = "favorites";
/// Never synced (settings.json keys).
pub const PREFS_DEVICE_LOCAL: [&str; 8] = ["zoom", "core", "font_size", "sounds", "option_as_alt", "terminal_scroll_speed", "telemetry", "clipboard_write"];
/// Never synced (whole files of the app home).
pub const PREFS_DEVICE_LOCAL_FILES: [&str; 4] = ["view.json", "window.json", "layouts", "keys.json"];

pub fn is_synced_pref(key: &str) -> bool {
    PREFS_FROM_SETTINGS.contains(&key) || key == PREF_FAVORITES
}

/// Validates a favorites value.
pub fn check_favorites(v: &Value) -> bool {
    v.as_array().is_some_and(|a| a.len() <= 500 && a.iter().all(|x| x.as_str().and_then(ids::parse_space_ref).is_some()))
}

// ---- /api/v2 bodies that become ops ------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceOpsRequest {
    pub op_id: String,
    pub issued_at: u64,
    #[serde(default)]
    pub base_version: Option<u64>,
    pub edits: Vec<WorkspaceEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceOpsResult {
    pub applied_version: u64,
    pub results: Vec<crate::edits::EditResult>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceSource {
    Live,
    Cache,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceResponse {
    pub machine_id: String,
    pub core_id: String,
    pub doc: String,
    pub version: u64,
    pub value: Value,
    pub editable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_reason: Option<String>,
    pub source: WorkspaceSource,
    pub stale: bool,
    pub fetched_ms: u64,
}

/// The ETag of a workspace: `"<core_id>:<version>"` (quotes included).
pub fn workspace_etag(core_id: &str, version: u64) -> String {
    format!("\"{core_id}:{version}\"")
}

impl WorkspaceResponse {
    /// The ETag of this answer: `"<core_id>:<version>"` for a live, editable document, else
    /// `"<core_id>:<version>:<source>:<read_only_reason>"`. Whether the document may be edited
    /// and where it came from change without a new version (a desktop turns layout edits off, the
    /// Hub falls back to its cache), so they are part of the tag: a client holding the editable
    /// answer never gets a 304 for the read-only one (review S8).
    pub fn etag(&self) -> String {
        if self.editable && self.source == WorkspaceSource::Live {
            return workspace_etag(&self.core_id, self.version);
        }
        let source = match self.source {
            WorkspaceSource::Live => "live",
            WorkspaceSource::Cache => "cache",
        };
        let reason = self.read_only_reason.as_deref().unwrap_or(if self.editable { "e" } else { "ro" });
        format!("\"{}:{}:{source}:{reason}\"", self.core_id, self.version)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalStartRequest {
    pub op_id: String,
    pub issued_at: u64,
    pub client_id: String,
    pub kind: StartKind,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub task: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    pub cols: u16,
    pub rows: u16,
    pub place: Place,
}

impl TerminalStartRequest {
    /// The op params the Hub forwards (the connector validates them again).
    pub fn params(&self) -> crate::wire_connector::TerminalStartParams {
        crate::wire_connector::TerminalStartParams {
            kind: self.kind,
            agent_id: self.agent_id.clone(),
            task: self.task.clone(),
            cwd: self.cwd.clone(),
            name: self.name.clone(),
            cols: self.cols,
            rows: self.rows,
            place: self.place.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LeaseAction {
    Take,
    Release,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseRequest {
    pub action: LeaseAction,
    pub client_id: String,
    pub op_id: String,
    pub issued_at: u64,
    #[serde(default)]
    pub epoch: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboxAnswerRequest {
    pub op_id: String,
    pub issued_at: u64,
    pub client_id: String,
    pub action: AnswerAction,
    pub epoch: u64,
    pub turn: u64,
    pub status_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefsPatch {
    pub op_id: String,
    pub changes: Vec<PrefChange>,
}

/// Errors keep the v1 shape `{error:{code, message, ...}}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    pub error: ApiErrorBody,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn subscribe_is_strict_and_events_round_trip() {
        let m: ClientMsg = serde_json::from_value(json!({"type": "subscribe", "since": {"epoch": "e1", "seq": 4}, "topics": ["machines", "terminals"]})).unwrap();
        assert!(matches!(m, ClientMsg::Subscribe(ref s) if s.topics == vec![Topic::Machines, Topic::Terminals]));
        assert!(serde_json::from_value::<ClientMsg>(json!({"type": "subscribe", "since": null, "topics": ["secrets"]})).is_err());
        assert!(serde_json::from_value::<ClientMsg>(json!({"type": "subscribe", "since": null, "topics": [], "admin": true})).is_err());
        let e = HubMsg::Event(Event { epoch: "e1".into(), seq: 5, ts: 9, topic: Topic::Workspaces, op: EventOp::Upsert, key: "mc_x".into(), rev: None, value: Some(json!({"version": 3})) });
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v, json!({"type": "event", "epoch": "e1", "seq": 5, "ts": 9, "topic": "workspaces", "op": "upsert", "key": "mc_x", "value": {"version": 3}}));
        assert_eq!(serde_json::from_value::<HubMsg>(v).unwrap(), e);
    }

    #[test]
    fn the_cursor_rule() {
        let c = Cursor { epoch: "e".into(), seq: 10 };
        assert_eq!(cursor_step(&c, "e", 11), CursorStep::Apply);
        assert_eq!(cursor_step(&c, "e", 10), CursorStep::Drop);
        assert_eq!(cursor_step(&c, "e", 3), CursorStep::Drop);
        assert_eq!(cursor_step(&c, "e", 12), CursorStep::Resync);
        assert_eq!(cursor_step(&c, "f", 11), CursorStep::Resync);
        // A topic-filtered stream: gaps are other topics' events, not losses.
        assert_eq!(cursor_step_filtered(&c, "e", 15), CursorStep::Apply);
        assert_eq!(cursor_step_filtered(&c, "e", 10), CursorStep::Drop);
        assert_eq!(cursor_step_filtered(&c, "f", 11), CursorStep::Resync);
        assert_eq!(Topic::ALL.len(), 9);
        for t in Topic::ALL {
            assert_eq!(serde_json::to_value(t).unwrap(), json!(t.as_str()));
        }
    }

    fn facts(state: &str, kind: Option<&str>, turn: u64, seen: Option<&str>) -> TerminalFacts {
        let mut l = labels::Labels::new();
        if let Some(s) = seen {
            l.insert(labels::SEEN.into(), s.into());
        }
        TerminalFacts {
            address: "t4".into(),
            name: None,
            state: "live".into(),
            pid: Some(1),
            created_ms: 1,
            cwd: "/".into(),
            title: "term".into(),
            argv0: None,
            foreground: None,
            status: Some(Status { state: state.into(), kind: kind.map(Into::into), app: Some("claude".into()), msg: Some("Allow?".into()), title: None, progress: None }),
            status_ms: Some(77),
            turn,
            reported: true,
            keep: true,
            cols: 80,
            rows: 24,
            reason: None,
            exit_code: None,
            labels: l,
        }
    }

    #[test]
    fn inbox_derivation() {
        assert_eq!(inbox_kind(&facts("blocked", Some("permission"), 1, None)), Some(InboxKind::Permission));
        assert_eq!(inbox_kind(&facts("blocked", None, 1, None)), Some(InboxKind::Question));
        assert_eq!(inbox_kind(&facts("error", None, 1, None)), Some(InboxKind::Error));
        assert_eq!(inbox_kind(&facts("done", None, 3, Some("2"))), Some(InboxKind::Done));
        assert_eq!(inbox_kind(&facts("done", None, 3, Some("3"))), None);
        assert_eq!(inbox_kind(&facts("working", None, 3, None)), None);
        let core = "0123456789abcdef0123456789abcdef";
        let item = inbox_item(&facts("blocked", Some("permission"), 1, None), "mc_x", core, Some("sp1"), false).unwrap();
        assert_eq!(item.actions, vec!["open"], "no approve without a verified adapter; Mark seen would not clear a prompt");
        assert_eq!(inbox_item(&facts("done", None, 3, Some("2")), "mc_x", core, None, true).unwrap().actions, vec!["open", "mark_seen"], "done: Mark seen clears it, never an answer");
        assert_eq!(inbox_item(&facts("error", None, 3, None), "mc_x", core, None, false).unwrap().actions, vec!["open"]);
        // S11: no label is turn 0 seen; a turn-0 done (never worked) is nothing new.
        assert_eq!(inbox_kind(&facts("done", None, 1, None)), Some(InboxKind::Done));
        assert_eq!(inbox_kind(&facts("done", None, 0, None)), None);
        // Only live terminals: a finished one keeps its last report, with nothing to answer.
        for state in ["finished", "lost"] {
            let mut f = facts("blocked", Some("permission"), 1, None);
            f.state = state.into();
            assert_eq!(inbox_kind(&f), None, "{state}");
        }
        // No action of any item is ever an "Always".
        for k in ["blocked", "error", "done"] {
            assert!(inbox_item(&facts(k, Some("permission"), 3, None), "mc_x", core, None, true).unwrap().actions.iter().all(|a| ["open", "mark_seen", "approve", "deny"].contains(&a.as_str())));
        }
        assert_eq!(item.id, inbox_id(core, "t4", 77));
        assert_eq!(item.id.len(), 34);
        assert!(inbox_item(&facts("blocked", Some("permission"), 1, None), "mc_x", core, None, true).unwrap().actions.contains(&"approve".to_owned()));
        // PR-13: an auth prompt with a verified adapter is answerable too; done and error never are.
        assert!(inbox_item(&facts("blocked", Some("auth"), 1, None), "mc_x", core, None, true).unwrap().actions.contains(&"deny".to_owned()));
        assert!(!inbox_item(&facts("error", None, 1, None), "mc_x", core, None, true).unwrap().actions.contains(&"approve".to_owned()));
    }

    #[test]
    fn prefs_allow_list() {
        assert!(is_synced_pref("theme") && is_synced_pref("favorites"));
        assert!(!is_synced_pref("zoom") && !is_synced_pref("font_size") && !is_synced_pref("keys.json"));
        // PR-14: every never-synced key of the contract is listed, and none is synced.
        assert!(PREFS_DEVICE_LOCAL.contains(&"clipboard_write"));
        assert!(PREFS_DEVICE_LOCAL.iter().chain(PREFS_DEVICE_LOCAL_FILES.iter()).all(|k| !is_synced_pref(k)));
        let m = ids::encode_id(ids::IdKind::Machine, [3; 16]);
        assert!(check_favorites(&json!([format!("{m}:sp1")])));
        assert!(!check_favorites(&json!(["sp1"])));
    }

    #[test]
    fn request_bodies_refuse_unknown_fields() {
        let ok = json!({"op_id": "op_00000000000000000000000001", "issued_at": 1, "base_version": null, "edits": [{"op": "tab.rename", "tab_id": "tb1", "name": "x"}]});
        assert!(serde_json::from_value::<WorkspaceOpsRequest>(ok.clone()).is_ok());
        let mut bad = ok;
        bad["value"] = json!({"spaces": []});
        assert!(serde_json::from_value::<WorkspaceOpsRequest>(bad).is_err(), "never a whole document");
        assert_eq!(workspace_etag("ab", 3), "\"ab:3\"");
        let mut w = WorkspaceResponse { machine_id: "mc".into(), core_id: "ab".into(), doc: "herdr-app".into(), version: 3, value: Value::Null, editable: true, read_only_reason: None, source: WorkspaceSource::Live, stale: false, fetched_ms: 0 };
        assert_eq!(w.etag(), "\"ab:3\"");
        (w.editable, w.read_only_reason) = (false, Some("capability_disabled".into()));
        assert_eq!(w.etag(), "\"ab:3:live:capability_disabled\"", "read-only at the same version: another tag");
        (w.source, w.stale, w.read_only_reason) = (WorkspaceSource::Cache, true, Some("machine_offline".into()));
        assert_eq!(w.etag(), "\"ab:3:cache:machine_offline\"");
        let e = ApiError { error: ApiErrorBody { code: "conflict".into(), message: None, extra: Map::from_iter([("current_version".to_owned(), json!(4))]) } };
        assert_eq!(serde_json::to_value(e).unwrap(), json!({"error": {"code": "conflict", "current_version": 4}}));
    }
}
