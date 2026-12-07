# Run the per-span parity check against the Python reference.
# Usage: powershell -ExecutionPolicy Bypass -File tools/check_parity.ps1 [file.docx]
#
# Two axes are compared:
#   1. fresh document + the tool's own suggestions
#   2. document + a restored decisions file (when a sidecar exists)
# The second is the path a teacher takes when reopening yesterday's review.

param(
    [string]$Docx = "fixtures/qcqa_stress_test.docx"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# QCAA_PY is optional: tools/dump_python.py defaults to reference/.
cargo build -q -p qcaa-parity

Write-Host "`n=== suggestions ==="
.\target\debug\qcaa-parity.exe $Docx --out fixtures/rs.json
python tools/dump_python.py $Docx --out fixtures/py.json
python tools/parity_summary.py fixtures/py.json fixtures/rs.json
python tools/diff_parity.py fixtures/py.json fixtures/rs.json --allow-known

$stem = [System.IO.Path]::GetFileNameWithoutExtension($Docx)
$state = Join-Path (Split-Path $Docx) "${stem}_qcaa_decisions.json"
if (Test-Path $state) {
    Write-Host "`n=== restored decisions ($state) ==="
    .\target\debug\qcaa-parity.exe $Docx --load $state --out fixtures/rs_load.json
    python tools/dump_python.py $Docx --load $state --out fixtures/py_load.json
    python tools/diff_parity.py fixtures/py_load.json fixtures/rs_load.json --allow-known
} else {
    Write-Host "`n(no saved decisions beside $Docx; restore axis skipped)"
}
