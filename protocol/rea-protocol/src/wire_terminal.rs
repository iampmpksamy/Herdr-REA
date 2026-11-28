//! rea-terminal.v2 (contract client_sync_api TERMINAL STREAM): one terminal per WebSocket,
//! `GET /api/v2/attach/{core_id}/{address}?cols&rows&mode&fit&resumed&client_id`.
//!
//! Server → client text messages are [`ServerMsg`], binary frames are output bytes. Client →
//! server text messages are [`ClientMsg`] (unknown fields refused); binary frames are input,
//! 64 KiB or less, used only while the stream is in control mode.

use crate::wire_connector::{Fit, StreamMode};
use crate::wire_sync::LeaseInfo;
use crate::{ids, limits};
use serde::{Deserialize, Serialize};

pub mod close {
    pub const ENDED: u16 = 4000;
    /// v1 only: a controller demoted by a take (v2 demotes in place).
    pub const V1_DEMOTED: u16 = 4001;
    pub const AUTH: u16 = 4401;
    pub const FORBIDDEN: u16 = 4403;
    pub const NO_TERMINAL: u16 = 4404;
    /// A frame or message over `CLIENT_INPUT_MAX + 1024` (TM-20; as rea-sync.v1's 4413).
    pub const TOO_LARGE: u16 = 4413;
    pub const RATE: u16 = 4429;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachMode {
    Auto,
    Observe,
    Take,
}

/// The attach query string, validated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachQuery {
    pub cols: u16,
    pub rows: u16,
    pub mode: AttachMode,
    pub fit: Fit,
    pub resumed: bool,
    pub client_id: String,
    /// With `resumed=1`: the lease epoch this client held before the socket dropped. Resuming with
    /// the current epoch keeps the lease with no write (contract controller_lease OPERATIONS 5).
    pub epoch: Option<u64>,
}

impl AttachQuery {
    /// Parses `cols=..&rows=..&mode=..&fit=..&resumed=0|1&client_id=cl_...[&epoch=N]`. Every key
    /// is required except mode (auto), fit (keep), resumed (0) and epoch (none; at most 2^53-1);
    /// unknown or repeated keys are refused.
    pub fn parse(query: &str) -> Result<AttachQuery, String> {
        let (mut cols, mut rows, mut mode, mut fit, mut resumed, mut client, mut epoch) = (None, None, None, None, None, None, None);
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').ok_or_else(|| format!("{pair:?} has no value"))?;
            let dup = |set: bool| if set { Err(format!("{k} given twice")) } else { Ok(()) };
            match k {
                "cols" => {
                    dup(cols.is_some())?;
                    cols = Some(v.parse::<u16>().map_err(|_| "cols is not a number")?);
                }
                "rows" => {
                    dup(rows.is_some())?;
                    rows = Some(v.parse::<u16>().map_err(|_| "rows is not a number")?);
                }
                "mode" => {
                    dup(mode.is_some())?;
                    mode = Some(match v {
                        "auto" => AttachMode::Auto,
                        "observe" => AttachMode::Observe,
                        "take" => AttachMode::Take,
                        _ => return Err("mode is auto, observe or take".into()),
                    });
                }
                "fit" => {
                    dup(fit.is_some())?;
                    fit = Some(match v {
                        "keep" => Fit::Keep,
                        "reflow" => Fit::Reflow,
                        _ => return Err("fit is keep or reflow".into()),
                    });
                }
                "resumed" => {
                    dup(resumed.is_some())?;
                    resumed = Some(match v {
                        "0" => false,
                        "1" => true,
                        _ => return Err("resumed is 0 or 1".into()),
                    });
                }
                "client_id" => {
                    dup(client.is_some())?;
                    if !ids::is_id(ids::IdKind::Client, v) {
                        return Err("client_id is not a client id".into());
                    }
                    client = Some(v.to_owned());
                }
                "epoch" => {
                    dup(epoch.is_some())?;
                    let e = v.parse::<u64>().map_err(|_| "epoch is not a number")?;
                    if e > crate::lease::MAX_EPOCH || !v.bytes().all(|b| b.is_ascii_digit()) {
                        return Err("epoch is out of range".into());
                    }
                    epoch = Some(e);
                }
                _ => return Err(format!("unknown parameter {k:?}")),
            }
        }
        let q = AttachQuery {
            cols: cols.ok_or("cols is required")?,
            rows: rows.ok_or("rows is required")?,
            mode: mode.unwrap_or(AttachMode::Auto),
            fit: fit.unwrap_or(Fit::Keep),
            resumed: resumed.unwrap_or(false),
            client_id: client.ok_or("client_id is required")?,
            epoch,
        };
        if !(limits::COLS_MIN..=limits::COLS_MAX).contains(&q.cols) || !(limits::ROWS_MIN..=limits::ROWS_MAX).contains(&q.rows) {
            return Err("size out of range".into());
        }
        Ok(q)
    }
}

/// Only canonical addresses (or `alias/tN` for Hub-SSH routes) are accepted on this path.
pub fn accept_attach_address(address: &str) -> bool {
    ids::is_terminal_address(address) || ids::parse_hub_ssh_address(address).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalInfo {
    pub core_id: String,
    pub address: String,
    pub machine_id: String,
    pub cols: u16,
    pub rows: u16,
    pub state: String,
    pub pid: Option<u32>,
    pub created_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlReason {
    Taken,
    Released,
    Expired,
    Granted,
    LocalTake,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LostReason {
    MachineOffline,
    HubRestart,
    CoreLost,
    ProgramLost,
    MachineRevoked,
}

/// Server → client text messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    Hello { protocol: String, terminal: TerminalInfo, mode: StreamMode, lease: LeaseInfo, fit: Fit },
    /// In-place demotion or promotion; the socket stays open.
    Control { mode: StreamMode, lease: LeaseInfo, reason: ControlReason },
    Size { cols: u16, rows: u16 },
    Exit { code: Option<i64> },
    Lost { reason: LostReason },
    Error { code: String, message: String },
    Pong {},
}

/// Client → server text messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMsg {
    /// Control streams with fit reflow only.
    Resize { cols: u16, rows: u16 },
    Take {},
    Release {},
    Fit { mode: Fit },
    Ping {},
}

impl ClientMsg {
    pub fn check(&self) -> Result<(), String> {
        if let ClientMsg::Resize { cols, rows } = self
            && (!(limits::COLS_MIN..=limits::COLS_MAX).contains(cols) || !(limits::ROWS_MIN..=limits::ROWS_MAX).contains(rows))
        {
            return Err("size out of range".into());
        }
        Ok(())
    }
}

/// Whether a binary input message may be forwarded: control mode only, 64 KiB or less.
pub fn input_allowed(mode: StreamMode, len: usize) -> bool {
    mode == StreamMode::Control && len <= limits::CLIENT_INPUT_MAX
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CL: &str = "cl_0123456789abcdefghjkmnpqrs";

    #[test]
    fn attach_query() {
        let q = AttachQuery::parse(&format!("cols=80&rows=24&mode=take&fit=reflow&resumed=1&client_id={CL}")).unwrap();
        assert_eq!((q.cols, q.rows, q.mode, q.fit, q.resumed), (80, 24, AttachMode::Take, Fit::Reflow, true));
        let d = AttachQuery::parse(&format!("cols=80&rows=24&client_id={CL}")).unwrap();
        assert_eq!((d.mode, d.fit, d.resumed, d.epoch), (AttachMode::Auto, Fit::Keep, false, None));
        let r = AttachQuery::parse(&format!("cols=80&rows=24&resumed=1&epoch=1764000000123&client_id={CL}")).unwrap();
        assert_eq!((r.resumed, r.epoch), (true, Some(1_764_000_000_123)));
        for bad in [
            "cols=80&rows=24".to_owned(),
            "cols=80&rows=24&client_id=me".to_owned(),
            format!("cols=80&rows=24&client_id={CL}&observe=1"),
            format!("cols=80&cols=81&rows=24&client_id={CL}"),
            format!("cols=9&rows=24&client_id={CL}"),
            format!("cols=80&rows=24&mode=admin&client_id={CL}"),
            format!("cols=80&rows=24&resumed=true&client_id={CL}"),
            format!("cols=80&rows=24&epoch=-1&client_id={CL}"),
            format!("cols=80&rows=24&epoch=+5&client_id={CL}"),
            format!("cols=80&rows=24&epoch=9007199254740992&client_id={CL}"),
            format!("cols=80&rows=24&epoch=1&epoch=2&client_id={CL}"),
        ] {
            assert!(AttachQuery::parse(&bad).is_err(), "{bad}");
        }
        assert!(accept_attach_address("t3") && accept_attach_address("nas/t3"));
        assert!(!accept_attach_address("main") && !accept_attach_address("a/b/t3"));
    }

    #[test]
    fn messages() {
        let m: ClientMsg = serde_json::from_value(json!({"type": "resize", "cols": 100, "rows": 30})).unwrap();
        assert!(m.check().is_ok());
        assert!(serde_json::from_value::<ClientMsg>(json!({"type": "resize", "cols": 100, "rows": 30, "observe": false})).is_err());
        assert!(serde_json::from_value::<ClientMsg>(json!({"type": "keys", "text": "x"})).is_err());
        assert_eq!(serde_json::from_value::<ClientMsg>(json!({"type": "take"})).unwrap(), ClientMsg::Take {});
        assert!(ClientMsg::Resize { cols: 1000, rows: 30 }.check().is_err());
        let c = ServerMsg::Control { mode: StreamMode::Observe, lease: LeaseInfo { holder: None, epoch: Some(5), enforced: true }, reason: ControlReason::Taken };
        assert_eq!(serde_json::to_value(&c).unwrap(), json!({"type": "control", "mode": "observe", "lease": {"holder": null, "epoch": 5, "enforced": true}, "reason": "taken"}));
        assert_eq!(serde_json::to_value(ServerMsg::Pong {}).unwrap(), json!({"type": "pong"}));
        assert!(input_allowed(StreamMode::Control, 10) && !input_allowed(StreamMode::Observe, 10) && !input_allowed(StreamMode::Control, 65_537));
    }
}
