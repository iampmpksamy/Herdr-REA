//! # rea-protocol
//!
//! The single definition of the Herdr REA M08 contract, shared by the Hub (gateway/) and the
//! desktop connector (connector/):
//!
//! - [`ids`]: id formats, validators, fingerprints and the pairing code; base64url and hex.
//! - [`limits`]: every size, count, rate and timeout limit.
//! - [`sanitize`]: display-text cleaning (C0, C1 and bidi controls stripped, length caps).
//! - [`paths`]: lexical checks of client paths, folders, ref names and transfer ids (never panic).
//! - [`labels`]: the terminal label allow-list and the label sets endpoints write.
//! - [`wire_connector`], [`wire_sync`], [`wire_terminal`]: rea-connector.v1, rea-sync.v1 and
//!   rea-terminal.v2 messages (inbound types use `deny_unknown_fields`).
//! - [`wire_pairing`]: the REST bodies of `GET /api/v2/hub`, pairing requests and polls, and
//!   device self-revoke.
//! - [`edits`]: the WorkspaceEdit grammar and its application to a raw `herdr-app` value.
//! - [`herdr_app`]: validation of the `herdr-app` document and the node templates the desktop writes.
//! - [`lease`]: the `rea.control` schema and its pure transitions.
//! - [`prefs`]: the shared-preference allow-list, value checks, opt-in topics and equality.
//! - `auth` (feature `crypto`): the exact signed strings, Ed25519 sign and verify.
//! - `hc` (feature `hc`): the tokio framed `hc connect` client.
//!
//! The default features do no I/O.

#![forbid(unsafe_code)]

pub mod edits;
pub mod herdr_app;
pub mod ids;
pub mod labels;
pub mod lease;
pub mod limits;
pub mod paths;
pub mod prefs;
pub mod sanitize;
pub mod wire_connector;
pub mod wire_pairing;
pub mod wire_sync;
pub mod wire_terminal;

#[cfg(feature = "crypto")]
pub mod auth;
#[cfg(feature = "mobile")]
pub mod auth_mobile;
pub mod wire_mobile;
#[cfg(feature = "hc")]
pub mod hc;

use serde_json::Value;
use std::future::Future;

/// WebSocket subprotocol of the connector link.
pub const CONNECTOR_PROTOCOL: &str = "rea-connector.v1";
/// WebSocket subprotocol of the client realtime stream.
pub const SYNC_PROTOCOL: &str = "rea-sync.v1";
/// WebSocket subprotocol of the client terminal stream.
pub const TERMINAL_PROTOCOL: &str = "rea-terminal.v2";
/// The signed-request scheme of phones and tablets (M10, ADR-21).
pub const MOBILE_PROTOCOL: &str = "rea-mobile.v1";
/// Every protocol a Hub announces in GET /api/v2/hub.
pub const PROTOCOLS: [&str; 4] = [CONNECTOR_PROTOCOL, SYNC_PROTOCOL, TERMINAL_PROTOCOL, MOBILE_PROTOCOL];
/// The layout document a desktop owns on its core.
pub const HERDR_APP_DOC: &str = "herdr-app";
/// The lease document REA owns on each core.
pub const REA_CONTROL_DOC: &str = "rea.control";

/// Why a compare-and-set document store call failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// doc.set found another version (core error kind `conflict`).
    #[error("the document changed (version conflict)")]
    Conflict,
    /// The core or the link is gone; nothing was written.
    #[error("core unavailable: {0}")]
    Unavailable(String),
    /// Anything else the store reported.
    #[error("{0}")]
    Other(String),
}

/// A CAS document store: `doc.get` and `doc.set{version}` on one named document of one core.
/// The `hc` feature implements it for a live core; tests use an in-memory store.
pub trait DocStore {
    /// The current value (null when never written) and its version (0 when never written).
    fn get(&mut self) -> impl Future<Output = Result<(Value, u64), StoreError>> + Send;
    /// Writes `value` only if the document is still at `version`; returns the new version.
    fn set(&mut self, version: u64, value: &Value) -> impl Future<Output = Result<u64, StoreError>> + Send;
}

/// What a CAS round decided after reading the current value.
#[derive(Debug)]
pub enum CasStep<T> {
    /// Write this value (at the version just read), then finish with `T`.
    Write(Value, T),
    /// Nothing to write; finish with `T`.
    Done(T),
}

/// Why [`cas_update`] gave up.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CasError<E> {
    /// The decision function refused (for example a stale `expect_name`).
    #[error("{0}")]
    Refused(E),
    /// Every attempt met a newer version.
    #[error("still conflicting after {0} attempts")]
    Exhausted(usize),
    #[error(transparent)]
    Store(StoreError),
}

/// The compare-and-set loop every arbiter uses: read, decide on the fresh value, write at the
/// version read; on `conflict` read again and decide again, at most `attempts` times. The decision
/// function sees the latest value each time (so an intent is re-applied, never a stale result).
pub async fn cas_update<S, T, E, F>(store: &mut S, attempts: usize, mut decide: F) -> Result<(u64, T), CasError<E>>
where
    S: DocStore,
    F: FnMut(&Value, u64) -> Result<CasStep<T>, E>,
{
    for _ in 0..attempts {
        let (value, version) = store.get().await.map_err(CasError::Store)?;
        match decide(&value, version).map_err(CasError::Refused)? {
            CasStep::Done(t) => return Ok((version, t)),
            CasStep::Write(next, t) => match store.set(version, &next).await {
                Ok(v) => return Ok((v, t)),
                Err(StoreError::Conflict) => continue,
                Err(e) => return Err(CasError::Store(e)),
            },
        }
    }
    Err(CasError::Exhausted(attempts))
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    /// Runs a future that never waits on I/O (the in-memory store) to completion.
    pub fn block_on<F: Future>(f: F) -> F::Output {
        let mut f = pin!(f);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    /// Another writer that lands just before one of our writes.
    pub type Racer = Box<dyn FnMut(&mut Value) + Send>;

    /// An in-memory CAS store whose writes can be made to race with a concurrent writer.
    pub struct MemStore {
        pub value: Value,
        pub version: u64,
        /// Called before each `set`: simulates another writer landing first.
        pub interfere: Vec<Racer>,
        pub sets: usize,
    }

    impl MemStore {
        pub fn new(value: Value, version: u64) -> Self {
            MemStore { value, version, interfere: Vec::new(), sets: 0 }
        }
    }

    impl DocStore for MemStore {
        async fn get(&mut self) -> Result<(Value, u64), StoreError> {
            Ok((self.value.clone(), self.version))
        }
        async fn set(&mut self, version: u64, value: &Value) -> Result<u64, StoreError> {
            self.sets += 1;
            if !self.interfere.is_empty() {
                let mut f = self.interfere.remove(0);
                f(&mut self.value);
                self.version += 1;
            }
            if version != self.version {
                return Err(StoreError::Conflict);
            }
            self.value = value.clone();
            self.version += 1;
            Ok(self.version)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;
    use serde_json::json;

    #[test]
    fn cas_update_rereads_and_decides_again_after_a_conflict() {
        let mut store = MemStore::new(json!({"n": 1}), 4);
        store.interfere.push(Box::new(|v| v["n"] = json!(10)));
        let mut seen = vec![];
        let r: Result<_, CasError<()>> = block_on(cas_update(&mut store, 3, |v, ver| {
            seen.push((v["n"].as_i64().unwrap(), ver));
            Ok(CasStep::Write(json!({"n": v["n"].as_i64().unwrap() + 1}), ()))
        }));
        assert_eq!(r.unwrap().0, 6);
        assert_eq!(seen, vec![(1, 4), (10, 5)]);
        assert_eq!(store.value, json!({"n": 11}));
    }

    #[test]
    fn cas_update_gives_up_after_the_attempt_budget() {
        let mut store = MemStore::new(json!(null), 0);
        for _ in 0..3 {
            store.interfere.push(Box::new(|_| {}));
        }
        let r: Result<(u64, ()), CasError<()>> = block_on(cas_update(&mut store, 3, |_, _| Ok(CasStep::Write(json!(1), ()))));
        assert_eq!(r.unwrap_err(), CasError::Exhausted(3));
        assert_eq!(store.sets, 3);
    }

    #[test]
    fn cas_update_writes_nothing_when_refused_or_done() {
        let mut store = MemStore::new(json!(1), 1);
        let r: Result<(u64, ()), CasError<&str>> = block_on(cas_update(&mut store, 3, |_, _| Err("name_changed")));
        assert_eq!(r.unwrap_err(), CasError::Refused("name_changed"));
        let r: Result<(u64, u8), CasError<()>> = block_on(cas_update(&mut store, 3, |_, _| Ok(CasStep::Done(7))));
        assert_eq!(r.unwrap(), (1, 7));
        assert_eq!(store.sets, 0);
    }
}
