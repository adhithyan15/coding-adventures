# NN55: TensorFlow Embedding Lookup and Gradient Semantics

Status: contract for `ml-framework-tf.keras.layers.Embedding`.

## Scope

NN55 specifies the existing one-dimensional lookup API in the Python
TensorFlow-style package `ml-framework-tf`. It does not change the separate
`ml-framework-keras` layer or add a generic gather operation to
`ml-framework-core`. Embedding indices are discrete values and have no gradient
with respect to them.

## Constructor and input contract

`input_dim` and `output_dim` are positive exact Python integers; booleans are
rejected. The index tensor must have rank one, preserving the current
`Embedding` API. Its values may be exact Python integers already present in
`Tensor.data`, or finite floats whose value is integral. Fractional and
non-finite values raise `ValueError`; values of any other Python type raise
`TypeError`. Finite integral values outside
`[0, input_dim)` raise `IndexError`; this includes arbitrarily large Python
integers without first converting them to float. Range-error text stays bounded
and does not decimal-format the rejected ID. The shape check occurs before
lookup. An empty rank-one index tensor is valid and produces shape
`(0, output_dim)`.

No arbitrary batch, vocabulary, or output-size cap is introduced. Lookup uses
storage proportional to the selected rows; the gradient is a dense tensor with
the embedding-table shape, as required by the current core autograd API. This
specification makes no stronger allocation, timing, or denial-of-service claim.

## Forward and backward

For a table `W` with shape `(input_dim, output_dim)` and indices `I` with shape
`(batch,)`, the result has shape `(batch, output_dim)` and row `k` equals
`W[I[k], :]`. The returned tensor owns fresh output storage. The lookup saves a
snapshot of validated indices and shape metadata for backward, so later
mutation of the caller's index data cannot redirect gradient accumulation.

For upstream gradient `G`, the contribution to table gradient row `r` is
`sum(G[k, :] for k where I[k] == r)`. Repeated indices therefore sum their
contributions. Rows not selected contribute zero for this backward call; any
existing source-gradient accumulation follows `GradientTape` semantics. The
index input receives no gradient. Parameter trainability and the public
`GradientTape` API remain unchanged.

The implementation is one private `Function` in the TF leaf package, using the
existing public core autograd extension point. It does not import Torch
internals or change core behavior. Operation graph construction follows core
`no_grad()` semantics: forward values are still computed, and outputs created
inside `no_grad()` are untracked. That core context is process-global and does
not promise safe overlapping thread or async-task use.

## Independent oracle and negative controls

For table rows `[(1,2), (3,4), (5,6), (7,8)]`, indices `[2,0,2]`, and upstream
rows `[(1,2), (3,4), (5,6)]`, the scalar objective `sum(lookup(W, I) * G)` has
table-gradient rows `[(3,4), (0,0), (6,8), (0,0)]`. Tests independently compute
this scatter-add result and compare every table coordinate with central finite
differences. Controls that replace duplicate accumulation with last-write or
redirect one lookup to the wrong row must fail.

Tests also cover exact large integer validation, fractional/non-finite and
out-of-range inputs, invalid ranks and dimensions, empty input, duplicate
indices, unused rows, output ownership, index mutation after forward, no index
gradient, and public `GradientTape` behavior. Property cases and a separate
bounded fuzz target exercise lookups and scatter-adds over generated tables and
indices.

## Evidence limits

A package-local Warrant file may state bounded lookup and scatter-add model
claims and be executed with the repository's available Warrant compiler. Such
model evidence is independent of Python source and does not bind or prove the
`Function` implementation. Unit, property, fuzz, independent arithmetic,
finite-difference, and negative-control results are implementation evidence;
they are not a source-equivalence proof. Coverage claims must name the measured
files and metric and must not imply branch or whole-package coverage unless
those metrics are actually collected.

## Local validation receipt

The specification and public regression tests precede the implementation in
branch history. The original pre-rebase snapshot is preserved at
`f84baa3d0366e7a525f6013ec7bcfd6de9533a76`; its historical baseline results
are not used as validation evidence for the rebased candidate.

After replaying only the TF commits onto core head
`ab45f7d373e7e177f9765f64a6b8417534753fab`, the current package BUILD runners
passed: core 456/456, Torch 202/202, TF 255/255, and Keras 240/240. The TF suite
includes a 64-case generated-index property check, an independent
eight-coordinate central-finite-difference check at epsilon `1e-5`, and a
coverage-guided 64-iteration fuzz campaign. Replaying that fuzz seed on the
rebased candidate observed 283 edges with no crashes, timeouts, or OOMs. The
fuzz/property checks test mathematical list oracles; they do not claim
exhaustive input-space coverage. Negative controls replace duplicate
accumulation with last-write and shift selected rows; both controls were
rejected by the property check.

The exact package test commands used from the repository root were:

```bash
(cd code/packages/python/ml-framework-core && \
  PYTHONPATH="src:../test-bootstrap/src:../logic-gates/src:../arithmetic/src:../clock/src:../fp-arithmetic/src:../gpu-core/src:../parallel-execution-engine/src:../compute-unit/src:../cache/src:../device-simulator/src:../compute-runtime/src:../vendor-api-simulators/src:../blas-library/src" \
  python3 tests/run_tests.py)

(cd code/packages/python/ml-framework-tf && \
  PYTHONPATH="src:../test-bootstrap/src:../logic-gates/src:../arithmetic/src:../clock/src:../fp-arithmetic/src:../gpu-core/src:../parallel-execution-engine/src:../compute-unit/src:../cache/src:../device-simulator/src:../compute-runtime/src:../vendor-api-simulators/src:../blas-library/src:../ml-framework-core/src" \
  python3 tests/run_tests.py)

uvx --from ruff ruff check \
  code/packages/python/ml-framework-tf/src/ml_framework_tf/keras/layers.py \
  code/packages/python/ml-framework-tf/tests/test_keras_layers.py
```

Focused Ruff passed on the changed source and test files.
`python3 code/scripts/lessons.py validate` passed with 2751 lesson shards and
12 quirks, with no problems. The README's public GradientTape plus SGD example
was run on the rebased candidate and passed.

Standard-library `trace` measured executable-line coverage for the
`ml_framework_tf.keras.layers` source file at 282/290 lines (97.2%) and its
test module at 364/366 lines (99.5%). These are file-level line metrics only,
not branch coverage or whole-package coverage.

The coverage receipt was produced with this standard-library tracer command
from the TF package directory (it suppresses the TAP listing while counting):

```bash
PYTHONPATH="src:tests:../test-bootstrap/src:../logic-gates/src:../arithmetic/src:../clock/src:../fp-arithmetic/src:../gpu-core/src:../parallel-execution-engine/src:../compute-unit/src:../cache/src:../device-simulator/src:../compute-runtime/src:../vendor-api-simulators/src:../blas-library/src:../ml-framework-core/src" python3 - <<'PY'
import contextlib, io, os, runpy, trace

package = os.getcwd()
tracer = trace.Trace(count=1, trace=0)
with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
    try:
        tracer.run('runpy.run_path("tests/run_tests.py", run_name="__main__")')
    except SystemExit as exc:
        if exc.code not in (None, 0):
            raise
counts = tracer.results().counts
for relative in ('src/ml_framework_tf/keras/layers.py', 'tests/test_keras_layers.py'):
    path = os.path.join(package, relative)
    executable = set(trace._find_executable_linenos(path))
    covered = {line for (filename, line), count in counts.items() if os.path.abspath(filename) == path and count > 0}
    hit_count = len(executable & covered)
    print(f'{relative}: {hit_count}/{len(executable)} executable lines ({100 * hit_count / len(executable):.1f}%)')
PY
```

The package-local `ml_framework_tf.warrant` contains only a bounded two-row
scalar lookup model and a two-contribution per-row scatter-add model. It does
not model tensor shapes, index validation, ownership, mutation snapshots,
GradientTape, or Python source. On the rebased candidate, the checked-in
TypeScript compiler build and tests passed (18/18); the model ran six examples
and two 128-sample claims successfully, and the duplicate last-write host
mutant failed the duplicate example and claim:

```bash
cd code/packages/typescript/warrant-compiler
npm run build
npm test
node --input-type=module <<'JS'
import { readFileSync } from 'node:fs';
import { parseWarrant, executeWarrantModule } from './dist/index.js';
const source = readFileSync('../../python/ml-framework-tf/ml_framework_tf.warrant', 'utf8');
const module = parseWarrant(source);
const host = {
  lookup_component: (rowZero, rowOne, chooseRowOne) => chooseRowOne ? rowOne : rowZero,
  scatter_component: (firstRow, secondRow, target, firstGradient, secondGradient) =>
    (firstRow === target ? firstGradient : 0n) +
    (secondRow === target ? secondGradient : 0n),
};
const results = executeWarrantModule(module, host, { claimSamples: 128, seed: 20261212n });
if (results.some((result) => !result.passed)) throw new Error('Warrant model check failed');
const lastWriteMutant = {
  ...host,
  scatter_component: (first, second, target, firstGradient, secondGradient) =>
    second === target ? secondGradient : (first === target ? firstGradient : 0n),
};
const mutantResults = executeWarrantModule(module, lastWriteMutant, {
  claimSamples: 128,
  seed: 20261212n,
});
const mutantFailures = mutantResults.filter((result) => !result.passed).map((result) => result.name);
if (!mutantFailures.includes('scatter_duplicate_rows_sum') || !mutantFailures.includes('scatter_component_matches_model')) throw new Error('Mutant escaped');
console.log('examples=6 claims=2 claimSamples=128 all_model_checks_passed mutant_detected=true');
JS
```

The TypeScript compiler is not part of the TF package `BUILD`; these Warrant
checks are manual model evidence and no Python source binding or proof is
claimed. The implementation adds ordinary Python list operations and no FFI.
The scoped input-validation behavior is the CWE-20 concern tested here. This
work claims no CWE-400 resource bound, no concurrency safety (the inherited
core `no_grad()` state is process-global), and no native-memory safety proof.


## Reproducible model runner admission (21305)

A package-local development runner must accept an explicit trusted compiler
module path, read only this package's `ml_framework_tf.warrant`, and call a
pure helper supplied with the source, parser and evaluator. The helper has
no host imports or default compiler. Its admitted results are exactly the six
examples and two claims named in the Warrant above, in evaluator order, with
matching names and kinds. It uses seed 20261212 and 128 samples for every
claim in all three evaluations. Missing, extra, duplicated, renamed or
downgraded results, contradictory verdicts, or exceptions cannot pass.

The independent correct host selects one of two scalar rows and sums the
matching contributions. Two actual alternative hosts must also execute:
last-write scatter must fail only `scatter_duplicate_rows_sum` and
`scatter_component_matches_model`; wrong-row lookup must fail only
`lookup_row_zero`, `lookup_row_one` and `lookup_component_matches_model`.
Example witnesses require `example-mismatch`, and claim witnesses require
the evaluator's semantic counterexample code; parser/import/evaluator errors
are not faulty-host rejection. Every other result must pass. Each faulty host
changes only its declared operation, so accidental second-operation failures
are rejected. A missing or unexecuted faulty control is not evidence.

Actual CLI/evaluator tests precede implementation and retain their failures.
They exercise removed/renamed/duplicate checks, claim-to-example conversion,
malformed or contradictory evaluator results, changed sampling policy,
wrong failure identities and escaped or unapplied hosts. The pure helper's
coverage is measured separately from CLI filesystem/import/report operations.
The compiler is an explicitly trusted qualification input; injected callbacks
and a manifest do not establish a JavaScript sandbox. Development binding
generation, whole-dependency effect analysis and OS confinement remain gaps.

This increment adds a reproducible local runner only. CI registry selection,
Node-job integration and protected roll-up adoption under issue 21305 remain
incomplete. Python BUILD and BUILD_windows retain their Python-only contract.
The bounded integer model is not bound to Python/Tensor/GradientTape source,
shapes, ownership, binary64 arithmetic, typechecking, SAT or general CWE
absence. Existing Python evidence remains separate and unchanged.
