# Build and run the C++ test-bootstrap tests (TF01k L0/L1, VER05j PBT, VER06k Fuzz)
# under MSVC (cl.exe / clang-cl.exe) with the shared iso-harness flag sets.
# The C engine (c\test-bootstrap\src) is compiled as C and the tests as C++,
# in separate steps.  The ASan+UBSan pass of run.sh is POSIX only.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$self = Split-Path -Parent $PSScriptRoot
Set-Location $self

$d = $self
while ($d -and -not (Test-Path (Join-Path $d 'code\packages\c\iso-harness'))) {
    $d = Split-Path -Parent $d
}
if (-not $d) { throw 'iso-harness not found (searched upward from ' + $self + ')' }
$harness = Join-Path $d 'code\packages\c\iso-harness'
$ceng = Join-Path $d 'code\packages\c\test-bootstrap'

$env:ISO_INCLUDE = "include tests $ceng\include $ceng\src $harness\include"
. (Join-Path $harness 'lib\iso-lib.ps1')

# The C engine is C: it must be compiled with the harness's C flags (/std:c17), never the C++
# ones (/std:c++17 /EHsc).  clang-cl rejects a C++ std flag on a .c file
# ("argument unused during compilation", fatal under -Werror).
$lib = @(
    'tf_types', 'tf_verdict', 'tf_tfv', 'tf_prng', 'tf_harness', 'tf_corpus', 'tf_assert',
    'pbt_big', 'pbt_prng', 'pbt_val', 'pbt_budget', 'pbt_shrink', 'pbt_gen', 'pbt_runner',
    'pbt_json', 'pbt_tfv', 'pbt_hooks', 'fuzz_hooks', 'fuzz_mutate', 'fuzz_bitmap', 'fuzz_sig', 'fuzz_engine'
)
$tests = @(
    'test_tf_tfv', 'test_tf_verdict', 'test_tf_harness', 'test_tf_assert', 'test_tf_corpus',
    'test_api', 'test_exceptions', 'test_alloc_throw', 'test_corpus',
    'test_fuzz_corpus', 'test_fuzz_vectors', 'test_fuzz_pinned', 'test_fuzz_exceptions', 'test_fuzz_handle', 'test_fuzz_alloc'
)

Iso-RequireCheck
$compilers = @(Iso-Compilers -Lang cpp)
if ($compilers.Count -eq 0) { throw 'iso-harness: no cpp compiler found (need cl.exe or clang-cl.exe on PATH)' }
$buildDir = Iso-BuildDir
New-Item -ItemType Directory -Force -Path $buildDir | Out-Null

foreach ($cc in $compilers) {
    $driver = Iso-CompilerExecutable -Compiler $cc
    $cflags = Iso-StrictFlags -Lang c -Compiler $cc
    $cxxflags = Iso-StrictFlags -Lang cpp -Compiler $cc
    $objDir = Join-Path $buildDir "$cc-engine"
    New-Item -ItemType Directory -Force -Path $objDir | Out-Null
    $objs = @()
    foreach ($f in $lib) {
        $src = Join-Path $ceng "src\$f.c"
        Write-Host "iso-harness: [$cc] compiling $f.c as C"
        & $driver @cflags /c $src "/Fo:$objDir\$f.obj"
        if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] COMPILE FAILED for $f.c" }
        $objs += "$objDir\$f.obj"
    }
    foreach ($t in $tests) {
        Write-Host "== $t"
        $testObjDir = Join-Path $buildDir "$cc-$t-obj"
        New-Item -ItemType Directory -Force -Path $testObjDir | Out-Null
        $exe = Join-Path $buildDir "$cc-pbt-cpp-$t.exe"
        Write-Host "iso-harness: [$cc] compiling $t.cpp as C++"
        # /STACK as in Iso-BuildAndRun: the 8 MiB stack Linux and macOS give by default.
        & $driver @cxxflags "tests\$t.cpp" @objs "/Fe:$exe" "/Fo:$testObjDir\" /link /STACK:8388608
        if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] COMPILE FAILED for $t" }
        Write-Host "iso-harness: [$cc] running $t"
        & $exe
        if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] RUNTIME FAILURE for $t (exit code $LASTEXITCODE)" }
    }

    Write-Host "== self_corpus_runner"
    $runnerObjDir = Join-Path $buildDir "$cc-self_corpus_runner-obj"
    New-Item -ItemType Directory -Force -Path $runnerObjDir | Out-Null
    $runnerExe = Join-Path $buildDir "$cc-self_corpus_runner.exe"
    & $driver @cxxflags 'tools\self_corpus_runner.cpp' @objs "/Fe:$runnerExe" "/Fo:$runnerObjDir\" /link /STACK:8388608
    if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] COMPILE FAILED for self_corpus_runner" }
    Write-Host "iso-harness: [$cc] running self_corpus_runner"
    & $runnerExe
    if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] self_corpus_runner failed (exit $LASTEXITCODE)" }
    Write-Host "iso-harness: [$cc] running warrant_negctl.py on self_corpus_runner --sabotage always-pass"
    & python '..\..\..\scripts\warrant_negctl.py' -- $runnerExe --sabotage always-pass
    if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] warrant_negctl.py failed (exit $LASTEXITCODE)" }
}
