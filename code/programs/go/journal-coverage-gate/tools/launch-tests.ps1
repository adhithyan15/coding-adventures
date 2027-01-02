param([string]$ScratchRoot = "")
$ErrorActionPreference = "Stop"
$packageDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if ($env:RUNNER_TEMP) { $requestedRoot = $env:RUNNER_TEMP }
elseif ($ScratchRoot) { $requestedRoot = $ScratchRoot }
else { throw "RUNNER_TEMP or an explicit -ScratchRoot is required" }
if (-not [IO.Path]::IsPathRooted($requestedRoot) -or -not (Test-Path -LiteralPath $requestedRoot -PathType Container)) { throw "scratch parent must be an existing absolute directory" }
$scratchParent = (Resolve-Path -LiteralPath $requestedRoot).Path
$runRoot = Join-Path $scratchParent ("journal-coverage-gate-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $runRoot | Out-Null
$goCachePath = Join-Path $runRoot "go-cache"
$moduleCachePath = Join-Path $runRoot "module-cache"
$homePath = Join-Path $runRoot "home"
$tempPath = Join-Path $runRoot "tmp"
New-Item -ItemType Directory -Path $goCachePath,$moduleCachePath,$homePath,$tempPath | Out-Null

$goCommand = Get-Command go -ErrorAction Stop
$gitCommand = Get-Command git -ErrorAction Stop
$ccCommand = Get-Command gcc -ErrorAction SilentlyContinue
if (-not $ccCommand) { $ccCommand = Get-Command cc -ErrorAction Stop }
$goBin = [IO.Path]::GetFullPath($goCommand.Source)
$gitBin = [IO.Path]::GetFullPath($gitCommand.Source)
$ccBin = [IO.Path]::GetFullPath($ccCommand.Source)
$systemRoot = $env:SYSTEMROOT
$childPath = (Split-Path $goBin) + ";" + (Split-Path $gitBin) + ";" + (Split-Path $ccBin) + ";" + (Join-Path $systemRoot "System32")
$childEnvironment = [ordered]@{
    PATH = $childPath
    SYSTEMROOT = $systemRoot
    JOURNAL_COVERAGE_TEST_GO = $goBin
    JOURNAL_COVERAGE_TEST_GIT = $gitBin
    JOURNAL_COVERAGE_TEST_PATH = $childPath
    JOURNAL_COVERAGE_TEST_SCRATCH_ROOT = $runRoot
    GOCACHE = $goCachePath
    GOMODCACHE = $moduleCachePath
    TMP = $tempPath
    TEMP = $tempPath
    TMPDIR = $tempPath
    HOME = $homePath
    USERPROFILE = $homePath
    CC = $ccBin
    GOTOOLCHAIN = "local"
    GOFLAGS = "-mod=readonly -p=1"
    GOMAXPROCS = "2"
    GOPROXY = "off"
    GOWORK = "off"
    LANG = "C"
    LC_ALL = "C"
    TZ = "UTC"
    GIT_CONFIG_NOSYSTEM = "1"
}

function Quote-WindowsArgument([string]$Value) {
    if ($Value.Length -gt 0 -and $Value -notmatch '[\s"]') { return $Value }
    $builder = New-Object System.Text.StringBuilder
    [void]$builder.Append('"')
    $slashes = 0
    foreach ($character in $Value.ToCharArray()) {
        if ($character -eq '\') { $slashes++; continue }
        if ($character -eq '"') {
            [void]$builder.Append(('\' * (2 * $slashes + 1)))
            [void]$builder.Append('"')
            $slashes = 0
            continue
        }
        if ($slashes -gt 0) { [void]$builder.Append(('\' * $slashes)); $slashes = 0 }
        [void]$builder.Append($character)
    }
    if ($slashes -gt 0) { [void]$builder.Append(('\' * (2 * $slashes))) }
    [void]$builder.Append('"')
    return $builder.ToString()
}

function Invoke-Go([string[]]$Arguments) {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $goBin
    $info.WorkingDirectory = $packageDir
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.Arguments = (($Arguments | ForEach-Object { Quote-WindowsArgument $_ }) -join " ")
    $info.EnvironmentVariables.Clear()
    foreach ($entry in $childEnvironment.GetEnumerator()) { $info.EnvironmentVariables[$entry.Key] = [string]$entry.Value }
    $process = New-Object System.Diagnostics.Process
    $process.StartInfo = $info
    if (-not $process.Start()) { throw "Could not start pinned Go executable" }
    $stdoutTask = $process.StandardOutput.ReadToEndAsync()
    $stderrTask = $process.StandardError.ReadToEndAsync()
    $process.WaitForExit()
    $stdoutText = $stdoutTask.Result
    $stderrText = $stderrTask.Result
    if ($stdoutText) { [Console]::Out.Write($stdoutText) }
    if ($stderrText) { [Console]::Error.Write($stderrText) }
    if ($process.ExitCode -ne 0) { throw "Go command failed ($($process.ExitCode)): $Arguments" }
    return $stdoutText
}

$version = Invoke-Go @("version")
if ($version -notmatch 'go1\.26\.1 ') { throw "Go 1.26.1 is required" }
Invoke-Go @("-C",$packageDir,"test","-count=1","./...") | Out-Null
Invoke-Go @("-C",$packageDir,"test","-race","-count=1","./...") | Out-Null
Invoke-Go @("-C",$packageDir,"vet","./...") | Out-Null
Invoke-Go @("-C",$packageDir,"test","-run=^$","-fuzz=FuzzWriteSnapshotFaultCombination","-fuzztime=2s","-parallel=1","-timeout=60s",".") | Out-Null
Invoke-Go @("-C",$packageDir,"test","-run=^$","-fuzz=FuzzChildArtifactStatusDecoder","-fuzztime=2s","-parallel=1","-timeout=60s",".") | Out-Null
Invoke-Go @("-C",$packageDir,"mod","tidy","-diff") | Out-Null
Get-ChildItem (Join-Path $packageDir "testdata/fixtures") -Directory | ForEach-Object {
    if (Test-Path (Join-Path $_.FullName "go.mod")) { Invoke-Go @("-C",$_.FullName,"mod","tidy","-diff") | Out-Null }
}
