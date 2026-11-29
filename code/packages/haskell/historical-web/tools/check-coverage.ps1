$ErrorActionPreference = 'Stop'

$tix = Get-ChildItem -Path 'dist-newstyle/build' -Recurse -File -Filter 'spec.tix' |
    Where-Object { $_.FullName -match '[\\/]historical-web-0\.1\.0[\\/]t[\\/]spec[\\/]hpc[\\/]vanilla[\\/]tix[\\/]spec[\\/]spec\.tix$' } |
    Select-Object -First 1
if ($null -eq $tix) {
    throw 'coverage gate: historical-web spec TIX file was not produced'
}

$componentRoot = $tix.FullName -replace '[\\/]t[\\/]spec[\\/]hpc[\\/]vanilla[\\/]tix[\\/]spec[\\/]spec\.tix$', ''
$hpcDir = Join-Path $componentRoot 'hpc\vanilla\mix\historical-web-0.1.0'
$mixFile = Join-Path $hpcDir 'historical-web-0.1.0-inplace\HistoricalWeb.mix'
if (-not (Test-Path -LiteralPath $mixFile)) {
    throw "coverage gate: HistoricalWeb MIX file not found under $hpcDir"
}

# Use the simple module selector: slash-qualified HPC --include selectors can
# silently report a vacuous 0/0 result.
$report = & hpc report "--hpcdir=$hpcDir" '--include=HistoricalWeb' $tix.FullName
if ($LASTEXITCODE -ne 0) {
    throw 'coverage gate: hpc report failed'
}
$line = $report | Where-Object { $_ -match 'expressions used' } | Select-Object -First 1
if ($line -notmatch '\(([0-9]+)/([0-9]+)\)') {
    throw 'coverage gate: HPC did not report production expressions'
}
$used = [int64]$Matches[1]
$total = [int64]$Matches[2]
if ($total -eq 0 -or $used * 100 -lt $total * 95) {
    throw "coverage gate: expected at least 95% HistoricalWeb expression coverage; $line"
}
Write-Output "coverage gate: $line"
