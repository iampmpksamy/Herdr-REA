//! Machine import, duplicates and the migration review (M08 slice S13; contract
//! client_sync_api MACHINES, data_model `machine_sightings`, conflict_and_offline "MIGRATION OF
//! EXISTING INVENTORIES"; docs/MACHINE-REGISTRY.md "Sightings and import", "Duplicates, merge,
//! forget", "Migration review").
//!
//! - Sightings: a machine some core lists in `machine.list` (metadata only). They come from the
//!   connectors' snapshots (`sightings`) and `registry.sightings` (asked of every online, reviewed
//!   desktop when the import preview opens), and from the Hub core's own `machine.list` lines whose
//!   core id belongs to another route's machine. One row per (machine that lists it, alias); a row
//!   whose alias that core no longer lists goes, one whose core id changed is `new` again.
//! - Classification ([`classify`]): `certain` when the sighting's core id is a registry machine's
//!   (the same server seen through a desktop and through the Hub), `possible` when only its host
//!   name matches one (another core: a hint, never linked or merged automatically), else `new`.
//!   Machines are never matched on alias, target or IP.
//! - Commit: `link` (certain only) marks the sighting as that machine; `ignore` hides it while that
//!   core lists it; `add_to_hub` (possible or new, an ssh target) runs `machine.add` on the Hub core
//!   with the host key confirmed first (hostkey.rs, TM-18), and is undone when the Hub reaches
//!   another core at that target than the sighting names (another hc session there).
//! - The migration review preview ([`review_preview`]) reads the machine's layout without binding
//!   it: a connector machine's from what its link sent before the review (the last snapshot), a
//!   Hub-SSH machine's from the Hub core (`doc.get`/`terminal.list` through its alias). It lists
//!   possible duplicates, space names other machines use too and the shared preferences its
//!   desktop sets otherwise than the Hub (`prefs.offer`, S12's recommended source).

use crate::db::{self, Audit};
use crate::machines::{self, MachineRow};
use crate::{AppState, corewatch, hostkey};
use anyhow::Result;
use rea_protocol::wire_connector::Sighting;
use rea_protocol::wire_sync::{Classification, CodeMessage, Duplicate, DuplicateReason, ImportCandidate, PrefDifference, ReviewPreview, SpacePreview};
use rea_protocol::{HERDR_APP_DOC, herdr_app, ids, limits, sanitize};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// How long the import preview waits for each desktop's machine list.
const REFRESH_TIMEOUT: Duration = Duration::from_secs(5);

// ---- sightings ------------------------------------------------------------------------------------

/// One `machine_sightings` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SightingRow {
    pub id: String,
    pub seen_by: String,
    pub alias: String,
    pub core_id: Option<String>,
    pub host: String,
    pub target: String,
    pub version: String,
    pub state: String,
    pub last_seen: u64,
    pub status: String,
    pub linked_machine: Option<String>,
}

const SIGHTING_COLUMNS: &str = "s.id, s.seen_by, s.alias, s.core_id, s.host, s.target, s.version, s.state, s.last_seen, s.status, s.linked_machine";

fn sighting_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SightingRow> {
    Ok(SightingRow {
        id: r.get(0)?,
        seen_by: r.get(1)?,
        alias: r.get(2)?,
        core_id: r.get(3)?,
        host: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
        target: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
        version: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        state: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
        last_seen: r.get::<_, i64>(8)?.max(0) as u64,
        status: r.get(9)?,
        linked_machine: r.get(10)?,
    })
}

/// Replaces what `seen_by`'s core lists (one `sightings` message or `registry.sightings` answer):
/// rows are added or brought up to date (a row whose core id changed is `new` again: another
/// machine answers on that alias now), and rows of aliases it no longer lists go. At most
/// [`limits::REGISTRY_MAX_ENTRIES`]; an alias listed twice counts once. True when anything changed.
pub fn record_sightings(db: &mut Connection, seen_by: &str, list: &[Sighting], now: u64) -> Result<bool> {
    let tx = db.transaction()?;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut changed = false;
    for s in list.iter().take(limits::REGISTRY_MAX_ENTRIES) {
        if s.alias.is_empty() || !seen.insert(s.alias.as_str()) {
            continue;
        }
        let core = s.core_id.as_deref().filter(|c| ids::is_core_id(c));
        let old: Option<(String, Option<String>, String, String, String, String)> = tx
            .query_row(
                "SELECT id, core_id, COALESCE(host, ''), COALESCE(target, ''), COALESCE(version, ''), COALESCE(state, '') FROM machine_sightings WHERE seen_by = ?1 AND alias = ?2",
                params![seen_by, s.alias],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        match old {
            Some((id, old_core, host, target, version, state)) => {
                let core_changed = old_core.as_deref() != core;
                if core_changed {
                    tx.execute("UPDATE machine_sightings SET status = 'new', linked_machine = NULL WHERE id = ?1", params![id])?;
                }
                changed |= core_changed || host != s.host || target != s.target || version != s.version || state != s.state;
                tx.execute(
                    "UPDATE machine_sightings SET core_id = ?1, host = ?2, target = ?3, version = ?4, state = ?5, last_seen = ?6 WHERE id = ?7",
                    params![core, s.host, s.target, s.version, s.state, now as i64, id],
                )?;
            }
            None => {
                tx.execute(
                    "INSERT INTO machine_sightings (id, seen_by, alias, core_id, host, target, version, state, last_seen, status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'new')",
                    params![ids::new_id(ids::IdKind::Sighting), seen_by, s.alias, core, s.host, s.target, s.version, s.state, now as i64],
                )?;
                changed = true;
            }
        }
    }
    let gone: Vec<String> = {
        let mut q = tx.prepare("SELECT id, alias FROM machine_sightings WHERE seen_by = ?1")?;
        q.query_map(params![seen_by], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter(|(_, a)| !seen.contains(a.as_str()))
            .map(|(id, _)| id)
            .collect()
    };
    for id in &gone {
        tx.execute("DELETE FROM machine_sightings WHERE id = ?1", params![id])?;
    }
    tx.commit()?;
    Ok(changed || !gone.is_empty())
}

/// One sighting (any status) of a live machine.
pub fn sighting(db: &Connection, id: &str) -> Result<Option<SightingRow>> {
    Ok(db
        .query_row(&format!("SELECT {SIGHTING_COLUMNS} FROM machine_sightings s JOIN machines m ON m.id = s.seen_by WHERE s.id = ?1 AND m.deleted IS NULL"), params![id], sighting_row)
        .optional()?)
}

/// Every sighting of a live machine (`GET /api/v2/machines/sightings`), newest first.
pub fn sightings(db: &Connection) -> Result<Vec<SightingRow>> {
    let mut q = db.prepare(&format!("SELECT {SIGHTING_COLUMNS} FROM machine_sightings s JOIN machines m ON m.id = s.seen_by WHERE m.deleted IS NULL ORDER BY s.last_seen DESC, s.id"))?;
    let rows = q.query_map([], sighting_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// The view of a sighting row (`GET /api/v2/machines/sightings`).
pub fn sighting_view(s: &SightingRow) -> Value {
    json!({"sighting_id": s.id, "seen_by": s.seen_by, "alias": s.alias, "core_id": s.core_id, "host": s.host, "target": s.target,
           "version": s.version, "state": s.state, "last_seen": s.last_seen, "status": s.status, "linked_machine": s.linked_machine})
}

fn same_host(a: &str, b: Option<&str>) -> bool {
    let a = a.trim();
    !a.is_empty() && b.is_some_and(|b| b.trim().eq_ignore_ascii_case(a))
}

/// How one sighting relates to the live registry rows: by core id (`certain`), else by host name
/// against a machine's host or core name (`possible`), else `new`. The machine that lists it is
/// never its match by core id (a core does not list itself), but may be by host name.
pub fn classify(s: &SightingRow, live: &[MachineRow]) -> (Classification, Option<String>, Option<DuplicateReason>) {
    if let Some(core) = &s.core_id
        && let Some(m) = live.iter().find(|m| m.core_id.as_deref() == Some(core.as_str()))
    {
        return (Classification::Certain, Some(m.id.clone()), Some(DuplicateReason::SameCoreId));
    }
    match live.iter().find(|m| same_host(&s.host, m.hostname.as_deref()) || same_host(&s.host, m.core_name.as_deref())) {
        Some(m) => (Classification::Possible, Some(m.id.clone()), Some(DuplicateReason::SameHostname)),
        None => (Classification::New, None, None),
    }
}

/// The import preview's candidates: every `new` sighting of a live machine, classified.
pub fn candidates(db: &Connection) -> Result<Vec<ImportCandidate>> {
    let live = machines::list(db)?;
    let own: BTreeMap<&str, Option<&str>> = live.iter().map(|m| (m.id.as_str(), m.core_id.as_deref())).collect();
    let mut out = Vec::new();
    for s in sightings(db)?.into_iter().filter(|s| s.status == "new") {
        // A core never lists itself; such a row (a stale one) is no candidate.
        if s.core_id.is_some() && own.get(s.seen_by.as_str()).copied().flatten() == s.core_id.as_deref() {
            continue;
        }
        let (classification, match_machine_id, reason) = classify(&s, &live);
        out.push(ImportCandidate {
            addable: hostkey::normalize_target(&s.target).is_some(),
            sighting_id: s.id,
            alias: s.alias,
            core_id: s.core_id,
            host: s.host,
            target: s.target,
            seen_by: s.seen_by,
            classification,
            match_machine_id,
            reason,
            state: s.state,
            last_seen: s.last_seen,
        });
    }
    Ok(out)
}

/// Marks a sighting (commit): `linked` / `imported` with the machine, or `ignored`.
pub fn mark(db: &Connection, id: &str, status: &str, machine: Option<&str>) -> Result<()> {
    db.execute("UPDATE machine_sightings SET status = ?1, linked_machine = ?2 WHERE id = ?3", params![status, machine, id])?;
    Ok(())
}

/// Asks every online, reviewed, unheld desktop that shares its layout for its machine list
/// (`registry.sightings`, at most [`REFRESH_TIMEOUT`] each, all at once) and records the answers.
/// Returns (asked, answered).
pub async fn refresh(st: &AppState, session_id: &str) -> (u32, u32) {
    let links: Vec<_> = st
        .links
        .all()
        .into_iter()
        .filter(|l| l.is_open() && l.held().is_none() && l.policy().remote_access && l.policy().capabilities.view)
        .filter(|l| machines::get(&st.db.lock(), &l.machine_id).ok().flatten().is_some_and(|m| m.reviewed && m.deleted.is_none()))
        .collect();
    let asked = links.len() as u32;
    let client = crate::link::owner_client(session_id, "Hub");
    let calls = links.into_iter().map(|l| {
        let client = client.clone();
        async move {
            let r = tokio::time::timeout(REFRESH_TIMEOUT, l.request("registry.sightings", None, db::now_ms(), &client, json!({}))).await;
            (l, r)
        }
    });
    let mut answered = 0;
    for (l, r) in futures_util::future::join_all(calls).await {
        let Ok(Ok(v)) = r else { continue };
        let list: Vec<Sighting> = serde_json::from_value(v.get("machines").cloned().unwrap_or(Value::Null)).unwrap_or_default();
        answered += 1;
        if let Err(e) = record_sightings(&mut st.db.lock(), &l.machine_id, &list, db::now_ms()) {
            tracing::warn!("sightings of {}: {e:#}", l.machine_id);
        }
    }
    (asked, answered)
}

// ---- adding a machine to the Hub core ------------------------------------------------------------

/// Why an add to the Hub core failed: the REST status, code and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddError {
    pub status: axum::http::StatusCode,
    pub code: String,
    pub message: String,
    pub extra: Value,
}

impl AddError {
    fn new(status: axum::http::StatusCode, code: &str, message: impl Into<String>) -> AddError {
        AddError { status, code: code.into(), message: message.into(), extra: Value::Null }
    }

    pub fn as_code_message(&self) -> CodeMessage {
        CodeMessage { code: self.code.clone(), message: self.message.clone() }
    }
}

impl From<hostkey::HostKeyError> for AddError {
    fn from(e: hostkey::HostKeyError) -> Self {
        AddError { status: e.status(), code: e.code().into(), message: e.message(), extra: e.extra() }
    }
}

/// A core error of `machine.add` as a REST answer (its kind; the core's message is shown, as the
/// M07 route did: "Host key verification failed", a refused login).
fn add_failed(e: &anyhow::Error) -> AddError {
    use axum::http::StatusCode;
    let msg = sanitize::display(&format!("{e:#}"), limits::STATUS_MSG_MAX_CHARS);
    if e.downcast_ref::<rea_protocol::hc::Unavailable>().is_some() || rea_protocol::hc::error_kind(e) == Some("unavailable") {
        return AddError::new(StatusCode::SERVICE_UNAVAILABLE, "core_unavailable", "herdr-core is not reachable");
    }
    match rea_protocol::hc::error_kind(e) {
        Some("name_taken") => AddError::new(StatusCode::CONFLICT, "name_taken", "The Hub core already has a machine with this name"),
        Some("already_added") => AddError::new(StatusCode::CONFLICT, "already_added", "The Hub core already has this machine"),
        Some("unreachable") => AddError::new(StatusCode::BAD_GATEWAY, "unreachable", msg),
        Some("hc_missing") => AddError::new(StatusCode::UNPROCESSABLE_ENTITY, "hc_missing", "herdr-core (hc) is not installed on that machine"),
        Some("incompatible") => AddError::new(StatusCode::UNPROCESSABLE_ENTITY, "incompatible", msg),
        Some("invalid_params") => AddError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid", msg),
        _ => AddError::new(StatusCode::BAD_GATEWAY, "refused", msg),
    }
}

/// What [`add_to_hub_core`] made.
#[derive(Debug, Clone)]
pub struct Added {
    pub machine_id: String,
    pub alias: String,
}

/// The calls the Hub makes on its own core to add, check and remove aliases: herdr-core's
/// `hc connect` client, or a scripted core in the tests (S13 review: the undo paths are tested).
pub(crate) trait CoreCalls: Sync {
    fn rpc(&self, method: &str, params: Value, timeout: Duration) -> impl std::future::Future<Output = anyhow::Result<Value>> + Send;
}

impl CoreCalls for rea_protocol::hc::Core {
    fn rpc(&self, method: &str, params: Value, timeout: Duration) -> impl std::future::Future<Output = anyhow::Result<Value>> + Send {
        rea_protocol::hc::Core::call(self, method, params, timeout)
    }
}

/// The Hub's cores are shared as `Arc<Core>` (the Files and Git scripts of `workspace` take any
/// [`CoreCalls`], so their tests can script a core that drops or times out: S14 review).
impl<T: CoreCalls + Send> CoreCalls for std::sync::Arc<T> {
    fn rpc(&self, method: &str, params: Value, timeout: Duration) -> impl std::future::Future<Output = anyhow::Result<Value>> + Send {
        (**self).rpc(method, params, timeout)
    }
}

/// Alias changes on the Hub core, one at a time (an add with its host key confirmation, checks
/// and undo; a rebind's re-add and the registry rebind after it; since S13 review round 2 also a
/// forget's or merge's `machine.rm` and the tombstone after it): two of them never interleave.
static ALIAS_CHANGES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A forget or merge of a Hub-SSH machine under way (S13 review round 2): the alias-change lock
/// and the watcher's alias change, held from before `machine.rm` until the record's route ended.
/// A poll whose `machine.list` still listed the alias then never makes a row of it (the core of
/// a just forgotten record would otherwise come back as a `pending_review` card, or be taken from
/// the machine a merge folded it into). Ends when dropped.
pub(crate) struct AliasWork<'a> {
    _change: corewatch::AliasChange<'a>,
    _serial: tokio::sync::MutexGuard<'static, ()>,
}

/// Starts an [`AliasWork`] (waits for any alias change under way).
pub(crate) async fn alias_work(st: &AppState) -> AliasWork<'_> {
    let serial = ALIAS_CHANGES.lock().await;
    AliasWork { _change: st.watch.alias_change(), _serial: serial }
}

/// The registry line of what `machine.add` answered (`r`) for `alias` on `core_id`.
fn added_line(alias: &str, core_id: &str, target: &str, r: &Value) -> machines::SshLine {
    machines::SshLine {
        alias: alias.to_owned(),
        core_id: core_id.to_owned(),
        host: sanitize::display(r.get("host").and_then(Value::as_str).unwrap_or(""), limits::DEVICE_NAME_MAX_CHARS),
        target: sanitize::name(target),
        version: sanitize::display(r.get("version").and_then(Value::as_str).unwrap_or(""), limits::SHORT_TEXT_MAX_CHARS),
        state: "connected".into(),
        why: None,
    }
}

/// S13 review round 2: the hold of an alias the Hub could not remove again survives a restart.
/// When no live machine has its core (current or in its history) and no live Hub-SSH row has its
/// name, a row is made of it now, in `pending_review` (never bound or routed until the owner
/// accepts it): the in-memory hold alone was lost with the process, and the next poll would have
/// made a reviewed, routed row of a brand-new core. Otherwise the watcher's own rules already keep
/// it unused (one alias per core, a core in a machine's history, another route's core).
fn persist_hold(st: &AppState, line: &machines::SshLine) {
    let id = {
        let mut db = st.db.lock();
        let taken = machines::holder_of_core(&db, &line.core_id).ok().flatten().is_some() || machines::hub_ssh_by_alias(&db, &line.alias).ok().flatten().is_some();
        if taken {
            return;
        }
        match machines::upsert_line(&mut db, line, db::now_ms(), true) {
            Ok(machines::SshUpsert::Held(id, _)) => id,
            Ok(other) => {
                tracing::warn!("held alias {}: unexpected {other:?}", line.alias);
                return;
            }
            Err(e) => {
                tracing::warn!("held alias {}: {e:#}", line.alias);
                return;
            }
        }
    };
    corewatch::publish_machine(st, &id);
}

/// Undoes an alias the Hub just added (`machine.rm`, checked): the refusal `why` when the alias
/// went (`removed` appended to its message), else `502 alias_left` naming the alias, which stays on
/// the Hub core and is held: the Hub does not use it until the owner reviews it (a row made of it
/// waits in `pending_review`, written at once from `hold` when that is the add's line, see
/// [`persist_hold`]; a second name of a known machine is never applied).
async fn undo_add(st: &AppState, core: &impl CoreCalls, alias: &str, hold: Option<&machines::SshLine>, mut why: AddError, removed: &str) -> AddError {
    match core.rpc("machine.rm", json!({"machine": alias}), Duration::from_secs(30)).await {
        Err(e) if rea_protocol::hc::error_kind(&e) != Some("machine_unknown") => {
            tracing::warn!("machine.rm {alias} (undo): {e:#}");
            st.watch.hold_alias(alias);
            if let Some(line) = hold {
                persist_hold(st, line);
            }
            let cause = json!({"code": why.code, "message": why.message});
            AddError {
                status: axum::http::StatusCode::BAD_GATEWAY,
                code: "alias_left".into(),
                message: format!(
                    "{}, and the Hub core could not remove {alias} again ({}): that name is still on the Hub core. The Hub does not use it until you review it",
                    why.message,
                    sanitize::display(&format!("{e:#}"), 200)
                ),
                extra: json!({"alias": alias, "cause": cause, "detail": why.extra}),
            }
        }
        _ => {
            why.message.push_str(removed);
            why
        }
    }
}

/// What an undone add says once its alias went.
const NOTHING_ADDED: &str = ": nothing was added";

/// Adds an SSH machine to the Hub's own core: the host key confirmed first ([`hostkey::confirm`]),
/// then `machine.add {target, name?}` and its `hub-ssh` row (held `pending_review` when its core
/// was forgotten, or is another machine's history). `expect_core`: the core id a sighting named;
/// the Hub reaching another core at that target undoes the add (`machine.rm`) with `409
/// core_mismatch`. The watcher binds the line on its next poll, which is asked for now. The whole
/// of it, the confirmation included, is one alias change: a key an add appends and takes back
/// again ([`add_confirmed`]) is never relied on by another add meanwhile.
pub async fn add_to_hub_core(st: &AppState, target: &str, name: Option<&str>, fpr: Option<&str>, expect_core: Option<&str>, ip: &str) -> Result<Added, AddError> {
    use axum::http::StatusCode;
    let Some(normalized) = hostkey::normalize_target(target) else { return Err(hostkey::HostKeyError::BadTarget.into()) };
    let target = normalized.as_str();
    if name.is_some_and(|n| !ids::is_machine_alias(n)) {
        return Err(AddError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "A name is 1 to 32 of a-z, 0-9, '.', '_' or '-', starting with a letter or digit"));
    }
    if fpr.is_none() {
        return Err(hostkey::HostKeyError::Required.into());
    }
    let core = st.core.get().await.map_err(|_| AddError::new(StatusCode::SERVICE_UNAVAILABLE, "core_unavailable", "herdr-core is not reachable"))?;
    let _serial = ALIAS_CHANGES.lock().await;
    let confirmed = hostkey::confirm(target, fpr).await?;
    add_confirmed(st, &*core, target, name, expect_core, &confirmed, ip).await
}

/// [`add_to_hub_core`] once the host key is confirmed (the caller holds the alias-change lock).
/// S13 review round 2: a key the confirmation appended to known_hosts is taken back exactly
/// ([`hostkey::remove_appended`], audited `host_key_untrusted`) when the add fails or is undone,
/// so "nothing was added" holds for known_hosts too. Only `alias_left` keeps it (the alias stays
/// on the Hub core, held for the owner's review, and needs the key), and says so.
pub(crate) async fn add_confirmed(st: &AppState, core: &impl CoreCalls, target: &str, name: Option<&str>, expect_core: Option<&str>, confirmed: &hostkey::Confirmed, ip: &str) -> Result<Added, AddError> {
    let audit = |event: &str, detail: &str| {
        let _ = db::audit(&st.db.lock(), &Audit { event, detail, actor: "owner", machine_id: None, ip });
    };
    if let Some(w) = &confirmed.written {
        audit("host_key_trusted", &format!("{} {}", w.name, confirmed.fingerprint));
    }
    let r = add_steps_locked(st, core, target, name, expect_core, &confirmed.fingerprint).await;
    let Some(w) = &confirmed.written else { return r };
    let mut e = match r {
        Ok(a) => return Ok(a),
        Err(e) => e,
    };
    if e.code == "alias_left" {
        e.message.push_str(". The host key you confirmed stays trusted while that name is on the Hub core");
        return Err(e);
    }
    match hostkey::remove_appended(&w.file, &w.text) {
        Ok(true) => audit("host_key_untrusted", &format!("{} {} (the add failed: {})", w.name, confirmed.fingerprint, e.code)),
        Ok(false) => {}
        Err(err) => {
            tracing::warn!("known_hosts {}: the line the failed add appended stays: {err}", w.name);
            e.message.push_str(&format!("; the host key you confirmed stays in the Hub's known_hosts ({})", w.name));
        }
    }
    Err(e)
}

/// [`add_steps_locked`] under the alias-change lock (the tests' entry).
#[cfg(test)]
pub(crate) async fn add_steps(st: &AppState, core: &impl CoreCalls, target: &str, name: Option<&str>, expect_core: Option<&str>, fingerprint: &str) -> Result<Added, AddError> {
    let _serial = ALIAS_CHANGES.lock().await;
    add_steps_locked(st, core, target, name, expect_core, fingerprint).await
}

/// [`add_to_hub_core`] after the host key check: `machine.add`, then the checks that undo it,
/// the registry row. The caller holds the alias-change lock; while the add is decided, the watcher
/// leaves the new alias alone (a poll in between never makes a row of a line that is removed again).
async fn add_steps_locked(st: &AppState, core: &impl CoreCalls, target: &str, name: Option<&str>, expect_core: Option<&str>, fingerprint: &str) -> Result<Added, AddError> {
    use axum::http::StatusCode;
    let change = st.watch.alias_change();
    let r = core.rpc("machine.add", json!({"target": target, "name": name}), Duration::from_secs(60)).await.map_err(|e| add_failed(&e))?;
    let alias = r.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
    let core_id = r.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    if !ids::is_machine_alias(&alias) || !ids::is_core_id(&core_id) {
        let why = AddError::new(StatusCode::BAD_GATEWAY, "refused", "The Hub core added the machine but reported no usable name or core id");
        // A name the Hub cannot use (an id-shaped one) is removed again; none: nothing to remove.
        return Err(if alias.is_empty() { why } else { undo_add(st, core, &alias, None, why, NOTHING_ADDED).await });
    }
    let line = added_line(&alias, &core_id, target, &r);
    if let Some(want) = expect_core.filter(|w| *w != core_id) {
        let why = AddError {
            status: StatusCode::CONFLICT,
            code: "core_mismatch".into(),
            message: "The Hub reached another core at that target than the desktop sees (another hc session there?)".into(),
            extra: json!({"expected": want, "found": core_id}),
        };
        return Err(undo_add(st, core, &alias, Some(&line), why, NOTHING_ADDED).await);
    }
    // S13 review round 2: the name the Hub core gave it is another registry machine's (a live
    // Hub-SSH row whose alias left the Hub core: the M07 remove, a manual `hc machine rm`, a
    // rebind's `alias_removed`) with another core. Taking that row over would answer with its
    // view and offer to rebind it to this unrelated server; it is refused and undone. Only the
    // documented recovery goes on: that row waits for exactly this core (`identity_note
    // core_id_changed:<this core>`, a wiped core whose re-add failed), and is then held for the
    // rebind.
    let alias_row = machines::hub_ssh_by_alias(&st.db.lock(), &alias).ok().flatten();
    let waits_for_it = format!("core_id_changed:{core_id}");
    if let Some(m) = alias_row.filter(|m| m.core_id.as_deref() != Some(core_id.as_str()) && m.identity_note.as_deref() != Some(waits_for_it.as_str())) {
        let why = AddError {
            status: StatusCode::CONFLICT,
            code: "name_in_registry".into(),
            message: format!("The Hub core named it {alias}, the name of {} in the registry, which is another machine; add it under another name", m.display_name),
            extra: json!({"machine_id": m.id, "alias": alias}),
        };
        return Err(undo_add(st, core, &alias, Some(&line), why, NOTHING_ADDED).await);
    }
    // The same server already in the registry under another alias (added again with another
    // spelling of its target), as its current core or in its history (a merge or rebind left it
    // there): the new alias goes again, so one core never has two names here.
    let existing = {
        let db = st.db.lock();
        machines::holder_of_core(&db, &core_id).ok().flatten().and_then(|id| machines::get(&db, &id).ok().flatten())
    };
    if let Some(m) = existing.filter(|m| m.route == "hub-ssh" && m.hub_alias.as_deref() != Some(alias.as_str())) {
        let why = AddError { status: StatusCode::CONFLICT, code: "already_known".into(), message: format!("This machine is in the registry already as {}", m.display_name), extra: json!({"machine_id": m.id}) };
        return Err(undo_add(st, core, &alias, Some(&line), why, NOTHING_ADDED).await);
    }
    let upserted = machines::upsert_hub_ssh(&mut st.db.lock(), &line, db::now_ms());
    let (machine_id, held) = match upserted {
        Ok(machines::SshUpsert::Row(id, _)) => (id, false),
        Ok(machines::SshUpsert::Held(id, _)) => (id, true),
        Ok(machines::SshUpsert::OtherRoute(other)) => {
            let why = AddError { status: StatusCode::CONFLICT, code: "identity_conflict".into(), message: "That core is another machine of this Hub (a paired desktop)".into(), extra: json!({"machine_id": other}) };
            return Err(undo_add(st, core, &alias, Some(&line), why, NOTHING_ADDED).await);
        }
        Err(e) => {
            tracing::warn!("registry row for {alias}: {e:#}");
            return Err(AddError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Something went wrong on the Hub"));
        }
    };
    // The confirmed fingerprint is the row's own (S13 review round 2: a held row keeps the one it
    // has; a new one, held or not, gets it).
    let _ = st.db.lock().execute("UPDATE machines SET host_key_fpr = ?1 WHERE id = ?2 AND (?3 OR host_key_fpr IS NULL)", params![fingerprint, machine_id, !held]);
    drop(change);
    corewatch::publish_machine(st, &machine_id);
    st.watch.poll_soon();
    Ok(Added { machine_id, alias })
}

/// Where the Hub core reaches a Hub-SSH alias (`machine.list`): its ssh target and hc session.
pub(crate) async fn line_of(core: &impl CoreCalls, alias: &str) -> Result<(String, Option<String>), AddError> {
    use axum::http::StatusCode;
    let list = core.rpc("machine.list", json!({}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await.map_err(|e| add_failed(&e))?;
    let line = list.get("machines").and_then(Value::as_array).into_iter().flatten().find(|l| l.get("name").and_then(Value::as_str) == Some(alias)).cloned();
    let Some(line) = line else { return Err(AddError::new(StatusCode::CONFLICT, "no_route", "The Hub core no longer has this machine: add it again")) };
    let session = line.get("session").and_then(Value::as_str).map(str::to_owned);
    let Some(target) = line.get("target").and_then(Value::as_str).and_then(hostkey::normalize_target) else {
        return Err(AddError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "The Hub core reaches this machine through a command, not an ssh target"));
    };
    Ok((target, session))
}

/// The re-add of a Hub-SSH alias (S13): `machine.rm`, then `machine.add {target, name: alias,
/// session}`; the core that answers must be `core_id`. An add that fails after the remove is `502
/// alias_removed` (the Hub core no longer has the alias: the message says how to add it again);
/// another core answering is `409 core_mismatch` with the alias removed again (`alias_left` when
/// that remove fails).
pub(crate) async fn readd_steps(st: &AppState, core: &impl CoreCalls, alias: &str, target: &str, session: Option<&str>, core_id: &str) -> Result<Value, AddError> {
    use axum::http::StatusCode;
    if let Err(e) = core.rpc("machine.rm", json!({"machine": alias}), Duration::from_secs(30)).await
        && rea_protocol::hc::error_kind(&e) != Some("machine_unknown")
    {
        return Err(add_failed(&e));
    }
    let r = match core.rpc("machine.add", json!({"target": target, "name": alias, "session": session}), Duration::from_secs(60)).await {
        Ok(r) => r,
        Err(e) => {
            let cause = add_failed(&e);
            return Err(AddError {
                status: StatusCode::BAD_GATEWAY,
                code: "alias_removed".into(),
                message: format!(
                    "The Hub core removed {alias} to add it again, and adding it failed ({}). The machine keeps waiting for the rebind: add it again (Add SSH machine, target {target}, name {alias}), then rebind",
                    cause.message
                ),
                extra: json!({"alias": alias, "target": target, "session": session, "cause": {"code": cause.code, "message": cause.message}}),
            });
        }
    };
    let found = r.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    if found != core_id {
        let why = AddError {
            status: StatusCode::CONFLICT,
            code: "core_mismatch".into(),
            message: "Another core answers there now than the one this machine waited for".into(),
            extra: json!({"expected": core_id, "found": found}),
        };
        let line = ids::is_core_id(&found).then(|| added_line(alias, &found, target, &r));
        return Err(undo_add(st, core, alias, line.as_ref(), why, &format!(": {alias} was removed from the Hub core; add it again")).await);
    }
    Ok(r)
}

/// Why [`rebind`] failed.
#[derive(Debug)]
pub enum RebindFail {
    /// The registry refused it; nothing changed anywhere.
    Registry(machines::RebindError),
    /// The Hub core (a Hub-SSH re-add) refused or failed; what it left is in the message.
    Core(AddError),
}

/// `POST /api/v2/machines/{id}/rebind` (S13 review): every registry check first
/// ([`machines::rebind_check`]: 404, 410, 409 with the Hub core untouched); for a Hub-SSH row the
/// alias is then added again on the Hub core, its host key still trusted ([`readd_steps`]); then the
/// registry rebind. Should that still fail (another route took the core meanwhile), the re-added
/// alias is removed again. One alias change at a time.
pub async fn rebind(st: &AppState, id: &str, core_id: &str, ip: &str) -> Result<MachineRow, RebindFail> {
    use axum::http::StatusCode;
    let _serial = ALIAS_CHANGES.lock().await;
    let m = machines::rebind_check(&st.db.lock(), id, core_id).map_err(RebindFail::Registry)?;
    if m.route != "hub-ssh" {
        return machines::rebind(&mut st.db.lock(), id, core_id, ip, db::now_ms()).map_err(RebindFail::Registry);
    }
    let Some(alias) = m.hub_alias.clone() else { return Err(RebindFail::Core(AddError::new(StatusCode::CONFLICT, "no_route", "This machine has no name on the Hub core"))) };
    let core = st.core.get().await.map_err(|_| RebindFail::Core(AddError::new(StatusCode::SERVICE_UNAVAILABLE, "core_unavailable", "herdr-core is not reachable")))?;
    let (target, session) = line_of(&*core, &alias).await.map_err(RebindFail::Core)?;
    // Its host key must still be trusted: a changed key is refused, never replaced from here, and
    // a key known_hosts no longer holds is never added by a rebind ([`hostkey::still_trusted`]).
    let key = hostkey::preview(&target).await.map_err(|e| RebindFail::Core(e.into()))?;
    hostkey::still_trusted(&key).map_err(|e| RebindFail::Core(e.into()))?;
    rebind_hub_ssh(st, &*core, &m, &alias, &target, session.as_deref(), core_id, ip).await
}

/// [`rebind`] of a Hub-SSH row after its checks: the re-add and the registry rebind.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn rebind_hub_ssh(st: &AppState, core: &impl CoreCalls, m: &MachineRow, alias: &str, target: &str, session: Option<&str>, core_id: &str, ip: &str) -> Result<MachineRow, RebindFail> {
    use axum::http::StatusCode;
    let _change = st.watch.alias_change();
    let added = readd_steps(st, core, alias, target, session, core_id).await.map_err(RebindFail::Core)?;
    let r = machines::rebind(&mut st.db.lock(), &m.id, core_id, ip, db::now_ms());
    match r {
        Ok(row) => Ok(row),
        Err(machines::RebindError::Internal(e)) => Err(RebindFail::Registry(machines::RebindError::Internal(e))),
        Err(e) => {
            let (code, what) = match &e {
                machines::RebindError::Conflict(_) => ("identity_conflict", "another machine took that core id meanwhile"),
                machines::RebindError::Revoked => ("revoked", "the machine was revoked meanwhile"),
                machines::RebindError::Gone => ("gone", "the machine was forgotten meanwhile"),
                _ => ("not_held", "the machine no longer waits for that core id"),
            };
            let why = AddError { status: StatusCode::CONFLICT, code: code.into(), message: format!("Not rebound: {what}"), extra: json!({"alias": alias}) };
            let line = added_line(alias, core_id, target, &added);
            Err(RebindFail::Core(undo_add(st, core, alias, Some(&line), why, &format!("; {alias} was removed from the Hub core again")).await))
        }
    }
}

// ---- forget and merge: what changes outside the database ------------------------------------------

/// After a forget or merge committed: the record's route ends. A Hub-SSH alias (already removed
/// from the Hub core by the route, `machine.rm`) leaves the Hub's view of that core; a connector
/// machine's live link closes (1012: a paired desktop connects again and its machine comes back
/// as `pending_review`). The record's terminals, workspace and leases leave the sync state.
pub async fn end_route(st: &AppState, m: &MachineRow) {
    if m.route == "hub-ssh"
        && let Some(alias) = &m.hub_alias
    {
        st.watch.forget_alias(alias);
    }
    if let Some(l) = st.links.machine(&m.id) {
        l.close_with(rea_protocol::wire_connector::close::RESTART, "machine forgotten");
    }
    let mut cores: BTreeSet<String> = m.core_id.iter().cloned().collect();
    if let Some((c, _)) = st.watch.machine_core(&m.id) {
        cores.insert(c);
    }
    for core in cores {
        let refs: Vec<(String, String)> = st.watch.terminal_refs().into_iter().filter(|(c, _)| *c == core).collect();
        if st.watch.forget_core(&core) {
            for (c, a) in refs {
                corewatch::publish_removed(st, &c, &a);
            }
        }
    }
    st.bus.delete(rea_protocol::wire_sync::Topic::Workspaces, &m.id);
    corewatch::publish_machine(st, &m.id);
    let _ = st.notices.send(crate::devices::Notice::Machine(m.id.clone()));
}

// ---- the migration review preview -----------------------------------------------------------------

/// Spaces of a `herdr-app` document: id, name, tabs and the terminals placed in its tabs.
pub fn space_previews(doc: &Value) -> Vec<SpacePreview> {
    herdr_app::spaces(doc)
        .iter()
        .map(|s| {
            let tabs = herdr_app::tabs(s);
            let terminals: usize = tabs.iter().map(|t| t.get("root").map(|r| herdr_app::tree_terminals(r).len()).unwrap_or(0)).sum();
            SpacePreview {
                space_id: sanitize::display(s.get("id").and_then(Value::as_str).unwrap_or(""), 80),
                name: sanitize::display(s.get("name").and_then(Value::as_str).unwrap_or(""), limits::WORKSPACE_NAME_MAX_CHARS),
                tabs: tabs.len() as u32,
                terminals: terminals as u32,
            }
        })
        .collect()
}

/// Live machines that may be `m` too: the same core id (its current or a historical one) or the
/// same host name. Never merged automatically: the owner decides.
pub fn duplicates(db: &Connection, m: &MachineRow) -> Result<Vec<Duplicate>> {
    let mut out: Vec<Duplicate> = Vec::new();
    if let Some(core) = &m.core_id {
        let mut q = db.prepare("SELECT DISTINCT c.machine_id FROM machine_cores c JOIN machines x ON x.id = c.machine_id WHERE c.core_id = ?1 AND x.deleted IS NULL AND x.id <> ?2")?;
        for id in q.query_map(params![core, m.id], |r| r.get::<_, String>(0))? {
            out.push(Duplicate { machine_id: id?, reason: DuplicateReason::SameCoreId });
        }
    }
    let host = m.hostname.as_deref().unwrap_or("");
    for x in machines::list(db)? {
        if x.id != m.id && !out.iter().any(|d| d.machine_id == x.id) && same_host(host, x.hostname.as_deref()) {
            out.push(Duplicate { machine_id: x.id, reason: DuplicateReason::SameHostname });
        }
    }
    Ok(out)
}

/// Space names (case and outer spaces ignored) that other machines' layouts use too: the live
/// layouts the Hub holds, else their offline copies.
pub fn conflicting_space_names(st: &AppState, m: &MachineRow, spaces: &[SpacePreview]) -> Vec<String> {
    let mut others: BTreeSet<String> = BTreeSet::new();
    let mut covered: BTreeSet<String> = BTreeSet::new();
    for core in st.watch.core_ids() {
        if let Some(c) = st.watch.core(&core).filter(|c| c.machine_id != m.id && c.layout_read) {
            covered.insert(c.machine_id.clone());
            others.extend(herdr_app::spaces(&c.layout).iter().filter_map(|s| s.get("name").and_then(Value::as_str)).map(|n| n.trim().to_lowercase()));
        }
    }
    let cached: Vec<(String, String)> = {
        let db = st.db.lock();
        let q = db.prepare("SELECT w.machine_id, w.value FROM workspace_cache w JOIN machines x ON x.id = w.machine_id WHERE x.deleted IS NULL AND w.machine_id <> ?1");
        match q {
            Ok(mut q) => q.query_map(params![m.id], |r| Ok((r.get(0)?, r.get(1)?))).map(|it| it.flatten().collect()).unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    };
    for (mid, text) in cached.into_iter().filter(|(mid, _)| !covered.contains(mid)) {
        let _ = mid;
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            others.extend(herdr_app::spaces(&v).iter().filter_map(|s| s.get("name").and_then(Value::as_str)).map(|n| n.trim().to_lowercase()));
        }
    }
    let mut out: Vec<String> = Vec::new();
    for s in spaces {
        let key = s.name.trim().to_lowercase();
        if !key.is_empty() && others.contains(&key) && !out.iter().any(|o| o.trim().to_lowercase() == key) {
            out.push(s.name.clone());
        }
    }
    out
}

/// The shared preferences a desktop's offer sets otherwise than the Hub (`prefs::same`).
pub fn prefs_differences(db: &Connection, offer: &Map<String, Value>) -> Vec<PrefDifference> {
    let hub = crate::prefs::state(db);
    offer
        .iter()
        .filter(|(k, _)| rea_protocol::prefs::is_settings_key(k))
        .filter_map(|(k, here)| {
            let h = hub.values.get(k).cloned().unwrap_or(Value::Null);
            (!rea_protocol::prefs::same(k, &h, here)).then(|| PrefDifference { key: k.clone(), hub: rea_protocol::prefs::normalize(k, &h), here: rea_protocol::prefs::normalize(k, here) })
        })
        .collect()
}

/// What a link sent about its core before its machine was reviewed (kept on the link for the
/// review preview only; nothing of it reaches the sync state).
#[derive(Clone, Debug, Default)]
pub struct Unreviewed {
    /// `herdr-app` as last sent (value, version).
    pub layout: Option<(Value, u64)>,
    /// Live terminals in the last snapshot.
    pub terminals_live: Option<u32>,
    /// The last `prefs.offer`.
    pub offer: Option<Map<String, Value>>,
}

/// `GET /api/v2/machines/{id}/review-preview`.
pub async fn review_preview(st: &AppState, m: &MachineRow) -> ReviewPreview {
    let (mut doc, mut terminals_live, mut note, mut offer) = (None, 0u32, None, None);
    match m.route.as_str() {
        "connector" => match st.links.machine(&m.id).filter(|l| l.is_open()) {
            Some(l) => {
                let u = l.unreviewed();
                offer = u.offer;
                match (u.layout, l.held()) {
                    (_, Some(_)) => note = Some("Its desktop reported another core: rebind it first".to_owned()),
                    (Some((v, _)), None) => {
                        doc = Some(v);
                        terminals_live = u.terminals_live.unwrap_or(0);
                    }
                    (None, None) if m.reviewed => {
                        if let Some((core, _)) = st.watch.machine_core(&m.id)
                            && let Some(c) = st.watch.core(&core)
                        {
                            doc = Some((*c.layout).clone());
                            terminals_live = c.terminals.values().filter(|f| f.state == "live").count() as u32;
                        }
                    }
                    (None, None) => {
                        note = Some(if l.policy().remote_access && l.policy().capabilities.view {
                            "Its desktop has not sent its layout yet".to_owned()
                        } else {
                            "Its desktop does not share its layout (View is off in its Ecosystem settings)".to_owned()
                        })
                    }
                }
            }
            None => note = Some("Its desktop is not connected: its spaces show once it is".to_owned()),
        },
        "hub-ssh" | "hub-core" => match st.core.get().await {
            Ok(core) => {
                let on = if m.route == "hub-ssh" { m.hub_alias.clone() } else { None };
                match core.doc_get(HERDR_APP_DOC, on.as_deref()).await {
                    Ok((v, _)) => doc = Some(v),
                    Err(e) => note = Some(format!("Its layout could not be read now ({})", sanitize::display(&format!("{e}"), 120))),
                }
                if let Ok(r) = core.call("terminal.list", json!({}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await {
                    terminals_live = r
                        .get("terminals")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter(|t| corewatch::alias_of(t) == on)
                        .filter(|t| t.get("state").and_then(Value::as_str) == Some("live"))
                        .count() as u32;
                }
            }
            Err(_) => note = Some("The Hub's core is not reachable".to_owned()),
        },
        _ => note = Some("No route from the Hub".to_owned()),
    }
    let read_only_reason = doc.as_ref().and_then(|d| herdr_app::validate(d).err().map(|e| e.code().to_owned()));
    let spaces = doc.as_ref().map(space_previews).unwrap_or_default();
    let duplicates = duplicates(&st.db.lock(), m).unwrap_or_default();
    let conflicting_space_names = conflicting_space_names(st, m, &spaces);
    let prefs_known = offer.is_some();
    let prefs_differences = offer.as_ref().map(|o| prefs_differences(&st.db.lock(), o)).unwrap_or_default();
    ReviewPreview {
        machine_id: m.id.clone(),
        source: if doc.is_some() { "live".into() } else { "none".into() },
        spaces,
        terminals_live,
        duplicates,
        conflicting_space_names,
        prefs_differences,
        note,
        read_only_reason,
        prefs_known,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::tests_support::{insert_machine, open};

    const C1: &str = "0123456789abcdef0123456789abcdef";
    const C2: &str = "fedcba9876543210fedcba9876543210";
    const C3: &str = "00112233445566778899aabbccddeeff";

    fn sight(alias: &str, core: Option<&str>, host: &str) -> Sighting {
        Sighting { alias: alias.into(), core_id: core.map(str::to_owned), host: host.into(), target: format!("rea@{host}:2222"), version: "0.1.22".into(), state: "connected".into(), since_ms: None, why: None }
    }

    /// S13: the same server seen through a desktop and through the Hub is `certain` by core id;
    /// the same host name with another core is only `possible` (never linked automatically); an
    /// unknown one is `new`; a sighting is never matched on its alias or target.
    #[test]
    fn sightings_are_classified_by_core_id_then_host_name_never_by_alias() {
        let (dir, db) = open("imp-classify");
        let desk = insert_machine(&db.lock(), "mc_desk", "desktop", "connector", Some(C1), Some("laptop"), None);
        let nas = insert_machine(&db.lock(), "mc_nas", "ssh-server", "hub-ssh", Some(C2), Some("nas-box"), Some("nas"));
        let list = vec![sight("nas", Some(C2), "nas-box"), sight("nas-other", Some(C3), "NAS-box "), sight("vps", None, "vps.example"), sight("nas", Some(C2), "dup")];
        assert!(record_sightings(&mut db.lock(), &desk, &list, 10).unwrap());
        let c = candidates(&db.lock()).unwrap();
        assert_eq!(c.len(), 3, "an alias listed twice counts once: {c:?}");
        let by = |a: &str| c.iter().find(|x| x.alias == a).unwrap().clone();
        assert_eq!((by("nas").classification, by("nas").match_machine_id.as_deref()), (Classification::Certain, Some(nas.as_str())));
        assert_eq!((by("nas-other").classification, by("nas-other").match_machine_id.as_deref(), by("nas-other").reason), (Classification::Possible, Some(nas.as_str()), Some(DuplicateReason::SameHostname)));
        assert_eq!((by("vps").classification, by("vps").match_machine_id), (Classification::New, None));
        assert!(by("vps").addable);
        // Same alias as the Hub's own row but another core and host: not matched by alias.
        let again = vec![sight("nas", Some(C3), "elsewhere")];
        record_sightings(&mut db.lock(), &desk, &again, 20).unwrap();
        let c = candidates(&db.lock()).unwrap();
        assert_eq!(c.len(), 1, "aliases no longer listed are gone");
        assert_eq!(c[0].classification, Classification::New);
        // Nothing in the registry changed by any of it (never merged automatically).
        assert_eq!(machines::list(&db.lock()).unwrap().len(), 2);
        assert_eq!(machines::get(&db.lock(), &nas).unwrap().unwrap().core_id.as_deref(), Some(C2));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A row whose core id changes is new again; a linked or ignored row keeps its status while
    /// its core lists the same core.
    #[test]
    fn a_sighting_whose_core_changed_is_new_again() {
        let (dir, db) = open("imp-status");
        let desk = insert_machine(&db.lock(), "mc_desk", "desktop", "connector", Some(C1), Some("laptop"), None);
        record_sightings(&mut db.lock(), &desk, &[sight("a", Some(C2), "a"), sight("b", None, "b")], 1).unwrap();
        let rows = sightings(&db.lock()).unwrap();
        let a = rows.iter().find(|s| s.alias == "a").unwrap().id.clone();
        let b = rows.iter().find(|s| s.alias == "b").unwrap().id.clone();
        mark(&db.lock(), &a, "ignored", None).unwrap();
        mark(&db.lock(), &b, "ignored", None).unwrap();
        assert!(!record_sightings(&mut db.lock(), &desk, &[sight("a", Some(C2), "a"), sight("b", None, "b")], 2).unwrap(), "nothing changed");
        assert!(candidates(&db.lock()).unwrap().is_empty(), "ignored rows are hidden");
        record_sightings(&mut db.lock(), &desk, &[sight("a", Some(C3), "a"), sight("b", None, "b")], 3).unwrap();
        let c = candidates(&db.lock()).unwrap();
        assert_eq!(c.iter().map(|x| x.alias.as_str()).collect::<Vec<_>>(), vec!["a"], "another core on alias a: new again");
        assert_eq!(sighting(&db.lock(), &a).unwrap().unwrap().id, a, "same row");
        let _ = std::fs::remove_dir_all(dir);
    }

    // ---- S13 review: a scripted Hub core for the add, re-add and rebind undo paths ----------------

    type Line = (String, String, Option<String>, String);

    /// A Hub core as herdr-core 0.1.22 behaves for these calls: `machine.add` dials (the core each
    /// (target, session) reaches is scripted), refuses a taken name or a target already added for
    /// that session; `machine.rm` forgets a name; `machine.list` lists the lines (targets as
    /// `ssh://…`). A next add or remove can be made to fail with an error kind.
    #[derive(Default)]
    struct FakeCore {
        lines: std::sync::Mutex<Vec<Line>>,
        reach: std::sync::Mutex<BTreeMap<(String, Option<String>), String>>,
        fail_add: std::sync::Mutex<Option<&'static str>>,
        fail_rm: std::sync::Mutex<Option<&'static str>>,
        calls: std::sync::Mutex<Vec<String>>,
    }

    fn core_err(kind: &str) -> anyhow::Error {
        rea_protocol::hc::CoreError(json!({"code": -32000, "message": kind, "data": {"kind": kind}})).into()
    }

    impl FakeCore {
        fn with(lines: &[(&str, &str, Option<&str>, &str)], reach: &[(&str, Option<&str>, &str)]) -> FakeCore {
            let f = FakeCore::default();
            *f.lines.lock().unwrap() = lines.iter().map(|(n, t, s, c)| ((*n).into(), (*t).into(), s.map(str::to_owned), (*c).into())).collect();
            *f.reach.lock().unwrap() = reach.iter().map(|(t, s, c)| (((*t).into(), s.map(str::to_owned)), (*c).into())).collect();
            f
        }

        fn names(&self) -> Vec<String> {
            self.lines.lock().unwrap().iter().map(|l| l.0.clone()).collect()
        }

        fn answer(&self, method: &str, p: &Value) -> anyhow::Result<Value> {
            self.calls.lock().unwrap().push(method.to_owned());
            let mut lines = self.lines.lock().unwrap();
            match method {
                "machine.list" => Ok(json!({"machines": lines.iter().map(|(n, t, s, c)| json!({"name": n, "target": format!("ssh://{t}"), "session": s, "id": c, "host": "box", "version": "0.1.22", "state": "connected"})).collect::<Vec<_>>()})),
                "machine.add" => {
                    if let Some(k) = self.fail_add.lock().unwrap().take() {
                        return Err(core_err(k));
                    }
                    let target = p["target"].as_str().unwrap().to_owned();
                    let session = p["session"].as_str().map(str::to_owned);
                    let name = p["name"].as_str().unwrap_or("box").to_owned();
                    if lines.iter().any(|l| l.0 == name) {
                        return Err(core_err("name_taken"));
                    }
                    if lines.iter().any(|l| l.1 == target && l.2 == session) {
                        return Err(core_err("already_added"));
                    }
                    let id = self.reach.lock().unwrap().get(&(target.clone(), session.clone())).cloned().ok_or_else(|| core_err("unreachable"))?;
                    lines.push((name.clone(), target, session, id.clone()));
                    Ok(json!({"name": name, "id": id, "host": "box", "version": "0.1.22"}))
                }
                "machine.rm" => {
                    if let Some(k) = self.fail_rm.lock().unwrap().take() {
                        return Err(core_err(k));
                    }
                    let name = p["machine"].as_str().unwrap();
                    let before = lines.len();
                    lines.retain(|l| l.0 != name);
                    if lines.len() == before { Err(core_err("machine_unknown")) } else { Ok(json!({"removed": name})) }
                }
                other => Err(core_err(&format!("unexpected {other}"))),
            }
        }
    }

    impl CoreCalls for FakeCore {
        fn rpc(&self, method: &str, params: Value, _timeout: Duration) -> impl std::future::Future<Output = anyhow::Result<Value>> + Send {
            let r = self.answer(method, &params);
            async move { r }
        }
    }

    const FPR: &str = "SHA256:FsVT/wXdkTDnosKVBCs/A8NrGGKRnxkiSTM688/RPIk";

    /// S13 review (findings 3, 4 and 6): every refusal after `machine.add` removes the new alias
    /// again and adds nothing to the registry: another core than the sighting names
    /// (`core_mismatch` with expected/found), a core the registry knows as its current or a
    /// historical core (`already_known`), a paired desktop's core (`identity_conflict`). A remove
    /// that fails is `502 alias_left` naming the alias, which is then held for review. While an add
    /// is decided, the watcher's epoch moves. S13 review round 2 (finding 4): that hold is in the
    /// database at once (a `pending_review` row, never bound), so a restart before the next poll
    /// (a fresh State over the same data, no hold in memory) never makes a routed row of it.
    #[tokio::test]
    async fn every_undone_add_leaves_the_hub_core_and_the_registry_as_they_were() {
        let dir = crate::db::tests::temp("imp-undo");
        let st = crate::State::for_tests(&dir, true);
        let nas = insert_machine(&st.db.lock(), "mc_nas", "ssh-server", "hub-ssh", Some(C2), Some("nasbox"), Some("nas"));
        let desk = insert_machine(&st.db.lock(), "mc_desk", "desktop", "connector", Some(C1), Some("laptop"), None);
        const C4: &str = "44444444444444444444444444444444";
        const C5: &str = "55555555555555555555555555555555";
        const C6: &str = "66666666666666666666666666666666";
        st.db.lock().execute("INSERT INTO machine_cores (core_id, machine_id, first_seen, last_seen, retired) VALUES (?1, ?2, 1, 1, 2)", params![C5, nas]).unwrap();
        let fake = FakeCore::with(
            &[("nas", "rea@nasbox:22", None, C2)],
            &[("rea@new:22", None, C3), ("rea@nas-again:22", None, C2), ("rea@old:22", None, C5), ("rea@desk:22", None, C1), ("rea@good:22", None, C6)],
        );
        let rows = |st: &AppState| machines::list(&st.db.lock()).unwrap().len();
        let epoch = st.watch.alias_epoch();
        // Another core than the sighting names.
        let e = add_steps(&st, &fake, "rea@new:22", Some("np"), Some(C4), FPR).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), e.extra.clone()), (axum::http::StatusCode::CONFLICT, "core_mismatch", json!({"expected": C4, "found": C3})));
        assert!(e.message.ends_with("nothing was added"), "{}", e.message);
        assert!(!st.watch.aliases_settled(epoch), "the watcher saw an alias change");
        // The same server under a second spelling of its target: current core, then a retired one.
        let e = add_steps(&st, &fake, "rea@nas-again:22", Some("nas2"), None, FPR).await.unwrap_err();
        assert_eq!((e.code.as_str(), e.extra["machine_id"].as_str()), ("already_known", Some(nas.as_str())));
        let e = add_steps(&st, &fake, "rea@old:22", Some("nas3"), None, FPR).await.unwrap_err();
        assert_eq!((e.code.as_str(), e.extra["machine_id"].as_str()), ("already_known", Some(nas.as_str())), "a core in nas's history is nas");
        // A paired desktop's core.
        let e = add_steps(&st, &fake, "rea@desk:22", Some("dk"), None, FPR).await.unwrap_err();
        assert_eq!((e.code.as_str(), e.extra["machine_id"].as_str()), ("identity_conflict", Some(desk.as_str())));
        assert_eq!(fake.names(), vec!["nas"], "every new alias was removed again");
        assert_eq!(rows(&st), 2, "nothing added to the registry");
        let audited: i64 = st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'machine_added'", [], |r| r.get(0)).unwrap();
        assert_eq!(audited, 0);
        // The remove fails: 502 alias_left naming the alias, held for the review.
        *fake.fail_rm.lock().unwrap() = Some("unavailable");
        let e = add_steps(&st, &fake, "rea@new:22", Some("np2"), Some(C4), FPR).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), e.extra["alias"].as_str(), e.extra["cause"]["code"].as_str()), (axum::http::StatusCode::BAD_GATEWAY, "alias_left", Some("np2"), Some("core_mismatch")));
        assert!(!e.message.contains("nothing was added") && e.message.contains("np2"), "{}", e.message);
        assert!(st.watch.alias_held("np2"));
        assert_eq!(fake.names(), vec!["nas", "np2"]);
        let np2 = machines::by_core(&st.db.lock(), C3).unwrap().expect("the hold is a row at once");
        assert_eq!((np2.state.as_str(), np2.reviewed, np2.hub_alias.as_deref(), rows(&st)), ("pending_review", false, Some("np2"), 3));
        assert!(st.watch.route(C3).is_none(), "never bound");
        {
            // The gateway restarts before a poll: no hold in memory; the first poll keeps it held.
            let st2 = crate::State::for_tests(&dir, true);
            assert!(!st2.watch.alias_held("np2"));
            let left = machines::SshLine { alias: "np2".into(), core_id: C3.into(), host: "box".into(), target: "rea@new:22".into(), version: "0.1.22".into(), state: "connected".into(), why: None };
            corewatch::apply_lines(&st2, &[left], db::now_ms(), true);
            let row = machines::by_core(&st2.db.lock(), C3).unwrap().unwrap();
            assert_eq!((row.id.as_str(), row.state.as_str(), row.reviewed), (np2.id.as_str(), "pending_review", false), "still held after a restart");
            assert!(st2.watch.route(C3).is_none(), "never bound or routed");
        }
        fake.lines.lock().unwrap().retain(|l| l.0 != "np2");
        // A core error is the core's answer, nothing more.
        *fake.fail_add.lock().unwrap() = Some("hc_missing");
        let e = add_steps(&st, &fake, "rea@new:22", Some("np3"), None, FPR).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str()), (axum::http::StatusCode::UNPROCESSABLE_ENTITY, "hc_missing"));
        // And a good add: a reviewed row with the confirmed fingerprint.
        let a = add_steps(&st, &fake, "rea@good:22", Some("np4"), Some(C6), FPR).await.unwrap();
        let row = machines::get(&st.db.lock(), &a.machine_id).unwrap().unwrap();
        assert_eq!((a.alias.as_str(), row.core_id.as_deref(), row.reviewed, row.route.as_str()), ("np4", Some(C6), true, "hub-ssh"));
        let fpr: String = st.db.lock().query_row("SELECT host_key_fpr FROM machines WHERE id = ?1", params![a.machine_id], |r| r.get(0)).unwrap();
        assert_eq!(fpr, FPR);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 review (finding 1): the re-add of a Hub-SSH alias. Its line (target, session) comes from
    /// the Hub core's list; an add that fails after the remove is `502 alias_removed` with the
    /// target to add it again; another core answering removes it again (`409 core_mismatch`). A
    /// registry rebind that fails after a good re-add (another machine took the core meanwhile)
    /// removes the alias again too, so one core never has two names on the Hub core.
    #[tokio::test]
    async fn a_hub_ssh_rebind_never_leaves_a_second_alias_behind() {
        let dir = crate::db::tests::temp("imp-readd");
        let st = crate::State::for_tests(&dir, true);
        const CNEW: &str = "66666666666666666666666666666666";
        const C9: &str = "99999999999999999999999999999999";
        let held = |alias: &str, old: &str, new: &str| {
            let SshUpsertRow(id) = upsert_row(&st, alias, old);
            let refused = machines::SshLine { alias: alias.into(), core_id: old.into(), host: "box".into(), target: String::new(), version: String::new(), state: "unreachable".into(), why: Some(format!("a different core answers there (\"{new}\")")) };
            machines::upsert_hub_ssh(&mut st.db.lock(), &refused, 20).unwrap();
            id
        };
        let fx = held("fx", C2, CNEW);
        let fake = FakeCore::with(&[("fx", "rea@fx:22", Some("s1"), C2)], &[("rea@fx:22", Some("s1"), C9)]);
        assert_eq!(line_of(&fake, "fx").await.unwrap(), ("rea@fx:22".to_owned(), Some("s1".to_owned())), "the core lists ssh://…; the Hub dials user@host:port");
        assert_eq!(line_of(&fake, "zz").await.unwrap_err().code, "no_route");
        // The add fails after the remove.
        *fake.fail_add.lock().unwrap() = Some("unreachable");
        let e = readd_steps(&st, &fake, "fx", "rea@fx:22", Some("s1"), CNEW).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), e.extra["target"].as_str(), e.extra["cause"]["code"].as_str()), (axum::http::StatusCode::BAD_GATEWAY, "alias_removed", Some("rea@fx:22"), Some("unreachable")));
        assert!(fake.names().is_empty() && e.message.contains("add it again"), "{}", e.message);
        fake.lines.lock().unwrap().push(("fx".into(), "rea@fx:22".into(), Some("s1".into()), C2.into()));
        // Another core answers there than the one fx waits for.
        let e = readd_steps(&st, &fake, "fx", "rea@fx:22", Some("s1"), CNEW).await.unwrap_err();
        assert_eq!((e.code.as_str(), e.extra.clone()), ("core_mismatch", json!({"expected": CNEW, "found": C9})));
        assert!(fake.names().is_empty() && e.message.contains("fx was removed from the Hub core"), "{}", e.message);
        // The core it waits for: rebound, one line on the Hub core.
        fake.lines.lock().unwrap().push(("fx".into(), "rea@fx:22".into(), Some("s1".into()), C2.into()));
        fake.reach.lock().unwrap().insert(("rea@fx:22".into(), Some("s1".into())), CNEW.into());
        let m = machines::get(&st.db.lock(), &fx).unwrap().unwrap();
        let row = rebind_hub_ssh(&st, &fake, &m, "fx", "rea@fx:22", Some("s1"), CNEW, "").await.unwrap();
        assert_eq!((row.core_id.as_deref(), row.state.as_str()), (Some(CNEW), "offline"));
        assert_eq!(*fake.lines.lock().unwrap(), vec![("fx".to_owned(), "rea@fx:22".to_owned(), Some("s1".to_owned()), CNEW.to_owned())]);
        // Another machine takes the waited-for core between the checks and the registry rebind.
        let gx = held("gx", C3, C9);
        fake.lines.lock().unwrap().push(("gx".into(), "rea@gx:22".into(), None, C3.into()));
        fake.reach.lock().unwrap().insert(("rea@gx:22".into(), None), C9.into());
        let m = machines::get(&st.db.lock(), &gx).unwrap().unwrap();
        let other = insert_machine(&st.db.lock(), "mc_other", "desktop", "connector", Some(C9), None, None);
        let Err(RebindFail::Core(e)) = rebind_hub_ssh(&st, &fake, &m, "gx", "rea@gx:22", None, C9, "").await else { panic!("must fail") };
        assert_eq!(e.code, "identity_conflict");
        assert!(e.message.contains("gx was removed from the Hub core again"), "{}", e.message);
        assert_eq!(fake.names(), vec!["fx"], "no second name for the other machine's core");
        assert_eq!(machines::get(&st.db.lock(), &gx).unwrap().unwrap().core_id.as_deref(), Some(C3), "gx unchanged");
        assert_eq!(machines::holder_of_core(&st.db.lock(), C9).unwrap().as_deref(), Some(other.as_str()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 review round 2 (finding 2): the Hub core names a new server like a registry machine
    /// whose alias left the Hub core (here `nr`, core C2). The add is refused (`409
    /// name_in_registry`, the alias removed again) and that row is untouched: state, note, rev and
    /// host key fingerprint. Only the documented recovery goes on (the row waits for exactly the
    /// answering core: a wiped core whose re-add failed): it answers with that row, still held for
    /// the rebind, its fingerprint kept.
    #[tokio::test]
    async fn an_add_never_takes_over_another_machines_name() {
        let dir = crate::db::tests::temp("imp-name");
        let st = crate::State::for_tests(&dir, true);
        let nr = insert_machine(&st.db.lock(), "mc_nr", "ssh-server", "hub-ssh", Some(C2), Some("nrbox"), Some("nr"));
        st.db.lock().execute("UPDATE machines SET host_key_fpr = 'SHA256:old' WHERE id = ?1", params![nr]).unwrap();
        let fake = FakeCore::with(&[], &[("rea@other:22", None, C3)]);
        let before = machines::get(&st.db.lock(), &nr).unwrap().unwrap();
        let e = add_steps(&st, &fake, "rea@other:22", Some("nr"), None, FPR).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str(), e.extra["machine_id"].as_str()), (axum::http::StatusCode::CONFLICT, "name_in_registry", Some(nr.as_str())));
        assert!(e.message.ends_with("nothing was added"), "{}", e.message);
        assert!(fake.names().is_empty(), "the alias was removed again");
        assert_eq!(machines::get(&st.db.lock(), &nr).unwrap().unwrap(), before, "the other machine is untouched");
        assert_eq!(machines::list(&st.db.lock()).unwrap().len(), 1);
        // The recovery: nr waits for exactly C3 (its alias answered with C3, then the re-add failed).
        let waits = machines::SshLine { alias: "nr".into(), core_id: C2.into(), host: "nrbox".into(), target: String::new(), version: String::new(), state: "unreachable".into(), why: Some(format!("a different core answers there (\"{C3}\")")) };
        machines::upsert_hub_ssh(&mut st.db.lock(), &waits, 5).unwrap();
        let a = add_steps(&st, &fake, "rea@other:22", Some("nr"), None, FPR).await.unwrap();
        let row = machines::get(&st.db.lock(), &a.machine_id).unwrap().unwrap();
        assert_eq!((a.machine_id.as_str(), row.state.as_str(), row.core_id.as_deref()), (nr.as_str(), "identity_conflict", Some(C2)), "held for the rebind");
        let fpr: String = st.db.lock().query_row("SELECT host_key_fpr FROM machines WHERE id = ?1", params![nr], |r| r.get(0)).unwrap();
        assert_eq!(fpr, "SHA256:old", "a held row keeps its fingerprint");
        assert_eq!(fake.names(), vec!["nr"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 review round 2 (finding 5): a key the confirmation appended to known_hosts is taken back
    /// exactly when the add fails (a core error) or is undone (core_mismatch), audited
    /// `host_key_untrusted`; an `alias_left` keeps it and says so; a good add keeps it. A key that
    /// was trusted already is never touched.
    #[tokio::test]
    async fn a_failed_add_takes_back_the_key_it_trusted() {
        let dir = crate::db::tests::temp("imp-key");
        let st = crate::State::for_tests(&dir, true);
        let kh = dir.join("ssh").join("known_hosts");
        std::fs::create_dir_all(kh.parent().unwrap()).unwrap();
        std::fs::write(&kh, "old ssh-ed25519 AAAA\n").unwrap();
        let key = hostkey::parse_keyscan("x ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAINmRIwqU4oNoVGY8B5mMfk2Zezbtc9jrxSnb16M093IB\n").remove(0);
        // What `hostkey::confirm` returns once it appended the key.
        let trust = || -> hostkey::Confirmed {
            let text = hostkey::append_known(&kh, "[new]:22", &key).unwrap();
            hostkey::Confirmed { fingerprint: key.fingerprint.clone(), written: Some(hostkey::Written { name: "[new]:22".into(), file: kh.clone(), text }) }
        };
        let read = || std::fs::read_to_string(&kh).unwrap();
        let fake = FakeCore::with(&[], &[("rea@new:22", None, C3), ("rea@good:22", None, C2)]);
        let untrusted = || -> i64 { st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'host_key_untrusted'", [], |r| r.get(0)).unwrap() };
        // machine.add fails.
        *fake.fail_add.lock().unwrap() = Some("unreachable");
        let e = add_confirmed(&st, &fake, "rea@new:22", Some("np"), None, &trust(), "").await.unwrap_err();
        assert_eq!(e.code, "unreachable");
        assert_eq!(read(), "old ssh-ed25519 AAAA\n", "the key it trusted is taken back");
        assert_eq!(untrusted(), 1);
        // The add is undone (another core than the sighting names).
        let e = add_confirmed(&st, &fake, "rea@new:22", Some("np"), Some(C4X), &trust(), "").await.unwrap_err();
        assert_eq!(e.code, "core_mismatch");
        assert_eq!(read(), "old ssh-ed25519 AAAA\n");
        assert_eq!((untrusted(), fake.names().len()), (2, 0));
        // The undo's remove fails: alias_left keeps the key (the alias stays) and says so.
        *fake.fail_rm.lock().unwrap() = Some("unavailable");
        let e = add_confirmed(&st, &fake, "rea@new:22", Some("np2"), Some(C4X), &trust(), "").await.unwrap_err();
        assert_eq!(e.code, "alias_left");
        assert!(e.message.contains("stays trusted"), "{}", e.message);
        assert!(read().contains("[new]:22 ssh-ed25519"));
        assert_eq!(untrusted(), 2);
        std::fs::write(&kh, "old ssh-ed25519 AAAA\n").unwrap();
        // A good add keeps it; a trusted key (nothing written) is never touched by a failure.
        let a = add_confirmed(&st, &fake, "rea@good:22", Some("ok"), None, &trust(), "").await.unwrap();
        assert_eq!(a.alias, "ok");
        let with_key = read();
        assert!(with_key.contains("[new]:22 ssh-ed25519"));
        *fake.fail_add.lock().unwrap() = Some("unreachable");
        let already = hostkey::Confirmed { fingerprint: key.fingerprint.clone(), written: None };
        assert_eq!(add_confirmed(&st, &fake, "rea@good:22", Some("nq"), None, &already, "").await.unwrap_err().code, "unreachable");
        assert_eq!(read(), with_key);
        assert_eq!(untrusted(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    const C4X: &str = "44444444444444444444444444444444";

    struct SshUpsertRow(String);

    fn upsert_row(st: &AppState, alias: &str, core: &str) -> SshUpsertRow {
        let line = machines::SshLine { alias: alias.into(), core_id: core.into(), host: "box".into(), target: String::new(), version: String::new(), state: "connected".into(), why: None };
        match machines::upsert_hub_ssh(&mut st.db.lock(), &line, 10).unwrap() {
            machines::SshUpsert::Row(id, _) => SshUpsertRow(id),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn review_preview_parts() {
        let doc = json!({"spaces": [
            {"id": "sp1", "name": "Work", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [
                {"id": "p1", "type": "block", "content": {"terminal": "t1"}}, {"id": "p2", "type": "block", "content": {"terminal": "t2"}}]}}]},
            {"id": "sp2", "name": "Notes\u{202E}", "tabs": []}
        ]});
        let s = space_previews(&doc);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].space_id.as_str(), s[0].name.as_str(), s[0].tabs, s[0].terminals), ("sp1", "Work", 1, 2));
        assert_eq!(s[1].name, "Notes", "display strings are sanitized");
        let (dir, db) = open("imp-dups");
        let a = insert_machine(&db.lock(), "mc_a", "desktop", "connector", Some(C1), Some("box"), None);
        let b = insert_machine(&db.lock(), "mc_b", "server", "hub-ssh", Some(C2), Some("BOX"), Some("b"));
        db.lock().execute("INSERT INTO machine_cores (core_id, machine_id, first_seen, last_seen, retired) VALUES (?1, ?2, 1, 1, 5)", params![C3, b]).unwrap();
        db.lock().execute("UPDATE machines SET core_id = ?1 WHERE id = ?2", params![C3, a]).unwrap();
        let row = machines::get(&db.lock(), &a).unwrap().unwrap();
        let d = duplicates(&db.lock(), &row).unwrap();
        assert_eq!(d, vec![Duplicate { machine_id: b.clone(), reason: DuplicateReason::SameCoreId }], "a historical core counts; listed once");
        db.lock().execute("UPDATE machine_cores SET core_id = ?1 WHERE core_id = ?2", params!["ffffffffffffffffffffffffffffffff", C3]).unwrap();
        let d = duplicates(&db.lock(), &row).unwrap();
        assert_eq!(d, vec![Duplicate { machine_id: b, reason: DuplicateReason::SameHostname }]);
        // Preferences: only keys set otherwise than the Hub, compared as preferences.
        crate::prefs::apply(&mut db.lock(), &[rea_protocol::wire_connector::PrefChange { key: "theme".into(), value: json!("ink"), base_rev: 0 }], crate::prefs::Actor::Owner { session_tag: "sess0000", ip: "" }, 1).unwrap();
        let offer: Map<String, Value> = serde_json::from_value(json!({"theme": "ink", "font": "Mono", "terminal_line_height": 1.0, "appearance": null, "zoom": 3})).unwrap();
        let diff = prefs_differences(&db.lock(), &offer);
        assert_eq!(diff, vec![PrefDifference { key: "font".into(), hub: Value::Null, here: json!("Mono") }]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
