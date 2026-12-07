# Parity over every .docx in corpus/ (private, git-ignored).
#
#   powershell -ExecutionPolicy Bypass -File tools/check_corpus.ps1 [-Corpus corpus]
#
# Prints one line per document and a final tally. Dumps live in .parity/ so a
# failing run can be inspected afterwards. Exit code 1 if any document differs
# beyond the documented table-citation deviation.

param(
    [string]$Corpus = "corpus",
    [switch]$KeepDumps
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$Corpus = Join-Path $root $Corpus
if (-not (Test-Path $Corpus)) {
    Write-Host "no corpus at $Corpus" -ForegroundColor Yellow
    exit 0
}

$docs = Get-ChildItem $Corpus -Filter *.docx -File -Recurse
if (-not $docs) {
    Write-Host "no .docx files in $Corpus" -ForegroundColor Yellow
    exit 0
}

$out = Join-Path $root ".parity"
New-Item -ItemType Directory -Force $out | Out-Null

cargo build -q -p qcaa-parity
$exe = Join-Path $root "target/debug/qcaa-parity.exe"

$results = @()
foreach ($doc in $docs) {
    $name = $doc.BaseName
    $rs = Join-Path $out "$name.rs.json"
    $py = Join-Path $out "$name.py.json"

    & $exe $doc.FullName --out $rs 2>$null
    python tools/dump_python.py $doc.FullName --out $py 2>$null

    $log = python tools/diff_parity.py $py $rs --allow-known 2>&1
    $ok = $LASTEXITCODE -eq 0
    $detail = ($log | Where-Object { $_ -match 'total delta' }) -join ' '
    $results += [pscustomobject]@{ Document = $name; Ok = $ok; Detail = $detail }
    $line = if ($ok) { "PASS  $name  $detail" } else { "FAIL  $name" }
    Write-Host $line
    if (-not $ok) { $log | Where-Object { $_ -notmatch 'PARITY OK' } | ForEach-Object { Write-Host "      $_" } }
}

$failed = @($results | Where-Object { -not $_.Ok })
Write-Host ""
Write-Host ("{0} document(s): {1} pass, {2} fail" -f $results.Count, ($results.Count - $failed.Count), $failed.Count)
if (-not $KeepDumps -and $failed.Count -eq 0) { Remove-Item $out -Recurse -Force }
exit $(if ($failed.Count -eq 0) { 0 } else { 1 })
