# One command that proves nothing drifted. Run before every commit.
# Usage: powershell -ExecutionPolicy Bypass -File tools/verify.ps1

param(
    [switch]$SkipParity
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$failed = @()

Write-Host "== fmt =="
cargo fmt --all --check
if ($LASTEXITCODE -ne 0) { $failed += "fmt" }

Write-Host "`n== clippy =="
cargo clippy --workspace --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { $failed += "clippy" }

Write-Host "`n== tests =="
cargo test --workspace
if ($LASTEXITCODE -ne 0) { $failed += "tests" }

if (-not $SkipParity) {
    Write-Host "`n== parity =="
    powershell -ExecutionPolicy Bypass -File tools/check_parity.ps1
    if ($LASTEXITCODE -ne 0) { $failed += "parity" }
}

if ($failed.Count -gt 0) {
    Write-Host "`nFAILED: $($failed -join ', ')" -ForegroundColor Red
    exit 1
}
Write-Host "`nAll gates green." -ForegroundColor Green
