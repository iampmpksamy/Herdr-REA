//! Paths and path-like names that clients send (files and git ops, terminal.start cwd, space
//! folders, worktree names, transfer ids).
//!
//! These checks run on the Hub and again on the connector, before policy and deduplication, on
//! untrusted text: they never panic (they compare bytes, never slice a `str` at an unchecked
//! index). They are lexical only; the connector still canonicalizes and requires the result under
//! its root or `policy.start_roots`.
//!
//! The rules are the same for every machine, so a path a Linux desktop accepts is one a Windows
//! desktop would accept too: device names (`CON`, `NUL`, `COM1`, ...), names ending in '.' or ' ',
//! ':' streams, UNC and `\\?\` prefixes are refused everywhere.

use crate::{limits, sanitize};

/// Whether `b` separates path components on some supported OS.
fn is_sep(b: u8) -> bool {
    b == b'/' || b == b'\\'
}

/// A Windows reserved device name, compared the way Win32 does: case-insensitively, on the part
/// before the first '.', with trailing spaces and dots ignored (`con`, `NUL.txt`, `com1 .log`,
/// `LPT²`, `CONIN$`).
pub fn is_device_name(component: &str) -> bool {
    let base = component.split('.').next().unwrap_or("").trim_end_matches([' ', '.']);
    // ASCII-only upper-casing: the superscript digits stay as they are.
    let up = base.to_ascii_uppercase();
    match up.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => true,
        // COM0-9 and LPT0-9, plus the superscript digits Win32 also maps. The 3-byte ASCII
        // prefix makes byte 3 a char boundary.
        _ => (up.starts_with("COM") || up.starts_with("LPT")) && matches!(&up[3..], "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"),
    }
}

/// A path as a client sends it: `absolute` (a cwd or folder: `/...` or `X:\...`) or relative to
/// a root (files, git), with
/// - no NUL or other control characters, 4096 bytes or fewer;
/// - no UNC or device prefix (two separators at the start: `\\server`, `//x`, `\\?\`, `\\.\`);
/// - no `..` component, no component ending in '.' or ' ' (Win32 drops them, so `.. ` is `..`);
/// - no Windows device name as a component;
/// - no ':' anywhere except the drive of an absolute `X:\` path (no streams, no `C:rel`);
/// - a relative path does not start with a separator (`\Users\x` would leave the root's drive).
///
/// The empty relative path is the root itself.
pub fn check_path(p: &str, absolute: bool) -> Result<(), String> {
    if p.is_empty() {
        return if absolute { Err("empty path".into()) } else { Ok(()) };
    }
    if p.len() > limits::FOLDER_MAX_BYTES || sanitize::has_controls(p) {
        return Err("path holds NUL or control characters, or is too long".into());
    }
    let b = p.as_bytes();
    if b.len() >= 2 && is_sep(b[0]) && is_sep(b[1]) {
        return Err("UNC and device paths are refused".into());
    }
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    // Bytes 0..3 are ASCII when `drive`, so index 2 is a char boundary.
    let rest = if drive { &p[2..] } else { p };
    if rest.contains(':') {
        return Err("':' is refused".into());
    }
    let is_abs = b[0] == b'/' || drive;
    if absolute && !is_abs {
        return Err("the path must be absolute".into());
    }
    if !absolute && (is_abs || is_sep(b[0])) {
        return Err("the path must be relative to its root".into());
    }
    for c in rest.split(['/', '\\']) {
        if c == ".." {
            return Err("'..' is refused".into());
        }
        if c.is_empty() || c == "." {
            continue;
        }
        if c.ends_with('.') || c.ends_with(' ') {
            return Err("a name ending in '.' or ' ' is refused".into());
        }
        if is_device_name(c) {
            return Err(format!("{c:?} is a device name"));
        }
    }
    Ok(())
}

/// A space folder written by a remote client (space.set_folder, place.new_space.folder): empty
/// (the desktop then uses the home folder) or an absolute path under [`check_path`]'s rules. The
/// connector also requires a non-empty folder under `policy.start_roots`, like a terminal.start
/// cwd, because the desktop starts new terminals of that space there.
pub fn check_folder(folder: &str) -> Result<(), String> {
    if folder.is_empty() {
        return Ok(());
    }
    check_path(folder, true).map_err(|e| format!("folder: {e}"))
}

/// A git ref name a client names (`git check-ref-format` rules, plus no leading '-'):
/// 1 to 255 bytes; no whitespace, control characters or any of `~ ^ : ? * [ \`; no `..`, `@{` or
/// `//`; not `@`; no leading or trailing '/'; no trailing '.'; no component starting with '.'
/// or ending in `.lock`. With `component` (a worktree name that becomes a directory name) '/' is
/// refused too, and so are Windows device names.
pub fn check_ref_name(r: &str, component: bool) -> Result<(), String> {
    let bad = |why: &str| Err(format!("{r:?} is not a usable ref name: {why}"));
    if r.is_empty() || r.len() > 255 {
        return bad("1 to 255 bytes");
    }
    if r.starts_with('-') {
        return bad("starts with '-'");
    }
    if r == "@" || r.contains("..") || r.contains("@{") || r.contains("//") {
        return bad("'@', '..', '@{' or '//'");
    }
    if r.chars().any(|c| c.is_whitespace() || c.is_control() || sanitize::is_stripped(c) || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')) {
        return bad("whitespace, a control character or one of ~^:?*[\\");
    }
    if r.starts_with('/') || r.ends_with('/') || r.ends_with('.') {
        return bad("a leading or trailing '/', or a trailing '.'");
    }
    if r.split('/').any(|c| c.starts_with('.') || c.ends_with(".lock")) {
        return bad("a component starting with '.' or ending in '.lock'");
    }
    if component && (r.contains('/') || is_device_name(r)) {
        return bad("'/' or a device name in a directory name");
    }
    Ok(())
}

/// A transfer id (files write_begin/chunk/finish/abort): the id the connector issued, an op id
/// or any `^[A-Za-z0-9_-]{1,64}$` token. Never a path.
pub fn is_transfer_id(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_byte_names_never_panic_and_are_accepted() {
        // A multi-byte character at byte offsets 1, 2 and 3 (the old drive check sliced [1..3]).
        for p in ["naïve.txt", "abé", "ab€", "a中文", "é", "éa", "aé", "日本/語", "café", "a\u{301}b", "😀", "a😀", "ab😀", "aé\\b", "ñb\\c"] {
            assert!(check_path(p, false).is_ok(), "{p}");
            let _ = check_path(p, true);
            let _ = check_folder(p);
            let _ = check_ref_name(p, true);
        }
        assert!(check_path("/home/u/naïve/日本", true).is_ok());
        assert!(check_path("C:\\Users\\Zoë\\work", true).is_ok());
        assert!(check_path("ñ:\\x", true).is_err(), "not a drive letter");
    }

    #[test]
    fn exhaustive_short_strings_never_panic() {
        // Every string of up to 4 characters over an alphabet of separators, drive syntax, dots,
        // spaces and 1-, 2-, 3- and 4-byte characters.
        let alphabet = ['a', 'C', ':', '\\', '/', '.', ' ', '?', 'é', '€', '中', '😀', '\u{0}', '\u{202E}'];
        let mut words = vec![String::new()];
        for _ in 0..4 {
            let mut next = Vec::new();
            for w in &words {
                for c in alphabet {
                    let mut s = w.clone();
                    s.push(c);
                    next.push(s);
                }
            }
            for w in &next {
                let _ = check_path(w, true);
                let _ = check_path(w, false);
                let _ = check_folder(w);
                let _ = check_ref_name(w, false);
                let _ = check_ref_name(w, true);
                let _ = is_device_name(w);
            }
            words = next;
        }
        assert_eq!(words.len(), alphabet.len().pow(4));
    }

    #[test]
    fn relative_paths() {
        for ok in ["", "a", "src/main.rs", "a\\b", "./a", "a/./b", ".hidden", "a.b.c", "x.con/y", "console", "COM10", "LPT", "nul_", "a b"] {
            assert!(check_path(ok, false).is_ok(), "{ok}");
        }
        for bad in [
            "../etc",
            "a/../../b",
            "a\\..\\b",
            "/etc",
            "\\Users\\me\\.ssh\\id_ed25519",
            "/",
            "\\",
            "C:\\x",
            "C:rel",
            "a:ads",
            "a/b:stream",
            "\\\\?\\C:\\x",
            "\\\\.\\PhysicalDrive0",
            "//srv/share",
            "\\/srv",
            "CON",
            "con",
            "sub\\COM1.txt",
            "nul.tar.gz",
            "con.d/x",
            "Aux .txt",
            "lpt\u{b9}",
            "CONOUT$",
            "conin$.log",
            "dir./x",
            "dir /x",
            ".. /x",
            "...",
            "a\u{0}b",
            "a\nb",
            "a\u{202E}b",
        ] {
            assert!(check_path(bad, false).is_err(), "{bad:?}");
        }
        assert!(check_path(&"a".repeat(4097), false).is_err());
    }

    #[test]
    fn absolute_paths_and_folders() {
        for ok in ["/", "/home/u/p", "C:\\", "C:\\Users\\me", "z:\\a/b"] {
            assert!(check_path(ok, true).is_ok(), "{ok}");
            assert!(check_folder(ok).is_ok(), "{ok}");
        }
        for bad in ["", "relative/dir", "~", "~/src", "\\Users", "C:", "C:/x", "C:rel", "\\\\attacker\\share", "//attacker/share", "\\\\?\\C:\\x", "../../etc", "/home/../etc", "/home/u/NUL", "/srv/x."] {
            assert!(check_path(bad, true).is_err(), "{bad:?}");
        }
        assert!(check_folder("").is_ok(), "empty: the home folder");
        for bad in ["\\\\attacker.example\\share", "//attacker/share", "../../etc", "relative", "/a\nb", "C:\\CON\\x"] {
            assert!(check_folder(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn device_names() {
        for d in ["CON", "con", "Prn", "AUX", "nul", "COM1", "com9", "COM0", "LPT3", "lpt\u{b2}", "COM\u{b3}", "CONIN$", "conout$", "NUL.txt", "con .x", "COM1..", "aux.tar.gz"] {
            assert!(is_device_name(d), "{d}");
        }
        for n in ["CONS", "co", "COM", "COM10", "LPT1x", "xCON", "nul_", "console", "", ".", "..", "COMé", "LP€"] {
            assert!(!is_device_name(n), "{n}");
        }
    }

    #[test]
    fn ref_names() {
        for ok in ["main", "feature-x", "v1.2", "release_2026", "café"] {
            assert!(check_ref_name(ok, true).is_ok(), "{ok}");
        }
        for ok in ["origin/main", "feature/x/y"] {
            assert!(check_ref_name(ok, false).is_ok(), "{ok}");
            assert!(check_ref_name(ok, true).is_err(), "{ok}: '/' in a directory name");
        }
        for bad in [
            "",
            "-x",
            "--upload-pack=touch /tmp/pwn",
            "../../../home/u/.config/autostart",
            "/tmp/evil",
            "a/",
            "a//b",
            "a..b",
            "a@{1}",
            "@",
            "a.lock",
            "a/b.lock/c",
            ".hidden",
            "a/.b",
            "a.",
            "a b",
            "a~1",
            "a^",
            "a:b",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "a\u{1b}",
            "a\u{202E}",
        ] {
            assert!(check_ref_name(bad, false).is_err(), "{bad:?}");
            assert!(check_ref_name(bad, true).is_err(), "{bad:?}");
        }
        assert!(check_ref_name("CON", true).is_err());
        assert!(check_ref_name(&"a".repeat(256), false).is_err());
    }

    #[test]
    fn transfer_ids() {
        assert!(is_transfer_id("op_01hzx4p0a8m3k6r9t2w5y7z1c8"));
        assert!(is_transfer_id("0190b5a2-7c1d-7e3f-8a9b-0c1d2e3f4a5b"));
        for bad in ["", "../../../tmp/x\u{1b}[2J", "a/b", "a.b", "a b", &"x".repeat(65)] {
            assert!(!is_transfer_id(bad), "{bad:?}");
        }
    }
}
