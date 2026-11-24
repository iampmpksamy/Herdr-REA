# Linux platform abstractions

## Local file operations

`defaults/mods/files/linux.js` exports a fixed Python script. `files/ops.js` chooses it only for
local Linux; local Windows keeps its existing fixed PowerShell script, and remote requests keep
the existing REMOTE backend. Each request is a JSON argv element passed through the core's exec
API, never interpolated shell text. Python 3 is an explicit runtime/package dependency.

Operations implemented: exclusive file creation, directory creation, rename/move with Linux
`renameat2(RENAME_NOREPLACE)` — falling back to refuse-if-present then `rename` where the
filesystem answers EINVAL/ENOSYS/EOPNOTSUPP (measured: ntfs-3g/FUSE answers EINVAL to every
NOREPLACE rename) — independent duplication, lstat information, GIO trash, containing folder
opening. Errors reach the panel as short sentences ("x already exists", "Permission denied: x",
"it no longer exists", "This folder is read-only"). Copy path/name uses GPUI's native clipboard on every OS (no helper program).
Failures reach the existing panel error
UI. No permanent-delete or insecure rename fallback is used.

The backend checks absolute/lexical workspace containment and the resolved parent directory,
rejects `..` and the workspace itself, preserves duplicated symlinks rather than following them,
and refuses existing destinations. This protects ordinary operations against symlink-parent
escapes, but it is **not a sandbox against a concurrent malicious process swapping directory
ancestors**. Mods themselves are trusted executable code. Descriptor-relative hardened operations
would be needed for that stronger threat model. The remote `sh` backend now applies the same
resolved-parent rule (`cd -P; pwd -P`), closing a symlinked-folder escape found in M06
(MILESTONE-06-SECURITY-REVIEW.md S1); it has the same concurrent-swap limit.

Linux file names permit Windows-reserved names; remote POSIX dialogs use the same naming rule.
The folder action says "Open containing folder" on Linux. Measured in M06: GIO trash (and
restore through gvfs), GPUI's X11 clipboard both ways, all menu operations by real clicks.
Not measured: the Wayland clipboard with an independent client, and the desktop file manager
opened by "Open containing folder".
No new file content is sent to an online service.

## Viewer IPC

`src/control.rs::bind_private` binds the socket inside a fresh 0700 directory, makes it 0600 and
renames it into place, so it is never reachable more loosely (bind follows the umask: 0775 under
Ubuntu's 002). It fails closed. Two Unix tests pass on Linux. Windows socket behavior is unchanged. Core IPC remains owned by
upstream and uses its existing private endpoint policy.

## Packaging and build

`rea-env.sh` checks the Linux toolchain without installation. `build-linux.sh` builds the locked
GNU target. `test-linux.sh` uses an isolated app home, test tmp directory, core session and XDG
directories. The prepared Ubuntu workflow has read-only repository permissions and no publication.
`package-linux.py` packages existing native executable/core inputs after checksum and version
checks. It refuses PE/non-x86-64 files, missing notices, output paths outside the checkout, and
overwriting existing artifacts. The .deb installs independent paths with no maintainer scripts,
services or session termination. `scripts/install-linux` now stages these packages instead of
linking a checkout into the official upstream Herdr name.

The Linux core comes from `releases.herdr.dev/core/0.1.22/herdr-core-linux-x86_64.tar.gz`
(SHA-256 `3054ec39…a5df`, as listed in that release's `manifest.json`, whose Windows entry
matches the hash pinned since M02); the executable is `b8a6ed37…619f` and reports `hc 0.1.22`.
Packages were built and their lifecycle tested in clean `ubuntu:24.04` containers (see the test
report). AppImage, ARM64, signing and XDG data migration are not implemented.
