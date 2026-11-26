//! The snapshot sequence (after hello, after a core `missed`, after the core link came back, or
//! on request): `snapshot.begin`, `terminals` (each message 1 MiB or less), `doc` for herdr-app
//! and rea.control (`doc.part` slices above 512 KiB), `sightings` (machine.list metadata only),
//! `snapshot.end`. Only this machine's terminals are listed; display text is sanitized and labels
//! allow-listed by `TerminalFacts::from_core`.

use crate::core_link::{CoreApi, CoreMethod, LocalCore};
use anyhow::Result;
use rea_protocol::wire_connector::{ConnectorMsg, CoreRef, Sighting, SightingsMsg, Snap, SnapshotBegin, SnapshotReason, TerminalFacts, TerminalsMsg, doc_messages};
use rea_protocol::{HERDR_APP_DOC, REA_CONTROL_DOC, herdr_app, limits};
use serde_json::{Value, json};

/// Every message of one snapshot, in order. A core call that fails ends it with an error (the
/// caller reports `core.state down` and snapshots again when the core is back).
pub async fn build<C: CoreApi>(core: &LocalCore<C>, snap: u32, reason: SnapshotReason, xfer: &mut u32) -> Result<Vec<ConnectorMsg>> {
    let mut out = vec![ConnectorMsg::SnapshotBegin(SnapshotBegin { snap, reason, core: CoreRef { id: core.core_id(), name: core.core_name(), version: core.core_version() } })];
    let facts: Vec<TerminalFacts> = core.list(None).await?.iter().filter_map(TerminalFacts::from_core).collect();
    let budget = limits::TERMINALS_MESSAGE_MAX - 64 * 1024;
    let mut chunk = Vec::new();
    let mut size = 0;
    for f in facts {
        let n = herdr_app::serialized_len(&serde_json::to_value(&f)?);
        if !chunk.is_empty() && size + n > budget {
            out.push(ConnectorMsg::Terminals(TerminalsMsg { snap, terminals: std::mem::take(&mut chunk) }));
            size = 0;
        }
        size += n;
        chunk.push(f);
    }
    out.push(ConnectorMsg::Terminals(TerminalsMsg { snap, terminals: chunk }));
    for name in [HERDR_APP_DOC, REA_CONTROL_DOC] {
        let (value, version) = core.doc_get(name).await?;
        *xfer = xfer.wrapping_add(1);
        out.extend(doc_messages(Some(snap), *xfer, name, version, &value));
    }
    let machines = match core.call(CoreMethod::MachineList, json!({})).await {
        Ok(v) => v.get("machines").and_then(Value::as_array).into_iter().flatten().filter_map(Sighting::from_core).take(limits::REGISTRY_MAX_ENTRIES).collect(),
        Err(_) => Vec::new(),
    };
    out.push(ConnectorMsg::Sightings(SightingsMsg { snap, machines }));
    out.push(ConnectorMsg::SnapshotEnd(Snap { snap }));
    Ok(out)
}
