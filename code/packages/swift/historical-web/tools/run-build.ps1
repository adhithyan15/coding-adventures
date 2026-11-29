$ErrorActionPreference = "Stop"

function Invoke-Swift([string[]] $SwiftArguments) {
    & swift @SwiftArguments
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$oldCoveragePath = & swift test --show-codecov-path --enable-code-coverage
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$oldCoveragePath = $oldCoveragePath.Trim()
if (-not $oldCoveragePath) { throw "SwiftPM did not report its current coverage path" }
if (Test-Path -LiteralPath $oldCoveragePath) {
    Remove-Item -LiteralPath $oldCoveragePath -Force
    if (Test-Path -LiteralPath $oldCoveragePath) { throw "Could not remove the previous coverage export" }
}

Invoke-Swift @("test", "--package-path", "../test-bootstrap")
Invoke-Swift @("test", "--enable-code-coverage")
$coveragePathReceipt = ".build/hweb-codecov-path.txt"
$activeCoveragePath = & swift test --show-codecov-path --enable-code-coverage
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
[IO.File]::WriteAllText($coveragePathReceipt, $activeCoveragePath.Trim(), [Text.UTF8Encoding]::new($false))
Invoke-Swift @("tools/check-coverage.swift", $coveragePathReceipt)
Invoke-Swift @("tools/check-coverage.swift", "--negative-control", $coveragePathReceipt)
