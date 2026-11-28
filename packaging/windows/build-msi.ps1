# Herdr REA: stage the release and build the Windows installer (MSI).
#
# Run from app/ after `cargo build --locked --release` and
# `cargo build --locked --release --manifest-path connector/Cargo.toml`:
#   pwsh -NoProfile -File packaging/windows/build-msi.ps1
#
# Inputs:  target/release/herdr-app.exe, connector/target/release/herdr-rea-connector.exe (M08),
#          the verified herdr-core release in .tools/vendor-core/<version>/ (see docs/RELEASE.md),
#          licenses.
# Outputs: dist/stage/ (what gets installed), dist/HerdrREA-<version>-x64.msi,
#          dist/HerdrREA-<version>-x64.zip (portable), dist/SHA256SUMS.txt and dist/build-manifest.json.
# The MSI is unsigned (no code-signing certificate is available).
$ErrorActionPreference = 'Stop'
$app = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Set-Location $app

$coreVersion = '0.1.22'
$coreZipSha = '37cae9d6c522e205efcdb55a42d354285f41b8cbb4c6e60fb505b73b151966c9'
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$exe = Join-Path $app 'target\release\herdr-app.exe'
# M08: the desktop connector ships beside herdr-rea.exe (src/rea.rs finds it there; it finds core\hc.exe).
$connector = Join-Path $app 'connector\target\release\herdr-rea-connector.exe'
$connectorVersion = (Select-String -Path connector\Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$coreDir = Join-Path $app ".tools\vendor-core\$coreVersion"
if (-not (Test-Path $exe)) { throw "build the app first: $exe is missing" }
if (-not (Test-Path $connector)) { throw "build the connector first: $connector is missing" }
$probe = & $connector version --json | Select-Object -Last 1 | ConvertFrom-Json
if (-not $probe.ok -or $probe.connector_version -ne $connectorVersion) { throw "herdr-rea-connector version $($probe.connector_version) does not match connector\Cargo.toml $connectorVersion" }
if (-not (Test-Path "$coreDir\herdr-core.exe")) { throw "herdr-core $coreVersion is missing in $coreDir (docs/RELEASE.md)" }
$zipHash = (Get-FileHash "$coreDir\hc.zip" -Algorithm SHA256).Hash.ToLower()
if ($zipHash -ne $coreZipSha) { throw "herdr-core download checksum mismatch: $zipHash" }

$dist = Join-Path $app 'dist'
$stage = Join-Path $dist 'stage'
if (Test-Path $stage) {
    # Only ever clears our own staging folder inside app\dist.
    if (-not ((Resolve-Path $stage).Path.StartsWith((Join-Path $app 'dist')))) { throw 'refusing to clear an unexpected folder' }
    Get-ChildItem -LiteralPath $stage -Force | Remove-Item -Recurse -Force
}
New-Item -ItemType Directory -Force $stage, "$stage\core", "$stage\licenses" | Out-Null

Copy-Item $exe "$stage\herdr-rea.exe"
Copy-Item $connector "$stage\herdr-rea-connector.exe"
Copy-Item "$coreDir\herdr-core.exe" "$stage\core\herdr-core.exe"
Copy-Item "$coreDir\herdr-core.exe" "$stage\core\hc.exe"
Copy-Item -Recurse "$coreDir\conpty" "$stage\core\conpty"
Copy-Item "$coreDir\LICENSE" "$stage\core\LICENSE"
Copy-Item -Recurse "$coreDir\THIRD-PARTY-NOTICES" "$stage\core\THIRD-PARTY-NOTICES"
Copy-Item LICENSE "$stage\LICENSE"
Copy-Item THIRD-PARTY-NOTICES "$stage\THIRD-PARTY-NOTICES"
Copy-Item NOTICE-REA.md "$stage\NOTICE-REA.md"
Copy-Item -Recurse licenses\* "$stage\licenses\"
@"
Herdr REA $version (Windows x64)

Terminals and coding agents in spaces, tabs and split panes. Built from the
Apache-2.0 herdr-app source with herdr-core $coreVersion. Not an official Herdr
release. See NOTICE-REA.md, LICENSE and THIRD-PARTY-NOTICES.

Start: Start menu > Herdr REA (or herdr-rea.exe).
Settings: %USERPROFILE%\.config\herdr-rea
Core session: HC_SESSION=herdr-rea (separate from an official Herdr install).
Remote access (optional): herdr-rea-connector.exe links this computer to a Herdr REA Hub
only after you pair it in Settings > Ecosystem. The installer adds no service and no
autostart; "Keep remote access after sign-in" writes a per-user Run entry
(HerdrREAConnector). Before uninstalling, turn that off in Settings > Ecosystem (or run
herdr-rea-connector.exe autostart disable) and stop the connector
(herdr-rea-connector.exe stop; terminals keep running).
Uninstall: Settings > Apps > Installed apps > Herdr REA > Uninstall.
"@ | Set-Content "$stage\README.txt" -Encoding utf8

$msi = Join-Path $dist "HerdrREA-$version-x64.msi"
dotnet tool run wix build packaging\windows\HerdrREA.wxs -arch x64 -d "Version=$version" `
    -bindpath "stage=$stage" -bindpath "assets=$(Join-Path $app 'assets\icons')" -o $msi
if ($LASTEXITCODE) { throw "wix build failed ($LASTEXITCODE)" }

# Portable zip of the same files (no installer; unzip and run herdr-rea.exe).
$zip = Join-Path $dist "HerdrREA-$version-x64.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -CompressionLevel Optimal
$files = @($msi, $zip) + (Get-ChildItem -Recurse -File $stage | ForEach-Object FullName)
$sums = foreach ($f in $files) { '{0}  {1}' -f (Get-FileHash $f -Algorithm SHA256).Hash.ToLower(), $f.Substring($dist.Length + 1).Replace('\', '/') }
$sums | Set-Content (Join-Path $dist 'SHA256SUMS.txt') -Encoding utf8

$manifest = [ordered]@{
    product = 'Herdr REA'; version = $version; target = 'x86_64-pc-windows-msvc'
    built_utc = (Get-Date).ToUniversalTime().ToString('o')
    rustc = (& rustc +1.95.0 --version); zig = (& $env:ZIG version 2>$null)
    upstream = [ordered]@{
        'herdr-app' = '2d1464e02ddad5484eaaf9a5b59b594e3930aeba'
        'ghostty (submodule)' = '291fd050b9e9c293c8adb6a140742649b7e42d3a'
        'herdr-core (source reference)' = '300a455b8cfa91f8f068b49bb9d78b94d3bd4f0e'
        'herdr (TUI reference)' = 'e8d7d9705a7a2c89cef4dd42079379f05685af87'
    }
    bundled_core = [ordered]@{ version = $coreVersion; url = "https://releases.herdr.dev/core/$coreVersion/herdr-core-windows-x86_64.zip"; sha256 = $coreZipSha }
    connector = [ordered]@{
        file = 'herdr-rea-connector.exe'; version = $connectorVersion; protocol = $probe.protocol
        sha256 = (Get-FileHash "$stage\herdr-rea-connector.exe" -Algorithm SHA256).Hash.ToLower()
        cargo_lock_sha256 = (Get-FileHash connector\Cargo.lock -Algorithm SHA256).Hash.ToLower()
        same_version_as_app = ($connectorVersion -eq $version)
    }
    signed = $false
    msi = [ordered]@{ file = (Split-Path -Leaf $msi); sha256 = (Get-FileHash $msi -Algorithm SHA256).Hash.ToLower(); bytes = (Get-Item $msi).Length }
    zip = [ordered]@{ file = (Split-Path -Leaf $zip); sha256 = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower(); bytes = (Get-Item $zip).Length }
}
$manifest | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $dist 'build-manifest.json') -Encoding utf8
# The release page (dist\index.html) that links the installer, checksums and screenshots. Its
# version and installer name are this build's ($version from Cargo.toml), never fixed in the page.
New-Item -ItemType Directory -Force (Join-Path $dist 'site') | Out-Null
$page = [IO.File]::ReadAllText((Join-Path $app 'packaging\release-page\index.html')).Replace('{{VERSION}}', $version)
if ($page.Contains('{{') -or -not $page.Contains("HerdrREA-$version-x64.msi")) { throw "release page: a placeholder is left or the link to HerdrREA-$version-x64.msi is missing" }
[IO.File]::WriteAllText((Join-Path $dist 'index.html'), $page)
Copy-Item assets\icons\herdr-rea.ico (Join-Path $dist 'favicon.ico')
Copy-Item assets\icons\herdr-rea.png (Join-Path $dist 'site\herdr-rea.png')
# Local evidence screenshots are not in git, so CI builds skip them.
foreach ($pair in @(@('20-parity-remote-1919.png', 'remote.png'), @('05-changes.png', 'changes.png'), @('42-installed-final-agents.png', 'agents.png'))) {
    $src = Join-Path 'docs\evidence\shots' $pair[0]
    if (Test-Path $src) { Copy-Item $src (Join-Path $dist ('site\' + $pair[1])) }
}
"built $msi"
