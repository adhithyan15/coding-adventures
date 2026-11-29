$ErrorActionPreference = "Stop"

function Assert-NativeSuccess([string] $Stage) {
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) { throw "$Stage failed with exit code $exitCode" }
}

Write-Host "[coverage] Resolve any prior SwiftPM coverage path"
$oldCoveragePath = & swift test --show-codecov-path --enable-code-coverage
Assert-NativeSuccess "SwiftPM prior coverage path query"
$oldCoveragePath = $oldCoveragePath.Trim()
if (-not $oldCoveragePath) { throw "SwiftPM did not report its current coverage path" }
if (Test-Path -LiteralPath $oldCoveragePath) {
    Remove-Item -LiteralPath $oldCoveragePath -Force
    if (Test-Path -LiteralPath $oldCoveragePath) { throw "Could not remove the previous coverage export" }
}

Write-Host "[bootstrap] Run local Swift TestBootstrap tests"
& swift test --package-path ../test-bootstrap
Assert-NativeSuccess "TestBootstrap swift test"

Write-Host "[historical-web] Run parser assurance tests with LLVM coverage"
& swift test --enable-code-coverage
Assert-NativeSuccess "HistoricalWeb swift test with code coverage"

$coveragePathReceipt = ".build/hweb-codecov-path.txt"
Write-Host "[coverage] Resolve fresh SwiftPM coverage path"
$activeCoveragePath = & swift test --show-codecov-path --enable-code-coverage
Assert-NativeSuccess "SwiftPM fresh coverage path query"
$activeCoveragePath = $activeCoveragePath.Trim()
if (-not $activeCoveragePath) { throw "SwiftPM returned an empty fresh coverage path" }
if (-not (Test-Path -LiteralPath $activeCoveragePath -PathType Leaf)) {
    throw "SwiftPM coverage export is missing at '$activeCoveragePath'"
}
[IO.File]::WriteAllText($coveragePathReceipt, $activeCoveragePath.Trim(), [Text.UTF8Encoding]::new($false))

Write-Host "[coverage] Compile the LLVM JSON checker"
& swiftc tools/check-coverage.swift -o .build/hweb-check-coverage.exe
Assert-NativeSuccess "swiftc coverage checker compilation"

Write-Host "[coverage] Enforce the 95% production line floor"
& .build/hweb-check-coverage.exe $coveragePathReceipt
Assert-NativeSuccess "95% production coverage gate"

Write-Host "[coverage] Run measured-data negative controls"
& .build/hweb-check-coverage.exe --negative-control $coveragePathReceipt
Assert-NativeSuccess "coverage negative controls"
