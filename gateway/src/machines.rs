//! The machine registry (M08 slice S5; docs/MACHINE-REGISTRY.md): rows for the Hub container
//! core and for the Hub-SSH machines of the Hub core, keyed by `core_id` through `machine_cores`,
//! the `Machine` view of every row, and `PATCH` of the owner-editable fields.
//!
//! Rows of connector machines are created by pairing approval (S4) and kept current by the
//! connector link (S7); they are listed here as stored. Import, merge, forget, rebind and the
//! migration review are S13.
//!
//! Rules applied here:
//! - A machine is identified by the core's id, never by host name or alias. A `core_id` that
//!   already belongs to another route's machine is never taken over (the unique index would
//!   refuse it anyway): that line stays a sighting.
//! - A Hub-SSH alias that starts answering with another `core_id` is not re-bound silently: the
//!   row becomes `identity_conflict` (`identity_note = 'core_id_changed:<id>'`) until the owner
//!   rebinds (S13).
//! - A `core_id` whose machine was forgotten (tombstone) comes back as a new row in
//!   `pending_review`, never as the old row.
//! - The Hub container row follows the Hub core: if the container's core id changes (an image
//!   upgrade can reset it), the old id is retired in `machine_cores` and the row keeps its
//!   `machine_id` (the Hub owns that core; nothing else can claim it).
//!
//! Times are Unix ms; `rev` increases with every visible change.

use crate::db::{self, Audit, Db};
use anyhow::Result;
use rea_protocol::ids::{self, IdKind};
use rea_protocol::wire_sync::{Machine, MachineState, Role, Route, RootView};
use rea_protocol::{limits, sanitize};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::Value;

const COLUMNS: &str = "id, display_name, role, route, owner_device, hub_alias, core_id, core_name, core_version, os, arch, hostname, app_version, capabilities, roots, state, state_since, why, reviewed, last_seen, rev, deleted, identity_note";

/// One registry row as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineRow {
    pub id: String,
    pub display_name: String,
    pub role: String,
    pub route: String,
    pub owner_device: Option<String>,
    pub hub_alias: Option<String>,
    pub core_id: Option<String>,
    pub core_name: Option<String>,
    pub core_version: Option<String>,
    pub os: Option<String>,
    pub arch: Option<String>,
    pub hostname: Option<String>,
    pub app_version: Option<String>,
    pub capabilities: String,
    pub roots: String,
    pub state: String,
    pub state_since: Option<u64>,
    pub why: Option<String>,
    pub reviewed: bool,
    pub last_seen: Option<u64>,
    pub rev: u64,
    pub deleted: Option<u64>,
    pub identity_note: Option<String>,
}

fn opt_u64(r: &Row<'_>, i: usize) -> rusqlite::Result<Option<u64>> {
    Ok(r.get::<_, Option<i64>>(i)?.map(|v| v.max(0) as u64))
}

impl MachineRow {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<MachineRow> {
        Ok(MachineRow {
            id: r.get(0)?,
            display_name: r.get(1)?,
            role: r.get(2)?,
            route: r.get(3)?,
            owner_device: r.get(4)?,
            hub_alias: r.get(5)?,
            core_id: r.get(6)?,
            core_name: r.get(7)?,
            core_version: r.get(8)?,
            os: r.get(9)?,
            arch: r.get(10)?,
            hostname: r.get(11)?,
            app_version: r.get(12)?,
            capabilities: r.get(13)?,
            roots: r.get(14)?,
            state: r.get(15)?,
            state_since: opt_u64(r, 16)?,
            why: r.get(17)?,
            reviewed: r.get::<_, i64>(18)? != 0,
            last_seen: opt_u64(r, 19)?,
            rev: r.get::<_, i64>(20)?.max(0) as u64,
            deleted: opt_u64(r, 21)?,
            identity_note: r.get(22)?,
        })
    }

    pub fn route(&self) -> Route {
        parse_route(&self.route)
    }

    /// The `Machine` clients see.
    pub fn view(&self) -> Machine {
        let roots: Vec<RootView> = serde_json::from_str::<Value>(&self.roots)
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|r| Some(RootView { id: r.get("id")?.as_str()?.to_owned(), label: sanitize::name(r.get("label")?.as_str()?) }))
            .collect();
        Machine {
            machine_id: self.id.clone(),
            display_name: self.display_name.clone(),
            role: parse_role(&self.role),
            route: self.route(),
            core_id: self.core_id.clone(),
            core_name: self.core_name.clone(),
            core_version: self.core_version.clone(),
            os: self.os.clone(),
            arch: self.arch.clone(),
            hostname: self.hostname.clone(),
            owner_device: self.owner_device.clone(),
            state: parse_state(&self.state),
            state_since: self.state_since,
            why: self.why.clone(),
            last_seen: self.last_seen,
            capabilities: serde_json::from_str(&self.capabilities).unwrap_or(Value::Object(Default::default())),
            roots,
            reviewed: self.reviewed,
            lease_enforced: lease_enforced(self.route(), self.app_version.as_deref()),
            app_version: self.app_version.clone(),
            rev: self.rev,
        }
    }
}

/// Whether the machine's desktop follows `rea.control` (controller_lease TRUST BOUNDARY): the
/// Hub container core has no desktop and only the Hub reaches it (enforced); a Hub-SSH machine
/// may also be reached by desktops through their own `machine.add` (cooperative only: not
/// enforced); a connector machine enforces from desktop 0.8.0 on.
pub fn lease_enforced(route: Route, app_version: Option<&str>) -> bool {
    match route {
        Route::HubCore => true,
        Route::Connector => app_version.is_some_and(|v| rea_protocol::wire_connector::semver(v) >= (0, 8, 0)),
        Route::HubSsh | Route::None => false,
    }
}

pub fn parse_route(s: &str) -> Route {
    match s {
        "hub-core" => Route::HubCore,
        "hub-ssh" => Route::HubSsh,
        "connector" => Route::Connector,
        _ => Route::None,
    }
}

pub fn parse_role(s: &str) -> Role {
    match s {
        "hub-container" => Role::HubContainer,
        "desktop" => Role::Desktop,
        "nas-host" => Role::NasHost,
        "ssh-server" => Role::SshServer,
        _ => Role::Server,
    }
}

pub fn role_str(r: Role) -> &'static str {
    match r {
        Role::HubContainer => "hub-container",
        Role::Desktop => "desktop",
        Role::Server => "server",
        Role::NasHost => "nas-host",
        Role::SshServer => "ssh-server",
    }
}

pub fn parse_state(s: &str) -> MachineState {
    match s {
        "online" => MachineState::Online,
        "connecting" => MachineState::Connecting,
        "needs_login" => MachineState::NeedsLogin,
        "unreachable" => MachineState::Unreachable,
        "identity_conflict" => MachineState::IdentityConflict,
        "revoked" => MachineState::Revoked,
        "no_route" => MachineState::NoRoute,
        "pending_review" => MachineState::PendingReview,
        _ => MachineState::Offline,
    }
}

pub fn state_str(s: MachineState) -> &'static str {
    match s {
        MachineState::Online => "online",
        MachineState::Offline => "offline",
        MachineState::Connecting => "connecting",
        MachineState::NeedsLogin => "needs_login",
        MachineState::Unreachable => "unreachable",
        MachineState::IdentityConflict => "identity_conflict",
        MachineState::Revoked => "revoked",
        MachineState::NoRoute => "no_route",
        MachineState::PendingReview => "pending_review",
    }
}

/// A Hub-SSH line state (`MachineView.state` of the Hub core's machine.list) as a registry state.
pub fn line_state(core_state: &str) -> MachineState {
    match core_state {
        "connected" => MachineState::Online,
        "connecting" => MachineState::Connecting,
        "needs_login" => MachineState::NeedsLogin,
        "unreachable" => MachineState::Unreachable,
        _ => MachineState::Offline,
    }
}

pub fn get(db: &Connection, id: &str) -> Result<Option<MachineRow>> {
    Ok(db.query_row(&format!("SELECT {COLUMNS} FROM machines WHERE id = ?1"), params![id], MachineRow::from_row).optional()?)
}

/// Live (not forgotten) machines, oldest first.
pub fn list(db: &Connection) -> Result<Vec<MachineRow>> {
    let mut q = db.prepare(&format!("SELECT {COLUMNS} FROM machines WHERE deleted IS NULL ORDER BY created, id"))?;
    let rows = q.query_map([], MachineRow::from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// The live machine whose current core is `core_id`.
pub fn by_core(db: &Connection, core_id: &str) -> Result<Option<MachineRow>> {
    Ok(db.query_row(&format!("SELECT {COLUMNS} FROM machines WHERE core_id = ?1 AND deleted IS NULL"), params![core_id], MachineRow::from_row).optional()?)
}

/// The machine `machine_cores` binds `core_id` to (live or forgotten), and whether that core id
/// is retired there.
fn bound(db: &Connection, core_id: &str) -> Result<Option<(MachineRow, bool)>> {
    let row: Option<(String, Option<i64>)> = db.query_row("SELECT machine_id, retired FROM machine_cores WHERE core_id = ?1", params![core_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((mid, retired)) = row else { return Ok(None) };
    Ok(get(db, &mid)?.map(|m| (m, retired.is_some())))
}

fn bind_core(db: &Connection, core_id: &str, machine_id: &str, now: u64) -> Result<()> {
    db.execute(
        "INSERT INTO machine_cores (core_id, machine_id, first_seen, last_seen, retired) VALUES (?1, ?2, ?3, ?3, NULL)
         ON CONFLICT(core_id) DO UPDATE SET machine_id = excluded.machine_id, last_seen = excluded.last_seen, retired = NULL",
        params![core_id, machine_id, now as i64],
    )?;
    Ok(())
}

fn retire_core(db: &Connection, core_id: &str, now: u64) -> Result<()> {
    db.execute("UPDATE machine_cores SET retired = ?1 WHERE core_id = ?2 AND retired IS NULL", params![now as i64, core_id])?;
    Ok(())
}

/// What the Hub learned about its own container core (hello / server.status).
#[derive(Clone, Debug, Default)]
pub struct HubCoreFacts {
    pub core_id: String,
    pub core_name: String,
    pub core_version: String,
    pub hostname: String,
}

/// The registry row of the Hub container core, created or brought up to date and set online.
/// Returns its id and whether its view changed; None when another route's machine already holds
/// this core id (it is left alone and the Hub core has no row).
pub fn ensure_hub_container(db: &mut Connection, f: &HubCoreFacts, hub_name: &str, now: u64) -> Result<Option<(String, bool)>> {
    if !ids::is_core_id(&f.core_id) {
        anyhow::bail!("the Hub core reported no valid core id");
    }
    let tx = db.transaction()?;
    let existing = match bound(&tx, &f.core_id)? {
        Some((m, _)) if m.deleted.is_none() && m.route == "hub-core" => Some(m),
        Some((m, _)) if m.deleted.is_none() => {
            tracing::warn!("the Hub core's id belongs to machine {} (route {}): no Hub container row", m.id, m.route);
            return Ok(None);
        }
        _ => None,
    };
    let existing = match existing {
        Some(m) => Some(m),
        None => tx.query_row(&format!("SELECT {COLUMNS} FROM machines WHERE route = 'hub-core' AND deleted IS NULL ORDER BY created LIMIT 1"), [], MachineRow::from_row).optional()?,
    };
    let (id, changed) = match existing {
        Some(m) => {
            if m.core_id.as_deref() != Some(f.core_id.as_str()) {
                if let Some(old) = &m.core_id {
                    retire_core(&tx, old, now)?;
                }
                if by_core(&tx, &f.core_id)?.is_some() {
                    tracing::warn!("the Hub core's new id belongs to another machine: the Hub container row keeps its old core id");
                    return Ok(None);
                }
                tracing::warn!("the Hub container core id changed; machine {} now follows the new id", m.id);
            }
            let same = m.core_id.as_deref() == Some(f.core_id.as_str())
                && m.core_name.as_deref() == Some(f.core_name.as_str())
                && m.core_version.as_deref() == Some(f.core_version.as_str())
                && m.hostname.as_deref() == Some(f.hostname.as_str())
                && m.state == "online";
            if same {
                tx.execute("UPDATE machines SET last_seen = ?1 WHERE id = ?2", params![now as i64, m.id])?;
            } else {
                tx.execute(
                    "UPDATE machines SET core_id = ?1, core_name = ?2, core_version = ?3, hostname = ?4, state = 'online', state_since = CASE WHEN state = 'online' THEN state_since ELSE ?5 END,
                            why = NULL, last_seen = ?5, rev = rev + 1 WHERE id = ?6",
                    params![f.core_id, f.core_name, f.core_version, f.hostname, now as i64, m.id],
                )?;
            }
            (m.id, !same)
        }
        None => {
            let id = ids::new_id(IdKind::Machine);
            let name = sanitize::display(hub_name, limits::DEVICE_NAME_MAX_CHARS);
            tx.execute(
                "INSERT INTO machines (id, display_name, role, route, core_id, core_name, core_version, os, arch, hostname, state, state_since, reviewed, created, last_seen, rev)
                 VALUES (?1, ?2, 'hub-container', 'hub-core', ?3, ?4, ?5, 'linux', ?6, ?7, 'online', ?8, 1, ?8, ?8, 1)",
                params![id, if name.trim().is_empty() { "Hub" } else { name.trim() }, f.core_id, f.core_name, f.core_version, std::env::consts::ARCH, f.hostname, now as i64],
            )?;
            db::audit(&tx, &Audit { event: "machine_added", detail: &format!("{id} hub-container"), actor: "system", machine_id: Some(&id), ip: "" })?;
            (id, true)
        }
    };
    bind_core(&tx, &f.core_id, &id, now)?;
    tx.commit()?;
    Ok(Some((id, changed)))
}

/// One line of the Hub core's `machine.list`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SshLine {
    pub alias: String,
    pub core_id: String,
    pub host: String,
    pub version: String,
    pub state: String,
    pub why: Option<String>,
}

impl SshLine {
    /// A `MachineView` of machine.list, or None when it has no usable alias or core id (a machine
    /// that never connected reports no id yet).
    pub fn from_core(m: &Value) -> Option<SshLine> {
        let alias = m.get("name")?.as_str()?;
        let core_id = m.get("id")?.as_str()?;
        if !ids::is_machine_alias(alias) || !ids::is_core_id(core_id) {
            return None;
        }
        Some(SshLine {
            alias: alias.to_owned(),
            core_id: core_id.to_owned(),
            host: sanitize::display(m.get("host").and_then(Value::as_str).unwrap_or(""), limits::DEVICE_NAME_MAX_CHARS),
            version: sanitize::display(m.get("version").and_then(Value::as_str).unwrap_or(""), limits::SHORT_TEXT_MAX_CHARS),
            state: m.get("state").and_then(Value::as_str).unwrap_or("").to_owned(),
            why: m.get("why").and_then(Value::as_str).map(|w| sanitize::display(w, limits::STATUS_MSG_MAX_CHARS)),
        })
    }
}

/// What [`upsert_hub_ssh`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshUpsert {
    /// The row (its id) and whether its view changed.
    Row(String, bool),
    /// The row (its id, whether its view changed) is held: its alias answers with another core
    /// id (`identity_conflict`), or it waits for the owner (`pending_review`, `revoked`, not
    /// reviewed). The watcher must not bind the line's core to it (TM-08).
    Held(String, bool),
    /// The core id belongs to a machine of another route (a paired desktop or the Hub core): left
    /// alone, a sighting for S13.
    OtherRoute(String),
}

/// Creates or updates the `hub-ssh` row of one machine.list line.
pub fn upsert_hub_ssh(db: &mut Connection, line: &SshLine, now: u64) -> Result<SshUpsert> {
    let tx = db.transaction()?;
    let state = line_state(&line.state);
    let out = match bound(&tx, &line.core_id)? {
        Some((m, _)) if m.deleted.is_none() && m.route != "hub-ssh" => SshUpsert::OtherRoute(m.id),
        Some((m, false)) if m.deleted.is_none() => {
            let id = m.id.clone();
            let changed = update_ssh_row(&tx, &m, line, state, now)?;
            SshUpsert::Row(id, changed)
        }
        bound_row => {
            // Not bound to a live row (new, retired or forgotten). An alias row with another core
            // id means the alias now answers with a different core: never re-bound silently.
            let alias_row = tx
                .query_row(&format!("SELECT {COLUMNS} FROM machines WHERE route = 'hub-ssh' AND hub_alias = ?1 AND deleted IS NULL"), params![line.alias], MachineRow::from_row)
                .optional()?;
            match alias_row {
                Some(m) if m.core_id.as_deref() != Some(line.core_id.as_str()) => {
                    let note = format!("core_id_changed:{}", line.core_id);
                    let changed = m.state != "identity_conflict" || m.identity_note.as_deref() != Some(note.as_str());
                    if changed {
                        tx.execute(
                            "UPDATE machines SET state = 'identity_conflict', state_since = ?1, why = 'core_id_changed', identity_note = ?2, rev = rev + 1 WHERE id = ?3",
                            params![now as i64, note, m.id],
                        )?;
                        db::audit(&tx, &Audit { event: "machine_identity_conflict", detail: &m.id, actor: "system", machine_id: Some(&m.id), ip: "" })?;
                    }
                    SshUpsert::Row(m.id, changed)
                }
                Some(m) => {
                    // The same alias and core id, its binding retired: bind it again.
                    let id = m.id.clone();
                    update_ssh_row(&tx, &m, line, state, now)?;
                    bind_core(&tx, &line.core_id, &id, now)?;
                    SshUpsert::Row(id, true)
                }
                None => {
                    let forgotten = matches!(&bound_row, Some((m, _)) if m.deleted.is_some());
                    let id = ids::new_id(IdKind::Machine);
                    let (st, reviewed) = if forgotten { ("pending_review", 0) } else { (state_str(state), 1) };
                    tx.execute(
                        "INSERT INTO machines (id, display_name, role, route, hub_alias, core_id, core_name, core_version, hostname, state, state_since, why, reviewed, created, last_seen, rev)
                         VALUES (?1, ?2, 'ssh-server', 'hub-ssh', ?2, ?3, ?4, ?5, ?4, ?6, ?7, ?8, ?9, ?7, ?10, 1)",
                        params![id, line.alias, line.core_id, line.host, line.version, st, now as i64, line.why, reviewed, (state == MachineState::Online).then_some(now as i64)],
                    )?;
                    bind_core(&tx, &line.core_id, &id, now)?;
                    db::audit(&tx, &Audit { event: "machine_added", detail: &format!("{id} hub-ssh{}", if forgotten { " pending_review" } else { "" }), actor: "system", machine_id: Some(&id), ip: "" })?;
                    SshUpsert::Row(id, true)
                }
            }
        }
    };
    // A row the owner has not accepted (or whose alias answers with another core) is held.
    let out = match out {
        SshUpsert::Row(id, changed) => match get(&tx, &id)? {
            Some(m) if m.core_id.as_deref() != Some(line.core_id.as_str()) || matches!(m.state.as_str(), "identity_conflict" | "pending_review" | "revoked") || !m.reviewed => SshUpsert::Held(id, changed),
            _ => SshUpsert::Row(id, changed),
        },
        other => other,
    };
    tx.commit()?;
    Ok(out)
}

fn update_ssh_row(tx: &Connection, m: &MachineRow, line: &SshLine, state: MachineState, now: u64) -> Result<bool> {
    // A held row keeps its hold (identity conflict, pending review) until the owner acts.
    let new_state = if matches!(m.state.as_str(), "identity_conflict" | "pending_review" | "revoked") { m.state.clone() } else { state_str(state).to_owned() };
    let same = m.hub_alias.as_deref() == Some(line.alias.as_str())
        && m.hostname.as_deref() == Some(line.host.as_str())
        && m.core_name.as_deref() == Some(line.host.as_str())
        && m.core_version.as_deref() == Some(line.version.as_str())
        && m.state == new_state
        && m.why == line.why;
    if same {
        if new_state == "online" {
            tx.execute("UPDATE machines SET last_seen = ?1 WHERE id = ?2", params![now as i64, m.id])?;
        }
        return Ok(false);
    }
    tx.execute(
        "UPDATE machines SET hub_alias = ?1, hostname = ?2, core_name = ?2, core_version = ?3, why = ?4,
                state_since = CASE WHEN state = ?5 THEN state_since ELSE ?6 END, state = ?5,
                last_seen = CASE WHEN ?5 = 'online' THEN ?6 ELSE last_seen END, rev = rev + 1 WHERE id = ?7",
        params![line.alias, line.host, line.version, line.why, new_state, now as i64, m.id],
    )?;
    Ok(true)
}

/// Sets a machine's state (and why); true when it changed. Online also refreshes `last_seen`.
pub fn set_state(db: &Connection, id: &str, state: MachineState, why: Option<&str>, now: u64) -> Result<bool> {
    let s = state_str(state);
    let n = db.execute(
        "UPDATE machines SET state = ?1, why = ?2, state_since = ?3, last_seen = CASE WHEN ?1 = 'online' THEN ?3 ELSE last_seen END, rev = rev + 1
         WHERE id = ?4 AND (state <> ?1 OR why IS NOT ?2) AND state NOT IN ('identity_conflict', 'pending_review', 'revoked')",
        params![s, why, now as i64, id],
    )?;
    Ok(n > 0)
}

// ---- connector machines (S7) ------------------------------------------------------------------------

/// The live machine that holds `core_id` now, else the live machine `machine_cores` binds it to
/// (retired or not): whoever already owns that core id.
pub fn holder_of_core(db: &Connection, core_id: &str) -> Result<Option<String>> {
    if let Some(id) = db.query_row("SELECT id FROM machines WHERE core_id = ?1 AND deleted IS NULL", params![core_id], |r| r.get::<_, String>(0)).optional()? {
        return Ok(Some(id));
    }
    Ok(db
        .query_row("SELECT m.id FROM machine_cores c JOIN machines m ON m.id = c.machine_id WHERE c.core_id = ?1 AND m.deleted IS NULL", params![core_id], |r| r.get::<_, String>(0))
        .optional()?)
}

/// A connector machine reported a core the Hub does not know: held (`identity_conflict`,
/// `identity_note = 'core_id_changed:<id>'`) until the owner rebinds. True when it changed.
/// A `revoked` row is never touched (a revoked machine cannot be made rebindable), and a
/// `pending_review` row keeps its state and only records the note.
pub fn hold_identity(db: &Connection, id: &str, note: &str, now: u64) -> Result<bool> {
    let n = db.execute(
        "UPDATE machines SET identity_note = ?1, rev = rev + 1,
                state = CASE WHEN state = 'pending_review' THEN state ELSE 'identity_conflict' END,
                state_since = CASE WHEN state = 'pending_review' THEN state_since ELSE ?2 END,
                why = CASE WHEN state = 'pending_review' THEN why ELSE 'the core reported a new core id' END
         WHERE id = ?3 AND deleted IS NULL AND state <> 'revoked'
           AND (identity_note IS NOT ?1 OR state NOT IN ('identity_conflict', 'pending_review'))",
        params![note, now as i64, id],
    )?;
    Ok(n > 0)
}

/// A machine that must never be routed again: its row is `revoked`, or its owning device is.
pub fn is_revoked(db: &Connection, m: &MachineRow) -> Result<bool> {
    if m.state == "revoked" {
        return Ok(true);
    }
    let Some(owner) = &m.owner_device else { return Ok(false) };
    let revoked: Option<Option<i64>> = db.query_row("SELECT revoked FROM devices WHERE id = ?1", params![owner], |r| r.get(0)).optional()?;
    Ok(matches!(revoked, Some(Some(_))))
}

/// The machine's own core is back on its link: a hold left by a core that answered with another
/// id (and was never rebound) ends. True when it changed.
pub fn clear_identity_hold(db: &Connection, id: &str, now: u64) -> Result<bool> {
    let n = db.execute(
        "UPDATE machines SET state = 'offline', identity_note = NULL, why = NULL, state_since = ?1, rev = rev + 1 WHERE id = ?2 AND route = 'connector' AND state = 'identity_conflict'",
        params![now as i64, id],
    )?;
    Ok(n > 0)
}

/// The link saw `core_id` on `machine_id` now.
pub fn touch_core(db: &Connection, core_id: &str, machine_id: &str, now: u64) -> Result<()> {
    db.execute("UPDATE machine_cores SET last_seen = ?1 WHERE core_id = ?2 AND machine_id = ?3", params![now as i64, core_id, machine_id])?;
    Ok(())
}

/// Why a rebind was refused.
#[derive(Debug)]
pub enum RebindError {
    NotFound,
    /// The machine does not wait for this core id (`identity_note` names another, or none).
    NotHeld,
    /// Another machine holds that core id.
    Conflict(String),
    /// The machine, or the device that owns it, is revoked: it is never routed again.
    Revoked,
    Internal(anyhow::Error),
}

impl From<rusqlite::Error> for RebindError {
    fn from(e: rusqlite::Error) -> Self {
        RebindError::Internal(e.into())
    }
}

impl From<anyhow::Error> for RebindError {
    fn from(e: anyhow::Error) -> Self {
        RebindError::Internal(e)
    }
}

/// `POST /api/v2/machines/{id}/rebind {core_id}` (step-up): the owner confirms that the held
/// machine's new core is the same machine. The old core id is retired in `machine_cores`, the new
/// one bound; the machine leaves `identity_conflict`. Audited `machine_rebound`.
pub fn rebind(db: &mut Connection, id: &str, core_id: &str, ip: &str, now: u64) -> Result<MachineRow, RebindError> {
    if !ids::is_core_id(core_id) {
        return Err(RebindError::NotHeld);
    }
    let tx = db.transaction()?;
    let m = get(&tx, id)?.filter(|m| m.deleted.is_none()).ok_or(RebindError::NotFound)?;
    if is_revoked(&tx, &m)? {
        return Err(RebindError::Revoked);
    }
    if m.identity_note.as_deref() != Some(&format!("core_id_changed:{core_id}")) {
        return Err(RebindError::NotHeld);
    }
    if let Some(other) = holder_of_core(&tx, core_id)?.filter(|o| *o != m.id) {
        return Err(RebindError::Conflict(other));
    }
    if let Some(old) = &m.core_id {
        retire_core(&tx, old, now)?;
    }
    bind_core(&tx, core_id, &m.id, now)?;
    tx.execute(
        "UPDATE machines SET core_id = ?1, identity_note = NULL, why = NULL, state = 'offline', state_since = ?2, rev = rev + 1 WHERE id = ?3",
        params![core_id, now as i64, m.id],
    )?;
    db::audit(&tx, &Audit { event: "machine_rebound", detail: &format!("{} -> {core_id}", m.core_id.as_deref().unwrap_or("-")), actor: "owner", machine_id: Some(&m.id), ip })?;
    let row = get(&tx, id)?.ok_or(RebindError::NotFound)?;
    tx.commit()?;
    Ok(row)
}

/// `POST /api/v2/machines/{id}/review {accept:true}`: the owner accepts the machine (migration
/// review, MACHINE-REGISTRY.md); a `pending_review` row becomes `offline` until its route says
/// otherwise. Audited `machine_reviewed`. None: no such machine.
pub fn review(db: &Connection, id: &str, ip: &str, now: u64) -> Result<Option<MachineRow>> {
    let n = db.execute(
        "UPDATE machines SET reviewed = 1, state = CASE WHEN state = 'pending_review' THEN 'offline' ELSE state END, state_since = CASE WHEN state = 'pending_review' THEN ?1 ELSE state_since END, rev = rev + 1
         WHERE id = ?2 AND deleted IS NULL",
        params![now as i64, id],
    )?;
    if n == 0 {
        return Ok(None);
    }
    db::audit(db, &Audit { event: "machine_reviewed", detail: "", actor: "owner", machine_id: Some(id), ip })?;
    get(db, id)
}

/// Why a PATCH was refused.
#[derive(Debug)]
pub enum PatchError {
    NotFound,
    Invalid(String),
    RevMismatch(Box<Machine>),
    Internal(anyhow::Error),
}

impl From<rusqlite::Error> for PatchError {
    fn from(e: rusqlite::Error) -> Self {
        PatchError::Internal(e.into())
    }
}

/// `PATCH /api/v2/machines/{id} {display_name?, role?, base_rev}`: CAS on `rev`.
pub fn patch(db: &Db, id: &str, display_name: Option<&str>, role: Option<Role>, base_rev: u64, ip: &str) -> Result<Machine, PatchError> {
    let name = match display_name.map(str::trim) {
        Some(n) if n.is_empty() || n.chars().count() > limits::DEVICE_NAME_MAX_CHARS || sanitize::has_controls(n) => {
            return Err(PatchError::Invalid("a machine name is 1 to 64 printable characters".into()));
        }
        other => other.map(str::to_owned),
    };
    let mut conn = db.lock();
    let tx = conn.transaction().map_err(PatchError::from)?;
    let m = get(&tx, id).map_err(PatchError::Internal)?.filter(|m| m.deleted.is_none()).ok_or(PatchError::NotFound)?;
    if let Some(r) = role
        && ((r == Role::HubContainer) != (m.route == "hub-core"))
    {
        return Err(PatchError::Invalid("only the Hub's own core is the hub-container, and it stays one".into()));
    }
    if m.rev != base_rev {
        return Err(PatchError::RevMismatch(Box::new(m.view())));
    }
    let new_name = name.unwrap_or_else(|| m.display_name.clone());
    let new_role = role.map(role_str).unwrap_or(m.role.as_str()).to_owned();
    if new_name == m.display_name && new_role == m.role {
        return Ok(m.view());
    }
    tx.execute("UPDATE machines SET display_name = ?1, role = ?2, rev = rev + 1 WHERE id = ?3", params![new_name, new_role, id])?;
    db::audit(&tx, &Audit { event: "machine_updated", detail: id, actor: "owner", machine_id: Some(id), ip }).map_err(PatchError::Internal)?;
    let out = get(&tx, id).map_err(PatchError::Internal)?.ok_or(PatchError::NotFound)?;
    tx.commit()?;
    Ok(out.view())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn open(name: &str) -> (std::path::PathBuf, std::sync::Arc<Db>) {
        let dir = crate::db::tests::temp(name);
        let o = crate::db::open(&dir, None).unwrap();
        (dir, o.db)
    }

    const C1: &str = "0123456789abcdef0123456789abcdef";
    const C2: &str = "fedcba9876543210fedcba9876543210";
    const C3: &str = "00112233445566778899aabbccddeeff";

    fn facts(core: &str) -> HubCoreFacts {
        HubCoreFacts { core_id: core.into(), core_name: "hubhost".into(), core_version: "0.1.22".into(), hostname: "hubhost".into() }
    }

    fn line(alias: &str, core: &str, state: &str) -> SshLine {
        SshLine { alias: alias.into(), core_id: core.into(), host: format!("{alias}-host"), version: "0.1.22".into(), state: state.into(), why: None }
    }

    /// S7: a connector machine whose core answers with a new id is held until the owner rebinds
    /// it to exactly that id; its own core coming back ends the hold; review accepts a machine.
    #[test]
    fn a_held_connector_machine_is_rebound_only_to_the_core_it_waits_for() {
        let (dir, db) = open("mc-rebind");
        let m = "mc_00000000000000000000000001";
        let other = "mc_00000000000000000000000002";
        {
            let c = db.lock();
            c.execute("INSERT INTO machines (id, display_name, role, route, core_id, created, state, reviewed) VALUES (?1, 'A', 'desktop', 'connector', ?2, 1, 'online', 0)", params![m, C1]).unwrap();
            c.execute("INSERT INTO machine_cores (core_id, machine_id, first_seen, last_seen) VALUES (?1, ?2, 1, 1)", params![C1, m]).unwrap();
            c.execute("INSERT INTO machines (id, display_name, role, route, core_id, created, state, reviewed) VALUES (?1, 'B', 'desktop', 'connector', ?2, 1, 'offline', 1)", params![other, C3]).unwrap();
        }
        assert_eq!(holder_of_core(&db.lock(), C1).unwrap().as_deref(), Some(m));
        assert_eq!(holder_of_core(&db.lock(), C3).unwrap().as_deref(), Some(other));
        assert_eq!(holder_of_core(&db.lock(), C2).unwrap(), None);
        // Held for C2: identity_conflict with the note; a repeat changes nothing.
        let note = format!("core_id_changed:{C2}");
        assert!(hold_identity(&db.lock(), m, &note, 10).unwrap());
        assert!(!hold_identity(&db.lock(), m, &note, 11).unwrap());
        let row = get(&db.lock(), m).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.identity_note.as_deref()), ("identity_conflict", Some(note.as_str())));
        // Only the waited-for core id rebinds; another machine's core never does.
        assert!(matches!(rebind(&mut db.lock(), m, C3, "198.51.100.1", 20), Err(RebindError::NotHeld)));
        assert!(matches!(rebind(&mut db.lock(), m, "not-a-core", "198.51.100.1", 20), Err(RebindError::NotHeld)));
        assert!(matches!(rebind(&mut db.lock(), "mc_00000000000000000000000009", C2, "198.51.100.1", 20), Err(RebindError::NotFound)));
        let row = rebind(&mut db.lock(), m, C2, "198.51.100.1", 20).unwrap();
        assert_eq!((row.core_id.as_deref(), row.state.as_str(), row.identity_note), (Some(C2), "offline", None));
        let retired: Option<i64> = db.lock().query_row("SELECT retired FROM machine_cores WHERE core_id = ?1", params![C1], |r| r.get(0)).unwrap();
        assert!(retired.is_some(), "the old core id is retired");
        assert_eq!(holder_of_core(&db.lock(), C2).unwrap().as_deref(), Some(m));
        let audited: i64 = db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'machine_rebound' AND machine_id = ?1", params![m], |r| r.get(0)).unwrap();
        assert_eq!(audited, 1);
        // A hold left by a core that came back as itself ends.
        assert!(hold_identity(&db.lock(), m, "core_id_changed:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 30).unwrap());
        assert!(clear_identity_hold(&db.lock(), m, 31).unwrap());
        assert_eq!(get(&db.lock(), m).unwrap().unwrap().state, "offline");
        // Review: reviewed, audited; an unknown machine is None.
        assert!(!get(&db.lock(), m).unwrap().unwrap().reviewed);
        assert!(review(&db.lock(), m, "198.51.100.1", 40).unwrap().unwrap().reviewed);
        assert!(review(&db.lock(), "mc_00000000000000000000000009", "198.51.100.1", 40).unwrap().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S7 review: a revoked machine is never made rebindable (a hello after the revoke cannot
    /// turn `revoked` into `identity_conflict`), a rebind of a revoked machine or of a machine
    /// whose device is revoked is refused, and a `pending_review` row keeps its state.
    #[test]
    fn revoked_machines_are_never_held_or_rebound() {
        let (dir, db) = open("mc-revoked");
        let m = "mc_00000000000000000000000001";
        let dev = "dv_00000000000000000000000001";
        {
            let c = db.lock();
            c.execute(
                "INSERT INTO devices (id, kind, name, os, arch, app_version, connector_version, pubkey, pubkey_fpr, key_store, created, approved, approved_by_session, expires)
                 VALUES (?1, 'desktop', 'PC', 'linux', 'x86_64', '0.8.0', '0.8.0', x'00', 'fpr', 'file', 1, 1, 'sess', 99999999999999)",
                params![dev],
            )
            .unwrap();
            c.execute("INSERT INTO machines (id, display_name, role, route, owner_device, core_id, created, state, reviewed) VALUES (?1, 'A', 'desktop', 'connector', ?2, ?3, 1, 'revoked', 1)", params![m, dev, C1]).unwrap();
        }
        let note = format!("core_id_changed:{C2}");
        assert!(!hold_identity(&db.lock(), m, &note, 10).unwrap(), "a revoked row is not held");
        let row = get(&db.lock(), m).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.identity_note.as_deref()), ("revoked", None));
        assert!(is_revoked(&db.lock(), &row).unwrap());
        // Even with a note left over from before (the race this closes), the rebind is refused.
        db.lock().execute("UPDATE machines SET identity_note = ?1 WHERE id = ?2", params![note, m]).unwrap();
        assert!(matches!(rebind(&mut db.lock(), m, C2, "198.51.100.1", 20), Err(RebindError::Revoked)));
        // The row is not revoked but its device is: refused too, and is_revoked says so.
        db.lock().execute("UPDATE machines SET state = 'identity_conflict' WHERE id = ?1", params![m]).unwrap();
        db.lock().execute("UPDATE devices SET revoked = 5 WHERE id = ?1", params![dev]).unwrap();
        let row = get(&db.lock(), m).unwrap().unwrap();
        assert!(is_revoked(&db.lock(), &row).unwrap());
        assert!(matches!(rebind(&mut db.lock(), m, C2, "198.51.100.1", 20), Err(RebindError::Revoked)));
        assert_eq!(get(&db.lock(), m).unwrap().unwrap().core_id.as_deref(), Some(C1), "nothing changed");
        // A live device's machine is not revoked.
        db.lock().execute("UPDATE devices SET revoked = NULL WHERE id = ?1", params![dev]).unwrap();
        let row = get(&db.lock(), m).unwrap().unwrap();
        assert!(!is_revoked(&db.lock(), &row).unwrap());
        // pending_review keeps its state and records the note once.
        db.lock().execute("UPDATE machines SET state = 'pending_review', identity_note = NULL, reviewed = 0 WHERE id = ?1", params![m]).unwrap();
        assert!(hold_identity(&db.lock(), m, &note, 30).unwrap());
        assert!(!hold_identity(&db.lock(), m, &note, 31).unwrap(), "a repeat changes nothing");
        let row = get(&db.lock(), m).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.identity_note.as_deref()), ("pending_review", Some(note.as_str())));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_hub_container_row_is_keyed_by_core_id_and_follows_a_new_core_id() {
        let (dir, db) = open("mc-hub");
        let (id, changed) = ensure_hub_container(&mut db.lock(), &facts(C1), "My Hub", 1_000).unwrap().unwrap();
        assert!(changed && ids::is_id(IdKind::Machine, &id));
        let (again, changed) = ensure_hub_container(&mut db.lock(), &facts(C1), "My Hub", 2_000).unwrap().unwrap();
        assert_eq!((again.as_str(), changed), (id.as_str(), false), "nothing visible changed");
        let v = get(&db.lock(), &id).unwrap().unwrap().view();
        assert_eq!((v.role, v.route, v.state, v.core_id.as_deref(), v.display_name.as_str(), v.lease_enforced), (Role::HubContainer, Route::HubCore, MachineState::Online, Some(C1), "My Hub", true));
        // An image upgrade reset the container's core id: same machine, old id retired.
        let (moved, changed) = ensure_hub_container(&mut db.lock(), &facts(C2), "My Hub", 3_000).unwrap().unwrap();
        assert!(changed && moved == id);
        let retired: Option<i64> = db.lock().query_row("SELECT retired FROM machine_cores WHERE core_id = ?1", params![C1], |r| r.get(0)).unwrap();
        assert_eq!(retired, Some(3_000));
        assert_eq!(by_core(&db.lock(), C2).unwrap().unwrap().id, id);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hub_ssh_rows_are_keyed_by_core_id_never_by_alias() {
        let (dir, db) = open("mc-ssh");
        ensure_hub_container(&mut db.lock(), &facts(C1), "Hub", 1).unwrap();
        let SshUpsert::Row(nas, true) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 10).unwrap() else { panic!() };
        let v = get(&db.lock(), &nas).unwrap().unwrap().view();
        assert_eq!((v.route, v.role, v.state, v.lease_enforced, v.reviewed), (Route::HubSsh, Role::SshServer, MachineState::Online, false, true));
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 20).unwrap(), SshUpsert::Row(nas.clone(), false));
        // A rename of the alias on the Hub core keeps the machine (same core id).
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("storage", C2, "unreachable"), 30).unwrap(), SshUpsert::Row(nas.clone(), true));
        let row = get(&db.lock(), &nas).unwrap().unwrap();
        assert_eq!((row.hub_alias.as_deref(), row.state.as_str()), (Some("storage"), "unreachable"));
        // The alias answering with another core id is held, not re-bound.
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("storage", C3, "connected"), 40).unwrap(), SshUpsert::Held(nas.clone(), true));
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("storage", C3, "connected"), 41).unwrap(), SshUpsert::Held(nas.clone(), false), "and stays held");
        let row = get(&db.lock(), &nas).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.identity_note.as_deref(), row.core_id.as_deref()), ("identity_conflict", Some(format!("core_id_changed:{C3}").as_str()), Some(C2)));
        // The Hub core's own id seen as an SSH line (or a paired desktop's) is never taken over.
        assert!(matches!(upsert_hub_ssh(&mut db.lock(), &line("loop", C1, "connected"), 50).unwrap(), SshUpsert::OtherRoute(_)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_forgotten_core_comes_back_pending_review() {
        let (dir, db) = open("mc-forgot");
        let SshUpsert::Row(old, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 10).unwrap() else { panic!() };
        db.lock().execute("UPDATE machines SET deleted = 20 WHERE id = ?1", params![old]).unwrap();
        let SshUpsert::Held(new, true) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 30).unwrap() else { panic!() };
        assert_ne!(new, old);
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 31).unwrap(), SshUpsert::Held(new.clone(), false), "held until the owner accepts it");
        let row = get(&db.lock(), &new).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.reviewed), ("pending_review", false));
        assert_eq!(list(&db.lock()).unwrap().len(), 1, "the tombstone is not listed");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn patch_is_cas_on_rev_and_validates() {
        let (dir, db) = open("mc-patch");
        let (id, _) = ensure_hub_container(&mut db.lock(), &facts(C1), "Hub", 1).unwrap().unwrap();
        let rev = get(&db.lock(), &id).unwrap().unwrap().rev;
        let v = patch(&db, &id, Some("Home Hub"), None, rev, "127.0.0.1").unwrap();
        assert_eq!((v.display_name.as_str(), v.rev), ("Home Hub", rev + 1));
        assert!(matches!(patch(&db, &id, Some("x"), None, rev, ""), Err(PatchError::RevMismatch(m)) if m.rev == rev + 1));
        assert!(matches!(patch(&db, &id, Some("a\u{202E}b"), None, rev + 1, ""), Err(PatchError::Invalid(_))));
        assert!(matches!(patch(&db, &id, None, Some(Role::Desktop), rev + 1, ""), Err(PatchError::Invalid(_))));
        let SshUpsert::Row(nas, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 10).unwrap() else { panic!() };
        let r = get(&db.lock(), &nas).unwrap().unwrap().rev;
        assert!(matches!(patch(&db, &nas, None, Some(Role::HubContainer), r, ""), Err(PatchError::Invalid(_))));
        assert_eq!(patch(&db, &nas, None, Some(Role::NasHost), r, "").unwrap().role, Role::NasHost);
        assert!(matches!(patch(&db, "mc_0000000000000000000000000a", Some("x"), None, 1, ""), Err(PatchError::NotFound)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn machine_list_lines_need_an_alias_and_a_core_id() {
        let ok = json!({"name": "nas", "id": C2, "host": "nas\u{202E}box", "version": "0.1.22", "state": "connected", "target": "me@nas"});
        let l = SshLine::from_core(&ok).unwrap();
        assert_eq!((l.alias.as_str(), l.host.as_str()), ("nas", "nasbox"));
        assert!(SshLine::from_core(&json!({"name": "nas", "id": "", "state": "connecting"})).is_none(), "never connected: no id yet");
        assert!(SshLine::from_core(&json!({"name": "t3", "id": C2})).is_none(), "an id-shaped alias");
        assert_eq!(line_state("needs_login"), MachineState::NeedsLogin);
        assert_eq!(line_state("weird"), MachineState::Offline);
        assert!(lease_enforced(Route::Connector, Some("0.8.0")) && !lease_enforced(Route::Connector, Some("0.6.0")) && !lease_enforced(Route::HubSsh, None));
    }
}
