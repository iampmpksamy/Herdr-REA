# HERDR REA (M04): real-agent status test. Launches each agent in an isolated window/core
# (HERDR_APP_HOME=.tools/test-home-m04, HC_SESSION=rea-m04), sends one trivial prompt, samples
# what the app shows every 500 ms and records herdr-core's events, then compares them.
# Uses a little of the person's agent quota (approved 2026-11-24). Never touches herdr-rea or
# official Herdr sessions. Usage: pwsh scripts/m04-agent-status.ps1 [-Agents claude,codex] [-Seconds 120]
param([string[]]$Agents = @('claude', 'codex', 'opencode', 'antigravity'), [int]$Seconds = 120)
$ErrorActionPreference = 'Stop'
# `pwsh -File … -Agents a,b` passes one string: split it.
$Agents = @($Agents | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$unknown = $Agents | Where-Object { $_ -notin @('claude', 'codex', 'opencode', 'antigravity') }
if ($unknown) { throw "unknown agent(s): $($unknown -join ', ')" }
$root = Split-Path $PSScriptRoot
Set-Location $root
# A clean environment: nothing inherited from a Claude Code session that runs this script.
Get-ChildItem env: | Where-Object { $_.Name -like 'CLAUDE*' -or $_.Name -like 'CLAUDECODE*' -or $_.Name -eq 'HC_TERMINAL_ID' } | ForEach-Object { Remove-Item "env:$($_.Name)" }
$env:HERDR_APP_HOME = Join-Path $root '.tools\test-home-m04'
$env:HC_SESSION = 'rea-m04'
$hc = Join-Path $root '.tools\vendor-core\0.1.22\herdr-core.exe'
$app = Join-Path $root 'target\release\herdr-app.exe'
$out = Join-Path $root 'docs\evidence\m04'
New-Item -ItemType Directory -Force $out, $env:HERDR_APP_HOME | Out-Null
$prompt = 'Reply with only the word OK. Do not use any tools.'
$run = @{ claude = @('claude'); codex = @('codex', '--no-daemon'); opencode = @('opencode'); antigravity = @('agy') }

& $app status *> $null
if ($LASTEXITCODE -ne 0) {
  Start-Process $app | Out-Null
  for ($i = 0; $i -lt 30; $i++) { Start-Sleep 1; & $app status *> $null; if ($LASTEXITCODE -eq 0) { break } }
}
$events = Start-Process $hc -ArgumentList 'events', '--json' -RedirectStandardOutput "$out\events-run.jsonl" -RedirectStandardError "$out\events-run.err" -WindowStyle Hidden -PassThru
$summary = @()
try {
  foreach ($a in $Agents) {
    $argv = ConvertTo-Json -Compress @($run[$a])
    $made = & $app do space.new --name "m04-$a" --folder $root --argv $argv --task $prompt | ConvertFrom-Json
    $t = $made.terminal
    $samples = [System.Collections.Generic.List[object]]::new()
    $last = $null
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
      $ls = & $app ls | ConvertFrom-Json
      $term = $ls.spaces.tabs.terminals | Where-Object { $_.terminal -eq $t } | Select-Object -First 1
      $core = (& $hc get $t --json | ConvertFrom-Json).status
      $row = [pscustomobject]@{ at = (Get-Date).ToString('HH:mm:ss.fff'); app = $term.status; app_name = $term.app; core = $core.state; core_msg = $core.msg }
      $key = "$($row.app)|$($row.core)|$($row.core_msg)"
      if ($key -ne $last) { $samples.Add($row); $last = $key }
      if ($row.core -eq 'done' -or ($row.core -eq 'idle' -and ($samples | Where-Object core -eq 'working'))) { break }
      Start-Sleep -Milliseconds 500
    }
    $screen = & $hc read $t --lines 30 | Out-String
    $samples | ConvertTo-Json | Set-Content "$out\status-$a.json"
    $screen | Set-Content "$out\screen-$a.txt"
    # A mismatch: the app showing a word the core never reported at that moment. "done" shown as
    # "idle" while the window shows that pane is the seen rule, not a mismatch.
    # Allowed: done/idle either way (seen vs. a finished turn not yet seen), error shown as
    # blocked, and the app showing the core's previous word for one sample (it lags by <= 500 ms).
    $bad = @()
    for ($i = 0; $i -lt $samples.Count; $i++) {
      $s = $samples[$i]
      if (-not $s.app -or -not $s.core -or $s.app -eq $s.core) { continue }
      if (@($s.app, $s.core) -contains 'done' -and @($s.app, $s.core) -contains 'idle') { continue }
      if ($s.core -eq 'error' -and $s.app -eq 'blocked') { continue }
      if ($i -gt 0 -and $samples[$i - 1].core -eq $s.app) { continue }
      $bad += $s
    }
    $summary += [pscustomobject]@{ agent = $a; terminal = $t; core_words = (($samples.core | Where-Object { $_ }) -join ' > '); app_words = (($samples.app | Where-Object { $_ }) -join ' > '); answered = [bool]($screen -match '(?m)^[^\w\r\n]*OK[.!]?\s*$'); mismatches = @($bad).Count }
  }
} finally {
  Stop-Process -Id $events.Id -ErrorAction SilentlyContinue
}
$summary | ConvertTo-Json | Set-Content "$out\summary.json"
$summary | Format-Table -AutoSize | Out-String -Width 250
