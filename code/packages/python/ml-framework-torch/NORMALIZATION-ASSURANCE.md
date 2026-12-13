# Normalization evidence and limits

This document describes Python `BatchNorm1d` and `LayerNorm` under
[NN60](../../../specs/NN60-torch-normalization-autograd.md). It is an evidence
map, not a CWE certification or a claim about other languages or devices.

| Concern | Evidence | Limit |
| --- | --- | --- |
| CWE-20: invalid dimensions/options | Public tests reject rank/feature mismatches, empty batches, non-positive or boolean dimensions, invalid `eps`/`momentum`, including binary64 overflow/underflow and original rational momentum bounds; rejected shapes preserve running state. | No complete hostile-input analysis. Tensor values and caller-mutated running buffers are not sanitized. |
| CWE-369: empty reductions | Positive dimensions/batches and positive finite `eps`; singleton batch/feature backward tests. | Caller-corrupted variance, extreme magnitudes and non-finite tensor values can still produce exceptions or non-finite results. |
| CWE-682: incorrect calculation | Every-coordinate input/weight/bias analytic comparisons and central differences for BatchNorm training/evaluation and the nonuniform LayerNorm fixture; five Python negative controls. | Bounded binary64 fixtures, not a proof for every shape/value or arithmetic backend. |
| Running state and tracking | Population-variance update checked once per forward; eval/backward preserve buffers; buffers remain outside parameters/autograd; `no_grad`, accumulation and copy/device-label checks. | `state_dict()` serializes parameters only, not running buffers or a full resume checkpoint. Device labels do not establish hardware execution. |
| LayerNorm axis and affine weights | Nonuniform weights are multiplied into upstream gradients before row reductions; exact rational oracle, row-shift property, train/eval parity, batch-axis and weight-outside-reduction controls. | The property checks 64 bounded integer shifts; the 64 byte-driven exercises check finite results/no crashes over a small domain. Neither establishes general fuzz coverage. |
| Warrant algebra | Separate integer/rationalized two-feature LayerNorm and integer-normalized BatchNorm examples, two claims with 128 samples each, two rejected model mutants. The separate hosted embedding validator retains its seven checks and two host mutants. | No binding to Python, binary64 execution, SAT discharge, type checking or source-equivalence proof. Denominators in numerical examples are explicitly nonzero. |

`tools/check_normalization_negative_controls.py` compiles source variants in
memory and runs the existing public-layer regression oracles. It requires a
specific assertion failure for each of: detached LayerNorm output; BatchNorm
training without reduction terms; BatchNorm evaluation using training reduction
terms; LayerNorm reducing across batch rows; and LayerNorm applying affine
weights outside reductions. Compilation/import failure does not count as a
rejected mutant. These are deliberately chosen controls, not an exhaustive
mutation score. The eval control exercises the wrong statistical dependency in
the input derivative; it does not introduce differentiable running buffers.

`tools/check_normalization_models.mjs` uses the separately supplied Warrant
compiler ESM module with seed `20261213` and 128 samples per claim. The rational
LayerNorm fixture encodes normalized values as `z_num/d` and inverse standard
deviation as `inv_num/inv_den`. The BatchNorm training fixture has integer
`z=[-1,0,1]`, upstream `[1,2,4]`, weight `2`, and inverse standard deviation
`3/5`; it is compatible with inputs `[-5/3,0,5/3]` and positive `eps=25/27`.
Examples compare scaled integers without claiming floating-point equivalence.

The package `BUILD` has one executable test command and a dependency comment.
Running `bash BUILD` here exercises that leaf command with the selected local
Python dependency sources; it is not the Go build tool's topological dependency
gate. Coverage targets `normalization.py` separately from package-wide tests.
Runtime, lint and model evidence must be reported with their own exact scope.
The tools/model files are source-checkout qualification aids; the wheel exposes
the Python `src/ml_framework_torch` package under the existing Hatch configuration.

Model CI adoption remains tracked in
[issue #21302](https://github.com/adhithyan15/coding-adventures/issues/21302) (using the #21257 foundation).
NN60 does not add a required Warrant CI lane, VM adapter, cross-language gate,
Mac/native execution evidence, resource bound, broad CWE analysis or independent
security-review result. Local qualification receipts are maintained separately
from this portable source documentation.

### Runner admission and host boundary

The pure `tools/normalization_model_contract.mjs` consumes injected compiler
functions and model text. It pins all twelve identities/kinds, fixed claim
options, unique edits and named arithmetic failures. Actual CLI tests parse
fixtures before invoking the runner, so fixture syntax failures do not masquerade
as suite admission rejection. Direct collaborator-boundary probes also measure
the pure helper using Node 22 built-in line/branch/function coverage, separately
from Python normalization coverage and the CLI filesystem/process boundary.
A forged compiler transcript still cannot establish
compiler honesty, actual sample execution or source equivalence.

The source-checkout CLI manually reads one normalization model, imports the
explicitly selected compiler module and writes its transcript. Tests create only
private temporary fixtures and launch the current Node executable. These are
manual development-tool adapters, outside the shipped Python wheel; the empty
runtime capability manifest does not cover their host authority. Generated
tool-specific capability bindings, static whole-dependency analysis and OS
confinement remain incomplete; this repair adds no blanket filesystem grant.
