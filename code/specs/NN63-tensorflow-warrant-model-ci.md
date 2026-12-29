# NN63: TensorFlow embedding Warrant model CI adoption

## Scope and stable pipeline

Issue #21305 extends NN57's existing `torch-embedding-warrant-model` job,
`run_torch_embedding_warrant_model` output and always-required roll-up.
Keep those keys stable. One pinned Node 22.23.5 job performs one locked
`npm ci --ignore-scripts`, compiler build and compiler test invocation,
then preserves the existing Torch validator and runs the TF validator and
its complete CLI/evaluator/helper admission test file. No additional workflow,
generic verification engine or Node dependency in Python BUILD is introduced.

TF checks cover its bounded two-row scalar integer model, not Python source,
Tensor shapes, index validation, GradientTape, binary64, SAT or general CWE
absence. Existing TF functional evidence is separate. NN57 and the reviewed
TF runner are explicit local dependencies; other unpublished model lanes are
not dependencies of this change.

## Consumed inputs and selection

Extend the production registry's existing gate with the exact TF model
`code/packages/python/ml-framework-tf/ml_framework_tf.warrant`,
`tools/validate_warrant.mjs`, `tools/tf_model_contract.mjs` and
`tests/test_warrant_model.mjs` under that package. Select NN55, this NN63,
`code/scripts/tests/test_tf_warrant_ci_gate.py` and
`code/programs/go/build-tool/internal/cigates/tf_warrant_ci_test.go`.
Preserve every existing NN57 input, including the compiler package's source,
locked metadata, tests and tsconfig, the shared tsconfig, ct-compare Warrant,
canonical syntax fixture, registry and workflow.

Production Go selection tests use a known-empty affected map, not nil (nil is
unknown-diff/full-build). Cover each consumed TF path, actual Git deletion and
rename of a consumed helper, forced runs, and rejection of similarly named
backup/draft files, sibling packages and ordinary TF Python source. Selecting
this abstract model must not imply source-bound verification of Python.

## Execution and registration

Both TF steps run from `code/packages/python/ml-framework-tf` and receive the
current job's explicit absolute compiler entry
`${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js`.
The CLI is `node tools/validate_warrant.mjs <compiler>`.
Run the complete test file with:
`node --experimental-test-coverage --test-coverage-include='**/tools/tf_model_contract.mjs' tests/test_warrant_model.mjs <compiler>`.
The reviewed test file consumes its compiler at process.argv[2]; adding
`--test` is not part of this contract. Its existing 28 tests cover real CLI,
helper/evaluator admission, exact identity/kind/budget checks and actual hosts.

The newly added Python workflow/selector contract suite must itself be
registered in the real required `Verify repo-wide metadata contracts` step.
An executable registration regression must fail if that invocation disappears;
a locally passing guard that CI never runs is incomplete evidence.

Every TF step is unconditional inside the selected existing job, has no
continue-on-error, and propagates validator/test failure through the normal
job result. Preserve NN57's exact-head/complete-plan validation, stable job
needs/result binding and always-running fail-closed roll-up. Test actual
workflow run strings with successful and nonzero child statuses. Existing
roll-up regressions cover selected/unselected/missing/malformed/cancelled/
skipped results; this extension must not weaken them.

## Model admission and evidence

Reuse the reviewed eight-result TF suite: six examples and two property
claims, seed 20261212 and 128 samples each. Preserve correct-host success,
last-write scatter named failures and wrong-row lookup named failures.
Parser/import/setup failures are not mutant rejection. Do not redo the
already completed package-local admission design or change its host boundary.

Retain an actual committed failing workflow/selector/registration regression
before wiring changes. A sparse checkout/setup failure is not that RED.
Then execute the actual production job commands from this exact source with
one locked compiler build, Torch seven results, TF eight results and the full
admission tests. Run affected Python CI/registry tests, Go cigates tests/vet,
scoped Ruff and spec/README/changelog/lesson validation. Full Go/platform or
PowerShell evidence remains explicitly incomplete if tools/inputs are absent.
Independent exact-head code/security review and actual protected CI follow
future fresh-main promotion; this local composition is not publication.

Future publication semantically unions any then-merged model steps/selectors.
Never overwrite the latest workflow or registry with this historical snapshot,
and never replay squashed functional or CI predecessor commit ranges.

## Independent direct-routing and model-job binding

TF uses a direct required metadata invocation, not a portfolio catalogue entry.
The already-required metadata-consumer checker independently pins that exact
plain TF invocation and an unconditional `Verify TensorFlow model CI binding`
preflight in the shared model job. The preflight runs the stdlib-only TF guard
with `python3 -S` from the repository root before compiler/model checks. The TF
guard reciprocally pins its metadata invocation, the independent metadata-consumer
invocation, preflight and commit-pinned Python bootstrap. Use the existing shared
`Set up Python for model CI binding` step, setup-python commit
`5fda3b95a4ea91299a34e894583c3862153e4b97`, Python `3.13.17`.

Redirecting or removing the TF metadata call must make actual remaining metadata
guard dispatch fail while TF remains unexecuted; manually restoring the disabled
checker is not routing evidence. Missing/redirected/conditional/suppressed
preflight, metadata `continue-on-error`, and literal invocation `|| true` forms
fail the recognized profile. This is bounded reciprocal wiring assurance, not a
generic workflow engine or arbitrary YAML/shell proof. Preserve one compiler
build, Torch payload and all other already-public model steps; impose no global
Node command count. All new guard/helper paths are consumed selector inputs.

The exact named Python bootstrap block must be unconditional and unsuppressed,
contain only its pinned setup-python action and Python3.13.17 configuration, and
appear before the TF preflight. A matching action/version elsewhere cannot
substitute for this block. Retain actual skipped-bootstrap checker RED before
implementation; `if: false` on the bootstrap is rejected declaration assurance,
not a claim that a local supplied interpreter reproduces hosted setup.

## Accepted action and step profile

The two bindings inspect every step in the shared model job after their own
payload-specific assertions. Admit only the existing ordered checkout, pinned
Node and exact Python bootstrap action bodies. Other named plain scalar model
runs remain composable, including another model's `python3 -S` preflight from
`code/scripts/tests/test_*_warrant_ci_gate.py`; optional plain working directories
and the one exact Warrant compiler environment binding are permitted. Reject
unrecognized actions, quoted or escaped field/action encodings, flow steps,
aliases, merges, duplicate fields and unknown step headers. This is an explicit
accepted text profile, not a generic YAML interpreter or arbitrary shell proof.
Retain the actual quoted-key/value override acceptance before fixing it, then
qualify both real routes under isolated declared Python 3.13.17. Additional
independent Node model and Keras preflight steps remain positive controls.

## Bounded normalization-helper composition

Admit the immutable NN60 helper step named `Test normalization model helper
admission`, with its exact `node --test --experimental-test-coverage
--test-coverage-include='**/normalization_model_contract.mjs'
code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs`
command. Its only environment entry is the plain `NN60_WARRANT_COMPILER` key
bound to `${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js`.
Keep the existing exact `WARRANT_COMPILER_ENTRY` binding for plain Node model
runs. Neither binding is admitted on Python preflights or npm setup commands;
other keys, additional entries, quoted/flow fields and different compiler paths
remain outside the accepted profile. No PATH or generic environment grant is
introduced. The fixture validates grammar/activation only, not execution of the
normalization model. Retain actual unsupported-composition RED before extending
the profile; eventual full Norm/TF union requires fresh-base qualification.

## Post-policy local composition

Compose the reviewed Norm standard-library observer repair without acquiring
PyYAML or changing central constraints, approved tool names or policy baselines.
Keep the contracts bootstrap jsonschema-only and the independent TF model-job
bootstrap at its exact Python 3.13.17 action/version. Preserve and execute the
foreign Torch, Norm, NN58 and NN59 model/helper payloads, including their exact
compiler environments, beside TF's eight results and admission tests. A reused
locked compiler build/test result requires the same complete source, tool and
artifact identities; record reuse separately from freshly executed payloads.

Run the production Python pin/tool/runtime collectors against complete actual
candidate inputs and a private hypothetical current-main union when available;
a sparse working directory alone is not that input universe. Such a private
view does not merge main into the local foundation or establish protected CI,
full metadata portfolio, Rust/Go workspace, platform or public producer success.
Retain source-dispatched metadata and independent preflight omission, valid
redirection and suppression controls without restoring a disabled checker.
Any new observer behavior needs its own committed specification and actual
semantic RED before a repair. An unchanged composition requires fresh affected
qualification and independent exact-head review, not invented regression claims.
