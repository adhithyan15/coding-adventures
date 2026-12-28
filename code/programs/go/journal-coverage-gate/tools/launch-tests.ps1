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
$goCache = Join-Path $runRoot "go-cache"
$moduleCache = Join-Path $runRoot "module-cache"
$home = Join-Path $runRoot "home"
$tmp = Join-Path $runRoot "tmp"
New-Item -ItemType Directory -Path $goCache,$moduleCache,$home,$tmp | Out-Null

$goCommand = Get-Command go -ErrorAction Stop
$gitCommand = Get-Command git -ErrorAction Stop
$ccCommand = Get-Command gcc -ErrorAction SilentlyContinue
if (-not $ccCommand) { $ccCommand = Get-Command cc -ErrorAction Stop }
$goBin = [IO.Path]::GetFullPath($goCommand.Source)
$gitBin = [IO.Path]::GetFullPath($gitCommand.Source)
$ccBin = [IO.Path]::GetFullPath($ccCommand.Source)
if ((& $goBin version) -notmatch 'go1\.26\.1 ') { throw "Go 1.26.1 is required" }
$childPath = (Split-Path $goBin) + ";" + (Split-Path $gitBin) + ";" + (Split-Path $ccBin) + ";" + (Join-Path $env:SYSTEMROOT "System32")
$systemRoot = $env:SYSTEMROOT

# The launcher is the explicit process boundary: discard inherited variables and
# supply only the pinned tool paths, owned scratch paths, and required Windows runtime root.
foreach ($key in [Environment]::GetEnvironmentVariables().Keys) { Remove-Item -Path ("Env:" + $key) -ErrorAction SilentlyContinue }
$env:PATH = $childPath
$env:SYSTEMROOT = $systemRoot
$env:JOURNAL_COVERAGE_TEST_GO = $goBin
$env:JOURNAL_COVERAGE_TEST_GIT = $gitBin
$env:JOURNAL_COVERAGE_TEST_PATH = $childPath
$env:JOURNAL_COVERAGE_TEST_SCRATCH_ROOT = $runRoot
$env:GOCACHE = $goCache
$env:GOMODCACHE = $moduleCache
$env:TMP = $tmp
$env:TEMP = $tmp
$env:TMPDIR = $tmp
$env:HOME = $home
$env:USERPROFILE = $home
$env:CC = $ccBin
$env:GOTOOLCHAIN = "local"
$env:GOFLAGS = "-mod=readonly -p=1"
$env:GOMAXPROCS = "2"
$env:GOPROXY = "off"
$env:GOWORK = "off"
$env:LANG = "C"
$env:LC_ALL = "C"
$env:TZ = "UTC"
$env:GIT_CONFIG_NOSYSTEM = "1"

function Invoke-Go([string[]]$Arguments) {
    & $goBin @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Go command failed ($LASTEXITCODE): $Arguments" }
}
Invoke-Go @("-C",$packageDir,"test","-count=1","./...")
Invoke-Go @("-C",$packageDir,"test","-race","-count=1","./...")
Invoke-Go @("-C",$packageDir,"vet","./...")
Invoke-Go @("-C",$packageDir,"test","-run=^$","-fuzz=FuzzWriteSnapshotFaultCombination","-fuzztime=2s","-parallel=1","-timeout=60s",".")
Invoke-Go @("-C",$packageDir,"test","-run=^$","-fuzz=FuzzChildArtifactStatusDecoder","-fuzztime=2s","-parallel=1","-timeout=60s",".")
Invoke-Go @("-C",$packageDir,"mod","tidy","-diff")
Get-ChildItem (Join-Path $packageDir "testdata/fixtures") -Directory | ForEach-Object {
    if (Test-Path (Join-Path $_.FullName "go.mod")) { Invoke-Go @("-C",$_.FullName,"mod","tidy","-diff") }
}
