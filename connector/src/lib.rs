//! # optermix-connector
//!
//! Links one desktop's local herdr-core to the Herdr REA Hub (contract component
//! "optermix-connector"; 0.8.0 shipped it as `paths::LEGACY_CONNECTOR_NAME`,
//! docs/DESKTOP-CONNECTOR.md). It dials out only, never listens, executes
//! only the allow-listed ops of rea-connector.v1 under a local default-deny policy, and builds
//! every core call itself. Wire types, limits, edits, leases and signed strings come from the
//! shared `rea-protocol` crate.
//!
//! - [`cli`]: the commands (every one with `--json`, within 15 s);
//! - [`daemon`]: lock, detach, signals, pairing wait, sessions with backoff, the core supervisor;
//! - `detach` (Windows): the daemon started with `\\.\NUL` as its only inherited handle;
//! - [`link`]: one authenticated session (mutual auth, hello, snapshot, events, ops, kill switch,
//!   rotation, graceful shutdown);
//! - [`ops`], [`workspace`], [`snapshot`], [`events`], [`streams`]: what a session does;
//! - [`leases`]: the controller-lease arbiter of the local core (grants, takes, releases, expiry);
//! - [`core_link`]: the local core and the gate on every core call;
//! - [`pairing`], [`http`], [`tls`]: the REST calls over verified TLS;
//! - [`keystore`], [`state`], [`policy`], [`status`], [`audit`], [`log`], [`paths`],
//!   [`autostart`], [`agents`]: local state;
//! - [`answers`]: Needs You answers through verified adapters only (none in release builds);
//! - [`prefs`], [`settings_file`]: shared preferences applied to and published from the desktop's
//!   settings.json (compare-before-write, only the shared keys' own bytes change);
//! - [`files`], [`git`]: Files and Git inside the policy's roots, natively and confined (S14).

#![deny(unsafe_code)]

pub mod log;

pub mod agents;
pub mod answers;
pub mod audit;
pub mod autostart;
pub mod cli;
pub mod core_link;
pub mod daemon;
#[cfg(any(windows, test))]
pub mod detach;
pub mod events;
pub mod files;
pub mod git;
pub mod http;
pub mod keystore;
pub mod leases;
pub mod link;
pub mod ops;
pub mod pairing;
pub mod paths;
pub mod policy;
pub mod prefs;
pub mod settings_file;
pub mod snapshot;
pub mod state;
pub mod status;
pub mod streams;
pub mod tls;
pub mod workspace;

/// This connector's version (the app ships it beside the desktop of the same version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
