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
