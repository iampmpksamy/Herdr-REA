//! Requests from the Hub: the gate every request passes, and the ops this build executes.
//!
//! The gate, in order (nothing touches the core before it passes):
//! 1. `held` (the Hub put the link on hold): refused with `held`;
//! 2. [`Request::parse_op`]: the client reference, the op allow-list with its params (unknown op,
//!    unknown param, non-canonical address, out-of-range value: `invalid`), op_id presence for
//!    interactive ops, issued_at within 15 s of Hub time (`expired`);
//! 3. the local policy ([`allowed_by`]): remote access and every capability the op needs;
//! 4. folders where terminals would start (`Op::start_paths`) canonicalized and under
//!    `start_roots`;
//! 5. op_id deduplication for interactive ops (10,000 entries, 24 h): a replay gets `duplicate`
//!    with the first run's reply and is never run again.
//!
//! Every refusal is audited (`op_refused` with the op and the code), within the audit's budget
//! for kinds a Hub can trigger at will (see [`crate::audit`]); the session's inbound limits
//! (20 ops per second, burst 50; 300 messages per second, burst 2000; else close 4429) run
//! before the gate. A refused start folder gets one answer whether it is missing, a file or
//! outside the roots. Lease ops run on the arbiter ([`crate::leases`]); `agent.answer` runs
//! [`crate::answers::answer`] (verified adapters only, the holder's own control stream, once);
//! files and git ops run natively inside the policy's roots ([`crate::files`], [`crate::git`],
//! S14) without the core: file and git writes are audited (`file_write`, `git_write`, never a
//! path or a content), a refused path as `op_refused` with `path_class: 'refused'`.

use crate::agents;
use crate::audit::{Audit, Line};
use crate::core_link::{CoreApi, CoreMethod, LocalCore};
use crate::policy;
use crate::workspace;
use rea_protocol::wire_connector::{
    AgentsDetected, Dedupe, Empty, ErrorBody, ErrorCode, Op, OpDedupe, Request, Response, Sighting, SightingsResult, TerminalText, allowed_by,
};
use rea_protocol::wire_connector::LocalPolicy;
use rea_protocol::{hc, labels, sanitize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use rea_protocol::wire_connector::{FilesParams, GitParams, FILES_WRITE_OPS, GIT_WRITE_OPS};

/// What the gate decided.
#[derive(Debug)]
pub enum Decision {
    /// Run it; `cwd` is the canonical start folder the gate checked (terminal.start).
    Run { op: Op, cwd: Option<PathBuf> },
    /// Answer at once.
    Reply(Response),
}

fn refuse(audit: &Audit, req: &Request, code: ErrorCode, message: &str) -> Decision {
    audit.write(&Line::new("op_refused", code.as_str()).client(req.op_id.as_deref(), &req.client.client_id, &req.client.label).detail(sanitize::display(&req.op, 40)));
    Decision::Reply(Response::err(req.id, code, message))
}

/// The gate (see the module doc).
pub fn gate(req: &Request, policy: &LocalPolicy, hub_now_ms: u64, held: bool, dedupe: &mut OpDedupe, now_ms: u64, audit: &Audit) -> Decision {
    if held {
        return refuse(audit, req, ErrorCode::Held, "this machine is on hold until the owner confirms it");
    }
    let op = match req.parse_op(hub_now_ms) {
        Ok(op) => op,
        Err(e) => return refuse(audit, req, e.code, &e.message),
    };
    if let Err(e) = allowed_by(&policy.wire(), &op) {
        return refuse(audit, req, e.code, &e.message);
    }
    let mut cwd = None;
    for p in op.start_paths() {
        if p.is_empty() {
            continue;
        }
        match policy::under_start_roots(policy, p) {
            Ok(c) => {
                if let Op::TerminalStart(s) = &op
                    && s.cwd.as_deref() == Some(p)
                {
                    cwd = Some(c);
                }
            }
            Err(m) => {
                audit.write(&Line::new("op_refused", "invalid").client(req.op_id.as_deref(), &req.client.client_id, &req.client.label).detail(format!("{} path refused", req.op)).path_class("refused"));
                return Decision::Reply(Response::err(req.id, ErrorCode::Invalid, m));
            }
        }
    }
    if op.interactive() {
        let op_id = req.op_id.as_deref().unwrap_or_default();
        match dedupe.begin(op_id, now_ms) {
            Dedupe::New => {}
            Dedupe::Running => {
                audit.write(&Line::new("op_replayed", "duplicate").client(req.op_id.as_deref(), &req.client.client_id, &req.client.label).detail(sanitize::display(&req.op, 40)));
                return Decision::Reply(Response::err_body(req.id, ErrorBody::duplicate(None)));
            }
            Dedupe::Done(v) => {
                audit.write(&Line::new("op_replayed", "duplicate").client(req.op_id.as_deref(), &req.client.client_id, &req.client.label).detail(sanitize::display(&req.op, 40)));
                return Decision::Reply(Response::err_body(req.id, ErrorBody::duplicate(Some(v))));
            }
        }
    }
    Decision::Run { op, cwd }
}

impl Line {
    pub fn path_class(mut self, c: &str) -> Line {
        self.path_class = Some(c.into());
        self
    }
}

/// What an op runs with.
pub struct OpCtx<C: CoreApi> {
    pub core: Option<LocalCore<C>>,
    pub audit: Arc<Audit>,
    /// Serializes this connector's herdr-app writes.
    pub layout: Arc<tokio::sync::Mutex<()>>,
    /// The lease arbiter (None in tests without one: lease ops then answer `internal`).
    pub leases: Option<Arc<crate::leases::Arbiter<C>>>,
    /// This session's streams (`agent.answer` writes on the holder's own control stream).
    pub streams: Option<crate::streams::Streams>,
    /// The prompts this connector answered (one answer per prompt, kept across restarts), and the
    /// online session's policy as it is now.
    pub answered: Arc<crate::answers::Answered>,
    /// When the link tells the Hub this op's outcome is unknown (its start + `Op::timeout_ms`):
    /// an answer's key is never handed over after it (review S11 round 3).
    pub deadline: std::time::Instant,
    /// The policy in force when the op passed the gate (files and git: its roots).
    pub policy: LocalPolicy,
    /// Uploads under way (they outlive a session).
    pub files: Arc<crate::files::Transfers>,
    /// The app home (git worktrees: the desktop's settings.json; Files never reads or writes in
    /// it, S14 review round 3).
    pub app_home: PathBuf,
}

fn err(code: ErrorCode, m: impl Into<String>) -> ErrorBody {
    ErrorBody::new(code, m)
}

fn core_err(e: anyhow::Error) -> ErrorBody {
    if e.downcast_ref::<hc::Unavailable>().is_some() {
        return err(ErrorCode::CoreUnavailable, "the local core is unavailable");
    }
    match hc::error_kind(&e) {
        Some("not_found") => err(ErrorCode::NotFound, "no such terminal"),
        _ => err(ErrorCode::Internal, sanitize::msg(&format!("{e:#}"))),
    }
}

fn typed<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("serializable")
}

/// Audits a files or git op: writes as `file_write`/`git_write` (the op and its result, never a
/// path or a content), a refused path as `op_refused` with `path_class: 'refused'` (budgeted).
fn audit_fs(audit: &Audit, req: &Request, kind: &str, name: &str, write: bool, r: &Result<Value, crate::files::Fail>) {
    let line = |k: &str, result: &str| Line::new(k, result).client(req.op_id.as_deref(), &req.client.client_id, &req.client.label).detail(name);
    match r {
        Err(f) if f.refused => audit.write(&line("op_refused", f.code.as_str()).path_class("refused")),
        Ok(_) if write => audit.write(&line(kind, "ok").path_class("in_root")),
        Err(f) if write => audit.write(&line(kind, f.code.as_str())),
        _ => {}
    }
}

async fn files_op<C: CoreApi>(ctx: &OpCtx<C>, op: &'static str, p: FilesParams, req: &Request) -> Result<Value, ErrorBody> {
    let (policy, transfers, client, home) = (ctx.policy.clone(), ctx.files.clone(), req.client.client_id.clone(), ctx.app_home.clone());
    let r = tokio::task::spawn_blocking(move || crate::files::run(op, &p, &policy, &transfers, &client, &home))
        .await
        .unwrap_or_else(|_| Err(crate::files::Fail::new(ErrorCode::Internal, "the op failed on this machine")));
    // Each chunk of an upload is not a line of its own: its begin, finish and abort are.
    audit_fs(&ctx.audit, req, "file_write", &format!("files.{op}"), FILES_WRITE_OPS.contains(&op) && op != "write_chunk", &r);
    r.map_err(|f| f.body())
}

async fn git_op<C: CoreApi>(ctx: &OpCtx<C>, op: &'static str, p: GitParams, req: &Request) -> Result<Value, ErrorBody> {
    let r = crate::git::execute(op, &p, &ctx.policy, &ctx.app_home).await;
    audit_fs(&ctx.audit, req, "git_write", &format!("git.{op}"), GIT_WRITE_OPS.contains(&op), &r);
    r.map_err(|f| f.body())
}

/// Runs one op that passed the gate. `sync.snapshot` is handled by the link itself.
pub async fn execute<C: CoreApi>(ctx: &OpCtx<C>, op: Op, cwd: Option<PathBuf>, req: &Request) -> Result<Value, ErrorBody> {
    let audit_line = |kind: &str, result: &str| Line::new(kind, result).client(req.op_id.as_deref(), &req.client.client_id, &req.client.label);
    if matches!(op, Op::AgentsDetect) {
        // S14 review round 4: the login shell (which reads the person's startup files) is asked
        // only when this policy lets a client start terminals; otherwise the cached or PATH answer,
        // which runs nothing (no agent can be started anyway).
        let installed = if ctx.policy.capabilities.start { agents::detect_login().await } else { agents::detect() };
        return Ok(typed(&AgentsDetected { installed }));
    }
    // Files and git act on the file system, not the core (S14).
    let op = match op {
        Op::Files { op, params } => return files_op(ctx, op, params, req).await,
        Op::Git { op, params } => return git_op(ctx, op, params, req).await,
        op => op,
    };
    let Some(core) = ctx.core.as_ref().filter(|c| c.alive()) else { return Err(err(ErrorCode::CoreUnavailable, "the local core is unavailable")) };
    match op {
        Op::WorkspaceGet => workspace::get(core).await.map(|d| typed(&d)),
        Op::WorkspaceEdit(p) => {
            let kinds: Vec<&str> = p.edits.iter().map(|e| e.kind()).collect();
            let r = workspace::edit(core, &ctx.layout, &p).await;
            let mut line = audit_line("workspace_op", if r.is_ok() { "ok" } else { "error" }).detail(kinds.join(","));
            if let Err(e) = &r {
                line.result = e.code.as_str().into();
            }
            ctx.audit.write(&line);
            match r {
                Ok(o) => {
                    // base_version is advisory (PR-11): a stale base is re-applied to the fresh
                    // document, and recorded here.
                    if o.base_current == Some(false) {
                        ctx.audit.write(&audit_line("workspace_base_stale", "reapplied").detail(o.result.version.to_string()));
                    }
                    if o.after_failed > 0 {
                        ctx.audit.write(&audit_line("workspace_op_steps_failed", "error").detail(o.after_failed.to_string()));
                    }
                    Ok(typed(&o.result))
                }
                Err(e) => Err(e),
            }
        }
        Op::TerminalStart(p) => {
            // TM-25: an agent start is checked before anything reaches the core; a refusal is
            // audited as a refusal (a budgeted kind: a Hub can ask at will), never with the task.
            let argv = match workspace::start_argv(&p).await {
                Ok(a) => a,
                Err((e, why)) => {
                    ctx.audit.write(&audit_line("op_refused", e.code.as_str()).detail(format!("terminal.start agent: {why}")));
                    return Err(e);
                }
            };
            let r = workspace::start(core, &ctx.layout, &p, argv, cwd, req.op_id.as_deref().unwrap_or_default(), &req.client.client_id).await;
            let mut line = audit_line("terminal_started", if r.is_ok() { "ok" } else { "error" }).detail(if p.agent_id.is_some() { "agent" } else { "shell" });
            if let Ok(t) = &r {
                line = line.address(&t.address);
            }
            if p.cwd.is_some() {
                line = line.path_class("in_root");
            }
            ctx.audit.write(&line);
            r.map(|t| typed(&t))
        }
        Op::TerminalFind(f) => workspace::find(core, &f.op_id).await.map(|t| typed(&t)),
        // The previous holder's stream (or the desktop, on its doc event) is demoted in place; a
        // stream of this client is promoted (its session reconciles with the published lease).
        Op::LeaseTake(a) if ctx.leases.is_some() => {
            let arb = ctx.leases.as_ref().expect("checked");
            arb.take(core, &a.address, &req.client, req.op_id.as_deref()).await.map(|epoch| typed(&rea_protocol::wire_connector::LeaseTaken { epoch }))
        }
        Op::LeaseRelease(r) if ctx.leases.is_some() => {
            let arb = ctx.leases.as_ref().expect("checked");
            arb.release(core, &r.address, &req.client, r.epoch).await.map(|_| typed(&Empty {}))
        }
        Op::AgentAnswer(a) => {
            let gate = ctx.leases.as_deref().map(|g| g as &dyn crate::leases::Gate);
            let r = crate::answers::answer(core, ctx.streams.as_ref(), gate, &ctx.answered, &a, &req.client, ctx.deadline).await;
            let action = match a.action {
                rea_protocol::wire_connector::AnswerAction::Approve => "approve",
                rea_protocol::wire_connector::AnswerAction::Deny => "deny",
            };
            // A refusal is a kind a Hub can trigger at will (budgeted); a sent answer needs a real
            // blocked prompt with a verified adapter and the holder's own stream.
            let line = match &r {
                Ok(_) => audit_line("answer_sent", "ok"),
                // The key was handed to the core, whose link ended meanwhile: it may have gone out.
                Err(e) if e.code == ErrorCode::OutcomeUnknown => audit_line("answer_sent", "unknown"),
                Err(e) => audit_line("answer_refused", e.code.as_str()),
            };
            ctx.audit.write(&line.address(&a.address).detail(action));
            r.map(|s| typed(&s))
        }
        Op::TerminalEnd(a) => {
            let r = core.call(CoreMethod::TerminalKill, json!({"terminal": a.address})).await.map_err(core_err);
            ctx.audit.write(&audit_line("terminal_ended", if r.is_ok() { "ok" } else { "error" }).address(&a.address));
            r.map(|_| typed(&Empty {}))
        }
        Op::TerminalMark(m) => {
            let rec = core.get(&m.address).await.map_err(core_err)?;
            if rec.get("machine").is_some() {
                return Err(err(ErrorCode::NotFound, "no such terminal"));
            }
            let current = labels::from_record(&rec);
            let turn = rec.get("turn").and_then(Value::as_u64).unwrap_or(0);
            let change = labels::mark(&current, turn, m.seen, m.pinned);
            if !change.is_empty() {
                core.label(&m.address, &change).await.map_err(core_err)?;
            }
            Ok(typed(&Empty {}))
        }
        Op::TerminalRead(r) => {
            let v = core.call(CoreMethod::TerminalRead, json!({"terminal": r.address, "lines": r.lines})).await.map_err(core_err)?;
            let text = v.get("text").and_then(Value::as_str).unwrap_or("");
            Ok(typed(&TerminalText { text: sanitize::screen_text(text) }))
        }
        Op::RegistrySightings => {
            let v = core.call(CoreMethod::MachineList, json!({})).await.map_err(core_err)?;
            let machines = v.get("machines").and_then(Value::as_array).into_iter().flatten().filter_map(Sighting::from_core).take(rea_protocol::limits::REGISTRY_MAX_ENTRIES).collect();
            Ok(typed(&SightingsResult { machines }))
        }
        other => Err(err(ErrorCode::Internal, format!("{} is not available in this connector build", other.name()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{self, Home};
    use rea_protocol::ids;
    use rea_protocol::wire_connector::ClientRef;

    /// S11-S14 integration review finding 2, through the real wiring: a Hub that sends a thousand
    /// `files.create` of a name that exists (not a confinement refusal, so not `op_refused`)
    /// cannot rotate a revocation out of the audit. The failed writes are written up to the noisy
    /// budget, the rest counted; a successful write of another op still gets its line.
    #[test]
    fn failed_file_writes_a_hub_repeats_are_budgeted() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-ops-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        let audit = Audit::new(&home);
        audit.write(&Line::new("device_revoked", "ok"));
        let req = |op: &str| Request {
            id: 1,
            op: op.into(),
            op_id: Some(ids::new_id(ids::IdKind::Op)),
            issued_at: 0,
            client: ClientRef { client_id: ids::new_id(ids::IdKind::Client), session: "0123abcd".into(), device_id: None, label: "Firefox".into() },
            params: json!({}),
        };
        for i in 0..1000 {
            let fail = if i % 3 == 0 { crate::files::Fail::new(ErrorCode::NotFound, "no such shared folder on this machine") } else { crate::files::Fail::new(ErrorCode::Invalid, "x already exists; nothing was overwritten") };
            audit_fs(&audit, &req("files.create"), "file_write", "files.create", true, &Err(fail));
        }
        audit_fs(&audit, &req("files.trash"), "file_write", "files.trash", true, &Ok(json!({"trashed": true})));
        let lines = audit.tail(100_000);
        let failed = lines.iter().filter(|l| l["kind"] == "file_write" && l["detail"] == "files.create").count();
        assert_eq!(failed, crate::audit::NOISY_PER_MIN as usize + 1, "{lines:?}");
        assert!(lines.iter().any(|l| l["kind"] == "file_write" && l["detail"] == "files.trash" && l["result"] == "ok" && l["path_class"] == "in_root"));
        assert!(lines.iter().any(|l| l["kind"] == "device_revoked"), "the revocation stays");
        assert!(lines.len() <= crate::audit::NOISY_PER_MIN as usize + 3, "{} lines", lines.len());
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }
}
