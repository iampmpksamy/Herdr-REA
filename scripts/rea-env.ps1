# Herdr REA: build environment for Windows.
# Dot-source this file (`. .\scripts\rea-env.ps1`) before cargo commands.
# It only sets variables for the current PowerShell process; nothing is
# installed system-wide. Tools live in app\.tools (git-ignored).
$ReaRoot = Split-Path -Parent $PSScriptRoot
$ReaTools = Join-Path $ReaRoot '.tools'
$env:ZIG = Join-Path $ReaTools 'zig-x86_64-windows-0.16.0\zig.exe'
$env:LIBCLANG_PATH = Join-Path $ReaTools 'libclang\libclang-18.1.1.data\platlib\clang\native'
$env:RUSTUP_TOOLCHAIN = '1.95.0'
if (-not (Test-Path $env:ZIG)) { Write-Warning "Zig 0.16.0 not found at $env:ZIG (see docs/RELEASE.md: Build prerequisites)" }
if (-not (Test-Path (Join-Path $env:LIBCLANG_PATH 'libclang.dll'))) { Write-Warning "libclang.dll not found in $env:LIBCLANG_PATH" }
