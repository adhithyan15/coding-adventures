param(
    [string]$Output = "target/mosaic-venture-browser",
    [switch]$Release,
    [switch]$EmitOnly,
    [switch]$Strict
)

$ErrorActionPreference = "Stop"

$scriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$packageRoot = (Resolve-Path (Join-Path $scriptRoot "..")).Path
$rustWorkspace = (Resolve-Path (Join-Path $packageRoot "..\..\..\packages\rust")).Path
$outputRoot = if ([System.IO.Path]::IsPathRooted($Output)) {
    [System.IO.Path]::GetFullPath($Output)
} else {
    [System.IO.Path]::GetFullPath((Join-Path $packageRoot $Output))
}
# The backend matrix is the compiler's own list, never a copy of it.
$backendListArgs = @("run", "-q", "-p", "mosaic-compile")
if ($Release) {
    $backendListArgs += "--release"
}
$backendListArgs += @("--", "backends")
Push-Location $rustWorkspace
try {
    $backends = @(& cargo @backendListArgs)
    if ($LASTEXITCODE -ne 0 -or $backends.Count -eq 0) {
        throw "mosaic-compile backends failed or listed nothing"
    }
} finally {
    Pop-Location
}
$skipped = [System.Collections.Generic.List[string]]::new()
$deferred = [System.Collections.Generic.List[string]]::new()

New-Item -ItemType Directory -Force -Path $outputRoot | Out-Null

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)][string]$Command,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )

    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Command failed with exit code $LASTEXITCODE"
    }
}

function Test-Command {
    param([Parameter(Mandatory = $true)][string]$Name)
    return $null -ne (Get-Command $Name -ErrorAction SilentlyContinue)
}

function Skip-Backend {
    param(
        [Parameter(Mandatory = $true)][string]$Backend,
        [Parameter(Mandatory = $true)][string]$Reason
    )

    Write-Host "==> Skipping ${Backend}: $Reason"
    $skipped.Add("$Backend ($Reason)")
}

function Defer-Backend {
    param(
        [Parameter(Mandatory = $true)][string]$Backend,
        [Parameter(Mandatory = $true)][string]$Reason
    )

    Write-Host "==> Deferring ${Backend}: $Reason"
    $deferred.Add("$Backend ($Reason)")
}

function Invoke-NpmAudit {
    for ($attempt = 1; $attempt -le 4; $attempt++) {
        & npx --yes npm@11.19.1 audit --audit-level=high
        if ($LASTEXITCODE -eq 0) {
            return
        }
        if ($attempt -eq 4) {
            throw "npm audit failed after 4 attempts"
        }
        Write-Warning "npm advisory service unavailable or audit failed; retrying ($attempt/4)"
        Start-Sleep -Seconds 15
    }
}

foreach ($backend in $backends) {
    Write-Host "==> Emitting $backend"
    $cargoArgs = @("run", "-q", "-p", "mosaic-compile")
    if ($Release) {
        $cargoArgs += "--release"
    }
    $cargoArgs += @(
        "--",
        "pkg",
        $packageRoot,
        "--backend",
        $backend,
        "--output",
        $outputRoot,
        "--emit-project",
        "--theme",
        "light"
    )
    Push-Location $rustWorkspace
    try {
        Invoke-Checked -Command "cargo" -Arguments $cargoArgs
    } finally {
        Pop-Location
    }
}

if ($EmitOnly) {
    Write-Host "Emitted $($backends.Count) Venture backend projects under $outputRoot"
    exit 0
}

foreach ($backend in @("react", "electron")) {
    if (-not (Test-Command "npm")) {
        Skip-Backend -Backend $backend -Reason "npm is not installed"
        continue
    }
    Write-Host "==> Building $backend"
    Push-Location (Join-Path $outputRoot $backend)
    try {
        Invoke-Checked -Command "npm" -Arguments @("install", "--ignore-scripts")
        Invoke-Checked -Command "npm" -Arguments @("test")
        Invoke-Checked -Command "npm" -Arguments @("run", "build")
    } finally {
        Pop-Location
    }
}

if (Test-Command "node") {
    Write-Host "==> Checking html"
    Push-Location (Join-Path $outputRoot "html")
    try {
        Invoke-Checked -Command "node" -Arguments @("--check", "main.js")
    } finally {
        Pop-Location
    }

    Write-Host "==> Checking webcomponent"
    Push-Location (Join-Path $outputRoot "webcomponent")
    try {
        foreach ($source in @("VentureChrome.js", "index.js", "main.js")) {
            Invoke-Checked -Command "node" -Arguments @("--check", $source)
        }
    } finally {
        Pop-Location
    }

    foreach ($backend in @("html", "webcomponent")) {
        if (-not (Test-Command "npm")) {
            Skip-Backend -Backend $backend -Reason "npm is not installed"
            continue
        }
        Write-Host "==> Testing $backend interactions"
        Push-Location (Join-Path $outputRoot $backend)
        try {
            Invoke-Checked -Command "npm" -Arguments @("install", "--ignore-scripts")
            Invoke-Checked -Command "npm" -Arguments @("test")
            Invoke-NpmAudit
        } finally {
            Pop-Location
        }
    }
} else {
    Skip-Backend -Backend "html" -Reason "node is not installed"
    Skip-Backend -Backend "webcomponent" -Reason "node is not installed"
}

$isWindows = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform([System.Runtime.InteropServices.OSPlatform]::Windows)
$isMacOS = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform([System.Runtime.InteropServices.OSPlatform]::OSX)
$isLinux = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform([System.Runtime.InteropServices.OSPlatform]::Linux)

if ($isMacOS -and (Test-Command "swift")) {
    Write-Host "==> Building Venture macOS native bridge"
    $bridgeArgs = @("build", "-p", "venture-browser-macos")
    $bridgeProfile = "debug"
    if ($Release) {
        $bridgeArgs += "--release"
        $bridgeProfile = "release"
    }
    Push-Location $rustWorkspace
    try {
        Invoke-Checked -Command "cargo" -Arguments $bridgeArgs
    } finally {
        Pop-Location
    }
    Copy-Item -Force `
        (Join-Path $rustWorkspace "target/$bridgeProfile/libventure_browser_macos.dylib") `
        (Join-Path $outputRoot "swiftui/libventure_browser_macos.dylib")
    Write-Host "==> Building swiftui"
    Push-Location (Join-Path $outputRoot "swiftui")
    try {
        Invoke-Checked -Command "swift" -Arguments @("build")
    } finally {
        Pop-Location
    }
} elseif (-not $isMacOS) {
    Defer-Backend -Backend "swiftui" -Reason "SwiftUI builds require macOS"
} else {
    Skip-Backend -Backend "swiftui" -Reason "swift is not installed"
}

if ((Test-Command "cmake") -and (Test-Command "qmltestrunner")) {
    Write-Host "==> Building Venture Qt native bridge"
    $qtBridgeArgs = @("build", "-p", "venture-browser-cairo")
    $qtBridgeProfile = "debug"
    if ($Release) {
        $qtBridgeArgs += "--release"
        $qtBridgeProfile = "release"
    }
    Push-Location $rustWorkspace
    try {
        Invoke-Checked -Command "cargo" -Arguments $qtBridgeArgs
    } finally {
        Pop-Location
    }
    $cairoBridgeName = if ($isWindows) {
        "venture_browser_cairo.dll"
    } elseif ($isMacOS) {
        "libventure_browser_cairo.dylib"
    } else {
        "libventure_browser_cairo.so"
    }
    $qtBridgeName = if ($isWindows) {
        "venture_browser_qt.dll"
    } elseif ($isMacOS) {
        "libventure_browser_qt.dylib"
    } else {
        "libventure_browser_qt.so"
    }
    Copy-Item -Force `
        (Join-Path $rustWorkspace "target/$qtBridgeProfile/$cairoBridgeName") `
        (Join-Path $outputRoot "qt/$qtBridgeName")
    Write-Host "==> Building qt"
    Push-Location (Join-Path $outputRoot "qt")
    try {
        if (Test-Command "qt-cmake") {
            Invoke-Checked -Command "qt-cmake" -Arguments @("-S", ".", "-B", "build")
        } else {
            Invoke-Checked -Command "cmake" -Arguments @("-S", ".", "-B", "build")
        }
        Invoke-Checked -Command "cmake" -Arguments @("--build", "build")
        Write-Host "==> Testing qt interactions"
        Invoke-Checked -Command "qmltestrunner" -Arguments @("-platform", "offscreen", "-style", "Basic", "-input", "test", "-import", ".")
    } finally {
        Pop-Location
    }
    if (-not $isWindows) {
        Write-Host "==> Testing qt direct launch and live page render"
        $qtAcceptanceArgs = @("test", "-p", "venture-browser-qt", "--test", "qt_project_launch")
        if ($Release) {
            $qtAcceptanceArgs += "--release"
        }
        Push-Location $rustWorkspace
        try {
            $previousQtAcceptance = $env:VENTURE_QT_ACCEPTANCE_REQUIRED
            $env:VENTURE_QT_ACCEPTANCE_REQUIRED = "1"
            Invoke-Checked -Command "cargo" -Arguments $qtAcceptanceArgs
        } finally {
            $env:VENTURE_QT_ACCEPTANCE_REQUIRED = $previousQtAcceptance
            Pop-Location
        }
    }
} elseif (-not (Test-Command "cmake")) {
    Skip-Backend -Backend "qt" -Reason "cmake is not installed"
} else {
    Skip-Backend -Backend "qt" -Reason "qmltestrunner is not installed"
}

if ($isWindows -and (Test-Command "dotnet")) {
    Write-Host "==> Building Venture Windows native bridge"
    $bridgeArgs = @("build", "-p", "venture-browser-windows")
    $bridgeProfile = "debug"
    if ($Release) {
        $bridgeArgs += "--release"
        $bridgeProfile = "release"
    }
    Push-Location $rustWorkspace
    try {
        Invoke-Checked -Command "cargo" -Arguments $bridgeArgs
    } finally {
        Pop-Location
    }
    $xamlBridge = Join-Path $rustWorkspace "target/$bridgeProfile/venture_browser_windows.dll"
    Write-Host "==> Building xaml"
    Push-Location (Join-Path $outputRoot "xaml")
    try {
        Invoke-Checked -Command "dotnet" -Arguments @("build", "VentureChrome.csproj", "-p:Platform=x64")
    } finally {
        Pop-Location
    }
    # The host loads the bridge by name from beside the executable. The project
    # does not copy it there, so do it once the output folder exists.
    # -LiteralPath keeps [ and ] in the output folder from being read as wildcards.
    $xamlExecutables = @(Get-ChildItem -LiteralPath (Join-Path $outputRoot "xaml/bin") `
        -Filter "VentureChrome.exe" -Recurse -File)
    if ($xamlExecutables.Count -eq 0) {
        throw "dotnet build produced no VentureChrome.exe"
    }
    foreach ($xamlExecutable in $xamlExecutables) {
        Copy-Item -Force -LiteralPath $xamlBridge `
            -Destination (Join-Path $xamlExecutable.DirectoryName "venture_browser_windows.dll")
    }
    Write-Host "==> Testing xaml direct launch and interactions"
    $acceptanceArgs = @("test", "-p", "venture-browser-windows", "--test", "xaml_project_build")
    if ($Release) {
        $acceptanceArgs += "--release"
    }
    $xamlBookmarksPath = Join-Path $outputRoot "xaml/test-bookmarks.json"
    Remove-Item -Force -ErrorAction SilentlyContinue $xamlBookmarksPath
    Push-Location $rustWorkspace
    $previousBookmarksPath = $env:VENTURE_BOOKMARKS_PATH
    try {
        $env:VENTURE_BOOKMARKS_PATH = $xamlBookmarksPath
        Invoke-Checked -Command "cargo" -Arguments $acceptanceArgs
    } finally {
        $env:VENTURE_BOOKMARKS_PATH = $previousBookmarksPath
        Pop-Location
    }
} elseif (-not $isWindows) {
    Defer-Backend -Backend "xaml" -Reason "WinUI builds require Windows"
} else {
    Skip-Backend -Backend "xaml" -Reason "dotnet is not installed"
}

$flutterPlatform = if ($isMacOS) { "macos" } elseif ($isWindows) { "windows" } elseif ($isLinux) { "linux" } else { $null }
if ($null -ne $flutterPlatform -and (Test-Command "flutter")) {
    Write-Host "==> Building Venture Flutter native bridge"
    $flutterBridgeArgs = @("build", "-p", "venture-browser-cairo")
    $flutterBridgeProfile = "debug"
    if ($Release) {
        $flutterBridgeArgs += "--release"
        $flutterBridgeProfile = "release"
    }
    Push-Location $rustWorkspace
    try {
        Invoke-Checked -Command "cargo" -Arguments $flutterBridgeArgs
    } finally {
        Pop-Location
    }
    $flutterBridgeSource = if ($isWindows) {
        "venture_browser_cairo.dll"
    } elseif ($isMacOS) {
        "libventure_browser_cairo.dylib"
    } else {
        "libventure_browser_cairo.so"
    }
    $flutterBridgeName = if ($isWindows) {
        "venture_browser_flutter.dll"
    } elseif ($isMacOS) {
        "libventure_browser_flutter.dylib"
    } else {
        "libventure_browser_flutter.so"
    }
    $flutterBridgePath = Join-Path $outputRoot "flutter/$flutterBridgeName"
    Copy-Item -Force `
        (Join-Path $rustWorkspace "target/$flutterBridgeProfile/$flutterBridgeSource") `
        $flutterBridgePath
    Write-Host "==> Building flutter ($flutterPlatform)"
    Push-Location (Join-Path $outputRoot "flutter")
    $previousFlutterLibrary = $env:VENTURE_BROWSER_FLUTTER_LIBRARY
    $previousBookmarksPath = $env:VENTURE_BOOKMARKS_PATH
    $flutterBookmarksPath = Join-Path $outputRoot "flutter/test-bookmarks.json"
    Remove-Item -Force -ErrorAction SilentlyContinue $flutterBookmarksPath
    try {
        $env:VENTURE_BROWSER_FLUTTER_LIBRARY = $flutterBridgePath
        $env:VENTURE_BOOKMARKS_PATH = $flutterBookmarksPath
        Invoke-Checked -Command "flutter" -Arguments @("pub", "get")
        Invoke-Checked -Command "flutter" -Arguments @("analyze", "lib")
        Invoke-Checked -Command "flutter" -Arguments @("test", "test/venture_chrome_interaction_test.dart")
        if (-not (Test-Path -LiteralPath $flutterPlatform)) {
            Invoke-Checked -Command "flutter" -Arguments @("create", "--platforms=$flutterPlatform", ".")
        }
        Invoke-Checked -Command "flutter" -Arguments @("build", $flutterPlatform)
    } finally {
        $env:VENTURE_BROWSER_FLUTTER_LIBRARY = $previousFlutterLibrary
        $env:VENTURE_BOOKMARKS_PATH = $previousBookmarksPath
        Pop-Location
    }
} elseif ($null -eq $flutterPlatform) {
    Defer-Backend -Backend "flutter" -Reason "unsupported host platform"
} else {
    Skip-Backend -Backend "flutter" -Reason "flutter is not installed"
}

$javaMajor = $null
if (Test-Command "java") {
    # java writes its version to stderr. Windows PowerShell turns redirected native
    # stderr into ErrorRecord objects, which become terminating errors under the
    # script-wide ErrorActionPreference=Stop before Compose can be built.
    $javaVersion = (& cmd.exe /d /c "java -version 2>&1" | Out-String)
    if ($javaVersion -match 'version "([0-9]+)') {
        $javaMajor = [int]$Matches[1]
    }
}
if (-not (Test-Command "gradle")) {
    Skip-Backend -Backend "compose" -Reason "gradle is not installed"
} elseif ($null -eq $javaMajor -or $javaMajor -lt 21) {
    Skip-Backend -Backend "compose" -Reason "JDK 21 or newer is not installed"
} else {
    Write-Host "==> Building Venture Compose native bridge"
    $composeBridgeArgs = @("build", "-p", "venture-browser-cairo")
    $composeBridgeProfile = "debug"
    if ($Release) {
        $composeBridgeArgs += "--release"
        $composeBridgeProfile = "release"
    }
    Push-Location $rustWorkspace
    try {
        Invoke-Checked -Command "cargo" -Arguments $composeBridgeArgs
    } finally {
        Pop-Location
    }
    $composeBridgeSource = if ($isWindows) {
        "venture_browser_cairo.dll"
    } elseif ($isMacOS) {
        "libventure_browser_cairo.dylib"
    } else {
        "libventure_browser_cairo.so"
    }
    $composeBridgeName = if ($isWindows) {
        "venture_browser_compose.dll"
    } elseif ($isMacOS) {
        "libventure_browser_compose.dylib"
    } else {
        "libventure_browser_compose.so"
    }
    $composeBridgePath = Join-Path $outputRoot "compose/$composeBridgeName"
    Copy-Item -Force `
        (Join-Path $rustWorkspace "target/$composeBridgeProfile/$composeBridgeSource") `
        $composeBridgePath
    Write-Host "==> Testing and building compose"
    Push-Location (Join-Path $outputRoot "compose")
    $previousComposeLibrary = $env:VENTURE_BROWSER_COMPOSE_LIBRARY
    $previousBookmarksPath = $env:VENTURE_BOOKMARKS_PATH
    $composeBookmarksPath = Join-Path $outputRoot "compose/test-bookmarks.json"
    Remove-Item -Force -ErrorAction SilentlyContinue $composeBookmarksPath
    try {
        $env:VENTURE_BROWSER_COMPOSE_LIBRARY = $composeBridgePath
        $env:VENTURE_BOOKMARKS_PATH = $composeBookmarksPath
        Invoke-Checked -Command "gradle" -Arguments @("--no-daemon", "test", "build")
    } finally {
        $env:VENTURE_BROWSER_COMPOSE_LIBRARY = $previousComposeLibrary
        $env:VENTURE_BOOKMARKS_PATH = $previousBookmarksPath
        Pop-Location
    }
}

Write-Host "Built or checked $($backends.Count - $skipped.Count - $deferred.Count) of $($backends.Count) Venture backend projects."
if ($deferred.Count -gt 0) {
    Write-Host "Deferred to native hosts: $($deferred -join ', ')"
}
if ($skipped.Count -gt 0) {
    Write-Host "Skipped: $($skipped -join ', ')"
    if ($Strict) {
        throw "Strict mode requires every host-applicable backend gate to run."
    }
}
