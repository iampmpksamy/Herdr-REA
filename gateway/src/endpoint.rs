//! Where an operation on a machine runs (M08 slice S5; docs/HUB-ARCHITECTURE.md "endpoint.rs").
//!
//! - `hub-core`: the Hub's own container core, through its one `hc connect`.
//! - `hub-ssh`: the same connection with `on: <alias>` (one hop, the M06/M07 path); terminals
//!   are `<alias>/tN` on the Hub core.
//! - `connector`: the device's `rea-connector.v1` link (S7, `ConnectorEndpoint`); not routed here
//!   yet, so those machines answer `machine_offline` from the Hub-owned routes.
//!
//! [`LocalEndpoint`] is the first two. Every call it makes is one of the explicit, validated
//! operations of the client API; nothing is forwarded raw.
//!
//! A Hub-owned machine the owner has not accepted is not routed (MACHINE-REGISTRY.md): a row in
//! `identity_conflict` answers `409 identity_conflict`, one in `pending_review`, `revoked` or
//! not reviewed `409 pending_review` (routes `hub-core` and `hub-ssh`; connector machines are
//! S7's).

use crate::AppState;
use crate::core::Core;
use crate::machines;
use rea_protocol::edits::{TerminalOps, TerminalStep};
use crate::leases::store_error;
use rea_protocol::hc::CoreDoc;
use rea_protocol::{StoreError, ids, labels, limits};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// A Hub-owned machine's execution route.
#[derive(Clone)]
pub struct LocalEndpoint {
    pub core: Arc<Core>,
    pub core_id: String,
    pub machine_id: String,
    /// The Hub-SSH alias (`on`), None for the Hub container core.
    pub on: Option<String>,
}

impl std::fmt::Debug for LocalEndpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalEndpoint").field("core_id", &self.core_id).field("machine_id", &self.machine_id).field("on", &self.on).finish()
    }
}

impl LocalEndpoint {
    /// The address of `tN` as the Hub core names it.
    pub fn target(&self, address: &str) -> String {
        match &self.on {
            Some(a) => format!("{a}/{address}"),
            None => address.to_owned(),
        }
    }

    /// One of this machine's documents as a CAS store.
    pub fn doc(&self, name: &str) -> CoreDoc {
        CoreDoc { core: self.core.clone(), name: name.to_owned(), on: self.on.clone() }
    }

    pub fn terminals(&self) -> EndpointTerminals {
        EndpointTerminals { core: self.core.clone(), on: self.on.clone() }
    }

    /// `terminal.get` of `tN` on this machine.
    pub async fn get(&self, address: &str) -> anyhow::Result<Value> {
        self.core.get(&self.target(address)).await
    }
}

/// Why no route was found.
#[derive(Debug)]
pub enum RouteError {
    NotFound,
    /// Forgotten (tombstone): late writes answer 410.
    Gone,
    /// No live route now (the Hub core down, the SSH line not connected).
    Offline(String),
    /// A connector machine: its link is S7's.
    Connector,
    /// The machine's core id is no longer the core behind its route (rebind first).
    IdentityChanged,
    /// Held until the owner accepts it (pending review, revoked, not reviewed).
    Held,
}

impl RouteError {
    pub fn status(&self) -> axum::http::StatusCode {
        use axum::http::StatusCode;
        match self {
            RouteError::NotFound => StatusCode::NOT_FOUND,
            RouteError::Gone => StatusCode::GONE,
            RouteError::Offline(_) | RouteError::Connector => StatusCode::SERVICE_UNAVAILABLE,
            RouteError::IdentityChanged | RouteError::Held => StatusCode::CONFLICT,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            RouteError::NotFound => "not_found",
            RouteError::Gone => "gone",
            RouteError::Offline(_) | RouteError::Connector => "machine_offline",
            RouteError::IdentityChanged => "identity_conflict",
            RouteError::Held => "pending_review",
        }
    }

    pub fn message(&self) -> String {
        match self {
            RouteError::NotFound => "No such machine".into(),
            RouteError::Gone => "This machine was forgotten".into(),
            RouteError::Offline(why) => format!("The machine is not reachable now ({why}); nothing was queued"),
            RouteError::Connector => "This machine's desktop link is not part of this build yet; nothing was queued".into(),
            RouteError::IdentityChanged => "The machine's core changed; confirm the rebind first".into(),
            RouteError::Held => "This machine waits for you to review it in the machine list; nothing was run".into(),
        }
    }
}

/// The route of `machine_id` when it is Hub-owned and reachable now.
pub async fn resolve(st: &AppState, machine_id: &str) -> Result<LocalEndpoint, RouteError> {
    if !ids::is_id(ids::IdKind::Machine, machine_id) {
        return Err(RouteError::NotFound);
    }
    let row = machines::get(&st.db.lock(), machine_id).map_err(|e| RouteError::Offline(format!("{e:#}")))?.ok_or(RouteError::NotFound)?;
    if row.deleted.is_some() {
        return Err(RouteError::Gone);
    }
    let core_id = row.core_id.clone().ok_or_else(|| RouteError::Offline("no core yet".into()))?;
    match row.route.as_str() {
        "hub-core" => {
            held(&row)?;
            let core = st.core.get().await.map_err(|_| RouteError::Offline("the Hub core is not reachable".into()))?;
            if core.core_id() != core_id {
                return Err(RouteError::IdentityChanged);
            }
            Ok(LocalEndpoint { core, core_id, machine_id: row.id, on: None })
        }
        "hub-ssh" => {
            held(&row)?;
            let alias = row.hub_alias.clone().filter(|a| ids::is_machine_alias(a)).ok_or_else(|| RouteError::Offline("no alias".into()))?;
            if st.watch.alias_core(&alias).as_deref() != Some(core_id.as_str()) || !st.watch.online(&core_id) {
                return Err(RouteError::Offline(row.state.clone()));
            }
            let core = st.core.get().await.map_err(|_| RouteError::Offline("the Hub core is not reachable".into()))?;
            Ok(LocalEndpoint { core, core_id, machine_id: row.id, on: Some(alias) })
        }
        "connector" => Err(RouteError::Connector),
        _ => Err(RouteError::Offline("no route from the Hub".into())),
    }
}

/// A row the owner has not accepted (or whose core changed) is never routed: a returning machine
/// cannot resurrect itself silently (MACHINE-REGISTRY.md).
fn held(row: &machines::MachineRow) -> Result<(), RouteError> {
    match row.state.as_str() {
        "identity_conflict" => Err(RouteError::IdentityChanged),
        "pending_review" | "revoked" => Err(RouteError::Held),
        _ if !row.reviewed => Err(RouteError::Held),
        _ => Ok(()),
    }
}

/// The route of a terminal ref's core (`<core_id>/tN`), when Hub-owned.
pub async fn resolve_core(st: &AppState, core_id: &str) -> Result<LocalEndpoint, RouteError> {
    if !ids::is_core_id(core_id) {
        return Err(RouteError::NotFound);
    }
    let row = machines::by_core(&st.db.lock(), core_id).map_err(|e| RouteError::Offline(format!("{e:#}")))?.ok_or(RouteError::NotFound)?;
    resolve(st, &row.id).await
}

/// The terminal side of workspace edits on a Hub-owned machine: `live` is that machine's live
/// terminals (Hub-SSH: the `<alias>/tN` records, as `tN`), each step its exact core call with the
/// address the Hub core takes.
pub struct EndpointTerminals {
    core: Arc<Core>,
    on: Option<String>,
}

impl TerminalOps for EndpointTerminals {
    async fn live(&mut self) -> Result<Vec<(String, labels::Labels)>, StoreError> {
        let r = self.core.call("terminal.list", json!({}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await.map_err(store_error)?;
        let on = self.on.as_deref();
        Ok(r.get("terminals")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|t| crate::corewatch::alias_of(t).as_deref() == on)
            .filter_map(|t| {
                let t = match on {
                    Some(a) => crate::corewatch::localize(t, a),
                    None => t.clone(),
                };
                let address = t.get("address").and_then(Value::as_str).filter(|a| ids::is_terminal_address(a))?;
                Some((address.to_owned(), labels::from_record(&t)))
            })
            .collect())
    }

    async fn step(&mut self, step: &TerminalStep) -> Result<(), StoreError> {
        let (method, mut params) = step.core_call();
        if let Some(a) = &self.on {
            params["terminal"] = json!(format!("{a}/{}", step.address()));
        }
        self.core.call(method, params, Duration::from_millis(limits::TIMEOUT_DOC_MS)).await.map(|_| ()).map_err(store_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::{SshLine, SshUpsert, upsert_hub_ssh};
    use rusqlite::params;

    const C2: &str = "22222222222222222222222222222222";

    /// MACHINE-REGISTRY.md: held rows (pending review, revoked, not reviewed, identity conflict)
    /// are never routed, on any route; the store errors of a lost line are machine_offline.
    #[tokio::test]
    async fn held_machines_are_not_routed() {
        let dir = crate::db::tests::temp("ep-held");
        let st = crate::State::for_tests(&dir, false);
        let line = SshLine { alias: "nas".into(), core_id: C2.into(), host: "nas".into(), version: "0.1.22".into(), state: "connected".into(), why: None };
        let SshUpsert::Row(id, _) = upsert_hub_ssh(&mut st.db.lock(), &line, 1).unwrap() else { panic!() };
        st.watch.set_core(C2, &id, Some("nas"), false);
        st.watch.set_online(C2, true);
        for (state, reviewed, code) in [("pending_review", 1, "pending_review"), ("revoked", 1, "pending_review"), ("online", 0, "pending_review"), ("identity_conflict", 1, "identity_conflict")] {
            st.db.lock().execute("UPDATE machines SET state = ?1, reviewed = ?2 WHERE id = ?3", params![state, reviewed, id]).unwrap();
            let e = resolve(&st, &id).await.unwrap_err();
            assert_eq!((e.status(), e.code()), (axum::http::StatusCode::CONFLICT, code), "{state} reviewed={reviewed}");
            assert_eq!(resolve_core(&st, C2).await.unwrap_err().code(), code, "by core id too");
        }
        // The line-lost kinds of a core error are machine_offline (503), not internal.
        for kind in ["unavailable", "machine_unknown", "needs_update"] {
            let e = anyhow::Error::new(rea_protocol::hc::CoreError(serde_json::json!({"code": -32000, "message": "x", "data": {"kind": kind}})));
            assert!(matches!(store_error(e), StoreError::Unavailable(_)), "{kind}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
