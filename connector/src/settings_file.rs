//! Edits of the desktop's `<app home>/settings.json` that change only the named top-level members
//! (M08 slice S12): every other byte of the file stays as it was (unknown keys, their order, the
//! person's own formatting, number spellings, escapes), so a preference sync never rewrites what it
//! does not own.
//!
//! The file is scanned for the spans of its top-level members (`"key": value`). A change replaces
//! one value's span; a new key is appended after the last member with the same separator and
//! indentation as the members before it; a removed key takes its separating comma with it. The
//! result is parsed again and must equal the original with exactly these changes (otherwise
//! nothing is written). A file that is not one JSON object, or names a changed key twice, is never
//! edited.

use serde_json::{Map, Value};

/// One top-level member: where its key and value start and end (byte offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Member {
    key: String,
    key_start: usize,
    value_start: usize,
    value_end: usize,
}

/// The top-level object: its braces and members.
#[derive(Debug)]
struct Outline {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

fn ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

/// The end of a string starting at `i` (one past its closing quote).
fn string_end(b: &[u8], i: usize) -> Result<usize, String> {
    if b.get(i) != Some(&b'"') {
        return Err(format!("expected a string at byte {i}"));
    }
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Ok(j + 1),
            _ => j += 1,
        }
    }
    Err("unterminated string".into())
}

/// The end of the value starting at `i`.
fn value_end(b: &[u8], i: usize) -> Result<usize, String> {
    match b.get(i) {
        None => Err("missing value".into()),
        Some(b'"') => string_end(b, i),
        Some(b'{') | Some(b'[') => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = string_end(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Ok(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            Err("unterminated object or array".into())
        }
        Some(_) => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r') {
                j += 1;
            }
            if j == i { Err(format!("missing value at byte {i}")) } else { Ok(j) }
        }
    }
}

fn outline(text: &str) -> Result<Outline, String> {
    // The JSON must be valid as a whole first (the scanner below only finds spans).
    let parsed: Value = serde_json::from_str(text).map_err(|e| format!("settings.json is not valid JSON: {e}"))?;
    if !parsed.is_object() {
        return Err("settings.json is not a JSON object".into());
    }
    let b = text.as_bytes();
    let open = ws(b, 0);
    if b.get(open) != Some(&b'{') {
        return Err("settings.json does not start with '{'".into());
    }
    let mut members = Vec::new();
    let mut i = ws(b, open + 1);
    if b.get(i) == Some(&b'}') {
        return Ok(Outline { open, close: i, members });
    }
    loop {
        let key_start = i;
        let key_end = string_end(b, i)?;
        let key: String = serde_json::from_str(&text[key_start..key_end]).map_err(|e| e.to_string())?;
        i = ws(b, key_end);
        if b.get(i) != Some(&b':') {
            return Err(format!("expected ':' at byte {i}"));
        }
        let value_start = ws(b, i + 1);
        let value_end = value_end(b, value_start)?;
        members.push(Member { key, key_start, value_start, value_end });
        i = ws(b, value_end);
        match b.get(i) {
            Some(b',') => i = ws(b, i + 1),
            Some(b'}') => return Ok(Outline { open, close: i, members }),
            _ => return Err(format!("expected ',' or '}}' at byte {i}")),
        }
    }
}

/// The whitespace before a member's key (after `{` or `,`): "\n  " in a pretty file.
fn lead<'a>(text: &'a str, o: &Outline, idx: usize) -> &'a str {
    let from = if idx == 0 { o.open + 1 } else { o.members[idx - 1].value_end };
    let between = &text[from..o.members[idx].key_start];
    // Skip the separating comma (and anything before it).
    match between.find(',') {
        Some(c) => &between[c + 1..],
        None => between,
    }
}

/// The indentation of members: what follows the last newline of the lead, "  " by default.
fn indent_of(lead: &str) -> &str {
    match lead.rfind('\n') {
        Some(n) => &lead[n + 1..],
        None => "",
    }
}

/// A value's text at a member's indentation (pretty, its inner lines indented like the member).
fn render(v: &Value, indent: &str) -> String {
    let s = serde_json::to_string_pretty(v).unwrap_or_else(|_| "null".into());
    if indent.is_empty() { s } else { s.replace('\n', &format!("\n{indent}")) }
}

/// One change: `Some(value)` sets the key, `None` removes it.
pub type Edit<'a> = (&'a str, Option<&'a Value>);

/// Applies `edits` to `text` (one JSON object) and returns the new text. Only the named members
/// change; the result is verified by parsing both sides.
pub fn edit(text: &str, edits: &[Edit<'_>]) -> Result<String, String> {
    let before: Map<String, Value> = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => m,
        Ok(_) => return Err("settings.json is not a JSON object".into()),
        Err(e) => return Err(format!("settings.json is not valid JSON: {e}")),
    };
    let mut out = text.to_owned();
    for (key, value) in edits {
        out = edit_one(&out, key, *value)?;
    }
    // Verify: exactly these keys changed, everything else is equal.
    let after: Map<String, Value> = match serde_json::from_str::<Value>(&out) {
        Ok(Value::Object(m)) => m,
        _ => return Err("the edited settings.json does not parse".into()),
    };
    let mut expected = before;
    for (key, value) in edits {
        match value {
            Some(v) => {
                expected.insert((*key).to_owned(), (*v).clone());
            }
            None => {
                expected.remove(*key);
            }
        }
    }
    if after != expected {
        return Err("the edited settings.json is not the expected document".into());
    }
    Ok(out)
}

fn edit_one(text: &str, key: &str, value: Option<&Value>) -> Result<String, String> {
    let o = outline(text)?;
    let hits: Vec<usize> = o.members.iter().enumerate().filter(|(_, m)| m.key == key).map(|(i, _)| i).collect();
    if hits.len() > 1 {
        return Err(format!("settings.json names {key:?} more than once"));
    }
    let key_text = serde_json::to_string(key).map_err(|e| e.to_string())?;
    match (hits.first().copied(), value) {
        (Some(i), Some(v)) => {
            let m = &o.members[i];
            let indent = indent_of(lead(text, &o, i));
            Ok(format!("{}{}{}", &text[..m.value_start], render(v, indent), &text[m.value_end..]))
        }
        (None, Some(v)) => {
            if o.members.is_empty() {
                let inner = &text[o.open + 1..o.close];
                // An empty object: a pretty member, keeping a newline before '}' if there was one.
                let tail = if inner.contains('\n') { inner.rsplit('\n').next().unwrap_or("") } else { "" };
                return Ok(format!("{}\n  {key_text}: {}\n{tail}{}", &text[..=o.open], render(v, "  "), &text[o.close..]));
            }
            let last = o.members.len() - 1;
            let sep = lead(text, &o, last);
            let sep = if sep.is_empty() { " " } else { sep };
            let at = o.members[last].value_end;
            Ok(format!("{},{sep}{key_text}: {}{}", &text[..at], render(v, indent_of(sep)), &text[at..]))
        }
        (Some(i), None) => {
            let m = &o.members[i];
            let n = o.members.len();
            if n == 1 {
                // The only member: the object becomes empty, keeping what followed '}'.
                return Ok(format!("{}{}", &text[..=o.open], &text[o.close..]));
            }
            if i == 0 {
                // From its key to the next key: the member, its comma and the next one's lead.
                Ok(format!("{}{}", &text[..m.key_start], &text[o.members[1].key_start..]))
            } else {
                // From the previous value's end to its own: the comma, the lead and the member.
                Ok(format!("{}{}", &text[..o.members[i - 1].value_end], &text[m.value_end..]))
            }
        }
        (None, None) => Ok(text.to_owned()),
    }
}

/// A top-level value of the file (None when absent).
pub fn get(text: &str, key: &str) -> Result<Option<Value>, String> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Ok(m.get(key).cloned()),
        Ok(_) => Err("settings.json is not a JSON object".into()),
        Err(e) => Err(format!("settings.json is not valid JSON: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What the desktop writes (serde_json pretty), plus a mod's own key and odd spellings.
    const DESKTOP: &str = "{\n  \"zoom\": 1.25,\n  \"sounds\": {\n    \"enabled\": true\n  },\n  \"font_ligatures\": false,\n  \"x-mod.pref\": {\"keep\": [1, 2.50, \"\\u00e9\\n\"]},\n  \"terminal_line_height\": 1.0,\n  \"theme\": \"graphite\"\n}\n";

    fn others_unchanged(before: &str, after: &str, changed: &[&str]) {
        // Every member that did not change keeps its exact bytes.
        let (a, b) = (outline(before).unwrap(), outline(after).unwrap());
        for m in a.members.iter().filter(|m| !changed.contains(&m.key.as_str())) {
            let n = b.members.iter().find(|x| x.key == m.key).unwrap();
            assert_eq!(&before[m.key_start..m.value_end], &after[n.key_start..n.value_end], "{}", m.key);
        }
    }

    #[test]
    fn a_changed_value_replaces_only_its_own_span() {
        let out = edit(DESKTOP, &[("theme", Some(&json!("ink")))]).unwrap();
        assert_eq!(out, DESKTOP.replace("\"theme\": \"graphite\"", "\"theme\": \"ink\""));
        others_unchanged(DESKTOP, &out, &["theme"]);
        assert!(out.contains("\"x-mod.pref\": {\"keep\": [1, 2.50, \"\\u00e9\\n\"]}"), "unknown keys byte for byte");
    }

    #[test]
    fn a_new_key_follows_the_last_member_with_the_same_lead() {
        let out = edit(DESKTOP, &[("colors", Some(&json!({"accent": "#ff8800", "ansi4": "#112233"})))]).unwrap();
        assert!(out.ends_with("  \"theme\": \"graphite\",\n  \"colors\": {\n    \"accent\": \"#ff8800\",\n    \"ansi4\": \"#112233\"\n  }\n}\n"), "{out}");
        others_unchanged(DESKTOP, &out, &["colors"]);
        // A compact file stays compact enough: one space after the comma.
        let out = edit("{\"a\":1}", &[("theme", Some(&json!("ink")))]).unwrap();
        assert_eq!(out, "{\"a\":1, \"theme\": \"ink\"}");
        // An empty object gets a pretty member.
        assert_eq!(edit("{}\n", &[("theme", Some(&json!("ink")))]).unwrap(), "{\n  \"theme\": \"ink\"\n}\n");
        assert_eq!(edit("{\n}\n", &[("theme", Some(&json!("ink")))]).unwrap(), "{\n  \"theme\": \"ink\"\n}\n");
    }

    #[test]
    fn a_removed_key_takes_its_comma_with_it() {
        let out = edit(DESKTOP, &[("theme", None)]).unwrap();
        assert_eq!(out, DESKTOP.replace(",\n  \"theme\": \"graphite\"", ""));
        let out = edit(DESKTOP, &[("zoom", None)]).unwrap();
        assert_eq!(out, DESKTOP.replace("\"zoom\": 1.25,\n  ", ""));
        let out = edit(DESKTOP, &[("font_ligatures", None)]).unwrap();
        assert_eq!(out, DESKTOP.replace(",\n  \"font_ligatures\": false", ""));
        others_unchanged(DESKTOP, &out, &["font_ligatures"]);
        assert_eq!(edit("{ \"theme\": \"ink\" }\n", &[("theme", None)]).unwrap(), "{}\n");
        assert_eq!(edit(DESKTOP, &[("absent", None)]).unwrap(), DESKTOP);
    }

    #[test]
    fn several_edits_at_once_and_the_result_is_verified() {
        let out = edit(DESKTOP, &[("theme", Some(&json!({"light": "paper", "dark": "ink"}))), ("font_ligatures", Some(&json!(true))), ("terminal_line_height", None), ("ui_font", Some(&json!("Geist")))]).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!((v["theme"]["dark"].as_str(), v["font_ligatures"].as_bool(), v.get("terminal_line_height"), v["ui_font"].as_str()), (Some("ink"), Some(true), None, Some("Geist")));
        assert_eq!(v["x-mod.pref"], json!({"keep": [1, 2.5, "é\n"]}));
        others_unchanged(DESKTOP, &out, &["theme", "font_ligatures", "terminal_line_height", "ui_font"]);
    }

    #[test]
    fn files_that_cannot_be_edited_safely_are_refused() {
        assert!(edit("{\"theme\": \"a\", \"theme\": \"b\"}", &[("theme", Some(&json!("ink")))]).is_err(), "a key named twice");
        assert!(edit("[1, 2]", &[("theme", Some(&json!("ink")))]).is_err());
        assert!(edit("{\"theme\": ", &[("theme", Some(&json!("ink")))]).is_err());
        assert!(edit("", &[("theme", Some(&json!("ink")))]).is_err());
        assert!(edit("{\"a\": \"b\\\"}\"} x", &[("theme", Some(&json!("ink")))]).is_err(), "trailing garbage");
        // Strings with braces, brackets and escaped quotes inside do not confuse the scanner.
        let tricky = "{\"a\": \"}]{[\\\"\", \"b\": [\"]\", {\"c\": \"}\"}], \"theme\": null}";
        let out = edit(tricky, &[("theme", Some(&json!("ink")))]).unwrap();
        assert_eq!(out, tricky.replace("\"theme\": null", "\"theme\": \"ink\""));
        assert_eq!(get(tricky, "b").unwrap(), Some(json!(["]", {"c": "}"}])));
    }
}
