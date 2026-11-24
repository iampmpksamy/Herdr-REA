//! HERDR REA (M05): what each of the app's terminals ran, remembered between runs, so a program
//! that a core restart (reboot, sign-out, `hc server stop`, a crashed holder) replaced with its
//! recovery shell is reported as ended, never shown as if it carried on.
//!
//! herdr-core keeps a lost terminal's address and creation time but swaps its command line for a
//! fresh shell and keeps no reason (`reason: null`, verified in M05). So: same address, same
//! `created_ms`, a different `argv`, and a shell in front means the program that ran there is gone.
//! A program that exits on its own keeps its `argv` and is not reported.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Forget terminals not listed for this long (an address on a machine that stays away).
const FORGET_MS: u64 = 30 * 24 * 3600 * 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub created_ms: u64,
    pub argv: Vec<String>,
    /// The program last seen in front of its shell ("Claude Code", "npm"); None: only ever a shell.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub agent: bool,
    #[serde(default)]
    pub seen_ms: u64,
    /// Why the core said its program was lost (`server_stop`, `host_shutdown`, …), when the app
    /// was open to hear it; reports after a reboot with the app closed have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_reason: Option<String>,
}

/// One terminal of this listing, as the ledger needs it.
pub struct Current<'a> {
    pub address: &'a str,
    pub created_ms: u64,
    pub argv: Vec<String>,
    /// The foreground process is a shell.
    pub shell_in_front: bool,
    /// No foreground process: the core lost the program and hasn't put a shell in yet. Nothing is
    /// concluded from such a listing except the core's reason.
    pub lost: Option<String>,
    /// The program as people see it (programs.json) and whether it is an agent.
    pub name: String,
    pub agent: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lost {
    pub address: String,
    pub name: String,
    pub agent: bool,
    pub reason: Option<String>,
}

/// A notice the app showed, kept so the person (or a test) can read what was reported and when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    pub at_ms: u64,
    pub title: String,
    pub body: String,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    terminals: BTreeMap<String, Seen>,
    /// The last notices shown, newest last (at most 20).
    #[serde(default)]
    pub notices: Vec<Shown>,
}

impl Ledger {
    fn path() -> PathBuf {
        crate::mods::app_dir().join("data").join("rea-programs.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Written whole, then moved into place, so a crash never leaves half a file.
    pub fn save(&self) {
        let path = Self::path();
        let Ok(text) = serde_json::to_string(self) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    pub fn record_notice(&mut self, title: &str, body: &str, at_ms: u64) {
        self.notices.push(Shown { at_ms, title: title.to_owned(), body: body.to_owned() });
        let extra = self.notices.len().saturating_sub(20);
        self.notices.drain(..extra);
    }

    /// Takes one listing of the app's terminals; returns the programs a recovery shell replaced
    /// since the last one, and whether the ledger changed (save it then).
    pub fn observe(&mut self, now: &[Current], now_ms: u64) -> (Vec<Lost>, bool) {
        let mut lost = Vec::new();
        let mut changed = false;
        for c in now {
            let prev = self.terminals.get(c.address);
            let same_terminal = prev.is_some_and(|p| p.created_ms == c.created_ms);
            // Lost, no shell yet: keep what ran there, note why, wait for the replacement.
            if let Some(reason) = &c.lost {
                if same_terminal && let Some(p) = self.terminals.get_mut(c.address) && p.lost_reason.as_ref() != Some(reason) {
                    p.lost_reason = Some(reason.clone());
                    changed = true;
                }
                continue;
            }
            let replaced = same_terminal && prev.is_some_and(|p| p.argv != c.argv) && c.shell_in_front;
            if replaced && let Some(name) = prev.and_then(|p| p.name.clone()) {
                lost.push(Lost { address: c.address.to_owned(), name, agent: prev.is_some_and(|p| p.agent), reason: prev.and_then(|p| p.lost_reason.clone()) });
            }
            let next = Seen {
                created_ms: c.created_ms,
                argv: c.argv.clone(),
                // What runs in front now: a shell in front means nothing a restart could take away.
                name: (!c.shell_in_front).then(|| c.name.clone()),
                agent: !c.shell_in_front && c.agent,
                seen_ms: now_ms,
                lost_reason: None,
            };
            let old = self.terminals.get(c.address);
            // `seen_ms` alone changes every listing: save for it only once a day.
            let differs = old.is_none_or(|o| (o.created_ms, &o.argv, &o.name, o.agent, &o.lost_reason) != (next.created_ms, &next.argv, &next.name, next.agent, &next.lost_reason));
            let stale = old.is_some_and(|o| now_ms.saturating_sub(o.seen_ms) > 24 * 3600 * 1000);
            if differs || stale {
                self.terminals.insert(c.address.to_owned(), next);
                changed = true;
            }
        }
        let before = self.terminals.len();
        self.terminals.retain(|_, s| now_ms.saturating_sub(s.seen_ms) < FORGET_MS);
        (lost, changed || self.terminals.len() != before)
    }
}

/// The ledger's view of a core record: only terminals the app placed (`herdr.space` label).
pub fn current<'a>(address: &'a str, rec: &Value) -> Option<Current<'a>> {
    rec.pointer("/labels/herdr.space").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let argv: Vec<String> = rec.get("argv")?.as_array()?.iter().filter_map(|a| a.as_str().map(str::to_owned)).collect();
    let created_ms = rec.get("created_ms").and_then(Value::as_u64)?;
    let front = rec.pointer("/foreground/name").and_then(Value::as_str);
    // The core's `lost` event drops the foreground and says why; `restarted` brings the shell.
    let lost = front.is_none().then(|| rec.get("reason").and_then(Value::as_str).filter(|r| !r.is_empty()).unwrap_or("lost").to_owned());
    let program = rec.get("program").cloned().unwrap_or(Value::Null);
    Some(Current {
        address,
        created_ms,
        argv,
        shell_in_front: front.is_some_and(crate::programs::is_shell),
        lost,
        name: program.get("name").and_then(Value::as_str).unwrap_or("A program").to_owned(),
        agent: program.get("known_agent") == Some(&Value::Bool(true)),
    })
}

/// The notice: what ended, where, and that nothing was re-run.
pub fn notice(lost: &[Lost], place: impl Fn(&str) -> Option<String>) -> (String, String) {
    let title = match lost {
        [one] => format!("{} ended", one.name),
        many => format!("{} programs ended", many.len()),
    };
    let items: Vec<String> = lost
        .iter()
        .take(4)
        .map(|l| match place(&l.address) {
            Some(p) => format!("{} in {p}", l.name),
            None => format!("{} ({})", l.name, l.address),
        })
        .collect();
    let more = if lost.len() > 4 { format!(" and {} more", lost.len() - 4) } else { String::new() };
    // One reason the core gave for all of them, else what can cause this.
    let first = lost.first().and_then(|l| l.reason.as_deref());
    let why = match first.filter(|r| lost.iter().all(|l| l.reason.as_deref() == Some(*r))) {
        Some("server_stop") => "herdr-core was stopped",
        // HERDR REA M06: name the OS that actually ended it.
        Some("host_shutdown") if cfg!(windows) => "Windows ended the session (signing out, restarting or shutting down)",
        Some("host_shutdown") => "the computer ended the session (logging out, restarting or shutting down)",
        Some("holder_lost") => "the process holding it ended unexpectedly",
        Some("signaled") => "it was killed by a signal",
        Some("stopped_by_restart") => "herdr-core restarted and nothing ran it any more",
        _ => "herdr-core restarted (a reboot, signing out, or the core being stopped)",
    };
    let body = format!("{}{more}: {why}. A shell is open in the same folder; nothing was run again.", items.join(", "));
    (title, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cur<'a>(address: &'a str, created: u64, argv: &[&str], shell: bool, name: &str, agent: bool) -> Current<'a> {
        Current { address, created_ms: created, argv: argv.iter().map(|s| s.to_string()).collect(), shell_in_front: shell, lost: None, name: name.into(), agent }
    }
    fn lost_now<'a>(address: &'a str, created: u64, argv: &[&str], reason: &str) -> Current<'a> {
        Current { lost: Some(reason.into()), ..cur(address, created, argv, false, "?", false) }
    }

    // The window was open: `lost` (no foreground, a reason) came before `restarted` (the shell).
    // M05's first build read "no foreground" as "a shell" and forgot the program in between.
    #[test]
    fn a_live_restart_keeps_the_program_through_the_lost_state_and_says_why() {
        let mut l = Ledger::default();
        l.observe(&[cur("t9", 7, PING, false, "PING", false)], 1);
        assert_eq!(l.observe(&[lost_now("t9", 7, PING, "server_stop")], 2).0, vec![]);
        let (lost, _) = l.observe(&[cur("t9", 7, RECOVERY, true, "pwsh", false)], 3);
        assert_eq!(lost, vec![Lost { address: "t9".into(), name: "PING".into(), agent: false, reason: Some("server_stop".into()) }]);
        let (_, body) = notice(&lost, |_| Some("m05-ping-3".into()));
        assert_eq!(body, "PING in m05-ping-3: herdr-core was stopped. A shell is open in the same folder; nothing was run again.");
    }

    #[test]
    fn mixed_or_unknown_reasons_name_every_possible_cause() {
        let a = Lost { address: "t1".into(), name: "a".into(), agent: false, reason: Some("server_stop".into()) };
        let b = Lost { address: "t2".into(), name: "b".into(), agent: false, reason: None };
        assert!(notice(&[a.clone(), b], |_| None).1.contains("a reboot, signing out, or the core being stopped"));
        let w = Lost { reason: Some("host_shutdown".into()), ..a };
        let body = notice(&[w], |_| None).1;
        if cfg!(windows) {
            assert!(body.contains("Windows ended the session"));
        } else {
            // HERDR REA M06: never "Windows" on Linux.
            assert!(body.contains("the computer ended the session") && !body.contains("Windows"), "{body}");
        }
    }
    const PING: &[&str] = &["pwsh.exe", "-NoExit", "-Command", "& 'ping' '-t' '127.0.0.1'"];
    const CLAUDE: &[&str] = &["pwsh.exe", "-NoExit", "-Command", "& 'claude' 'task'"];
    const RECOVERY: &[&str] = &["pwsh.exe", "-NoExit", "-Command", "$global:__hc_prompt = $function:prompt; ..."];

    #[test]
    fn a_program_replaced_by_the_recovery_shell_is_reported_once() {
        let mut l = Ledger::default();
        assert_eq!(l.observe(&[cur("t3", 100, CLAUDE, false, "Claude Code", true)], 1).0, vec![]);
        let (lost, changed) = l.observe(&[cur("t3", 100, RECOVERY, true, "pwsh", false)], 2);
        assert!(changed);
        assert_eq!(lost, vec![Lost { address: "t3".into(), name: "Claude Code".into(), agent: true, reason: None }]);
        assert_eq!(l.observe(&[cur("t3", 100, RECOVERY, true, "pwsh", false)], 3).0, vec![], "only once");
    }

    #[test]
    fn exiting_normally_new_terminals_and_plain_shells_are_not_losses() {
        let mut l = Ledger::default();
        l.observe(&[cur("t1", 1, CLAUDE, false, "Claude Code", true), cur("t2", 2, RECOVERY, true, "pwsh", false)], 1);
        // Claude exits by itself: its launcher shell is in front, same argv.
        assert_eq!(l.observe(&[cur("t1", 1, CLAUDE, true, "Claude Code", true)], 2).0, vec![]);
        // A shell that only ever was a shell comes back as a recovery shell: nothing ran there.
        assert_eq!(l.observe(&[cur("t2", 2, CLAUDE, true, "pwsh", false)], 3).0, vec![]);
        // The address is reused by a new terminal (new creation time).
        assert_eq!(l.observe(&[cur("t1", 9, RECOVERY, true, "pwsh", false)], 4).0, vec![]);
    }

    #[test]
    fn an_agent_that_had_already_exited_is_not_blamed_on_the_restart() {
        // It ended on its own (its shell in front) before the restart: the restart took nothing.
        let mut l = Ledger::default();
        l.observe(&[cur("t1", 1, CLAUDE, false, "Claude Code", true)], 1);
        l.observe(&[cur("t1", 1, CLAUDE, true, "Claude Code", true)], 2);
        assert_eq!(l.observe(&[cur("t1", 1, RECOVERY, true, "pwsh", false)], 3).0, vec![]);
    }

    #[test]
    fn it_survives_a_save_and_forgets_terminals_gone_for_a_month() {
        let mut l = Ledger::default();
        l.observe(&[cur("vps/t7", 5, CLAUDE, false, "Codex", true)], 10);
        let back: Ledger = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        let mut back = back;
        assert_eq!(back.observe(&[cur("vps/t7", 5, RECOVERY, true, "zsh", false)], 20).0.len(), 1);
        let (_, changed) = back.observe(&[], 20 + FORGET_MS);
        assert!(changed);
        assert!(back.terminals.is_empty());
    }

    #[test]
    fn shown_notices_are_kept_newest_last_at_most_twenty() {
        let mut l = Ledger::default();
        for i in 0..25 {
            l.record_notice(&format!("n{i}"), "b", i);
        }
        assert_eq!(l.notices.len(), 20);
        assert_eq!((l.notices[0].title.as_str(), l.notices[19].title.as_str()), ("n5", "n24"));
    }

    #[test]
    fn only_terminals_the_app_placed_count() {
        let rec = serde_json::json!({ "argv": ["pwsh.exe"], "created_ms": 1, "foreground": { "name": "pwsh.exe" }, "program": { "name": "pwsh" } });
        assert!(current("t1", &rec).is_none());
        let mut ours = rec.clone();
        ours["labels"] = serde_json::json!({ "herdr.space": "s1" });
        let c = current("t1", &ours).unwrap();
        assert!(c.shell_in_front && c.lost.is_none() && !c.agent && c.created_ms == 1);
        let mut gone = ours.clone();
        gone.as_object_mut().unwrap().remove("foreground");
        gone["reason"] = serde_json::json!("host_shutdown");
        assert_eq!(current("t1", &gone).unwrap().lost.as_deref(), Some("host_shutdown"));
    }

    #[test]
    fn the_notice_names_what_ended_and_says_nothing_was_rerun() {
        let one = [Lost { address: "t3".into(), name: "Claude Code".into(), agent: true, reason: None }];
        let (title, body) = notice(&one, |_| Some("space app".into()));
        assert_eq!(title, "Claude Code ended");
        assert!(body.starts_with("Claude Code in space app: herdr-core restarted"));
        assert!(body.contains("nothing was run again"));
        let many: Vec<Lost> = (0..6).map(|i| Lost { address: format!("t{i}"), name: "npm".into(), agent: false, reason: None }).collect();
        let (title, body) = notice(&many, |_| None);
        assert_eq!(title, "6 programs ended");
        assert!(body.contains("npm (t0)") && body.contains(" and 2 more"));
    }
}
