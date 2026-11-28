//! The Hub's event bus for `rea-sync.v1` (M08 slice S5; contract client_sync_api REALTIME).
//!
//! - Events are totally ordered per Hub process: `seq` increases by 1 per event.
//! - `epoch` is a random string made at start, so a restarted Hub is a new epoch and every client
//!   resyncs (strings, not numbers: no precision loss in JavaScript).
//! - The ring keeps the newest 4096 events or 8 MiB, whichever is smaller. A client that resumes
//!   with `since:{epoch, seq}` gets the events after `seq` when they are all still in the ring;
//!   otherwise it gets `resync` and a fresh snapshot.
//! - Each event is serialized once (`Stored::text`) and shared by every socket.
//! - Publishing and subscribing happen under one lock, so a subscriber's starting `seq` and the
//!   first event its receiver sees can never disagree (no event is lost or duplicated between a
//!   snapshot or a replay and the live stream).

use rea_protocol::limits;
use rea_protocol::wire_sync::{Cursor, Event, EventOp, HubMsg, ResyncReason, Topic};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// One published event, serialized once for every socket.
#[derive(Debug)]
pub struct Stored {
    pub seq: u64,
    pub topic: Topic,
    /// The whole `{type:'event', ...}` message.
    pub text: String,
    /// The Hub session tag of the lease holder this event shows (lease and terminal events), so
    /// each socket can mark `holder.you` for its own session (`sync_ws.rs`).
    pub holder_session: Option<String>,
}

struct Ring {
    seq: u64,
    events: VecDeque<Arc<Stored>>,
    bytes: usize,
}

pub struct Bus {
    epoch: String,
    ring: Mutex<Ring>,
    tx: broadcast::Sender<Arc<Stored>>,
    max_events: usize,
    max_bytes: usize,
    /// The open rea-sync.v1 sockets of this bus (sync_ws.rs caps them).
    pub sockets: Sockets,
}

/// Open sockets per Hub session.
#[derive(Clone, Default)]
pub struct Sockets(Arc<Mutex<HashMap<String, usize>>>);

/// One open socket, counted until dropped.
pub struct SocketSlot {
    map: Arc<Mutex<HashMap<String, usize>>>,
    session: String,
}

impl Sockets {
    /// A slot for one more socket of `session`, unless it has `per_session` open already or
    /// `total` are open in all.
    pub fn open(&self, session: &str, per_session: usize, total: usize) -> Option<SocketSlot> {
        let mut m = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let all: usize = m.values().sum();
        if all >= total || m.get(session).copied().unwrap_or(0) >= per_session {
            return None;
        }
        *m.entry(session.to_owned()).or_default() += 1;
        Some(SocketSlot { map: self.0.clone(), session: session.to_owned() })
    }

    /// Open sockets of `session` (tests, diagnostics).
    pub fn count(&self, session: &str) -> usize {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).get(session).copied().unwrap_or(0)
    }
}

impl Drop for SocketSlot {
    fn drop(&mut self) {
        let mut m = self.map.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(n) = m.get_mut(&self.session) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.session);
            }
        }
    }
}

impl Default for Bus {
    fn default() -> Self {
        Bus::new()
    }
}

impl Bus {
    pub fn new() -> Bus {
        Bus::with_limits(limits::RING_EVENTS, limits::RING_BYTES)
    }

    /// A bus with other ring limits (tests).
    pub fn with_limits(max_events: usize, max_bytes: usize) -> Bus {
        let (tx, _) = broadcast::channel(max_events.max(16));
        Bus { epoch: format!("e{}", crate::auth::random_token(12)), ring: Mutex::new(Ring { seq: 0, events: VecDeque::new(), bytes: 0 }), tx, max_events, max_bytes, sockets: Sockets::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Ring> {
        self.ring.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// The seq of the newest event (0 before the first).
    pub fn head(&self) -> u64 {
        self.lock().seq
    }

    /// Publishes one event and returns its seq.
    pub fn publish(&self, topic: Topic, op: EventOp, key: &str, rev: Option<u64>, value: Option<Value>, holder_session: Option<String>) -> u64 {
        let mut r = self.lock();
        r.seq += 1;
        let seq = r.seq;
        let ev = Event { epoch: self.epoch.clone(), seq, ts: crate::db::now_ms(), topic, op, key: key.to_owned(), rev, value };
        let text = serde_json::to_string(&HubMsg::Event(ev)).expect("serializable");
        let stored = Arc::new(Stored { seq, topic, text, holder_session });
        r.bytes += stored.text.len();
        r.events.push_back(stored.clone());
        while r.events.len() > self.max_events || (r.bytes > self.max_bytes && r.events.len() > 1) {
            if let Some(old) = r.events.pop_front() {
                r.bytes -= old.text.len();
            }
        }
        // Under the lock: receivers see events in seq order.
        let _ = self.tx.send(stored);
        seq
    }

    pub fn upsert(&self, topic: Topic, key: &str, rev: Option<u64>, value: Value, holder_session: Option<String>) -> u64 {
        self.publish(topic, EventOp::Upsert, key, rev, Some(value), holder_session)
    }

    pub fn delete(&self, topic: Topic, key: &str) -> u64 {
        self.publish(topic, EventOp::Delete, key, None, None, None)
    }

    /// The current seq and a receiver of every later event, taken atomically.
    pub fn subscribe(&self) -> (u64, broadcast::Receiver<Arc<Stored>>) {
        let r = self.lock();
        (r.seq, self.tx.subscribe())
    }

    /// The events after `cursor` up to `upto` (a seq from [`Bus::subscribe`]), when the cursor is
    /// of this epoch and every one of them is still in the ring.
    pub fn since(&self, cursor: &Cursor, upto: u64) -> Result<Vec<Arc<Stored>>, ResyncReason> {
        if cursor.epoch != self.epoch {
            return Err(ResyncReason::Epoch);
        }
        let r = self.lock();
        if cursor.seq > upto || cursor.seq > r.seq {
            // A seq this Hub never sent in this epoch.
            return Err(ResyncReason::Gap);
        }
        if cursor.seq == upto {
            return Ok(Vec::new());
        }
        match r.events.front() {
            Some(first) if first.seq <= cursor.seq + 1 => Ok(r.events.iter().filter(|e| e.seq > cursor.seq && e.seq <= upto).cloned().collect()),
            _ => Err(ResyncReason::Gap),
        }
    }

    /// Bytes of the events newer than `after` still in the ring: what a socket that last sent
    /// `after` has queued (the per-client 1 MiB cap).
    pub fn backlog_bytes(&self, after: u64) -> usize {
        self.lock().events.iter().rev().take_while(|e| e.seq > after).map(|e| e.text.len()).sum()
    }

    /// Events and bytes in the ring (diagnostics, tests).
    pub fn ring_size(&self) -> (usize, usize) {
        let r = self.lock();
        (r.events.len(), r.bytes)
    }
}

/// What a socket does with one live event: send it, or skip it (already sent by the replay or
/// the snapshot, or a topic the client did not ask for).
pub fn deliver(last_sent: u64, seq: u64, topic: Topic, topics: &[Topic]) -> bool {
    seq > last_sent && topics.contains(&topic)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cursor(bus: &Bus, seq: u64) -> Cursor {
        Cursor { epoch: bus.epoch().to_owned(), seq }
    }

    #[test]
    fn seq_increases_by_one_and_events_carry_the_epoch() {
        let bus = Bus::new();
        assert_eq!(bus.head(), 0);
        for i in 1..=5 {
            assert_eq!(bus.upsert(Topic::Machines, "mc_x", Some(i), json!({"n": i}), None), i);
        }
        let all = bus.since(&cursor(&bus, 0), 5).unwrap();
        assert_eq!(all.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
        let v: Value = serde_json::from_str(&all[2].text).unwrap();
        assert_eq!((v["type"].as_str(), v["epoch"].as_str(), v["seq"].as_u64(), v["topic"].as_str(), v["op"].as_str()), (Some("event"), Some(bus.epoch()), Some(3), Some("machines"), Some("upsert")));
        bus.delete(Topic::Terminals, "x/t1");
        let d: Value = serde_json::from_str(&bus.since(&cursor(&bus, 5), 6).unwrap()[0].text).unwrap();
        assert_eq!((d["op"].as_str(), d.get("value")), (Some("delete"), None));
    }

    #[test]
    fn resume_returns_exactly_the_missed_events() {
        let bus = Bus::new();
        for i in 0..10 {
            bus.upsert(Topic::Terminals, &format!("k{i}"), None, json!(i), None);
        }
        // The client applied up to 6: it gets 7..=10 and nothing it already has (dedupe).
        let missed = bus.since(&cursor(&bus, 6), bus.head()).unwrap();
        assert_eq!(missed.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![7, 8, 9, 10]);
        assert!(bus.since(&cursor(&bus, 10), 10).unwrap().is_empty(), "up to date");
        // Bounded by the subscription point: later events come from the live receiver.
        assert_eq!(bus.since(&cursor(&bus, 6), 8).unwrap().len(), 2);
    }

    #[test]
    fn a_cursor_from_another_epoch_or_the_future_resyncs() {
        let bus = Bus::new();
        bus.upsert(Topic::Machines, "a", None, json!(1), None);
        let restarted = Bus::new();
        assert_ne!(bus.epoch(), restarted.epoch(), "a restart is a new epoch");
        assert_eq!(restarted.since(&cursor(&bus, 1), restarted.head()).err(), Some(ResyncReason::Epoch));
        assert_eq!(bus.since(&cursor(&bus, 9), bus.head()).err(), Some(ResyncReason::Gap), "a seq never sent");
    }

    #[test]
    fn the_ring_is_bounded_by_count_and_bytes_and_an_evicted_cursor_resyncs() {
        let bus = Bus::with_limits(4, 1 << 20);
        for i in 0..10 {
            bus.upsert(Topic::Machines, "a", None, json!(i), None);
        }
        assert_eq!(bus.ring_size().0, 4);
        // 7..=10 remain: a client at 6 can resume, one at 5 cannot (gap).
        assert_eq!(bus.since(&cursor(&bus, 6), 10).unwrap().len(), 4);
        assert_eq!(bus.since(&cursor(&bus, 5), 10).err(), Some(ResyncReason::Gap));
        let small = Bus::with_limits(4096, 600);
        for _ in 0..20 {
            small.upsert(Topic::Sync, "big", None, json!("x".repeat(100)), None);
        }
        let (n, bytes) = small.ring_size();
        assert!(bytes <= 600 && (1..20).contains(&n), "{n} events, {bytes} bytes");
        assert_eq!(small.since(&cursor(&small, 1), 20).err(), Some(ResyncReason::Gap));
    }

    #[test]
    fn subscribe_then_replay_then_live_has_no_gap_and_no_duplicate() {
        let bus = Bus::new();
        for i in 0..5 {
            bus.upsert(Topic::Leases, "r", None, json!(i), None);
        }
        // Client last applied 2 and reconnects; events keep coming while it is served.
        let (head, mut rx) = bus.subscribe();
        bus.upsert(Topic::Leases, "r", None, json!(5), None);
        bus.upsert(Topic::Leases, "r", None, json!(6), None);
        let mut sent = Vec::new();
        let mut last = 2;
        for e in bus.since(&cursor(&bus, 2), head).unwrap() {
            assert!(deliver(last, e.seq, e.topic, &Topic::ALL));
            last = e.seq;
            sent.push(e.seq);
        }
        while let Ok(e) = rx.try_recv() {
            if deliver(last, e.seq, e.topic, &Topic::ALL) {
                last = e.seq;
                sent.push(e.seq);
            }
        }
        assert_eq!(sent, vec![3, 4, 5, 6, 7]);
        // A duplicate (seq at or below what was sent) or another topic is skipped.
        assert!(!deliver(7, 7, Topic::Leases, &Topic::ALL) && !deliver(7, 8, Topic::Leases, &[Topic::Machines]));
    }

    #[test]
    fn backlog_counts_the_bytes_a_socket_has_not_sent() {
        let bus = Bus::new();
        for _ in 0..10 {
            bus.upsert(Topic::Sync, "k", None, json!("y".repeat(1000)), None);
        }
        let one = bus.since(&cursor(&bus, 9), 10).unwrap()[0].text.len();
        assert_eq!(bus.backlog_bytes(10), 0);
        assert_eq!(bus.backlog_bytes(9), one);
        assert_eq!(bus.backlog_bytes(0), bus.ring_size().1);
    }

    #[test]
    fn sockets_are_capped_per_session_and_in_all() {
        let bus = Bus::new();
        let a: Vec<SocketSlot> = (0..3).map(|_| bus.sockets.open("aaaa", 3, 5).unwrap()).collect();
        assert!(bus.sockets.open("aaaa", 3, 5).is_none(), "per session");
        let b: Vec<SocketSlot> = (0..2).map(|_| bus.sockets.open("bbbb", 3, 5).unwrap()).collect();
        assert!(bus.sockets.open("cccc", 3, 5).is_none(), "in all");
        drop(a);
        assert_eq!(bus.sockets.count("aaaa"), 0);
        assert!(bus.sockets.open("cccc", 3, 5).is_some());
        drop(b);
    }

    #[tokio::test]
    async fn a_lagging_receiver_is_told() {
        let bus = Bus::with_limits(16, 1 << 20);
        let (_, mut rx) = bus.subscribe();
        for i in 0..40 {
            bus.upsert(Topic::Terminals, "t", None, json!(i), None);
        }
        assert!(matches!(rx.recv().await, Err(broadcast::error::RecvError::Lagged(_))), "overflow: the socket resyncs");
    }
}
