//! Linux: every path is resolved beneath the root's descriptor (see the module doc of
//! [`super`]). Nothing here follows a path string from the root's parent again after the root
//! was opened. Reads resolve with openat2 (a link is followed while it stays inside); the folder
//! a write acts in is walked one component at a time and never through a link, and no folder on
//! that walk may be a git directory ([`Root::wdir`], S14 review round 2). S14 review round 3: a
//! duplicate never copies a git directory and is built under a reserved name ([`Root::duplicate`]);
//! a rename, move or trash never takes a git directory; nothing in the app home is read or
//! written, nor git's own settings written ([`super::Private`]: by path on the folder's
//! descriptor, and by device and inode on the write walk); the link-then-unlink fallback of a file
//! system without `RENAME_NOREPLACE` runs one at a time and unlinks only the file it linked
//! ([`rename_noreplace`]).

use super::{APP_HOME, DUP_MAX_BYTES, DUP_MAX_DEPTH, DUP_MAX_ENTRIES, Entry, Fail, GIT_DIR_MARKERS, HOLDS_GIT_DIR, HOLDS_PROTECTED, IN_GIT_DIR, IS_GIT_DIR, LINK, LIST_READ_MAX, OUTSIDE, Private, R, Read, SHARED_FOLDER, copy_name, dup_temp_name, exists, invalid, not_found, protected, protected_name, refused, shown, trash_url};
use rea_protocol::wire_connector::ErrorCode;
use rustix::fs::{self as rfs, AtFlags, FileType, Mode, OFlags, RenameFlags, ResolveFlags, Stat};
use rustix::io::Errno;
use std::ffi::OsStr;
use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Whether openat2 can be used here: probed once, on the first root opened. An old kernel answers
/// ENOSYS, a seccomp filter EPERM: then every path is walked with `O_NOFOLLOW` (stricter). Only
/// this probe decides (S14 review round 2): an EPERM a single op gets later (a fanotify or DLP
/// denial, a FUSE file system) is that op's "permission denied", never a switch for the process.
static OPENAT2: OnceLock<bool> = OnceLock::new();

/// The probe ([`OPENAT2`]): the root itself, opened beneath itself.
fn openat2_probe(root: BorrowedFd<'_>) -> bool {
    *OPENAT2.get_or_init(|| !matches!(rfs::openat2(root, ".", dir_flags(), Mode::empty(), ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS), Err(Errno::NOSYS) | Err(Errno::PERM)))
}

/// Whether openat2 is used (after the probe; false before any root was opened).
pub(crate) fn openat2_in_use() -> bool {
    OPENAT2.get().copied().unwrap_or(false)
}

thread_local! {
    /// Tests: this thread resolves with the fallback walk, as on a kernel without openat2.
    static FORCE_WALK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tests: renames on this thread answer EINVAL to `RENAME_NOREPLACE`, as on NFS or sshfs.
    static FORCE_NO_NOREPLACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tests: runs once in the next folder duplicate on this thread, after its measure and before
    /// the copy (a change at the worst moment).
    static AFTER_MEASURE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    /// Tests: runs once in the next trash op on this thread, after its `.trashinfo` was written and
    /// before the entry is moved (with the info file's name).
    static AFTER_TRASH_INFO: std::cell::RefCell<Option<TrashHook>> = const { std::cell::RefCell::new(None) };
}

/// A test hook of [`after_trash_info_on_this_thread`].
type TrashHook = Box<dyn FnOnce(&str)>;

/// Tests: `f` runs once in the next trash op on this thread, between writing its `.trashinfo`
/// (named in the argument) and moving the entry (S14 review round 4: a swap at the worst moment).
#[doc(hidden)]
pub fn after_trash_info_on_this_thread(f: impl FnOnce(&str) + 'static) {
    AFTER_TRASH_INFO.with(|h| *h.borrow_mut() = Some(Box::new(f)));
}

/// Tests (`connector/tests/files.rs`): `f` runs once in the next folder duplicate on this thread,
/// between its measure and its copy.
#[doc(hidden)]
pub fn after_measure_on_this_thread(f: impl FnOnce() + 'static) {
    AFTER_MEASURE.with(|h| *h.borrow_mut() = Some(Box::new(f)));
}

/// Tests (`connector/tests/files.rs`): renames on this thread take [`rename_noreplace`]'s
/// fallback, as on a file system without `RENAME_NOREPLACE` (NFS, sshfs).
#[doc(hidden)]
pub fn force_rename_fallback_on_this_thread(on: bool) {
    FORCE_NO_NOREPLACE.with(|f| f.set(on));
}

/// Tests (`connector/tests/files.rs`): ops on this thread use the `O_NOFOLLOW` walk, as where
/// openat2 is missing. It only ever makes resolution stricter.
#[doc(hidden)]
pub fn force_fallback_walk_on_this_thread(on: bool) {
    FORCE_WALK.with(|f| f.set(on));
}

/// What a path through a link that is not followed here is answered.
const LINKED: &str = "the path goes through a link that is not followed here";

fn sys(e: Errno, name: &str) -> Fail {
    match e {
        Errno::XDEV => refused(OUTSIDE),
        Errno::LOOP => refused(LINKED),
        Errno::NOENT => not_found(),
        Errno::NOTDIR => invalid("a part of the path is not a folder"),
        Errno::EXIST | Errno::NOTEMPTY => exists(name),
        Errno::ISDIR => invalid("it is a folder"),
        Errno::ACCESS | Errno::PERM => Fail::new(ErrorCode::Internal, "permission denied on this machine"),
        Errno::NOSPC | Errno::DQUOT => Fail::new(ErrorCode::Internal, "the disk is full on this machine"),
        Errno::ROFS => Fail::new(ErrorCode::Internal, "the file system is read-only on this machine"),
        Errno::NAMETOOLONG => invalid("the name is too long"),
        Errno::BUSY | Errno::TXTBSY | Errno::AGAIN => Fail::new(ErrorCode::Busy, "it is in use on this machine"),
        e => Fail::new(ErrorCode::Internal, format!("the file system refused it ({e})")),
    }
}

fn kind(st: &Stat) -> &'static str {
    match FileType::from_raw_mode(st.st_mode) {
        FileType::Directory => "folder",
        FileType::RegularFile => "file",
        FileType::Symlink => "link",
        _ => "other",
    }
}

// Stat's field types differ between architectures (c_long, i64, u32): `try_from` takes any of them
// (a no-op on x86_64, where they are i64 and u64 already).
#[allow(clippy::useless_conversion)]
fn mtime_ms(st: &Stat) -> u64 {
    u64::try_from(st.st_mtime).unwrap_or(0).saturating_mul(1000) + u64::try_from(st.st_mtime_nsec).unwrap_or(0) / 1_000_000
}

#[allow(clippy::useless_conversion)]
fn size(st: &Stat) -> u64 {
    u64::try_from(st.st_size).unwrap_or(0)
}

#[allow(clippy::useless_conversion)]
fn dev(st: &Stat) -> u64 {
    u64::try_from(st.st_dev).unwrap_or(u64::MAX)
}

fn entry(name: &str, st: &Stat) -> Entry {
    Entry { name: name.to_owned(), kind: kind(st), size: if kind(st) == "file" { size(st) } else { 0 }, mtime_ms: mtime_ms(st) }
}

fn stat_at(dir: BorrowedFd<'_>, name: &str) -> Result<Stat, Errno> {
    rfs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)
}

fn dir_flags() -> OFlags {
    OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC
}

/// The folder a descriptor names now (for a `.trashinfo` path).
fn real_path(fd: BorrowedFd<'_>) -> std::io::Result<PathBuf> {
    std::fs::read_link(format!("/proc/self/fd/{}", fd.as_raw_fd()))
}

/// Whether `name` in `dir` is a symlink (not followed).
fn is_link(dir: BorrowedFd<'_>, name: &str) -> bool {
    stat_at(dir, name).is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::Symlink)
}

/// Whether a folder (its descriptor) holds one of [`GIT_DIR_MARKERS`] (`HEAD`, `commondir`;
/// looked up on the folder itself, without following a link): a git directory.
fn has_git_marker(dir: BorrowedFd<'_>) -> R<bool> {
    for m in GIT_DIR_MARKERS {
        match stat_at(dir, m) {
            Err(Errno::NOENT) => {}
            Ok(_) => return Ok(true),
            Err(e) => return Err(sys(e, m)),
        }
    }
    Ok(false)
}

/// A folder (its descriptor) that is no git directory ([`has_git_marker`]). git needs a valid
/// `HEAD` in a git directory, and Files never creates, copies or moves one (S14 review rounds 2
/// and 3), so every git directory is one the person made, and nothing in it is written from the
/// Hub.
fn git_free(dir: BorrowedFd<'_>) -> R<()> {
    if has_git_marker(dir)? { Err(refused(IN_GIT_DIR)) } else { Ok(()) }
}

/// Whether `name` in `dir` is a folder (not followed) that is a git directory.
fn is_git_dir_at(dir: BorrowedFd<'_>, name: &str, st: &Stat) -> R<bool> {
    if FileType::from_raw_mode(st.st_mode) != FileType::Directory {
        return Ok(false);
    }
    let fd = rfs::openat(dir, name, dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|e| sys(e, name))?;
    has_git_marker(fd.as_fd())
}

/// The device and inode of a path (followed), when it exists.
fn id_of(p: &Path) -> Option<(u64, u64)> {
    rfs::stat(p).ok().map(|st| (dev(&st), st.st_ino))
}

/// The policy's shared and start folders and every folder above them, and the private folders
/// ([`Private`]) and every folder above them (device and inode): a rename, move or trash never
/// takes one of them (S14 review round 2: a shared folder inside another must stay where git was
/// checked, and nothing may be swapped in at its path; round 3: the app home and git's own
/// settings, also when reached through a bind mount).
#[derive(Debug, Default)]
pub struct Protected(Vec<((u64, u64), &'static str)>);

impl Protected {
    /// `roots`: canonical folders.
    pub fn new(roots: &[PathBuf], private: &Private) -> Protected {
        let mut v = Vec::new();
        for r in roots {
            for a in r.ancestors() {
                if let Some(id) = id_of(a) {
                    v.push((id, SHARED_FOLDER));
                }
            }
        }
        for (p, why) in private.hidden.iter().map(|p| (p, APP_HOME)).chain(private.kept_all()) {
            for a in p.ancestors() {
                if let Some(id) = id_of(a) {
                    v.push((id, why));
                }
            }
        }
        Protected(v)
    }

    fn holds(&self, st: &Stat) -> Option<&'static str> {
        self.0.iter().find(|(id, _)| *id == (dev(st), st.st_ino)).map(|(_, why)| *why)
    }
}

/// One shared folder, opened for one op.
pub struct Root {
    fd: OwnedFd,
    /// What no op reads or writes ([`Private`]), and the device and inode of those that exist
    /// (the write walk and a duplicate's source never pass one).
    private: Private,
    private_ids: Vec<((u64, u64), &'static str)>,
}

/// The path a descriptor names now (`/proc/self/fd`), for the [`Private`] checks.
fn path_of(fd: BorrowedFd<'_>) -> R<PathBuf> {
    real_path(fd).map_err(|_| Fail::new(ErrorCode::Internal, "the folder's path could not be read on this machine"))
}

impl Root {
    /// Opens the canonical root (`O_NOFOLLOW`: it holds no link, being canonical).
    pub fn open(path: &Path) -> R<Root> {
        let fd = rfs::open(path, dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|_| Fail::new(ErrorCode::NotFound, "this shared folder is missing on this machine"))?;
        openat2_probe(fd.as_fd());
        Ok(Root { fd, private: Private::default(), private_ids: Vec::new() })
    }

    /// The folders no op of this root reads or writes ([`Private`]).
    pub fn with_private(mut self, private: &Private) -> Root {
        self.private_ids = private.hidden.iter().map(|p| (p, APP_HOME)).chain(private.kept_all()).filter_map(|(p, why)| id_of(p).map(|id| (id, why))).collect();
        self.private = private.clone();
        self
    }

    /// Why the folder `st` is never written in (a private folder by device and inode), or None.
    fn private_id(&self, st: &Stat) -> Option<&'static str> {
        self.private_ids.iter().find(|(id, _)| *id == (dev(st), st.st_ino)).map(|(_, why)| *why)
    }

    /// Whether the folder `st` is a hidden folder (by device and inode): never read or copied.
    fn hidden_id(&self, st: &Stat) -> bool {
        self.private_id(st) == Some(APP_HOME)
    }

    /// Refuses a read of what `fd` names when it lies in a hidden folder: by path
    /// ([`Private::hides`]) and (S14 review round 4) by device and inode, what was opened and every
    /// folder from the root down to it (opened from the root without following a link), so the
    /// app home reached through a bind mount or a second mount inside a shared folder (whose path
    /// names the mount, not the app home) is refused too.
    fn readable(&self, fd: BorrowedFd<'_>) -> R<()> {
        if self.private.hidden.is_empty() {
            return Ok(());
        }
        let path = path_of(fd)?;
        if self.private.hides(&path) {
            return Err(refused(APP_HOME));
        }
        if !self.private_ids.iter().any(|(_, why)| *why == APP_HOME) {
            return Ok(());
        }
        let hidden = |fd: BorrowedFd<'_>| rfs::fstat(fd).is_ok_and(|st| self.hidden_id(&st));
        if hidden(fd) {
            return Err(refused(APP_HOME));
        }
        let root = path_of(self.fd.as_fd())?;
        let rel = path.strip_prefix(&root).map_err(|_| refused(OUTSIDE))?;
        let mut cur = rfs::openat(&self.fd, ".", dir_flags(), Mode::empty()).map_err(|e| sys(e, ""))?;
        if hidden(cur.as_fd()) {
            return Err(refused(APP_HOME));
        }
        let comps: Vec<&OsStr> = rel.components().map(|c| c.as_os_str()).collect();
        for (i, c) in comps.iter().enumerate() {
            match rfs::openat(&cur, *c, dir_flags() | OFlags::NOFOLLOW, Mode::empty()) {
                Ok(next) => {
                    if hidden(next.as_fd()) {
                        return Err(refused(APP_HOME));
                    }
                    cur = next;
                }
                // What was opened is a file (checked above).
                Err(Errno::NOTDIR) if i + 1 == comps.len() => break,
                Err(e) => return Err(sys(e, "")),
            }
        }
        Ok(())
    }

    /// Opens `comps` beneath the root with `flags`: openat2 with RESOLVE_BENEATH (a link may be
    /// followed only while it stays inside), else a walk that follows no link at all.
    fn beneath(&self, comps: &[&str], flags: OFlags) -> Result<OwnedFd, Errno> {
        if openat2_in_use() && !FORCE_WALK.with(|f| f.get()) {
            let rel = if comps.is_empty() { ".".to_owned() } else { comps.join("/") };
            for _ in 0..4 {
                match rfs::openat2(&self.fd, rel.as_str(), flags | OFlags::CLOEXEC, Mode::empty(), ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS) {
                    // A rename elsewhere raced the lookup: the kernel asks to retry.
                    Err(Errno::AGAIN) => continue,
                    // Any other answer is this op's own (an EPERM included).
                    r => return r,
                }
            }
            return Err(Errno::AGAIN);
        }
        self.walk(comps, flags)
    }

    /// The folder a **write** acts in (S14 review round 2): walked from the root one component at
    /// a time with `O_NOFOLLOW`, never through a link (an in-root link such as `g -> .git` would
    /// carry the write into git's own folder: refused, "the path goes through a link that is not
    /// followed here"), and no folder on the walk, the root included, may be a git directory
    /// ([`git_free`]: "refused: ... a git repository's own folder"). Each check is made on the
    /// descriptor the next step opens from, so a rename elsewhere cannot slip a folder past it.
    /// S14 review round 3: no folder on the walk is a private folder ([`Private`], by device and
    /// inode, so a bind mount of one is refused too).
    pub(crate) fn wdir(&self, comps: &[&str]) -> R<OwnedFd> {
        let mut cur = rfs::openat(&self.fd, ".", dir_flags(), Mode::empty()).map_err(|e| sys(e, ""))?;
        self.walk_step(cur.as_fd())?;
        for c in comps {
            let next = match rfs::openat(&cur, *c, dir_flags() | OFlags::NOFOLLOW, Mode::empty()) {
                Err(Errno::NOTDIR) if is_link(cur.as_fd(), c) => Err(Errno::LOOP),
                r => r,
            }
            .map_err(|e| sys(e, c))?;
            self.walk_step(next.as_fd())?;
            cur = next;
        }
        Ok(cur)
    }

    /// One folder of the write walk: no git directory, no private folder.
    fn walk_step(&self, dir: BorrowedFd<'_>) -> R<()> {
        git_free(dir)?;
        if !self.private_ids.is_empty()
            && let Some(why) = rfs::fstat(dir).ok().and_then(|st| self.private_id(&st))
        {
            return Err(refused(why));
        }
        Ok(())
    }

    /// The parent folder of a write's `comps` ([`Root::wdir`]), its last name, and the path the
    /// entry has (or would have) there, which must lie in no private folder ([`Private::keeps`]).
    fn wparent<'a>(&self, comps: &[&'a str]) -> R<(OwnedFd, &'a str, PathBuf)> {
        let (name, parents) = comps.split_last().ok_or_else(|| refused("the shared folder itself"))?;
        let dir = self.wdir(parents)?;
        let path = path_of(dir.as_fd())?.join(name);
        if let Some(why) = self.private.keeps(&path) {
            return Err(refused(why));
        }
        Ok((dir, name, path))
    }

    /// The fallback: one component at a time, every one with `O_NOFOLLOW`. A link opened as a
    /// folder answers ENOTDIR there: it is reported as the link it is (ELOOP: refused), as
    /// openat2 would.
    fn walk(&self, comps: &[&str], flags: OFlags) -> Result<OwnedFd, Errno> {
        let Some((last, parents)) = comps.split_last() else {
            return rfs::openat(&self.fd, ".", flags | OFlags::CLOEXEC, Mode::empty());
        };
        let mut cur: Option<OwnedFd> = None;
        for c in parents {
            let at = cur.as_ref().map(AsFd::as_fd).unwrap_or(self.fd.as_fd());
            cur = Some(match rfs::openat(at, *c, dir_flags() | OFlags::NOFOLLOW, Mode::empty()) {
                Err(Errno::NOTDIR) if is_link(at, c) => return Err(Errno::LOOP),
                r => r?,
            });
        }
        let at = cur.as_ref().map(AsFd::as_fd).unwrap_or(self.fd.as_fd());
        match rfs::openat(at, *last, flags | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty()) {
            Err(Errno::NOTDIR) if is_link(at, last) => Err(Errno::LOOP),
            r => r,
        }
    }

    fn dir(&self, comps: &[&str]) -> R<OwnedFd> {
        self.beneath(comps, dir_flags()).map_err(|e| sys(e, comps.last().copied().unwrap_or("")))
    }

    /// The parent folder of `comps` and its last name.
    fn parent<'a>(&self, comps: &[&'a str]) -> R<(OwnedFd, &'a str)> {
        let (name, parents) = comps.split_last().ok_or_else(|| refused("the shared folder itself"))?;
        Ok((self.dir(parents)?, name))
    }

    /// The parent (a write's: [`Root::wparent`]), name and path of an existing entry that is not
    /// a link (every write refuses a final link: TM-19).
    fn existing<'a>(&self, comps: &[&'a str]) -> R<(OwnedFd, &'a str, Stat, PathBuf)> {
        let (dir, name, path) = self.wparent(comps)?;
        let st = stat_at(dir.as_fd(), name).map_err(|e| sys(e, name))?;
        if FileType::from_raw_mode(st.st_mode) == FileType::Symlink {
            return Err(refused(LINK));
        }
        Ok((dir, name, st, path))
    }

    /// An existing entry a rename, move or trash takes (S14 review rounds 2 and 3): never a git
    /// directory, a private folder or one that holds one, a shared or start folder or one that
    /// holds one.
    fn movable<'a>(&self, comps: &[&'a str], protected: &Protected) -> R<(OwnedFd, &'a str, Stat, PathBuf)> {
        let (dir, name, st, path) = self.existing(comps)?;
        if let Some(why) = self.private.held_by(&path, false).or_else(|| protected.holds(&st)) {
            return Err(refused(why));
        }
        if is_git_dir_at(dir.as_fd(), name, &st)? {
            return Err(refused(IS_GIT_DIR));
        }
        Ok((dir, name, st, path))
    }

    pub fn list(&self, comps: &[&str]) -> R<(Vec<Entry>, bool, u64)> {
        let dir = self.dir(comps)?;
        self.readable(dir.as_fd())?;
        let mut entries = Vec::new();
        let (mut truncated, mut skipped) = (false, 0u64);
        let it = rfs::Dir::read_from(&dir).map_err(|e| sys(e, ""))?;
        for e in it {
            let e = e.map_err(|e| sys(e, ""))?;
            let raw = e.file_name().to_bytes();
            if raw == b"." || raw == b".." {
                continue;
            }
            let Ok(name) = std::str::from_utf8(raw) else {
                skipped += 1;
                continue;
            };
            if entries.len() >= LIST_READ_MAX {
                truncated = true;
                break;
            }
            match stat_at(dir.as_fd(), name) {
                Ok(st) => entries.push(entry(name, &st)),
                // Removed between the listing and the stat.
                Err(Errno::NOENT) => {}
                Err(_) => entries.push(Entry { name: name.to_owned(), kind: "other", size: 0, mtime_ms: 0 }),
            }
        }
        Ok((entries, truncated, skipped))
    }

    pub fn stat(&self, comps: &[&str]) -> R<Entry> {
        if comps.is_empty() {
            self.readable(self.fd.as_fd())?;
            let st = rfs::fstat(&self.fd).map_err(|e| sys(e, ""))?;
            return Ok(entry("", &st));
        }
        let (dir, name) = self.parent(comps)?;
        if !self.private.hidden.is_empty() && self.private.hides(&path_of(dir.as_fd())?.join(name)) {
            return Err(refused(APP_HOME));
        }
        // Its folder and the folders above it, and the entry itself, by device and inode too.
        self.readable(dir.as_fd())?;
        let st = stat_at(dir.as_fd(), name).map_err(|e| sys(e, name))?;
        if self.hidden_id(&st) {
            return Err(refused(APP_HOME));
        }
        Ok(entry(name, &st))
    }

    /// Up to `max` bytes of a regular file from `offset` (a link is followed only inside the
    /// root; pipes and devices are refused without blocking on them).
    pub fn read(&self, comps: &[&str], offset: u64, max: usize) -> R<Read> {
        let fd = self.beneath(comps, OFlags::RDONLY | OFlags::NONBLOCK).map_err(|e| sys(e, comps.last().copied().unwrap_or("")))?;
        // What it opened (an in-root link followed) lies in no hidden folder (S14 review round 3).
        self.readable(fd.as_fd())?;
        let st = rfs::fstat(&fd).map_err(|e| sys(e, ""))?;
        if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
            return Err(invalid("not a file"));
        }
        let file = std::fs::File::from(fd);
        let mut bytes = vec![0u8; max];
        let mut got = 0;
        while got < max {
            match file.read_at(&mut bytes[got..], offset + got as u64) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return Err(Fail::new(ErrorCode::Internal, "the file could not be read")),
            }
        }
        bytes.truncate(got);
        Ok(Read { bytes, size: size(&st), mtime_ms: mtime_ms(&st) })
    }

    pub fn mkdir(&self, comps: &[&str]) -> R<()> {
        let (dir, name, _) = self.wparent(comps)?;
        rfs::mkdirat(&dir, name, Mode::from_raw_mode(0o755)).map_err(|e| sys(e, name))
    }

    pub fn create(&self, comps: &[&str]) -> R<()> {
        let (dir, name, _) = self.wparent(comps)?;
        // O_EXCL with O_CREAT never opens an existing name, a link included.
        rfs::openat(&dir, name, OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::from_raw_mode(0o644)).map(drop).map_err(|e| sys(e, name))
    }

    /// Renames or moves an entry ([`Root::movable`]: never a git directory, a shared or start
    /// folder, a private folder, or one that holds one), never to a path in or above a private
    /// folder.
    pub fn rename(&self, from: &[&str], to: &[&str], protected: &Protected) -> R<()> {
        let (fd, fname, _, _) = self.movable(from, protected)?;
        let (td, tname, tpath) = self.wparent(to)?;
        if let Some(why) = self.private.held_by(&tpath, false) {
            return Err(refused(why));
        }
        rename_in_root(fd.as_fd(), fname, td.as_fd(), tname)
    }

    /// Copies a file or folder beside itself under the first free copy name; returns that name.
    ///
    /// S14 review round 3: a folder that is or holds a git directory is never copied (the source,
    /// every folder [`Root::measure`] visits and every folder [`Root::copy_dir`] reads are checked on their
    /// descriptors), nor one that is or holds a hidden private folder; the copy is built under a
    /// reserved hidden name ([`dup_temp_name`]) no client can write into, and renamed to its copy
    /// name (`RENAME_NOREPLACE`, the next copy name while one is taken) only once complete; a copy
    /// that fails is removed, never left behind.
    pub fn duplicate(&self, comps: &[&str]) -> R<String> {
        let (dir, name, st, path) = self.existing(comps)?;
        if let Some(why) = self.private.held_by(&path, true) {
            return Err(refused(why));
        }
        let folder = FileType::from_raw_mode(st.st_mode) == FileType::Directory;
        match FileType::from_raw_mode(st.st_mode) {
            FileType::RegularFile | FileType::Directory => {}
            _ => return Err(invalid("only files and folders can be duplicated")),
        }
        let temp = if folder {
            let src = rfs::openat(&dir, name, dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|e| sys(e, name))?;
            self.copyable(src.as_fd())?;
            let mut budget = (0u64, 0u64);
            self.measure(src.as_fd(), 0, &mut budget)?;
            if let Some(f) = AFTER_MEASURE.with(|h| h.borrow_mut().take()) {
                f();
            }
            // The copy's hidden top folder, renamed once to a second hidden name: a file system
            // that cannot rename a folder without the risk of overwriting (no RENAME_NOREPLACE:
            // NFS, sshfs) is refused before anything is copied.
            let first = dup_temp_name(name);
            rfs::mkdirat(&dir, first.as_str(), Mode::from_raw_mode((st.st_mode & 0o777) | 0o700)).map_err(|e| sys(e, &first))?;
            let temp = dup_temp_name(name);
            if let Err(e) = noreplace(dir.as_fd(), OsStr::new(&first), dir.as_fd(), OsStr::new(&temp)) {
                let _ = rfs::unlinkat(&dir, first.as_str(), AtFlags::REMOVEDIR);
                return Err(match e {
                    Errno::INVAL | Errno::NOSYS => Fail::new(ErrorCode::Internal, NO_NOREPLACE),
                    e => sys(e, name),
                });
            }
            let id = stat_at(dir.as_fd(), &temp).map(|st| (dev(&st), st.st_ino)).map_err(|e| sys(e, &temp))?;
            let r = rfs::openat(&dir, temp.as_str(), dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|e| sys(e, &temp)).and_then(|dst| {
                let mut budget = (0u64, 0u64);
                self.copy_dir(src.as_fd(), dst.as_fd(), 0, &mut budget)
            });
            if let Err(f) = r {
                remove_tree(dir.as_fd(), &temp, id);
                return Err(f);
            }
            (temp, id)
        } else {
            let temp = dup_temp_name(name);
            let id = copy_file(dir.as_fd(), OsStr::new(name), dir.as_fd(), OsStr::new(&temp))?;
            (temp, id)
        };
        let (temp, id) = temp;
        for n in 1..=1000 {
            let copy = copy_name(name, n, folder);
            match rename_noreplace(dir.as_fd(), OsStr::new(&temp), dir.as_fd(), OsStr::new(&copy)) {
                Ok(()) => return Ok(copy),
                // Taken: the next name (the copy stays hidden meanwhile).
                Err(Errno::EXIST) | Err(Errno::NOTEMPTY) => continue,
                Err(e) => {
                    remove_tree(dir.as_fd(), &temp, id);
                    return Err(match e {
                        Errno::OPNOTSUPP => Fail::new(ErrorCode::Internal, NO_NOREPLACE),
                        e => sys(e, &copy),
                    });
                }
            }
        }
        remove_tree(dir.as_fd(), &temp, id);
        Err(invalid("no free copy name"))
    }

    /// A folder a duplicate may read (S14 review round 3): no git directory, no hidden private
    /// folder (by device and inode).
    fn copyable(&self, dir: BorrowedFd<'_>) -> R<()> {
        if has_git_marker(dir)? {
            return Err(refused(HOLDS_GIT_DIR));
        }
        if !self.private_ids.is_empty() && rfs::fstat(dir).is_ok_and(|st| self.hidden_id(&st)) {
            return Err(refused(APP_HOME));
        }
        Ok(())
    }

    /// Counts a folder's entries and bytes against the duplicate limits before anything is
    /// written, and refuses a folder that is or holds a git directory or a hidden private folder
    /// ([`Root::copyable`], every folder it visits).
    fn measure(&self, dir: BorrowedFd<'_>, depth: usize, budget: &mut (u64, u64)) -> R<()> {
        if depth > DUP_MAX_DEPTH {
            return Err(Fail::new(ErrorCode::TooLarge, "the folder is nested too deeply to duplicate"));
        }
        for e in rfs::Dir::read_from(dir).map_err(|e| sys(e, ""))? {
            let e = e.map_err(|e| sys(e, ""))?;
            let name = e.file_name().to_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            let name = OsStr::from_bytes(name);
            // S14 narrowing: a folder holding a dotfile or dot-folder is never copied.
            if protected_name(&name.to_string_lossy()) {
                return Err(protected(HOLDS_PROTECTED));
            }
            budget.0 += 1;
            let st = rfs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|e| sys(e, ""))?;
            if FileType::from_raw_mode(st.st_mode) == FileType::RegularFile {
                budget.1 += size(&st);
            }
            if budget.0 > DUP_MAX_ENTRIES || budget.1 > DUP_MAX_BYTES {
                return Err(Fail::new(ErrorCode::TooLarge, "folders of up to 10,000 entries and 1 GiB can be duplicated here"));
            }
            if FileType::from_raw_mode(st.st_mode) == FileType::Directory {
                let sub = rfs::openat(dir, name, dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|e| sys(e, ""))?;
                self.copyable(sub.as_fd())?;
                self.measure(sub.as_fd(), depth + 1, budget)?;
            }
        }
        Ok(())
    }

    /// Copies the entries of folder `src` into the new, empty folder `dst`: files and folders,
    /// links as links (they are never followed), pipes, sockets and devices left out. Every folder
    /// read is checked again ([`Root::copyable`]): one moved in after [`Root::measure`] is refused.
    fn copy_dir(&self, src: BorrowedFd<'_>, dst: BorrowedFd<'_>, depth: usize, budget: &mut (u64, u64)) -> R<()> {
        if depth > DUP_MAX_DEPTH {
            return Err(Fail::new(ErrorCode::TooLarge, "the folder is nested too deeply to duplicate"));
        }
        self.copyable(src)?;
        for e in rfs::Dir::read_from(src).map_err(|e| sys(e, ""))? {
            let e = e.map_err(|e| sys(e, ""))?;
            let raw = e.file_name().to_bytes();
            if raw == b"." || raw == b".." {
                continue;
            }
            let name = OsStr::from_bytes(raw);
            let shown_name = name.to_string_lossy();
            // Again while copying: one put in after `measure` is refused (S14 narrowing).
            if protected_name(&shown_name) {
                return Err(protected(HOLDS_PROTECTED));
            }
            budget.0 += 1;
            if budget.0 > DUP_MAX_ENTRIES {
                return Err(Fail::new(ErrorCode::TooLarge, "the folder grew past 10,000 entries while it was copied; nothing was copied"));
            }
            let st = rfs::statat(src, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|e| sys(e, &shown_name))?;
            match FileType::from_raw_mode(st.st_mode) {
                FileType::Directory => {
                    let sub = rfs::openat(src, name, dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|e| sys(e, &shown_name))?;
                    rfs::mkdirat(dst, name, Mode::from_raw_mode((st.st_mode & 0o777) | 0o700)).map_err(|e| sys(e, &shown_name))?;
                    let d = rfs::openat(dst, name, dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|e| sys(e, &shown_name))?;
                    self.copy_dir(sub.as_fd(), d.as_fd(), depth + 1, budget)?;
                }
                FileType::RegularFile => {
                    budget.1 += size(&st);
                    if budget.1 > DUP_MAX_BYTES {
                        return Err(Fail::new(ErrorCode::TooLarge, "the folder grew past 1 GiB while it was copied; nothing was copied"));
                    }
                    copy_file(src, name, dst, name)?;
                }
                FileType::Symlink => {
                    let target = rfs::readlinkat(src, name, Vec::new()).map_err(|e| sys(e, &shown_name))?;
                    rfs::symlinkat(target.as_c_str(), dst, name).map_err(|e| sys(e, &shown_name))?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Moves an entry to the user's trash (the freedesktop.org trash specification): the home
    /// trash when it is on the same file system, else the file system's own `.Trash/$uid` or
    /// `.Trash-$uid`. Never deleted for good; refused when no trash can take it.
    /// `home_trash` is `$XDG_DATA_HOME/Trash` (default `~/.local/share/Trash`).
    pub fn trash(&self, comps: &[&str], home_trash: Option<&Path>, protected: &Protected) -> R<()> {
        let (dir, name, st, abs) = self.movable(comps, protected)?;
        let (trash, info_path) = trash_for(dev(&st), &abs, home_trash)?;
        let files = rfs::openat(&trash, "files", dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|_| no_trash())?;
        let info = rfs::openat(&trash, "info", dir_flags() | OFlags::NOFOLLOW, Mode::empty()).map_err(|_| no_trash())?;
        let date = local_date();
        for n in 1..=1000u32 {
            let tname = if n == 1 { name.to_owned() } else { format!("{name}.{n}") };
            let iname = format!("{tname}.trashinfo");
            // The info file first, exclusively: it reserves the name (the specification's order).
            let f = match rfs::openat(&info, iname.as_str(), OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::from_raw_mode(0o600)) {
                Ok(f) => f,
                Err(Errno::EXIST) => continue,
                Err(_) => return Err(no_trash()),
            };
            // S14 review round 4: the info file made here is removed again only while its name
            // still names it (device and inode): a file put under that name meanwhile is never
            // unlinked (that would be a permanent delete).
            let made = rfs::fstat(&f).map(|st| (dev(&st), st.st_ino)).map_err(|_| no_trash())?;
            let take_back = || {
                if stat_at(info.as_fd(), &iname).is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::RegularFile && (dev(&st), st.st_ino) == made) {
                    let _ = rfs::unlinkat(&info, iname.as_str(), AtFlags::empty());
                }
            };
            let text = format!("[Trash Info]\nPath={}\nDeletionDate={date}\n", trash_url(info_path.as_os_str().as_bytes()));
            let mut file = std::fs::File::from(f);
            if file.write_all(text.as_bytes()).and_then(|_| file.sync_all()).is_err() {
                take_back();
                return Err(no_trash());
            }
            if let Some(f) = AFTER_TRASH_INFO.with(|h| h.borrow_mut().take()) {
                f(&iname);
            }
            match rename_noreplace(dir.as_fd(), OsStr::new(name), files.as_fd(), OsStr::new(&tname)) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    take_back();
                    match e {
                        Errno::EXIST | Errno::NOTEMPTY => continue,
                        Errno::XDEV | Errno::OPNOTSUPP => return Err(no_trash()),
                        e => return Err(sys(e, name)),
                    }
                }
            }
        }
        Err(no_trash())
    }

    /// Starts an upload: a hidden temporary file beside the target (`O_EXCL`), after checking
    /// that the target name is free.
    pub fn upload(&self, comps: &[&str], transfer: &str) -> R<Upload> {
        let (dir, name, _) = self.wparent(comps)?;
        match stat_at(dir.as_fd(), name) {
            Err(Errno::NOENT) => {}
            Ok(_) => return Err(exists(name)),
            Err(e) => return Err(sys(e, name)),
        }
        let temp = if name.len() + transfer.len() + 16 <= 255 { format!(".{name}.rea-upload-{transfer}") } else { format!(".rea-upload-{transfer}") };
        let f = rfs::openat(&dir, temp.as_str(), OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::from_raw_mode(0o644)).map_err(|e| sys(e, &temp))?;
        // Where it is now, for the journal (a crash leaves no temporary file behind for long).
        let abs = real_path(dir.as_fd()).ok().map(|d| d.join(&temp));
        let id = rfs::fstat(&f).map(|st| (dev(&st), st.st_ino)).map_err(|e| sys(e, &temp))?;
        Ok(Upload { dir, temp, name: name.to_owned(), file: std::fs::File::from(f), abs, id })
    }
}

/// What a folder rename is answered on a file system without `RENAME_NOREPLACE`.
const NO_NOREPLACE: &str = "this file system cannot move a folder without the risk of overwriting; nothing changed";

/// Every link-then-unlink of [`rename_noreplace`]'s fallback runs alone in this process (S14
/// review round 3): no other Files op can move the source name away or put another file under it
/// between the link and the unlink.
static FALLBACK: Mutex<()> = Mutex::new(());

/// renameat2 with RENAME_NOREPLACE. A file system without it answers EINVAL to any flag (NFS,
/// FUSE without rename2 such as sshfs) or ENOSYS: there a regular file is linked to the new name
/// (`linkat` never replaces) and its old name unlinked, and a folder is refused rather than risk
/// an overwrite (`EOPNOTSUPP`).
///
/// S14 review round 3: the fallback unlinked the old name by name, so a concurrent op that moved
/// that name away and another that put one of the person's files under it could make it remove
/// that file's last link (a permanent delete). Now the whole fallback holds [`FALLBACK`] (every
/// Files op of this connector that renames on such a file system takes it), and it unlinks the
/// old name only while both names still name the file it checked (device and inode); else it
/// removes the link it made (when the new name still names that file) and answers `EBUSY`
/// ("in use"), nothing moved. What remains is another program on that machine (or another
/// machine on the same NFS export) renaming within the microseconds between that check and the
/// unlink (docs/ECOSYSTEM-SECURITY.md TM-19).
fn rename_noreplace(fd: BorrowedFd<'_>, fname: &OsStr, td: BorrowedFd<'_>, tname: &OsStr) -> Result<(), Errno> {
    match noreplace(fd, fname, td, tname) {
        Err(Errno::INVAL) | Err(Errno::NOSYS) => link_then_unlink(fd, fname, td, tname, || {}),
        r => r,
    }
}

/// renameat2 with `RENAME_NOREPLACE` (EINVAL on a thread that tests the fallback).
fn noreplace(fd: BorrowedFd<'_>, fname: &OsStr, td: BorrowedFd<'_>, tname: &OsStr) -> Result<(), Errno> {
    if FORCE_NO_NOREPLACE.with(|f| f.get()) {
        return Err(Errno::INVAL);
    }
    rfs::renameat_with(fd, fname, td, tname, RenameFlags::NOREPLACE)
}

/// [`rename_noreplace`]'s fallback for a regular file (see there); `between` runs between the
/// link and the check (tests: a swap at the worst moment).
fn link_then_unlink(fd: BorrowedFd<'_>, fname: &OsStr, td: BorrowedFd<'_>, tname: &OsStr, between: impl FnOnce()) -> Result<(), Errno> {
    let _one = FALLBACK.lock().unwrap_or_else(|p| p.into_inner());
    let st = rfs::statat(fd, fname, AtFlags::SYMLINK_NOFOLLOW)?;
    if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
        return Err(Errno::OPNOTSUPP);
    }
    let id = (dev(&st), st.st_ino);
    let names_it = |d: BorrowedFd<'_>, n: &OsStr| rfs::statat(d, n, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|s| FileType::from_raw_mode(s.st_mode) == FileType::RegularFile && (dev(&s), s.st_ino) == id);
    rfs::linkat(fd, fname, td, tname, AtFlags::empty())?;
    between();
    if names_it(fd, fname) && names_it(td, tname) {
        return rfs::unlinkat(fd, fname, AtFlags::empty());
    }
    // Something else is under one of the names now: only the link made here is taken back.
    if names_it(td, tname) {
        let _ = rfs::unlinkat(td, tname, AtFlags::empty());
    }
    Err(Errno::BUSY)
}

/// [`rename_noreplace`] of an entry inside the root, answered for a person.
fn rename_in_root(fd: BorrowedFd<'_>, fname: &str, td: BorrowedFd<'_>, tname: &str) -> R<()> {
    rename_noreplace(fd, OsStr::new(fname), td, OsStr::new(tname)).map_err(|e| match e {
        Errno::XDEV => Fail::new(ErrorCode::Internal, "it cannot be moved to another file system from here; nothing changed"),
        Errno::OPNOTSUPP => Fail::new(ErrorCode::Internal, NO_NOREPLACE),
        Errno::INVAL => invalid("a folder cannot move into itself"),
        e => sys(e, tname),
    })
}

/// Copies regular file `sname` in `sd` to the new file `dname` in `dd` (`O_EXCL`); returns the new
/// file's device and inode. A copy that fails is removed again (only while `dname` names it).
fn copy_file(sd: BorrowedFd<'_>, sname: &OsStr, dd: BorrowedFd<'_>, dname: &OsStr) -> R<(u64, u64)> {
    let (sn, dn) = (sname.to_string_lossy(), dname.to_string_lossy());
    let src = rfs::openat(sd, sname, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).map_err(|e| sys(e, &sn))?;
    let st = rfs::fstat(&src).map_err(|e| sys(e, &sn))?;
    if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
        return Err(invalid("not a file"));
    }
    let dst = rfs::openat(dd, dname, OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::from_raw_mode(st.st_mode & 0o777)).map_err(|e| sys(e, &dn))?;
    let id = rfs::fstat(&dst).map(|st| (dev(&st), st.st_ino)).map_err(|e| sys(e, &dn))?;
    let (mut s, mut d) = (std::fs::File::from(src), std::fs::File::from(dst));
    let mut buf = vec![0u8; 256 * 1024];
    let r = loop {
        let n = match s.read(&mut buf) {
            Ok(0) => break Ok(id),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break Err(Fail::new(ErrorCode::Internal, format!("{} could not be read", shown(&sn)))),
        };
        if d.write_all(&buf[..n]).is_err() {
            break Err(Fail::new(ErrorCode::Internal, format!("{} could not be written", shown(&dn))));
        }
    };
    if r.is_err() {
        remove_tree(dd, &dn, id);
    }
    r
}

/// Removes the entry `name` in `dir` that a duplicate made (a file, or a folder with everything
/// in it), only while `name` still names it (device and inode `id`); nothing in it is followed.
/// The name is a reserved copy name no client can write into ([`dup_temp_name`]).
fn remove_tree(dir: BorrowedFd<'_>, name: &str, id: (u64, u64)) {
    let Ok(st) = stat_at(dir, name) else { return };
    if (dev(&st), st.st_ino) != id {
        return;
    }
    match FileType::from_raw_mode(st.st_mode) {
        FileType::Directory => {
            if let Ok(fd) = rfs::openat(dir, name, dir_flags() | OFlags::NOFOLLOW, Mode::empty()) {
                empty_dir(fd.as_fd(), 0);
            }
            let _ = rfs::unlinkat(dir, name, AtFlags::REMOVEDIR);
        }
        _ => {
            let _ = rfs::unlinkat(dir, name, AtFlags::empty());
        }
    }
}

/// Removes everything in folder `dir` (links as links, never followed).
fn empty_dir(dir: BorrowedFd<'_>, depth: usize) {
    if depth > DUP_MAX_DEPTH + 1 {
        return;
    }
    let Ok(it) = rfs::Dir::read_from(dir) else { return };
    let names: Vec<std::ffi::CString> = it.flatten().map(|e| e.file_name().to_owned()).filter(|n| n.as_bytes() != b"." && n.as_bytes() != b"..").collect();
    for n in names {
        let is_dir = rfs::statat(dir, n.as_c_str(), AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::Directory);
        if is_dir {
            if let Ok(fd) = rfs::openat(dir, n.as_c_str(), dir_flags() | OFlags::NOFOLLOW, Mode::empty()) {
                empty_dir(fd.as_fd(), depth + 1);
            }
            let _ = rfs::unlinkat(dir, n.as_c_str(), AtFlags::REMOVEDIR);
        } else {
            let _ = rfs::unlinkat(dir, n.as_c_str(), AtFlags::empty());
        }
    }
}

fn no_trash() -> Fail {
    Fail::new(ErrorCode::Internal, "no trash on this machine can take it; nothing was deleted")
}

/// `YYYY-MM-DDThh:mm:ss` in local time (the trash specification's DeletionDate).
#[allow(unsafe_code)]
fn local_date() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let t = libc::time_t::try_from(now).unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes only into `tm` and reads `t`; both live on this stack frame.
    let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
    if !ok {
        return "1970-01-01T00:00:00".into();
    }
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Opens (making it when needed, 0700) a trash folder with `files/` and `info/`; a link or a
/// non-folder there is never used.
fn open_trash(path: &Path, make: bool) -> Option<OwnedFd> {
    if make {
        let mut cur = PathBuf::new();
        for c in path.components() {
            cur.push(c);
            if std::fs::symlink_metadata(&cur).is_err() {
                let _ = rfs::mkdir(&cur, Mode::from_raw_mode(0o700));
            }
        }
    }
    let fd = rfs::open(path, dir_flags() | OFlags::NOFOLLOW, Mode::empty()).ok()?;
    for sub in ["files", "info"] {
        if make {
            let _ = rfs::mkdirat(&fd, sub, Mode::from_raw_mode(0o700));
        }
        let st = rfs::statat(&fd, sub, AtFlags::SYMLINK_NOFOLLOW).ok()?;
        if FileType::from_raw_mode(st.st_mode) != FileType::Directory {
            return None;
        }
    }
    Some(fd)
}

/// The trash for a file on device `dev` at `abs`, and the path its `.trashinfo` records
/// (absolute for the home trash, relative to the top folder otherwise).
fn trash_for(dev: u64, abs: &Path, home_trash: Option<&Path>) -> R<(OwnedFd, PathBuf)> {
    let home_trash = home_trash.map(Path::to_path_buf).or_else(super::home_trash);
    if let Some(ht) = &home_trash {
        // The home trash's own device: its nearest existing folder's.
        let probe = ht.ancestors().find(|a| a.exists()).map(Path::to_path_buf);
        let same = probe.and_then(|p| rfs::stat(&p).ok()).is_some_and(|s| self::dev(&s) == dev);
        if same && let Some(fd) = open_trash(ht, true) {
            return Ok((fd, abs.to_path_buf()));
        }
    }
    // The top folder of the file's file system: the last ancestor on the same device.
    let mut top = abs.parent().map(Path::to_path_buf).ok_or_else(no_trash)?;
    while let Some(up) = top.parent() {
        match rfs::stat(up) {
            Ok(s) if self::dev(&s) == dev => top = up.to_path_buf(),
            _ => break,
        }
    }
    let uid = rustix::process::getuid().as_raw();
    let rel = abs.strip_prefix(&top).map(Path::to_path_buf).map_err(|_| no_trash())?;
    // $top/.Trash/$uid only when .Trash is a real, sticky folder (the specification's check).
    let shared = top.join(".Trash");
    if let Ok(s) = rfs::lstat(&shared)
        && FileType::from_raw_mode(s.st_mode) == FileType::Directory
        && s.st_mode & 0o1000 != 0
        && let Some(fd) = open_trash(&shared.join(uid.to_string()), true)
    {
        return Ok((fd, rel));
    }
    let own = top.join(format!(".Trash-{uid}"));
    open_trash(&own, true).map(|fd| (fd, rel)).ok_or_else(no_trash)
}

/// An upload's temporary file and the folder it is linked into.
pub struct Upload {
    dir: OwnedFd,
    temp: String,
    name: String,
    file: std::fs::File,
    abs: Option<PathBuf>,
    /// The temporary file's device and inode (what its name must still name to be removed or
    /// linked in).
    id: (u64, u64),
}

/// A message for a temporary file that is no longer the upload's.
const TEMP_CHANGED: &str = "the upload's temporary file was changed on this machine; nothing was written";

impl Upload {
    /// The temporary file's path when the upload began (the journal).
    pub fn temp_path(&self) -> Option<PathBuf> {
        self.abs.clone()
    }

    /// The temporary file's device and inode (the journal).
    pub fn identity(&self) -> Option<(u64, u64)> {
        Some(self.id)
    }

    /// Whether the upload's folder is still `parents` under `root` (the same folder, not one
    /// moved out of the root or replaced meanwhile, reached without a link and in no git
    /// directory: [`Root::wdir`]).
    pub fn in_folder(&self, root: &Root, parents: &[&str]) -> bool {
        let Ok(now) = root.wdir(parents) else { return false };
        match (rfs::fstat(&now), rfs::fstat(&self.dir)) {
            (Ok(a), Ok(b)) => dev(&a) == dev(&b) && a.st_ino == b.st_ino,
            _ => false,
        }
    }

    /// Whether the temporary name still names the file this upload wrote (S14 review round 2:
    /// it is removed or linked in only then, never whatever else was put under that name).
    fn temp_is_ours(&self) -> bool {
        stat_at(self.dir.as_fd(), &self.temp).is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::RegularFile && (dev(&st), st.st_ino) == self.id)
    }

    /// Removes the temporary file, only while its name still names this upload's file.
    fn remove_temp(&self) {
        if self.temp_is_ours() {
            let _ = rfs::unlinkat(&self.dir, self.temp.as_str(), AtFlags::empty());
        }
    }

    pub fn write(&mut self, data: &[u8]) -> R<()> {
        self.file.write_all(data).map_err(|_| Fail::new(ErrorCode::Internal, "the upload could not be written on this machine"))
    }

    /// Syncs the file and links it in under its name, only while that name is free and the
    /// temporary name still names this upload's file.
    pub fn finish(self) -> R<()> {
        if self.file.sync_all().is_err() {
            self.abort();
            return Err(Fail::new(ErrorCode::Internal, "the upload could not be written on this machine"));
        }
        if !self.temp_is_ours() {
            return Err(Fail::new(ErrorCode::Internal, TEMP_CHANGED));
        }
        match rename_in_root(self.dir.as_fd(), &self.temp, self.dir.as_fd(), &self.name) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.remove_temp();
                Err(e)
            }
        }
    }

    pub fn abort(self) {
        self.remove_temp();
    }
}

/// Removes an upload's temporary file an earlier run left behind (the journal, at start), only
/// while `path` is still a regular file with that device and inode.
pub fn remove_left_temp(path: &Path, id: (u64, u64)) {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return };
    let Ok(dir) = rfs::open(parent, dir_flags(), Mode::empty()) else { return };
    if rfs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::RegularFile && (dev(&st), st.st_ino) == id) {
        let _ = rfs::unlinkat(&dir, name, AtFlags::empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without openat2 (an old kernel, a seccomp filter) the walk follows no link at all, inside
    /// the root or not: stricter than RESOLVE_BENEATH, never looser.
    #[test]
    fn the_fallback_walk_follows_no_link() {
        let base = std::env::temp_dir().join(format!("rea-walk-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(base.join("root/sub")).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        std::fs::write(base.join("root/sub/x"), "x").unwrap();
        std::os::unix::fs::symlink("sub", base.join("root/lnk")).unwrap();
        std::os::unix::fs::symlink("sub/x", base.join("root/fin")).unwrap();
        std::os::unix::fs::symlink(base.join("outside"), base.join("root/out")).unwrap();
        let root = Root::open(&std::fs::canonicalize(base.join("root")).unwrap()).unwrap();
        assert!(root.walk(&["sub", "x"], OFlags::RDONLY).is_ok());
        assert!(root.walk(&[], dir_flags()).is_ok(), "the root itself");
        for path in [&["lnk", "x"][..], &["fin"][..], &["out"][..], &["out", "y"][..]] {
            let e = root.walk(path, OFlags::RDONLY).unwrap_err();
            assert_eq!(e, Errno::LOOP, "{path:?}");
        }
        // A link opened as a folder (a listing of it) is the link it is, not "not a folder".
        assert_eq!(root.walk(&["out"], dir_flags()).unwrap_err(), Errno::LOOP);
        assert_eq!(root.walk(&["lnk"], dir_flags()).unwrap_err(), Errno::LOOP);
        // RESOLVE_BENEATH (this kernel): inside links are followed, the outside one refused.
        if openat2_in_use() {
            assert!(root.beneath(&["lnk", "x"], OFlags::RDONLY).is_ok());
            assert!(root.beneath(&["fin"], OFlags::RDONLY).is_ok());
            assert_eq!(root.beneath(&["out", "y"], OFlags::RDONLY).unwrap_err(), Errno::XDEV);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 review round 3: the fallback of a file system without `RENAME_NOREPLACE` unlinks the
    /// old name only while it still names the file it linked: a file another program put under
    /// that name between the link and the unlink survives (the old code removed it: a permanent
    /// delete), and the link made is taken back.
    #[test]
    fn the_rename_fallback_unlinks_only_the_file_it_linked() {
        let base = std::env::temp_dir().join(format!("rea-fallback-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("a"), "A").unwrap();
        std::fs::write(base.join("victim"), "VICTIM").unwrap();
        let dir = rfs::open(&base, dir_flags(), Mode::empty()).unwrap();
        let d = dir.as_fd();
        // The swap at the worst moment: `a` moved away, the victim moved under its name.
        let swap = || {
            std::fs::rename(base.join("a"), base.join("a-moved")).unwrap();
            std::fs::rename(base.join("victim"), base.join("a")).unwrap();
        };
        assert_eq!(link_then_unlink(d, OsStr::new("a"), d, OsStr::new("b"), swap), Err(Errno::BUSY));
        assert_eq!(std::fs::read_to_string(base.join("a")).unwrap(), "VICTIM", "the victim survives under the old name");
        assert_eq!(std::fs::read_to_string(base.join("a-moved")).unwrap(), "A");
        assert!(!base.join("b").exists(), "the link made is taken back");
        // Undisturbed, it moves the file; a folder is refused; an existing target is never replaced.
        assert_eq!(link_then_unlink(d, OsStr::new("a-moved"), d, OsStr::new("c"), || {}), Ok(()));
        assert_eq!((std::fs::read_to_string(base.join("c")).unwrap(), base.join("a-moved").exists()), ("A".into(), false));
        std::fs::create_dir(base.join("f")).unwrap();
        assert_eq!(link_then_unlink(d, OsStr::new("f"), d, OsStr::new("g"), || {}), Err(Errno::OPNOTSUPP));
        assert_eq!(link_then_unlink(d, OsStr::new("c"), d, OsStr::new("a"), || {}), Err(Errno::EXIST));
        assert_eq!(std::fs::read_to_string(base.join("a")).unwrap(), "VICTIM");
        // Through the public path on a thread that has no RENAME_NOREPLACE.
        force_rename_fallback_on_this_thread(true);
        assert_eq!(rename_noreplace(d, OsStr::new("c"), d, OsStr::new("e")), Ok(()));
        assert_eq!(rename_noreplace(d, OsStr::new("f"), d, OsStr::new("h")), Err(Errno::OPNOTSUPP));
        force_rename_fallback_on_this_thread(false);
        assert_eq!(std::fs::read_to_string(base.join("e")).unwrap(), "A");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 review round 2: one op's EPERM (here `O_NOATIME` on a file this user does not own) is
    /// that op's "permission denied"; openat2 stays in use for every other op.
    #[test]
    fn one_eperm_never_switches_off_openat2() {
        if rustix::process::getuid().is_root() {
            return;
        }
        let root = Root::open(Path::new("/etc")).unwrap();
        if !openat2_in_use() {
            return; // a kernel or sandbox without openat2: nothing to switch off
        }
        let e = root.beneath(&["passwd"], OFlags::RDONLY | OFlags::NOATIME).unwrap_err();
        assert_eq!(e, Errno::PERM);
        assert!(openat2_in_use(), "openat2 is still in use after one op's EPERM");
        assert_eq!(sys(e, "passwd").code, ErrorCode::Internal);
        assert!(root.beneath(&["hostname"], OFlags::RDONLY).is_ok() || !Path::new("/etc/hostname").exists());
    }
}
