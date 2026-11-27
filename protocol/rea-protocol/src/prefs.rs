//! Shared preferences (M08 slice S12; contract data_model "Prefs allow-list", conflict_and_offline
//! "HUB-OWNED RECORDS"): which keys exist, what a valid value of each is, which per-device opt-in
//! topic carries it, and when two values are the same preference.
//!
//! - The Hub accepts only [`PREFS_FROM_SETTINGS`] and `favorites`; anything else is `422`.
//! - Every value is checked by shape and range before it is stored (Hub) or written into a
//!   desktop's `settings.json` (connector), so a remote value can never make the desktop refuse its
//!   own settings file (its `Person` struct fails on a wrong type).
//! - `null` means "not set": the desktop's own default (the key is removed from `settings.json`).
//!   A value equal to the desktop's default is the same preference as `null` ([`normalize`]), so
//!   the desktop writing its defaults out (`font_ligatures: false`, `terminal_line_height: 1.0`)
//!   is never a change.
//! - `favorites` lives on the Hub only (a JSON array of `<machine_id>:<space_id>`); connectors never
//!   write it into `settings.json` and never publish it.

pub use crate::wire_sync::{PREF_FAVORITES, PREFS_DEVICE_LOCAL, PREFS_DEVICE_LOCAL_FILES, PREFS_FROM_SETTINGS, check_favorites, is_synced_pref};
use crate::wire_connector::PrefChange;
use crate::{limits, sanitize};
use serde_json::{Value, json};

/// The per-device opt-in (`policy.sync.<topic>`) a settings key belongs to. `policy.sync.prefs`
/// is the master switch: a key syncs on a desktop only when `prefs` and its topic are both on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// Theme, light or dark, and colors.
    Theme,
    /// Terminal and interface fonts, weights and ligatures.
    Fonts,
    /// Line height, cell width, scrollbars, contrast and copy on select.
    Terminal,
}

impl Topic {
    pub const fn as_str(self) -> &'static str {
        match self {
            Topic::Theme => "theme",
            Topic::Fonts => "fonts",
            Topic::Terminal => "terminal",
        }
    }
}

/// The opt-in topic of a settings key; `None` for `favorites` (Hub only) and unknown keys.
pub fn topic(key: &str) -> Option<Topic> {
    match key {
        "theme" | "appearance" | "colors" => Some(Topic::Theme),
        "font" | "font_weight" | "font_weight_bold" | "font_ligatures" | "ui_font" => Some(Topic::Fonts),
        "terminal_line_height" | "terminal_cell_width" | "copy_on_select" | "pane_scrollbars" | "minimum_contrast" => Some(Topic::Terminal),
        _ => None,
    }
}

/// A key the connector may apply to and publish from `settings.json` (every allow-listed key but
/// `favorites`).
pub fn is_settings_key(key: &str) -> bool {
    PREFS_FROM_SETTINGS.contains(&key)
}

/// The desktop's default for a settings key when `settings.json` does not set it (src/settings.rs
/// `Person::default`); `None` where the default is "absent" (theme, fonts, weights).
pub fn default_value(key: &str) -> Option<Value> {
    Some(match key {
        "appearance" => json!("system"),
        "colors" => json!({}),
        "font_ligatures" => json!(false),
        "terminal_line_height" | "terminal_cell_width" | "minimum_contrast" => json!(1.0),
        "copy_on_select" | "pane_scrollbars" => json!(true),
        _ => return None,
    })
}

/// The value as a preference: the desktop's default is `null` (not set).
pub fn normalize(key: &str, v: &Value) -> Value {
    match default_value(key) {
        Some(d) if same_json(&d, v) => Value::Null,
        _ => v.clone(),
    }
}

/// The same preference: equal after [`normalize`], numbers compared as numbers (`1` and `1.0`,
/// and an `f32` written back as its shortest form), objects regardless of key order.
pub fn same(key: &str, a: &Value, b: &Value) -> bool {
    same_json(&normalize(key, a), &normalize(key, b))
}

fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            // The desktop keeps these as f32: 1.2 read back is 1.2000000476837158 before printing.
            (Some(x), Some(y)) => x == y || ((x - y).abs() <= 1e-6 * x.abs().max(y.abs()).max(1.0)),
            _ => x == y,
        },
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_json(a, b)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_json(v, w))),
        _ => a == b,
    }
}

/// A theme name the desktop looks up as a preset or `themes/<name>.json`: a plain file name of 64
/// characters or fewer, in any script (`Rosé Pine`, `Solarized (dark)`), with nothing
/// [`sanitize`] strips (controls, bidi, invisible characters), no path separator or character a
/// Windows file name refuses (`/ \ : * ? " < > |`), no `..`, no leading or trailing dot or space
/// and no DOS device name (review S12 round 1: the ASCII-only rule left such themes unshared).
pub fn is_theme_name(s: &str) -> bool {
    let ok_char = |c: char| !sanitize::is_stripped(c) && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    !s.is_empty()
        && s.chars().count() <= 64
        && s.chars().all(ok_char)
        && !s.starts_with(['.', ' '])
        && !s.ends_with(['.', ' '])
        && !s.contains("..")
        && !crate::paths::is_device_name(s)
}

/// A font family name: 1 to 128 characters, nothing [`sanitize`] would strip (controls, bidi).
fn is_font_name(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 128 && sanitize::display(s, 128) == s
}

/// `#rrggbb` or `#rrggbbaa`.
pub fn is_hex_color(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| (h.len() == 6 || h.len() == 8) && h.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// A theme color name (`accent`, `ansi4`, `foreground`, ...).
fn is_color_name(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_lowercase()) && s.len() <= 64 && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_')
}

fn number_in(v: &Value, lo: f64, hi: f64) -> bool {
    v.as_f64().is_some_and(|x| x.is_finite() && (lo..=hi).contains(&x))
}

/// Checks one change: an allow-listed key and a value the desktop accepts. `null` (not set) is a
/// valid value for every settings key; `favorites` is always an array.
pub fn check_value(key: &str, v: &Value) -> Result<(), String> {
    if !is_synced_pref(key) {
        return Err(if PREFS_DEVICE_LOCAL.contains(&key) || PREFS_DEVICE_LOCAL_FILES.contains(&key) {
            format!("{key:?} stays on each device and is never shared")
        } else {
            format!("{key:?} is not a shared preference")
        });
    }
    if serde_json::to_vec(v).map(|b| b.len()).unwrap_or(usize::MAX) > limits::PREF_VALUE_MAX_BYTES {
        return Err(format!("{key}: the value is over {} KiB", limits::PREF_VALUE_MAX_BYTES / 1024));
    }
    if key == PREF_FAVORITES {
        return if check_favorites(v) && no_duplicates(v) { Ok(()) } else { Err("favorites: a list of at most 500 different '<machine_id>:<space_id>'".into()) };
    }
    if v.is_null() {
        return Ok(());
    }
    let ok = match key {
        "theme" => match v {
            Value::String(s) => is_theme_name(s),
            Value::Object(m) => m.len() == 2 && ["light", "dark"].iter().all(|k| m.get(*k).and_then(Value::as_str).is_some_and(is_theme_name)),
            _ => false,
        },
        "appearance" => matches!(v.as_str(), Some("system" | "light" | "dark")),
        "colors" => v.as_object().is_some_and(|m| m.len() <= 256 && m.iter().all(|(k, c)| is_color_name(k) && c.as_str().is_some_and(is_hex_color))),
        "font" | "ui_font" => v.as_str().is_some_and(is_font_name),
        "font_weight" | "font_weight_bold" => v.as_u64().is_some_and(|w| (100..=900).contains(&w)),
        "font_ligatures" | "copy_on_select" | "pane_scrollbars" => v.is_boolean(),
        "terminal_line_height" | "terminal_cell_width" => number_in(v, 0.8, 2.0),
        "minimum_contrast" => number_in(v, 1.0, 21.0),
        _ => false,
    };
    if ok { Ok(()) } else { Err(format!("{key}: {} is not a valid value ({})", short(v), expected(key))) }
}

fn no_duplicates(v: &Value) -> bool {
    let a = v.as_array().map(Vec::as_slice).unwrap_or_default();
    let set: std::collections::HashSet<&str> = a.iter().filter_map(Value::as_str).collect();
    set.len() == a.len()
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 40 { format!("{}…", s.chars().take(40).collect::<String>()) } else { s }
}

/// What a valid value of `key` looks like (error messages).
pub fn expected(key: &str) -> &'static str {
    match key {
        "theme" => "a theme name, or {light, dark} names",
        "appearance" => "system, light or dark",
        "colors" => "an object of color names to #rrggbb or #rrggbbaa",
        "font" | "ui_font" => "a font name",
        "font_weight" | "font_weight_bold" => "a whole number from 100 to 900",
        "font_ligatures" | "copy_on_select" | "pane_scrollbars" => "true or false",
        "terminal_line_height" | "terminal_cell_width" => "a number from 0.8 to 2",
        "minimum_contrast" => "a number from 1 to 21",
        "favorites" => "a list of '<machine_id>:<space_id>'",
        _ => "not shared",
    }
}

/// Why a batch of changes is refused as a whole (`422`): too many, empty, a key twice, a key that
/// is not shared, or a value the desktop would not accept. `device`: changes a connector
/// published, which only ever name settings keys (`favorites` is the Hub's own).
pub fn check_changes(changes: &[PrefChange], device: bool) -> Result<(), (String, String)> {
    if changes.is_empty() {
        return Err((String::new(), "no changes".into()));
    }
    if changes.len() > limits::PREFS_CHANGES_MAX {
        return Err((String::new(), format!("at most {} changes at once", limits::PREFS_CHANGES_MAX)));
    }
    let mut seen = std::collections::HashSet::new();
    for c in changes {
        if !seen.insert(c.key.as_str()) {
            return Err((c.key.clone(), format!("{:?} appears twice", c.key)));
        }
        if device && !is_settings_key(&c.key) {
            return Err((c.key.clone(), format!("{:?} is not published by desktops", c.key)));
        }
        check_value(&c.key, &c.value).map_err(|e| (c.key.clone(), e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(key: &str, value: Value) -> PrefChange {
        PrefChange { key: key.into(), value, base_rev: 0 }
    }

    #[test]
    fn every_settings_key_has_one_topic_and_favorites_none() {
        for k in PREFS_FROM_SETTINGS {
            assert!(topic(k).is_some(), "{k}");
            assert!(is_settings_key(k));
        }
        assert_eq!(topic("favorites"), None);
        assert!(!is_settings_key("favorites"));
        for k in PREFS_DEVICE_LOCAL {
            assert_eq!(topic(k), None, "{k}");
        }
        assert_eq!(topic("theme"), Some(Topic::Theme));
        assert_eq!(topic("ui_font"), Some(Topic::Fonts));
        assert_eq!(topic("minimum_contrast"), Some(Topic::Terminal));
    }

    #[test]
    fn values_are_checked_by_shape_and_range() {
        let good = [
            ("theme", json!("ink")),
            ("theme", json!("atom-one-dark")),
            ("theme", json!("Rosé Pine")),
            ("theme", json!("Solarized (dark) v2")),
            ("theme", json!("東京 night")),
            ("theme", json!({"light": "paper", "dark": "graphite"})),
            ("theme", Value::Null),
            ("appearance", json!("dark")),
            ("colors", json!({"accent": "#ff8800", "ansi4": "#112233aa"})),
            ("font", json!("JetBrains Mono")),
            ("ui_font", json!("Geist")),
            ("font_weight", json!(500)),
            ("font_weight_bold", json!(900)),
            ("font_ligatures", json!(true)),
            ("terminal_line_height", json!(1.2)),
            ("terminal_cell_width", json!(0.8)),
            ("copy_on_select", json!(false)),
            ("pane_scrollbars", json!(true)),
            ("minimum_contrast", json!(4.5)),
            ("minimum_contrast", json!(21)),
            ("favorites", json!([])),
        ];
        for (k, v) in good {
            assert!(check_value(k, &v).is_ok(), "{k} {v}: {:?}", check_value(k, &v));
        }
        let bad = [
            ("theme", json!("../../etc/passwd")),
            ("theme", json!("a/b")),
            ("theme", json!(".hidden")),
            ("theme", json!("CON")),
            ("theme", json!("com1.json")),
            ("theme", json!("")),
            ("theme", json!("a\\b")),
            ("theme", json!("c:x")),
            ("theme", json!("what?")),
            ("theme", json!("a|b")),
            ("theme", json!("x*")),
            ("theme", json!("<x>")),
            ("theme", json!("say \"hi\"")),
            ("theme", json!("trailing.")),
            ("theme", json!("trailing ")),
            ("theme", json!(" leading")),
            ("theme", json!("a..b")),
            ("theme", json!("ink\u{202e}x")),
            ("theme", json!("ink\u{200b}")),
            ("theme", json!("tab\tname")),
            ("theme", json!("x".repeat(65))),
            ("theme", json!({"light": "paper"})),
            ("theme", json!({"light": "paper", "dark": "ink", "x": "y"})),
            ("theme", json!(3)),
            ("appearance", json!("sepia")),
            ("colors", json!({"accent": "red"})),
            ("colors", json!({"Bad Name": "#ffffff"})),
            ("colors", json!(["#ffffff"])),
            ("font", json!("Mono\u{202e}x")),
            ("font", json!("")),
            ("font", json!(12)),
            ("font_weight", json!(1000)),
            ("font_weight", json!(99)),
            ("font_weight", json!(500.5)),
            ("font_weight", json!("bold")),
            ("font_ligatures", json!("yes")),
            ("terminal_line_height", json!(2.5)),
            ("terminal_line_height", json!("1.2")),
            ("minimum_contrast", json!(0.5)),
            ("favorites", Value::Null),
            ("favorites", json!(["sp1"])),
            ("zoom", json!(1.5)),
            ("font_size", json!(14)),
            ("keys.json", json!({})),
            ("sounds", json!({})),
            ("nope", json!(1)),
        ];
        for (k, v) in bad {
            assert!(check_value(k, &v).is_err(), "{k} {v} should be refused");
        }
        assert!(check_value("zoom", &json!(1)).unwrap_err().contains("never shared"));
        let m = crate::ids::encode_id(crate::ids::IdKind::Machine, [3; 16]);
        let f = format!("{m}:sp1");
        assert!(check_value("favorites", &json!([f.clone()])).is_ok());
        assert!(check_value("favorites", &json!([f.clone(), f])).is_err(), "duplicates");
        let big: serde_json::Map<String, Value> = (0..300).map(|i| (format!("c{i}"), json!("#000000"))).collect();
        assert!(check_value("colors", &Value::Object(big)).is_err());
    }

    /// Font names refuse everything `sanitize` strips, invisible characters and the tag block
    /// included (the web's `isFontName` has the same list: review S12 round 2), and keep the
    /// joiners that spelling needs.
    #[test]
    fn font_names_refuse_every_character_sanitize_strips() {
        for c in ['\u{2060}', '\u{FEFF}', '\u{00AD}', '\u{E0041}', '\u{2064}', '\u{206A}', '\u{0600}', '\u{FFF9}', '\u{115F}', '\u{3164}', '\u{200B}', '\u{202E}', '\u{0007}', '\u{0085}', '\u{2028}'] {
            for key in ["font", "ui_font"] {
                assert!(check_value(key, &json!(format!("Mo{c}no"))).is_err(), "{key} U+{:04X}", c as u32);
            }
        }
        for ok in ["JetBrains Mono", "Noto Sans 日本語", "Zero\u{200D}Joiner", "Non\u{200C}Joiner"] {
            assert!(check_value("ui_font", &json!(ok)).is_ok(), "{ok}");
        }
        assert!(check_value("font", &json!("x".repeat(128))).is_ok());
        assert!(check_value("font", &json!("x".repeat(129))).is_err());
        assert!(check_value("font", &json!("   ")).is_err());
    }

    #[test]
    fn defaults_are_not_set_and_numbers_compare_as_numbers() {
        assert!(same("terminal_line_height", &json!(1), &json!(1.0)));
        assert!(same("terminal_line_height", &json!(1.0), &Value::Null), "the default is not set");
        assert!(same("font_ligatures", &json!(false), &Value::Null));
        assert!(!same("font_ligatures", &json!(true), &Value::Null));
        assert!(same("appearance", &json!("system"), &Value::Null));
        assert!(same("colors", &json!({}), &Value::Null));
        assert!(same("colors", &json!({"a": "#000000", "b": "#ffffff"}), &json!({"b": "#ffffff", "a": "#000000"})));
        assert!(!same("theme", &json!("ink"), &Value::Null));
        // The f32 the desktop keeps, printed back.
        assert!(same("terminal_line_height", &json!(1.2), &json!(1.2000000476837158f64)));
        assert!(!same("terminal_line_height", &json!(1.2), &json!(1.25)));
        assert_eq!(normalize("copy_on_select", &json!(true)), Value::Null);
        assert_eq!(normalize("copy_on_select", &json!(false)), json!(false));
    }

    /// The wire fixtures of S12 hold values this module accepts.
    #[test]
    fn the_prefs_fixtures_are_valid_shared_preferences() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let read = |f: &str| serde_json::from_str::<Value>(&std::fs::read_to_string(dir.join(f)).unwrap()).unwrap();
        let local = read("connector/c2h-prefs-local.json");
        let changes: Vec<PrefChange> = serde_json::from_value(local["changes"].clone()).unwrap();
        assert!(check_changes(&changes, true).is_ok());
        let push = read("connector/h2c-prefs.json");
        for (k, v) in push["values"].as_object().unwrap() {
            assert!(check_value(k, v).is_ok(), "{k}");
            assert!(push["revs"][k].as_u64().is_some(), "{k}");
        }
        let ev = read("sync/h2c-event-prefs.json");
        assert!(check_value(ev["key"].as_str().unwrap(), &ev["value"]).is_ok());
    }

    #[test]
    fn batches_refuse_duplicates_unknown_keys_and_device_favorites() {
        assert!(check_changes(&[ch("theme", json!("ink")), ch("font", json!("Mono"))], false).is_ok());
        assert!(check_changes(&[], false).is_err());
        assert_eq!(check_changes(&[ch("theme", json!("ink")), ch("theme", json!("moss"))], false).unwrap_err().0, "theme");
        assert_eq!(check_changes(&[ch("theme", json!("ink")), ch("zoom", json!(2))], false).unwrap_err().0, "zoom");
        assert!(check_changes(&[ch("favorites", json!([]))], false).is_ok());
        assert_eq!(check_changes(&[ch("favorites", json!([]))], true).unwrap_err().0, "favorites");
        let many: Vec<PrefChange> = PREFS_FROM_SETTINGS.iter().chain([PREF_FAVORITES, "theme"].iter()).map(|k| ch(k, Value::Null)).collect();
        assert!(check_changes(&many, false).is_err(), "over the maximum");
        // A connector's prefs.local over the maximum is a protocol error (4400 at the Hub).
        let mut m = crate::wire_connector::ConnectorMsg::PrefsLocal(crate::wire_connector::PrefsLocal { changes: many });
        assert!(m.normalize_inbound().is_err());
        let mut ok = crate::wire_connector::ConnectorMsg::PrefsLocal(crate::wire_connector::PrefsLocal { changes: vec![ch("zoom", json!(2))] });
        assert!(ok.normalize_inbound().is_ok(), "a refused key is answered by the Hub, not a protocol error");
    }

    /// S13: a `prefs.offer` keeps settings keys with values the desktop accepts (`null` included);
    /// device-local keys, favorites and refused values are dropped; more keys than the allow-list
    /// holds is a protocol error.
    #[test]
    fn an_offer_keeps_only_shareable_settings_values() {
        use crate::wire_connector::{ConnectorMsg, PrefsOffer};
        let values: serde_json::Map<String, Value> = [
            ("theme", json!("ink")),
            ("font", Value::Null),
            ("zoom", json!(2)),
            ("favorites", json!([])),
            ("font_weight", json!(1200)),
            ("terminal_line_height", json!(1.2)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        let mut m = ConnectorMsg::PrefsOffer(PrefsOffer { values });
        m.normalize_inbound().unwrap();
        let ConnectorMsg::PrefsOffer(p) = m else { panic!() };
        assert_eq!(serde_json::to_value(&p.values).unwrap(), json!({"theme": "ink", "font": null, "terminal_line_height": 1.2}));
        let many: serde_json::Map<String, Value> = (0..PREFS_FROM_SETTINGS.len() + 2).map(|i| (format!("k{i}"), Value::Null)).collect();
        assert!(ConnectorMsg::PrefsOffer(PrefsOffer { values: many }).normalize_inbound().is_err());
        let text = r#"{"t":"prefs.offer","values":{"theme":"moss"}}"#;
        assert!(matches!(serde_json::from_str::<ConnectorMsg>(text).unwrap(), ConnectorMsg::PrefsOffer(_)));
        assert!(serde_json::from_str::<ConnectorMsg>(r#"{"t":"prefs.offer","values":{},"extra":1}"#).is_err(), "unknown fields are refused");
    }
}
