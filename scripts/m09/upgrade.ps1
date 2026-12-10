# OpTermix M09 S8: the Windows upgrade harness 0.8.0 -> 0.9.0 (gates 6, 9 Windows leg, 11, 12).
# Runs on a disposable GitHub-hosted runner only (windows-2022, job ci-upgrade); it installs MSIs
# per user, writes HKCU and the runner user's ~/.config, and starts a Hub, cores and programs.
#
#   pwsh -NoProfile -File scripts/m09/upgrade.ps1 -Action bump -Version 0.9.0
#       the manifests of our crates to <Version> in the runner's checkout (a test build of a
#       branch whose manifests still say 0.8.0: an MSI needs a numeric x.y.z; never committed)
#   pwsh -NoProfile -File scripts/m09/upgrade.ps1 -Action run -OldMsi <HerdrREA-0.8.0-x64.msi>
#       -NewMsi <OpTermix-0.9.x-x64.msi> -HubBin <optermix-hub.exe> -Out <results.json>
#       [-Port 18961] [-Session herdr-rea] [-Work <dir>]
#
# Steps of `run`: the 0.8.0 MSI (one ARP entry "Herdr REA"), a Hub on 127.0.0.1 (the Windows test
# build of this tree: no 0.8.0 Windows Hub exists), the 0.8.0 core with a marker terminal in the
# core session, the person's files (settings, keys, layout, mod, lost-programs record), the 0.8.0
# connector paired with Credential Manager and autostart on (Run value), the 0.8.0 window and the
# connector daemon running -> the 0.9.0 MSI with /qb (gate 12: exit code 0 or 3010, no prompt,
# both programs closed, the core and its terminal alive) -> gate 6: one ARP entry "OpTermix", old
# folder and key gone, the Run value still the 0.8.0 one until the app opens -> the app opens
# (optermix.exe; its connector start) -> the folder moved with the pinned tag, files identical,
# Credential Manager targets unchanged (target, last written, secret), the 0.9.0 connector
# authenticates as the same device (Hub link view), Run value OpTermixConnector with the new
# path -> 0.9.0 reaches the 0.8.0 core's terminal (gate 12) -> rollback by MIGRATION-GUIDE's
# Windows steps (gate 9): the 0.8.0 connector authenticates with the same credentials.
# Results: one JSON file of checks (PASS/FAIL/KNOWN with detail); exit 1 when anything FAILs.
[CmdletBinding()]
param(
    [ValidateSet('bump', 'run')][string]$Action = 'run',
    [string]$Version = '0.9.0',
    [string]$OldMsi, [string]$NewMsi, [string]$HubBin, [string]$Out,
    [int]$Port = 18961,
    [string]$Session = 'herdr-rea',  # name-check: keep (the kept core session, owner decision)
    [string]$Work
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$legacyProduct = 'Herdr REA'           # name-check: keep (0.8.0 product, ARP and folder)
$legacyHomeName = 'herdr-rea'          # name-check: keep (0.8.0 home folder)
$legacyConn = 'herdr-rea-connector'    # name-check: keep (0.8.0 connector program and credential prefix)
$legacyApp = 'herdr-rea'               # name-check: keep (0.8.0 window program)
$legacyRun = 'HerdrREAConnector'       # name-check: keep (0.8.0 Run value)

if ($Action -eq 'bump') {
    # 0.10.x too (M10): the rename upgrade is still tested from the published 0.8.0 to this tree.
    if ($Version -cnotmatch '^0\.(9|[1-9][0-9])\.[0-9]+$') { throw 'Version must be 0.9.x or a later 0.x' }
    $ours = 'herdr-app', 'optermix-connector', 'optermix-hub', 'rea-protocol', 'optermix-migrate'
    foreach ($f in 'Cargo.toml', 'connector/Cargo.toml', 'gateway/Cargo.toml', 'protocol/rea-protocol/Cargo.toml', 'crates/optermix-migrate/Cargo.toml') {
        $p = Join-Path $repo $f; $t = [IO.File]::ReadAllText($p)
        $n = [regex]::new('(?ms)^(\[package\][^\[]*?^version = )"0\.8\.0"').Replace($t, "`$1`"$Version`"", 1)
        if ($n -eq $t) { throw "bump: nothing changed in $f" }
        [IO.File]::WriteAllText($p, $n)
    }
    foreach ($f in 'Cargo.lock', 'connector/Cargo.lock', 'gateway/Cargo.lock') {
        $p = Join-Path $repo $f; $t = [IO.File]::ReadAllText($p); $n = $t
        # \r?\n: a Windows checkout (core.autocrlf) has CRLF line ends.
        foreach ($c in $ours) { $n = [regex]::Replace($n, "(name = `"$([regex]::Escape($c))`"\r?\nversion = )`"0\.8\.0`"", "`${1}`"$Version`"") }
        if ($n -eq $t) { throw "bump: nothing changed in $f" }
        [IO.File]::WriteAllText($p, $n)
    }
    Write-Output "manifests bumped to $Version (runner checkout only)"
    exit 0
}

# ---- guards -------------------------------------------------------------------------------------------
if (-not $IsWindows) { throw 'upgrade.ps1 run is for Windows' }
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'upgrade.ps1 run installs MSIs and writes HKCU: only on a disposable GitHub-hosted runner' }
foreach ($p in $OldMsi, $NewMsi, $HubBin) { if (-not $p -or -not (Test-Path $p)) { throw "missing input: $p" } }
# Full paths: msiexec cannot open a relative package path (error 1619).
$OldMsi = (Resolve-Path $OldMsi).Path; $NewMsi = (Resolve-Path $NewMsi).Path; $HubBin = (Resolve-Path $HubBin).Path
if (-not $Work) { $Work = Join-Path $env:RUNNER_TEMP 'm09-s8' }
New-Item -ItemType Directory -Force $Work, "$Work\hub\data", "$Work\hub\ws", "$Work\logs" | Out-Null
$progs = Join-Path $env:LOCALAPPDATA 'Programs'
$oldDir = Join-Path $progs $legacyProduct
$newDir = Join-Path $progs 'OpTermix'
$cfg = Join-Path $env:USERPROFILE '.config'
$legacyHome = Join-Path $cfg $legacyHomeName
$newHome = Join-Path $cfg 'optermix'
foreach ($p in $oldDir, $newDir, $legacyHome, $newHome) { if (Test-Path $p) { throw "the runner is not clean: $p exists" } }
$hub = "http://127.0.0.1:$Port"
$env:HISTFILE = ''

$checks = [System.Collections.Generic.List[object]]::new()
function Rec([string]$gate, [string]$check, $ok, [string]$detail = '') {
    $r = if ($ok -is [string]) { $ok } elseif ($ok) { 'PASS' } else { 'FAIL' }
    $d = $detail.Replace($env:USERPROFILE, '~').Replace($repo, '<repo>')
    if ($d.Length -gt 600) { $d = $d.Substring(0, 600) }
    $checks.Add([ordered]@{ gate = $gate; check = $check; result = $r; detail = $d })
    Write-Output ("{0}  [{1}] {2}" -f $r, $gate, $check)
}
function J([string]$text) { try { return ($text -split "`n" | Where-Object { $_.Trim() } | Select-Object -Last 1) | ConvertFrom-Json } catch { return $null } }
function Hub([string[]]$a) {
    $env:S8_HUB = $hub; $env:S8_OWNER = "$Work\owner.json"; $env:S8_CI = '1'
    return (& node "$repo\scripts\m09\s8-hub.mjs" @a 2>&1 | Out-String)
}
function DevKeys([string]$json) {
    $d = @($json | ConvertFrom-Json -ErrorAction SilentlyContinue)
    return (($d | ForEach-Object { "$($_.device_id)|$($_.name)|$($_.pubkey_fpr)" } | Sort-Object) -join ';')
}
function Conn([string]$exe, [string[]]$a) { return (& $exe --session $Session --json @a 2>&1 | Out-String) }
function Hc([string]$exe, [string[]]$a) { $env:HC_SESSION = $Session; return (& $exe @a 2>&1 | Out-String) }
function Msi([string]$verb, [string]$file, [string]$ui, [string]$log) {
    $p = Start-Process msiexec.exe -ArgumentList @($verb, "`"$file`"", $ui, '/l*v', "`"$log`"") -PassThru
    # Never wait forever on an installer (a hidden prompt would hold the job to its timeout).
    if (-not $p.WaitForExit(300000)) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; return -1 }
    return $p.ExitCode
}
function MsiDiag([string]$log, [int]$rc) {
    # The installer log in the job log (the evidence artifact may not upload): what failed or where it waited.
    Write-Output "  msiexec exit $rc; log $log"
    $l = Get-Content $log -ErrorAction SilentlyContinue
    if (-not $l) { Write-Output '  (no log)'; return }
    $l | Select-String -Pattern 'Return value 3|Error \d{4}|error \d{4}|FilesInUse|RMFilesInUse|RESTART|Note: 1: 1[0-9]{3}|CustomAction .* returned' |
        Select-Object -First 25 | ForEach-Object { Write-Output "  msi! $($_.Line)" }
    # The order the actions ran in, and the move of a running 0.8.0 core.
    $l | Select-String -Pattern 'Action start .*: (FindRelatedProducts|AppSearch|ParkLegacyCore|WixCloseApplications|InstallValidate|InstallInitialize|UnparkLegacyCore|StopLegacyConnector|InstallFiles|RemoveExistingProducts|InstallFinalize)\.|ParkLegacyCore|Product: ' |
        Select-Object -First 30 | ForEach-Object { Write-Output "  msi> $($_.Line)" }
    # Where it waited: the longest pause between two timestamped lines, with the lines before it.
    $prev = $null; $gapAt = -1; $gap = 0
    for ($i = 0; $i -lt $l.Count; $i++) {
        if ($l[$i] -match '\[(\d\d):(\d\d):(\d\d):(\d\d\d)\]') {
            $t = [int]$Matches[1] * 3600 + [int]$Matches[2] * 60 + [int]$Matches[3]
            if ($null -ne $prev -and ($t - $prev) -gt $gap) { $gap = $t - $prev; $gapAt = $i }
            $prev = $t
        }
    }
    Write-Output "  longest pause: $gap s before log line $gapAt of $($l.Count)"
    if ($gapAt -ge 0) { $l | Select-Object -Skip ([Math]::Max(0, $gapAt - 45)) -First 50 | ForEach-Object { Write-Output "  msi~ $_" } }
    $l | Select-Object -Last 15 | ForEach-Object { Write-Output "  msi| $_" }
}
function Arp() {
    # Windows Installer keeps a per-user product's Programs and Features entry under
    # Installer\UserData\<SID>\Products\*\InstallProperties (not always under HKCU ...\Uninstall).
    # Both are read; one entry per product code (from UninstallString "MsiExec.exe /X{...}").
    $keys = @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
              'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
              'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
              'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\*\Products\*\InstallProperties')
    $seen = @{}
    foreach ($k in $keys) {
        Get-ItemProperty $k -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -in @($legacyProduct, 'OpTermix') } | ForEach-Object {
            $code = if ("$($_.UninstallString)" -match '\{[0-9A-Fa-f-]{36}\}') { $Matches[0].ToUpper() } else { $_.PSChildName }
            if (-not $seen.ContainsKey($code)) { $seen[$code] = [ordered]@{ name = $_.DisplayName; version = $_.DisplayVersion; code = $code } }
        }
    }
    $seen.Values
}
function RunValue([string]$name) { (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name $name -ErrorAction SilentlyContinue).$name }
function Sha([string]$p) { if (Test-Path $p) { (Get-FileHash $p -Algorithm SHA256).Hash.ToLower() } else { 'missing' } }
$userFiles = 'settings.json', 'keys.json', 'layouts\s8.json', 'mods\s8-note\main.js', 'data\rea-programs.json', 'connector\device.json', 'connector\policy.json'
function FilesSum([string]$home_) { ($userFiles | ForEach-Object { "$(Sha (Join-Path $home_ $_)) $_" }) -join "`n" }

# Credential Manager: every generic credential of the connector (target, last written, a hash of
# the secret kept in memory only for an equality check).
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class S8Cred {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct CREDENTIAL { public int Flags; public int Type; public string TargetName; public string Comment; public long LastWritten;
    public int CredentialBlobSize; public IntPtr CredentialBlob; public int Persist; public int AttributeCount; public IntPtr Attributes;
    public string TargetAlias; public string UserName; }
  [DllImport("advapi32", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CredEnumerate(string filter, int flags, out int count, out IntPtr creds);
  [DllImport("advapi32")] static extern void CredFree(IntPtr p);
  public static List<string[]> List(string filter) {
    var r = new List<string[]>(); int n; IntPtr p;
    if (!CredEnumerate(filter, 0, out n, out p)) return r;
    try { for (int i = 0; i < n; i++) {
      var c = (CREDENTIAL)Marshal.PtrToStructure(Marshal.ReadIntPtr(p, i * IntPtr.Size), typeof(CREDENTIAL));
      var blob = new byte[c.CredentialBlobSize]; if (c.CredentialBlobSize > 0) Marshal.Copy(c.CredentialBlob, blob, 0, blob.Length);
      var h = BitConverter.ToString(System.Security.Cryptography.SHA256.Create().ComputeHash(blob)).Replace("-", "");
      r.Add(new[] { c.TargetName, DateTime.FromFileTimeUtc(c.LastWritten).ToString("o"), h }); } }
    finally { CredFree(p); }
    return r; }
}
'@
function Creds() { [S8Cred]::List("$legacyConn/*") | ForEach-Object { "$($_[0])|$($_[1])|$($_[2])" } | Sort-Object }
function CredsView($list) { ($list | ForEach-Object { ($_ -split '\|')[0..1] -join ' ' }) -join '; ' }

$hubProc = $null
try {
    # ---- 0.8.0 installed, Hub, pairing ------------------------------------------------------------
    $rc = Msi '/i' $OldMsi '/qn' "$Work\logs\msi-0.8.0.log"
    $arp = @(Arp)
    # Shown in the job log too (the evidence file is an artifact, which may not upload).
    Write-Output "0.8.0 install: msiexec exit $rc; ARP: $($arp | ConvertTo-Json -Compress); folder $oldDir exists: $(Test-Path $oldDir)"
    if (Test-Path $oldDir) { Get-ChildItem $oldDir | ForEach-Object { Write-Output "  $($_.Name)" } }
    if ($rc -ne 0 -or -not (Test-Path $oldDir)) {
        $msiLog = Get-Content "$Work\logs\msi-0.8.0.log" -ErrorAction SilentlyContinue
        $at = ($msiLog | Select-String -Pattern 'Return value 3' | Select-Object -First 1).LineNumber
        $from = if ($at) { [Math]::Max(0, $at - 40) } else { [Math]::Max(0, $msiLog.Count - 40) }
        $msiLog | Select-Object -Skip $from -First 45 | ForEach-Object { Write-Output "  msi| $_" }
        Get-ChildItem (Join-Path $env:LOCALAPPDATA 'Programs') -ErrorAction SilentlyContinue | ForEach-Object { Write-Output "  Programs\$($_.Name)" }
    }
    Rec 6 '0.8.0 MSI installed per user: one ARP entry, its folder' ($rc -eq 0 -and $arp.Count -eq 1 -and $arp[0].name -eq $legacyProduct -and (Test-Path "$oldDir\$legacyConn.exe")) "exit $rc; $($arp | ConvertTo-Json -Compress)"
    $oldConn = "$oldDir\$legacyConn.exe"; $oldHc = "$oldDir\core\hc.exe"
    $env:REA_GW_BIND = "127.0.0.1:$Port"; $env:REA_GW_DATA = "$Work\hub\data"
    # No workspace roots: the Hub takes POSIX roots only (it ships as a Linux image); the test needs none.
    $env:REA_GW_ROOTS = $null
    $env:REA_GW_COOKIE_SECURE = '0'; $env:REA_HUB_CONNECTORS = '1'; $env:REA_GW_CORE_SESSION = 'rea-m09-s8-hub'
    # The Hub's own core: a copy, so the MSIs never meet a Hub process in the install folders.
    New-Item -ItemType Directory -Force "$Work\hubcore" | Out-Null
    Copy-Item "$oldDir\core\*" "$Work\hubcore\" -Recurse
    $env:REA_GW_HC = "$Work\hubcore\hc.exe"; $env:REA_HUB_NAME = 'S8 Hub'
    $hubProc = Start-Process $HubBin -PassThru -NoNewWindow -RedirectStandardOutput "$Work\logs\hub.out" -RedirectStandardError "$Work\logs\hub.err"
    foreach ($i in 1..100) { try { if ((Invoke-WebRequest "$hub/api/v1/health" -UseBasicParsing -TimeoutSec 2).StatusCode -eq 200) { break } } catch {}; Start-Sleep -Milliseconds 200 }
    $setup = J (Hub 'setup', "$Work\hub\data\setup-token")
    Rec 6 'Hub up on 127.0.0.1 (owner, step-up, connections on)' ($setup.ok) ($setup | ConvertTo-Json -Compress)
    if (-not $setup.ok) {
        Write-Output "  hub process exited: $($hubProc.HasExited) $(if ($hubProc.HasExited) { "(exit $($hubProc.ExitCode))" })"
        foreach ($f in 'hub.out', 'hub.err') { Get-Content "$Work\logs\$f" -Tail 30 -ErrorAction SilentlyContinue | ForEach-Object { Write-Output "  $f| $_" } }
        Write-Output "  s8-hub setup: $((Hub 'setup', "$Work\hub\data\setup-token").Trim())"
        throw 'the Hub did not come up: nothing after this can pass'
    }

    $env:HC_SESSION = $Session
    Hc $oldHc 'server', 'start', '--json' | Out-Null
    $mark = J (Hc $oldHc 'run', '--bg', '--keep', '--json', '--name', 's8mark', '--', 'pwsh', '-NoProfile', '-Command', '$i=0; while ($true) { $i++; Write-Output "S8MARK-$i"; Start-Sleep -Milliseconds 500 }')
    $markBefore = J (Hc $oldHc 'get', '--json', 's8mark')
    $corePid = (J (Hc $oldHc 'server', 'status', '--json')).pid

    New-Item -ItemType Directory -Force "$legacyHome\layouts", "$legacyHome\mods\s8-note", "$legacyHome\data" | Out-Null
    Set-Content "$legacyHome\settings.json" '{"theme":"graphite","font_size":15,"s8_marker":"win"}' -NoNewline
    Set-Content "$legacyHome\keys.json" '[{"key":"ctrl-shift-s","command":"s8.note"}]' -NoNewline
    Set-Content "$legacyHome\layouts\s8.json" '{"name":"S8 layout","panes":[{"split":"h","size":0.5}]}' -NoNewline
    Set-Content "$legacyHome\mods\s8-note\main.js" 'export default function main(herdr) {}' -NoNewline
    Set-Content "$legacyHome\data\rea-programs.json" '{"v":1,"programs":[]}' -NoNewline

    $win = J (Hub 'window')
    $pair = J (Conn $oldConn 'pair', '--hub', $hub, '--code', $win.code, '--name', 'S8 Windows desk', '--allow-insecure-loopback')
    $ap = J (Hub 'approve', $pair.request_id)
    $machine = $ap.machine_id; $device = $ap.device_id
    $wc = J (Hub 'wait-conn', $machine, '0.8.0', '30000')
    Hub 'review', $machine | Out-Null
    Rec 6 '0.8.0 connector paired with Credential Manager and online (Hub link 0.8.0)' ($pair.key_store -eq 'credman' -and $wc.ok) "pair key_store $($pair.key_store); hub $($wc | ConvertTo-Json -Compress)"
    if (-not $wc.ok) { throw 'the 0.8.0 connector is not online: the upgrade cannot be checked' }
    $ae = J (Conn $oldConn 'autostart', 'enable')
    $run0 = RunValue $legacyRun
    Rec 6 '0.8.0 autostart: Run value with the 0.8.0 connector path' ([bool]$run0 -and $run0.Contains($oldConn)) "$run0"
    # The tag the 0.8.0 connector stored the credentials under (its path tag of the 0.8.0 folder:
    # SHA-256 of the canonical \\?\ path, computed by the connector itself).
    $credsBefore = @(Creds); $filesBefore = FilesSum $legacyHome
    $tagOld = if ($credsBefore.Count) { ($credsBefore[0] -split '\|')[0].Split('/')[2] } else { '' }
    Rec 6 "Credential Manager targets of the device ($legacyConn/<hub_id>/<tag>/<slot>, tag $tagOld)" ($credsBefore.Count -ge 1 -and $tagOld -match '^[0-9a-f]{16}$') (CredsView $credsBefore)
    $devsBefore = DevKeys (Hub 'devices')

    # The 0.8.0 window, if the runner's session can show one (gate 12 wants it running).
    $winProc = Start-Process "$oldDir\$legacyApp.exe" -PassThru
    Start-Sleep -Seconds 8
    $winAlive = -not $winProc.HasExited
    Rec 12 '0.8.0 window running before the upgrade' $(if ($winAlive) { 'PASS' } else { 'KNOWN' }) $(if ($winAlive) { "pid $($winProc.Id)" } else { "the window exited on the runner (exit $($winProc.ExitCode)); the upgrade is checked with the daemon only" })
    $daemon0 = Get-Process $legacyConn -ErrorAction SilentlyContinue
    Rec 12 '0.8.0 connector daemon running before the upgrade' ([bool]$daemon0) "$($daemon0.Id)"

    # ---- the 0.9.0 MSI over it (gates 6, 12) ---------------------------------------------------------
    # A snapshot 60 s into the install: if it waits, what still runs from the 0.8.0 folder.
    $snap = Start-Job -ArgumentList $oldDir, (Join-Path $env:LOCALAPPDATA 'OpTermix') -ScriptBlock {
        param($old, $opt)
        Start-Sleep -Seconds 60
        Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath.StartsWith($old, 'OrdinalIgnoreCase') -or $_.ExecutablePath.StartsWith($opt, 'OrdinalIgnoreCase')) } |
            ForEach-Object { "process $($_.ProcessId) $($_.Name) $($_.ExecutablePath) parent $($_.ParentProcessId)" }
        Get-Process | Where-Object { $_.MainWindowTitle } | ForEach-Object { "window $($_.Id) $($_.ProcessName): $($_.MainWindowTitle)" }
        foreach ($d in $old, $opt) { "files in ${d}:"; Get-ChildItem $d -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { "  $($_.FullName)" } }
        "legacy-core.log:"; Get-Content (Join-Path $opt 'legacy-core.log') -ErrorAction SilentlyContinue
    }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $rc = Msi '/i' $NewMsi '/qb' "$Work\logs\msi-0.9.0.log"
    if ($sw.Elapsed.TotalSeconds -gt 60) { Receive-Job $snap -Wait | ForEach-Object { Write-Output "  snap| $_" } } else { Stop-Job $snap }
    Remove-Job $snap -Force -ErrorAction SilentlyContinue
    Get-Content (Join-Path $env:LOCALAPPDATA 'OpTermix\legacy-core.log') -ErrorAction SilentlyContinue | ForEach-Object { Write-Output "  park| $_" }
    $sw.Stop()
    if ($rc -notin 0, 3010) { MsiDiag "$Work\logs\msi-0.9.0.log" $rc }
    Rec 12 'the 0.9.0 MSI completes without a prompt (/qb): exit 0 or 3010' ($rc -in 0, 3010 -and $sw.Elapsed.TotalSeconds -lt 600) "exit $rc in $([int]$sw.Elapsed.TotalSeconds) s"
    # 3010: Windows Installer noted files in use (the running 0.8.0 core's, by design M4) for the
    # next restart; with REBOOT=ReallySuppress it never asks. Recorded, not hidden.
    Rec 12 'no reboot request (exit 0; 3010 = files of the running core left for the next restart)' $(if ($rc -eq 0) { 'PASS' } elseif ($rc -eq 3010) { 'KNOWN' } else { 'FAIL' }) "exit $rc"
    $arp = @(Arp)
    Rec 6 'one ARP entry: OpTermix' ($arp.Count -eq 1 -and $arp[0].name -eq 'OpTermix') ($arp | ConvertTo-Json -Compress)
    # Gate 3: the Start menu shows OpTermix with its icon; the 0.8.0 shortcut is gone.
    $menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'OpTermix.lnk'
    $oldLnk = Join-Path ([Environment]::GetFolderPath('Programs')) "$legacyProduct.lnk"
    $lnk = if (Test-Path $menu) { (New-Object -ComObject WScript.Shell).CreateShortcut($menu) } else { $null }
    $iconFile = if ($lnk) { ($lnk.IconLocation -split ',')[0] } else { '' }
    $iconSame = $iconFile -and (Test-Path $iconFile) -and ((Get-FileHash $iconFile).Hash -eq (Get-FileHash "$repo\assets\icons\optermix.ico").Hash)
    Rec 3 'Start menu: OpTermix.lnk opens the new optermix.exe with the OpTermix icon (the brand ICO); the 0.8.0 shortcut is gone' ([bool]$lnk -and $lnk.TargetPath -eq "$newDir\optermix.exe" -and $iconSame -and -not (Test-Path $oldLnk)) "target $($lnk.TargetPath); icon $iconFile; same icon $iconSame"
    $leftOld = if (Test-Path $oldDir) { (Get-ChildItem $oldDir -Recurse -File | ForEach-Object { $_.FullName.Substring($oldDir.Length) }) -join ' ' } else { '' }
    Rec 6 'the 0.8.0 folder is removed (core files of a running core may stay until the next restart, design M4)' (-not (Test-Path $oldDir) -or -not ($leftOld -split ' ' | Where-Object { $_ -and $_ -notmatch '^\\core\\' })) "left: $leftOld"
    Rec 6 "HKCU\Software\$legacyProduct removed, HKCU\Software\OpTermix written" (-not (Test-Path "HKCU:\Software\$legacyProduct") -and (Test-Path 'HKCU:\Software\OpTermix')) ''
    Rec 12 'both 0.8.0 programs stopped (window and daemon)' (-not (Get-Process $legacyApp, $legacyConn -ErrorAction SilentlyContinue)) ''
    Rec 12 'the 0.8.0 core keeps running (never closed)' ([bool](Get-Process -Id $corePid -ErrorAction SilentlyContinue)) "pid $corePid"
    # The MSI moves the running core's files aside before it removes 0.8.0 (no files-in-use box).
    $park = Join-Path $env:LOCALAPPDATA 'OpTermix\legacy-core'
    # (Windows keeps reporting the image path the process started from, so the files are checked.)
    $parked = (Get-ChildItem $park -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName.Substring($park.Length) }) -join ' '
    Rec 12 'the running 0.8.0 core files (with its console host) were moved aside to %LOCALAPPDATA%\OpTermix\legacy-core' ((Test-Path "$park\hc.exe") -and (Test-Path "$park\conpty\x64\OpenConsole.exe") -and -not (Test-Path "$oldDir\core\hc.exe")) "parked: $parked"
    Rec 6 'before the app opens, the Run value is still the 0.8.0 one (the documented one-time gap)' $(if (RunValue $legacyRun) { 'KNOWN' } else { 'PASS' }) "$(RunValue $legacyRun)"

    # ---- the app opens (gate 6) ---------------------------------------------------------------------
    $newConn = "$newDir\optermix-connector.exe"; $newHc = "$newDir\core\hc.exe"
    $app = Start-Process "$newDir\optermix.exe" -PassThru
    foreach ($i in 1..60) { if (Test-Path "$newHome\migrated-from.json") { break }; Start-Sleep -Milliseconds 500 }
    if (-not (Test-Path "$newHome\migrated-from.json")) {
        # The window could not start on the runner: its connector start, which runs the same move.
        Conn $newConn 'ensure-running' | Out-Null
        Rec 6 'the 0.9.0 window started and moved the folder' 'KNOWN' 'the window did not move the folder on the runner; optermix-connector ensure-running (what the window runs) did'
    }
    $mf = Get-Content "$newHome\migrated-from.json" -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json -ErrorAction SilentlyContinue
    Rec 6 'home moved: ~/.config/optermix, the 0.8.0 folder gone, migrated-from.json, pinned tag = the 0.8.0 path tag' ((Test-Path $newHome) -and -not (Test-Path $legacyHome) -and $mf.pinned_home_tag -eq $tagOld) ($mf | ConvertTo-Json -Compress)
    Rec 6 'the person''s files byte-identical' ((FilesSum $newHome) -eq $filesBefore) ''
    $wc = J (Hub 'wait-conn', $machine, $Version, '30000')
    Rec 6 "the 0.9.0 connector authenticates as the same device (Hub link $Version, same machine)" ($wc.ok) ($wc | ConvertTo-Json -Compress)
    $credsAfter = @(Creds)
    Rec 6 'Credential Manager targets unchanged (target names, last written, secret)' (($credsAfter -join "`n") -eq ($credsBefore -join "`n")) (CredsView $credsAfter)
    # Same ids, names and key fingerprints (online and last-seen change, as on Linux).
    $devsAfter = DevKeys (Hub 'devices')
    Rec 6 'the Hub device list is unchanged (same ids, names, key fingerprints; no re-pairing)' ([bool]$devsBefore -and $devsAfter -eq $devsBefore) "before: $devsBefore; after: $devsAfter"
    $runNew = RunValue 'OpTermixConnector'
    Rec 6 'Run value OpTermixConnector with the new path, the same session and the new folder; the 0.8.0 Run value gone' ([bool]$runNew -and $runNew.Contains($newConn) -and $runNew.Contains($newHome) -and $runNew.Contains($Session) -and -not (RunValue $legacyRun)) "$runNew"
    Rec 12 'the daemon runs again as optermix-connector' ([bool](Get-Process 'optermix-connector' -ErrorAction SilentlyContinue)) ''
    $markAfter = J (Hc $newHc 'get', '--json', 's8mark')
    Rec 12 '0.9.0 reaches the 0.8.0 core''s terminal: same pid and created_ms' ($markAfter.pid -eq $markBefore.pid -and $markAfter.created_ms -eq $markBefore.created_ms -and $markAfter.state -eq 'live') ($markAfter | ConvertTo-Json -Compress)
    $core = (J (Hc $newHc 'server', 'status', '--json')).core.id
    $att = J (Hub 'attach', $core, $mark.address, 'S8MARK-[0-9]+')
    Rec 11 'attach through the Hub to that terminal (0.9.0 connector)' ($att.ok -and $att.pid -eq $markBefore.pid) ($att | ConvertTo-Json -Compress)
    if ($app -and -not $app.HasExited) { Stop-Process -Id $app.Id -ErrorAction SilentlyContinue }

    # ---- rollback (gate 9, MIGRATION-GUIDE Windows steps) ------------------------------------------------
    Conn $newConn 'autostart', 'disable' | Out-Null
    Conn $newConn 'stop' | Out-Null
    Hc $newHc 'server', 'stop' | Out-Null
    $code = ($arp | Where-Object { $_.name -eq 'OpTermix' }).code
    $rcx = Msi '/x' $code '/qn' "$Work\logs\msi-uninstall.log"
    Move-Item $newHome $legacyHome
    Remove-Item "$legacyHome\connector\home_tag.pinned"
    $rc = Msi '/i' $OldMsi '/qn' "$Work\logs\msi-0.8.0-again.log"
    Rec 9 'rollback steps: autostart disable, stop, core stop, uninstall OpTermix, folder back, pinned tag removed, 0.8.0 MSI' ($rcx -eq 0 -and $rc -eq 0 -and (Test-Path "$legacyHome\connector\device.json") -and -not (Test-Path "$legacyHome\connector\home_tag.pinned")) "uninstall $rcx, install $rc"
    Conn $oldConn 'ensure-running' | Out-Null
    $wc = J (Hub 'wait-conn', $machine, '0.8.0', '30000')
    Rec 9 'the 0.8.0 connector authenticates with the same credentials (Hub link 0.8.0)' ($wc.ok -and ((@(Creds)) -join "`n") -eq ($credsBefore -join "`n")) ($wc | ConvertTo-Json -Compress)
}
catch {
    Rec 'run' "the run stopped: $($_.Exception.Message)" $false "$($_.ScriptStackTrace)"
}
finally {
    foreach ($exe in "$oldDir\$legacyConn.exe", "$newDir\optermix-connector.exe") { if (Test-Path $exe) { & $exe --session $Session stop 2>$null | Out-Null } }
    foreach ($exe in "$oldDir\core\hc.exe", "$newDir\core\hc.exe") { if (Test-Path $exe) { $env:HC_SESSION = $Session; & $exe server stop 2>$null | Out-Null } }
    if ($hubProc -and -not $hubProc.HasExited) { Stop-Process -Id $hubProc.Id -Force -ErrorAction SilentlyContinue }
    $pass = @($checks | Where-Object { $_.result -eq 'PASS' }).Count; $fail = @($checks | Where-Object { $_.result -eq 'FAIL' }).Count
    $doc = [ordered]@{
        slice = 'M09 S8'; what = 'Windows upgrade 0.8.0 -> 0.9.0 (scripts/m09/upgrade.ps1)'; label = 'newly executed'
        environment = "GitHub-hosted Windows runner, run $env:GITHUB_RUN_ID, commit $env:GITHUB_SHA"
        inputs = [ordered]@{ old_msi = [ordered]@{ file = (Split-Path $OldMsi -Leaf); sha256 = (Sha $OldMsi) }; new_msi = [ordered]@{ file = (Split-Path $NewMsi -Leaf); sha256 = (Sha $NewMsi) }; session = $Session }
        passed = $pass; failed = $fail; checks = $checks
    }
    New-Item -ItemType Directory -Force (Split-Path -Parent $Out) | Out-Null
    $doc | ConvertTo-Json -Depth 6 | Set-Content $Out -Encoding utf8
    Write-Output "S8 Windows upgrade: $pass passed, $fail failed -> $Out"
}
if ($fail -gt 0) { exit 1 }
