//! rea-connector.v1 (contract connector_protocol): the outbound WSS link between a desktop's
//! connector and the Hub.
//!
//! Text frames carry exactly one JSON object `{t:<type>, ...}`; [`HubMsg`] is what the Hub sends,
//! [`ConnectorMsg`] what the connector sends. Every message type refuses unknown fields. Binary
//! frames are `[u32 LE stream_id][u8 kind][payload <= 64 KiB]`, kind 0 (DATA) only.
//!
//! Requests carry an op name and params; [`Request::parse_op`] is the allow-list: an unknown op,
//! an unknown param, a non-canonical address or an out-of-range value is refused before anything
//! touches the core. Results are typed ([`OpResult`]; files and git results stay raw), and errors
//! of workspace.edit carry `failing_edit` and `current_version` ([`ErrorBody`]).
//!
//! Each side normalizes what it receives before using it: the Hub runs
//! [`ConnectorMsg::normalize_inbound`] (hello checked, addresses canonical, display text
//! sanitized and labels allow-listed again), the connector [`HubMsg::normalize_inbound`]
//! (registry names sanitized before the desktop sees them).

use crate::edits::{EditFailure, EditResult, Place, WorkspaceEdit};
use crate::lease::HolderView;
use crate::paths::check_path;
use crate::{ids, labels, limits, paths, sanitize};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// WebSocket close codes of the link.
pub mod close {
    pub const NORMAL: u16 = 1000;
    pub const GOING_AWAY: u16 = 1001;
    /// The Hub asks the connector to reconnect now (S7): the core behind the link reported another
    /// core id mid-session; the next `hello` is answered with `hold` until the owner rebinds (or
    /// 4409 if that core is another machine's). The connector's normal backoff applies.
    pub const RESTART: u16 = 1012;
    pub const BAD_MESSAGE: u16 = 4400;
    pub const AUTH: u16 = 4401;
    pub const REVOKED: u16 = 4403;
    pub const DISABLED: u16 = 4404;
    pub const HEARTBEAT: u16 = 4408;
    /// Identity conflict or superseded.
    pub const CONFLICT: u16 = 4409;
    pub const TOO_LARGE: u16 = 4413;
    pub const UPGRADE_REQUIRED: u16 = 4426;
    pub const RATE: u16 = 4429;
}

/// The fixed reason strings of the link (close frames, `hold`, `bye`, status errors), so the Hub
/// and the connector spell them the same way (review finding PR-12). `Reason.reason` stays free
/// text on the wire; these are the values both ends write and compare.
pub mod reason {
    // 4401 close reasons.
    pub const BAD_SIGNATURE: &str = "bad_signature";
    pub const UNKNOWN_DEVICE: &str = "unknown_device";
    pub const CREDENTIAL_EXPIRED: &str = "credential_expired";
    /// The connector's own 4401 when the Hub's challenge or welcome does not verify against the
    /// pinned Hub key; also status.json `error.code`.
    pub const SERVER_IDENTITY_CHANGED: &str = "server_identity_changed";
    // 4403.
    pub const REVOKED: &str = "revoked";
    // 4409 close reasons.
    pub const SUPERSEDED: &str = "superseded";
    pub const IDENTITY_CONFLICT: &str = "identity_conflict";
    // 4426.
    pub const UPGRADE_REQUIRED: &str = "protocol upgrade required";
    // `hold` reasons.
    pub const CORE_IDENTITY_CHANGED: &str = "core_identity_changed";
    // `bye` reasons (connector → Hub).
    pub const BYE_REMOTE_ACCESS_OFF: &str = "remote_access_off";
    pub const BYE_STOP: &str = "stop";
    pub const BYE_SIGNAL: &str = "signal";
    pub const BYE_REVOKED: &str = "revoked";
    pub const BYE_RESTART: &str = "restart";
}

/// The only binary kind of v1.
pub const KIND_DATA: u8 = 0;
const BIN_HEADER: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    #[error("bad message: {0}")]
    Bad(String),
    #[error("message too large")]
    TooLarge,
}

impl WireError {
    /// The close code a link uses for it.
    pub fn close_code(&self) -> u16 {
        match self {
            WireError::Bad(_) => close::BAD_MESSAGE,
            WireError::TooLarge => close::TOO_LARGE,
        }
    }
}

/// `[u32 LE stream_id][u8 0][payload]`.
pub fn encode_data(stream_id: u32, payload: &[u8]) -> Result<Vec<u8>, WireError> {
    if payload.len() > limits::CONNECTOR_MAX_BINARY {
        return Err(WireError::TooLarge);
    }
    let mut out = Vec::with_capacity(BIN_HEADER + payload.len());
    out.extend_from_slice(&stream_id.to_le_bytes());
    out.push(KIND_DATA);
    out.extend_from_slice(payload);
    Ok(out)
}

/// Decodes a binary frame; any kind other than DATA is a bad message (close 4400).
pub fn decode_data(frame: &[u8]) -> Result<(u32, &[u8]), WireError> {
    if frame.len() < BIN_HEADER {
        return Err(WireError::Bad("short binary frame".into()));
    }
    if frame[4] != KIND_DATA {
        return Err(WireError::Bad(format!("binary kind {}", frame[4])));
    }
    let payload = &frame[BIN_HEADER..];
    if payload.len() > limits::CONNECTOR_MAX_BINARY {
        return Err(WireError::TooLarge);
    }
    Ok((u32::from_le_bytes(frame[..4].try_into().expect("4 bytes")), payload))
}

/// Parses one text frame under the link's current size limit.
///
/// The size check here runs on text the WebSocket layer already buffered, so every consumer must
/// also cap the socket itself (review finding PR-31): `max_message_size` and `max_frame_size` set
/// to [`limits::CONNECTOR_MAX_TEXT`] (the connector does), and the Hub to
/// [`limits::CONNECTOR_PREAUTH_MAX_TEXT`] until the link is authenticated.
pub fn parse_text<T: for<'de> Deserialize<'de>>(text: &str, max: usize) -> Result<T, WireError> {
    if text.len() > max {
        return Err(WireError::TooLarge);
    }
    serde_json::from_str(text).map_err(|e| WireError::Bad(e.to_string()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ts {
    pub ts: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    pub reason: String,
}

// ---- authentication -----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthChallenge {
    pub v: u32,
    pub hub_id: String,
    /// b64u of 32 random bytes.
    pub hub_nonce: String,
    pub ts: u64,
    pub hub_sig: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthProof {
    pub device_id: String,
    pub device_nonce: String,
    pub ts: u64,
    pub sig: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkLimits {
    pub max_text: u64,
    pub max_binary: u64,
    pub max_streams: u32,
    pub max_inflight: u32,
}

impl Default for LinkLimits {
    fn default() -> Self {
        LinkLimits {
            max_text: limits::CONNECTOR_MAX_TEXT as u64,
            max_binary: limits::CONNECTOR_MAX_BINARY as u64,
            max_streams: limits::CONNECTOR_MAX_STREAMS,
            max_inflight: limits::CONNECTOR_MAX_INFLIGHT,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    /// `cs_` + 26.
    pub session_id: String,
    pub machine_id: String,
    pub hub_epoch: String,
    pub server_time_ms: u64,
    pub heartbeat_ms: u64,
    pub limits: LinkLimits,
    pub hub_sig2: String,
}

// ---- hello ----------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Linux,
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyStore {
    Credman,
    SecretService,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelloCore {
    pub id: String,
    pub name: String,
    pub version: String,
    pub generation: u64,
    pub session: String,
    pub features: Vec<String>,
    pub keeps_running_after_logout: Option<bool>,
}

/// What the local policy allows remote clients to do (default-deny except view and layout_edit).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    pub view: bool,
    pub layout_edit: bool,
    pub control: bool,
    pub start: bool,
    pub end: bool,
    pub files: bool,
    pub git: bool,
    pub agent_answer: bool,
    /// S14 narrowing (2026-11-28): git writes (stage, unstage, commit, worktree add, which also
    /// creates a branch) need this besides `git`; reads (status, diff, branch and worktree lists)
    /// need `git` only. Default off; a policy or hello without the key means off, and it is left
    /// out of the JSON while off, so a Hub from before it still reads the hello.
    #[serde(default, skip_serializing_if = "is_false")]
    pub git_write: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Default for Capabilities {
    /// The policy written at pairing (pairing_flow 6).
    fn default() -> Self {
        Capabilities { view: true, layout_edit: true, control: false, start: false, end: false, files: false, git: false, agent_answer: false, git_write: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    View,
    LayoutEdit,
    Control,
    Start,
    End,
    Files,
    Git,
    AgentAnswer,
    GitWrite,
}

impl Capabilities {
    pub fn allows(&self, c: Capability) -> bool {
        match c {
            Capability::View => self.view,
            Capability::LayoutEdit => self.layout_edit,
            Capability::Control => self.control,
            Capability::Start => self.start,
            Capability::End => self.end,
            Capability::Files => self.files,
            Capability::Git => self.git,
            Capability::AgentAnswer => self.agent_answer,
            Capability::GitWrite => self.git_write,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    pub id: String,
    pub label: String,
    pub path: String,
}

/// The policy as the Hub sees it (hello, policy.changed).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub remote_access: bool,
    pub capabilities: Capabilities,
    pub roots: Vec<Root>,
    pub start_roots: Vec<String>,
    /// S14 narrowing review F9: the shared folders no Files write goes into, by root id, with why
    /// (one in a dot-folder of the home folder, in AppData, or under the home folder while the
    /// connector could not look at every dotfile link): the Hub's `files/roots` answers it and the
    /// web disables its write buttons there. Left out while empty (an older Hub still reads such a
    /// hello; one that names a read-only folder needs this Hub: open item 27 (g)).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub read_only: BTreeMap<String, String>,
}

/// The longest reason [`Policy::read_only`] carries for one shared folder.
pub const READ_ONLY_WHY_MAX: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncPolicy {
    pub prefs: bool,
    pub theme: bool,
    pub fonts: bool,
    pub terminal: bool,
}

/// `<app home>/connector/policy.json`, written once at approval and changed only locally.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalPolicy {
    pub v: u32,
    pub remote_access: bool,
    pub capabilities: Capabilities,
    pub roots: Vec<Root>,
    pub start_roots: Vec<String>,
    pub sync: SyncPolicy,
    pub autostart: bool,
}

impl Default for LocalPolicy {
    fn default() -> Self {
        LocalPolicy { v: 1, remote_access: true, capabilities: Capabilities::default(), roots: vec![], start_roots: vec![], sync: SyncPolicy::default(), autostart: false }
    }
}

impl LocalPolicy {
    pub fn wire(&self) -> Policy {
        Policy { remote_access: self.remote_access, capabilities: self.capabilities, roots: self.roots.clone(), start_roots: self.start_roots.clone(), read_only: BTreeMap::new() }
    }
}

/// A verified answer adapter the connector holds (contract decision 18, ADR-18): Approve/Deny
/// are offered for a blocked terminal only when its OSC 7501 `app` and `kind` match one. Release
/// builds hold none; the fake agent's adapter exists only under the connector's cargo feature
/// `test-adapters` (M08 slice S11).
///
/// `versions`: herdr-core 0.1.22 records no program version with a 7501 report (`Status` is
/// state, kind, app, msg, title, progress), so the only range that can be checked is `*`; an
/// adapter naming any other range never matches (fail closed) until the core reports a version.
/// `kinds`: the 7501 blocked kinds it answers (`permission`, `question`, `auth`; a report with
/// no kind is a `question`, a report with any other kind matches no adapter). Empty: none (a
/// pre-S11 hello carries no kinds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adapter {
    pub app: String,
    pub versions: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
}

/// The 7501 blocked kinds an adapter may answer.
pub const ADAPTER_KINDS: [&str; 3] = ["permission", "question", "auth"];

impl Adapter {
    /// The blocked `kind` of a 7501 report as adapters name it: `question` when it said none, one
    /// of [`ADAPTER_KINDS`] as it is, and None for any other word (fail closed: an adapter never
    /// answers a kind of prompt it was not verified for; review S11).
    pub fn blocked_kind(status: &Status) -> Option<&str> {
        match status.kind.as_deref() {
            None => Some("question"),
            Some(k) => ADAPTER_KINDS.iter().copied().find(|a| *a == k),
        }
    }

    /// This adapter answers `status` (blocked, same app, a listed kind, any version).
    pub fn matches(&self, status: &Status) -> bool {
        status.state == "blocked"
            && self.versions == "*"
            && status.app.as_deref().is_some_and(|a| !a.is_empty() && a == self.app)
            && Adapter::blocked_kind(status).is_some_and(|b| self.kinds.iter().any(|k| k == b))
    }
}

/// The adapter that answers `status`, if any.
pub fn adapter_for<'a>(adapters: &'a [Adapter], status: Option<&Status>) -> Option<&'a Adapter> {
    let s = status?;
    adapters.iter().find(|a| a.matches(s))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub protocol: String,
    pub connector_version: String,
    pub app_version: String,
    pub os: Os,
    pub arch: String,
    pub hostname: String,
    pub device_name: String,
    /// app_version >= 0.8.0: the desktop follows rea.control.
    pub desktop_lease_support: bool,
    pub core: HelloCore,
    pub policy: Policy,
    /// Agent registry id → installed (null: unknown).
    pub agents: BTreeMap<String, Option<bool>>,
    pub adapters: Vec<Adapter>,
    pub key_store: KeyStore,
}

/// Display text bounded by `max` characters with no control characters.
fn check_text(what: &str, s: &str, max: usize) -> Result<(), String> {
    if s.chars().count() > max || sanitize::has_controls(s) {
        return Err(format!("{what} must be {max} characters or fewer, without control characters"));
    }
    Ok(())
}

fn check_list<T>(what: &str, v: &[T]) -> Result<(), String> {
    if v.len() > limits::HELLO_LIST_MAX { Err(format!("{what} holds more than {} entries", limits::HELLO_LIST_MAX)) } else { Ok(()) }
}

/// A local path the connector reports (roots, start_roots): bounded, no controls.
fn check_local_path(what: &str, p: &str) -> Result<(), String> {
    if p.is_empty() || p.len() > limits::FOLDER_MAX_BYTES || sanitize::has_controls(p) {
        return Err(format!("{what} must be 1 to {} bytes without control characters", limits::FOLDER_MAX_BYTES));
    }
    Ok(())
}

impl Policy {
    /// Inbound check (Hub side): bounded lists, root ids by pattern, labels and paths bounded and
    /// free of control characters.
    pub fn check(&self) -> Result<(), String> {
        check_list("policy.roots", &self.roots)?;
        check_list("policy.start_roots", &self.start_roots)?;
        for r in &self.roots {
            if !ids::is_doc_id(&r.id) {
                return Err(format!("root id {:?} is not an id", r.id));
            }
            check_text("a root label", &r.label, limits::DISPLAY_NAME_MAX_CHARS)?;
            check_local_path("a root path", &r.path)?;
        }
        for p in &self.start_roots {
            check_local_path("a start root", p)?;
        }
        for (id, why) in &self.read_only {
            if !self.roots.iter().any(|r| r.id == *id) {
                return Err(format!("policy.read_only names {id:?}, which is no root"));
            }
            check_text("a read-only reason", why, READ_ONLY_WHY_MAX)?;
        }
        Ok(())
    }

    /// Connector side: strips controls from labels and caps them, and bounds the lists.
    pub fn sanitize(&mut self) {
        self.roots.truncate(limits::HELLO_LIST_MAX);
        self.start_roots.truncate(limits::HELLO_LIST_MAX);
        for r in &mut self.roots {
            r.label = sanitize::name(&r.label);
        }
        let ids: Vec<String> = self.roots.iter().map(|r| r.id.clone()).collect();
        self.read_only.retain(|id, _| ids.contains(id));
        for why in self.read_only.values_mut() {
            *why = sanitize::display(why, READ_ONLY_WHY_MAX);
        }
    }
}

impl Hello {
    /// Connector side, before sending: display strings stripped of controls and capped
    /// (device_name and hostname at 64 characters, versions and arch at 64, other names at 256),
    /// lists bounded, agent ids that are not registry ids dropped. Paths are left as they are.
    pub fn sanitize(&mut self) {
        let short = |s: &str| sanitize::display(s, limits::SHORT_TEXT_MAX_CHARS);
        let device = |s: &str| sanitize::display(s, limits::DEVICE_NAME_MAX_CHARS);
        self.protocol = short(&self.protocol);
        self.connector_version = short(&self.connector_version);
        self.app_version = short(&self.app_version);
        self.arch = short(&self.arch);
        self.hostname = device(&self.hostname);
        self.device_name = device(&self.device_name);
        self.core.name = sanitize::name(&self.core.name);
        self.core.version = short(&self.core.version);
        self.core.session = short(&self.core.session);
        self.core.features.truncate(limits::HELLO_LIST_MAX);
        self.core.features.iter_mut().for_each(|f| *f = short(f));
        self.policy.sanitize();
        self.agents.retain(|k, _| is_agent_id(k));
        while self.agents.len() > limits::HELLO_LIST_MAX {
            self.agents.pop_last();
        }
        self.adapters.truncate(limits::HELLO_LIST_MAX);
        for a in &mut self.adapters {
            a.app = short(&a.app);
            a.versions = short(&a.versions);
            a.kinds.retain(|k| ADAPTER_KINDS.contains(&k.as_str()));
            a.kinds.sort();
            a.kinds.dedup();
        }
    }

    /// Inbound check (Hub side): refuses a hello whose strings are over their caps or hold
    /// control characters, whose core id is not a core id, or whose lists are unbounded. The Hub
    /// stores these names and pushes them to every other desktop (registry).
    pub fn check(&self) -> Result<(), String> {
        let short = |what: &str, s: &str| check_text(what, s, limits::SHORT_TEXT_MAX_CHARS);
        short("protocol", &self.protocol)?;
        short("connector_version", &self.connector_version)?;
        short("app_version", &self.app_version)?;
        short("arch", &self.arch)?;
        check_text("hostname", &self.hostname, limits::DEVICE_NAME_MAX_CHARS)?;
        check_text("device_name", &self.device_name, limits::DEVICE_NAME_MAX_CHARS)?;
        if !ids::is_core_id(&self.core.id) {
            return Err("core.id is not a core id".into());
        }
        check_text("core.name", &self.core.name, limits::DISPLAY_NAME_MAX_CHARS)?;
        short("core.version", &self.core.version)?;
        short("core.session", &self.core.session)?;
        check_list("core.features", &self.core.features)?;
        for f in &self.core.features {
            short("a core feature", f)?;
        }
        self.policy.check()?;
        if self.agents.len() > limits::HELLO_LIST_MAX || self.agents.keys().any(|k| !is_agent_id(k)) {
            return Err("agents must be at most 64 registry agent ids".into());
        }
        check_list("adapters", &self.adapters)?;
        for a in &self.adapters {
            short("adapter.app", &a.app)?;
            short("adapter.versions", &a.versions)?;
            if a.kinds.len() > ADAPTER_KINDS.len() || a.kinds.iter().any(|k| !ADAPTER_KINDS.contains(&k.as_str())) {
                return Err("adapter.kinds holds a kind other than permission, question or auth".into());
            }
        }
        Ok(())
    }
}

/// Methods the connector needs on its local core (it refuses to run without them).
pub const CONNECTOR_CORE_USES: [&str; 13] = [
    "hello",
    "events.subscribe",
    "terminal.list",
    "terminal.get",
    "terminal.run",
    "terminal.kill",
    "terminal.label",
    "terminal.keep",
    "terminal.attach",
    "terminal.read",
    "doc.get",
    "doc.set",
    "machine.list",
];

/// The oldest core the connector runs against.
pub const MIN_CORE_VERSION: &str = "0.1.22";

// ---- connector → hub ----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotReason {
    Hello,
    Missed,
    CoreReconnect,
    Requested,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreRef {
    pub id: String,
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotBegin {
    pub snap: u32,
    pub reason: SnapshotReason,
    pub core: CoreRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Foreground {
    pub pid: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub state: String,
    pub kind: Option<String>,
    pub app: Option<String>,
    pub msg: Option<String>,
    pub title: Option<String>,
    pub progress: Option<u64>,
}

/// One terminal as the connector reports it: the core record projected, display strings
/// sanitized and labels allow-listed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalFacts {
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
    pub keep: bool,
    pub cols: u16,
    pub rows: u16,
    pub reason: Option<String>,
    pub exit_code: Option<i64>,
    pub labels: labels::Labels,
}

fn s_name(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(sanitize::name)
}

fn project_status(v: &Value) -> Option<Status> {
    let o = v.as_object()?;
    Some(Status {
        state: sanitize::display(o.get("state")?.as_str()?, 32),
        kind: o.get("kind").and_then(Value::as_str).map(|s| sanitize::display(s, 32)),
        app: s_name(o.get("app")),
        msg: o.get("msg").and_then(Value::as_str).map(sanitize::msg),
        title: s_name(o.get("title")),
        progress: o.get("progress").and_then(Value::as_u64).map(|p| p.min(100)),
    })
}

fn project_foreground(v: &Value) -> Option<Foreground> {
    Some(Foreground { pid: u32::try_from(v.get("pid")?.as_u64()?).ok()?, name: sanitize::name(v.get("name")?.as_str()?) })
}

impl Status {
    /// The same caps as the connector's projection, applied again (Hub side).
    pub fn sanitized(&self) -> Status {
        Status {
            state: sanitize::display(&self.state, 32),
            kind: self.kind.as_deref().map(|s| sanitize::display(s, 32)),
            app: self.app.as_deref().map(sanitize::name),
            msg: self.msg.as_deref().map(sanitize::msg),
            title: self.title.as_deref().map(sanitize::name),
            progress: self.progress.map(|p| p.min(100)),
        }
    }
}

impl TerminalFacts {
    /// Projects a core `Terminal` record of the local core. Records of other machines
    /// (`machine/tN`) and anything without a canonical address are refused.
    pub fn from_core(r: &Value) -> Option<TerminalFacts> {
        let address = r.get("address")?.as_str()?;
        if !ids::is_terminal_address(address) || r.get("machine").is_some() {
            return None;
        }
        let u16_of = |k: &str| r.get(k).and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).unwrap_or(0);
        Some(TerminalFacts {
            address: address.to_owned(),
            name: s_name(r.get("name")),
            state: sanitize::display(r.get("state").and_then(Value::as_str).unwrap_or("live"), 16),
            pid: r.get("pid").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok()),
            created_ms: r.get("created_ms").and_then(Value::as_u64).unwrap_or(0),
            cwd: sanitize::display(r.get("cwd").and_then(Value::as_str).unwrap_or(""), limits::FOLDER_MAX_BYTES),
            title: sanitize::name(r.get("title").and_then(Value::as_str).unwrap_or("")),
            argv0: r.get("argv").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).map(sanitize::name),
            foreground: r.get("foreground").and_then(project_foreground),
            status: r.get("status").and_then(project_status),
            status_ms: r.get("status_ms").and_then(Value::as_u64),
            turn: r.get("turn").and_then(Value::as_u64).unwrap_or(0),
            reported: r.get("reported").and_then(Value::as_bool).unwrap_or(false),
            keep: r.get("keep").and_then(Value::as_bool).unwrap_or(false),
            cols: u16_of("cols"),
            rows: u16_of("rows"),
            reason: r.get("reason").and_then(Value::as_str).map(|s| sanitize::display(s, 64)),
            exit_code: r.get("exit_code").and_then(Value::as_i64),
            labels: labels::from_record(r),
        })
    }

    /// Inbound check (Hub side): the address must be canonical.
    pub fn check(&self) -> Result<(), WireError> {
        if ids::is_terminal_address(&self.address) { Ok(()) } else { Err(WireError::Bad(format!("{:?} is not a terminal address", self.address))) }
    }

    /// The facts with every display string sanitized and capped again and the labels
    /// allow-listed again (Hub side: text is sanitized at the connector and again at the Hub).
    pub fn sanitized(&self) -> TerminalFacts {
        TerminalFacts {
            address: self.address.clone(),
            name: self.name.as_deref().map(sanitize::name),
            state: sanitize::display(&self.state, 16),
            pid: self.pid,
            created_ms: self.created_ms,
            cwd: sanitize::display(&self.cwd, limits::FOLDER_MAX_BYTES),
            title: sanitize::name(&self.title),
            argv0: self.argv0.as_deref().map(sanitize::name),
            foreground: self.foreground.as_ref().map(|f| Foreground { pid: f.pid, name: sanitize::name(&f.name) }),
            status: self.status.as_ref().map(Status::sanitized),
            status_ms: self.status_ms,
            turn: self.turn,
            reported: self.reported,
            keep: self.keep,
            cols: self.cols,
            rows: self.rows,
            reason: self.reason.as_deref().map(|s| sanitize::display(s, 64)),
            exit_code: self.exit_code,
            labels: labels::sanitized(&self.labels),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalsMsg {
    pub snap: u32,
    pub terminals: Vec<TerminalFacts>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocMsg {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap: Option<u32>,
    pub name: String,
    pub version: u64,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocPart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap: Option<u32>,
    pub xfer: u32,
    pub name: String,
    pub version: u64,
    pub i: u32,
    pub n: u32,
    /// hex SHA-256 of the whole JSON text.
    pub sha256: String,
    /// A slice of the JSON text, 256 KiB or less.
    pub data: String,
}

/// The documents a connector forwards.
pub fn is_forwarded_doc(name: &str) -> bool {
    name == crate::HERDR_APP_DOC || name == crate::REA_CONTROL_DOC
}

/// `doc` for small values, `doc.part` slices (on char boundaries) for values over 512 KiB.
pub fn doc_messages(snap: Option<u32>, xfer: u32, name: &str, version: u64, value: &Value) -> Vec<ConnectorMsg> {
    let text = serde_json::to_string(value).expect("serializable");
    if text.len() <= limits::DOC_PART_THRESHOLD {
        return vec![ConnectorMsg::Doc(DocMsg { snap, name: name.into(), version, value: value.clone() })];
    }
    let sha256 = ids::sha256_hex(text.as_bytes());
    let mut slices = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let mut cut = rest.len().min(limits::DOC_PART_SLICE);
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        slices.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    let n = slices.len() as u32;
    slices
        .into_iter()
        .enumerate()
        .map(|(i, data)| ConnectorMsg::DocPart(DocPart { snap, xfer, name: name.into(), version, i: i as u32, n, sha256: sha256.clone(), data: data.into() }))
        .collect()
}

/// Reassembles `doc.part` transfers (Hub side). At most one transfer per document name is kept:
/// a transfer of the same name with another `xfer` replaces an unfinished one (a connector that
/// dropped its queue starts over with a new snapshot), so abandoned transfers never pile up.
/// Call [`DocAssembler::clear`] on `snapshot.begin` and when the link closes.
#[derive(Debug, Default)]
pub struct DocAssembler {
    xfers: BTreeMap<u32, (DocPart, Vec<Option<String>>, usize)>,
}

impl DocAssembler {
    /// Drops every unfinished transfer.
    pub fn clear(&mut self) {
        self.xfers.clear();
    }

    /// Unfinished transfers.
    pub fn pending(&self) -> usize {
        self.xfers.len()
    }

    /// Adds a part; returns the whole document when the last part arrived and the hash matches.
    pub fn add(&mut self, part: DocPart) -> Result<Option<DocMsg>, WireError> {
        let bad = |m: &str| Err(WireError::Bad(m.into()));
        let max_parts = limits::DOC_MAX_BYTES.div_ceil(limits::DOC_PART_SLICE) as u32 + 1;
        if part.n == 0 || part.n > max_parts || part.i >= part.n || part.data.len() > limits::DOC_PART_SLICE || !is_forwarded_doc(&part.name) {
            return bad("bad doc.part");
        }
        // A newer transfer of the same document replaces an unfinished older one (PR-25).
        self.xfers.retain(|x, (head, _, _)| *x == part.xfer || head.name != part.name);
        if self.xfers.len() >= 4 && !self.xfers.contains_key(&part.xfer) {
            return bad("too many doc transfers at once");
        }
        let entry = self.xfers.entry(part.xfer).or_insert_with(|| (part.clone(), vec![None; part.n as usize], 0));
        let (head, slots, size) = entry;
        if head.n != part.n || head.name != part.name || head.version != part.version || head.sha256 != part.sha256 || head.snap != part.snap {
            self.xfers.remove(&part.xfer);
            return bad("doc.part does not match its transfer");
        }
        let slot = &mut slots[part.i as usize];
        if slot.is_none() {
            *size += part.data.len();
            *slot = Some(part.data);
        }
        if *size > limits::DOC_MAX_BYTES {
            self.xfers.remove(&part.xfer);
            return Err(WireError::TooLarge);
        }
        if slots.iter().any(Option::is_none) {
            return Ok(None);
        }
        let (head, slots, _) = self.xfers.remove(&part.xfer).expect("entry");
        let text: String = slots.into_iter().map(Option::unwrap).collect();
        if ids::sha256_hex(text.as_bytes()) != head.sha256 {
            return bad("doc.part hash mismatch");
        }
        let value = serde_json::from_str(&text).map_err(|e| WireError::Bad(e.to_string()))?;
        Ok(Some(DocMsg { snap: head.snap, name: head.name, version: head.version, value }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sighting {
    pub alias: String,
    pub core_id: Option<String>,
    pub host: String,
    pub target: String,
    pub version: String,
    pub state: String,
    pub since_ms: Option<u64>,
    pub why: Option<String>,
}

impl Sighting {
    /// Projects one `machine.list` entry (metadata only).
    pub fn from_core(m: &Value) -> Option<Sighting> {
        let s = |k: &str| m.get(k).and_then(Value::as_str).map(sanitize::name).unwrap_or_default();
        let alias = s("name");
        if alias.is_empty() {
            return None;
        }
        Some(Sighting {
            alias,
            core_id: m.get("id").and_then(Value::as_str).filter(|id| ids::is_core_id(id)).map(str::to_owned),
            host: s("host"),
            target: s("target"),
            version: sanitize::display(m.get("version").and_then(Value::as_str).unwrap_or(""), 32),
            state: sanitize::display(m.get("state").and_then(Value::as_str).unwrap_or(""), 32),
            since_ms: m.get("since_ms").and_then(Value::as_u64),
            why: m.get("why").and_then(Value::as_str).map(sanitize::msg),
        })
    }

    /// The same caps applied again (Hub side); a core_id that is not a core id becomes null.
    pub fn sanitize(&mut self) {
        self.alias = sanitize::name(&self.alias);
        if self.core_id.as_deref().is_some_and(|id| !ids::is_core_id(id)) {
            self.core_id = None;
        }
        self.host = sanitize::name(&self.host);
        self.target = sanitize::name(&self.target);
        self.version = sanitize::display(&self.version, 32);
        self.state = sanitize::display(&self.state, 32);
        self.why = self.why.as_deref().map(sanitize::msg);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SightingsMsg {
    pub snap: u32,
    pub machines: Vec<Sighting>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snap {
    pub snap: u32,
}

/// Terminal event kinds the connector forwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvKind {
    Created,
    Lost,
    Restarted,
    Keep,
    Finished,
    Removed,
    Status,
    Turn,
    Title,
    Labels,
    Size,
    Foreground,
}

impl EvKind {
    /// title, size and foreground are coalesced to 4 per second per terminal; the rest go at once.
    pub fn coalesced(self) -> bool {
        matches!(self, EvKind::Title | EvKind::Size | EvKind::Foreground)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ev {
    pub kind: EvKind,
    pub address: String,
    pub data: Value,
}

/// `ev` data of kind `status`. herdr-core 0.1.22's status event carries `{status, reported,
/// records}` only, without `status_ms` or `turn`; the connector stamps both from terminal.get
/// ([`Ev::stamp`]) so the Hub's inbox ids, `since` and agent.answer's (turn, status_ms) binding
/// follow every status change. Null only in an event that was not stamped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusEvData {
    pub status: Option<Status>,
    pub reported: bool,
    pub status_ms: Option<u64>,
    pub turn: Option<u64>,
}

impl StatusEvData {
    fn project(v: &Value) -> StatusEvData {
        StatusEvData {
            status: v.get("status").and_then(project_status),
            reported: v.get("reported").and_then(Value::as_bool).unwrap_or(false),
            status_ms: v.get("status_ms").and_then(Value::as_u64),
            turn: v.get("turn").and_then(Value::as_u64),
        }
    }
}

/// Keeps `keys` of `data` that hold scalars, string values sanitized and capped at `max` chars.
fn pick_scalars(data: &Value, keys: &[&str], max: usize) -> Value {
    let mut m = Map::new();
    for k in keys {
        if let Some(v) = data.get(*k).filter(|v| !v.is_object() && !v.is_array()) {
            m.insert((*k).to_owned(), v.clone());
        }
    }
    let mut v = Value::Object(m);
    sanitize::strings_in(&mut v, max);
    v
}

/// The forwarded data of every kind but created/restarted, from a core event or an `ev` (the
/// shapes coincide): only known keys, sanitized.
fn project_ev_data(kind: EvKind, data: &Value) -> Value {
    match kind {
        EvKind::Labels => json!({"labels": data.get("labels").and_then(Value::as_object).map(|m| labels::filter(m.iter())).unwrap_or_default()}),
        EvKind::Status => serde_json::to_value(StatusEvData::project(data)).expect("serializable"),
        EvKind::Foreground => json!(project_foreground(data)),
        EvKind::Title => json!({"title": sanitize::name(data.get("title").and_then(Value::as_str).unwrap_or(""))}),
        EvKind::Size => pick_scalars(data, &["cols", "rows"], 16),
        EvKind::Turn => pick_scalars(data, &["turn"], 16),
        EvKind::Keep => pick_scalars(data, &["keep"], 16),
        EvKind::Lost | EvKind::Finished => pick_scalars(data, &["reason", "exit_code", "signal", "finished_ms"], 64),
        EvKind::Removed => json!({}),
        EvKind::Created | EvKind::Restarted => Value::Null,
    }
}

impl Ev {
    /// Stamps a status event with the terminal.get record of its terminal: status, reported,
    /// status_ms and turn as the core has them now. False (nothing changed) for another kind or
    /// another terminal's record.
    pub fn stamp(&mut self, record: &Value) -> bool {
        if self.kind != EvKind::Status || record.get("address").and_then(Value::as_str) != Some(self.address.as_str()) || record.get("machine").is_some() {
            return false;
        }
        self.data = serde_json::to_value(StatusEvData::project(record)).expect("serializable");
        true
    }

    /// The status data, when this is a status event in the forwarded shape.
    pub fn status_data(&self) -> Option<StatusEvData> {
        (self.kind == EvKind::Status).then(|| serde_json::from_value(self.data.clone()).ok()).flatten()
    }

    /// Inbound normalization (Hub side): the address must be canonical; the data is projected
    /// again to its kind's known keys with display text sanitized; created/restarted data must be
    /// the facts of the same terminal.
    pub fn sanitized(&self) -> Result<Ev, WireError> {
        if !ids::is_terminal_address(&self.address) {
            return Err(WireError::Bad(format!("ev: {:?} is not a terminal address", self.address)));
        }
        let data = match self.kind {
            EvKind::Created | EvKind::Restarted => {
                let f: TerminalFacts = serde_json::from_value(self.data.clone()).map_err(|e| WireError::Bad(format!("ev: {e}")))?;
                if f.address != self.address {
                    return Err(WireError::Bad("ev: facts of another terminal".into()));
                }
                serde_json::to_value(f.sanitized()).expect("serializable")
            }
            EvKind::Status => {
                let d: StatusEvData = serde_json::from_value(self.data.clone()).map_err(|e| WireError::Bad(format!("ev: {e}")))?;
                serde_json::to_value(StatusEvData { status: d.status.as_ref().map(Status::sanitized), ..d }).expect("serializable")
            }
            k => project_ev_data(k, &self.data),
        };
        Ok(Ev { kind: self.kind, address: self.address.clone(), data })
    }
}

/// What the connector does with one core `event` notification's params.
#[derive(Clone, Debug, PartialEq)]
pub enum CoreEvent {
    /// Forward this (sanitized) terminal event.
    Terminal(Ev),
    /// A status event: call terminal.get{terminal: address}, [`Ev::stamp`] it with the record
    /// and forward it at once. If the get fails, drop it (a gone terminal reports lost or
    /// removed; a lost core link is followed by a fresh snapshot).
    Status(Ev),
    /// `herdr-app` or `rea.control` changed: re-read it (doc.get) after 100 ms of quiet.
    Doc { name: String, version: u64 },
    /// Dropped: another machine's event, another document, a heartbeat or an unknown kind.
    Ignore,
}

/// Classifies and sanitizes one core event (the `params` of a `{"method":"event"}` line).
/// Events carrying `machine`, or with '/' in the address, are never forwarded.
pub fn project_event(p: &Value) -> CoreEvent {
    if p.get("machine").is_some() {
        return CoreEvent::Ignore;
    }
    let Some(kind) = p.get("type").and_then(Value::as_str) else { return CoreEvent::Ignore };
    let data = p.get("data").cloned().unwrap_or(Value::Null);
    if kind == "doc" {
        return match (data.get("name").and_then(Value::as_str), data.get("version").and_then(Value::as_u64)) {
            (Some(n), Some(v)) if is_forwarded_doc(n) => CoreEvent::Doc { name: n.to_owned(), version: v },
            _ => CoreEvent::Ignore,
        };
    }
    let Some(address) = p.get("terminal").and_then(Value::as_str).filter(|a| ids::is_terminal_address(a)) else { return CoreEvent::Ignore };
    let Ok(kind) = serde_json::from_value::<EvKind>(Value::String(kind.to_owned())) else { return CoreEvent::Ignore };
    let out = match kind {
        EvKind::Created | EvKind::Restarted => match TerminalFacts::from_core(&data) {
            Some(f) if f.address == address => serde_json::to_value(f).expect("serializable"),
            _ => return CoreEvent::Ignore,
        },
        k => project_ev_data(k, &data),
    };
    let ev = Ev { kind, address: address.to_owned(), data: out };
    if kind == EvKind::Status { CoreEvent::Status(ev) } else { CoreEvent::Terminal(ev) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamMode {
    Control,
    Observe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeReason {
    Taken,
    Released,
    Expired,
    Granted,
    LocalTake,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClosedReason {
    Exit,
    Lost,
    Removed,
    Policy,
    Revoked,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamSize {
    pub stream_id: u32,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamModeMsg {
    pub stream_id: u32,
    pub mode: StreamMode,
    pub epoch: Option<u64>,
    pub holder: Option<HolderView>,
    pub reason: ModeReason,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamClosed {
    pub stream_id: u32,
    pub reason: ClosedReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyChanged {
    pub policy: Policy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoreLinkState {
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreState {
    pub state: CoreLinkState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceRotate {
    pub new_pubkey: String,
    pub ts: u64,
    pub sig_old: String,
    pub sig_new: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefChange {
    pub key: String,
    pub value: Value,
    pub base_rev: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefsLocal {
    pub changes: Vec<PrefChange>,
}

/// `prefs.offer` (S13): this computer's values of the settings keys it shares (`null`: not set
/// here), normalized (`prefs::normalize`), sent once per session after the hello snapshot. The Hub
/// keeps the latest offer of a machine it has not reviewed for the migration review's
/// `prefs_differences` and nothing else: it is never applied, stored as a preference or fanned
/// out (a reviewed machine's offer is dropped). At most [`limits::PREFS_CHANGES_MAX`] keys; the
/// Hub drops a key outside the settings allow-list or a value the desktop would refuse.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefsOffer {
    pub values: Map<String, Value>,
}

impl PrefsOffer {
    /// Keeps only settings keys whose value the desktop accepts (`null` included).
    pub fn retain_valid(&mut self) {
        self.values.retain(|k, v| crate::prefs::is_settings_key(k) && crate::prefs::check_value(k, v).is_ok());
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub message: String,
    /// workspace.edit: the index of the edit that failed (REST 409 `failing_edit`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failing_edit: Option<usize>,
    /// workspace.edit: the `herdr-app` version the endpoint last read (REST 409 `current_version`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<u64>,
    /// `duplicate` for an op_id that already ran: the first run's reply as
    /// `{ok:true, result}` or `{ok:false, error}` ("a replay returns 'duplicate' with the original
    /// result"). Absent while the first run is still going.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<Value>,
}

impl ErrorBody {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        ErrorBody { code, message: message.into(), failing_edit: None, current_version: None, original: None }
    }

    /// The `duplicate` answer to a replayed op_id; `original` is what [`OpDedupe`] recorded.
    pub fn duplicate(original: Option<Value>) -> Self {
        ErrorBody { original, ..ErrorBody::new(ErrorCode::Duplicate, "this op_id already ran; it is never run twice") }
    }
}

impl From<&EditFailure> for ErrorBody {
    fn from(f: &EditFailure) -> Self {
        let message = match f {
            EditFailure::Edit { error, .. } => error.message.clone(),
            other => other.to_string(),
        };
        ErrorBody { failing_edit: f.failing_edit(), current_version: f.current_version(), ..ErrorBody::new(f.wire_code(), message) }
    }
}

impl From<&OpError> for ErrorBody {
    fn from(e: &OpError) -> Self {
        ErrorBody::new(e.code, e.message.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
}

impl Response {
    pub fn ok(id: u64, result: Value) -> Self {
        Response { id, ok: true, result: Some(result), error: None }
    }
    pub fn err(id: u64, code: ErrorCode, message: impl Into<String>) -> Self {
        Response::err_body(id, ErrorBody::new(code, message))
    }
    pub fn err_body(id: u64, error: ErrorBody) -> Self {
        Response { id, ok: false, result: None, error: Some(error) }
    }
    /// A typed result (one of the result structs below).
    pub fn ok_typed<T: Serialize>(id: u64, result: &T) -> Self {
        Response::ok(id, serde_json::to_value(result).expect("serializable"))
    }
    /// ok:true carries a result and no error; ok:false an error and no result.
    pub fn check(&self) -> Result<(), WireError> {
        match (self.ok, &self.result, &self.error) {
            (true, Some(_), None) | (false, None, Some(_)) => Ok(()),
            _ => Err(WireError::Bad("res needs exactly one of result (ok) or error".into())),
        }
    }
}

// ---- op results (the `result` of a `res`; the Hub parses them with [`OpResult::parse`]) --------

/// `terminal` of a stream.open result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamTerminal {
    pub address: String,
    pub cols: u16,
    pub rows: u16,
    pub state: String,
    pub pid: Option<u32>,
    pub created_ms: u64,
}

/// stream.open: `{mode, epoch|null, holder|null, enforced, terminal, resize_notifications}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamOpened {
    pub mode: StreamMode,
    pub epoch: Option<u64>,
    pub holder: Option<HolderView>,
    /// False when the desktop does not follow rea.control ("Shared input").
    pub enforced: bool,
    pub terminal: StreamTerminal,
    pub resize_notifications: bool,
}

/// terminal.start: `{address, pid, created_ms, placed, space_id, tab_id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalStarted {
    pub address: String,
    pub pid: Option<u32>,
    pub created_ms: u64,
    pub placed: bool,
    pub space_id: Option<String>,
    pub tab_id: Option<String>,
}

/// terminal.find: the terminal its op_id started (the `rea.op` label), with where it is placed;
/// null when none (the start never ran, or the terminal is gone).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalFound {
    pub terminal: Option<TerminalStarted>,
}

/// workspace.edit: `{version, results}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceEdited {
    pub version: u64,
    pub results: Vec<EditResult>,
}

/// workspace.get: `{version, value}` (value null when the desktop never wrote one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceDoc {
    pub version: u64,
    pub value: Value,
}

/// lease.take: `{epoch}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseTaken {
    pub epoch: u64,
}

/// sync.snapshot: `{snap}` (the snapshot sequence follows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotStarted {
    pub snap: u32,
}

/// terminal.read: `{text}`, sanitized keeping only `\n` and `\t` (crate-defined shape).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalText {
    pub text: String,
}

/// agent.answer: `{sent:true}` (crate-defined shape, as REST answers it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerSent {
    pub sent: bool,
}

/// agents.detect: `{installed:{id: bool|null}}` (crate-defined shape, as REST answers it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentsDetected {
    pub installed: BTreeMap<String, Option<bool>>,
}

/// registry.sightings: `{machines}` (crate-defined shape, as the `sightings` message).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SightingsResult {
    pub machines: Vec<Sighting>,
}

/// A typed op result.
#[derive(Clone, Debug, PartialEq)]
pub enum OpResult {
    SyncSnapshot(SnapshotStarted),
    WorkspaceGet(WorkspaceDoc),
    WorkspaceEdit(WorkspaceEdited),
    TerminalStart(TerminalStarted),
    TerminalFind(TerminalFound),
    TerminalRead(TerminalText),
    StreamOpen(StreamOpened),
    LeaseTake(LeaseTaken),
    AgentAnswer(AnswerSent),
    AgentsDetect(AgentsDetected),
    RegistrySightings(SightingsResult),
    /// terminal.end, terminal.mark, lease.release: `{}`.
    Done(Empty),
    /// files.* and git.*: shapes the contract leaves to the endpoint; checked there.
    Raw(Value),
}

impl OpResult {
    /// Parses the `result` of a `res` answering `op` (Hub side): unknown fields are refused,
    /// terminal addresses must be canonical, display text is sanitized again.
    pub fn parse(op: &str, result: &Value) -> Result<OpResult, WireError> {
        fn typed<T: for<'de> Deserialize<'de>>(v: &Value) -> Result<T, WireError> {
            serde_json::from_value(v.clone()).map_err(|e| WireError::Bad(format!("result: {e}")))
        }
        let address = |a: &str| if ids::is_terminal_address(a) { Ok(()) } else { Err(WireError::Bad(format!("result: {a:?} is not a terminal address"))) };
        let started = |t: &mut TerminalStarted| -> Result<(), WireError> {
            address(&t.address)?;
            if t.space_id.iter().chain(t.tab_id.iter()).any(|id| !ids::is_doc_id(id)) {
                return Err(WireError::Bad("result: bad space or tab id".into()));
            }
            Ok(())
        };
        Ok(match op {
            "sync.snapshot" => OpResult::SyncSnapshot(typed(result)?),
            "workspace.get" => OpResult::WorkspaceGet(typed(result)?),
            "workspace.edit" => OpResult::WorkspaceEdit(typed(result)?),
            "terminal.start" => {
                let mut t: TerminalStarted = typed(result)?;
                started(&mut t)?;
                OpResult::TerminalStart(t)
            }
            "terminal.find" => {
                let mut f: TerminalFound = typed(result)?;
                if let Some(t) = &mut f.terminal {
                    started(t)?;
                }
                OpResult::TerminalFind(f)
            }
            "terminal.read" => {
                let mut t: TerminalText = typed(result)?;
                t.text = sanitize::screen_text(&t.text);
                OpResult::TerminalRead(t)
            }
            "stream.open" => {
                let mut o: StreamOpened = typed(result)?;
                address(&o.terminal.address)?;
                o.terminal.state = sanitize::display(&o.terminal.state, 16);
                if let Some(h) = &mut o.holder {
                    h.label = sanitize::holder_label(&h.label);
                }
                OpResult::StreamOpen(o)
            }
            "lease.take" => OpResult::LeaseTake(typed(result)?),
            "agent.answer" => OpResult::AgentAnswer(typed(result)?),
            "agents.detect" => {
                let d: AgentsDetected = typed(result)?;
                if d.installed.len() > limits::HELLO_LIST_MAX || d.installed.keys().any(|k| !is_agent_id(k)) {
                    return Err(WireError::Bad("result: bad agent ids".into()));
                }
                OpResult::AgentsDetect(d)
            }
            "registry.sightings" => {
                let mut r: SightingsResult = typed(result)?;
                r.machines.iter_mut().for_each(Sighting::sanitize);
                OpResult::RegistrySightings(r)
            }
            "terminal.end" | "terminal.mark" | "lease.release" => OpResult::Done(typed(result)?),
            _ if op.starts_with("files.") || op.starts_with("git.") => OpResult::Raw(result.clone()),
            _ => return Err(WireError::Bad(format!("result for unknown op {op:?}"))),
        })
    }

    pub fn to_value(&self) -> Value {
        let v = match self {
            OpResult::SyncSnapshot(r) => serde_json::to_value(r),
            OpResult::WorkspaceGet(r) => serde_json::to_value(r),
            OpResult::WorkspaceEdit(r) => serde_json::to_value(r),
            OpResult::TerminalStart(r) => serde_json::to_value(r),
            OpResult::TerminalFind(r) => serde_json::to_value(r),
            OpResult::TerminalRead(r) => serde_json::to_value(r),
            OpResult::StreamOpen(r) => serde_json::to_value(r),
            OpResult::LeaseTake(r) => serde_json::to_value(r),
            OpResult::AgentAnswer(r) => serde_json::to_value(r),
            OpResult::AgentsDetect(r) => serde_json::to_value(r),
            OpResult::RegistrySightings(r) => serde_json::to_value(r),
            OpResult::Done(r) => serde_json::to_value(r),
            OpResult::Raw(v) => Ok(v.clone()),
        };
        v.expect("serializable")
    }
}

/// Every message a connector sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ConnectorMsg {
    #[serde(rename = "auth.proof")]
    AuthProof(AuthProof),
    #[serde(rename = "hello")]
    Hello(Box<Hello>),
    #[serde(rename = "snapshot.begin")]
    SnapshotBegin(SnapshotBegin),
    #[serde(rename = "terminals")]
    Terminals(TerminalsMsg),
    #[serde(rename = "doc")]
    Doc(DocMsg),
    #[serde(rename = "doc.part")]
    DocPart(DocPart),
    #[serde(rename = "sightings")]
    Sightings(SightingsMsg),
    #[serde(rename = "snapshot.end")]
    SnapshotEnd(Snap),
    #[serde(rename = "ev")]
    Ev(Ev),
    #[serde(rename = "stream.size")]
    StreamSize(StreamSize),
    #[serde(rename = "stream.mode")]
    StreamMode(StreamModeMsg),
    #[serde(rename = "stream.closed")]
    StreamClosed(StreamClosed),
    #[serde(rename = "policy.changed")]
    PolicyChanged(PolicyChanged),
    #[serde(rename = "core.state")]
    CoreState(CoreState),
    #[serde(rename = "device.rotate")]
    DeviceRotate(DeviceRotate),
    #[serde(rename = "rotate.done")]
    RotateDone(Empty),
    #[serde(rename = "prefs.local")]
    PrefsLocal(PrefsLocal),
    #[serde(rename = "prefs.offer")]
    PrefsOffer(PrefsOffer),
    #[serde(rename = "ping")]
    Ping(Ts),
    #[serde(rename = "pong")]
    Pong(Ts),
    #[serde(rename = "bye")]
    Bye(Reason),
    #[serde(rename = "res")]
    Res(Response),
}

impl ConnectorMsg {
    /// The Hub's inbound normalization of one connector message, run on every message before
    /// anything is stored or pushed to clients: hello and policy are checked (an error closes the
    /// link with 4400), terminal addresses must be canonical, every display string is sanitized
    /// and capped again and labels are allow-listed again. Documents are validated where they are
    /// used (`herdr_app::validate`, `lease::ControlDoc`); `res` results by [`OpResult::parse`].
    pub fn normalize_inbound(&mut self) -> Result<(), WireError> {
        let bad = |e: String| WireError::Bad(e);
        match self {
            ConnectorMsg::Hello(h) => h.check().map_err(bad)?,
            ConnectorMsg::PolicyChanged(p) => p.policy.check().map_err(bad)?,
            ConnectorMsg::SnapshotBegin(b) => {
                if !ids::is_core_id(&b.core.id) {
                    return Err(bad("snapshot.begin: core.id is not a core id".into()));
                }
                b.core.name = sanitize::name(&b.core.name);
                b.core.version = sanitize::display(&b.core.version, limits::SHORT_TEXT_MAX_CHARS);
            }
            ConnectorMsg::Terminals(t) => {
                for f in &mut t.terminals {
                    f.check()?;
                    *f = f.sanitized();
                }
            }
            ConnectorMsg::Ev(e) => *e = e.sanitized()?,
            // S13: the Hub stores sightings (bounded like the registry push).
            ConnectorMsg::Sightings(s) if s.machines.len() > limits::REGISTRY_MAX_ENTRIES => {
                return Err(bad(format!("sightings: at most {} machines", limits::REGISTRY_MAX_ENTRIES)));
            }
            ConnectorMsg::Sightings(s) => s.machines.iter_mut().for_each(Sighting::sanitize),
            // S13: an offer names at most the settings keys; what the desktop would refuse is
            // dropped (it is informational: never applied or stored as a preference).
            ConnectorMsg::PrefsOffer(p) if p.values.len() > limits::PREFS_CHANGES_MAX => {
                return Err(bad(format!("prefs.offer: at most {} keys", limits::PREFS_CHANGES_MAX)));
            }
            ConnectorMsg::PrefsOffer(p) => p.retain_valid(),
            ConnectorMsg::Doc(d) if !is_forwarded_doc(&d.name) => return Err(bad(format!("doc {:?} is not forwarded", d.name))),
            ConnectorMsg::DocPart(d) if !is_forwarded_doc(&d.name) => return Err(bad(format!("doc {:?} is not forwarded", d.name))),
            ConnectorMsg::StreamMode(m) => {
                if let Some(h) = &mut m.holder {
                    h.label = sanitize::holder_label(&h.label);
                }
            }
            ConnectorMsg::Bye(r) => r.reason = sanitize::display(&r.reason, limits::SHORT_TEXT_MAX_CHARS),
            // Each change is checked by the Hub (a refused one is answered, never stored); only
            // the size of the batch is a protocol error.
            ConnectorMsg::PrefsLocal(p) if p.changes.len() > limits::PREFS_CHANGES_MAX => {
                return Err(bad(format!("prefs.local: at most {} changes", limits::PREFS_CHANGES_MAX)));
            }
            ConnectorMsg::Res(r) => {
                r.check()?;
                if let Some(e) = &mut r.error {
                    e.message = sanitize::name(&e.message);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ---- hub → connector ----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamRef {
    pub stream_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamResize {
    pub stream_id: u32,
    pub cols: u16,
    pub rows: u16,
}

impl StreamResize {
    pub fn check(&self) -> Result<(), String> {
        check_size(self.cols, self.rows)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamCredit {
    pub stream_id: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefsPush {
    pub values: Map<String, Value>,
    pub revs: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefResult {
    pub key: String,
    pub ok: bool,
    pub rev: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefsResult {
    pub results: Vec<PrefResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryMachine {
    pub machine_id: String,
    pub display_name: String,
    pub role: String,
    pub state: String,
    pub os: Option<String>,
    pub last_seen: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryDevice {
    pub device_id: String,
    pub name: String,
    pub os: String,
    pub online: bool,
    pub last_seen: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryPush {
    pub machines: Vec<RegistryMachine>,
    pub devices: Vec<RegistryDevice>,
}

impl RegistryPush {
    /// Connector side, before writing registry.json for the desktop: entries with ids that are
    /// not machine or device ids are dropped, at most 1000 of each are kept, and every name is
    /// stripped of controls and capped (device names at 64 characters, machine names at 256,
    /// roles, states and OS names at 64).
    pub fn sanitize(&mut self) {
        let short = |s: &str| sanitize::display(s, limits::SHORT_TEXT_MAX_CHARS);
        self.machines.retain(|m| ids::is_id(ids::IdKind::Machine, &m.machine_id));
        self.machines.truncate(limits::REGISTRY_MAX_ENTRIES);
        for m in &mut self.machines {
            m.display_name = sanitize::name(&m.display_name);
            m.role = short(&m.role);
            m.state = short(&m.state);
            m.os = m.os.as_deref().map(short);
        }
        self.devices.retain(|d| ids::is_id(ids::IdKind::Device, &d.device_id));
        self.devices.truncate(limits::REGISTRY_MAX_ENTRIES);
        for d in &mut self.devices {
            d.name = sanitize::display(&d.name, limits::DEVICE_NAME_MAX_CHARS);
            d.os = short(&d.os);
        }
    }
}

/// Who a request is for (the Hub fills it; the connector audits it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientRef {
    pub client_id: String,
    /// First 8 hex of SHA-256(Hub session id).
    pub session: String,
    pub device_id: Option<String>,
    pub label: String,
}

impl ClientRef {
    pub fn check(&self) -> Result<(), String> {
        if !ids::is_id(ids::IdKind::Client, &self.client_id) {
            return Err("client.client_id is not a client id".into());
        }
        if !ids::is_session_tag(&self.session) {
            return Err("client.session is not a session tag".into());
        }
        if self.device_id.as_deref().is_some_and(|d| !ids::is_id(ids::IdKind::Device, d)) {
            return Err("client.device_id is not a device id".into());
        }
        if self.label.chars().count() > limits::HOLDER_LABEL_MAX_CHARS || sanitize::has_controls(&self.label) {
            return Err("client.label is not a sanitized label".into());
        }
        Ok(())
    }
}

/// `{t:'req', id, op, op_id, issued_at, client, params}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: u64,
    pub op: String,
    pub op_id: Option<String>,
    pub issued_at: u64,
    pub client: ClientRef,
    pub params: Value,
}

/// `{t:'revoked', sig?}`. After the welcome it needs no signature (the session is
/// authenticated). Before the welcome, as the answer to the auth.proof of a revoked device, it
/// counts only with `sig`: [`crate::auth::sign_revoked`] over this handshake's device_nonce
/// (S6 review amendment; a bare close 4403 there proves nothing and the connector keeps its keys).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevokedMsg {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sig: Option<String>,
}

/// Every message a Hub sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum HubMsg {
    #[serde(rename = "auth.challenge")]
    AuthChallenge(AuthChallenge),
    #[serde(rename = "welcome")]
    Welcome(Welcome),
    #[serde(rename = "hello.ack")]
    HelloAck(Empty),
    #[serde(rename = "hold")]
    Hold(Reason),
    #[serde(rename = "resume")]
    Resume(Empty),
    #[serde(rename = "revoked")]
    Revoked(RevokedMsg),
    #[serde(rename = "stream.close")]
    StreamClose(StreamRef),
    #[serde(rename = "stream.resize")]
    StreamResize(StreamResize),
    #[serde(rename = "stream.credit")]
    StreamCredit(StreamCredit),
    #[serde(rename = "prefs")]
    Prefs(PrefsPush),
    #[serde(rename = "prefs.result")]
    PrefsResult(PrefsResult),
    #[serde(rename = "registry")]
    Registry(RegistryPush),
    #[serde(rename = "rotate.ack")]
    RotateAck(Empty),
    #[serde(rename = "ping")]
    Ping(Ts),
    #[serde(rename = "pong")]
    Pong(Ts),
    #[serde(rename = "req")]
    Req(Request),
}

impl HubMsg {
    /// The connector's inbound normalization of one Hub message: registry names are sanitized
    /// before registry.json is written (the desktop shows them), hold reasons are capped.
    /// Requests are checked by [`Request::parse_op`].
    pub fn normalize_inbound(&mut self) -> Result<(), WireError> {
        match self {
            HubMsg::Registry(r) => r.sanitize(),
            HubMsg::Hold(r) => r.reason = sanitize::display(&r.reason, limits::SHORT_TEXT_MAX_CHARS),
            HubMsg::StreamResize(r) => r.check().map_err(WireError::Bad)?,
            _ => {}
        }
        Ok(())
    }
}

// ---- ops (the allow-list) ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Invalid,
    CapabilityDisabled,
    NotHolder,
    StaleEpoch,
    StalePrompt,
    TargetMissing,
    NameChanged,
    IdExistsDifferent,
    ConflictExhausted,
    NotFound,
    CoreUnavailable,
    TooLarge,
    Expired,
    Duplicate,
    Busy,
    Held,
    Internal,
    /// The layout does not validate; it is never rewritten (REST 423).
    ReadOnly,
    /// The op ran past its deadline on the connector and is still finishing there: its outcome
    /// is not known (the Hub answers it like its own timeout: `202 {status:'unknown'}` for a
    /// start, an edit or a lease op, never retried; a replay of the op_id gets the final result).
    OutcomeUnknown,
    /// S14 narrowing (2026-11-28): a Files write named a protected path (a dotfile or dot-folder,
    /// `git~1`, an 8.3 short name: [`crate::paths::check_protected_path`]), or a duplicate's folder
    /// holds one. REST 422 `protected_path`.
    ProtectedPath,
}

/// workspace.edit params.
///
/// `base_version` is advisory (review finding PR-11): the endpoint always re-applies the intent to
/// the freshest `doc.get` value (contract conflict_and_offline), so a stale base is not an error
/// by itself. An intent that no longer applies fails on its own terms (`name_changed`,
/// `target_missing`, `id_exists_different`), and three conflicting writes give
/// `conflict_exhausted`, which the Hub's REST layer answers as 409 `conflict`. The endpoint audits
/// whether the base was current; the client compares it with the result's version to say
/// "Changed on <machine>: view updated".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceEditParams {
    #[serde(default)]
    pub base_version: Option<u64>,
    pub edits: Vec<WorkspaceEdit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartKind {
    Shell,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalStartParams {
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

/// Text that reaches a terminal as an argv element or through `git log` (an agent task, a commit
/// message) may hold newlines and tabs, but no other character [`sanitize::is_stripped`] strips:
/// no ESC, so no OSC 52 clipboard writes, OSC 8 links or CSI screen rewrites (review finding
/// PR-21), no CR, no NUL, and no bidi or invisible characters.
pub fn has_terminal_controls(s: &str) -> bool {
    s.chars().any(|c| c != '\n' && c != '\t' && sanitize::is_stripped(c))
}

/// A registry agent id (defaults/programs.json `run` keys).
pub fn is_agent_id(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-') && s.as_bytes()[0].is_ascii_lowercase()
}

/// TM-25: a task that is a single word (letters, digits and `-_.:/@`) could name one of an agent
/// CLI's own commands (`claude update`, `claude mcp`, `codex login`, `goose session`) when the
/// CLI takes its task as a bare positional argument, bypassing the agent's permission prompts.
/// Every start route refuses such a task for an agent without a task flag (the connector, the
/// Hub-owned `/api/v2` start since review S11, and the M07 `POST /api/v1/terminals` since the
/// S11-S14 integration review); behind a flag (`--prompt`, `-i`) it is a prompt.
pub fn task_is_one_word(task: &str) -> bool {
    let t = task.trim();
    !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/' | '@'))
}

/// TM-25: the task rules of every start route (the connector, the Hub-owned `/api/v2` start and
/// the M07 `POST /api/v1/terminals`): 4 KiB or less, never a leading `-` (the agent CLI would read
/// it as one of its own flags, `--dangerously-skip-permissions`), and no control characters
/// other than newline and tab ([`has_terminal_controls`]).
pub fn check_task(task: &str) -> Result<(), String> {
    if task.len() > limits::TASK_MAX_BYTES || task.starts_with('-') || has_terminal_controls(task) {
        return Err("the task must be 4 KiB or less, not start with '-', and hold no control characters other than newline and tab".into());
    }
    Ok(())
}

/// A terminal name (core name rules: starts with a-z or 0-9, 32 or fewer, not id-shaped).
pub fn is_terminal_name(s: &str) -> bool {
    ids::is_machine_alias(s)
}

fn check_size(cols: u16, rows: u16) -> Result<(), String> {
    if !(limits::COLS_MIN..=limits::COLS_MAX).contains(&cols) || !(limits::ROWS_MIN..=limits::ROWS_MAX).contains(&rows) {
        return Err(format!("size {cols}x{rows} is outside {}-{} x {}-{}", limits::COLS_MIN, limits::COLS_MAX, limits::ROWS_MIN, limits::ROWS_MAX));
    }
    Ok(())
}

fn check_address(a: &str) -> Result<(), String> {
    if ids::is_terminal_address(a) { Ok(()) } else { Err(format!("{a:?} is not a terminal address")) }
}

impl TerminalStartParams {
    pub fn check(&self) -> Result<(), String> {
        check_size(self.cols, self.rows)?;
        self.place.check()?;
        match (self.kind, self.agent_id.as_deref()) {
            (StartKind::Agent, Some(a)) if is_agent_id(a) => {}
            (StartKind::Agent, _) => return Err("an agent start needs a registry agent_id".into()),
            (StartKind::Shell, None) => {}
            (StartKind::Shell, Some(_)) => return Err("a shell start takes no agent_id".into()),
        }
        if let Some(task) = &self.task {
            if self.kind != StartKind::Agent {
                return Err("only an agent takes a task".into());
            }
            check_task(task)?;
        }
        if let Some(cwd) = &self.cwd {
            check_path(cwd, true)?;
        }
        if let Some(n) = &self.name
            && !is_terminal_name(n)
        {
            return Err(format!("{n:?} is not a terminal name"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalFindParams {
    pub op_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalEndParams {
    pub address: String,
    pub confirm: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalMarkParams {
    pub address: String,
    #[serde(default)]
    pub seen: Option<u64>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalReadParams {
    pub address: String,
    pub lines: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Want {
    Observe,
    Control,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    Keep,
    Reflow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamOpenParams {
    pub stream_id: u32,
    pub address: String,
    pub cols: u16,
    pub rows: u16,
    pub want: Want,
    pub fit: Fit,
    pub history: u32,
    pub resumed: bool,
    #[serde(default)]
    pub epoch: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddressParams {
    pub address: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseReleaseParams {
    pub address: String,
    pub epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnswerAction {
    Approve,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentAnswerParams {
    pub address: String,
    pub turn: u64,
    pub status_ms: u64,
    pub action: AnswerAction,
    pub epoch: u64,
    pub stream_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilesParams {
    pub root: String,
    pub path: String,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub transfer: Option<String>,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub data: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitParams {
    pub root: String,
    #[serde(default)]
    pub paths: Option<Vec<String>>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    /// git.diff: one path and whether to diff the index (REST .../git/diff?path&staged).
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub staged: Option<bool>,
}

/// Files ops: reads, then writes (interactive).
pub const FILES_READ_OPS: [&str; 4] = ["list", "stat", "preview", "read_chunk"];
pub const FILES_WRITE_OPS: [&str; 10] = ["mkdir", "create", "rename", "move", "duplicate", "write_begin", "write_chunk", "write_finish", "write_abort", "trash"];
pub const GIT_READ_OPS: [&str; 4] = ["status", "diff", "branch", "worktree_list"];
pub const GIT_WRITE_OPS: [&str; 4] = ["stage", "unstage", "commit", "worktree_add"];

/// A parsed, validated op.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    SyncSnapshot,
    WorkspaceGet,
    WorkspaceEdit(WorkspaceEditParams),
    TerminalStart(Box<TerminalStartParams>),
    TerminalFind(TerminalFindParams),
    TerminalEnd(AddressParams),
    TerminalMark(TerminalMarkParams),
    TerminalRead(TerminalReadParams),
    StreamOpen(StreamOpenParams),
    LeaseTake(AddressParams),
    LeaseRelease(LeaseReleaseParams),
    AgentAnswer(AgentAnswerParams),
    AgentsDetect,
    Files { op: &'static str, params: FilesParams },
    Git { op: &'static str, params: GitParams },
    RegistrySightings,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::Invalid => "invalid",
            ErrorCode::CapabilityDisabled => "capability_disabled",
            ErrorCode::NotHolder => "not_holder",
            ErrorCode::StaleEpoch => "stale_epoch",
            ErrorCode::StalePrompt => "stale_prompt",
            ErrorCode::TargetMissing => "target_missing",
            ErrorCode::NameChanged => "name_changed",
            ErrorCode::IdExistsDifferent => "id_exists_different",
            ErrorCode::ConflictExhausted => "conflict_exhausted",
            ErrorCode::NotFound => "not_found",
            ErrorCode::CoreUnavailable => "core_unavailable",
            ErrorCode::TooLarge => "too_large",
            ErrorCode::Expired => "expired",
            ErrorCode::Duplicate => "duplicate",
            ErrorCode::Busy => "busy",
            ErrorCode::Held => "held",
            ErrorCode::Internal => "internal",
            ErrorCode::ReadOnly => "read_only",
            ErrorCode::OutcomeUnknown => "outcome_unknown",
            ErrorCode::ProtectedPath => "protected_path",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}: {message}", .code.as_str())]
pub struct OpError {
    pub code: ErrorCode,
    pub message: String,
}

fn invalid(m: impl Into<String>) -> OpError {
    OpError { code: ErrorCode::Invalid, message: m.into() }
}

fn params<T: for<'de> Deserialize<'de>>(v: &Value) -> Result<T, OpError> {
    serde_json::from_value(v.clone()).map_err(|e| invalid(e.to_string()))
}

impl Op {
    /// The op allow-list: parses and validates `params` for `name`.
    pub fn parse(name: &str, p: &Value) -> Result<Op, OpError> {
        let empty = |op: Op| -> Result<Op, OpError> { params::<Empty>(p).map(|_| op) };
        let op = match name {
            "sync.snapshot" => empty(Op::SyncSnapshot)?,
            "workspace.get" => empty(Op::WorkspaceGet)?,
            "agents.detect" => empty(Op::AgentsDetect)?,
            "registry.sightings" => empty(Op::RegistrySightings)?,
            "workspace.edit" => {
                let w: WorkspaceEditParams = params(p)?;
                if w.edits.is_empty() || w.edits.len() > crate::edits::MAX_EDITS {
                    return Err(invalid("a batch holds 1 to 64 edits"));
                }
                for e in &w.edits {
                    e.check().map_err(invalid)?;
                }
                Op::WorkspaceEdit(w)
            }
            "terminal.start" => {
                let s: TerminalStartParams = params(p)?;
                s.check().map_err(invalid)?;
                Op::TerminalStart(Box::new(s))
            }
            "terminal.find" => {
                let f: TerminalFindParams = params(p)?;
                if !ids::is_op_id(&f.op_id) {
                    return Err(invalid("op_id is not an op id"));
                }
                Op::TerminalFind(f)
            }
            "terminal.end" => {
                let e: TerminalEndParams = params(p)?;
                check_address(&e.address).map_err(invalid)?;
                if e.confirm != "end" {
                    return Err(invalid("terminal.end needs confirm:'end'"));
                }
                Op::TerminalEnd(AddressParams { address: e.address })
            }
            "terminal.mark" => {
                let m: TerminalMarkParams = params(p)?;
                check_address(&m.address).map_err(invalid)?;
                if m.seen.is_none() && m.pinned.is_none() {
                    return Err(invalid("terminal.mark needs seen or pinned"));
                }
                Op::TerminalMark(m)
            }
            "terminal.read" => {
                let r: TerminalReadParams = params(p)?;
                check_address(&r.address).map_err(invalid)?;
                if !(limits::READ_LINES_MIN..=limits::READ_LINES_MAX).contains(&r.lines) {
                    return Err(invalid("lines is 1 to 200"));
                }
                Op::TerminalRead(r)
            }
            "stream.open" => {
                let s: StreamOpenParams = params(p)?;
                check_address(&s.address).map_err(invalid)?;
                check_size(s.cols, s.rows).map_err(invalid)?;
                if s.history > limits::HISTORY_MAX {
                    return Err(invalid("history is 0 to 2000"));
                }
                Op::StreamOpen(s)
            }
            "lease.take" => {
                let a: AddressParams = params(p)?;
                check_address(&a.address).map_err(invalid)?;
                Op::LeaseTake(a)
            }
            "lease.release" => {
                let r: LeaseReleaseParams = params(p)?;
                check_address(&r.address).map_err(invalid)?;
                Op::LeaseRelease(r)
            }
            "agent.answer" => {
                let a: AgentAnswerParams = params(p)?;
                check_address(&a.address).map_err(invalid)?;
                Op::AgentAnswer(a)
            }
            _ if name.starts_with("files.") => {
                let op = name.strip_prefix("files.").and_then(|o| FILES_READ_OPS.iter().chain(FILES_WRITE_OPS.iter()).find(|x| **x == o)).copied().ok_or_else(|| invalid(format!("unknown op {name:?}")))?;
                let f: FilesParams = params(p)?;
                if !ids::is_doc_id(&f.root) {
                    return Err(invalid("root is not a root id"));
                }
                check_path(&f.path, false).map_err(invalid)?;
                if let Some(to) = &f.to {
                    check_path(to, false).map_err(invalid)?;
                }
                if f.transfer.as_deref().is_some_and(|t| !paths::is_transfer_id(t)) {
                    return Err(invalid("transfer is not a transfer id"));
                }
                // base64url without padding (S14): 256 KiB is at most 349,526 characters.
                if f.data.as_ref().is_some_and(|d| d.len() > (limits::TRANSFER_CHUNK * 4).div_ceil(3)) {
                    return Err(OpError { code: ErrorCode::TooLarge, message: "a chunk is 256 KiB or less".into() });
                }
                Op::Files { op, params: f }
            }
            _ if name.starts_with("git.") => {
                let op = name.strip_prefix("git.").and_then(|o| GIT_READ_OPS.iter().chain(GIT_WRITE_OPS.iter()).find(|x| **x == o)).copied().ok_or_else(|| invalid(format!("unknown op {name:?}")))?;
                let g: GitParams = params(p)?;
                if !ids::is_doc_id(&g.root) {
                    return Err(invalid("root is not a root id"));
                }
                for path in g.paths.iter().flatten().chain(g.path.iter()) {
                    check_path(path, false).map_err(invalid)?;
                }
                if g.message.as_ref().is_some_and(|m| m.len() > limits::TASK_MAX_BYTES || has_terminal_controls(m)) {
                    return Err(invalid("the commit message is 4 KiB or less, without control characters other than newline and tab"));
                }
                // A worktree name becomes a directory name: no '/' and no device name. A base is
                // any ref (origin/main).
                if let Some(n) = &g.name {
                    paths::check_ref_name(n, true).map_err(invalid)?;
                }
                if let Some(b) = &g.base {
                    paths::check_ref_name(b, false).map_err(invalid)?;
                }
                Op::Git { op, params: g }
            }
            _ => return Err(invalid(format!("unknown op {name:?}"))),
        };
        Ok(op)
    }

    pub fn name(&self) -> String {
        match self {
            Op::SyncSnapshot => "sync.snapshot".into(),
            Op::WorkspaceGet => "workspace.get".into(),
            Op::WorkspaceEdit(_) => "workspace.edit".into(),
            Op::TerminalStart(_) => "terminal.start".into(),
            Op::TerminalFind(_) => "terminal.find".into(),
            Op::TerminalEnd(_) => "terminal.end".into(),
            Op::TerminalMark(_) => "terminal.mark".into(),
            Op::TerminalRead(_) => "terminal.read".into(),
            Op::StreamOpen(_) => "stream.open".into(),
            Op::LeaseTake(_) => "lease.take".into(),
            Op::LeaseRelease(_) => "lease.release".into(),
            Op::AgentAnswer(_) => "agent.answer".into(),
            Op::AgentsDetect => "agents.detect".into(),
            Op::Files { op, .. } => format!("files.{op}"),
            Op::Git { op, .. } => format!("git.{op}"),
            Op::RegistrySightings => "registry.sightings".into(),
        }
    }

    /// Capabilities the local policy must allow.
    pub fn capabilities(&self) -> Vec<Capability> {
        use Capability::*;
        match self {
            Op::WorkspaceEdit(w) => {
                let mut c = vec![LayoutEdit];
                if crate::edits::needs_end(&w.edits) {
                    c.push(End);
                }
                // A space folder is where the desktop starts that space's new terminals.
                if crate::edits::folders(&w.edits).next().is_some() {
                    c.push(Start);
                }
                c
            }
            Op::TerminalStart(_) => vec![Start],
            Op::TerminalEnd(_) => vec![End],
            Op::StreamOpen(s) if s.want == Want::Control => vec![View, Control],
            Op::LeaseTake(_) => vec![Control],
            Op::AgentAnswer(_) => vec![AgentAnswer, Control],
            Op::Files { .. } => vec![Files],
            // S14 narrowing: git writes need `git_write` too (default off).
            Op::Git { op, .. } if GIT_WRITE_OPS.contains(op) => vec![Git, GitWrite],
            Op::Git { .. } => vec![Git],
            _ => vec![View],
        }
    }

    /// Client-chosen folders where terminals will start: terminal.start `cwd` and
    /// `place.new_space.folder`, and non-empty `space.set_folder` folders. Each passed
    /// [`paths::check_path`]; the endpoint canonicalizes each and requires it under
    /// `policy.start_roots` (refusing with `invalid` otherwise), like a cwd.
    pub fn start_paths(&self) -> Vec<&str> {
        match self {
            Op::TerminalStart(s) => {
                let mut v: Vec<&str> = s.cwd.iter().map(String::as_str).collect();
                if let Place::NewSpace { folder, .. } = &s.place
                    && !folder.is_empty()
                {
                    v.push(folder);
                }
                v
            }
            Op::WorkspaceEdit(w) => crate::edits::folders(&w.edits).collect(),
            _ => Vec::new(),
        }
    }

    /// Interactive ops need an op_id and a fresh issued_at, and are deduplicated.
    pub fn interactive(&self) -> bool {
        match self {
            Op::TerminalStart(_) | Op::TerminalEnd(_) | Op::AgentAnswer(_) | Op::LeaseTake(_) => true,
            Op::WorkspaceEdit(w) => crate::edits::is_interactive(&w.edits),
            Op::Files { op, .. } => FILES_WRITE_OPS.contains(op),
            Op::Git { op, .. } => GIT_WRITE_OPS.contains(op),
            _ => false,
        }
    }

    /// Parses a `res` result answering this op (see [`OpResult::parse`]).
    pub fn parse_result(&self, result: &Value) -> Result<OpResult, WireError> {
        OpResult::parse(&self.name(), result)
    }

    pub fn timeout_ms(&self) -> u64 {
        match self {
            Op::TerminalStart(_) => limits::TIMEOUT_START_MS,
            Op::Files { .. } | Op::Git { .. } => limits::TIMEOUT_FILES_GIT_MS,
            _ => limits::TIMEOUT_DOC_MS,
        }
    }
}

impl Request {
    /// The whole pre-execution gate except deduplication and policy: client, op allow-list,
    /// op_id presence for interactive ops and issued_at freshness (`hub_now_ms` = now + clock_offset).
    pub fn parse_op(&self, hub_now_ms: u64) -> Result<Op, OpError> {
        self.client.check().map_err(invalid)?;
        let op = Op::parse(&self.op, &self.params)?;
        if let Some(id) = &self.op_id
            && !ids::is_op_id(id)
        {
            return Err(invalid("op_id is not an op id"));
        }
        if op.interactive() {
            if self.op_id.is_none() {
                return Err(invalid("an interactive op needs an op_id"));
            }
            if self.issued_at.abs_diff(hub_now_ms) > limits::ISSUED_AT_SKEW_MS {
                return Err(OpError { code: ErrorCode::Expired, message: "issued_at is more than 15 s from Hub time".into() });
            }
        }
        Ok(op)
    }
}

/// What [`OpDedupe::begin`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum Dedupe {
    /// First time: run it, then [`OpDedupe::finish`].
    New,
    /// The same op_id is still running: answer `duplicate` without a result.
    Running,
    /// Already done: answer `duplicate` with the original result; never run it again.
    Done(Value),
}

/// op_id deduplication for interactive ops (connector LRU: 10,000 entries, 24 h).
#[derive(Debug, Default)]
pub struct OpDedupe {
    order: std::collections::VecDeque<(String, u64)>,
    seen: std::collections::HashMap<String, Option<Value>>,
}

impl OpDedupe {
    fn prune(&mut self, now_ms: u64) {
        while let Some((id, at)) = self.order.front() {
            if self.order.len() > limits::OP_DEDUPE_ENTRIES || now_ms.saturating_sub(*at) > limits::OP_DEDUPE_MS {
                self.seen.remove(id);
                self.order.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn begin(&mut self, op_id: &str, now_ms: u64) -> Dedupe {
        self.prune(now_ms);
        match self.seen.get(op_id) {
            Some(None) => Dedupe::Running,
            Some(Some(v)) => Dedupe::Done(v.clone()),
            None => {
                self.seen.insert(op_id.to_owned(), None);
                self.order.push_back((op_id.to_owned(), now_ms));
                self.prune(now_ms);
                Dedupe::New
            }
        }
    }

    /// Records the result (success or error) a replay will get.
    pub fn finish(&mut self, op_id: &str, result: Value) {
        if let Some(slot) = self.seen.get_mut(op_id) {
            *slot = Some(result);
        }
    }

    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }
}

/// Checks a policy against an op.
/// The refusal of a git write while `git_write` is off (S14 narrowing, 2026-11-28).
pub const GIT_WRITE_OFF: &str = "Commits are off on this machine: stage, unstage, commit and new worktrees or branches need \"Git: commits and branches\" (git_write) turned on in this computer's Ecosystem settings, or herdr-rea-connector policy set capabilities.git_write=true";

pub fn allowed_by(policy: &Policy, op: &Op) -> Result<(), OpError> {
    if !policy.remote_access {
        return Err(OpError { code: ErrorCode::CapabilityDisabled, message: "remote access is off on this machine".into() });
    }
    match op.capabilities().into_iter().find(|c| !policy.capabilities.allows(*c)) {
        Some(Capability::GitWrite) => Err(OpError { code: ErrorCode::CapabilityDisabled, message: GIT_WRITE_OFF.into() }),
        Some(c) => Err(OpError { code: ErrorCode::CapabilityDisabled, message: format!("{c:?} is off on this machine") }),
        None => Ok(()),
    }
}

/// One line of an `events.subscribe` channel.
#[derive(Clone, Debug, PartialEq)]
pub enum CoreLine {
    /// `{"method":"event","params":{type, terminal?, machine?, seq, data}}`: newer than the cursor.
    Event(Value),
    /// `{"method":"missed","params":{seq, terminals}}`: the subscriber fell behind; this is a fresh
    /// snapshot. Re-read the documents too.
    Missed(Value),
    /// `{"method":"heartbeat"}` every 15 s.
    Heartbeat,
}

/// Reassembles the JSON lines of an event channel across DATA frames (a frame boundary can fall
/// anywhere in a line) and applies the core's cursor rule: after a snapshot (`subscribe` reply or
/// `missed`), events whose seq is not above it are dropped.
#[derive(Debug, Default)]
pub struct CoreLines {
    pending: Vec<u8>,
    seq: u64,
}

impl CoreLines {
    /// `seq` from the events.subscribe reply.
    pub fn new(seq: u64) -> Self {
        CoreLines { pending: Vec::new(), seq }
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Bytes of an incomplete line held back.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Feeds one DATA frame. A line longer than 16 MiB ends the subscription (`TooLarge`);
    /// unparseable lines are skipped.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<CoreLine>, WireError> {
        let mut out = Vec::new();
        let mut start = 0;
        for (i, b) in bytes.iter().enumerate() {
            if *b != b'\n' {
                continue;
            }
            let line = if self.pending.is_empty() {
                &bytes[start..i]
            } else {
                self.pending.extend_from_slice(&bytes[start..i]);
                &self.pending[..]
            };
            let parsed = serde_json::from_slice::<Value>(line).ok();
            self.pending.clear();
            start = i + 1;
            let Some(msg) = parsed else { continue };
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            match msg.get("method").and_then(Value::as_str) {
                Some("event") => {
                    let seq = params.get("seq").and_then(Value::as_u64);
                    if seq.is_none_or(|s| s > self.seq) {
                        self.seq = seq.unwrap_or(self.seq);
                        out.push(CoreLine::Event(params));
                    }
                }
                Some("missed") => {
                    self.seq = params.get("seq").and_then(Value::as_u64).unwrap_or(self.seq);
                    out.push(CoreLine::Missed(params));
                }
                Some("heartbeat") => out.push(CoreLine::Heartbeat),
                _ => {}
            }
        }
        self.pending.extend_from_slice(&bytes[start..]);
        if self.pending.len() > limits::CORE_EVENT_LINE_MAX {
            self.pending.clear();
            return Err(WireError::TooLarge);
        }
        Ok(out)
    }
}

/// Parses a core version (`0.1.22`, `hc 0.1.22`) for comparisons.
pub fn semver(v: &str) -> (u64, u64, u64) {
    let mut p = v.trim().trim_start_matches("hc ").split(['.', '-']).map(|n| n.parse::<u64>().unwrap_or(0));
    (p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> ClientRef {
        ClientRef { client_id: ids::encode_id(ids::IdKind::Client, [1; 16]), session: "0011aabb".into(), device_id: None, label: "Firefox · phone".into() }
    }

    fn req(op: &str, params: Value, op_id: Option<&str>, issued_at: u64) -> Request {
        Request { id: 1, op: op.into(), op_id: op_id.map(Into::into), issued_at, client: client(), params }
    }

    #[test]
    fn tagged_messages_round_trip_and_refuse_unknown_fields() {
        let m: HubMsg = serde_json::from_value(json!({"t": "stream.credit", "stream_id": 3, "bytes": 65536})).unwrap();
        assert_eq!(m, HubMsg::StreamCredit(StreamCredit { stream_id: 3, bytes: 65536 }));
        assert_eq!(serde_json::to_value(&m).unwrap(), json!({"t": "stream.credit", "stream_id": 3, "bytes": 65536}));
        assert!(serde_json::from_value::<HubMsg>(json!({"t": "stream.credit", "stream_id": 3, "bytes": 1, "on": "x"})).is_err());
        assert!(serde_json::from_value::<HubMsg>(json!({"t": "exec", "cmd": "rm"})).is_err());
        let ack: HubMsg = serde_json::from_value(json!({"t": "hello.ack"})).unwrap();
        assert_eq!(ack, HubMsg::HelloAck(Empty {}));
        assert!(serde_json::from_value::<HubMsg>(json!({"t": "hello.ack", "x": 1})).is_err());
        let res = ConnectorMsg::Res(Response::err(9, ErrorCode::NotHolder, "no"));
        assert_eq!(serde_json::to_value(&res).unwrap(), json!({"t": "res", "id": 9, "ok": false, "error": {"code": "not_holder", "message": "no"}}));
        // An op past its deadline on the connector has its own code (review S8: never `internal`).
        assert_eq!(serde_json::to_value(ErrorCode::OutcomeUnknown).unwrap(), json!(ErrorCode::OutcomeUnknown.as_str()));
        assert_eq!(serde_json::from_value::<ErrorCode>(json!("outcome_unknown")).unwrap(), ErrorCode::OutcomeUnknown);
        assert_eq!(serde_json::to_value(ErrorCode::ProtectedPath).unwrap(), json!("protected_path"));
        assert_eq!(ErrorCode::ProtectedPath.as_str(), "protected_path");
    }

    /// S14 narrowing review F9: `policy.read_only` (root id -> why) is left out of the JSON while
    /// empty (a Hub from before still reads such a hello), names only known roots, is bounded and
    /// free of control characters (checked on the Hub; the connector's sanitize drops unknown ids
    /// and cleans the text).
    #[test]
    fn read_only_roots_are_checked_and_left_out_while_empty() {
        let lp = LocalPolicy { roots: vec![Root { id: "r1".into(), label: "Work".into(), path: "/home/u/.config/x".into() }], ..Default::default() };
        let mut p = lp.wire();
        assert!(!serde_json::to_string(&p).unwrap().contains("read_only"));
        assert!(p.check().is_ok());
        p.read_only.insert("r1".into(), "it is in AppData".into());
        let text = serde_json::to_string(&p).unwrap();
        assert!(text.contains("\"read_only\":{\"r1\":\"it is in AppData\"}"), "{text}");
        assert_eq!(serde_json::from_str::<Policy>(&text).unwrap(), p);
        assert!(p.check().is_ok());
        let mut bad = p.clone();
        bad.read_only.insert("r9".into(), "x".into());
        assert!(bad.check().is_err(), "an unknown root id");
        let mut bad = p.clone();
        bad.read_only.insert("r1".into(), "x".repeat(READ_ONLY_WHY_MAX + 1));
        assert!(bad.check().is_err(), "too long");
        let mut bad = p.clone();
        bad.read_only.insert("r1".into(), "a\u{1b}[2Jb".into());
        assert!(bad.check().is_err(), "a control character");
        bad.read_only.insert("r9".into(), "gone".into());
        bad.sanitize();
        assert!(bad.check().is_ok() && !bad.read_only.contains_key("r9"), "{:?}", bad.read_only);
    }

    /// S14 narrowing (2026-11-28): git writes need `git_write` besides `git`, reads `git` only; a
    /// policy or hello without the key reads as off, and the key is left out while off.
    #[test]
    fn git_writes_need_their_own_capability_and_old_policies_read_as_off() {
        for w in GIT_WRITE_OPS {
            let op = Op::parse(&format!("git.{w}"), &json!({"root": "r", "paths": ["a"], "message": "m", "name": "x"})).unwrap();
            assert_eq!(op.capabilities(), vec![Capability::Git, Capability::GitWrite], "{w}");
        }
        for r in GIT_READ_OPS {
            let op = Op::parse(&format!("git.{r}"), &json!({"root": "r"})).unwrap();
            assert_eq!(op.capabilities(), vec![Capability::Git], "{r}");
        }
        let old = json!({"view": true, "layout_edit": true, "control": false, "start": false, "end": false, "files": true, "git": true, "agent_answer": false});
        let c: Capabilities = serde_json::from_value(old.clone()).unwrap();
        assert!(c.git && !c.git_write && !c.allows(Capability::GitWrite));
        assert_eq!(serde_json::to_value(c).unwrap(), old, "left out while off");
        let mut on = old.clone();
        on["git_write"] = json!(true);
        let c: Capabilities = serde_json::from_value(on.clone()).unwrap();
        assert!(c.allows(Capability::GitWrite));
        assert_eq!(serde_json::to_value(c).unwrap(), on);
        assert!(!Capabilities::default().git_write);
        let lp: LocalPolicy = serde_json::from_value(json!({"v": 1, "remote_access": true, "capabilities": old, "roots": [], "start_roots": [], "sync": {"prefs": false, "theme": false, "fonts": false, "terminal": false}, "autostart": false})).unwrap();
        assert!(!lp.capabilities.git_write);
    }

    #[test]
    fn binary_frames_carry_data_only() {
        let f = encode_data(7, b"hi").unwrap();
        assert_eq!(f, vec![7, 0, 0, 0, 0, b'h', b'i']);
        assert_eq!(decode_data(&f).unwrap(), (7, &b"hi"[..]));
        assert_eq!(decode_data(&[7, 0, 0, 0, 2]).unwrap_err().close_code(), close::BAD_MESSAGE);
        assert_eq!(encode_data(1, &vec![0; 65537]).unwrap_err(), WireError::TooLarge);
        assert!(decode_data(&[1, 2]).is_err());
    }

    #[test]
    fn ops_are_an_allow_list() {
        let now = 1_000_000;
        let ok = |op: &str, p: Value| req(op, p, None, now).parse_op(now);
        assert_eq!(ok("workspace.get", json!({})).unwrap(), Op::WorkspaceGet);
        for (op, p) in [
            ("terminal.send", json!({"terminal": "t1", "text": "x"})),
            ("machine.exec", json!({})),
            ("doc.set", json!({})),
            ("workspace.get", json!({"on": "x"})),
            ("terminal.read", json!({"address": "x/t3", "lines": 5})),
            ("terminal.read", json!({"address": "main", "lines": 5})),
            ("terminal.read", json!({"address": "t3", "lines": 500})),
            ("stream.open", json!({"stream_id": 1, "address": "t1", "cols": 80, "rows": 24, "want": "control", "fit": "keep", "history": 0, "resumed": false, "display": {}})),
            ("stream.open", json!({"stream_id": 1, "address": "t1", "cols": 5000, "rows": 24, "want": "control", "fit": "keep", "history": 0, "resumed": false})),
            ("files.exec", json!({"root": "r", "path": "a"})),
            ("files.list", json!({"root": "r", "path": "../etc"})),
            ("files.list", json!({"root": "r", "path": "/etc"})),
            ("files.list", json!({"root": "r", "path": "a:ads"})),
            ("files.list", json!({"root": "r", "path": "\\\\?\\C:\\x"})),
            ("git.status", json!({"root": "r", "argv": ["--upload-pack=x"]})),
            ("git.diff", json!({"root": "r", "paths": ["../../x"]})),
        ] {
            assert!(ok(op, p.clone()).is_err(), "{op} {p}");
        }
        assert!(ok("files.list", json!({"root": "r", "path": ""})).is_ok(), "the root itself");
        assert!(ok("git.diff", json!({"root": "r", "path": "src/main.rs", "staged": true})).is_ok());
    }

    #[test]
    fn terminal_start_validates_agents_tasks_cwd_and_place() {
        let now = 5_000_000;
        let place = json!({"none": {}});
        let start = |p: Value| req("terminal.start", p, Some("op_00000000000000000000000001"), now).parse_op(now);
        assert!(start(json!({"kind": "shell", "cols": 80, "rows": 24, "place": place})).is_ok());
        assert!(start(json!({"kind": "agent", "agent_id": "claude", "task": "fix the bug", "cwd": "/home/u/p", "cols": 80, "rows": 24, "place": place})).is_ok());
        for bad in [
            json!({"kind": "agent", "agent_id": "claude", "task": "--dangerously-skip-permissions", "cols": 80, "rows": 24, "place": place}),
            json!({"kind": "agent", "agent_id": "Claude;rm", "cols": 80, "rows": 24, "place": place}),
            json!({"kind": "shell", "argv": ["sh"], "cols": 80, "rows": 24, "place": place}),
            json!({"kind": "shell", "env": {"X": "1"}, "cols": 80, "rows": 24, "place": place}),
            json!({"kind": "shell", "cwd": "relative/dir", "cols": 80, "rows": 24, "place": place}),
            json!({"kind": "shell", "cwd": "/home/../etc", "cols": 80, "rows": 24, "place": place}),
            json!({"kind": "shell", "name": "t7", "cols": 80, "rows": 24, "place": place}),
            json!({"kind": "shell", "cols": 80, "rows": 24, "place": {"new_tab": {"space_id": "sp1", "tab_id": "tb1", "tab_name": "", "pane_id": "p1"}}}),
            json!({"kind": "agent", "agent_id": "claude", "task": "x".repeat(4097), "cols": 80, "rows": 24, "place": place}),
        ] {
            assert!(start(bad.clone()).is_err(), "{bad}");
        }
        let no_op_id = req("terminal.start", json!({"kind": "shell", "cols": 80, "rows": 24, "place": place}), None, now).parse_op(now);
        assert!(no_op_id.is_err());
        let stale = req("terminal.start", json!({"kind": "shell", "cols": 80, "rows": 24, "place": place}), Some("op_00000000000000000000000001"), now - 15_001).parse_op(now);
        assert_eq!(stale.unwrap_err().code, ErrorCode::Expired);
    }

    #[test]
    fn capabilities_and_interactivity() {
        let w = Op::parse("workspace.edit", &json!({"base_version": 3, "edits": [{"op": "space.remove", "space_id": "sp1", "terminals": "end"}]})).unwrap();
        assert_eq!(w.capabilities(), vec![Capability::LayoutEdit, Capability::End]);
        assert!(w.interactive());
        let r = Op::parse("workspace.edit", &json!({"base_version": null, "edits": [{"op": "space.rename", "space_id": "sp1", "name": "x"}]})).unwrap();
        assert!(!r.interactive());
        let mut policy = LocalPolicy::default().wire();
        assert!(allowed_by(&policy, &r).is_ok());
        assert_eq!(allowed_by(&policy, &w).unwrap_err().code, ErrorCode::CapabilityDisabled);
        let take = Op::parse("lease.take", &json!({"address": "t1"})).unwrap();
        assert!(allowed_by(&policy, &take).is_err());
        policy.capabilities.control = true;
        assert!(allowed_by(&policy, &take).is_ok());
        policy.remote_access = false;
        assert!(allowed_by(&policy, &r).is_err());
        assert!(Op::parse("git.commit", &json!({"root": "r", "message": "m"})).unwrap().interactive());
        assert!(!Op::parse("git.status", &json!({"root": "r"})).unwrap().interactive());
        assert_eq!(Op::parse("files.read_chunk", &json!({"root": "r", "path": "a", "offset": 0})).unwrap().timeout_ms(), 60_000);
    }

    #[test]
    fn events_from_other_machines_and_other_docs_are_dropped() {
        assert_eq!(project_event(&json!({"type": "doc", "data": {"name": "herdr-app", "version": 4}, "seq": 1})), CoreEvent::Doc { name: "herdr-app".into(), version: 4 });
        assert_eq!(project_event(&json!({"type": "doc", "data": {"name": "rea.control", "version": 4}, "machine": "rmt"})), CoreEvent::Ignore);
        assert_eq!(project_event(&json!({"type": "doc", "data": {"name": "other.doc", "version": 4}})), CoreEvent::Ignore);
        assert_eq!(project_event(&json!({"type": "size", "terminal": "rmt/t1", "data": {"cols": 1, "rows": 2}})), CoreEvent::Ignore);
        assert_eq!(project_event(&json!({"type": "size", "terminal": "t1", "machine": "rmt", "data": {"cols": 1, "rows": 2}})), CoreEvent::Ignore);
        assert_eq!(project_event(&json!({"type": "newkind", "terminal": "t1", "data": {}})), CoreEvent::Ignore);
        let CoreEvent::Terminal(ev) = project_event(&json!({"type": "labels", "terminal": "t1", "seq": 5, "data": {"labels": {"herdr.space": "sp", "x.secret": "y"}, "record": {"address": "t1"}}})) else { panic!() };
        assert_eq!(ev.data, json!({"labels": {"herdr.space": "sp"}}));
        // The core's status event has no status_ms or turn: the connector must stamp it.
        let CoreEvent::Status(ev) = project_event(&json!({"type": "status", "terminal": "t2", "data": {"status": {"state": "blocked", "kind": "permission", "app": "claude", "msg": "Run\u{1b}[31m rm?\u{202E}", "title": "t"}, "records": {"x": 1}, "reported": true}})) else { panic!() };
        assert_eq!(ev.data, json!({"status": {"state": "blocked", "kind": "permission", "app": "claude", "msg": "Run[31m rm?", "title": "t", "progress": null}, "reported": true, "status_ms": null, "turn": null}));
        let CoreEvent::Terminal(ev) = project_event(&json!({"type": "foreground", "terminal": "t2", "data": {"pid": 9, "name": "vim", "argv": ["vim", "secret.txt"], "cwd": "/home/u"}})) else { panic!() };
        assert_eq!(ev.data, json!({"pid": 9, "name": "vim"}));
        assert!(EvKind::Size.coalesced() && !EvKind::Status.coalesced());
    }

    #[test]
    fn terminal_facts_project_a_core_record() {
        let rec = json!({"address": "t3", "name": "api", "state": "live", "pid": 1234, "created_ms": 99, "cwd": "/w", "title": "x\u{0}y", "argv": ["bash", "-l"],
            "foreground": {"pid": 1240, "name": "node", "argv": ["node"], "cwd": "/w"}, "status": null, "status_ms": null, "turn": 2, "reported": false, "keep": true,
            "cols": 80, "rows": 24, "reason": null, "exit_code": null, "labels": {"herdr.space": "sp1", "token": "s3cret"}, "screen": "exact"});
        let f = TerminalFacts::from_core(&rec).unwrap();
        assert_eq!((f.title.as_str(), f.argv0.as_deref(), f.pid, f.foreground.as_ref().map(|x| x.pid)), ("xy", Some("bash"), Some(1234), Some(1240)));
        assert_eq!(f.labels.len(), 1);
        let back: TerminalFacts = serde_json::from_value(serde_json::to_value(&f).unwrap()).unwrap();
        assert_eq!(back, f);
        assert!(TerminalFacts::from_core(&json!({"address": "rmt/t3"})).is_none());
    }

    #[test]
    fn large_docs_travel_in_parts_and_reassemble() {
        let big = json!({"spaces": [{"id": "s", "name": "é".repeat(400_000)}]});
        let msgs = doc_messages(Some(2), 7, "herdr-app", 12, &big);
        assert_eq!(msgs.len(), 4, "800 KB of text in 256 KiB slices");
        let mut asm = DocAssembler::default();
        let mut out = None;
        for m in msgs.into_iter().rev() {
            let ConnectorMsg::DocPart(p) = m else { panic!() };
            assert!(p.data.len() <= limits::DOC_PART_SLICE);
            out = asm.add(p).unwrap();
        }
        let d = out.unwrap();
        assert_eq!((d.value, d.version, d.snap), (big, 12, Some(2)));
        let small = doc_messages(None, 1, "rea.control", 1, &json!({"v": 1}));
        assert!(matches!(&small[0], ConnectorMsg::Doc(d) if d.snap.is_none()));
        let mut asm = DocAssembler::default();
        let bad = DocPart { snap: None, xfer: 1, name: "herdr-app".into(), version: 1, i: 0, n: 1, sha256: "00".into(), data: "{}".into() };
        assert!(asm.add(bad).is_err());
        let other = DocPart { snap: None, xfer: 2, name: "other".into(), version: 1, i: 0, n: 1, sha256: ids::sha256_hex(b"{}"), data: "{}".into() };
        assert!(asm.add(other).is_err());
    }

    #[test]
    fn event_lines_reassemble_across_every_frame_boundary() {
        let text = concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"event\",\"params\":{\"type\":\"doc\",\"data\":{\"name\":\"rea.control\",\"version\":2},\"seq\":8}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"heartbeat\",\"params\":{}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"event\",\"params\":{\"type\":\"size\",\"terminal\":\"t1\",\"data\":{\"cols\":90,\"rows\":30},\"seq\":9}}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"event\",\"params\":{\"type\":\"title\",\"terminal\":\"t1\",\"data\":{\"title\":\"\\u00e9\u{e9}\"},\"seq\":10}}\n"
        )
        .as_bytes();
        let whole = CoreLines::new(7).push(text).unwrap();
        assert_eq!(whole.len(), 4);
        // Every split point, and byte-by-byte.
        for cut in 0..text.len() {
            let mut l = CoreLines::new(7);
            let mut got = l.push(&text[..cut]).unwrap();
            got.extend(l.push(&text[cut..]).unwrap());
            assert_eq!(got, whole, "cut at {cut}");
            assert_eq!(l.pending(), 0);
        }
        let mut l = CoreLines::new(7);
        let got: Vec<CoreLine> = text.iter().flat_map(|b| l.push(std::slice::from_ref(b)).unwrap()).collect();
        assert_eq!(got, whole);
        assert_eq!(l.seq(), 10);
    }

    #[test]
    fn event_lines_follow_the_cursor_and_missed_snapshots() {
        let ev = |seq: u64| format!("{{\"method\":\"event\",\"params\":{{\"type\":\"turn\",\"terminal\":\"t1\",\"data\":{{\"turn\":1}},\"seq\":{seq}}}}}\n");
        let mut l = CoreLines::new(5);
        assert!(l.push(ev(5).as_bytes()).unwrap().is_empty(), "at the snapshot: already in it");
        assert_eq!(l.push(ev(6).as_bytes()).unwrap().len(), 1);
        let missed = l.push(b"{\"method\":\"missed\",\"params\":{\"seq\":20,\"terminals\":[]}}\n").unwrap();
        assert!(matches!(&missed[0], CoreLine::Missed(p) if p["seq"] == 20));
        assert!(l.push(ev(19).as_bytes()).unwrap().is_empty());
        assert_eq!(l.push(ev(21).as_bytes()).unwrap().len(), 1);
        assert!(l.push(b"not json\n").unwrap().is_empty());
        let mut big = CoreLines::new(0);
        assert_eq!(big.push(&vec![b'x'; limits::CORE_EVENT_LINE_MAX + 1]), Err(WireError::TooLarge));
    }

    #[test]
    fn op_ids_run_once_and_replays_get_the_original_result() {
        let mut d = OpDedupe::default();
        assert_eq!(d.begin("op_a", 0), Dedupe::New);
        assert_eq!(d.begin("op_a", 1), Dedupe::Running);
        d.finish("op_a", json!({"address": "t4"}));
        assert_eq!(d.begin("op_a", 2), Dedupe::Done(json!({"address": "t4"})));
        assert_eq!(d.begin("op_a", limits::OP_DEDUPE_MS + 1), Dedupe::New, "forgotten after 24 h");
        let mut d = OpDedupe::default();
        for i in 0..=limits::OP_DEDUPE_ENTRIES {
            d.begin(&format!("op_{i}"), 5);
        }
        assert_eq!(d.len(), limits::OP_DEDUPE_ENTRIES);
        assert_eq!(d.begin("op_0", 5), Dedupe::New, "the oldest went first");
        assert_eq!(d.begin(&format!("op_{}", limits::OP_DEDUPE_ENTRIES), 5), Dedupe::Running);
    }

    #[test]
    fn semver_orders_core_versions() {
        assert!(semver("0.1.22") >= semver(MIN_CORE_VERSION));
        assert!(semver("hc 0.1.18") < semver(MIN_CORE_VERSION));
        assert!(semver("0.2.0") > semver("0.1.99"));
    }

    #[test]
    fn non_ascii_paths_never_panic_and_windows_escapes_are_refused() {
        let now = 1_000_000;
        let op = |name: &str, p: Value, op_id: Option<&str>| req(name, p, op_id, now).parse_op(now);
        let id = Some("op_00000000000000000000000001");
        // The review's panicking inputs: accepted now (they are ordinary names).
        assert!(op("files.list", json!({"root": "r", "path": "naïve.txt"}), None).is_ok());
        assert!(op("files.list", json!({"root": "r", "path": "a中文"}), None).is_ok());
        assert!(op("git.diff", json!({"root": "r", "path": "abé"}), None).is_ok());
        assert!(op("files.rename", json!({"root": "r", "path": "a", "to": "naïve"}), id).is_ok());
        let start = |cwd: &str| op("terminal.start", json!({"kind": "shell", "cwd": cwd, "cols": 80, "rows": 24, "place": {"none": {}}}), id);
        assert!(start("ab€").is_err(), "relative: refused without a panic");
        assert!(start("/home/ab€").is_ok());
        for bad in ["\\Users\\me\\.ssh\\id_ed25519", "CON", "sub\\COM1.txt", "x.", "x ", "..\\x", "\\\\srv\\share"] {
            assert!(op("files.read_chunk", json!({"root": "r", "path": bad, "offset": 0}), None).is_err(), "{bad:?}");
        }
        // Op::parse never panics on arbitrary strings in any path-like field.
        let samples = ["", "a", "é", "aé", "abé", "ab€x", "a中文", "😀😀", "C:é", "Cé\\", "a:é", "\\é", "é\\..", "\u{202E}", "C:\\é"];
        for a in samples {
            for b in samples {
                let p = format!("{a}{b}");
                let _ = Op::parse("files.move", &json!({"root": "r", "path": p, "to": p}));
                let _ = Op::parse("git.stage", &json!({"root": "r", "paths": [p]}));
                let _ = Op::parse("git.worktree_add", &json!({"root": "r", "name": p, "base": p}));
                let _ = Op::parse("files.write_chunk", &json!({"root": "r", "path": "a", "transfer": p}));
                let _ = Op::parse("terminal.start", &json!({"kind": "shell", "cwd": p, "cols": 80, "rows": 24, "place": {"none": {}}}));
                let _ = Op::parse("workspace.edit", &json!({"edits": [{"op": "space.set_folder", "space_id": "sp1", "folder": p}]}));
            }
        }
    }

    #[test]
    fn upload_chunks_are_256_kib_of_base64url_at_most() {
        let chunk = |n: usize| Op::parse("files.write_chunk", &json!({"root": "r", "path": "a", "transfer": "tr_1", "offset": 0, "data": crate::ids::b64u_encode(&vec![0u8; n])}));
        assert!(chunk(limits::TRANSFER_CHUNK).is_ok());
        assert_eq!(chunk(limits::TRANSFER_CHUNK + 1).unwrap_err().code, ErrorCode::TooLarge);
    }

    #[test]
    fn worktree_names_and_transfer_ids_are_not_paths() {
        let g = |name: &str, base: &str| Op::parse("git.worktree_add", &json!({"root": "r", "name": name, "base": base}));
        assert!(g("fix-123", "origin/main").is_ok());
        for (n, b) in [("../../../home/u/.config/autostart", "main"), ("/tmp/evil", "main"), ("a/b", "main"), ("CON", "main"), ("x", "../x"), ("x", "a..b"), ("x", "-x"), ("x.lock", "main")] {
            assert!(g(n, b).is_err(), "{n} {b}");
        }
        let f = |t: &str| Op::parse("files.write_chunk", &json!({"root": "r", "path": "a", "transfer": t, "offset": 0, "data": ""}));
        assert!(f("op_01hzx4p0a8m3k6r9t2w5y7z1c8").is_ok());
        assert!(f("../../../tmp/x\u{1b}[2J").is_err());
    }

    #[test]
    fn space_folders_are_local_absolute_paths_that_need_start() {
        let set = |folder: &str| Op::parse("workspace.edit", &json!({"edits": [{"op": "space.set_folder", "space_id": "sp1", "folder": folder}]}));
        for bad in ["\\\\attacker.example\\share", "//attacker/share", "../../etc", "relative", "C:\\x\\NUL"] {
            assert!(set(bad).is_err(), "{bad}");
        }
        let w = set("/home/u/src").unwrap();
        assert_eq!(w.capabilities(), vec![Capability::LayoutEdit, Capability::Start]);
        assert_eq!(w.start_paths(), vec!["/home/u/src"]);
        assert!(allowed_by(&LocalPolicy::default().wire(), &w).is_err(), "start is off by default");
        let home = set("").unwrap();
        assert_eq!((home.capabilities(), home.start_paths()), (vec![Capability::LayoutEdit], Vec::<&str>::new()));
        let p = json!({"kind": "shell", "cwd": "/w", "cols": 80, "rows": 24, "place": {"new_space": {"space_id": format!("sp{}", "01".repeat(16)), "name": "", "folder": "/srv/x", "tab_id": format!("tb{}", "02".repeat(16)), "tab_name": "", "pane_id": format!("p{}", "03".repeat(16))}}});
        assert_eq!(Op::parse("terminal.start", &p).unwrap().start_paths(), vec!["/w", "/srv/x"]);
        let mut unc = p.clone();
        unc["place"]["new_space"]["folder"] = json!("\\\\attacker\\share");
        assert!(Op::parse("terminal.start", &unc).is_err());
    }

    #[test]
    fn edit_failures_carry_the_failing_edit_and_the_version() {
        use crate::edits::{EditError, EditErrorCode};
        let f = EditFailure::Edit { error: EditError { code: EditErrorCode::NameChanged, failing_edit: Some(1), message: "the name changed since it was shown".into() }, current_version: 9 };
        let r = Response::err_body(4, ErrorBody::from(&f));
        let v = serde_json::to_value(ConnectorMsg::Res(r)).unwrap();
        assert_eq!(v, json!({"t": "res", "id": 4, "ok": false, "error": {"code": "name_changed", "message": "the name changed since it was shown", "failing_edit": 1, "current_version": 9}}));
        assert_eq!(serde_json::from_value::<ConnectorMsg>(v).unwrap(), ConnectorMsg::Res(Response::err_body(4, ErrorBody::from(&f))));
        let e = ErrorBody::from(&EditFailure::ConflictExhausted { current_version: 12 });
        assert_eq!((e.code, e.failing_edit, e.current_version), (ErrorCode::ConflictExhausted, None, Some(12)));
        let e = ErrorBody::from(&EditFailure::Store(crate::StoreError::Unavailable("gone".into())));
        assert_eq!((e.code, e.current_version), (ErrorCode::CoreUnavailable, None));
        assert!(serde_json::from_value::<ErrorBody>(json!({"code": "invalid", "message": "", "extra": 1})).is_err());
    }

    #[test]
    fn op_results_are_typed_and_strict() {
        let opened = json!({"mode": "observe", "epoch": null, "holder": {"label": "Desk\u{202E} desktop"}, "enforced": true,
            "terminal": {"address": "t1", "cols": 120, "rows": 32, "state": "live", "pid": 4242, "created_ms": 1}, "resize_notifications": true});
        let OpResult::StreamOpen(o) = OpResult::parse("stream.open", &opened).unwrap() else { panic!() };
        assert_eq!(o.holder.unwrap().label, "Desk desktop", "sanitized again");
        let mut extra = opened.clone();
        extra["terminal"]["display"] = json!({});
        assert!(OpResult::parse("stream.open", &extra).is_err());
        let mut far = opened;
        far["terminal"]["address"] = json!("rmt/t1");
        assert!(OpResult::parse("stream.open", &far).is_err());
        let started = json!({"address": "t7", "pid": 9, "created_ms": 5, "placed": true, "space_id": "sp1", "tab_id": "tb1"});
        assert!(matches!(OpResult::parse("terminal.start", &started).unwrap(), OpResult::TerminalStart(ref t) if t.address == "t7"));
        assert!(OpResult::parse("terminal.find", &json!({"terminal": started})).is_ok());
        assert!(matches!(OpResult::parse("terminal.find", &json!({"terminal": null})).unwrap(), OpResult::TerminalFind(TerminalFound { terminal: None })));
        assert!(OpResult::parse("workspace.edit", &json!({"version": 8, "results": [{"edit_index": 0, "outcome": "applied"}]})).is_ok());
        assert!(OpResult::parse("workspace.edit", &json!({"version": 8, "results": [{"edit_index": 0, "outcome": "applied", "x": 1}]})).is_err());
        assert!(OpResult::parse("workspace.get", &json!({"version": 0, "value": null})).is_ok());
        assert_eq!(OpResult::parse("lease.take", &json!({"epoch": 7})).unwrap(), OpResult::LeaseTake(LeaseTaken { epoch: 7 }));
        assert_eq!(OpResult::parse("sync.snapshot", &json!({"snap": 3})).unwrap(), OpResult::SyncSnapshot(SnapshotStarted { snap: 3 }));
        assert_eq!(OpResult::parse("terminal.read", &json!({"text": "a\u{1b}]52;c;x\u{7}\nb"})).unwrap(), OpResult::TerminalRead(TerminalText { text: "a]52;c;x\nb".into() }));
        assert!(OpResult::parse("terminal.end", &json!({})).is_ok() && OpResult::parse("terminal.end", &json!({"x": 1})).is_err());
        assert!(OpResult::parse("files.list", &json!({"entries": []})).is_ok());
        assert!(OpResult::parse("machine.exec", &json!({})).is_err());
        let op = Op::parse("lease.take", &json!({"address": "t1"})).unwrap();
        let r = Response::ok_typed(3, &LeaseTaken { epoch: 11 });
        assert_eq!(op.parse_result(r.result.as_ref().unwrap()).unwrap().to_value(), json!({"epoch": 11}));
    }

    #[test]
    fn status_events_are_stamped_from_terminal_get() {
        let CoreEvent::Status(mut ev) = project_event(&json!({"type": "status", "terminal": "t1", "seq": 3, "data": {"records": {}, "reported": true, "status": {"app": "x", "state": "working"}}})) else { panic!() };
        assert_eq!(ev.status_data().unwrap().status_ms, None);
        let record = json!({"address": "t1", "status": {"app": "x", "state": "blocked", "kind": "permission", "msg": "hi"}, "status_ms": 1795665027000u64, "turn": 4, "reported": true, "labels": {}});
        assert!(!ev.clone().stamp(&json!({"address": "t2", "status_ms": 1})), "another terminal's record");
        assert!(ev.stamp(&record));
        let d = ev.status_data().unwrap();
        assert_eq!((d.status_ms, d.turn, d.status.unwrap().state.as_str()), (Some(1795665027000), Some(4), "blocked"));
        let mut size = Ev { kind: EvKind::Size, address: "t1".into(), data: json!({"cols": 1, "rows": 2}) };
        assert!(!size.stamp(&record));
    }

    #[test]
    fn the_hub_sanitizes_what_a_connector_sends() {
        let mut facts = serde_json::from_value::<TerminalFacts>(json!({"address": "t1", "name": "n\u{202E}x", "state": "live", "pid": 1, "created_ms": 1, "cwd": "/w\u{1b}", "title": "a\u{1b}[31m\u{202E}b", "argv0": null,
            "foreground": {"pid": 2, "name": "v\u{0}i"}, "status": {"state": "blocked", "kind": null, "app": "c\u{202E}", "msg": "m".repeat(500), "title": null, "progress": 900}, "status_ms": 5, "turn": 1,
            "reported": true, "keep": true, "cols": 80, "rows": 24, "reason": null, "exit_code": null, "labels": {"secret.token": "s3cret", "herdr.space": "x\u{1b}"}})).unwrap();
        let mut msg = ConnectorMsg::Terminals(TerminalsMsg { snap: 1, terminals: vec![facts.clone()] });
        msg.normalize_inbound().unwrap();
        let ConnectorMsg::Terminals(t) = &msg else { panic!() };
        let f = &t.terminals[0];
        assert_eq!((f.title.as_str(), f.name.as_deref(), f.cwd.as_str(), f.foreground.as_ref().unwrap().name.as_str()), ("a[31mb", Some("nx"), "/w", "vi"));
        let st = f.status.as_ref().unwrap();
        assert_eq!((st.app.as_deref(), st.msg.as_ref().unwrap().chars().count(), st.progress), (Some("c"), 200, Some(100)));
        assert_eq!(serde_json::to_value(&f.labels).unwrap(), json!({"herdr.space": "x"}));
        let view = crate::wire_sync::TerminalView::from_facts(&facts, "mc_x", "c", &Value::Null, crate::wire_sync::LeaseInfo { holder: None, epoch: None, enforced: true });
        assert_eq!((view.title.as_str(), view.labels.len()), ("a[31mb", 1));
        facts.address = "rmt/t1".into();
        assert!(ConnectorMsg::Terminals(TerminalsMsg { snap: 1, terminals: vec![facts] }).normalize_inbound().is_err());

        let mut ev = ConnectorMsg::Ev(Ev { kind: EvKind::Title, address: "t1".into(), data: json!({"title": "x\u{202E}y", "extra": "z"}) });
        ev.normalize_inbound().unwrap();
        assert_eq!(ev, ConnectorMsg::Ev(Ev { kind: EvKind::Title, address: "t1".into(), data: json!({"title": "xy"}) }));
        for bad in [
            Ev { kind: EvKind::Title, address: "x/t1".into(), data: json!({}) },
            Ev { kind: EvKind::Status, address: "t1".into(), data: json!({"status": null, "reported": false, "status_ms": null, "turn": null, "x": 1}) },
            Ev { kind: EvKind::Created, address: "t1".into(), data: json!({"address": "t2"}) },
        ] {
            assert!(ConnectorMsg::Ev(bad.clone()).normalize_inbound().is_err(), "{bad:?}");
        }
        let mut lost = Ev { kind: EvKind::Lost, address: "t1".into(), data: json!({"reason": "x\u{1b}y", "exit_code": {"deep": "z"}, "signal": 9}) }.sanitized().unwrap();
        assert_eq!(std::mem::take(&mut lost.data), json!({"reason": "xy", "signal": 9}));
    }

    fn hello() -> Hello {
        serde_json::from_str(include_str!("../fixtures/connector/c2h-hello.json")).map(|m: ConnectorMsg| match m {
            ConnectorMsg::Hello(h) => *h,
            _ => panic!(),
        }).unwrap()
    }

    #[test]
    fn hello_names_are_capped_and_checked() {
        assert!(hello().check().is_ok());
        let mut h = hello();
        h.device_name = format!("Desk\u{202E}{}", "x".repeat(300_000));
        h.hostname = "host\u{1b}[2J".into();
        h.core.name = "c\u{0}".into();
        h.agents.insert("../bin/sh".into(), Some(true));
        assert!(h.check().is_err());
        let mut m = ConnectorMsg::Hello(Box::new(h.clone()));
        assert!(m.normalize_inbound().is_err(), "the Hub refuses it");
        h.sanitize();
        assert!(h.check().is_ok(), "the connector's own sanitizing makes it acceptable");
        assert_eq!((h.device_name.chars().count(), h.hostname.as_str(), h.core.name.as_str()), (limits::DEVICE_NAME_MAX_CHARS, "host[2J", "c"));
        assert!(!h.agents.contains_key("../bin/sh"));
        let mut h = hello();
        h.core.id = "not-a-core".into();
        assert!(h.check().is_err());
        let mut h = hello();
        h.policy.roots = (0..65).map(|i| Root { id: format!("r{i}"), label: "x".into(), path: "/x".into() }).collect();
        assert!(h.check().is_err());
        h.sanitize();
        assert!(h.check().is_ok());
    }

    #[test]
    fn registry_pushes_are_sanitized_before_the_desktop_sees_them() {
        let m = ids::encode_id(ids::IdKind::Machine, [1; 16]);
        let d = ids::encode_id(ids::IdKind::Device, [2; 16]);
        let mut msg: HubMsg = serde_json::from_value(json!({"t": "registry",
            "machines": [{"machine_id": m, "display_name": "N\u{202E}AS\u{1b}[2J", "role": "server", "state": "online", "os": "linux\u{0}", "last_seen": 1},
                         {"machine_id": "../x", "display_name": "x", "role": "x", "state": "x", "os": null, "last_seen": null}],
            "devices": [{"device_id": d, "name": "y".repeat(1000), "os": "linux", "online": true, "last_seen": null}]})).unwrap();
        msg.normalize_inbound().unwrap();
        let HubMsg::Registry(r) = msg else { panic!() };
        assert_eq!(r.machines.len(), 1);
        assert_eq!((r.machines[0].display_name.as_str(), r.machines[0].os.as_deref()), ("NAS[2J", Some("linux")));
        assert_eq!(r.devices[0].name.chars().count(), limits::DEVICE_NAME_MAX_CHARS);
    }

    /// PR-21: escape sequences never reach an agent's argv or a commit message.
    #[test]
    fn tasks_and_commit_messages_refuse_terminal_controls() {
        let now = 5_000_000;
        let place = json!({"none": {}});
        let start = |task: &str| req("terminal.start", json!({"kind": "agent", "agent_id": "claude", "task": task, "cols": 80, "rows": 24, "place": place}), Some("op_00000000000000000000000001"), now).parse_op(now);
        assert!(start("fix the bug\nthen run the tests\tplease").is_ok(), "newlines and tabs stay");
        for bad in ["hi\u{1b}]52;c;aGk=\u{7}\u{1b}[2J", "a\rb", "a\u{0}b", "x\u{202E}y", "x\u{200B}y", "x\u{9b}31m"] {
            assert!(start(bad).is_err(), "{bad:?}");
        }
        let commit = |m: &str| Op::parse("git.commit", &json!({"root": "r", "message": m}));
        assert!(commit("fix: a\n\nbody").is_ok());
        assert!(commit("see \u{1b}]8;;https://evil.example\u{7}docs\u{1b}]8;;\u{7}").is_err());
    }

    /// TM-25 (S11-S14 integration review): `check_task` is the one task rule set the M07 start
    /// route shares with `TerminalStartParams::check`, so they cannot drift apart.
    #[test]
    fn check_task_is_the_start_routes_one_rule_set() {
        let now = 5_000_000;
        let place = json!({"none": {}});
        let start = |task: &str| req("terminal.start", json!({"kind": "agent", "agent_id": "claude", "task": task, "cols": 80, "rows": 24, "place": place}), Some("op_00000000000000000000000001"), now).parse_op(now);
        let long = "a".repeat(limits::TASK_MAX_BYTES + 1);
        let edge = "a".repeat(limits::TASK_MAX_BYTES);
        for (task, ok) in [
            ("fix the bug\nthen run the tests\tplease", true),
            (edge.as_str(), true),
            (" --x leading space is not a flag", true),
            ("--dangerously-skip-permissions", false),
            ("-p", false),
            (long.as_str(), false),
            ("a\u{0}b", false),
            ("a\rb", false),
            ("x\u{202E}y", false),
            ("hi\u{1b}[2J", false),
        ] {
            assert_eq!(check_task(task).is_ok(), ok, "{task:?}");
            assert_eq!(start(task).is_ok(), ok, "the same answer through TerminalStartParams::check: {task:?}");
        }
    }

    /// PR-25: an abandoned transfer is replaced by the next one of the same document.
    #[test]
    fn abandoned_doc_transfers_do_not_block_later_ones() {
        let big = |c: &str| json!({"spaces": [{"id": "s", "name": c.repeat(600_000)}]});
        let mut asm = DocAssembler::default();
        for x in 1..=6u32 {
            // Only the first part of each transfer arrives (the connector dropped the rest).
            let ConnectorMsg::DocPart(p) = doc_messages(None, x, "herdr-app", u64::from(x), &big("a")).remove(0) else { panic!() };
            assert_eq!(asm.add(p).unwrap(), None);
            assert_eq!(asm.pending(), 1, "one transfer per document name");
        }
        let whole = big("b");
        let mut out = None;
        for m in doc_messages(Some(9), 7, "herdr-app", 7, &whole) {
            let ConnectorMsg::DocPart(p) = m else { panic!() };
            out = asm.add(p).unwrap();
        }
        assert_eq!(out.unwrap().value, whole);
        asm.clear();
        assert_eq!(asm.pending(), 0);
    }

    /// A replay gets `duplicate` with the first run's reply.
    #[test]
    fn duplicate_errors_carry_the_original_reply() {
        let first = json!({"ok": true, "result": {}});
        let r = Response::err_body(3, ErrorBody::duplicate(Some(first.clone())));
        let v = serde_json::to_value(ConnectorMsg::Res(r)).unwrap();
        assert_eq!(v["error"]["code"], "duplicate");
        assert_eq!(v["error"]["original"], first);
        let back: ConnectorMsg = serde_json::from_value(v).unwrap();
        assert!(matches!(back, ConnectorMsg::Res(ref r) if r.check().is_ok()));
        assert!(serde_json::to_value(ErrorBody::duplicate(None)).unwrap().get("original").is_none());
        assert_eq!(reason::SERVER_IDENTITY_CHANGED, "server_identity_changed");
    }

    /// S11 (ADR-18): an adapter matches a blocked report of its app and listed kinds only, for
    /// version range `*` only (0.1.22 reports no version); a hello carrying a bad kind is refused
    /// inbound and dropped on the way out; a pre-S11 adapter without kinds matches nothing.
    #[test]
    fn adapters_match_app_kind_and_only_the_any_version_range() {
        let st = |state: &str, kind: Option<&str>, app: Option<&str>| Status { state: state.into(), kind: kind.map(Into::into), app: app.map(Into::into), msg: None, title: None, progress: None };
        let a = Adapter { app: "rea-fake-agent".into(), versions: "*".into(), kinds: vec!["permission".into(), "question".into()] };
        assert!(a.matches(&st("blocked", Some("permission"), Some("rea-fake-agent"))));
        assert!(a.matches(&st("blocked", None, Some("rea-fake-agent"))), "no kind is a question");
        assert!(!a.matches(&st("blocked", Some("auth"), Some("rea-fake-agent"))), "auth not listed");
        // Review S11: an unknown kind is never taken for a question (fail closed).
        for k in ["plan", "", "Question", "permission ", "always"] {
            assert!(!a.matches(&st("blocked", Some(k), Some("rea-fake-agent"))), "kind {k:?}");
            assert_eq!(Adapter::blocked_kind(&st("blocked", Some(k), None)), None, "kind {k:?}");
        }
        assert_eq!(Adapter::blocked_kind(&st("blocked", None, None)), Some("question"));
        assert_eq!(Adapter::blocked_kind(&st("blocked", Some("auth"), None)), Some("auth"));
        let all = Adapter { kinds: ADAPTER_KINDS.iter().map(|k| (*k).to_owned()).collect(), ..a.clone() };
        assert!(!all.matches(&st("blocked", Some("plan"), Some("rea-fake-agent"))), "not even an adapter listing every kind");
        assert!(all.matches(&st("blocked", Some("auth"), Some("rea-fake-agent"))));
        assert!(!a.matches(&st("done", None, Some("rea-fake-agent"))));
        assert!(!a.matches(&st("blocked", Some("permission"), Some("claude"))));
        assert!(!a.matches(&st("blocked", Some("permission"), None)));
        let ranged = Adapter { versions: ">=1.0".into(), ..a.clone() };
        assert!(!ranged.matches(&st("blocked", Some("permission"), Some("rea-fake-agent"))), "a version range cannot be checked: fail closed");
        let old: Adapter = serde_json::from_value(json!({"app": "rea-fake-agent", "versions": "*"})).unwrap();
        assert!(old.kinds.is_empty() && !old.matches(&st("blocked", Some("permission"), Some("rea-fake-agent"))));
        assert_eq!(serde_json::to_value(&old).unwrap(), json!({"app": "rea-fake-agent", "versions": "*"}));
        assert!(adapter_for(std::slice::from_ref(&a), Some(&st("blocked", None, Some("rea-fake-agent")))).is_some());
        assert!(adapter_for(std::slice::from_ref(&a), None).is_none());

        let mut h = hello();
        h.adapters = vec![Adapter { kinds: vec!["permission".into(), "always".into()], ..a.clone() }];
        assert!(h.check().is_err(), "an unknown kind is refused inbound");
        h.sanitize();
        assert_eq!(h.adapters[0].kinds, vec!["permission"]);
        assert!(h.check().is_ok());
    }
}
