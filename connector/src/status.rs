//! `connector/status.json`: what the desktop's Ecosystem pages show (contract data_model). It is
//! written atomically and never holds a secret: no keys, seeds, signatures, nonces, pairing codes
//! or tokens are ever put in it (a test scans it).

use crate::paths::{self, Home};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Local,
    PairingPending,
    Connecting,
    Online,
    Offline,
    Disabled,
    Revoked,
    AuthRequired,
    ServerDisabled,
    IdentityConflict,
    UpdateNeeded,
    Denied,
    Expired,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sync {
    UpToDate,
    Synchronizing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubView {
    pub url: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub fpr: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorView {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub key: String,
    pub local: Value,
    pub server: Value,
    pub server_rev: u64,
}

/// What the daemon did with one `prefs resolve` from its inbox (review S12 round 2): the CLI
/// waits for its own `id` and answers with the daemon's reason when it was not applied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolved {
    pub id: String,
    pub key: String,
    #[serde(rename = "use")]
    pub use_: String,
    pub ok: bool,
    /// `no_conflict` or `not_applied` when not ok.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// How many [`Resolved`] outcomes status.json keeps (the latest).
pub const RESOLVED_KEPT: usize = 8;

/// status.json. `fingerprint` and `expires_at` are set while pairing (pairing_flow 3e); `core`
/// says whether the local core link is up; `pid` is the daemon's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub v: u32,
    pub state: State,
    pub sync: Sync,
    pub since_ms: u64,
    pub last_sync_ms: Option<u64>,
    pub rtt_ms: Option<u64>,
    pub hub: Option<HubView>,
    pub device: Option<DeviceView>,
    pub machine_id: Option<String>,
    pub protocol: String,
    pub connector_version: String,
    pub pending_prefs: u64,
    pub conflicts: Vec<Conflict>,
    /// Why shared preferences wait (S12 review): settings.json cannot be read as one JSON object,
    /// or the Hub's values could not be written into it yet (tried again).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefs_error: Option<String>,
    /// Shared keys whose value on this computer the Hub would refuse: not shared from here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prefs_unsupported: Vec<String>,
    /// The outcomes of the latest `prefs resolve` requests the daemon took from its inbox.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prefs_resolved: Vec<Resolved>,
    pub error: Option<ErrorView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

impl Status {
    pub fn new(state: State) -> Status {
        Status {
            v: 1,
            state,
            sync: Sync::UpToDate,
            since_ms: paths::now_ms(),
            last_sync_ms: None,
            rtt_ms: None,
            hub: None,
            device: None,
            machine_id: None,
            protocol: rea_protocol::CONNECTOR_PROTOCOL.into(),
            connector_version: crate::VERSION.into(),
            pending_prefs: 0,
            conflicts: Vec::new(),
            prefs_error: None,
            prefs_unsupported: Vec::new(),
            prefs_resolved: Vec::new(),
            error: None,
            fingerprint: None,
            expires_at: None,
            core: None,
            held: None,
            pid: None,
        }
    }

    pub fn load(home: &Home) -> Option<Status> {
        paths::read_json(&home.status_json(), 1024 * 1024).ok().flatten()
    }

    pub fn save(&self, home: &Home) -> Result<()> {
        paths::write_json(&home.status_json(), self)
    }

    /// Notes what an inbox `prefs resolve` came to (`id`: the CLI's; none from an older CLI,
    /// nothing noted then). The [`RESOLVED_KEPT`] latest are kept.
    pub fn note_resolve(&mut self, id: Option<&str>, key: &str, use_: &str, r: &Result<(), crate::prefs::ResolveError>) {
        let Some(id) = id else { return };
        let (code, message) = match r {
            Ok(()) => (None, None),
            Err(e) => (Some(e.code.to_owned()), Some(rea_protocol::sanitize::msg(&e.message))),
        };
        self.prefs_resolved.retain(|o| o.id != id);
        self.prefs_resolved.push(Resolved { id: id.to_owned(), key: key.to_owned(), use_: use_.to_owned(), ok: r.is_ok(), code, message });
        let extra = self.prefs_resolved.len().saturating_sub(RESOLVED_KEPT);
        self.prefs_resolved.drain(..extra);
    }

    /// Clears what status.json says about shared preferences (a proven revocation: that Hub's
    /// preferences are gone with their files; review S12 round 2).
    pub fn clear_prefs(&mut self) {
        self.pending_prefs = 0;
        self.conflicts.clear();
        self.prefs_error = None;
        self.prefs_unsupported.clear();
        self.prefs_resolved.clear();
    }

    /// Moves to `state` (since_ms restarts only when the state changes) and sets or clears the
    /// error.
    pub fn set(&mut self, state: State, error: Option<(&str, &str)>) {
        if self.state != state {
            self.state = state;
            self.since_ms = paths::now_ms();
        }
        self.error = error.map(|(code, message)| ErrorView { code: code.into(), message: rea_protocol::sanitize::msg(message) });
    }
}

/// Owns the daemon's status and writes it when it changes.
#[derive(Debug)]
pub struct StatusWriter {
    home: Home,
    pub status: Status,
    written: Option<Status>,
}

impl StatusWriter {
    pub fn new(home: &Home, mut status: Status) -> StatusWriter {
        status.pid = Some(std::process::id());
        // M09 S8: a status.json left by an older daemon (the 0.8.0 one an upgrade stopped) named
        // that program's version and protocol, and `status` kept showing them while this
        // daemon ran. They are this daemon's own from its start.
        status.connector_version = crate::VERSION.into();
        status.protocol = rea_protocol::CONNECTOR_PROTOCOL.into();
        StatusWriter { home: home.clone(), status, written: None }
    }

    /// Writes status.json if anything changed (errors are logged by the caller's next write).
    pub fn flush(&mut self) {
        if self.written.as_ref() != Some(&self.status) && self.status.save(&self.home).is_ok() {
            self.written = Some(self.status.clone());
        }
    }

    pub fn set(&mut self, state: State, error: Option<(&str, &str)>) {
        self.status.set(state, error);
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// M09 S8: the upgrade run found `status` reporting 0.8.0 for the 0.9.0 daemon that replaced
    /// a 0.8.0 one: the daemon starts from the old status.json.
    #[test]
    fn m09_a_daemon_reports_its_own_version_over_an_older_status_file() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-status-{}", paths::random_hex(4)))));
        let mut old = Status::new(State::Online);
        old.connector_version = "0.8.0".into();
        old.protocol = "rea-connector.v0".into();
        old.machine_id = Some("mc_kept".into());
        let w = StatusWriter::new(&home, old);
        assert_eq!(w.status.connector_version, crate::VERSION);
        assert_eq!(w.status.protocol, rea_protocol::CONNECTOR_PROTOCOL);
        assert_eq!(w.status.machine_id.as_deref(), Some("mc_kept"));
        assert_eq!(w.status.pid, Some(std::process::id()));
    }
}
