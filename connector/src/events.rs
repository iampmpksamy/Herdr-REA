//! Event projection and pacing (contract connector_protocol "CONNECTOR → HUB, UNSOLICITED"):
//!
//! - core events are classified and sanitized by `rea_protocol::wire_connector::project_event`
//!   (other machines' events, '/' addresses and unknown kinds are dropped there);
//! - `title`, `size` and `foreground` are coalesced to at most 4 per second per terminal and
//!   kind (the latest value wins); every other kind goes at once, after any pending coalesced
//!   event of the same terminal so order per terminal is kept;
//! - doc events for `herdr-app` and `rea.control` are forwarded 100 ms after the last one for
//!   that name, re-read with doc.get (a burst of desktop writes costs one 900 KiB read, spike i);
//! - outbound events are paced under the Hub's per-link limit (300 messages per second, burst
//!   2000): when the budget runs out, pending events are dropped and a `missed` snapshot follows
//!   once the budget has refilled. Replies, snapshots and documents are never dropped.

use rea_protocol::limits;
use rea_protocol::wire_connector::{Ev, EvKind};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

pub const COALESCE_WINDOW: Duration = Duration::from_millis(1000 / limits::COALESCE_PER_SEC as u64);
pub const DOC_DELAY: Duration = Duration::from_millis(limits::DOC_FORWARD_DELAY_MS);
/// Terminals tracked by the coalescer at most (a storm of new addresses cannot grow it further).
const MAX_TRACKED: usize = 10_000;

#[derive(Debug)]
struct Slot {
    last: BTreeMap<u8, Instant>,
    pending: BTreeMap<u8, Ev>,
}

/// A stable order of the coalesced kinds (EvKind has no Ord).
fn key(k: EvKind) -> u8 {
    match k {
        EvKind::Title => 0,
        EvKind::Size => 1,
        EvKind::Foreground => 2,
        _ => 3,
    }
}

/// Coalesces title/size/foreground per terminal and kind.
#[derive(Debug, Default)]
pub struct Coalescer {
    slots: HashMap<String, Slot>,
}

impl Coalescer {
    /// What to send now for one projected event (in order).
    pub fn push(&mut self, ev: Ev, now: Instant) -> Vec<Ev> {
        if !ev.kind.coalesced() {
            // Flush what is pending for this terminal first, so its order holds.
            let mut out = match self.slots.get_mut(&ev.address) {
                Some(s) => std::mem::take(&mut s.pending).into_values().collect(),
                None => Vec::new(),
            };
            if matches!(ev.kind, EvKind::Removed) {
                self.slots.remove(&ev.address);
            }
            out.push(ev);
            return out;
        }
        if !self.slots.contains_key(&ev.address) && self.slots.len() >= MAX_TRACKED {
            // Forget idle terminals before tracking a new one.
            self.slots.retain(|_, s| !s.pending.is_empty());
            if self.slots.len() >= MAX_TRACKED {
                return Vec::new();
            }
        }
        let slot = self.slots.entry(ev.address.clone()).or_insert_with(|| Slot { last: BTreeMap::new(), pending: BTreeMap::new() });
        let k = key(ev.kind);
        let due = slot.last.get(&k).is_none_or(|t| now.duration_since(*t) >= COALESCE_WINDOW);
        if due && !slot.pending.contains_key(&k) {
            slot.last.insert(k, now);
            vec![ev]
        } else {
            slot.pending.insert(k, ev);
            Vec::new()
        }
    }

    /// Pending events whose window has passed.
    pub fn due(&mut self, now: Instant) -> Vec<Ev> {
        let mut out = Vec::new();
        for slot in self.slots.values_mut() {
            let ready: Vec<u8> = slot.pending.keys().copied().filter(|k| slot.last.get(k).is_none_or(|t| now.duration_since(*t) >= COALESCE_WINDOW)).collect();
            for k in ready {
                if let Some(ev) = slot.pending.remove(&k) {
                    slot.last.insert(k, now);
                    out.push(ev);
                }
            }
        }
        out
    }

    /// Drops everything pending (a `missed` snapshot replaces it).
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    pub fn pending(&self) -> usize {
        self.slots.values().map(|s| s.pending.len()).sum()
    }
}

/// A document that keeps changing is still re-read at least this often (no starvation).
pub const DOC_MAX_WAIT: Duration = Duration::from_millis(1000);

/// Debounces doc events: each name is re-read [`DOC_DELAY`] after its last event, and at most
/// [`DOC_MAX_WAIT`] after the first unforwarded one.
#[derive(Debug, Default)]
pub struct DocDebounce {
    /// name → (first unforwarded event, due).
    due: BTreeMap<String, (Instant, Instant)>,
}

impl DocDebounce {
    pub fn touch(&mut self, name: &str, now: Instant) {
        let first = self.due.get(name).map_or(now, |(f, _)| *f);
        self.due.insert(name.to_owned(), (first, (now + DOC_DELAY).min(first + DOC_MAX_WAIT)));
    }

    /// Names whose quiet period ended (or that waited [`DOC_MAX_WAIT`]).
    pub fn ready(&mut self, now: Instant) -> Vec<String> {
        let names: Vec<String> = self.due.iter().filter(|(_, (_, t))| *t <= now).map(|(n, _)| n.clone()).collect();
        for n in &names {
            self.due.remove(n);
        }
        names
    }

    pub fn next_due(&self) -> Option<Instant> {
        self.due.values().map(|(_, t)| *t).min()
    }

    pub fn clear(&mut self) {
        self.due.clear();
    }
}

/// A token bucket over outbound messages (the Hub's 300 per second, burst 2000).
#[derive(Debug)]
pub struct Pacer {
    tokens: f64,
    last: Instant,
    rate: f64,
    burst: f64,
    /// Events were dropped; a `missed` snapshot is owed.
    pub owed: bool,
}

impl Pacer {
    pub fn new(now: Instant) -> Pacer {
        Pacer::with(now, f64::from(limits::MSGS_PER_SEC), f64::from(limits::MSGS_BURST))
    }

    pub fn with(now: Instant, rate: f64, burst: f64) -> Pacer {
        // A margin under the Hub's limit: the Hub counts our replies and pings as well.
        Pacer { tokens: burst * 0.9, last: now, rate: rate * 0.9, burst: burst * 0.9, owed: false }
    }

    fn refill(&mut self, now: Instant) {
        let dt = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + dt * self.rate).min(self.burst);
    }

    /// An event may go (it takes a token); otherwise it is dropped and a snapshot is owed.
    pub fn event(&mut self, now: Instant) -> bool {
        self.refill(now);
        if self.tokens >= 1.0 && !self.owed {
            self.tokens -= 1.0;
            true
        } else {
            self.owed = true;
            false
        }
    }

    /// A message that is never dropped (replies, documents, snapshot parts) still uses budget.
    pub fn always(&mut self, now: Instant, n: usize) {
        self.refill(now);
        self.tokens -= n as f64;
    }

    /// Whether the owed snapshot may go now (enough budget for it and some events after).
    pub fn snapshot_ready(&mut self, now: Instant) -> bool {
        self.refill(now);
        self.owed && self.tokens >= self.burst / 4.0
    }

    pub fn paid(&mut self) {
        self.owed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(kind: EvKind, a: &str, n: u64) -> Ev {
        Ev { kind, address: a.into(), data: json!({"n": n}) }
    }

    #[test]
    fn title_size_and_foreground_go_at_most_four_times_a_second() {
        let t0 = Instant::now();
        let mut c = Coalescer::default();
        let mut sent = Vec::new();
        // 1000 title events over one second: at most 4 go, the last value always goes.
        for i in 0..1000u64 {
            let now = t0 + Duration::from_millis(i);
            sent.extend(c.push(ev(EvKind::Title, "t1", i), now));
            sent.extend(c.due(now));
        }
        sent.extend(c.due(t0 + Duration::from_millis(1300)));
        assert!(sent.len() <= 6, "{} sent", sent.len());
        assert_eq!(sent.last().unwrap().data["n"], 999, "the latest value wins");
        // Size of another terminal is independent; status is never coalesced.
        assert_eq!(c.push(ev(EvKind::Size, "t2", 1), t0).len(), 1);
        assert_eq!(c.push(ev(EvKind::Status, "t2", 1), t0).len(), 1);
    }

    #[test]
    fn an_immediate_event_flushes_pending_ones_of_its_terminal_first() {
        let t0 = Instant::now();
        let mut c = Coalescer::default();
        assert_eq!(c.push(ev(EvKind::Title, "t1", 1), t0).len(), 1);
        assert!(c.push(ev(EvKind::Title, "t1", 2), t0 + Duration::from_millis(10)).is_empty());
        let out = c.push(ev(EvKind::Removed, "t1", 3), t0 + Duration::from_millis(20));
        assert_eq!(out.iter().map(|e| e.kind).collect::<Vec<_>>(), vec![EvKind::Title, EvKind::Removed]);
        assert_eq!(c.pending(), 0);
    }

    #[test]
    fn docs_are_reread_after_100ms_of_quiet() {
        let t0 = Instant::now();
        let mut d = DocDebounce::default();
        d.touch("herdr-app", t0);
        d.touch("herdr-app", t0 + Duration::from_millis(80));
        assert!(d.ready(t0 + Duration::from_millis(120)).is_empty());
        assert_eq!(d.ready(t0 + Duration::from_millis(181)), vec!["herdr-app".to_string()]);
        assert!(d.ready(t0 + Duration::from_secs(5)).is_empty());
        // A document written every 50 ms forever is still forwarded once a second.
        let mut d = DocDebounce::default();
        let mut forwarded = Vec::new();
        for i in 0..60u64 {
            let now = t0 + Duration::from_millis(50 * i);
            d.touch("herdr-app", now);
            if !d.ready(now).is_empty() {
                forwarded.push(50 * i);
            }
        }
        assert_eq!(forwarded, vec![1000, 2050], "at most 1 s after the first unforwarded write");
    }

    #[test]
    fn a_storm_owes_a_snapshot_instead_of_hitting_the_hub_limit() {
        let t0 = Instant::now();
        let mut p = Pacer::with(t0, 300.0, 2000.0);
        let sent = (0..5000).filter(|_| p.event(t0)).count();
        assert!(sent <= 1800 && p.owed, "{sent}");
        assert!(!p.snapshot_ready(t0));
        assert!(p.snapshot_ready(t0 + Duration::from_secs(3)));
        p.paid();
        assert!(p.event(t0 + Duration::from_secs(3)));
    }
}
