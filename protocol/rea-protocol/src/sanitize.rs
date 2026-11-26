//! Display-text sanitizing, applied at the connector and again at the Hub: C0 controls, DEL,
//! C1 controls and bidi controls are stripped, then the text is capped in characters.
//! Sanitizing never interprets markup; clients still render text as text.

use crate::limits;
use serde_json::Value;

/// U+061C, U+200E/F and U+202A..=U+202E, U+2066..=U+2069: the bidi embedding, override and
/// isolate controls (Trojan Source).
pub fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// C0 (U+0000..=U+001F), DEL, C1 (U+0080..=U+009F) and bidi controls.
pub fn is_stripped(c: char) -> bool {
    let u = c as u32;
    u < 0x20 || u == 0x7f || (0x80..=0x9f).contains(&u) || is_bidi_control(c)
}

/// Whether the text holds anything [`display`] would strip.
pub fn has_controls(s: &str) -> bool {
    s.chars().any(is_stripped)
}

/// Strips controls and caps the result at `max_chars` characters.
pub fn display(s: &str, max_chars: usize) -> String {
    s.chars().filter(|c| !is_stripped(*c)).take(max_chars).collect()
}

/// Names and titles (256 characters).
pub fn name(s: &str) -> String {
    display(s, limits::DISPLAY_NAME_MAX_CHARS)
}

/// OSC 7501 and inbox messages (200 characters).
pub fn msg(s: &str) -> String {
    display(s, limits::STATUS_MSG_MAX_CHARS)
}

/// Lease holder labels (64 characters).
pub fn holder_label(s: &str) -> String {
    display(s, limits::HOLDER_LABEL_MAX_CHARS)
}

/// terminal.read text: like [`display`] but keeps `\n` and `\t`; no length cap (the caller caps
/// lines).
pub fn screen_text(s: &str) -> String {
    s.chars().filter(|&c| c == '\n' || c == '\t' || !is_stripped(c)).collect()
}

/// Sanitizes every string value in a JSON tree (object keys are left as they are: callers
/// allow-list keys). Iterative, so a deep value cannot overflow the stack.
pub fn strings_in(value: &mut Value, max_chars: usize) {
    let mut stack: Vec<&mut Value> = vec![value];
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) if has_controls(s) || s.chars().count() > max_chars => *s = display(s, max_chars),
            Value::Array(a) => stack.extend(a.iter_mut()),
            Value::Object(o) => stack.extend(o.values_mut()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strips_c0_c1_del_and_bidi_and_keeps_markup_as_text() {
        assert_eq!(display("a\u{0}b\u{1b}[31mc\u{7f}d\u{85}e\u{9b}f", 100), "ab[31mcdef");
        assert_eq!(display("evil\u{202E}gnp.exe", 100), "evilgnp.exe");
        assert_eq!(display("\u{2066}x\u{2069}\u{200E}\u{200F}\u{061C}", 100), "x");
        assert_eq!(display("<img src=x onerror=alert(1)>", 100), "<img src=x onerror=alert(1)>");
        assert_eq!(display("line\nbreak\ttab\r", 100), "linebreaktab");
        assert_eq!(display("ünïcødé 😀 ok", 100), "ünïcødé 😀 ok");
        assert!(has_controls("a\u{202D}") && !has_controls("plain"));
    }

    #[test]
    fn caps_in_characters_not_bytes() {
        let long = "é".repeat(10_000);
        assert_eq!(name(&long).chars().count(), 256);
        assert_eq!(msg(&"x".repeat(10_000)).len(), 200);
        assert_eq!(holder_label(&"😀".repeat(100)).chars().count(), 64);
    }

    #[test]
    fn screen_text_keeps_newlines_and_tabs() {
        assert_eq!(screen_text("a\tb\r\nc\u{1b}]52;c;x\u{7}"), "a\tb\nc]52;c;x");
    }

    #[test]
    fn strings_in_cleans_a_whole_tree() {
        let mut v = json!({"title": "x\u{202E}y", "deep": [[{"msg": "a\u{0}b"}]], "n": 5, "k\u{1}": "ok"});
        strings_in(&mut v, 3);
        assert_eq!(v, json!({"title": "xy", "deep": [[{"msg": "ab"}]], "n": 5, "k\u{1}": "ok"}));
    }
}
