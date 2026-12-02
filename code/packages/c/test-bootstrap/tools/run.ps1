# Build and run the test-bootstrap tests (TF01 L0/L1, VER05i PBT, VER06j Fuzz)
# under MSVC (cl.exe / clang-cl.exe) - pure ISO C - via the shared iso-harness.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$self = Split-Path -Parent $PSScriptRoot
Set-Location $self

# Locate the iso-harness by walking up to the repo dir that contains it.
$d = $self
while ($d -and -not (Test-Path (Join-Path $d 'code\packages\c\iso-harness'))) {
    $d = Split-Path -Parent $d
}
if (-not $d) { throw 'iso-harness not found (searched upward from ' + $self + ')' }
$harness = Join-Path $d 'code\packages\c\iso-harness'

$env:ISO_INCLUDE = "include src tests $harness\include"
. (Join-Path $harness 'lib\iso-lib.ps1')

$tf = @(
    'src\tf_types.c', 'src\tf_verdict.c', 'src\tf_tfv.c', 'src\tf_prng.c',
    'src\tf_harness.c', 'src\tf_corpus.c', 'src\tf_assert.c'
)
$lib = $tf + @(
    'src\pbt_big.c', 'src\pbt_prng.c', 'src\pbt_val.c', 'src\pbt_budget.c', 'src\pbt_shrink.c',
    'src\pbt_gen.c', 'src\pbt_runner.c', 'src\pbt_json.c', 'src\pbt_tfv.c', 'src\pbt_corpus.c',
    'src\pbt_hooks.c', 'src\fuzz_hooks.c', 'src\fuzz_mutate.c', 'src\fuzz_bitmap.c', 'src\fuzz_sig.c',
    'src\fuzz_engine.c', 'src\fuzz_corpus.c'
)

$tfTests = @('test_tf_tfv', 'test_tf_verdict', 'test_tf_harness', 'test_tf_assert', 'test_tf_corpus')
foreach ($t in $tfTests) {
    Write-Host "== $t"
    Iso-BuildAndRun -Lang c -Name "tf-$t" -Sources (@("tests\$t.c") + $tf)
}

$pbtFuzzTests = @('test_big', 'test_prng', 'test_json_tfv', 'test_val', 'test_budget', 'test_engine', 'test_oom', 'test_corpus',
    'test_fuzz_corpus', 'test_fuzz_vectors', 'test_fuzz_pinned', 'test_fuzz_engine', 'test_fuzz_oom')
foreach ($t in $pbtFuzzTests) {
    Write-Host "== $t"
    Iso-BuildAndRun -Lang c -Name "pbt-$t" -Sources (@("tests\$t.c", 'tests\test_util.c') + $lib)
}

# Build and run standalone self_corpus_runner + warrant_negctl.py
$compilers = @(Iso-Compilers -Lang c)
$buildDir = Iso-BuildDir
New-Item -ItemType Directory -Force -Path $buildDir | Out-Null
foreach ($cc in $compilers) {
    $compiler = Iso-CompilerExecutable -Compiler $cc
    $flags = Iso-StrictFlags -Lang c -Compiler $cc
    $runnerExe = Join-Path $buildDir "$cc-self_corpus_runner.exe"
    Write-Host "iso-harness: [$cc] compiling self_corpus_runner"
    & $compiler @flags 'tools\self_corpus_runner.c' @tf "/Fe:$runnerExe" "/Fo:$buildDir\" /link /STACK:8388608
    if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] COMPILE FAILED for self_corpus_runner" }
    Write-Host "iso-harness: [$cc] running self_corpus_runner"
    & $runnerExe
    if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] self_corpus_runner failed (exit $LASTEXITCODE)" }
    Write-Host "iso-harness: [$cc] running warrant_negctl.py on self_corpus_runner --sabotage always-pass"
    & python '..\..\..\scripts\warrant_negctl.py' -- $runnerExe --sabotage always-pass
    if ($LASTEXITCODE -ne 0) { throw "iso-harness: [$cc] warrant_negctl.py failed (exit $LASTEXITCODE)" }
}
