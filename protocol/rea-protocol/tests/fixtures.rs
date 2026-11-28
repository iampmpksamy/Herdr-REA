//! Every fixture parses as its kind and round-trips; every malicious fixture is refused.

use rea_protocol::{herdr_app, lease, limits, wire_connector as wc, wire_sync as ws, wire_terminal as wt};
use serde_json::Value;
use std::path::PathBuf;

fn files(dir: &str) -> Vec<(String, String)> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(dir);
    let mut out: Vec<(String, String)> = std::fs::read_dir(&d)
        .unwrap_or_else(|e| panic!("{}: {e}", d.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no fixtures in {dir}");
    out
}

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn herdr_app_fixtures_are_valid_documents() {
    for (name, text) in files("herdr-app") {
        let (v, stats) = herdr_app::validate_text(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(v.is_object(), "{name}");
        if name != "empty.json" {
            assert!(stats.spaces > 0 && stats.tabs > 0 && stats.nodes > 0, "{name}: {stats:?}");
        }
    }
}

#[test]
fn rea_control_fixtures_parse_and_round_trip() {
    for (name, text) in files("rea-control") {
        let v = value(&text);
        let d = lease::ControlDoc::parse(&v).unwrap_or_else(|e| panic!("{name}: {e}"));
        if v.is_null() {
            assert_eq!(d, lease::ControlDoc::default());
        } else {
            assert_eq!(d.to_value(), v, "{name}");
        }
    }
}

#[test]
fn connector_fixtures_parse_and_round_trip() {
    for (name, text) in files("connector") {
        let v = value(&text);
        let back = if name.starts_with("c2h-") {
            let m: wc::ConnectorMsg = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
            if let wc::ConnectorMsg::Res(r) = &m {
                r.check().unwrap();
            }
            // What a connector sends is already sanitized: the Hub's normalization keeps it as is.
            let mut n = m.clone();
            n.normalize_inbound().unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(n, m, "{name}: normalization changed a valid message");
            serde_json::to_value(m).unwrap()
        } else if name.starts_with("h2c-") {
            let m: wc::HubMsg = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
            if let wc::HubMsg::Req(r) = &m {
                r.parse_op(r.issued_at).unwrap_or_else(|e| panic!("{name}: {e}"));
            }
            let mut n = m.clone();
            n.normalize_inbound().unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(n, m, "{name}: normalization changed a valid message");
            serde_json::to_value(m).unwrap()
        } else {
            continue;
        };
        assert_eq!(back, v, "{name} round trip");
    }
}

#[test]
fn res_fixtures_parse_as_the_typed_result_of_their_op() {
    let ops = [
        ("c2h-res-ok.json", "workspace.edit"),
        ("c2h-res-lease-take.json", "lease.take"),
        ("c2h-res-stream-open.json", "stream.open"),
        ("c2h-res-sync-snapshot.json", "sync.snapshot"),
        ("c2h-res-terminal-find.json", "terminal.find"),
        ("c2h-res-terminal-start.json", "terminal.start"),
        ("c2h-res-workspace-get.json", "workspace.get"),
    ];
    let all = files("connector");
    let ok_res: Vec<&String> = all.iter().filter(|(n, t)| n.starts_with("c2h-res-") && value(t)["ok"] == true).map(|(n, _)| n).collect();
    assert_eq!(ok_res.len(), ops.len(), "every ok res fixture is mapped to its op: {ok_res:?}");
    for (file, op) in ops {
        let (_, text) = all.iter().find(|(n, _)| n == file).unwrap_or_else(|| panic!("{file}"));
        let wc::ConnectorMsg::Res(r) = serde_json::from_str(text).unwrap() else { panic!("{file}") };
        let result = r.result.unwrap();
        let typed = wc::OpResult::parse(op, &result).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(!matches!(typed, wc::OpResult::Raw(_)), "{file}");
        assert_eq!(typed.to_value(), result, "{file}");
        let mut extra = result.clone();
        extra["unexpected"] = Value::Bool(true);
        assert!(wc::OpResult::parse(op, &extra).is_err(), "{file}: unknown fields are refused");
    }
    let (_, text) = all.iter().find(|(n, _)| n == "c2h-res-error-edit.json").unwrap();
    let wc::ConnectorMsg::Res(r) = serde_json::from_str(text).unwrap() else { panic!() };
    let e = r.error.unwrap();
    assert_eq!((e.failing_edit, e.current_version), (Some(0), Some(8)));
}

/// Every string in a JSON tree is free of control characters (C0, C1, bidi).
fn clean(v: &Value) -> bool {
    match v {
        Value::String(s) => !rea_protocol::sanitize::has_controls(s),
        Value::Array(a) => a.iter().all(clean),
        Value::Object(o) => o.iter().all(|(k, v)| !rea_protocol::sanitize::has_controls(k) && clean(v)),
        _ => true,
    }
}

#[test]
fn sync_and_terminal_fixtures_parse_and_round_trip() {
    for (name, text) in files("sync") {
        let v = value(&text);
        let back = match name.split('-').take(2).collect::<Vec<_>>().as_slice() {
            ["c2h", ..] => serde_json::to_value(serde_json::from_value::<ws::ClientMsg>(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"))).unwrap(),
            ["h2c", ..] => serde_json::to_value(serde_json::from_value::<ws::HubMsg>(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"))).unwrap(),
            ["terminal", "c2s"] => {
                let m: wt::ClientMsg = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
                m.check().unwrap();
                serde_json::to_value(m).unwrap()
            }
            ["terminal", "s2c"] => serde_json::to_value(serde_json::from_value::<wt::ServerMsg>(v.clone()).unwrap_or_else(|e| panic!("{name}: {e}"))).unwrap(),
            _ => panic!("{name}: unknown fixture kind"),
        };
        assert_eq!(back, v, "{name} round trip");
    }
}

#[test]
fn malicious_fixtures_are_refused() {
    let mut seen = 0;
    for (name, text) in files("malicious") {
        seen += 1;
        let refused = if name.starts_with("herdr-app-") {
            herdr_app::validate_text(&text).is_err()
        } else if name.starts_with("rea-control-") {
            // Strict readers refuse it; arbiters repair it (or refuse a newer version) so a bad
            // entry never freezes the leases.
            match lease::ControlDoc::parse_repairing(&value(&text)) {
                Ok(r) => assert!(r.needs_write() && r.doc.check().is_ok(), "{name}: {r:?}"),
                Err(e) => assert!(matches!(e, lease::LeaseError::Unsupported(_)), "{name}: {e}"),
            }
            lease::ControlDoc::parse(&value(&text)).is_err()
        } else if name.starts_with("connector-h2c-") {
            match serde_json::from_str::<wc::HubMsg>(&text) {
                Err(_) => true,
                Ok(wc::HubMsg::Req(r)) => r.parse_op(r.issued_at).is_err(),
                // Anything else must be neutralized by the connector's normalization.
                Ok(mut other) => {
                    let before = other.clone();
                    other.normalize_inbound().is_err() || (other != before && clean(&serde_json::to_value(&other).unwrap()))
                }
            }
        } else if name.starts_with("connector-c2h-") {
            match serde_json::from_str::<wc::ConnectorMsg>(&text) {
                Err(_) => true,
                // The Hub refuses it, or sanitizes it to something clean.
                Ok(mut m) => {
                    let before = m.clone();
                    m.normalize_inbound().is_err() || (m != before && clean(&serde_json::to_value(&m).unwrap()))
                }
            }
        } else if name.starts_with("sync-c2h-") {
            serde_json::from_str::<ws::ClientMsg>(&text).is_err()
        } else if name.starts_with("terminal-c2s-") {
            serde_json::from_str::<wt::ClientMsg>(&text).map_or(true, |m| m.check().is_err())
        } else {
            panic!("{name}: unknown malicious fixture kind")
        };
        assert!(refused, "{name} was accepted");
    }
    assert!(seen >= 30, "{seen} malicious fixtures");
}

#[test]
fn a_2_mib_herdr_app_is_refused_before_parsing() {
    let big = format!(r#"{{"spaces":[{{"id":"s","name":"{}","tabs":[]}}]}}"#, "a".repeat(2 * 1024 * 1024));
    assert_eq!(herdr_app::validate_text(&big).unwrap_err(), herdr_app::DocError::TooLarge(big.len()));
    let v: Value = serde_json::from_str(&big).unwrap();
    assert!(matches!(herdr_app::validate(&v), Err(herdr_app::DocError::TooLarge(_))));
    assert!(big.len() > limits::DOC_MAX_BYTES);
}

#[test]
fn the_10000_deep_document_is_refused_and_never_overflows() {
    let (_, text) = files("malicious").into_iter().find(|(n, _)| n == "herdr-app-deep-10000.json").unwrap();
    assert_eq!(herdr_app::validate_text(&text).unwrap_err(), herdr_app::DocError::TooDeep);
}
