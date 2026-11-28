//! Windows: canonicalize-then-prefix against the canonical root (case-insensitive,
//! [`crate::policy::within`]), with the handles checked again (TM-19's "folder swapped during an
//! operation", S14 review):
//! - every write **pins** the folder it acts in: the folder is opened without following a final
//!   reparse point (`FILE_FLAG_OPEN_REPARSE_POINT`) and without `FILE_SHARE_DELETE`, so while the
//!   op runs that folder cannot be renamed, moved, deleted or swapped for a junction; the pinned
//!   handle's final path (`GetFinalPathNameByHandleW`) must be inside the root, right before the
//!   write;
//! - what a write creates (a file, a folder, an upload's temporary file, a duplicate's files and
//!   folders) is opened without following a reparse point and its final path checked inside;
//!   outside, it is deleted again through its own handle and the op is refused;
//! - reads are checked again on the opened handle's final path, and a duplicate's sources are
//!   opened without following a final reparse point (a source swapped for a link is refused);
//!   a listing enumerates through a handle of the folder itself (`FileIdBothDirectoryInfo`),
//!   whose final path was checked inside the root (S14 review round 2: no second lookup by path);
//! - the folder a write acts in is the one its components name (its pinned handle's final path
//!   is `<root>\<components>`: no link or junction on the way), and neither it nor any folder
//!   from the root down to it is a git directory (it holds `HEAD` or `commondir`), S14 review
//!   round 2; a rename, move or trash never takes a shared or start folder or one that holds one;
//! - an upload's temporary file is only ever deleted through its own handle, and moved in only
//!   while its name still names that file (volume serial and file index);
//! - S14 review round 3: a duplicate never copies a folder that is or holds a git directory (the
//!   source, every folder measured and every folder copied), is built under a reserved hidden name
//!   and moved to its copy name (never replacing) only once complete, and a failed copy is
//!   removed; a rename, move or trash never takes a git directory; nothing in the app home is read
//!   or written, nor git's own settings written ([`super::Private`], by canonical and final path).
//!
//! Writes refuse a final reparse point (symlink or junction), never replace (`create_new`,
//! `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`), and delete to the Recycle Bin only on a
//! drive that has one. The lexical rules (no `:` stream, device name, `\\?\` or UNC prefix, no
//! `.git` for writes) were applied before. Residual risks, for S17's Windows runner (open-items
//! row 27): a rename of an *ancestor* of the pinned folder while an op runs (Windows refuses to
//! rename a folder while a handle inside it is open, which this relies on but cannot test here),
//! and an item too large for the Recycle Bin, for which the shell asks the desktop's person
//! "permanently delete?" (`FOF_WANTNUKEWARNING`; nothing is deleted unless they answer yes).
//! Compile-checked only here; the junction, stream, device-name and `\\?\` tests run on S17's
//! Windows runner.
#![allow(unsafe_code)]

use super::{APP_HOME, DUP_MAX_BYTES, DUP_MAX_DEPTH, DUP_MAX_ENTRIES, Entry, Fail, GIT_DIR_MARKERS, HOLDS_GIT_DIR, HOLDS_PROTECTED, IN_GIT_DIR, IS_GIT_DIR, LINK, LIST_READ_MAX, OUTSIDE, Private, R, Read, SHARED_FOLDER, copy_name, dup_temp_name, exists, invalid, not_found, protected, protected_name, refused, shown};
use rea_protocol::wire_connector::ErrorCode;
use std::ffi::OsString;
use std::io::{Read as _, Seek, SeekFrom, Write as _};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_ID_BOTH_DIR_INFO,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, FileIdBothDirectoryInfo, FileIdBothDirectoryRestartInfo, GetFileInformationByHandle, GetFileInformationByHandleEx, GetFinalPathNameByHandleW, MoveFileExW,
    SetFileInformationByHandle,
};
use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW, SHQUERYRBINFO, SHQueryRecycleBinW};

/// A known folder's path (`SHGetKnownFolderPath`, not created or verified), or None.
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};
    let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: `id` is a valid GUID for the call; `p` receives a CoTaskMemAlloc'd NUL-terminated
    // string (or null), read before it is freed once with CoTaskMemFree (null is fine there).
    let hr = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, std::ptr::null_mut(), &mut p) };
    let out = if hr >= 0 && !p.is_null() {
        // SAFETY: `p` points to a NUL-terminated UTF-16 string owned by the call's allocation.
        let len = (0..).take_while(|&i| unsafe { *p.add(i) } != 0).count();
        // SAFETY: `len` UTF-16 units before the NUL are readable.
        Some(PathBuf::from(OsString::from_wide(unsafe { std::slice::from_raw_parts(p, len) })))
    } else {
        None
    };
    // SAFETY: freed once; null is allowed.
    unsafe { CoTaskMemFree(p as *const core::ffi::c_void) };
    out.filter(|p| p.is_absolute())
}

/// This user's AppData and Startup/PowerShell places (S14 narrowing review B1), from the known
/// folders RoamingAppData, LocalAppData, Documents (OneDrive can move it) and Startup; Documents
/// falls back to `<home>\Documents`.
pub fn known_places(home: Option<&Path>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, FOLDERID_LocalAppData, FOLDERID_RoamingAppData, FOLDERID_Startup};
    let documents = known_folder(&FOLDERID_Documents).or_else(|| home.map(|h| h.join("Documents")));
    super::Places::windows_places(known_folder(&FOLDERID_RoamingAppData).as_deref(), known_folder(&FOLDERID_LocalAppData).as_deref(), documents.as_deref(), known_folder(&FOLDERID_Startup).as_deref())
}

/// A name as Windows compares names (S17 review): each UTF-16 unit through the system's upcase
/// table (`RtlUpcaseUnicodeChar`; NTFS compares names with the copy each volume was formatted
/// with). ASCII directly (the table maps only `a`-`z` there).
pub fn upcase(name: &str) -> String {
    use windows_sys::Wdk::System::SystemServices::RtlUpcaseUnicodeChar;
    if name.is_ascii() {
        return name.to_ascii_uppercase();
    }
    // SAFETY: RtlUpcaseUnicodeChar takes one UTF-16 unit by value and returns one; no pointers.
    let units: Vec<u16> = name.encode_utf16().map(|u| unsafe { RtlUpcaseUnicodeChar(u) }).collect();
    String::from_utf16_lossy(&units)
}

fn io(e: std::io::Error, name: &str) -> Fail {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => not_found(),
        AlreadyExists => exists(name),
        PermissionDenied => Fail::new(ErrorCode::Internal, "permission denied on this machine"),
        NotADirectory => invalid("a part of the path is not a folder"),
        IsADirectory => invalid("it is a folder"),
        StorageFull => Fail::new(ErrorCode::Internal, "the disk is full on this machine"),
        _ => Fail::new(ErrorCode::Internal, format!("the file system refused it ({})", e.kind())),
    }
}

fn reparse(m: &std::fs::Metadata) -> bool {
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

fn mtime_ms(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn entry(name: &str, m: &std::fs::Metadata) -> Entry {
    let kind = if reparse(m) || m.file_type().is_symlink() {
        "link"
    } else if m.is_dir() {
        "folder"
    } else if m.is_file() {
        "file"
    } else {
        "other"
    };
    Entry { name: name.to_owned(), kind, size: if kind == "file" { m.len() } else { 0 }, mtime_ms: mtime_ms(m) }
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// `\\?\C:\x` → `C:\x`, `\\?\UNC\srv\x` → `\\srv\x` (the shell's file operations take no
/// verbatim paths).
fn plain(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    s.strip_prefix(r"\\?\").map(PathBuf::from).unwrap_or_else(|| p.to_path_buf())
}

/// The path an open handle names now.
fn final_path(f: &std::fs::File) -> Option<PathBuf> {
    let h = f.as_raw_handle();
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: `buf` is a writable buffer of `buf.len()` u16s; `h` is a live handle of `f`.
        let n = unsafe { GetFinalPathNameByHandleW(h as _, buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
        if n == 0 {
            return None;
        }
        if n < buf.len() {
            buf.truncate(n);
            return Some(PathBuf::from(OsString::from_wide(&buf)));
        }
        buf.resize(n + 1, 0);
    }
}

/// The same path (case-insensitive, as NTFS compares names).
fn same_path(a: &Path, b: &Path) -> bool {
    crate::policy::within(a, b) && crate::policy::within(b, a)
}

/// Opens `p` without following a final reparse point, sharing read and write but **not delete**:
/// while the handle is open the entry cannot be renamed, moved or deleted. `delete`: the handle
/// may delete it ([`delete_by_handle`]).
fn open_pinned(p: &Path, dir: bool, delete: bool) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | if dir { FILE_FLAG_BACKUP_SEMANTICS } else { 0 });
    if delete {
        o.access_mode(FILE_GENERIC_READ | DELETE);
    }
    o.open(p)
}

/// Opens `p` for its attributes only (sharing everything, so no open handle of the file conflicts),
/// never following a final reparse point: to read what a name names ([`identity`]).
fn open_attrs(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
}

/// A new file (never an existing name, never through a final link), its handle able to delete
/// it again.
fn create_new_file(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().write(true).create_new(true).access_mode(FILE_GENERIC_WRITE | DELETE).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(p)
}

/// Deletes the entry an open handle (with `DELETE` access) names, wherever it is now.
fn delete_by_handle(f: &std::fs::File) -> bool {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: `info` lives on this frame and its size is passed; the handle is live.
    unsafe { SetFileInformationByHandle(f.as_raw_handle() as _, FileDispositionInfo, (&info as *const FILE_DISPOSITION_INFO).cast(), std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32) != 0 }
}

/// A file's volume serial number and file index (what names it, wherever it is).
fn identity(f: &std::fs::File) -> Option<(u64, u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `info` is a sized, writable struct on this frame; the handle is live.
    if unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) } == 0 {
        return None;
    }
    Some((u64::from(info.dwVolumeSerialNumber), (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)))
}

/// What a path through a link or junction is answered (writes never go through one).
const LINKED: &str = "the path goes through a link that is not followed here";

/// Whether a folder holds one of [`GIT_DIR_MARKERS`]: a git directory.
fn has_git_marker(dir: &Path) -> bool {
    GIT_DIR_MARKERS.iter().any(|m| std::fs::symlink_metadata(dir.join(m)).is_ok())
}

/// A folder that is no git directory: it holds none of [`GIT_DIR_MARKERS`].
fn git_free(dir: &Path) -> R<()> {
    if has_git_marker(dir) {
        return Err(refused(IN_GIT_DIR));
    }
    Ok(())
}

/// The policy's shared and start folders and every folder above them, and the private folders
/// ([`Private`]) and every folder above them: a rename, move or trash never takes one of them
/// (S14 review rounds 2 and 3).
#[derive(Debug, Default)]
pub struct Protected(Vec<(PathBuf, &'static str)>);

impl Protected {
    /// `roots`: canonical folders.
    pub fn new(roots: &[PathBuf], private: &Private) -> Protected {
        let mut v: Vec<(PathBuf, &'static str)> = roots.iter().flat_map(|r| r.ancestors().map(|a| (a.to_path_buf(), SHARED_FOLDER))).collect();
        for (p, why) in private.hidden.iter().map(|p| (p, APP_HOME)).chain(private.kept_all()) {
            v.extend(p.ancestors().map(|a| (a.to_path_buf(), why)));
        }
        Protected(v)
    }

    fn holds(&self, p: &Path) -> Option<&'static str> {
        self.0.iter().find(|(x, _)| same_path(x, p)).map(|(_, why)| *why)
    }
}

/// Removes an upload's temporary file an earlier run left behind (the journal, at start): opened
/// without following a reparse point, a regular file with the recorded volume and file index,
/// deleted through its own handle.
pub fn remove_left_temp(path: &Path, id: (u64, u64)) {
    let Ok(f) = open_pinned(path, false, true) else { return };
    if f.metadata().is_ok_and(|m| m.is_file() && !reparse(&m)) && identity(&f) == Some(id) {
        delete_by_handle(&f);
    }
}

/// `FILETIME` (100 ns since 1601) as milliseconds since 1970.
fn filetime_ms(t: i64) -> u64 {
    u64::try_from(t).ok().and_then(|t| t.checked_sub(116_444_736_000_000_000)).map(|t| t / 10_000).unwrap_or(0)
}

/// MoveFileExW without MOVEFILE_REPLACE_EXISTING: an existing target is never replaced.
fn move_raw(from: &Path, to: &Path) -> std::io::Result<()> {
    let (f, t) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated wide strings that outlive the call.
    let ok = unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), 0) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// [`move_raw`], answered for a person.
fn move_noreplace(from: &Path, to: &Path, name: &str) -> R<()> {
    move_raw(from, to).map_err(|e| io(e, name))
}

/// One shared folder (its canonical path).
pub struct Root {
    path: PathBuf,
    /// What no op reads or writes ([`Private`]).
    private: Private,
}

impl Root {
    pub fn open(path: &Path) -> R<Root> {
        Ok(Root { path: path.to_path_buf(), private: Private::default() })
    }

    /// The folders no op of this root reads or writes ([`Private`]).
    pub fn with_private(mut self, private: &Private) -> Root {
        self.private = private.clone();
        self
    }

    /// Refuses a read of `p` (a canonical or final path) in a hidden folder.
    fn readable(&self, p: &Path) -> R<()> {
        if self.private.hides(p) { Err(refused(APP_HOME)) } else { Ok(()) }
    }

    fn join(&self, comps: &[&str]) -> PathBuf {
        let mut p = self.path.clone();
        for c in comps {
            p.push(c);
        }
        p
    }

    fn inside(&self, p: &Path) -> bool {
        crate::policy::within(p, &self.path)
    }

    /// A folder under the root, canonical.
    fn dir(&self, comps: &[&str]) -> R<PathBuf> {
        let c = std::fs::canonicalize(self.join(comps)).map_err(|e| io(e, comps.last().copied().unwrap_or("")))?;
        if !self.inside(&c) {
            return Err(refused(OUTSIDE));
        }
        if !c.is_dir() {
            return Err(invalid("a part of the path is not a folder"));
        }
        Ok(c)
    }

    /// Pins folder `dir` (see the module doc): still a folder, no reparse point, and its handle's
    /// final path inside the root.
    fn pin(&self, dir: &Path) -> R<std::fs::File> {
        let f = open_pinned(dir, true, false).map_err(|e| io(e, ""))?;
        let m = f.metadata().map_err(|e| io(e, ""))?;
        if reparse(&m) || !m.is_dir() || !final_path(&f).is_some_and(|p| self.inside(&p)) {
            return Err(refused(OUTSIDE));
        }
        Ok(f)
    }

    /// Something just created at `f`: inside the root, or deleted again (through its handle) and
    /// refused.
    fn created_inside(&self, f: &std::fs::File) -> R<()> {
        if final_path(f).is_some_and(|p| self.inside(&p)) {
            return Ok(());
        }
        delete_by_handle(f);
        Err(refused(OUTSIDE))
    }

    fn parent<'a>(&self, comps: &[&'a str]) -> R<(PathBuf, &'a str)> {
        let (name, parents) = comps.split_last().ok_or_else(|| refused("the shared folder itself"))?;
        Ok((self.dir(parents)?, name))
    }

    /// The parent of `comps`, pinned for a write (the pin lives as long as the returned handle):
    /// the folder its components name (no link or junction on the way: S14 review round 2), and
    /// no git directory from the root down to it.
    fn parent_pinned<'a>(&self, comps: &[&'a str]) -> R<(PathBuf, &'a str, std::fs::File)> {
        let (dir, name) = self.parent(comps)?;
        let pin = self.pin(&dir)?;
        let parents = &comps[..comps.len() - 1];
        if !final_path(&pin).is_some_and(|p| same_path(&p, &self.join(parents))) {
            return Err(refused(LINKED));
        }
        let mut cur = self.path.clone();
        git_free(&cur)?;
        for c in parents {
            cur.push(c);
            git_free(&cur)?;
        }
        if let Some(why) = self.private.keeps(&dir.join(name)) {
            return Err(refused(why));
        }
        Ok((dir, name, pin))
    }

    /// An existing entry that is no reparse point (every write refuses a final link: TM-19), in
    /// its pinned parent.
    fn existing<'a>(&self, comps: &[&'a str]) -> R<(PathBuf, &'a str, std::fs::Metadata, std::fs::File)> {
        let (dir, name, pin) = self.parent_pinned(comps)?;
        let m = std::fs::symlink_metadata(dir.join(name)).map_err(|e| io(e, name))?;
        if reparse(&m) || m.file_type().is_symlink() {
            return Err(refused(LINK));
        }
        Ok((dir, name, m, pin))
    }

    /// An existing entry a rename, move or trash takes (S14 review rounds 2 and 3): never a git
    /// directory, a private folder or one that holds one, a shared or start folder or one that
    /// holds one.
    fn movable<'a>(&self, comps: &[&'a str], protected: &Protected) -> R<(PathBuf, &'a str, std::fs::Metadata, std::fs::File)> {
        let (dir, name, m, pin) = self.existing(comps)?;
        let path = dir.join(name);
        if let Some(why) = self.private.held_by(&path, false).or_else(|| protected.holds(&path)) {
            return Err(refused(why));
        }
        if m.is_dir() && has_git_marker(&path) {
            return Err(refused(IS_GIT_DIR));
        }
        Ok((dir, name, m, pin))
    }

    /// A folder a duplicate may read (S14 review round 3): no git directory, no hidden private
    /// folder.
    fn copyable(&self, dir: &Path) -> R<()> {
        if has_git_marker(dir) {
            return Err(refused(HOLDS_GIT_DIR));
        }
        self.readable(&std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()))
    }

    /// The folder's entries, read through a handle of the folder itself (S14 review round 2: the
    /// handle's final path is checked inside the root and the enumeration never looks the path up
    /// again, so a folder swapped meanwhile is never listed).
    pub fn list(&self, comps: &[&str]) -> R<(Vec<Entry>, bool, u64)> {
        let dir = self.dir(comps)?;
        let h = open_pinned(&dir, true, false).map_err(|e| io(e, ""))?;
        let m = h.metadata().map_err(|e| io(e, ""))?;
        let fin = final_path(&h);
        if !m.is_dir() || !fin.as_deref().is_some_and(|p| self.inside(p)) {
            return Err(refused(OUTSIDE));
        }
        if let Some(p) = &fin {
            self.readable(p)?;
        }
        let (mut entries, mut truncated, mut skipped) = (Vec::new(), false, 0u64);
        // 64 KiB, 8-byte aligned (the records hold 64-bit fields).
        let mut buf = vec![0u64; 8 * 1024];
        let bytes_len = buf.len() * 8;
        let mut class = FileIdBothDirectoryRestartInfo;
        use std::mem::offset_of;
        let (o_next, o_write, o_eof, o_attr, o_len, o_name) = (
            offset_of!(FILE_ID_BOTH_DIR_INFO, NextEntryOffset),
            offset_of!(FILE_ID_BOTH_DIR_INFO, LastWriteTime),
            offset_of!(FILE_ID_BOTH_DIR_INFO, EndOfFile),
            offset_of!(FILE_ID_BOTH_DIR_INFO, FileAttributes),
            offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength),
            offset_of!(FILE_ID_BOTH_DIR_INFO, FileName),
        );
        'read: loop {
            // SAFETY: `buf` is writable for `bytes_len` bytes; the handle is live.
            let ok = unsafe { GetFileInformationByHandleEx(h.as_raw_handle() as _, class, buf.as_mut_ptr().cast(), bytes_len as u32) };
            class = FileIdBothDirectoryInfo;
            if ok == 0 {
                let e = std::io::Error::last_os_error();
                // ERROR_NO_MORE_FILES: the end of the folder.
                if e.raw_os_error() == Some(18) {
                    break;
                }
                return Err(io(e, ""));
            }
            // SAFETY: `buf` holds `bytes_len` initialized bytes (u64s viewed as bytes).
            let b: &[u8] = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes_len) };
            let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
            let i64_at = |o: usize| b.get(o..o + 8).map(|x| i64::from_le_bytes([x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7]]));
            let mut off = 0usize;
            loop {
                let (Some(next), Some(write), Some(eof), Some(attr), Some(len)) = (u32_at(off + o_next), i64_at(off + o_write), i64_at(off + o_eof), u32_at(off + o_attr), u32_at(off + o_len)) else { break 'read };
                let Some(raw) = b.get(off + o_name..off + o_name + len as usize) else { break 'read };
                let wide: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                match String::from_utf16(&wide) {
                    Ok(name) if name == "." || name == ".." => {}
                    Ok(_) if entries.len() >= LIST_READ_MAX => {
                        truncated = true;
                        break 'read;
                    }
                    Ok(name) => {
                        let kind = if attr & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                            "link"
                        } else if attr & FILE_ATTRIBUTE_DIRECTORY != 0 {
                            "folder"
                        } else {
                            "file"
                        };
                        let size = if kind == "file" { u64::try_from(eof).unwrap_or(0) } else { 0 };
                        entries.push(Entry { name, kind, size, mtime_ms: filetime_ms(write) });
                    }
                    Err(_) => skipped += 1,
                }
                if next == 0 {
                    break;
                }
                off += next as usize;
            }
        }
        Ok((entries, truncated, skipped))
    }

    pub fn stat(&self, comps: &[&str]) -> R<Entry> {
        if comps.is_empty() {
            self.readable(&self.path)?;
            let m = std::fs::metadata(&self.path).map_err(|e| io(e, ""))?;
            return Ok(entry("", &m));
        }
        let (dir, name) = self.parent(comps)?;
        self.readable(&dir.join(name))?;
        let m = std::fs::symlink_metadata(dir.join(name)).map_err(|e| io(e, name))?;
        Ok(entry(name, &m))
    }

    pub fn read(&self, comps: &[&str], offset: u64, max: usize) -> R<Read> {
        let name = comps.last().copied().unwrap_or("");
        let c = std::fs::canonicalize(self.join(comps)).map_err(|e| io(e, name))?;
        if !self.inside(&c) {
            return Err(refused(OUTSIDE));
        }
        let mut f = std::fs::File::open(&c).map_err(|e| io(e, name))?;
        // The opened file itself must still be inside (a link swapped in after the check), and in
        // no hidden folder (S14 review round 3).
        let fin = final_path(&f);
        if !fin.as_deref().is_some_and(|p| self.inside(p)) {
            return Err(refused(OUTSIDE));
        }
        if let Some(p) = &fin {
            self.readable(p)?;
        }
        let m = f.metadata().map_err(|e| io(e, name))?;
        if !m.is_file() {
            return Err(invalid("not a file"));
        }
        f.seek(SeekFrom::Start(offset)).map_err(|e| io(e, name))?;
        let mut bytes = Vec::with_capacity(max.min(1 << 20));
        (&mut f).take(max as u64).read_to_end(&mut bytes).map_err(|_| Fail::new(ErrorCode::Internal, "the file could not be read"))?;
        Ok(Read { bytes, size: m.len(), mtime_ms: mtime_ms(&m) })
    }

    pub fn mkdir(&self, comps: &[&str]) -> R<()> {
        let (dir, name, _pin) = self.parent_pinned(comps)?;
        self.new_dir(&dir.join(name), name).map(drop)
    }

    /// A new folder at `p` (never an existing name), checked inside; its handle pins it.
    fn new_dir(&self, p: &Path, name: &str) -> R<std::fs::File> {
        std::fs::create_dir(p).map_err(|e| io(e, name))?;
        let f = open_pinned(p, true, true).map_err(|e| io(e, name))?;
        self.created_inside(&f)?;
        Ok(f)
    }

    pub fn create(&self, comps: &[&str]) -> R<()> {
        let (dir, name, _pin) = self.parent_pinned(comps)?;
        let f = create_new_file(&dir.join(name)).map_err(|e| io(e, name))?;
        self.created_inside(&f)
    }

    pub fn rename(&self, from: &[&str], to: &[&str], protected: &Protected) -> R<()> {
        let (fd, fname, _, _from_pin) = self.movable(from, protected)?;
        let (td, tname, _to_pin) = self.parent_pinned(to)?;
        if let Some(why) = self.private.held_by(&td.join(tname), false) {
            return Err(refused(why));
        }
        move_noreplace(&fd.join(fname), &td.join(tname), tname)
    }

    /// S14 review round 3: never a folder that is or holds a git directory or a hidden private
    /// folder; built under a reserved hidden name, moved to its copy name (never replacing) only
    /// once complete, and removed when it fails.
    pub fn duplicate(&self, comps: &[&str]) -> R<String> {
        let (dir, name, m, _pin) = self.existing(comps)?;
        let src = dir.join(name);
        if let Some(why) = self.private.held_by(&src, true) {
            return Err(refused(why));
        }
        let folder = m.is_dir();
        if !folder && !m.is_file() {
            return Err(invalid("only files and folders can be duplicated"));
        }
        if folder {
            self.copyable(&src)?;
            let mut budget = (0u64, 0u64);
            self.measure(&src, 0, &mut budget)?;
        }
        let temp = dir.join(dup_temp_name(name));
        let remove = |t: &Path| {
            let _ = if folder { std::fs::remove_dir_all(t) } else { std::fs::remove_file(t) };
        };
        let r = if folder { self.copy_dir(&src, &temp, 0, &mut (0, 0)) } else { self.copy_file(&src, &temp) };
        if let Err(f) = r {
            remove(&temp);
            return Err(f);
        }
        for n in 1..=1000 {
            let copy = copy_name(name, n, folder);
            match move_raw(&temp, &dir.join(&copy)) {
                Ok(()) => return Ok(copy),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    remove(&temp);
                    return Err(io(e, &copy));
                }
            }
        }
        remove(&temp);
        Err(invalid("no free copy name"))
    }

    /// The Recycle Bin of the entry's drive; refused (nothing deleted) on a drive without one,
    /// where the shell would delete for good.
    pub fn trash(&self, comps: &[&str], _home_trash: Option<&Path>, protected: &Protected) -> R<()> {
        let (dir, name, _, _pin) = self.movable(comps, protected)?;
        let target = plain(&dir.join(name));
        let drive: PathBuf = target.components().take(2).collect();
        let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
        let d = wide(&drive);
        // SAFETY: `d` is NUL-terminated; `info` is a valid, sized struct on this frame.
        if unsafe { SHQueryRecycleBinW(d.as_ptr(), &mut info) } != 0 {
            return Err(Fail::new(ErrorCode::Internal, "this drive has no Recycle Bin; nothing was deleted"));
        }
        // pFrom is a list of NUL-terminated paths ending with an empty one.
        let mut from = wide(&target);
        from.push(0);
        let mut op = SHFILEOPSTRUCTW {
            hwnd: std::ptr::null_mut(),
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            pTo: std::ptr::null(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING) as u16,
            fAnyOperationsAborted: 0,
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: std::ptr::null(),
        };
        // SAFETY: `op` points at `from`, which outlives the call.
        let rc = unsafe { SHFileOperationW(&mut op) };
        if rc != 0 || op.fAnyOperationsAborted != 0 {
            return Err(Fail::new(ErrorCode::Internal, "it could not be moved to the Recycle Bin; nothing was deleted"));
        }
        Ok(())
    }

    pub fn upload(&self, comps: &[&str], transfer: &str) -> R<Upload> {
        let (dir, name, pin) = self.parent_pinned(comps)?;
        if std::fs::symlink_metadata(dir.join(name)).is_ok() {
            return Err(exists(name));
        }
        let temp = dir.join(if name.len() + transfer.len() + 16 <= 255 { format!(".{name}.rea-upload-{transfer}") } else { format!(".rea-upload-{transfer}") });
        let file = create_new_file(&temp).map_err(|e| io(e, name))?;
        self.created_inside(&file)?;
        let Some(id) = identity(&file) else {
            delete_by_handle(&file);
            return Err(Fail::new(ErrorCode::Internal, "the upload could not be started on this machine"));
        };
        let dir_final = final_path(&pin).unwrap_or_else(|| dir.clone());
        Ok(Upload { target: dir.join(name), name: name.to_owned(), temp, file: Some(file), dir, dir_final, id })
    }

    /// A copy of file `from` (no reparse point, inside the root) as the new file `to`.
    fn copy_file(&self, from: &Path, to: &Path) -> R<()> {
        let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut s = open_pinned(from, false, false).map_err(|e| io(e, &name))?;
        let m = s.metadata().map_err(|e| io(e, &name))?;
        if reparse(&m) {
            return Err(refused(LINK));
        }
        if !m.is_file() {
            return Err(invalid("not a file"));
        }
        if !final_path(&s).is_some_and(|p| self.inside(&p)) {
            return Err(refused(OUTSIDE));
        }
        let mut d = create_new_file(to).map_err(|e| io(e, &name))?;
        self.created_inside(&d)?;
        if std::io::copy(&mut s, &mut d).is_err() {
            delete_by_handle(&d);
            return Err(Fail::new(ErrorCode::Internal, format!("{} could not be copied", shown(&name))));
        }
        Ok(())
    }

    /// Files and folders; links and junctions are left out (never followed). The source folder
    /// is pinned and checked inside while it is read; each new folder is checked inside.
    fn copy_dir(&self, from: &Path, to: &Path, depth: usize, budget: &mut (u64, u64)) -> R<()> {
        if depth > DUP_MAX_DEPTH {
            return Err(Fail::new(ErrorCode::TooLarge, "the folder is nested too deeply to duplicate"));
        }
        let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let _src = self.pin(from)?;
        // Every folder read is checked again: one moved in after `measure` is refused.
        self.copyable(from)?;
        let _dst = self.new_dir(to, &name)?;
        for e in std::fs::read_dir(from).map_err(|e| io(e, ""))? {
            let Ok(e) = e else { continue };
            // S14 narrowing: again while copying (one put in after `measure`).
            if protected_name(&e.file_name().to_string_lossy()) {
                return Err(protected(HOLDS_PROTECTED));
            }
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if reparse(&m) {
                continue;
            }
            budget.0 += 1;
            if budget.0 > DUP_MAX_ENTRIES {
                return Err(Fail::new(ErrorCode::TooLarge, "the folder grew past 10,000 entries while it was copied; the copy is incomplete"));
            }
            if m.is_dir() {
                self.copy_dir(&e.path(), &to.join(e.file_name()), depth + 1, budget)?;
            } else if m.is_file() {
                budget.1 += m.len();
                if budget.1 > DUP_MAX_BYTES {
                    return Err(Fail::new(ErrorCode::TooLarge, "the folder grew past 1 GiB while it was copied; the copy is incomplete"));
                }
                self.copy_file(&e.path(), &to.join(e.file_name()))?;
            }
        }
        Ok(())
    }
}

impl Root {
    /// The duplicate limits, and no folder that is or holds a git directory or a hidden private
    /// folder ([`Root::copyable`], every folder visited).
    fn measure(&self, dir: &Path, depth: usize, budget: &mut (u64, u64)) -> R<()> {
        if depth > DUP_MAX_DEPTH {
            return Err(Fail::new(ErrorCode::TooLarge, "the folder is nested too deeply to duplicate"));
        }
        for e in std::fs::read_dir(dir).map_err(|e| io(e, ""))? {
            let Ok(e) = e else { continue };
            // S14 narrowing: a folder holding a dotfile or dot-folder is never copied.
            if protected_name(&e.file_name().to_string_lossy()) {
                return Err(protected(HOLDS_PROTECTED));
            }
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            budget.0 += 1;
            if m.is_file() {
                budget.1 += m.len();
            }
            if budget.0 > DUP_MAX_ENTRIES || budget.1 > DUP_MAX_BYTES {
                return Err(Fail::new(ErrorCode::TooLarge, "folders of up to 10,000 entries and 1 GiB can be duplicated here"));
            }
            if m.is_dir() && !reparse(&m) {
                self.copyable(&e.path())?;
                self.measure(&e.path(), depth + 1, budget)?;
            }
        }
        Ok(())
    }
}

pub struct Upload {
    target: PathBuf,
    name: String,
    temp: PathBuf,
    file: Option<std::fs::File>,
    /// The canonical folder, and its pinned handle's final path, when the upload began.
    dir: PathBuf,
    dir_final: PathBuf,
    /// The temporary file's volume serial and file index.
    id: (u64, u64),
}

impl Upload {
    /// The temporary file's path (the journal).
    pub fn temp_path(&self) -> Option<PathBuf> {
        Some(self.temp.clone())
    }

    /// The temporary file's volume serial and file index (the journal).
    pub fn identity(&self) -> Option<(u64, u64)> {
        Some(self.id)
    }

    /// Whether the upload's folder is still `parents` under `root`.
    pub fn in_folder(&self, root: &Root, parents: &[&str]) -> bool {
        root.dir(parents).is_ok_and(|d| same_path(&d, &self.dir))
    }

    pub fn write(&mut self, data: &[u8]) -> R<()> {
        let f = self.file.as_mut().ok_or_else(|| Fail::new(ErrorCode::Internal, "the upload is closed"))?;
        f.write_all(data).map_err(|_| Fail::new(ErrorCode::Internal, "the upload could not be written on this machine"))
    }

    /// Synced, then moved under its name while the folder is pinned, is still the one the upload
    /// began in and still holds the temporary file; never over an existing name.
    pub fn finish(mut self) -> R<()> {
        let Some(file) = self.file.take() else {
            return Err(Fail::new(ErrorCode::Internal, "the upload is closed"));
        };
        if file.sync_all().is_err() {
            delete_by_handle(&file);
            return Err(Fail::new(ErrorCode::Internal, "the upload could not be written on this machine"));
        }
        let pin = open_pinned(&self.dir, true, false).ok();
        let here = pin.as_ref().and_then(final_path);
        let same = here.as_ref().is_some_and(|h| same_path(h, &self.dir_final) && final_path(&file).is_some_and(|t| t.parent().is_some_and(|p| same_path(p, h))));
        // The temporary name still names this upload's file (S14 review round 2).
        let ours = open_attrs(&self.temp).ok().and_then(|t| identity(&t)) == Some(self.id);
        if !same || !ours {
            delete_by_handle(&file);
            return Err(Fail::new(ErrorCode::NotFound, "the upload's folder moved or changed meanwhile; nothing was written"));
        }
        let r = move_noreplace(&self.temp, &self.target, &self.name);
        if r.is_err() {
            delete_by_handle(&file);
        }
        drop(pin);
        r
    }

    /// Deletes the temporary file through its own handle only (S14 review round 2: never by
    /// path, which may name another file by now).
    pub fn abort(mut self) {
        if let Some(f) = self.file.take() {
            delete_by_handle(&f);
        }
    }
}
