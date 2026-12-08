// HERDR REA: file operations for the Files panel and its menu and dialogs.
//
// Local Windows: one fixed PowerShell script. The request (operation, root,
// paths) travels as base64-encoded JSON, so names never become part of a
// command line (no quoting or injection). The script refuses targets outside
// the space's folder, never overwrites, and deletes to the Recycle Bin.
// Other machines (M03): a fixed sh script run through herdr-core (REMOTE below);
// see docs/REMOTE-FILES-ARCHITECTURE.md.
import { exec, window } from "herdr";
import { LINUX_SCRIPT } from "./linux.js"; // HERDR REA M06

const SCRIPT = String.raw`
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$a = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($env:REA_OP_B64)) | ConvertFrom-Json
function Full($p) { [IO.Path]::GetFullPath($p) }
$root = (Full $a.root).TrimEnd('\','/')
function Inside($p) {
  $f = Full $p
  if (-not ($f.Equals($root, 'OrdinalIgnoreCase') -or $f.StartsWith($root + '\', 'OrdinalIgnoreCase'))) { throw "refused: $f is outside $root" }
  return $f
}
function Exists($p) { [IO.File]::Exists($p) -or [IO.Directory]::Exists($p) }
function Reply($o) { $o | ConvertTo-Json -Compress -Depth 4 }
switch ($a.op) {
  'new-file' {
    $p = Inside $a.path
    if (Exists $p) { throw "$($a.name) already exists" }
    $fs = [IO.File]::Open($p, [IO.FileMode]::CreateNew); $fs.Dispose(); Reply @{ path = $p }
  }
  'new-folder' {
    $p = Inside $a.path
    if (Exists $p) { throw "$($a.name) already exists" }
    [void][IO.Directory]::CreateDirectory($p); Reply @{ path = $p }
  }
  'rename' {
    $from = Inside $a.path; $to = Inside $a.to
    if ($from.Equals($root, 'OrdinalIgnoreCase')) { throw 'refused: the space folder itself' }
    if (-not (Exists $from)) { throw 'it no longer exists' }
    $caseOnly = $from.Equals($to, 'OrdinalIgnoreCase') -and -not $from.Equals($to, 'Ordinal')
    if ((Exists $to) -and -not $caseOnly) { throw "$([IO.Path]::GetFileName($to)) already exists" }
    $isDir = [IO.Directory]::Exists($from)
    if ($caseOnly) { $tmp = $from + '.rea-rename-' + [Guid]::NewGuid().ToString('N'); if ($isDir) { [IO.Directory]::Move($from, $tmp); [IO.Directory]::Move($tmp, $to) } else { [IO.File]::Move($from, $tmp); [IO.File]::Move($tmp, $to) } }
    elseif ($isDir) { [IO.Directory]::Move($from, $to) } else { [IO.File]::Move($from, $to) }
    Reply @{ path = $to }
  }
  'duplicate' {
    $from = Inside $a.path
    if (-not (Exists $from)) { throw 'it no longer exists' }
    $dir = [IO.Path]::GetDirectoryName($from); $base = [IO.Path]::GetFileNameWithoutExtension($from); $ext = [IO.Path]::GetExtension($from)
    if ([IO.Directory]::Exists($from)) { $base = [IO.Path]::GetFileName($from); $ext = '' }
    $n = 1; do { $suffix = if ($n -eq 1) { ' copy' } else { " copy $n" }; $to = Join-Path $dir ($base + $suffix + $ext); $n++ } while (Exists $to)
    $to = Inside $to
    if ([IO.Directory]::Exists($from)) { Copy-Item -LiteralPath $from -Destination $to -Recurse } else { [IO.File]::Copy($from, $to, $false) }
    Reply @{ path = $to }
  }
  'move' {
    $from = Inside $a.path; $to = Inside $a.to
    if (Exists $to) { throw "$([IO.Path]::GetFileName($to)) already exists there" }
    if ([IO.Directory]::Exists($from)) { [IO.Directory]::Move($from, $to) } else { [IO.File]::Move($from, $to) }
    Reply @{ path = $to }
  }
  'delete' {
    $p = Inside $a.path
    if ($p.Equals($root, 'OrdinalIgnoreCase')) { throw 'refused: the space folder itself' }
    Add-Type -AssemblyName Microsoft.VisualBasic
    $bin = [Microsoft.VisualBasic.FileIO.RecycleOption]::SendToRecycleBin; $ui = [Microsoft.VisualBasic.FileIO.UIOption]::OnlyErrorDialogs
    if ([IO.Directory]::Exists($p)) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p, $ui, $bin) }
    elseif ([IO.File]::Exists($p)) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p, $ui, $bin) }
    else { throw 'it no longer exists' }
    Reply @{ path = $p; recycled = $true }
  }
  'info' {
    $p = Inside $a.path; $i = Get-Item -LiteralPath $p -Force
    Reply @{ path = $p; size = $(if ($i.PSIsContainer) { $null } else { $i.Length }); modified = $i.LastWriteTime.ToString('o'); readonly = [bool]($i.Attributes -band [IO.FileAttributes]::ReadOnly); hidden = [bool]($i.Attributes -band [IO.FileAttributes]::Hidden); link = $i.LinkType }
  }
  'reveal' {
    $p = Inside $a.path
    Start-Process explorer.exe -ArgumentList ('/select,"' + $p + '"'); Reply @{ path = $p }
  }
  default { throw "unknown operation $($a.op)" }
}
`;

const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/** UTF-8 then base64, without relying on TextEncoder or btoa. */
export function b64(text) {
  const bytes = [];
  for (const ch of text) {
    let c = ch.codePointAt(0);
    if (c < 0x80) bytes.push(c);
    else if (c < 0x800) bytes.push(0xc0 | (c >> 6), 0x80 | (c & 63));
    else if (c < 0x10000) bytes.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    else bytes.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
  }
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
    out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + (i + 1 < bytes.length ? B64[(n >> 6) & 63] : "=") + (i + 2 < bytes.length ? B64[n & 63] : "=");
  }
  return out;
}

// HERDR REA M03: the same operations on another machine (a Unix shell there).
// One fixed sh script; the operation and paths are its positional arguments,
// passed by herdr-core's exec as an argument vector, so names are never parsed
// as shell. Same rules: inside the space folder, never overwrite, and delete
// moves to the user's trash there (~/.local/share/Trash, as desktops do), never rm.
export const REMOTE = String.raw`
set -eu
op=$1; root=\${2%/}; p=\${3-}; to=\${4-}; url=\${5:-$p}
die() { printf '%s\n' "$*" >&2; exit 3; }
proot=$(cd -P -- "$root" 2>/dev/null && pwd -P) || die "the space folder $root is missing"
inside() {
  case "$1" in "$root"|"$root"/*) ;; *) die "refused: $1 is outside $root" ;; esac
  case "/$1/" in */../*|*/./*) die "refused: $1 has . or .. in it" ;; esac
  # HERDR REA M06: the resolved parent must also be in the space folder, so a linked (name-check: keep (upstream-sync marker in an embedded shell script))
  # folder inside it cannot carry an operation outside (same rule as local Linux).
  [ "$1" = "$root" ] && return 0
  d=$(cd -P -- "\${1%/*}" 2>/dev/null && pwd -P) || die "the folder for \${1##*/} no longer exists"
  case "$d" in "$proot"|"$proot"/*) ;; *) die "refused: \${1##*/} is in a linked folder outside $root" ;; esac
}
inside "$p"
case "$op" in
  new-file) [ -e "$p" ] || [ -L "$p" ] && die "\${p##*/} already exists"; ( set -C; : > "$p" ) ;;
  new-folder) [ -e "$p" ] || [ -L "$p" ] && die "\${p##*/} already exists"; mkdir -- "$p" ;;
  rename|move)
    inside "$to"; [ "$p" = "$root" ] && die "refused: the space folder itself"
    [ -e "$p" ] || [ -L "$p" ] || die "it no longer exists"
    [ -e "$to" ] || [ -L "$to" ] && die "\${to##*/} already exists"
    mv -- "$p" "$to" ;;
  duplicate)
    [ -e "$p" ] || die "it no longer exists"
    dir=\${p%/*}; name=\${p##*/}; base=$name; ext=
    if [ ! -d "$p" ]; then case "$name" in ?*.*) base=\${name%.*}; ext=.\${name##*.} ;; esac; fi
    n=1; while :; do if [ $n -eq 1 ]; then s=" copy"; else s=" copy $n"; fi; to="$dir/$base$s$ext"; [ -e "$to" ] || [ -L "$to" ] || break; n=$((n+1)); done
    inside "$to"; cp -R -P -p -- "$p" "$to"; printf '%s\n' "$to" ;;
  delete)
    [ "$p" = "$root" ] && die "refused: the space folder itself"
    [ -e "$p" ] || [ -L "$p" ] || die "it no longer exists"
    trash=\${XDG_DATA_HOME:-$HOME/.local/share}/Trash; mkdir -p -- "$trash/files" "$trash/info"
    name=\${p##*/}; t=$name; n=1; while [ -e "$trash/files/$t" ] || [ -e "$trash/info/$t.trashinfo" ]; do n=$((n+1)); t="$name.$n"; done
    printf '[Trash Info]\nPath=%s\nDeletionDate=%s\n' "$url" "$(date +%Y-%m-%dT%H:%M:%S)" > "$trash/info/$t.trashinfo"
    mv -- "$p" "$trash/files/$t" ;;
  info)
    if [ -d "$p" ]; then printf 'kind=folder\n'; else printf 'kind=file\nsize=%s\n' "$(wc -c < "$p" | tr -d ' ')"; fi
    printf 'modified=%s\n' "$(date -r "$p" +%Y-%m-%dT%H:%M:%S%z 2>/dev/null || true)"
    [ -w "$p" ] || printf 'readonly=1\n'; [ -L "$p" ] && printf 'link=symlink\n'; : ;;
  *) die "unknown operation $op" ;;
esac
`.replaceAll("\\${", "${"); // String.raw keeps the backslash that stops JS from reading ${ as a placeholder

/** Can this machine's files be changed from here? This Windows computer, or another machine. */
export function canChange(on) {
  return Boolean(on) || ["windows", "linux"].includes(window()?.platform);
}

async function remoteOp(request) {
  const { op, on, root, path, to } = request;
  if (!["new-file", "new-folder", "rename", "move", "duplicate", "delete", "info"].includes(op)) throw new Error("That isn't available on another machine");
  // $5: the path URL-encoded, as the freedesktop trash spec wants it in .trashinfo.
  const r = await exec("sh", ["-c", REMOTE, "sh", op, root, path ?? "", to ?? "", encodeURI(path ?? "")], { on, timeout: 60000 });
  if (r.code !== 0) throw new Error((r.stderr || r.stdout || "it failed").trim().split("\n").pop());
  if (op === "duplicate") return { path: r.stdout.trim() };
  if (op === "delete") return { path, trashed: true };
  if (op === "info") {
    const f = Object.fromEntries(r.stdout.split("\n").filter((l) => l.includes("=")).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)]));
    return { path, size: f.size ? Number(f.size) : null, modified: f.modified || null, readonly: f.readonly === "1", hidden: /(^|\/)\.[^/]+$/.test(path), link: f.link ?? null };
  }
  return { path: to ?? path };
}

/** Runs one operation; resolves with its reply object or rejects with a readable message. */
export async function fileOp(request) {
  if (request.on) return remoteOp(request);
  // HERDR REA M06: local Linux uses an argument vector, with no shell interpolation.
  if (window()?.platform === "linux") {
    const r = await exec("python3", ["-c", LINUX_SCRIPT, JSON.stringify(request)], { timeout: 60000 });
    if (r.code !== 0) throw new Error((r.stderr || r.stdout || "File operation failed (Python 3 is required)").trim());
    return JSON.parse(r.stdout.trim());
  }
  if (window()?.platform !== "windows") throw new Error("Changing files here isn't available yet (this computer on Windows or Linux only)");
  // The request rides in an environment variable set by the script's own first line,
  // so it is data, never parsed as PowerShell.
  const payload = b64(JSON.stringify(request));
  const r = await exec("powershell", ["-NoProfile", "-NonInteractive", "-Command", `$env:REA_OP_B64 = '${payload}'; ` + SCRIPT], { timeout: 60000 });
  if (r.code !== 0) {
    const msg = (r.stderr || r.stdout || "it failed").split(/\r?\n/).find((l) => l.trim() && !/^At line|^\+|^ *\+|CategoryInfo|FullyQualifiedErrorId/.test(l)) ?? "it failed";
    throw new Error(msg.replace(/^.*?: /, "").trim());
  }
  try { return JSON.parse(r.stdout.trim() || "{}"); } catch { return {}; }
}

/** Copies text to this computer's clipboard. HERDR REA M06: GPUI's own clipboard
 *  (Windows, X11, Wayland), with no helper program or shell. */
export function copyText(text, cx) {
  cx.write_to_clipboard(String(text));
}

/** Joins a space folder and a relative path the way the folder's machine writes paths. */
export function join(root, rel, on) {
  if (!rel) return root;
  const sep = !on && /^[a-z]:|^\\\\/i.test(root) ? "\\" : "/";
  return root.replace(/[\\/]+$/, "") + sep + rel.split("/").join(sep);
}

export function parent(rel) {
  const i = rel.lastIndexOf("/");
  return i < 0 ? "" : rel.slice(0, i);
}

export function baseName(rel) {
  return rel.slice(rel.lastIndexOf("/") + 1);
}

/** A name a person typed: one path segment, no reserved characters or names. */
export function badName(name, on) {
  if (!name || !name.trim()) return "Type a name";
  // HERDR REA M06: Linux and the POSIX remote backend allow Windows-reserved names.
  if (on || window()?.platform === "linux") {
    if (/[\/\u0000-\u001f]/.test(name) || name === "." || name === "..") return "Use one file name without / or control characters";
    return null;
  }
  if (/[\\/:*?"<>|\u0000-\u001f]/.test(name)) return "A name can't contain \\ / : * ? \" < > |";
  if (name === "." || name === "..") return "Not a valid name";
  if (/[. ]$/.test(name)) return "Windows names can't end with a dot or a space";
  if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i.test(name)) return "That name is reserved by Windows";
  return null;
}
