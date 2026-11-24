// HERDR REA: file operations for the Files panel and its menu and dialogs.
//
// Local Windows: one fixed PowerShell script. The request (operation, root,
// paths) travels as base64-encoded JSON, so names never become part of a
// command line (no quoting or injection). The script refuses targets outside
// the space's folder, never overwrites, and deletes to the Recycle Bin.
// Other machines: listing and reading only in Milestone 02 (changing files
// there needs an authorized remote test setup; see docs/FILE-EXPLORER-ARCHITECTURE.md).
import { exec, window } from "herdr";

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
  'clipboard' { Set-Clipboard -Value ([string]$a.text); Reply @{ ok = $true } }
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

/** Can this machine's files be changed from here? Only this Windows computer in M02. */
export function canChange(on) {
  return !on && window()?.platform === "windows";
}

/** Runs one operation; resolves with its reply object or rejects with a readable message. */
export async function fileOp(request) {
  if (request.on || window()?.platform !== "windows") throw new Error("Changing files here isn't available yet (this computer on Windows only)");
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

/** Copies text to the system clipboard (this computer). */
export function copyText(text) {
  return fileOp({ op: "clipboard", root: "C:\\", text });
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
export function badName(name) {
  if (!name || !name.trim()) return "Type a name";
  if (/[\\/:*?"<>|\u0000-\u001f]/.test(name)) return "A name can't contain \\ / : * ? \" < > |";
  if (name === "." || name === "..") return "Not a valid name";
  if (/[. ]$/.test(name)) return "Windows names can't end with a dot or a space";
  if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i.test(name)) return "That name is reserved by Windows";
  return null;
}
