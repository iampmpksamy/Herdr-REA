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

/// The code points HFS+ ignores in a name (git's `is_hfs_dotgit`): `.g\u{200c}it` is `.git` there.
fn is_hfs_ignorable(c: char) -> bool {
    matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}')
}

/// Whether a path component names git's own folder on some supported file system: `.git`
/// compared ASCII case-insensitively (case-insensitive file systems), with the code points HFS+
/// ignores removed and trailing dots and spaces dropped (Win32), or the NTFS 8.3 short name
/// `git~1` (git's `is_ntfs_dotgit` and `is_hfs_dotgit`).
pub fn is_git_dir_name(component: &str) -> bool {
    let s: String = component.chars().filter(|c| !is_hfs_ignorable(*c)).collect();
    let s = s.trim_end_matches(['.', ' ']);
    s.eq_ignore_ascii_case(".git") || s.eq_ignore_ascii_case("git~1")
}

/// `component` as a supported file system may take it: the code points HFS+ ignores removed and
/// trailing dots and spaces dropped (Win32), compared ASCII case-insensitively with `name`.
fn names(component: &str, name: &str) -> bool {
    let s: String = component.chars().filter(|c| !is_hfs_ignorable(*c)).collect();
    s.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(name)
}

/// Whether a name is `HEAD` on some supported file system (ASCII case-insensitive, with the code
/// points HFS+ ignores removed and trailing dots and spaces dropped): the file that makes a folder
/// a git directory (git's `is_git_directory` needs a valid `HEAD` in it, besides `objects/` and
/// `refs/`). S14 review round 2: no Files write ever creates or renames one. Round 3: that alone
/// does not keep a client from building a repository (a copy or a move could still produce a
/// folder holding a `HEAD`); the connector and the Hub's guard also never duplicate a folder that
/// is or holds a git directory, build copies under a reserved name, and never rename, move or
/// trash a git directory ([`check_write_path`]).
pub fn is_head_name(component: &str) -> bool {
    names(component, "HEAD")
}

/// Whether a name is `commondir` on some supported file system (as [`is_head_name`]): in a folder
/// that holds a `HEAD` it makes git take `objects/`, `refs/` and the `config` from the folder it
/// names (a linked worktree's git directory). S14 review round 3: reserved like `HEAD`, so no
/// client can point a git directory at a repository it wrote.
pub fn is_commondir_name(component: &str) -> bool {
    names(component, "commondir")
}

/// The marker every temporary file of an upload holds in its name (the connector's
/// `.<name>.rea-upload-<transfer>`). S14 review round 2: such names are reserved, so no client
/// can rename one of the person's files into an upload's temporary name (whose abort or failed
/// finish would then remove it) or rename an upload's temporary file away.
pub const UPLOAD_TEMP_MARK: &str = ".rea-upload-";

/// Whether a path component holds [`UPLOAD_TEMP_MARK`] (ASCII case-insensitive).
pub fn is_upload_temp_name(component: &str) -> bool {
    component.to_ascii_lowercase().contains(UPLOAD_TEMP_MARK)
}

/// The marker a copy under way holds in its name (the connector's `.<name>.rea-dup-<id>`: a
/// duplicate is built there and renamed to its copy name only once it is complete). S14 review
/// round 3: reserved, so no client can write into a copy while it is built.
pub const DUP_TEMP_MARK: &str = ".rea-dup-";

/// Whether a path component holds [`DUP_TEMP_MARK`] (ASCII case-insensitive).
pub fn is_dup_temp_name(component: &str) -> bool {
    component.to_ascii_lowercase().contains(DUP_TEMP_MARK)
}

/// The answer for a write that names a protected path ([`check_protected_path`]; the wire code
/// `protected_path`, S14 narrowing 2026-11-28).
pub const PROTECTED_PATH: &str = "names starting with '.' (dotfiles and dot-folders: .git, .gitattributes, .gitmodules, .gitignore, .config, .ssh, .bashrc and the like) and Windows short names such as GIT~1 are never created, changed, moved, copied or deleted from the Hub; change them on the machine itself";

/// Whether `s` (a path component, the code points HFS+ ignores removed) has the shape of an NTFS
/// 8.3 short name: a stem of 0 to 6 characters, the last `~`, digits (8 characters at most before
/// the extension), then an extension of 3 characters or fewer. Windows opens a long name through it
/// (`GITIGN~1` is `.gitignore` there), so a write never names one. The stem may hold a `~` itself
/// and may be empty (S14 narrowing review B8: `~LOCKX~1.ODT` is LibreOffice's `.~lock.x.odt#`,
/// `A~B~1` is `a~b.c~d`, and `~1` a short name too).
fn is_short_name(s: &str) -> bool {
    let (base, ext) = match s.rfind('.') {
        Some(i) if i > 0 => (&s[..i], &s[i + 1..]),
        _ => (s, ""),
    };
    let Some(t) = base.rfind('~') else { return false };
    let digits = &base[t + 1..];
    base[..t].chars().count() <= 6 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && base.len() <= 8 && ext.chars().count() <= 3 && !ext.contains('~')
}

/// Whether a path component is protected from every Files write (S14 narrowing 2026-11-28): it
/// starts with '.' (after the code points HFS+ ignores are removed: `\u{200c}.git` is `.git`
/// there), names git's own folder in any spelling ([`is_git_dir_name`], `git~1`), or has the shape
/// of an NTFS 8.3 short name ([`is_short_name`]). Trailing dots and spaces, ':' streams and device
/// names are refused before this by [`check_path`].
pub fn is_protected_component(c: &str) -> bool {
    let s: String = c.chars().filter(|c| !is_hfs_ignorable(*c)).collect();
    s.starts_with('.') || is_git_dir_name(c) || is_short_name(&s)
}

/// The Files write denylist (S14 narrowing, approved 2026-11-28): a write's path (mkdir, create,
/// upload, rename and move with their `to`, duplicate, trash) never has a component that
/// [`is_protected_component`]: no dotfile or dot-folder (`.git`, `.gitattributes`, `.gitmodules`,
/// `.config`, `.ssh`, `.bashrc`, ...), no `git~1`, no 8.3 short name. Five review rounds found new
/// ways for a planted dotfile to make git or a shell run a program; this closes the class instead
/// of each instance. Reads (list, stat, preview, download) are unchanged. Answered with
/// [`PROTECTED_PATH`] (wire code `protected_path`).
pub fn check_protected_path(p: &str) -> Result<(), String> {
    if p.split(['/', '\\']).filter(|c| !c.is_empty() && *c != ".").any(is_protected_component) {
        return Err(PROTECTED_PATH.into());
    }
    Ok(())
}

/// A path a client's **write** names, relative to a root (files mkdir, create, rename and move
/// with their `to`, duplicate, trash, uploads): [`check_path`], [`check_protected_path`] (S14
/// narrowing: callers that answer `protected_path` check it first), and
/// - no component that is git's own folder ([`is_git_dir_name`], TM-19, S14 review). git trusts
///   whatever `.git` holds: a planted `.git/config` (a `filter.<x>.clean` driver,
///   `core.fsmonitor`, `core.worktree`) or a `.git` file (`gitdir: <another repository>`) would
///   make the next git command run a program or act on a repository outside the roots;
/// - a last component that is not `HEAD` ([`is_head_name`], S14 review round 2) or `commondir`
///   ([`is_commondir_name`], round 3): with `HEAD`, `objects/`, `refs/` and a `config`, any
///   folder is a (bare) repository that git discovers and trusts without a `.git` component, and
///   `commondir` points one at another folder's `config`;
/// - no component holding an upload's or a copy's temporary mark ([`is_upload_temp_name`],
///   [`is_dup_temp_name`]).
///
/// This is the lexical part only. A name rule cannot stop a copy or a move from producing a folder
/// that holds a `HEAD` (S14 review round 3: a duplicate of the person's `.bare` raced by a client's
/// rename into the copy), so the connector also refuses every write inside a folder that holds
/// `HEAD` or `commondir` (checked on each folder at write time), never duplicates a folder that is
/// or holds one, builds every copy under a reserved name, and never renames, moves or trashes a
/// folder that holds one; the Hub's guard does the same on its machines.
///
/// Reads (list, preview, download) may still name `.git` and `HEAD`.
pub fn check_write_path(p: &str) -> Result<(), String> {
    check_path(p, false)?;
    let comps: Vec<&str> = p.split(['/', '\\']).filter(|c| !c.is_empty() && *c != ".").collect();
    if comps.iter().any(|c| is_git_dir_name(c)) {
        return Err("'.git' is git's own folder: nothing in it is created, changed, moved or deleted from the Hub".into());
    }
    if comps.last().is_some_and(|c| is_head_name(c)) {
        return Err("'HEAD' makes a folder a git repository: no file or folder of that name is created, renamed or moved from the Hub".into());
    }
    if comps.last().is_some_and(|c| is_commondir_name(c)) {
        return Err("'commondir' points a git repository's folder at another one: no file or folder of that name is created, renamed or moved from the Hub".into());
    }
    if comps.iter().any(|c| is_upload_temp_name(c)) {
        return Err("names holding '.rea-upload-' are reserved for uploads under way".into());
    }
    if comps.iter().any(|c| is_dup_temp_name(c)) {
        return Err("names holding '.rea-dup-' are reserved for copies under way".into());
    }
    check_protected_path(p)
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

    /// S14 review: writes never name git's own folder, in any spelling a supported file system
    /// takes for it; reads still may, and names that merely start with `.git` are fine.
    #[test]
    fn writes_never_name_the_git_folder() {
        for bad in [".git", ".git/config", "a/.git", "a/.git/hooks/pre-commit", ".GIT", "sub\\.Git\\config", "GIT~1", "a/git~1/x", ".g\u{200c}it/config", "\u{feff}.git", ".gi\u{206a}t"] {
            assert!(check_write_path(bad).is_err(), "{bad:?}");
        }
        for ok in ["", "a", "x.git", "git", "my.git.d/x", "gitignore"] {
            assert!(check_write_path(ok).is_ok(), "{ok:?}");
        }
        // S14 narrowing: every dot name is refused for writes now (it was allowed before).
        for bad in [".gitignore", ".gitattributes", ".github/workflows/ci.yml", ".git2", "git~2", "a/.gitmodules"] {
            assert!(check_write_path(bad).is_err(), "{bad:?}");
        }
        // The lexical rules still apply first.
        for bad in ["../x", "/etc/x", "a:b", "CON"] {
            assert!(check_write_path(bad).is_err(), "{bad:?}");
        }
        assert!(check_path(".git/config", false).is_ok(), "reads may name it");
        assert!(is_git_dir_name(".Git") && !is_git_dir_name(".gitx"));
    }

    /// S14 review round 2: a write never names `HEAD` as its last component (any case or
    /// spelling), so no client builds a repository without a `.git` component; and names holding
    /// an upload's temporary mark are reserved.
    #[test]
    fn writes_never_create_a_head_or_take_an_upload_temporary_name() {
        for bad in ["HEAD", "head", "a/Head", "x/y/HEAD", "sub\\hEaD", "HE\u{200c}AD", "\u{feff}HEAD", "a/./HEAD", "HEAD/"] {
            assert!(check_write_path(bad).is_err(), "{bad:?}");
        }
        for bad in [".f.rea-upload-tr_0a", "a/.x.REA-UPLOAD-tr_1", ".rea-upload-tr_ff", "d.rea-upload-x/y"] {
            assert!(check_write_path(bad).is_err(), "{bad:?}");
        }
        for ok in ["HEADS", "head.txt", "HEAD_backup", "a/HEAD/b", "ORIG_HEAD", "FETCH_HEAD", "objects", "refs/heads/main", "config", "rea-upload"] {
            assert!(check_write_path(ok).is_ok(), "{ok:?}");
        }
        assert!(is_head_name("HEAD") && is_head_name("Head") && !is_head_name("HEADS"));
        assert!(is_upload_temp_name(".a.rea-upload-tr_1") && !is_upload_temp_name("a.rea-upload"));
        // Reads may name it.
        assert!(check_path("HEAD", false).is_ok());
    }

    /// S14 review round 3: `commondir` is reserved like `HEAD` (it points a git directory at
    /// another folder's config), and so are names holding a copy's temporary mark (a duplicate is
    /// built there, out of every client's reach, until it is complete).
    #[test]
    fn writes_never_create_a_commondir_or_take_a_copy_temporary_name() {
        for bad in ["commondir", "a/CommonDir", "x/COMMONDIR", "common\u{200d}dir", "sub\\commondir"] {
            assert!(check_write_path(bad).unwrap_err().contains("commondir"), "{bad:?}");
        }
        assert!(check_write_path("\u{feff}commondir").is_err(), "refused (as a control character first)");
        for bad in [".a.rea-dup-0123abcd", "x/.B.REA-DUP-1/y", ".rea-dup-ff", "d.rea-dup-/z"] {
            assert!(check_write_path(bad).unwrap_err().contains("reserved"), "{bad:?}");
        }
        for ok in ["commondirs", "commondir.txt", "a/commondir/b", "my-commondir", "rea-dup", "a copy", "a copy 2.txt"] {
            assert!(check_write_path(ok).is_ok(), "{ok:?}");
        }
        assert!(is_commondir_name("commondir") && !is_commondir_name("commondir2"));
        assert!(is_dup_temp_name(".x.rea-dup-1") && !is_dup_temp_name("x.rea-dup"));
        assert!(check_path("commondir", false).is_ok(), "reads may name it");
    }

    /// S14 narrowing (2026-11-28): no write names a dotfile or dot-folder anywhere in its path, in
    /// any spelling a supported file system takes for it, nor `git~1` or an 8.3 short name; reads
    /// stay as they were.
    #[test]
    fn writes_never_name_a_dot_component_or_a_short_name() {
        for bad in [
            ".git",
            ".git/config",
            ".gitattributes",
            ".gitmodules",
            ".gitignore",
            "sub/.gitattributes",
            ".config",
            ".config/fish/config.fish",
            ".ssh/authorized_keys",
            ".bashrc",
            "a/.bashrc",
            "dotfiles/.vimrc",
            "a\\.profile",
            ".x",
            "./.bashrc",
            ".\u{200c}bashrc",
            "\u{200c}.bashrc",
            "\u{206a}.git/config",
            "git~1",
            "GIT~1/config",
            "GITIGN~1",
            "a/BASHRC~1",
            "PROGRA~1/x",
            "ab~12.txt",
            "x/.rea-upload",
            // S14 narrowing review B8: the last `~` counts, and the stem may hold one or be empty.
            "~LOCKX~1.ODT",
            "a/~lockx~1.odt",
            "A~B~1",
            "~1",
            "~12.TXT",
        ] {
            assert_eq!(check_protected_path(bad), Err(PROTECTED_PATH.to_owned()), "{bad:?}");
            assert!(check_write_path(bad).is_err(), "{bad:?}");
        }
        for ok in ["", "a", "a.b", "bashrc", "dot-bashrc", "x.git", "dir/file.txt", "a~b", "foo~", "abcdefg~1", "a~1x", "a~1.long", "a.~1", "~$report.docx", "~lock~", "abcd~ef~1", "naïve.txt", "notes v1.2.md"] {
            assert!(check_protected_path(ok).is_ok(), "{ok:?}");
        }
        // Reads may still name every one of them.
        for read in [".gitattributes", ".config/x", ".bashrc", "GITIGN~1"] {
            assert!(check_path(read, false).is_ok(), "{read:?}");
        }
        assert!(is_short_name("GIT~1") && is_short_name("a~1.txt") && !is_short_name("abcdefg~1") && !is_short_name("a~1.long"));
        assert!(is_short_name("~LOCKX~1.ODT") && is_short_name("A~B~1") && is_short_name("~1") && !is_short_name("abcd~ef~1"), "B8: the last '~', an empty stem");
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
