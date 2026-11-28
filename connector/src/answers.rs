//! Needs You answers (contract decision 18 / ADR-18, connector_protocol `agent.answer`, threat
//! TM-24; M08 slice S11).
//!
//! An answer is one key sequence for one blocked prompt, written once on the asking client's own
//! control stream, and only through a **verified adapter**: an entry of [`registry`], matched on
//! the OSC 7501 `app` and blocked `kind` (and version range `*`: herdr-core 0.1.22 reports no
//! program version, see [`rea_protocol::wire_connector::Adapter`]). Nothing is ever read from the
//! screen.
//!
//! - Release builds ship the registry **empty**: every answer is refused (`capability_disabled`)
//!   and the hello lists no adapters, so the Hub never offers Approve/Deny.
//! - Under the cargo feature `test-adapters` it holds only the deterministic fake agent
//!   (`scripts/m08/fake-agent.mjs`, app [`FAKE_AGENT_APP`]): `y` approves, `n` denies.
//! - There is no "Always" action anywhere ([`AnswerAction`] is approve or deny).
//!
//! The checks, all right before the write ([`answer`]): the terminal is local (no `machine`) and
//! live, its status is `blocked` with exactly the `turn` and `status_ms` the person saw (else
//! `stale_prompt`), an adapter of this build matches it (else `capability_disabled`: nothing here
//! may answer that agent), (client, Hub session, epoch) is the current `rea.control` entry in the
//! arbiter's view ([`crate::leases::View::current`], else `not_holder`), `stream_id` is that
//! client's own control stream on that terminal, opened at that epoch and holding now
//! ([`Streams::answer_channel`], else `not_holder`), the person's policy **as it is now** still
//! allows answers (remote access, `agent_answer`, `control`; the session online: else
//! `capability_disabled`), the op is still at least [`KEY_MARGIN`] before its deadline (else
//! `expired`), and this prompt (core, address, turn, status_ms) was not answered before by this
//! connector (else `stale_prompt`: one answer per prompt, whichever client or op_id asks again,
//! also after a restart: [`Answered`] is kept in `connector/answered.json` and written before the
//! key is). The op passed the gate first: capabilities `agent_answer` and `control`, a fresh
//! `issued_at` (15 s) and a new op_id (a replay gets `duplicate` with the first reply and is never
//! written twice). Answers are never queued: a refusal writes nothing, and nothing is kept for
//! later; a key is never handed to the core after the op's deadline, when the Hub may already have
//! told the person its outcome is unknown (review S11 round 3).

use crate::core_link::{CoreApi, CoreMethod, LocalCore};
use crate::leases::Gate;
use crate::paths::{self, Home};
use crate::streams::Streams;
use rea_protocol::hc;
use rea_protocol::wire_connector::{
    Adapter, AgentAnswerParams, AnswerAction, AnswerSent, Capabilities, ClientRef, ErrorBody, ErrorCode, LocalPolicy, Op, Policy, Status, TerminalFacts, allowed_by,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The fake agent's OSC 7501 `app` (scripts/m08/fake-agent.mjs).
pub const FAKE_AGENT_APP: &str = "rea-fake-agent";

/// A key is handed to the core no later than this long before the op's deadline (when the link
/// tells the Hub the outcome is unknown): the definite reply then reaches the link first. The
/// Hub's own wait is the op timeout + 2 s, so a request may spend up to 5 s on the way to this
/// connector before a late key could cross the Hub's "unknown" (review S11 round 3).
pub const KEY_MARGIN: Duration = Duration::from_secs(3);

/// One verified adapter: the 7501 app and blocked kinds it answers, and the bytes of each answer.
#[derive(Debug)]
pub struct AdapterSpec {
    pub app: &'static str,
    pub kinds: &'static [&'static str],
    pub approve: &'static [u8],
    pub deny: &'static [u8],
}

impl AdapterSpec {
    pub fn bytes(&self, a: AnswerAction) -> &'static [u8] {
        match a {
            AnswerAction::Approve => self.approve,
            AnswerAction::Deny => self.deny,
        }
    }

    fn wire(&self) -> Adapter {
        Adapter { app: self.app.to_owned(), versions: "*".to_owned(), kinds: self.kinds.iter().map(|k| (*k).to_owned()).collect() }
    }
}

#[cfg(feature = "test-adapters")]
const REGISTRY: &[AdapterSpec] = &[AdapterSpec { app: FAKE_AGENT_APP, kinds: &["permission", "question"], approve: b"y", deny: b"n" }];

/// Release builds: no verified adapter for any real provider (decision 18).
#[cfg(not(feature = "test-adapters"))]
const REGISTRY: &[AdapterSpec] = &[];

/// The verified adapters of this build (empty in release builds).
pub fn registry() -> &'static [AdapterSpec] {
    REGISTRY
}

/// The adapters as the hello lists them.
pub fn adapters() -> Vec<Adapter> {
    registry().iter().map(AdapterSpec::wire).collect()
}

/// The adapter that answers this 7501 report, if any.
pub fn find(status: Option<&Status>) -> Option<&'static AdapterSpec> {
    let s = status?;
    registry().iter().find(|a| a.wire().matches(s))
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
        _ => err(ErrorCode::Internal, rea_protocol::sanitize::msg(&format!("{e:#}"))),
    }
}

/// One answered prompt: the core, the terminal, and the prompt's (turn, status_ms).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prompt {
    pub core: String,
    pub address: String,
    pub turn: u64,
    pub status_ms: u64,
}

/// The prompts kept, newest last.
pub const ANSWERED_MAX: usize = 1024;
/// The file is read up to this size (1024 prompts are about 120 KiB).
const ANSWERED_FILE_MAX: u64 = 1 << 20;

/// The prompts this connector answered (one answer per prompt, whoever asks again). Kept in
/// `connector/answered.json` (mode 0600, written atomically) and written **before** the key goes
/// to the core, so a connector that crashes, updates or restarts while the agent still waits on
/// the same prompt cannot answer it a second time (review S11; the Hub's op_log only dedupes an
/// op_id). One per daemon, shared by its sessions.
///
/// A claim reserves the prompt in memory at once (so a concurrent claim of it gets `false`), then
/// writes the file off the async workers ([`tokio::task::spawn_blocking`], one write at a time):
/// the disk sync never blocks one of the runtime's two workers (review S11 round 2). A claim that
/// ends in a refusal before the key ([`Answered::release`]) is given back: no key went out for
/// that prompt, so it is not "answered" (review S11 round 3).
///
/// It also follows the person's policy as the online session has it ([`Answered::set_live`]): an
/// answer is checked against it again right before the key, since the gate's check is from when
/// the op arrived (review S11 round 3).
#[derive(Debug)]
pub struct Answered {
    path: Option<PathBuf>,
    set: Mutex<VecDeque<Prompt>>,
    /// One file write at a time (each writes the whole list as it is then).
    write: tokio::sync::Mutex<()>,
    /// (remote access, capabilities) of the online session's policy; None while no session is
    /// online (nothing is answered then).
    live: Mutex<Option<(bool, Capabilities)>>,
}

impl Answered {
    /// The record of this home (an unreadable file starts empty and is rewritten on the next answer).
    pub fn open(home: &Home) -> Answered {
        let path = home.answered_json();
        let list: Vec<Prompt> = paths::read_json(&path, ANSWERED_FILE_MAX).ok().flatten().unwrap_or_default();
        let skip = list.len().saturating_sub(ANSWERED_MAX);
        Answered { path: Some(path), set: Mutex::new(list.into_iter().skip(skip).collect()), write: tokio::sync::Mutex::new(()), live: Mutex::new(None) }
    }

    /// In memory only (unit tests).
    pub fn in_memory() -> Answered {
        Answered { path: None, set: Mutex::new(VecDeque::new()), write: tokio::sync::Mutex::new(()), live: Mutex::new(None) }
    }

    fn list(&self) -> std::sync::MutexGuard<'_, VecDeque<Prompt>> {
        self.set.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The online session's policy, each time it changes (`None`: the session ended).
    pub fn set_live(&self, policy: Option<&LocalPolicy>) {
        *self.live.lock().unwrap_or_else(|e| e.into_inner()) = policy.map(|p| (p.remote_access, p.capabilities));
    }

    /// The policy as it is now still allows this answer: the gate's own rule ([`allowed_by`]:
    /// remote access, `agent_answer` and `control`), with a session online.
    // ErrorBody is the op's wire error, returned as it is (as streams.rs does).
    #[allow(clippy::result_large_err)]
    pub fn allows(&self, p: &AgentAnswerParams) -> Result<(), ErrorBody> {
        let live = *self.live.lock().unwrap_or_else(|e| e.into_inner());
        let Some((remote_access, capabilities)) = live else {
            return Err(err(ErrorCode::CapabilityDisabled, "this machine is not online with the Hub now; nothing was sent"));
        };
        let policy = Policy { remote_access, capabilities, roots: Vec::new(), start_roots: Vec::new(), read_only: Default::default() };
        allowed_by(&policy, &Op::AgentAnswer(p.clone())).map_err(|e| err(e.code, format!("{} now; nothing was sent", e.message)))
    }

    /// Writes the whole list as it is when this write's turn comes (one write at a time).
    async fn persist(&self) -> Result<(), String> {
        let Some(path) = self.path.clone() else { return Ok(()) };
        let _one = self.write.lock().await;
        let now: Vec<Prompt> = self.list().iter().cloned().collect();
        match tokio::task::spawn_blocking(move || paths::write_json(&path, &now)).await {
            Ok(r) => r.map_err(|e| format!("{e:#}")),
            Err(e) => Err(format!("the write did not finish: {e}")),
        }
    }

    /// Claims `prompt` for its one answer: Ok(false) when it was answered (or claimed) already, Err
    /// when the claim could not be recorded (then it is released and nothing may be sent).
    pub async fn claim(&self, prompt: Prompt) -> Result<bool, String> {
        {
            let mut a = self.list();
            if a.contains(&prompt) {
                return Ok(false);
            }
            a.push_back(prompt.clone());
            while a.len() > ANSWERED_MAX {
                a.pop_front();
            }
        }
        if let Err(e) = self.persist().await {
            self.list().retain(|p| p != &prompt);
            return Err(e);
        }
        Ok(true)
    }

    /// Gives back a claim whose answer was refused before its key went to the core: the prompt
    /// can be answered again, as if it was never claimed. The memory at once (a retry right after
    /// the refusal finds it free); the file is rewritten in the background (a rewrite that fails
    /// or never runs leaves the prompt claimed on disk: the safe side). Never called once the key
    /// was handed over. The handle is for tests; nothing waits for it.
    pub fn release(self: &Arc<Self>, prompt: &Prompt) -> Option<tokio::task::JoinHandle<()>> {
        self.list().retain(|p| p != prompt);
        self.path.as_ref()?;
        let me = self.clone();
        Some(tokio::spawn(async move {
            if let Err(e) = me.persist().await {
                crate::warn!("a refused answer's prompt stays recorded as answered: {e}");
            }
        }))
    }
}

/// What an answer goes through: the core channel of the holder's own control stream, and the
/// adapter that answers the prompt.
// ErrorBody is the op's wire error, returned as it is (as streams.rs does).
#[allow(clippy::result_large_err)]
fn check(rec: &serde_json::Value, streams: &Streams, gate: &dyn Gate, p: &AgentAnswerParams, client: &ClientRef) -> Result<(u32, &'static AdapterSpec), ErrorBody> {
    let Some(facts) = TerminalFacts::from_core(rec).filter(|f| f.address == p.address) else {
        return Err(err(ErrorCode::NotFound, "no such terminal"));
    };
    let blocked = facts.state == "live" && facts.status.as_ref().is_some_and(|s| s.state == "blocked");
    if !blocked || facts.turn != p.turn || facts.status_ms != Some(p.status_ms) {
        return Err(err(ErrorCode::StalePrompt, "the prompt changed: look at the terminal again; nothing was sent"));
    }
    let Some(adapter) = find(facts.status.as_ref()) else {
        return Err(err(ErrorCode::CapabilityDisabled, "no verified adapter answers this agent here: answer it in its terminal"));
    };
    if !gate.view().current(&p.address, &client.client_id, &client.session, p.epoch) {
        return Err(err(ErrorCode::NotHolder, "only the client in control answers: take control first"));
    }
    let Some(channel) = streams.answer_channel(p.stream_id, &client.client_id, &client.session, &p.address, p.epoch) else {
        return Err(err(ErrorCode::NotHolder, "the answer goes only through your own control stream of this terminal: open it in control"));
    };
    Ok((channel, adapter))
}

fn too_late() -> ErrorBody {
    err(ErrorCode::Expired, "the answer could not be handed over in time, so it was not sent: look at the terminal before answering again")
}

/// terminal.get, within what is left until `key_by` (never the core's default 15 s): a read that
/// ends after it is `expired`.
// ErrorBody is the op's wire error, returned as it is (as streams.rs does).
#[allow(clippy::result_large_err)]
async fn read<C: CoreApi>(core: &LocalCore<C>, address: &str, key_by: Instant) -> Result<Value, ErrorBody> {
    let left = key_by.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(too_late());
    }
    match core.call_with(CoreMethod::TerminalGet, json!({"terminal": address}), left).await {
        Ok(rec) => Ok(rec),
        Err(_) if Instant::now() >= key_by => Err(too_late()),
        Err(e) => Err(core_err(e)),
    }
}

/// The checks right before the key: [`check`], the policy as it is now, and the deadline (last,
/// nearest the key).
// ErrorBody is the op's wire error, returned as it is (as streams.rs does).
#[allow(clippy::result_large_err)]
fn last_check(rec: &Value, streams: &Streams, gate: &dyn Gate, answered: &Answered, p: &AgentAnswerParams, client: &ClientRef, key_by: Instant) -> Result<(u32, &'static AdapterSpec), ErrorBody> {
    let ok = check(rec, streams, gate, p, client)?;
    answered.allows(p)?;
    if Instant::now() >= key_by {
        return Err(too_late());
    }
    Ok(ok)
}

/// Checks everything (see the module doc) and writes the adapter's bytes once. `deadline` is when
/// the link tells the Hub this op's outcome is unknown; the key goes no later than [`KEY_MARGIN`]
/// before it.
///
/// Review S11 round 2: the checks run again after the claim, right before the key. The claim may
/// wait for a disk sync, and ops run concurrently: a lease take, a stream close or a new prompt
/// can land meanwhile, and the key would then go on a demoted stream, nowhere, or to a newer
/// prompt. A core link that ended while the key was handed over answers `outcome_unknown` (the
/// key may or may not have gone out), never `sent`.
///
/// Review S11 round 3: the last checks also take the person's policy as it is now (turning
/// answers off stops an answer already on its way) and the op's deadline (both terminal.get calls
/// are bounded by it too), so a key is never written after the Hub may have said "outcome
/// unknown". A refusal after the claim and before the key gives the claim back
/// ([`Answered::release`]): nothing was sent, so that prompt can still be answered (by the new
/// holder after a take, after a brief core error, after a late op). Only a key handed to the core
/// keeps its claim, `outcome_unknown` included.
pub async fn answer<C: CoreApi>(core: &LocalCore<C>, streams: Option<&Streams>, gate: Option<&dyn Gate>, answered: &Arc<Answered>, p: &AgentAnswerParams, client: &ClientRef, deadline: Instant) -> Result<AnswerSent, ErrorBody> {
    let (Some(streams), Some(gate)) = (streams, gate) else {
        return Err(err(ErrorCode::Internal, "answers need a live session with a lease arbiter"));
    };
    let key_by = deadline.checked_sub(KEY_MARGIN).unwrap_or(deadline);
    let rec = read(core, &p.address, key_by).await?;
    last_check(&rec, streams, gate, answered, p, client, key_by)?;
    let prompt = Prompt { core: core.core_id(), address: p.address.clone(), turn: p.turn, status_ms: p.status_ms };
    match answered.claim(prompt.clone()).await {
        Ok(true) => {}
        Ok(false) => return Err(err(ErrorCode::StalePrompt, "this prompt was answered already (or an answer to it is on its way); nothing more was sent")),
        Err(e) => return Err(err(ErrorCode::Internal, format!("the answer could not be recorded, so it was not sent: {}", rea_protocol::sanitize::msg(&e)))),
    }
    // Everything again, as it is now; nothing awaits between these checks and the key.
    let last = match read(core, &p.address, key_by).await {
        Ok(rec) => last_check(&rec, streams, gate, answered, p, client, key_by),
        Err(e) => Err(e),
    };
    let (channel, adapter) = match last {
        Ok(x) => x,
        Err(e) => {
            let _ = answered.release(&prompt);
            return Err(e);
        }
    };
    core.input(channel, adapter.bytes(p.action)).await;
    if !core.alive() {
        return Err(err(ErrorCode::OutcomeUnknown, "the link to the core ended while the answer was handed over: look at the terminal before answering again"));
    }
    Ok(AnswerSent { sent: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(state: &str, kind: Option<&str>, app: &str) -> Status {
        Status { state: state.into(), kind: kind.map(Into::into), app: Some(app.into()), msg: None, title: None, progress: None }
    }

    /// Decision 18: release builds answer nothing; the fake agent's adapter exists only under
    /// `test-adapters`, and never for a real provider.
    #[test]
    fn the_registry_is_empty_unless_test_adapters() {
        let blocked = st("blocked", Some("permission"), FAKE_AGENT_APP);
        if cfg!(feature = "test-adapters") {
            assert_eq!(adapters().len(), 1);
            assert_eq!(adapters()[0].app, FAKE_AGENT_APP);
            let a = find(Some(&blocked)).expect("the fake agent's adapter");
            assert_eq!((a.bytes(AnswerAction::Approve), a.bytes(AnswerAction::Deny)), (&b"y"[..], &b"n"[..]));
            assert!(find(Some(&st("blocked", Some("auth"), FAKE_AGENT_APP))).is_none(), "auth is not one of its kinds");
        } else {
            assert!(registry().is_empty() && adapters().is_empty());
            assert!(find(Some(&blocked)).is_none());
        }
        for real in ["claude", "codex", "opencode", "gemini", "claude-code"] {
            assert!(find(Some(&st("blocked", Some("permission"), real))).is_none(), "{real}");
        }
        assert!(find(Some(&st("done", None, FAKE_AGENT_APP))).is_none());
    }

    fn prompt(core: &str, address: &str, turn: u64, status_ms: u64) -> Prompt {
        Prompt { core: core.into(), address: address.into(), turn, status_ms }
    }

    /// One answer per prompt (core, address, turn, status_ms), whoever asks again.
    #[tokio::test]
    async fn a_prompt_is_claimed_once() {
        let a = Answered::in_memory();
        assert_eq!(a.claim(prompt("c1", "t9", 4, 1_795_000_000_001)).await, Ok(true));
        assert_eq!(a.claim(prompt("c1", "t9", 4, 1_795_000_000_001)).await, Ok(false));
        assert_eq!(a.claim(prompt("c1", "t9", 5, 1_795_000_000_002)).await, Ok(true), "the next prompt of the same terminal");
        assert_eq!(a.claim(prompt("c1", "t8", 4, 1_795_000_000_001)).await, Ok(true));
        assert_eq!(a.claim(prompt("c2", "t9", 4, 1_795_000_000_001)).await, Ok(true), "another core");
    }

    /// Review S11 round 3: a claim given back (its answer was refused before the key) frees the
    /// prompt at once, in memory and then in the file; a release of a prompt never claimed
    /// changes nothing.
    #[tokio::test]
    async fn a_released_prompt_can_be_answered_again() {
        let dir = std::env::temp_dir().join(format!("rea-conn-released-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = Home::resolve(Some(&dir));
        home.ensure().unwrap();
        let a = Arc::new(Answered::open(&home));
        let (one, two) = (prompt("c1", "t2", 3, 1_795_200_000_001), prompt("c1", "t2", 4, 1_795_200_000_002));
        assert_eq!(a.claim(one.clone()).await, Ok(true));
        assert_eq!(a.claim(two.clone()).await, Ok(true));
        let file = || paths::read_json::<Vec<Prompt>>(&home.answered_json(), ANSWERED_FILE_MAX).unwrap().unwrap();
        assert_eq!(file(), vec![one.clone(), two.clone()]);
        let written = a.release(&one).expect("a file-backed record rewrites its file");
        // Free in memory before the file write: a retry right after the refusal is not refused.
        assert_eq!(a.claim(one.clone()).await, Ok(true), "claimed again");
        written.await.unwrap();
        assert_eq!(a.claim(one.clone()).await, Ok(false), "and then answered once only");
        let _ = a.release(&one).unwrap().await;
        assert_eq!(file(), vec![two.clone()], "the file follows the release");
        let _ = a.release(&prompt("c1", "t9", 1, 1)).unwrap().await;
        assert_eq!(file(), vec![two.clone()]);
        assert_eq!(Answered::open(&home).claim(one).await, Ok(true), "not answered after a restart either");
        let m = Arc::new(Answered::in_memory());
        assert_eq!(m.claim(two.clone()).await, Ok(true));
        assert!(m.release(&two).is_none(), "nothing to write");
        assert_eq!(m.claim(two).await, Ok(true));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn params() -> AgentAnswerParams {
        serde_json::from_value(json!({"address": "t2", "turn": 3, "status_ms": 1, "action": "approve", "epoch": 1, "stream_id": 7})).unwrap()
    }

    /// Review S11 round 3: the answer follows the person's policy as it is now (the gate's rule:
    /// remote access, `agent_answer` and `control`), and nothing is answered with no session online.
    #[test]
    fn answers_follow_the_live_policy() {
        let a = Answered::in_memory();
        let code = |a: &Answered| a.allows(&params()).err().map(|e| e.code);
        assert_eq!(code(&a), Some(ErrorCode::CapabilityDisabled), "no session online yet");
        let mut p = LocalPolicy::default();
        p.capabilities.control = true;
        p.capabilities.agent_answer = true;
        a.set_live(Some(&p));
        assert_eq!(code(&a), None);
        let offs: [fn(&mut LocalPolicy); 3] = [|p| p.capabilities.agent_answer = false, |p| p.capabilities.control = false, |p| p.remote_access = false];
        for off in offs {
            let mut q = p.clone();
            off(&mut q);
            a.set_live(Some(&q));
            assert_eq!(code(&a), Some(ErrorCode::CapabilityDisabled), "{q:?}");
        }
        a.set_live(Some(&p));
        assert_eq!(code(&a), None);
        a.set_live(None);
        assert_eq!(code(&a), Some(ErrorCode::CapabilityDisabled), "the session ended");
    }

    /// Review S11: the record outlives the process. A connector started again on the same home
    /// refuses a prompt it answered before; the file is private, bounded, and a claim that
    /// cannot be written is refused (nothing may be sent then).
    #[tokio::test]
    async fn answered_prompts_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("rea-conn-answered-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = Home::resolve(Some(&dir));
        home.ensure().unwrap();
        let first = Answered::open(&home);
        assert_eq!(first.claim(prompt("c1", "t2", 3, 1_795_100_000_101)).await, Ok(true));
        drop(first);
        let again = Answered::open(&home);
        assert_eq!(again.claim(prompt("c1", "t2", 3, 1_795_100_000_101)).await, Ok(false), "answered before the restart");
        assert_eq!(again.claim(prompt("c1", "t2", 3, 1_795_100_000_150)).await, Ok(true), "a new prompt");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(home.answered_json()).unwrap().permissions().mode() & 0o777, 0o600);
        }
        for i in 0..ANSWERED_MAX as u64 + 5 {
            assert_eq!(again.claim(prompt("c1", "t3", i, 1)).await, Ok(true));
        }
        let kept: Vec<Prompt> = paths::read_json(&home.answered_json(), ANSWERED_FILE_MAX).unwrap().unwrap();
        assert_eq!(kept.len(), ANSWERED_MAX, "bounded");
        assert_eq!(kept.last(), Some(&prompt("c1", "t3", ANSWERED_MAX as u64 + 4, 1)));
        // A record that cannot be written: refused, and not taken as answered either.
        std::fs::remove_dir_all(&home.dir).unwrap();
        assert!(again.claim(prompt("c1", "t4", 1, 1)).await.is_err());
        std::fs::create_dir_all(&home.dir).unwrap();
        assert_eq!(again.claim(prompt("c1", "t4", 1, 1)).await, Ok(true));
        let _ = std::fs::remove_dir_all(dir);
    }
}
