# Linux platform abstractions

## Local file operations

`defaults/mods/files/linux.js` exports a fixed Python script. `files/ops.js` chooses it only for
local Linux; local Windows keeps its existing fixed PowerShell script, and remote requests keep
the existing REMOTE backend. Each request is a JSON argv element passed through the core's exec
API, never interpolated shell text. Python 3 is an explicit runtime/package dependency.

Operations implemented: exclusive file creation, directory creation, rename/move with Linux
`renameat2(RENAME_NOREPLACE)`, independent duplication, lstat information, GIO trash, containing
folder opening. Copy path/name uses GPUI's native clipboard on every OS (no helper program).
Failures reach the existing panel error
UI. No permanent-delete or insecure rename fallback is used.

The backend checks absolute/lexical workspace containment and the resolved parent directory,
rejects `..` and the workspace itself, preserves duplicated symlinks rather than following them,
and refuses existing destinations. This protects ordinary operations against symlink-parent
escapes, but it is **not a sandbox against a concurrent malicious process swapping directory
ancestors**. Mods themselves are trusted executable code. Descriptor-relative hardened operations
would be needed for that stronger threat model. Existing remote confinement also needs a dedicated
symlink/race audit; it is not strengthened merely by adding this local backend.

Linux file names permit Windows-reserved names; remote POSIX dialogs use the same naming rule.
The folder action says "Open containing folder" on Linux. Actual GIO trash restore, GPUI's Wayland/X11
clipboard and file-manager integration require a Linux desktop test, not mocked success.
No new file content is sent to an online service.

## Viewer IPC

`src/control.rs::secure_socket` applies 0600 after binding and refuses to serve on a permission
error. A Unix-only test sets permissive mode then verifies the owner-only result. It has not run
on Linux in this environment. Windows socket behavior is unchanged. Core IPC remains owned by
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

AppImage, ARM64, automatic update/signing, XDG data migration and a reviewed Linux core download
are not implemented in this increment. Packaging source is IMPLEMENTED_UNTESTED until real
native inputs, dependency inspection and clean-profile package lifecycle tests pass.
