$ErrorActionPreference = 'Stop'

$specBin = & cabal list-bin 'historical-web:test:spec'
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($specBin) -or -not (Test-Path -LiteralPath $specBin -PathType Leaf)) {
    throw 'coverage gate: active historical-web spec executable was not resolved'
}

$exeDir = Split-Path $specBin -Parent
$buildDir = Split-Path $exeDir -Parent
$componentRoot = Split-Path $buildDir -Parent
$packageRoot = Split-Path (Split-Path $componentRoot -Parent) -Parent
$packageComponent = Split-Path $packageRoot -Leaf
$tixPath = Join-Path $componentRoot 'hpc\vanilla\tix\spec\spec.tix'
$hpcDir = Join-Path $packageRoot "hpc\vanilla\mix\$packageComponent"
$mixFile = Join-Path $hpcDir "$packageComponent-inplace\HistoricalWeb.mix"
if (-not (Test-Path -LiteralPath $tixPath -PathType Leaf)) {
    throw "coverage gate: active historical-web spec TIX file was not produced at $tixPath"
}
if (-not (Test-Path -LiteralPath $mixFile)) {
    throw "coverage gate: HistoricalWeb MIX file not found under $hpcDir"
}

# Use the simple module selector: slash-qualified HPC --include selectors can
# silently report a vacuous 0/0 result.
$report = & hpc report "--hpcdir=$hpcDir" '--include=HistoricalWeb' $tixPath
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
