# HERDR REA (M05): window lifetime and core-restart tests, in an isolated window and core
# (HERDR_APP_HOME=.tools/test-home-m05, HC_SESSION=rea-m05). Uses plain `ping -t` programs: no agent,
# no quota. Usage: pwsh scripts/m05-lifetime.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root
Get-ChildItem env: | Where-Object { $_.Name -like 'CLAUDE*' -or $_.Name -eq 'HC_TERMINAL_ID' } | ForEach-Object { Remove-Item "env:$($_.Name)" }
$env:HERDR_APP_HOME = Join-Path $root '.tools\test-home-m05'
$env:HC_SESSION = 'rea-m05'
$hc = Join-Path $root '.tools\vendor-core\0.1.22\herdr-core.exe'
$app = Join-Path $root 'target\release\herdr-app.exe'
$out = Join-Path $root 'docs\evidence\m05'
New-Item -ItemType Directory -Force $out, $env:HERDR_APP_HOME | Out-Null
$results = [System.Collections.Generic.List[object]]::new()
function Note($step, $ok, $detail) { $results.Add([pscustomobject]@{ step = $step; result = $(if ($ok) { 'PASS' } else { 'FAIL' }); detail = $detail }) }

function Open-Window {
  $p = Start-Process $app -PassThru
  for ($i = 0; $i -lt 60; $i++) { Start-Sleep 1; & $app status *> $null; if ($LASTEXITCODE -eq 0) { break } }
  Start-Sleep 3
  $p
}
function Window-Process { Get-Process herdr-app -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app } }
function Programs($addrs) {
  $addrs | ForEach-Object { $g = & $hc get $_ --json | ConvertFrom-Json; [pscustomobject]@{ address = $_; state = $g.state; pid = $g.foreground.pid; front = $g.foreground.name; argv = ($g.argv -join ' ') } }
}

if (Window-Process) { throw 'a test window from this build is already open; close it first' }
$w = Open-Window
$a = (& $app do space.new --name m05-ping-1 --folder $root --argv '["ping","-t","127.0.0.1"]' | ConvertFrom-Json).terminal
$b = (& $app do space.new --name m05-ping-2 --folder $root --argv '["ping","-t","127.0.0.2"]' | ConvertFrom-Json).terminal
Start-Sleep 4
$before = Programs @($a, $b)
$before | Format-Table | Out-String | Write-Host

# 1. The window crashes.
Stop-Process -Id $w.Id -Force
Start-Sleep 2
$after = Programs @($a, $b)
Note 'window killed: programs keep running' (($after | Where-Object { $_.state -eq 'live' -and $_.front -like 'PING*' }).Count -eq 2 -and (Compare-Object $before.pid $after.pid) -eq $null) (($after | ForEach-Object { "$($_.address) $($_.front) pid $($_.pid)" }) -join '; ')
$w = Open-Window
$ls = & $app ls | ConvertFrom-Json
Note 'window reopened after a crash shows them' ((@($ls.spaces.tabs.terminals.terminal) -contains $a) -and (@($ls.spaces.tabs.terminals.terminal) -contains $b)) "spaces: $($ls.spaces.name -join ', ')"

# 2. The window is closed normally.
& $app do window.close *> $null
for ($i = 0; $i -lt 20 -and (Window-Process); $i++) { Start-Sleep 1 }
$after2 = Programs @($a, $b)
Note 'window closed: programs keep running' (-not (Window-Process) -and (Compare-Object $before.pid $after2.pid) -eq $null) (($after2 | ForEach-Object { "$($_.address) pid $($_.pid)" }) -join '; ')

# 3. The core restarts while the window is closed (what a reboot does to the programs).
$ledgerPath = Join-Path $env:HERDR_APP_HOME 'data\rea-programs.json'
function Notices { if (Test-Path $ledgerPath) { @((Get-Content $ledgerPath -Raw | ConvertFrom-Json).notices) | Where-Object { $_ } } else { @() } }
$noticesBefore = @(Notices).Count
& $hc server stop | Out-Null
$w = Open-Window
Start-Sleep 6
$after3 = Programs @($a, $b)
$shells = ($after3 | Where-Object { $_.front -notlike 'PING*' }).Count
Note 'core restart: programs replaced by shells, not re-run' ($shells -eq 2) (($after3 | ForEach-Object { "$($_.address) $($_.front)" }) -join '; ')
$shot = & $app shot (Join-Path $out 'core-restart-notice.png')
$new = @(Notices) | Select-Object -Skip $noticesBefore
$last = $new | Select-Object -Last 1
Note 'core restart: the app reports what ended' ($new.Count -eq 1 -and $last.title -eq '2 programs ended' -and $last.body -match 'nothing was run again') "$($last.title): $($last.body); screenshot $shot"

# 4. A second start says nothing new (reported once).
& $app do window.close *> $null
for ($i = 0; $i -lt 20 -and (Window-Process); $i++) { Start-Sleep 1 }
$w = Open-Window
Start-Sleep 6
Note 'reported once: nothing on the next start' (@(Notices).Count -eq $noticesBefore + 1) "notices: $(@(Notices).Count) (before the restart: $noticesBefore)"

# 5. The core restarts while the window is open (a core crash): reported live, no restart of the window.
$c = (& $app do space.new --name m05-ping-3 --folder $root --argv '["ping","-t","127.0.0.3"]' | ConvertFrom-Json).terminal
Start-Sleep 5
$n5 = @(Notices).Count
& $hc server stop | Out-Null
Start-Sleep 3
# The core comes back (as after a crash and restart); the open window reconnects by itself.
& $hc server start | Out-Null
for ($i = 0; $i -lt 60 -and @(Notices).Count -eq $n5; $i++) { Start-Sleep 1 }
$last5 = @(Notices) | Select-Object -Last 1
$front5 = (& $hc get $c --json | ConvertFrom-Json).foreground.name
Note 'core restart with the window open: reported live' (@(Notices).Count -eq $n5 + 1 -and $last5.title -match '^ping ended$' -and $front5 -notlike 'PING*') "$($last5.title): $($last5.body) (now in front: $front5)"
& $app shot (Join-Path $out 'core-restart-live-notice.png') | Out-Null

$results | ConvertTo-Json | Set-Content (Join-Path $out 'lifetime.json')
$results | Format-Table -AutoSize -Wrap | Out-String -Width 220
