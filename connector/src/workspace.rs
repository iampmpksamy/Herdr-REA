//! Workspace ops at the connector (contract op allow-list; S8 extends this file):
//!
//! - `workspace.get`: doc.get `herdr-app`;
//! - `workspace.edit`: `rea_protocol::edits::edit_with_retries` on the local core: up to 3 CAS
//!   attempts, labels-first removal (Park), keep=false and kill only after a successful write;
//! - `terminal.start`: an agent is checked first ([`start_argv`]: registry, task, installed in the
//!   user's login shell, which then runs it); terminal.run (keep:true, `rea.*` labels, never `on`,
//!   `line`, `env`, `parent`, `caller`, `wait` or `display`), then the CAS placement, then the
//!   placement labels. Never retried;
//! - `terminal.find`: the terminal a start's op_id made (label `rea.op`).
//!
//! Every `herdr-app` write of this connector goes through one lock, so edits and placements never
//! race each other (each `doc.set` rewrites the whole docs.json: spike i).

use crate::agents;
use crate::core_link::{CoreApi, CoreMethod, LocalCore};
use rea_protocol::edits::{self, Place};
use rea_protocol::wire_connector::{ErrorBody, ErrorCode, StartKind, TerminalFound, TerminalStartParams, TerminalStarted, WorkspaceDoc, WorkspaceEditParams, WorkspaceEdited};
use rea_protocol::{HERDR_APP_DOC, herdr_app, ids, labels, limits};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

fn err(code: ErrorCode, m: impl Into<String>) -> ErrorBody {
    ErrorBody::new(code, m)
}

fn core_err(e: anyhow::Error) -> ErrorBody {
    match crate::core_link::store_error(e) {
        rea_protocol::StoreError::Unavailable(m) => err(ErrorCode::CoreUnavailable, m),
        other => err(ErrorCode::Internal, other.to_string()),
    }
}

pub async fn get<C: CoreApi>(core: &LocalCore<C>) -> Result<WorkspaceDoc, ErrorBody> {
    let (value, version) = core.doc_get(HERDR_APP_DOC).await.map_err(core_err)?;
    Ok(WorkspaceDoc { version, value })
}

/// The outcome of an edit, with terminal steps that failed after the write (to audit).
pub struct EditOutcome {
    pub result: WorkspaceEdited,
    pub after_failed: usize,
    pub base_current: Option<bool>,
}

pub async fn edit<C: CoreApi>(core: &LocalCore<C>, layout: &tokio::sync::Mutex<()>, p: &WorkspaceEditParams) -> Result<EditOutcome, ErrorBody> {
    let _write = layout.lock().await;
    let mut store = core.doc(HERDR_APP_DOC);
    let mut terms = core.terminals();
    match edits::edit_with_retries(&mut store, &mut terms, &p.edits).await {
        Ok(e) => {
            let base_current = p.base_version.map(|b| if e.applied.changed { b.checked_add(1) == Some(e.version) } else { b == e.version });
            Ok(EditOutcome { result: WorkspaceEdited { version: e.version, results: e.applied.results }, after_failed: e.after_failed.len(), base_current })
        }
        Err(f) => Err(ErrorBody::from(&f)),
    }
}

/// The argv of a start (TM-25), before anything reaches the core: none for a shell (the core's
/// own shell); for an agent, a registry agent, with a task that cannot name one of its own
/// commands, installed by the check `agents.detect` answers with, whose registry argv (and task)
/// runs inside the same login shell that check asked ([`agents::launch`]). A refusal is
/// `invalid`, with a short reason for the audit (never the task text).
pub async fn start_argv(p: &TerminalStartParams) -> Result<Vec<String>, (ErrorBody, &'static str)> {
    match p.kind {
        StartKind::Shell => Ok(Vec::new()),
        StartKind::Agent => {
            let id = p.agent_id.as_deref().unwrap_or("");
            let reg = agents::registry();
            let agent = reg.get(id).ok_or_else(|| (err(ErrorCode::Invalid, "the agent is not in this machine's registry"), "unknown agent"))?;
            if let Some(t) = p.task.as_deref() {
                agents::check_task(agent, t).map_err(|m| (err(ErrorCode::Invalid, m), "one-word task"))?;
            }
            if !agents::installed(id).await {
                return Err((err(ErrorCode::Invalid, "the agent is not installed on this machine"), "not installed"));
            }
            Ok(agents::launch(agents::argv(agent, p.task.as_deref())))
        }
    }
}

/// terminal.start, after the gate (capability `start`, op_id, freshness, start roots) and
/// [`start_argv`]. `cwd` is the canonical folder the gate checked, if any.
pub async fn start<C: CoreApi>(core: &LocalCore<C>, layout: &tokio::sync::Mutex<()>, p: &TerminalStartParams, argv: Vec<String>, cwd: Option<PathBuf>, op_id: &str, client_id: &str) -> Result<TerminalStarted, ErrorBody> {
    let cwd = match cwd {
        Some(c) => c,
        None => std::env::home_dir().ok_or_else(|| err(ErrorCode::Internal, "no home folder"))?,
    };
    if !ids::is_op_id(op_id) || !ids::is_id(ids::IdKind::Client, client_id) {
        return Err(err(ErrorCode::Invalid, "a start needs an op_id and a client"));
    }
    let mut run = json!({
        "argv": argv,
        "cwd": cwd.to_string_lossy(),
        "keep": true,
        "size": {"cols": p.cols, "rows": p.rows},
        "labels": labels::start(op_id, client_id),
    });
    if let Some(n) = &p.name {
        run["name"] = json!(n);
    }
    let r = core.call_with(CoreMethod::TerminalRun, run, Duration::from_millis(limits::TIMEOUT_START_MS)).await.map_err(core_err)?;
    let address = r.get("address").and_then(Value::as_str).filter(|a| ids::is_terminal_address(a)).ok_or_else(|| err(ErrorCode::Internal, "terminal.run returned no local address"))?.to_owned();
    let pid = r.get("pid").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok());
    let created_ms = r.get("created_ms").and_then(Value::as_u64).unwrap_or(0);
    let mut started = TerminalStarted { address: address.clone(), pid, created_ms, placed: false, space_id: None, tab_id: None };
    if matches!(p.place, Place::Unplaced {}) {
        return Ok(started);
    }
    // The terminal runs now; placement failures are reported, never retried as a new start.
    // The labels are set under the same lock, from the fresh document: a removal through this
    // connector cannot land between the write and the labels, and a terminal the document no
    // longer holds (removed by the desktop meanwhile) is never labelled for a space that is gone,
    // which a desktop would adopt and re-create (review S8).
    let _write = layout.lock().await;
    let mut store = core.doc(HERDR_APP_DOC);
    if edits::place_with_retries(&mut store, &p.place, &address).await.is_err() {
        return Ok(started);
    }
    let doc = core.doc_get(HERDR_APP_DOC).await.map(|(v, _)| v).unwrap_or(Value::Null);
    let located = herdr_app::locate_terminal(&doc, &address).filter(|l| ids::is_doc_id(&l.space_id) && ids::is_doc_id(&l.tab_id));
    if let Some(l) = &located {
        let _ = core.label(&address, &labels::place(&l.space_id, &l.tab_id)).await;
        started.space_id = Some(l.space_id.clone());
        started.tab_id = Some(l.tab_id.clone());
    }
    started.placed = located.is_some();
    Ok(started)
}

/// terminal.find: the live terminal labelled `rea.op = op_id`, with its place.
pub async fn find<C: CoreApi>(core: &LocalCore<C>, op_id: &str) -> Result<TerminalFound, ErrorBody> {
    let list = core.list(Some((labels::REA_OP, op_id))).await.map_err(core_err)?;
    let Some(t) = list.into_iter().find(|t| t.pointer("/labels/rea.op").and_then(Value::as_str) == Some(op_id)) else { return Ok(TerminalFound { terminal: None }) };
    let address = t.get("address").and_then(Value::as_str).unwrap_or_default().to_owned();
    let doc = core.doc_get(HERDR_APP_DOC).await.map(|(v, _)| v).unwrap_or(Value::Null);
    let at = herdr_app::locate_terminal(&doc, &address);
    Ok(TerminalFound {
        terminal: Some(TerminalStarted {
            pid: t.get("pid").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok()),
            created_ms: t.get("created_ms").and_then(Value::as_u64).unwrap_or(0),
            placed: at.is_some(),
            space_id: at.as_ref().map(|l| l.space_id.clone()).filter(|s| ids::is_doc_id(s)),
            tab_id: at.as_ref().map(|l| l.tab_id.clone()).filter(|s| ids::is_doc_id(s)),
            address,
        }),
    })
}
