# Times each bench/*.fox with the `profiling` build: best and median of -Runs runs, in ms.
# -Save records the medians as the baseline (target/bench-baseline.csv) that later runs compare to.
param([string]$Filter = "", [int]$Runs = 5, [switch]$Save)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root ("target/profiling/fox" + $(if ($env:OS -eq "Windows_NT") { ".exe" } else { "" }))
$baseFile = Join-Path $root "target/bench-baseline.csv"
$base = @{}
if (Test-Path $baseFile) {
    Import-Csv $baseFile | ForEach-Object { $base[$_.name] = [double]$_.median }
}

$rows = foreach ($f in Get-ChildItem (Join-Path $PSScriptRoot "*.fox") | Where-Object { $_.BaseName -like "*$Filter*" }) {
    $times = foreach ($i in 1..$Runs) {
        $sw = [Diagnostics.Stopwatch]::StartNew()
        & $exe $f.FullName > $null
        $sw.Stop()
        if ($LASTEXITCODE -ne 0) { throw "$($f.Name) failed (exit $LASTEXITCODE)" }
        $sw.Elapsed.TotalMilliseconds
    }
    $sorted = $times | Sort-Object
    $median = [math]::Round($sorted[[int][math]::Floor($Runs / 2)])
    $delta = ""
    if ($base.ContainsKey($f.BaseName)) {
        $delta = "{0:+0;-0}%" -f (($median / $base[$f.BaseName] - 1) * 100)
    }
    [pscustomobject]@{ name = $f.BaseName; best = [math]::Round($sorted[0]); median = $median; vs_base = $delta }
}
$rows | Format-Table -AutoSize
if ($Save) {
    $rows | Select-Object name, median | Export-Csv $baseFile -NoTypeInformation
    "baseline saved to $baseFile"
}
