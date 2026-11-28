//! Where an operation on a machine runs (M08 slice S5; docs/HUB-ARCHITECTURE.md "endpoint.rs").
//!
//! - `hub-core`: the Hub's own container core, through its one `hc connect`.
//! - `hub-ssh`: the same connection with `on: <alias>` (one hop, the M06/M07 path); terminals
//!   are `<alias>/tN` on the Hub core.
//! - `connector`: the device's `rea-connector.v1` link (S7, [`crate::link::Link`], the
//!   `ConnectorEndpoint`): [`resolve_route`] and [`connector_for_core`] return it; requests are
//!   the crate's allow-listed ops, never raw core calls. Routes that only exist for Hub-owned
//!   machines use [`resolve`], which answers `machine_offline` for a connector machine.
//!
//! [`LocalEndpoint`] is the first two. Every call it makes is one of the explicit, validated
//! operations of the client API; nothing is forwarded raw.
//!
//! A machine the owner has not accepted is not routed (MACHINE-REGISTRY.md), on any route: a row
//! in `identity_conflict` answers `409 identity_conflict`, one in `pending_review`, `revoked` or
//! not reviewed `409 pending_review`. A connector machine is routed only through its live link
//! bound to the machine's core (`503 machine_offline` without one; a held link, or one bound to
//! another core, `409 identity_conflict`), and never while its owning device is revoked
//! (`409 pending_review`), whatever state its row is in.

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
            RouteError::Connector => "This action is not available yet on a machine reached through its desktop connector; nothing was queued".into(),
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

/// A machine's execution route: Hub-owned, or its desktop's connector link (S7).
pub enum Route {
    Local(LocalEndpoint),
    Connector(Arc<crate::link::Link>),
}

/// The route of `machine_id`, whatever kind it is, when it is reachable now.
pub async fn resolve_route(st: &AppState, machine_id: &str) -> Result<Route, RouteError> {
    if !ids::is_id(ids::IdKind::Machine, machine_id) {
        return Err(RouteError::NotFound);
    }
    let row = machines::get(&st.db.lock(), machine_id).map_err(|e| RouteError::Offline(format!("{e:#}")))?.ok_or(RouteError::NotFound)?;
    if row.deleted.is_some() {
        return Err(RouteError::Gone);
    }
    if row.route == "connector" {
        return connector_link(st, &row).map(Route::Connector);
    }
    resolve(st, machine_id).await.map(Route::Local)
}

/// The live link of a connector machine: held rows are not routed (as Hub-owned ones), a link
/// on hold or bound to another core answers `identity_conflict`, no link `machine_offline`.
pub fn connector_link(st: &AppState, row: &machines::MachineRow) -> Result<Arc<crate::link::Link>, RouteError> {
    let core_id = row.core_id.clone().ok_or_else(|| RouteError::Offline("no core yet".into()))?;
    held(row)?;
    // A machine whose device is revoked is never routed, whatever its row says.
    if machines::is_revoked(&st.db.lock(), row).unwrap_or(true) {
        return Err(RouteError::Held);
    }
    let link = st.links.machine(&row.id).filter(|l| l.is_open()).ok_or_else(|| RouteError::Offline("the desktop is not connected".into()))?;
    if link.held().is_some() || link.core_id != core_id {
        return Err(RouteError::IdentityChanged);
    }
    Ok(link)
}

/// `Some` when `core_id` is a connector machine's core: its live link, or why there is none.
pub fn connector_for_core(st: &AppState, core_id: &str) -> Option<Result<Arc<crate::link::Link>, RouteError>> {
    if !ids::is_core_id(core_id) {
        return None;
    }
    let row = machines::by_core(&st.db.lock(), core_id).ok().flatten()?;
    (row.route == "connector").then(|| connector_link(st, &row))
}

/// The registry machine behind a Hub-core alias, as the M07 `/api/v1` routes name a Hub-SSH
/// machine (`machine`), with the holds [`resolve`] applies (S11-S14 integration review): a
/// machine the registry holds (pending review, revoked, not reviewed, identity conflict), an
/// alias the Hub could not remove again (`alias_left`), or an alias that now answers with
/// another core than its row's is never started on, read or written through `/api/v1` either; an
/// alias whose core is another route's machine (a desktop's own hc session added as an alias)
/// answers `identity_conflict`: a desktop is reached through its connector, under its own
/// policy. S14 review round 4: the core an alias answers with is the watcher's applied binding,
/// else what the Hub core last listed for it ([`crate::corewatch::Watch::listed_core`]: also an
/// alias of another route's core, which the watcher only records as a sighting, and a second alias
/// of a Hub-SSH machine's core, which it never applies), looked up in the machines' core history
/// too (a retired core included); a second alias of a machine answers that machine's hold.
/// `Ok(Some(machine_id))` for a registry machine; `Ok(None)` for an alias the Hub core has not
/// listed with a known core yet (the watcher's next poll makes a row; the M07 behaviour).
pub fn alias_route(st: &AppState, alias: &str) -> Result<Option<String>, RouteError> {
    if st.watch.alias_held(alias) {
        return Err(RouteError::Held);
    }
    // The watcher's view first: its lock is never taken while the database's is held here.
    let core_now = st.watch.alias_core(alias);
    let listed = st.watch.listed_core(alias);
    let db = st.db.lock();
    let dberr = |e: anyhow::Error| RouteError::Offline(format!("{e:#}"));
    if let Some(row) = machines::hub_ssh_by_alias(&db, alias).map_err(dberr)? {
        held(&row)?;
        if [&core_now, &listed].into_iter().flatten().any(|c| row.core_id.as_deref() != Some(c.as_str())) {
            return Err(RouteError::IdentityChanged);
        }
        return Ok(Some(row.id));
    }
    for core in [core_now, listed].into_iter().flatten() {
        let Some(id) = machines::holder_of_core(&db, &core).map_err(dberr)? else { continue };
        let row = machines::get(&db, &id).map_err(dberr)?.ok_or(RouteError::NotFound)?;
        if row.route != "hub-ssh" {
            return Err(RouteError::IdentityChanged);
        }
        held(&row)?;
        // The machine's current core (not one in its history only).
        if row.core_id.as_deref() != Some(core.as_str()) {
            return Err(RouteError::IdentityChanged);
        }
        return Ok(Some(row.id));
    }
    Ok(None)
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
        let line = SshLine { alias: "nas".into(), core_id: C2.into(), host: "nas".into(), target: "rea@nas".into(), version: "0.1.22".into(), state: "connected".into(), why: None };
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
