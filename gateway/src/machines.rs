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
            // TM-31 (S19): also what the desktop said in its connector's latest hello.
            lease_enforced: lease_enforced(self.route(), self.app_version.as_deref()) && !(self.route() == Route::Connector && desktop_lease_refused(&self.id)),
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

/// One connector link (its hello): the desktop takes part in the lease (`desktop_lease_support`)
/// and is 0.8.0 or newer. link.rs uses it for the link's streams, and [`MachineRow::view`] with
/// [`note_desktop_lease`] for the machine, so the Machines page never claims enforcement the
/// terminals do not have (TM-31).
pub fn connector_lease_enforced(desktop_lease_support: bool, app_version: &str) -> bool {
    desktop_lease_support && lease_enforced(Route::Connector, Some(app_version))
}

/// TM-31 (S19): connector machines whose latest hello said `desktop_lease_support: false`. The
/// registry has no column for it (schema 2), so the Hub keeps it in memory from each hello on.
/// Before a machine's first hello after a Hub start only the version rule applies; the machine
/// is offline then, so none of its terminals can be controlled through this Hub.
static NO_DESKTOP_LEASE: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Records what a connector's hello said about its desktop's lease support (link.rs).
pub fn note_desktop_lease(machine_id: &str, supported: bool) {
    let mut s = NO_DESKTOP_LEASE.lock().unwrap_or_else(|e| e.into_inner());
    if supported {
        s.remove(machine_id);
    } else {
        s.insert(machine_id.to_owned());
    }
}

fn desktop_lease_refused(machine_id: &str) -> bool {
    NO_DESKTOP_LEASE.lock().unwrap_or_else(|e| e.into_inner()).contains(machine_id)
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

/// The live `hub-ssh` row whose Hub core name is `alias`.
pub fn hub_ssh_by_alias(db: &Connection, alias: &str) -> Result<Option<MachineRow>> {
    Ok(db.query_row(&format!("SELECT {COLUMNS} FROM machines WHERE route = 'hub-ssh' AND hub_alias = ?1 AND deleted IS NULL"), params![alias], MachineRow::from_row).optional()?)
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
    /// How the Hub core reaches it (an ssh target; sightings only).
    pub target: String,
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
            target: sanitize::name(m.get("target").and_then(Value::as_str).unwrap_or("")),
            version: sanitize::display(m.get("version").and_then(Value::as_str).unwrap_or(""), limits::SHORT_TEXT_MAX_CHARS),
            state: m.get("state").and_then(Value::as_str).unwrap_or("").to_owned(),
            why: m.get("why").and_then(Value::as_str).map(|w| sanitize::display(w, limits::STATUS_MSG_MAX_CHARS)),
        })
    }
}

/// The core id herdr-core names when it refuses a line because another core answers behind the
/// alias (`a different core answers there ("<32 hex>")`, herdr-core 0.1.22).
pub fn changed_core(why: &str) -> Option<String> {
    let rest = &why[why.find("answers there (\"")? + "answers there (\"".len()..];
    let id = rest.get(..32)?;
    (ids::is_core_id(id) && rest[32..].starts_with("\")")).then(|| id.to_owned())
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
    upsert_line(db, line, now, false)
}

/// [`upsert_hub_ssh`]; `held`: a row this line creates waits for the owner's review
/// (`pending_review`, never bound until then) whatever its core (S13 review: an alias the Hub
/// added and could not remove again).
pub fn upsert_line(db: &mut Connection, line: &SshLine, now: u64, held: bool) -> Result<SshUpsert> {
    let tx = db.transaction()?;
    let state = line_state(&line.state);
    let out = match bound(&tx, &line.core_id)? {
        Some((m, _)) if m.deleted.is_none() && m.route != "hub-ssh" => SshUpsert::OtherRoute(m.id),
        Some((m, false)) if m.deleted.is_none() => {
            let id = m.id.clone();
            // S13: herdr-core 0.1.22 refuses a line whose core changed itself: machine.list keeps
            // the old id, `unreachable`, why `a different core answers there ("<id>")`. That is
            // the same hold as an alias answering with another id (identity_conflict until the
            // owner rebinds, which re-adds the alias on the Hub core).
            match line.why.as_deref().and_then(changed_core).filter(|c| *c != line.core_id) {
                Some(new_core) => {
                    let note = format!("core_id_changed:{new_core}");
                    let changed = m.state != "identity_conflict" || m.identity_note.as_deref() != Some(note.as_str());
                    if changed && !matches!(m.state.as_str(), "pending_review" | "revoked") {
                        tx.execute(
                            "UPDATE machines SET state = 'identity_conflict', state_since = ?1, why = ?2, identity_note = ?3, rev = rev + 1 WHERE id = ?4",
                            params![now as i64, line.why, note, m.id],
                        )?;
                        db::audit(&tx, &Audit { event: "machine_identity_conflict", detail: &m.id, actor: "system", machine_id: Some(&m.id), ip: "" })?;
                    } else if changed {
                        tx.execute("UPDATE machines SET identity_note = ?1, rev = rev + 1 WHERE id = ?2", params![note, m.id])?;
                    }
                    SshUpsert::Row(id, changed)
                }
                None => {
                    // Its own core answers again (no other core named): a hold left by another
                    // core ends.
                    if m.state == "identity_conflict" && state == MachineState::Online {
                        tx.execute("UPDATE machines SET state = 'offline', identity_note = NULL, why = NULL, rev = rev + 1 WHERE id = ?1", params![m.id])?;
                    }
                    let m = get(&tx, &id)?.unwrap_or(m);
                    let changed = update_ssh_row(&tx, &m, line, state, now)?;
                    SshUpsert::Row(id, changed)
                }
            }
        }
        bound_row => {
            // Not bound to a live row (new, retired or forgotten). An alias row with another core
            // id means the alias now answers with a different core: never re-bound silently.
            // S13 review: a core bound retired to a live machine is that machine's history (a
            // merge folded it in, a rebind left it behind): it is never taken from there without
            // the owner's review (a new row of it waits in `pending_review`, the binding stays).
            let history_of = match &bound_row {
                Some((b, true)) if b.deleted.is_none() => Some(b.id.clone()),
                _ => None,
            };
            let alias_row = hub_ssh_by_alias(&tx, &line.alias)?;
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
                    // The same alias and core id, its binding retired: bound again when that is
                    // this row's own history, or once the owner accepted the row (a core of another
                    // machine's history then moves to it: the review preview listed that machine
                    // as a duplicate with the same core id). Until then it stays held.
                    let id = m.id.clone();
                    let changed = update_ssh_row(&tx, &m, line, state, now)?;
                    if history_of.as_deref().is_none_or(|h| h == m.id) || m.reviewed {
                        bind_core(&tx, &line.core_id, &id, now)?;
                        SshUpsert::Row(id, true)
                    } else {
                        SshUpsert::Row(id, changed)
                    }
                }
                None => {
                    let forgotten = matches!(&bound_row, Some((m, _)) if m.deleted.is_some());
                    let why = if forgotten {
                        Some(" pending_review".to_owned())
                    } else if let Some(h) = &history_of {
                        Some(format!(" pending_review (a core in the history of {h})"))
                    } else if held {
                        Some(" pending_review (an alias the Hub could not remove)".to_owned())
                    } else {
                        None
                    };
                    let id = ids::new_id(IdKind::Machine);
                    let (st, reviewed) = if why.is_some() { ("pending_review", 0) } else { (state_str(state), 1) };
                    tx.execute(
                        "INSERT INTO machines (id, display_name, role, route, hub_alias, core_id, core_name, core_version, hostname, state, state_since, why, reviewed, created, last_seen, rev)
                         VALUES (?1, ?2, 'ssh-server', 'hub-ssh', ?2, ?3, ?4, ?5, ?4, ?6, ?7, ?8, ?9, ?7, ?10, 1)",
                        params![id, line.alias, line.core_id, line.host, line.version, st, now as i64, line.why, reviewed, (state == MachineState::Online).then_some(now as i64)],
                    )?;
                    // Another machine's history keeps its binding until the owner accepts this row.
                    if history_of.is_none() {
                        bind_core(&tx, &line.core_id, &id, now)?;
                    }
                    db::audit(&tx, &Audit { event: "machine_added", detail: &format!("{id} hub-ssh{}", why.unwrap_or_default()), actor: "system", machine_id: Some(&id), ip: "" })?;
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

/// At Hub start no connector link exists yet, so no connector machine is online. A row the
/// database still lists as `online` was left by the previous process, which ended without its
/// links' disconnect step (a crash, a kill, or a shutdown: axum does not wait for upgraded
/// sockets). Without this the Machines API and the first sync snapshot after a restart claimed
/// "online" for a desktop whose link had not come back (S19-PERF-1: about 0.4 s after the
/// restart, while the links returned seconds later depending on the connector's backoff; see
/// docs/evidence/m08/s19/performance/fixes.json), and for one that never comes back, for good.
/// Its link's hello sets it online again (link.rs). Held, pending and revoked rows keep their
/// state. Returns how many machines changed.
pub fn connectors_offline_at_start(db: &Connection, now: u64) -> Result<usize> {
    Ok(db.execute(
        "UPDATE machines SET state = 'offline', why = 'the Hub restarted', state_since = ?1, rev = rev + 1
         WHERE route = 'connector' AND deleted IS NULL AND state = 'online'",
        params![now as i64],
    )?)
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
    /// Forgotten (tombstone): `410 gone` (S13 review).
    Gone,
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

/// Whether [`rebind`] may run, read only (S13 review: a Hub-SSH rebind changes the Hub core first,
/// so every refusal is answered before that): the row exists (`NotFound`) and is not forgotten
/// (`Gone`), the core id is one (`NotHeld`), the row or its device is not revoked, it waits for
/// exactly this core id (`NotHeld`) and no other live machine holds that core id, current or in its
/// history (`Conflict`).
pub fn rebind_check(db: &Connection, id: &str, core_id: &str) -> Result<MachineRow, RebindError> {
    let m = match get(db, id)? {
        None => return Err(RebindError::NotFound),
        Some(m) if m.deleted.is_some() => return Err(RebindError::Gone),
        Some(m) => m,
    };
    if !ids::is_core_id(core_id) {
        return Err(RebindError::NotHeld);
    }
    if is_revoked(db, &m)? {
        return Err(RebindError::Revoked);
    }
    if m.identity_note.as_deref() != Some(&format!("core_id_changed:{core_id}")) {
        return Err(RebindError::NotHeld);
    }
    if let Some(other) = holder_of_core(db, core_id)?.filter(|o| *o != m.id) {
        return Err(RebindError::Conflict(other));
    }
    Ok(m)
}

/// `POST /api/v2/machines/{id}/rebind {core_id}` (step-up): the owner confirms that the held
/// machine's new core is the same machine. The old core id is retired in `machine_cores`, the new
/// one bound; the machine leaves `identity_conflict`. Audited `machine_rebound`.
pub fn rebind(db: &mut Connection, id: &str, core_id: &str, ip: &str, now: u64) -> Result<MachineRow, RebindError> {
    let tx = db.transaction()?;
    let m = rebind_check(&tx, id, core_id)?;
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

// ---- S13: forget (tombstones), a forgotten desktop coming back, merge, pruning ------------------

/// Why forget or merge was refused.
#[derive(Debug)]
pub enum RegistryError {
    NotFound,
    /// Forgotten already (tombstone).
    Gone,
    RevMismatch(Box<Machine>),
    /// A rule refuses it: the REST code (409 unless `invalid`/`not_allowed`, 422) and message.
    Refused(&'static str, String),
    Internal(anyhow::Error),
}

impl From<rusqlite::Error> for RegistryError {
    fn from(e: rusqlite::Error) -> Self {
        RegistryError::Internal(e.into())
    }
}

impl From<anyhow::Error> for RegistryError {
    fn from(e: anyhow::Error) -> Self {
        RegistryError::Internal(e)
    }
}

fn live_row(db: &Connection, id: &str) -> Result<MachineRow, RegistryError> {
    match get(db, id)? {
        None => Err(RegistryError::NotFound),
        Some(m) if m.deleted.is_some() => Err(RegistryError::Gone),
        Some(m) => Ok(m),
    }
}

/// Whether a connector machine's device is still paired (not revoked): it brings the machine back
/// as `pending_review` when it connects (MACHINE-REGISTRY "Duplicates, merge, forget").
pub fn device_paired(db: &Connection, m: &MachineRow) -> Result<bool> {
    let Some(dev) = &m.owner_device else { return Ok(false) };
    let revoked: Option<Option<i64>> = db.query_row("SELECT revoked FROM devices WHERE id = ?1", params![dev], |r| r.get(0)).optional()?;
    Ok(matches!(revoked, Some(None)))
}

/// `DELETE /api/v2/machines/{id}?confirm=forget` (step-up): the row gets a tombstone (`deleted`,
/// kept [`limits::TOMBSTONE_MS`]); its workspace cache and the sightings its core reported go,
/// sightings linked to it are new again; its core history stays, so that core coming back (a
/// Hub-SSH line, or its paired desktop connecting) returns as `pending_review`, never as this row
/// silently. Nothing on the machine changes. The Hub's own core is never forgotten. Returns the
/// row as it was. Audited `machine_forgotten`.
pub fn forget(db: &mut Connection, id: &str, ip: &str, now: u64) -> Result<MachineRow, RegistryError> {
    let tx = db.transaction()?;
    let m = live_row(&tx, id)?;
    if m.route == "hub-core" {
        return Err(RegistryError::Refused("not_allowed", "The Hub's own core is never forgotten".into()));
    }
    tx.execute(
        "UPDATE machines SET deleted = ?1, state = 'offline', state_since = ?1, why = NULL, identity_note = NULL, rev = rev + 1 WHERE id = ?2",
        params![now as i64, id],
    )?;
    tx.execute("DELETE FROM workspace_cache WHERE machine_id = ?1", params![id])?;
    tx.execute("DELETE FROM machine_sightings WHERE seen_by = ?1", params![id])?;
    tx.execute("UPDATE machine_sightings SET linked_machine = NULL, status = 'new' WHERE linked_machine = ?1", params![id])?;
    let detail = format!("{} {}", m.route, m.hub_alias.as_deref().unwrap_or(""));
    db::audit(&tx, &Audit { event: "machine_forgotten", detail: detail.trim(), actor: "owner", machine_id: Some(id), ip })?;
    tx.commit()?;
    Ok(m)
}

/// A paired device whose machine was forgotten connects again: its newest tombstoned machine comes
/// back as `pending_review` with the same id (the connector's device.json names it), not reviewed,
/// its core kept unless another live machine holds it now (then the hello decides: another
/// machine's core is 4409). None: the device has no forgotten machine. Audited `machine_added`.
pub fn revive_for_device(db: &mut Connection, device_id: &str, now: u64) -> Result<Option<String>> {
    let tx = db.transaction()?;
    if tx.query_row("SELECT id FROM machines WHERE owner_device = ?1 AND deleted IS NULL", params![device_id], |r| r.get::<_, String>(0)).optional()?.is_some() {
        return Ok(None);
    }
    let row: Option<(String, Option<String>)> =
        tx.query_row("SELECT id, core_id FROM machines WHERE owner_device = ?1 AND deleted IS NOT NULL ORDER BY deleted DESC LIMIT 1", params![device_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((id, core)) = row else { return Ok(None) };
    let taken = match &core {
        Some(c) => holder_of_core(&tx, c)?.is_some_and(|o| o != id),
        None => false,
    };
    tx.execute(
        "UPDATE machines SET deleted = NULL, reviewed = 0, state = 'pending_review', state_since = ?1, why = 'it connected again after it was forgotten', identity_note = NULL,
                core_id = CASE WHEN ?2 THEN NULL ELSE core_id END, rev = rev + 1 WHERE id = ?3",
        params![now as i64, taken, id],
    )?;
    if let (Some(c), false) = (&core, taken) {
        bind_core(&tx, c, &id, now)?;
    }
    db::audit(&tx, &Audit { event: "machine_added", detail: &format!("{id} connector pending_review (forgotten, connected again)"), actor: &format!("device:{device_id}"), machine_id: Some(&id), ip: "" })?;
    tx.commit()?;
    Ok(Some(id))
}

/// What a merge of `source` into `into` does (and whether it may).
#[derive(Clone, Debug)]
pub struct MergePlan {
    pub source: MachineRow,
    pub into: MachineRow,
    /// Why it is refused: (REST code, message).
    pub refused: Option<(&'static str, String)>,
    pub cores: Vec<String>,
    pub alias: Option<String>,
    pub sightings_dropped: u32,
    pub sightings_relinked: u32,
}

/// The merge rule: `source` is a stale record of the machine `into` (a server re-added under
/// another alias after its core was reset, an old desktop record whose device was revoked). The
/// live record keeps its id, name, role, route and current core; the stale one is forgotten and its
/// core history moves to `into` (retired there, so that core is never claimed by another machine
/// without the owner: a desktop reporting it gets 4409, a Hub-SSH line with it comes in as a new
/// `pending_review` row and takes the core only once the owner accepts it, an import or add of it
/// is `already_known`). Refused: a machine into itself; the Hub's own core as the stale record; a
/// stale record that is routed now (a Hub-SSH line online or connecting, a live connector link);
/// a connector record whose device is still paired (it would come back for review: revoke the
/// device first). `live_link`: the source has a live connector link.
pub fn merge_plan(db: &Connection, id: &str, into: &str, live_link: bool) -> Result<MergePlan, RegistryError> {
    let source = live_row(db, id)?;
    let target = live_row(db, into)?;
    let refused = if source.id == target.id {
        Some(("invalid", "A machine cannot be merged into itself".to_owned()))
    } else if source.route == "hub-core" {
        Some(("not_allowed", "The Hub's own core is never merged into another machine".to_owned()))
    } else if live_link || (source.route == "hub-ssh" && matches!(source.state.as_str(), "online" | "connecting")) {
        Some(("source_online", "This record is reachable now: merge the stale record into the live one instead".to_owned()))
    } else if source.route == "connector" && device_paired(db, &source)? {
        Some(("device_active", "Its desktop is still paired and would bring this record back for review: revoke its device first".to_owned()))
    } else {
        None
    };
    let mut cores: Vec<String> = {
        let mut q = db.prepare("SELECT core_id FROM machine_cores WHERE machine_id = ?1 ORDER BY first_seen")?;
        q.query_map(params![source.id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    if let Some(c) = source.core_id.clone().filter(|c| !cores.contains(c)) {
        cores.push(c);
    }
    let count = |sql: &str| -> Result<u32> { Ok(db.query_row(sql, params![source.id], |r| r.get::<_, i64>(0))?.max(0) as u32) };
    let sightings_dropped = count("SELECT COUNT(*) FROM machine_sightings WHERE seen_by = ?1")?;
    let sightings_relinked = count("SELECT COUNT(*) FROM machine_sightings WHERE linked_machine = ?1")?;
    let alias = if source.route == "hub-ssh" { source.hub_alias.clone() } else { None };
    Ok(MergePlan { source, into: target, refused, cores, alias, sightings_dropped, sightings_relinked })
}

/// `POST /api/v2/machines/{id}/merge {into, base_rev}` (step-up): applies [`merge_plan`] in one
/// transaction (CAS on the stale record's `rev`). Audited `machine_merged`. Returns the plan and
/// the live record after the merge.
pub fn merge(db: &mut Connection, id: &str, into: &str, base_rev: u64, live_link: bool, ip: &str, now: u64) -> Result<(MergePlan, MachineRow), RegistryError> {
    let tx = db.transaction()?;
    let plan = merge_plan(&tx, id, into, live_link)?;
    if let Some((code, msg)) = &plan.refused {
        return Err(RegistryError::Refused(code, msg.clone()));
    }
    if plan.source.rev != base_rev {
        return Err(RegistryError::RevMismatch(Box::new(plan.source.view())));
    }
    let (src, dst) = (plan.source.id.as_str(), plan.into.id.as_str());
    tx.execute("UPDATE machines SET deleted = ?1, state = 'offline', state_since = ?1, why = NULL, identity_note = NULL, rev = rev + 1 WHERE id = ?2", params![now as i64, src])?;
    for c in &plan.cores {
        tx.execute(
            "INSERT INTO machine_cores (core_id, machine_id, first_seen, last_seen, retired) VALUES (?1, ?2, ?3, ?3, ?3)
             ON CONFLICT(core_id) DO UPDATE SET machine_id = excluded.machine_id, retired = COALESCE(machine_cores.retired, excluded.retired)",
            params![c, dst, now as i64],
        )?;
    }
    tx.execute("DELETE FROM workspace_cache WHERE machine_id = ?1", params![src])?;
    tx.execute("DELETE FROM machine_sightings WHERE seen_by = ?1", params![src])?;
    tx.execute("UPDATE machine_sightings SET linked_machine = ?1 WHERE linked_machine = ?2", params![dst, src])?;
    tx.execute("UPDATE machines SET rev = rev + 1 WHERE id = ?1", params![dst])?;
    db::audit(&tx, &Audit { event: "machine_merged", detail: &format!("{src} into {dst}"), actor: "owner", machine_id: Some(dst), ip })?;
    let after = get(&tx, dst)?.ok_or(RegistryError::NotFound)?;
    tx.commit()?;
    Ok((plan, after))
}

/// Tombstones older than [`limits::TOMBSTONE_MS`] go for good, with their core history, cache and
/// sightings. A connector record whose device is still paired is kept (its device.json names it;
/// it comes back as `pending_review` when that device connects). Returns how many went.
pub fn prune_tombstones(db: &mut Connection, now: u64) -> Result<usize> {
    let cut = now.saturating_sub(limits::TOMBSTONE_MS) as i64;
    let tx = db.transaction()?;
    let ids: Vec<String> = {
        let mut q = tx.prepare(
            "SELECT id FROM machines m WHERE deleted IS NOT NULL AND deleted < ?1
               AND (owner_device IS NULL OR NOT EXISTS (SELECT 1 FROM devices d WHERE d.id = m.owner_device AND d.revoked IS NULL))",
        )?;
        q.query_map(params![cut], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for id in &ids {
        tx.execute("DELETE FROM machine_cores WHERE machine_id = ?1", params![id])?;
        tx.execute("DELETE FROM machine_sightings WHERE seen_by = ?1", params![id])?;
        tx.execute("UPDATE machine_sightings SET linked_machine = NULL, status = 'new' WHERE linked_machine = ?1", params![id])?;
        tx.execute("DELETE FROM workspace_cache WHERE machine_id = ?1", params![id])?;
        tx.execute("DELETE FROM machines WHERE id = ?1", params![id])?;
    }
    tx.commit()?;
    Ok(ids.len())
}

/// Why a PATCH was refused.
#[derive(Debug)]
pub enum PatchError {
    NotFound,
    Gone,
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
    let m = get(&tx, id).map_err(PatchError::Internal)?.ok_or(PatchError::NotFound)?;
    if m.deleted.is_some() {
        return Err(PatchError::Gone);
    }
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

/// Test helpers shared with import.rs and the route tests.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;

    pub fn open(name: &str) -> (std::path::PathBuf, std::sync::Arc<Db>) {
        let dir = crate::db::tests::temp(name);
        let o = crate::db::open(&dir, None).unwrap();
        (dir, o.db)
    }

    /// A reviewed machine row (`mc_…` from `tag`), its core bound in `machine_cores`.
    pub fn insert_machine(db: &Connection, tag: &str, role: &str, route: &str, core: Option<&str>, hostname: Option<&str>, alias: Option<&str>) -> String {
        let mut r = [0u8; 16];
        r.copy_from_slice(&rea_protocol::ids::sha256(tag.as_bytes())[..16]);
        let id = ids::encode_id(IdKind::Machine, r);
        db.execute(
            "INSERT INTO machines (id, display_name, role, route, hub_alias, core_id, hostname, created, state, reviewed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 'offline', 1)",
            params![id, tag, role, route, alias, core, hostname],
        )
        .unwrap();
        if let Some(c) = core {
            bind_core(db, c, &id, 1).unwrap();
        }
        id
    }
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
        SshLine { alias: alias.into(), core_id: core.into(), host: format!("{alias}-host"), target: format!("rea@{alias}"), version: "0.1.22".into(), state: state.into(), why: None }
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

    /// S19 (performance run): at Hub start a connector machine the database lists as online is
    /// offline until its link connects again ("the Hub restarted"); a held connector row, a
    /// forgotten one and a machine on another route keep their state; a second start changes
    /// nothing; the link's hello makes it online again.
    #[test]
    fn connector_machines_are_offline_after_a_hub_start_until_their_link_connects() {
        let (dir, db) = open("mc-start");
        let set = |id: &str, state: &str| {
            db.lock().execute("UPDATE machines SET state = ?1 WHERE id = ?2", params![state, id]).unwrap();
        };
        let desk = tests_support::insert_machine(&db.lock(), "s19-start-desk", "desktop", "connector", Some(C1), Some("desk"), None);
        let held = tests_support::insert_machine(&db.lock(), "s19-start-held", "desktop", "connector", Some(C2), Some("held"), None);
        let gone = tests_support::insert_machine(&db.lock(), "s19-start-gone", "desktop", "connector", Some(C3), Some("gone"), None);
        let ssh = tests_support::insert_machine(&db.lock(), "s19-start-ssh", "ssh-server", "hub-ssh", None, Some("ssh"), Some("fx"));
        set(&desk, "online");
        set(&held, "identity_conflict");
        set(&gone, "online");
        set(&ssh, "online");
        db.lock().execute("UPDATE machines SET deleted = 5 WHERE id = ?1", params![gone]).unwrap();
        assert_eq!(connectors_offline_at_start(&db.lock(), 100).unwrap(), 1);
        let row = get(&db.lock(), &desk).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.why.as_deref(), row.state_since), ("offline", Some("the Hub restarted"), Some(100)));
        assert_eq!(get(&db.lock(), &held).unwrap().unwrap().state, "identity_conflict");
        assert_eq!(get(&db.lock(), &gone).unwrap().unwrap().state, "online", "a forgotten row is left alone");
        assert_eq!(get(&db.lock(), &ssh).unwrap().unwrap().state, "online", "Hub-SSH machines follow the Hub core (corewatch)");
        assert_eq!(connectors_offline_at_start(&db.lock(), 200).unwrap(), 0);
        assert!(set_state(&db.lock(), &desk, MachineState::Online, None, 300).unwrap(), "the link's hello sets it online again");
        assert_eq!(get(&db.lock(), &desk).unwrap().unwrap().state, "online");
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

    /// S13: the real core keeps a changed alias's old id and says which core answers now; the row
    /// is held (identity_conflict with that core in its note) and never bound, until its own core
    /// answers again or the owner rebinds.
    #[test]
    fn a_core_the_hub_core_refuses_holds_the_row() {
        let (dir, db) = open("mc-ssh-changed");
        let SshUpsert::Row(nas, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 10).unwrap() else { panic!() };
        let refused = SshLine { why: Some(format!("a different core answers there (\"{C3}\")")), ..line("nas", C2, "unreachable") };
        assert_eq!(changed_core(refused.why.as_deref().unwrap()).as_deref(), Some(C3));
        assert_eq!(changed_core("cannot reach ssh://x: Host key verification failed."), None);
        assert_eq!(changed_core("a different core answers there (\"zz\")"), None);
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &refused, 20).unwrap(), SshUpsert::Held(nas.clone(), true));
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &refused, 21).unwrap(), SshUpsert::Held(nas.clone(), false), "stays held");
        let row = get(&db.lock(), &nas).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.identity_note.as_deref(), row.core_id.as_deref()), ("identity_conflict", Some(format!("core_id_changed:{C3}").as_str()), Some(C2)));
        // Its own core answers again: the hold ends.
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 30).unwrap(), SshUpsert::Row(nas.clone(), true));
        let row = get(&db.lock(), &nas).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.identity_note), ("online", None));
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

    fn device(db: &Connection, id: &str) {
        db.execute(
            "INSERT INTO devices (id, kind, name, os, arch, app_version, connector_version, pubkey, pubkey_fpr, key_store, created, approved, approved_by_session, expires)
             VALUES (?1, 'desktop', 'PC', 'linux', 'x86_64', '0.8.0', '0.8.0', ?2, 'fpr', 'file', 1, 1, 'sess', 99999999999999)",
            params![id, id.as_bytes()],
        )
        .unwrap();
    }

    /// S13: forget tombstones the row (not listed, 410 for writes) and keeps its core history, so
    /// a paired desktop connecting again brings it back as `pending_review` with the same id; a
    /// Hub-SSH line of a forgotten core comes back as a new `pending_review` row. The Hub's own
    /// core is never forgotten; sightings it reported go, sightings linked to it are new again.
    #[test]
    fn forgotten_machines_come_back_only_for_review() {
        let (dir, db) = open("mc-forget");
        let (hub, _) = ensure_hub_container(&mut db.lock(), &facts(C1), "Hub", 1).unwrap().unwrap();
        let dev = "dv_00000000000000000000000001";
        device(&db.lock(), dev);
        let desk = tests_support::insert_machine(&db.lock(), "desk", "desktop", "connector", Some(C2), Some("laptop"), None);
        db.lock().execute("UPDATE machines SET owner_device = ?1 WHERE id = ?2", params![dev, desk]).unwrap();
        db.lock().execute("INSERT INTO workspace_cache (machine_id, core_id, version, value, sha256, fetched) VALUES (?1, ?2, 1, '{}', 'x', 1)", params![desk, C2]).unwrap();
        db.lock().execute("INSERT INTO machine_sightings (id, seen_by, alias, last_seen) VALUES ('sg_a', ?1, 'nas', 1)", params![desk]).unwrap();
        db.lock().execute("INSERT INTO machine_sightings (id, seen_by, alias, last_seen, status, linked_machine) VALUES ('sg_b', ?1, 'pc', 1, 'linked', ?2)", params![hub, desk]).unwrap();
        assert!(matches!(forget(&mut db.lock(), &hub, "", 5), Err(RegistryError::Refused("not_allowed", _))));
        let before = forget(&mut db.lock(), &desk, "198.51.100.1", 10).unwrap();
        assert_eq!(before.route, "connector");
        assert!(matches!(forget(&mut db.lock(), &desk, "", 11), Err(RegistryError::Gone)), "forgotten once");
        assert!(list(&db.lock()).unwrap().iter().all(|m| m.id != desk));
        assert!(matches!(patch(&db, &desk, Some("x"), None, 1, ""), Err(PatchError::Gone)));
        let n = |sql: &str| -> i64 { db.lock().query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(n("SELECT COUNT(*) FROM workspace_cache"), 0, "no copy of a forgotten layout");
        assert_eq!(n("SELECT COUNT(*) FROM machine_sightings WHERE id = 'sg_a'"), 0, "its sightings go");
        assert_eq!(n("SELECT COUNT(*) FROM machine_sightings WHERE id = 'sg_b' AND status = 'new' AND linked_machine IS NULL"), 1, "linked to it: new again");
        assert_eq!(n("SELECT COUNT(*) FROM audit WHERE event = 'machine_forgotten'"), 1);
        assert_eq!(holder_of_core(&db.lock(), C2).unwrap(), None, "a tombstone holds no core");
        // The paired device connects again: the same id, pending review, not reviewed.
        assert_eq!(revive_for_device(&mut db.lock(), dev, 20).unwrap().as_deref(), Some(desk.as_str()));
        let back = get(&db.lock(), &desk).unwrap().unwrap();
        assert_eq!((back.deleted, back.state.as_str(), back.reviewed, back.core_id.as_deref()), (None, "pending_review", false, Some(C2)));
        assert_eq!(revive_for_device(&mut db.lock(), dev, 21).unwrap(), None, "it has a live machine now");
        // Forgotten again; meanwhile another machine took its core: it comes back without one
        // (its hello is then 4409, the core being another machine's).
        forget(&mut db.lock(), &desk, "", 30).unwrap();
        let other = tests_support::insert_machine(&db.lock(), "other", "desktop", "connector", Some(C2), None, None);
        assert_eq!(revive_for_device(&mut db.lock(), dev, 40).unwrap().as_deref(), Some(desk.as_str()));
        assert_eq!(get(&db.lock(), &desk).unwrap().unwrap().core_id, None);
        assert_eq!(holder_of_core(&db.lock(), C2).unwrap().as_deref(), Some(other.as_str()));
        // A Hub-SSH machine forgotten: its line comes back as a new row held for review.
        let SshUpsert::Row(nas, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C3, "connected"), 50).unwrap() else { panic!() };
        forget(&mut db.lock(), &nas, "", 60).unwrap();
        let SshUpsert::Held(again, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C3, "connected"), 70).unwrap() else { panic!() };
        assert_ne!(again, nas);
        assert_eq!(get(&db.lock(), &again).unwrap().unwrap().state, "pending_review");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13: a stale record is merged into the live machine (CAS on the stale record's rev): it is
    /// forgotten and its core history moves to the live one (retired), so its old core can never
    /// be claimed by another machine. Refused: into itself, the Hub's core as the stale record, a
    /// record that is routed now, a connector record whose device is still paired.
    #[test]
    fn a_stale_record_merges_into_the_live_one_only() {
        let (dir, db) = open("mc-merge");
        let (hub, _) = ensure_hub_container(&mut db.lock(), &facts(C1), "Hub", 1).unwrap().unwrap();
        let SshUpsert::Row(old, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "unreachable"), 10).unwrap() else { panic!() };
        let SshUpsert::Row(new, _) = upsert_hub_ssh(&mut db.lock(), &line("nas2", C3, "connected"), 20).unwrap() else { panic!() };
        db.lock().execute("INSERT INTO machine_sightings (id, seen_by, alias, last_seen) VALUES ('sg_a', ?1, 'x', 1)", params![old]).unwrap();
        db.lock().execute("INSERT INTO machine_sightings (id, seen_by, alias, last_seen, status, linked_machine) VALUES ('sg_b', ?1, 'y', 1, 'linked', ?2)", params![hub, old]).unwrap();
        let refused = |id: &str, into: &str, live: bool| merge_plan(&db.lock(), id, into, live).unwrap().refused.map(|r| r.0);
        assert_eq!(refused(&old, &old, false), Some("invalid"));
        assert_eq!(refused(&hub, &new, false), Some("not_allowed"));
        assert_eq!(refused(&new, &old, false), Some("source_online"), "the live one is not the stale record");
        assert_eq!(refused(&old, &new, true), Some("source_online"), "a live connector link");
        let plan = merge_plan(&db.lock(), &old, &new, false).unwrap();
        assert_eq!((plan.refused, plan.alias.as_deref(), plan.cores.clone(), plan.sightings_dropped, plan.sightings_relinked), (None, Some("nas"), vec![C2.to_owned()], 1, 1));
        let rev = get(&db.lock(), &old).unwrap().unwrap().rev;
        assert!(matches!(merge(&mut db.lock(), &old, &new, rev + 7, false, "", 30), Err(RegistryError::RevMismatch(_))));
        let (_, after) = merge(&mut db.lock(), &old, &new, rev, false, "198.51.100.1", 30).unwrap();
        assert_eq!((after.id.as_str(), after.core_id.as_deref(), after.hub_alias.as_deref()), (new.as_str(), Some(C3), Some("nas2")), "the live record keeps its route and core");
        assert!(get(&db.lock(), &old).unwrap().unwrap().deleted.is_some());
        let (owner, retired): (String, Option<i64>) = db.lock().query_row("SELECT machine_id, retired FROM machine_cores WHERE core_id = ?1", params![C2], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((owner.as_str(), retired.is_some()), (new.as_str(), true));
        assert_eq!(holder_of_core(&db.lock(), C2).unwrap().as_deref(), Some(new.as_str()), "the old core belongs to the live machine now");
        let linked: String = db.lock().query_row("SELECT linked_machine FROM machine_sightings WHERE id = 'sg_b'", [], |r| r.get(0)).unwrap();
        assert_eq!(linked, new);
        assert_eq!(db.lock().query_row("SELECT COUNT(*) FROM machine_sightings WHERE id = 'sg_a'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(matches!(merge_plan(&db.lock(), &old, &new, false), Err(RegistryError::Gone)));
        // A connector record whose device is still paired would come back: refused until revoked.
        let dev = "dv_00000000000000000000000002";
        device(&db.lock(), dev);
        let desk = tests_support::insert_machine(&db.lock(), "desk", "desktop", "connector", Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), None, None);
        db.lock().execute("UPDATE machines SET owner_device = ?1 WHERE id = ?2", params![dev, desk]).unwrap();
        assert_eq!(refused(&desk, &new, false), Some("device_active"));
        db.lock().execute("UPDATE devices SET revoked = 5 WHERE id = ?1", params![dev]).unwrap();
        assert_eq!(refused(&desk, &new, false), None);
        let audited: i64 = db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'machine_merged'", [], |r| r.get(0)).unwrap();
        assert_eq!(audited, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 review (finding 6): a core a merge folded into a live Hub-SSH machine's history is not
    /// taken by a Hub-SSH line under another alias: the line makes a new row in `pending_review`
    /// (held, never bound) and the core stays in `into`'s history; only once the owner accepts the
    /// row does the core move to it. The same holds for an alias the Hub could not remove again
    /// (`upsert_line(.., held)`), whatever its core.
    #[test]
    fn a_core_in_another_machines_history_comes_back_only_for_review() {
        let (dir, db) = open("mc-history");
        let SshUpsert::Row(old, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "unreachable"), 10).unwrap() else { panic!() };
        let SshUpsert::Row(into, _) = upsert_hub_ssh(&mut db.lock(), &line("nas2", C3, "connected"), 20).unwrap() else { panic!() };
        let rev = get(&db.lock(), &old).unwrap().unwrap().rev;
        merge(&mut db.lock(), &old, &into, rev, false, "", 30).unwrap();
        let binding = |c: &str| -> (String, Option<i64>) { db.lock().query_row("SELECT machine_id, retired FROM machine_cores WHERE core_id = ?1", params![c], |r| Ok((r.get(0)?, r.get(1)?))).unwrap() };
        assert_eq!(binding(C2).0, into);
        // The old core answers again behind a new alias (re-added outside the import, say).
        let SshUpsert::Held(back, true) = upsert_hub_ssh(&mut db.lock(), &line("nas-old", C2, "connected"), 40).unwrap() else { panic!("must be held") };
        assert!(back != into && back != old);
        let row = get(&db.lock(), &back).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.reviewed, row.core_id.as_deref()), ("pending_review", false, Some(C2)));
        let (owner, retired) = binding(C2);
        assert_eq!((owner.as_str(), retired.is_some()), (into.as_str(), true), "the core stays in into's history");
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("nas-old", C2, "connected"), 41).unwrap(), SshUpsert::Held(back.clone(), false), "and stays held");
        assert_eq!(binding(C2).0, into, "a second poll does not move it either");
        // The review preview lists `into` as a same-core duplicate; the owner accepts: bound now.
        review(&db.lock(), &back, "", 50).unwrap();
        assert_eq!(upsert_hub_ssh(&mut db.lock(), &line("nas-old", C2, "connected"), 60).unwrap(), SshUpsert::Row(back.clone(), true));
        let (owner, retired) = binding(C2);
        assert_eq!((owner.as_str(), retired), (back.as_str(), None));
        // A held alias (the Hub could not remove it again): a new core comes in for review too.
        let c4 = "44444444444444444444444444444444";
        let SshUpsert::Held(left, true) = upsert_line(&mut db.lock(), &line("left", c4, "connected"), 70, true).unwrap() else { panic!() };
        assert_eq!(get(&db.lock(), &left).unwrap().unwrap().state, "pending_review");
        let audited: i64 = db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'machine_added' AND detail LIKE '%pending_review%'", [], |r| r.get(0)).unwrap();
        assert_eq!(audited, 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 review (findings 1 and 7): the rebind checks are read only and answer before anything
    /// changes; a forgotten machine is `Gone` (410), not `NotFound`.
    #[test]
    fn rebind_check_refuses_before_anything_changes() {
        let (dir, db) = open("mc-rebind-check");
        let SshUpsert::Row(a, _) = upsert_hub_ssh(&mut db.lock(), &line("a", C1, "connected"), 10).unwrap() else { panic!() };
        let SshUpsert::Row(b, _) = upsert_hub_ssh(&mut db.lock(), &line("b", C2, "connected"), 10).unwrap() else { panic!() };
        // a waits for C2, which b holds.
        let refused = SshLine { why: Some(format!("a different core answers there (\"{C2}\")")), ..line("a", C1, "unreachable") };
        assert!(matches!(upsert_hub_ssh(&mut db.lock(), &refused, 20).unwrap(), SshUpsert::Held(..)));
        let before = get(&db.lock(), &a).unwrap().unwrap();
        assert!(matches!(rebind_check(&db.lock(), &a, C2), Err(RebindError::Conflict(o)) if o == b));
        assert!(matches!(rebind(&mut db.lock(), &a, C2, "", 30), Err(RebindError::Conflict(_))));
        assert_eq!(get(&db.lock(), &a).unwrap().unwrap(), before, "nothing changed");
        assert!(matches!(rebind_check(&db.lock(), &a, C3), Err(RebindError::NotHeld)));
        assert!(matches!(rebind_check(&db.lock(), "mc_00000000000000000000000009", C2), Err(RebindError::NotFound)));
        forget(&mut db.lock(), &b, "", 40).unwrap();
        assert_eq!(rebind_check(&db.lock(), &a, C2).unwrap().id, a, "b is forgotten: its core is free");
        forget(&mut db.lock(), &a, "", 50).unwrap();
        assert!(matches!(rebind_check(&db.lock(), &a, C2), Err(RebindError::Gone)));
        assert!(matches!(rebind(&mut db.lock(), &a, C2, "", 60), Err(RebindError::Gone)));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13: tombstones older than 30 days go with their history, except a connector record whose
    /// device is still paired.
    #[test]
    fn old_tombstones_are_pruned_unless_a_paired_device_names_them() {
        let (dir, db) = open("mc-prune");
        let SshUpsert::Row(nas, _) = upsert_hub_ssh(&mut db.lock(), &line("nas", C2, "connected"), 10).unwrap() else { panic!() };
        let dev = "dv_00000000000000000000000003";
        device(&db.lock(), dev);
        let desk = tests_support::insert_machine(&db.lock(), "desk", "desktop", "connector", Some(C3), None, None);
        db.lock().execute("UPDATE machines SET owner_device = ?1 WHERE id = ?2", params![dev, desk]).unwrap();
        forget(&mut db.lock(), &nas, "", 100).unwrap();
        forget(&mut db.lock(), &desk, "", 100).unwrap();
        assert_eq!(prune_tombstones(&mut db.lock(), 100 + limits::TOMBSTONE_MS - 1).unwrap(), 0, "kept 30 days");
        assert_eq!(prune_tombstones(&mut db.lock(), 101 + limits::TOMBSTONE_MS).unwrap(), 1);
        assert!(get(&db.lock(), &nas).unwrap().is_none());
        assert_eq!(db.lock().query_row("SELECT COUNT(*) FROM machine_cores WHERE core_id = ?1", params![C2], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(get(&db.lock(), &desk).unwrap().is_some(), "its paired device names it");
        db.lock().execute("UPDATE devices SET revoked = 5 WHERE id = ?1", params![dev]).unwrap();
        assert_eq!(prune_tombstones(&mut db.lock(), 101 + limits::TOMBSTONE_MS).unwrap(), 1);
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

    /// TM-31 (S19): a connector whose hello says its desktop does not take part in the lease is
    /// never reported as enforcing control, whatever its version (gateway/tests/m08-security.mjs
    /// found the Machines API saying "enforced" while the link's streams said not); its next
    /// supporting hello is enforced again.
    #[test]
    fn a_desktop_without_lease_support_is_never_reported_as_enforced() {
        let (dir, db) = open("mc-tm31");
        let m = tests_support::insert_machine(&db.lock(), "s19-tm31-no-desktop-lease", "desktop", "connector", Some(C3), Some("desk"), None);
        db.lock().execute("UPDATE machines SET app_version = '0.8.0' WHERE id = ?1", params![m]).unwrap();
        let enforced = || get(&db.lock(), &m).unwrap().unwrap().view().lease_enforced;
        assert!(enforced(), "0.8.0 and no hello yet: the version rule");
        note_desktop_lease(&m, false);
        assert!(!enforced(), "desktop_lease_support=false");
        note_desktop_lease(&m, true);
        assert!(enforced(), "a supporting hello");
        assert!(connector_lease_enforced(true, "0.8.0") && !connector_lease_enforced(false, "0.8.0") && !connector_lease_enforced(true, "0.7.9") && !connector_lease_enforced(false, "0.7.9"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
