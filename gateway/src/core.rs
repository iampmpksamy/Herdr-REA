//! herdr-core through `hc connect`: the framed client lives in `rea_protocol::hc` (M08, moved there
//! from this file so the Hub and the connector share one implementation). This module fixes what
//! the Hub requires of its own core: the methods it calls, the minimum version and the one
//! reserved session it may use (`herdr-rea-web`, the production container session).
//!
//! API notes (contract amendments, S3): `CoreHandle::new(..) -> Result` refuses an empty,
//! `default` or `herdr-rea` session; `attach(terminal, cols, rows, AttachOpts) -> Attached`;
//! `Stream::Resize` exists for observers that ask for resize notifications; a lost core is
//! `hc::Unavailable`; the attach request no longer carries the non-schema `display` field.

pub use rea_protocol::hc::{AttachOpts, ConnectOptions, Core, CoreHandle, Stream};

/// Methods the Hub calls on its core; a core without them is refused at connect.
/// M07: terminal.run/list/attach/kill, machine.list/exec, server.status (machine.add, .connect
/// and .rm were already called by /api/v1/machines but not checked). M08 adds the event
/// subscription, the documents, labels, keep and terminal.get.
pub const USES: [&str; 16] = [
    "terminal.run",
    "terminal.list",
    "terminal.attach",
    "terminal.kill",
    "machine.list",
    "machine.exec",
    "server.status",
    "events.subscribe",
    "doc.get",
    "doc.set",
    "terminal.label",
    "terminal.get",
    "terminal.keep",
    "machine.add",
    "machine.connect",
    "machine.rm",
];

/// The oldest core the Hub runs against: documents (`doc.get`/`doc.set`) and the event
/// subscription the M08 Hub relies on were verified on 0.1.22 (S1 spike).
pub const MIN_CORE_VERSION: &str = rea_protocol::wire_connector::MIN_CORE_VERSION;

/// The Hub's requirements. Only the production container session `herdr-rea-web` is allowed of
/// the reserved names; `default` (the person's own core) and `herdr-rea` (the desktop's) never.
pub const OPTIONS: ConnectOptions = ConnectOptions { allow_sessions: &["herdr-rea-web"], uses: &USES, min_version: MIN_CORE_VERSION };

#[cfg(test)]
mod tests {
    use super::*;
    use rea_protocol::hc::{check_hello, check_session};
    use serde_json::{Value, json};

    fn hello(generation: u64, version: &str, methods: &[&str]) -> Value {
        json!({"generation": generation, "version": version, "methods": methods})
    }

    #[test]
    fn the_hub_requires_its_methods_generation_and_version() {
        assert!(check_hello(&hello(1, "0.1.22", &USES), OPTIONS.uses, OPTIONS.min_version).is_ok());
        assert!(check_hello(&hello(2, "0.1.22", &USES), OPTIONS.uses, OPTIONS.min_version).is_err());
        assert!(check_hello(&hello(1, "0.1.21", &USES), OPTIONS.uses, OPTIONS.min_version).is_err());
        for (i, method) in USES.iter().enumerate() {
            let mut fewer = USES.to_vec();
            fewer.remove(i);
            assert!(check_hello(&hello(1, "0.1.22", &fewer), OPTIONS.uses, OPTIONS.min_version).is_err(), "{method} must be required");
        }
    }

    #[test]
    fn the_hub_may_use_its_production_session_but_never_the_persons_or_the_desktops() {
        assert!(check_session("herdr-rea-web", OPTIONS.allow_sessions).is_ok());
        assert!(check_session("rea-m08-s4-hub", OPTIONS.allow_sessions).is_ok());
        assert!(check_session("rea-m07-e2e", OPTIONS.allow_sessions).is_ok());
        for bad in ["", "default", "herdr-rea"] {
            assert!(check_session(bad, OPTIONS.allow_sessions).is_err(), "{bad:?}");
            assert!(CoreHandle::new("hc".into(), bad.into(), OPTIONS).is_err(), "{bad:?}");
        }
    }
}
