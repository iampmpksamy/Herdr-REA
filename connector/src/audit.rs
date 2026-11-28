//! `connector/audit.jsonl`: the endpoint's own record of what remote clients did on this machine.
//! The Hub cannot erase it. Mode 0600, rotated at 5 MiB, 3 files (`audit.jsonl`, `.1`, `.2`).
//!
//! Each line is `{ts, kind, op_id, client_label, client_id, result, address?, path_class?}` plus,
//! for a few kinds, `detail` (an error code or a count). Never recorded: input bytes, document
//! bodies, file contents, task text, codes or keys. Only these typed fields can be written, and
//! the ones a Hub supplies are checked: op_id and client_id must be well-formed ids (otherwise
//! null, and a refusal's result becomes `invalid_client`), labels, details and addresses are
//! sanitized and capped.
//!
//! The kinds a Hub can trigger at will (refusals, replays, protocol errors, layout edits): the
//! first line of each kind in a minute is always written, then they share a budget of
//! [`NOISY_PER_MIN`] lines per minute for the whole daemon; past it they are counted and written
//! as one `{kind, result:"suppressed", detail:<count>}` line per kind and minute.
//! So a flood cannot rotate earlier lines (revocations, kill switch, starts, ends) out of the
//! three files (TM-11, TM-27).
//!
//! Remote streams (`stream_opened`, `stream_closed`: "every remote stream open/close is
//! recorded", with the client and the address) have their own budget of [`STREAM_PER_MIN`]
//! lines a minute (32 streams opened and closed again fit), counted the same way past it.
//!
//! File and git writes (`file_write`, `git_write`, S14) are kinds a Hub can trigger at will too
//! (S11-S14 integration review): one that failed (any result but `ok`: a name that exists, an
//! unknown root or upload, nothing to stage) shares the noisy budget; a successful one has its
//! own budget of [`FS_WRITE_PER_MIN`] lines a minute. The first line of each op (`detail`, a
//! fixed `files.<op>` / `git.<op>` name) and outcome (ok or failed) in a minute is always
//! written, so no kind of write disappears from a minute; past the budgets they are counted in the
//! same `suppressed` line of their kind (successful and failed together), so every write is
//! accounted for (TM-27) and a flood cannot rotate the earlier lines out.

use crate::paths::{self, Home};
use rea_protocol::{ids, limits, sanitize};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Lines per minute, all noisy kinds together.
pub const NOISY_PER_MIN: u32 = 10;
const NOISY_WINDOW: Duration = Duration::from_secs(60);
/// Kinds a remote peer can produce as often as it likes.
const NOISY: [&str; 9] = ["op_refused", "op_replayed", "hub_protocol_error", "workspace_op", "workspace_base_stale", "workspace_op_steps_failed", "input_refused", "answer_refused", "prefs_applied"];
/// Stream lines per minute (opens and closes together): their own budget, each line complete.
pub const STREAM_PER_MIN: u32 = 64;
const STREAM_KINDS: [&str; 2] = ["stream_opened", "stream_closed"];
/// Successful file and git write lines per minute: their own budget (an upload is two lines,
/// its begin and finish, so some thirty uploaded files a minute are written one by one; past it
/// they are counted).
pub const FS_WRITE_PER_MIN: u32 = 60;
const FS_WRITE_KINDS: [&str; 2] = ["file_write", "git_write"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub ts: u64,
    pub kind: String,
    pub op_id: Option<String>,
    pub client_label: Option<String>,
    pub client_id: Option<String>,
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Line {
    pub fn new(kind: &str, result: &str) -> Line {
        Line { ts: paths::now_ms(), kind: kind.into(), result: result.into(), ..Default::default() }
    }

    /// The requesting client. Only well-formed ids are recorded: a malformed client id is
    /// written as null with the result `invalid_client` (such a request is always refused).
    pub fn client(mut self, op_id: Option<&str>, client_id: &str, label: &str) -> Line {
        self.op_id = op_id.filter(|o| ids::is_op_id(o)).map(Into::into);
        if ids::is_id(ids::IdKind::Client, client_id) {
            self.client_id = Some(client_id.into());
        } else {
            self.client_id = None;
            self.result = "invalid_client".into();
        }
        self.client_label = Some(sanitize::holder_label(label));
        self
    }

    pub fn address(mut self, a: &str) -> Line {
        self.address = Some(sanitize::display(a, 32));
        self
    }

    pub fn detail(mut self, d: impl Into<String>) -> Line {
        self.detail = Some(rea_protocol::sanitize::display(&d.into(), limits::SHORT_TEXT_MAX_CHARS));
        self
    }
}

/// The noisy-kind budget of one window.
#[derive(Debug, Default)]
struct Noisy {
    window: Option<Instant>,
    used: u32,
    /// Stream lines written in this window.
    streams: u32,
    /// Successful file and git write lines written in this window (past their first lines).
    fs_writes: u32,
    seen: BTreeSet<String>,
    suppressed: BTreeMap<String, u64>,
}

/// The appender (one per daemon; the CLI writes through it too).
#[derive(Debug)]
pub struct Audit {
    path: PathBuf,
    lock: Mutex<Noisy>,
}

impl Audit {
    pub fn new(home: &Home) -> Audit {
        Audit { path: home.audit(), lock: Mutex::new(Noisy::default()) }
    }

    fn append(&self, line: &Line) {
        let Ok(mut text) = serde_json::to_vec(line) else { return };
        text.push(b'\n');
        if std::fs::metadata(&self.path).is_ok_and(|m| m.len() + text.len() as u64 > limits::AUDIT_ROTATE_BYTES) {
            rotate(&self.path, limits::AUDIT_FILES);
        }
        if let Ok(mut f) = paths::append_private(&self.path) {
            let _ = f.write_all(&text);
        }
    }

    /// Starts a new window when the last one ended, writing its suppressed counts first.
    fn roll(&self, n: &mut Noisy, now: Instant) {
        if n.window.is_some_and(|w| now.duration_since(w) < NOISY_WINDOW) {
            return;
        }
        for (kind, count) in std::mem::take(&mut n.suppressed) {
            self.append(&Line::new(&kind, "suppressed").detail(count.to_string()));
        }
        n.window = Some(now);
        n.used = 0;
        n.streams = 0;
        n.fs_writes = 0;
        n.seen.clear();
    }

    pub fn write(&self, line: &Line) {
        let mut n = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if STREAM_KINDS.contains(&line.kind.as_str()) {
            self.roll(&mut n, Instant::now());
            if n.streams >= STREAM_PER_MIN {
                *n.suppressed.entry(line.kind.clone()).or_insert(0) += 1;
                return;
            }
            n.streams += 1;
        } else if NOISY.contains(&line.kind.as_str()) {
            self.roll(&mut n, Instant::now());
            if !n.seen.insert(line.kind.clone()) {
                if n.used >= NOISY_PER_MIN {
                    *n.suppressed.entry(line.kind.clone()).or_insert(0) += 1;
                    return;
                }
                n.used += 1;
            }
        } else if FS_WRITE_KINDS.contains(&line.kind.as_str()) {
            self.roll(&mut n, Instant::now());
            let n: &mut Noisy = &mut n;
            let ok = line.result == "ok";
            // `detail` is the op's fixed name (ops.rs `audit_fs`), so these keys are few.
            let first = format!("{}:{}:{}", line.kind, line.detail.as_deref().unwrap_or(""), if ok { "ok" } else { "failed" });
            if !n.seen.insert(first) {
                let (used, budget) = if ok { (&mut n.fs_writes, FS_WRITE_PER_MIN) } else { (&mut n.used, NOISY_PER_MIN) };
                if *used >= budget {
                    *n.suppressed.entry(line.kind.clone()).or_insert(0) += 1;
                    return;
                }
                *used += 1;
            }
        }
        self.append(line);
    }

    /// Writes the counts of a window that has ended (the session calls this on its tick, so
    /// suppressed lines are accounted for within about a minute).
    pub fn flush_suppressed(&self) {
        let mut n = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if !n.suppressed.is_empty() {
            self.roll(&mut n, Instant::now());
        }
    }

    /// The last `n` lines, oldest first, across the rotated files.
    pub fn tail(&self, n: usize) -> Vec<serde_json::Value> {
        let mut files = vec![self.path.clone()];
        for i in 1..limits::AUDIT_FILES {
            files.push(PathBuf::from(format!("{}.{i}", self.path.display())));
        }
        let mut out: Vec<serde_json::Value> = Vec::new();
        for f in files {
            if out.len() >= n {
                break;
            }
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            let lines: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
            let take = (n - out.len()).min(lines.len());
            let mut chunk: Vec<_> = lines[lines.len() - take..].to_vec();
            chunk.append(&mut out);
            out = chunk;
        }
        out
    }
}

/// `x` → `x.1` → `x.2` …, keeping `files` files in all.
pub fn rotate(path: &std::path::Path, files: usize) {
    for i in (1..files).rev() {
        let from = if i == 1 { path.to_path_buf() } else { PathBuf::from(format!("{}.{}", path.display(), i - 1)) };
        let to = PathBuf::from(format!("{}.{i}", path.display()));
        let _ = std::fs::rename(from, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_append_rotate_and_tail() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-audit-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        let a = Audit::new(&home);
        let op = ids::new_id(ids::IdKind::Op);
        let cl = ids::new_id(ids::IdKind::Client);
        for i in 0..5 {
            a.write(&Line::new("op", "ok").client(Some(&op), &cl, "Firefox\u{202E} · phone").address(&format!("t{}", i + 1)));
        }
        let t = a.tail(3);
        assert_eq!(t.len(), 3);
        assert_eq!(t[2]["address"], "t5");
        assert_eq!(t[0]["client_label"], "Firefox · phone");
        assert_eq!((t[0]["op_id"].as_str(), t[0]["client_id"].as_str()), (Some(op.as_str()), Some(cl.as_str())));
        rotate(&home.audit(), 3);
        a.write(&Line::new("op", "ok"));
        assert_eq!(a.tail(10).len(), 6, "the rotated file is read too");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(home.audit()).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }

    #[test]
    fn hub_supplied_fields_are_checked_and_noisy_kinds_cannot_flood() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-audit-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        let a = Audit::new(&home);
        a.write(&Line::new("device_revoked", "ok"));
        // A client id of a million characters with bidi controls: never written as such.
        let huge = format!("cl_{}\u{202E}", "x".repeat(1_000_000));
        for _ in 0..1000 {
            a.write(&Line::new("op_refused", "invalid").client(Some(&huge), &huge, &huge).detail("workspace.get"));
        }
        let lines = a.tail(10_000);
        let longest = std::fs::read_to_string(home.audit()).unwrap().lines().map(str::len).max().unwrap();
        assert!(longest < 400, "longest line {longest} bytes");
        let refused: Vec<_> = lines.iter().filter(|l| l["kind"] == "op_refused" && l["result"] == "invalid_client").collect();
        assert_eq!(refused.len(), NOISY_PER_MIN as usize + 1, "the first line, then the budget of one minute");
        assert!(refused.iter().all(|l| l["client_id"].is_null() && l["op_id"].is_null()));
        assert!(lines.iter().any(|l| l["kind"] == "device_revoked"), "earlier security lines stay");
        // The next window writes how many were suppressed.
        a.lock.lock().unwrap().window = Some(Instant::now() - NOISY_WINDOW);
        a.flush_suppressed();
        let lines = a.tail(10_000);
        let s = lines.iter().find(|l| l["result"] == "suppressed").expect("a suppressed count");
        assert_eq!((s["kind"].as_str(), s["detail"].as_str()), (Some("op_refused"), Some("989")));
        // Another noisy kind still gets its first line in the new window.
        a.write(&Line::new("hub_protocol_error", "closed").detail("4429"));
        assert!(a.tail(10).iter().any(|l| l["kind"] == "hub_protocol_error"));
        assert!(std::fs::metadata(home.audit()).unwrap().len() < 10_000);
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }

    /// S11-S14 integration review finding 2: file and git writes a Hub can send at will are
    /// budgeted. A thousand failed creates in a minute write the first line and the noisy budget,
    /// a flood of successful writes their own budget (each op's first line of the minute always),
    /// and the next window counts every suppressed one; a revocation written earlier stays.
    #[test]
    fn file_and_git_writes_cannot_flood_the_audit() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-audit-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        let a = Audit::new(&home);
        a.write(&Line::new("device_revoked", "ok"));
        for i in 0..1000 {
            let code = if i % 2 == 0 { "invalid" } else { "not_found" };
            a.write(&Line::new("file_write", code).detail("files.create"));
        }
        let lines = a.tail(100_000);
        let failed: Vec<_> = lines.iter().filter(|l| l["kind"] == "file_write" && l["result"] != "ok").collect();
        assert_eq!(failed.len(), NOISY_PER_MIN as usize + 1, "the first failed create, then the noisy budget");
        // Successful writes: their own budget; the first line of each op is always there.
        for _ in 0..500 {
            a.write(&Line::new("file_write", "ok").detail("files.create").path_class("in_root"));
            a.write(&Line::new("file_write", "ok").detail("files.trash").path_class("in_root"));
        }
        for _ in 0..200 {
            a.write(&Line::new("git_write", "ok").detail("git.commit"));
        }
        a.write(&Line::new("git_write", "not_found").detail("git.stage"));
        let lines = a.tail(100_000);
        let ok = |kind: &str, detail: &str| lines.iter().filter(|l| l["kind"] == kind && l["detail"] == detail && l["result"] == "ok").count();
        assert_eq!(ok("file_write", "files.create") + ok("file_write", "files.trash") + ok("git_write", "git.commit"), 3 + FS_WRITE_PER_MIN as usize);
        assert!(ok("file_write", "files.trash") >= 1 && ok("git_write", "git.commit") >= 1, "every op shows in its minute");
        assert!(lines.iter().any(|l| l["kind"] == "git_write" && l["detail"] == "git.stage" && l["result"] == "not_found"), "a failure of another op still gets its first line");
        assert!(lines.iter().any(|l| l["kind"] == "device_revoked"), "earlier security lines stay");
        let written = lines.len();
        assert!(written <= 1 + (NOISY_PER_MIN as usize + 1) + (FS_WRITE_PER_MIN as usize + 3) + 1, "{written} lines");
        // The next window accounts for every write that was not written one by one.
        a.lock.lock().unwrap().window = Some(Instant::now() - NOISY_WINDOW);
        a.flush_suppressed();
        let lines = a.tail(100_000);
        let counted = |kind: &str| lines.iter().filter(|l| l["kind"] == kind && l["result"] == "suppressed").map(|l| l["detail"].as_str().unwrap().parse::<u64>().unwrap()).sum::<u64>();
        assert_eq!(counted("file_write") + counted("git_write"), 1000 + 1000 + 200 + 1 - (written as u64 - 1));
        assert!(std::fs::metadata(home.audit()).unwrap().len() < 40_000);
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }

    /// Review S7: stream lines keep their client and address (their own budget, not the shared
    /// noisy one), and a flood of them is counted past STREAM_PER_MIN.
    #[test]
    fn stream_lines_have_their_own_budget() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-audit-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        let a = Audit::new(&home);
        let cl = ids::new_id(ids::IdKind::Client);
        // The shared noisy budget is spent first: stream lines are not affected.
        for _ in 0..50 {
            a.write(&Line::new("op_refused", "invalid").detail("x"));
        }
        for i in 0..100 {
            let kind = if i % 2 == 0 { "stream_opened" } else { "stream_closed" };
            a.write(&Line::new(kind, "observe").client(None, &cl, "Firefox").address(&format!("t{}", i / 2 + 1)));
        }
        let lines = a.tail(10_000);
        let streams: Vec<_> = lines.iter().filter(|l| l["kind"] == "stream_opened" || l["kind"] == "stream_closed").collect();
        assert_eq!(streams.len(), STREAM_PER_MIN as usize);
        assert!(streams.iter().all(|l| l["client_id"].as_str() == Some(cl.as_str()) && l["address"].as_str().is_some_and(|x| x.starts_with('t'))));
        a.lock.lock().unwrap().window = Some(Instant::now() - NOISY_WINDOW);
        a.flush_suppressed();
        let lines = a.tail(10_000);
        let counted: u64 = lines.iter().filter(|l| l["result"] == "suppressed" && (l["kind"] == "stream_opened" || l["kind"] == "stream_closed")).map(|l| l["detail"].as_str().unwrap().parse::<u64>().unwrap()).sum();
        assert_eq!(counted, 100 - u64::from(STREAM_PER_MIN));
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }
}
