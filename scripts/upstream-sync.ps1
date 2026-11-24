# HERDR REA (M05): bring upstream herdr-app changes in on top of Herdr REA's own.
#
#   pwsh scripts/upstream-sync.ps1            # report: upstream commits since our base, files, REA overlap
#   pwsh scripts/upstream-sync.ps1 -Apply     # apply them (three-way), check REA markers, record the new base
#   pwsh scripts/upstream-sync.ps1 -Target v0.1.18 -Apply   # a tag or commit instead of master
#
# Our history doesn't contain upstream's commits (the source was imported as files), so changes come in
# as one three-way patch from our recorded base to the target. The base is the herdr-app commit in
# NOTICE-REA.md. Nothing is committed or pushed; the `upstream` remote is fetch-only.
# Procedure and checks after applying: docs/UPSTREAM-SYNC.md.
param([string]$Target = 'master', [switch]$Apply)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

$notice = Get-Content NOTICE-REA.md -Raw
$m = [regex]::Match($notice, 'herdr-app @ `([0-9a-f]{40})`')
if (-not $m.Success) { throw 'no herdr-app base commit in NOTICE-REA.md' }
$base = $m.Groups[1].Value

if (-not (git remote | Select-String -Quiet '^upstream$')) { git remote add upstream https://github.com/herdrdev/herdr-app.git }
git remote set-url --push upstream DISABLED
git fetch upstream $Target --no-tags --quiet
$ref = if ($Target -match '^[0-9a-f]{7,40}$') { $Target } else { 'FETCH_HEAD' }
$target = git rev-parse $ref
git cat-file -e "$base^{commit}" 2>$null
if ($LASTEXITCODE -ne 0) { git fetch upstream $base --no-tags --quiet }

Write-Host "base   $base"
Write-Host "target $target ($Target)"
if ($base -eq $target) { Write-Host 'Up to date.'; return }
Write-Host "`nUpstream commits:"
git log --oneline "$base..$target"
$files = @(git diff --name-only $base $target)
$rea = @($files | Where-Object { (Test-Path $_) -and (Select-String -Path $_ -Pattern 'HERDR REA|Herdr REA' -Quiet) })
Write-Host "`n$($files.Count) files change upstream; $($rea.Count) also carry Herdr REA changes:"
$rea | ForEach-Object { Write-Host "  * $_" }
if (-not $Apply) { Write-Host "`nReport only. Re-run with -Apply to bring them in."; return }

if (git status --porcelain) { throw 'commit or stash your changes first: -Apply needs a clean working tree' }
$before = @{}
foreach ($f in $rea) { $before[$f] = (Select-String -Path $f -Pattern 'HERDR REA|Herdr REA' -AllMatches).Matches.Count }
git diff --binary $base $target | git apply --3way --index
$conflicts = @(git diff --name-only --diff-filter=U)
if ($LASTEXITCODE -ne 0 -or $conflicts) {
  Write-Host "`nConflicts (resolve, keeping every HERDR REA change, then `git add`):" -ForegroundColor Yellow
  $conflicts | ForEach-Object { Write-Host "  ! $_" }
}
$lost = foreach ($f in $rea) {
  $after = (Select-String -Path $f -Pattern 'HERDR REA|Herdr REA' -AllMatches).Matches.Count
  if ($after -lt $before[$f]) { "$f ($($before[$f]) -> $after)" }
}
if ($lost) { Write-Host "`nHERDR REA markers went missing: $($lost -join ', ')" -ForegroundColor Red }
foreach ($f in 'NOTICE-REA.md', 'docs\ARCHITECTURE.md', 'packaging\windows\build-msi.ps1') {
  (Get-Content $f -Raw).Replace($base, $target) | Set-Content $f -NoNewline
  git add $f
}
Write-Host "`nApplied and staged; new base $target recorded. Next (docs/UPSTREAM-SYNC.md): build, full tests, herdr-app check on every shipped mod, then commit."
