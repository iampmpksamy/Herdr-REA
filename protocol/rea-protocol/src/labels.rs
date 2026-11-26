//! Terminal labels (contract data_model "TERMINAL LABELS"): the allow-list endpoints forward,
//! and the exact label sets they write.

use crate::{ids, sanitize};
use std::collections::BTreeMap;

/// Space id of a placed terminal (desktop adoption reads it).
pub const SPACE: &str = "herdr.space";
/// Tab id of a placed terminal.
pub const TAB: &str = "herdr.tab";
/// The last turn a person looked at, on any client (only ever raised).
pub const SEEN: &str = "herdr.seen";
/// `1` or empty.
pub const PINNED: &str = "herdr.pinned";
/// `<space> / <tab>` display text the desktop writes.
pub const WHERE: &str = "where";
/// `hub` for terminals an endpoint started (legacy M07 value `web` is still read).
pub const REA_CLIENT: &str = "rea.client";
/// The op_id of the terminal.start that made it (resolves unknown outcomes).
pub const REA_OP: &str = "rea.op";
/// The client_id of the starter (the auto-control rule).
pub const REA_BY: &str = "rea.by";

/// The only labels forwarded off a machine.
pub const ALLOW_LIST: [&str; 8] = [SPACE, TAB, SEEN, PINNED, WHERE, REA_CLIENT, REA_OP, REA_BY];

pub const REA_CLIENT_HUB: &str = "hub";
pub const REA_CLIENT_LEGACY_WEB: &str = "web";

pub type Labels = BTreeMap<String, String>;

pub fn allowed(key: &str) -> bool {
    ALLOW_LIST.contains(&key)
}

/// The allow-listed labels of a core record's `labels` object, values sanitized.
pub fn filter<'a>(labels: impl IntoIterator<Item = (&'a String, &'a serde_json::Value)>) -> Labels {
    labels
        .into_iter()
        .filter(|(k, _)| allowed(k))
        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), sanitize::name(s))))
        .collect()
}

/// An already-projected label set checked again (Hub side): allow-listed keys only, values
/// sanitized and capped.
pub fn sanitized(labels: &Labels) -> Labels {
    labels.iter().filter(|(k, _)| allowed(k)).map(|(k, v)| (k.clone(), sanitize::name(v))).collect()
}

/// The labels from a core record (`record["labels"]`), allow-listed.
pub fn from_record(record: &serde_json::Value) -> Labels {
    record.get("labels").and_then(serde_json::Value::as_object).map(|m| filter(m.iter())).unwrap_or_default()
}

/// What the desktop's Park step writes (window.rs:2921): unplace, so adoption leaves it alone.
pub fn park() -> Labels {
    Labels::from([(SPACE.into(), String::new()), (TAB.into(), String::new())])
}

/// Placement labels, written after the placement edit.
pub fn place(space_id: &str, tab_id: &str) -> Labels {
    Labels::from([(SPACE.into(), space_id.into()), (TAB.into(), tab_id.into())])
}

/// Labels of terminal.run for a terminal an endpoint starts. Never herdr.space or herdr.tab:
/// those follow the placement edit, so desktop adoption cannot race it.
pub fn start(op_id: &str, client_id: &str) -> Labels {
    Labels::from([
        (REA_CLIENT.into(), REA_CLIENT_HUB.into()),
        (REA_OP.into(), op_id.into()),
        (REA_BY.into(), client_id.into()),
        (SEEN.into(), "0".into()),
    ])
}

pub fn seen(labels: &Labels) -> Option<u64> {
    labels.get(SEEN).and_then(|s| s.parse().ok())
}

/// The client that started a terminal, if an endpoint did.
pub fn started_by(labels: &Labels) -> Option<&str> {
    labels.get(REA_BY).map(String::as_str).filter(|s| ids::is_id(ids::IdKind::Client, s))
}

pub fn is_endpoint_started(labels: &Labels) -> bool {
    matches!(labels.get(REA_CLIENT).map(String::as_str), Some(REA_CLIENT_HUB | REA_CLIENT_LEGACY_WEB))
}

/// The labels a `terminal.mark` writes: herdr.seen only ever raised and never above `turn`;
/// herdr.pinned `1` or empty. Returns an empty set when nothing changes.
pub fn mark(current: &Labels, turn: u64, seen_turn: Option<u64>, pinned: Option<bool>) -> Labels {
    let mut out = Labels::new();
    if let Some(s) = seen_turn {
        let s = s.min(turn);
        if seen(current).is_none_or(|c| s > c) {
            out.insert(SEEN.into(), s.to_string());
        }
    }
    if let Some(p) = pinned {
        let v = if p { "1" } else { "" };
        if current.get(PINNED).map(String::as_str).unwrap_or("") != v {
            out.insert(PINNED.into(), v.into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_allow_listed_labels_leave_a_machine_and_values_are_sanitized() {
        let rec = json!({"labels": {"herdr.space": "sp1", "secret.token": "x", "where": "w\u{202E}x", "rea.by": "cl_00000000000000000000000000", "n": 1}});
        let l = from_record(&rec);
        assert_eq!(l.len(), 3);
        assert_eq!(l["where"], "wx");
        assert!(!l.contains_key("secret.token"));
        assert_eq!(started_by(&l), Some("cl_00000000000000000000000000"));
    }

    #[test]
    fn park_place_and_start_sets_are_exact() {
        assert_eq!(serde_json::to_value(park()).unwrap(), json!({"herdr.space": "", "herdr.tab": ""}));
        assert_eq!(serde_json::to_value(place("sp1", "tb1")).unwrap(), json!({"herdr.space": "sp1", "herdr.tab": "tb1"}));
        let s = start("op_x", "cl_y");
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({"herdr.seen": "0", "rea.by": "cl_y", "rea.client": "hub", "rea.op": "op_x"}));
        assert!(!s.contains_key(SPACE) && !s.contains_key(TAB));
        assert!(is_endpoint_started(&s));
        assert!(is_endpoint_started(&Labels::from([(REA_CLIENT.into(), "web".into())])));
    }

    #[test]
    fn seen_is_only_raised_and_never_above_turn() {
        let cur = Labels::from([(SEEN.into(), "5".into())]);
        assert!(mark(&cur, 9, Some(4), None).is_empty());
        assert!(mark(&cur, 9, Some(5), None).is_empty());
        assert_eq!(mark(&cur, 9, Some(7), None)[SEEN], "7");
        assert_eq!(mark(&cur, 9, Some(70), None)[SEEN], "9");
        assert_eq!(mark(&Labels::new(), 0, Some(3), None)[SEEN], "0");
        assert_eq!(mark(&cur, 9, None, Some(true))[PINNED], "1");
        assert!(mark(&Labels::from([(PINNED.into(), "1".into())]), 9, None, Some(true)).is_empty());
        assert_eq!(mark(&Labels::from([(PINNED.into(), "1".into())]), 9, None, Some(false))[PINNED], "");
    }
}
