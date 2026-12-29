# NN64: Keras embedding Warrant model CI adoption

Issue #21306 extends NN57's stable `torch-embedding-warrant-model` job/output
and fail-closed required roll-up. Preserve every existing Torch check and use
one locked Node 22.23.5 compiler install/build/test for both models. No cloned
workflow, generic verification engine or Python BUILD Node dependency.

## Exact inputs and execution

Select the Keras model `ml_framework_keras.warrant`,
`tools/embedding_model_contract.mjs`, `tools/validate_embedding_model.mjs` and
`tests/test_embedding_warrant.mjs` under `code/packages/python/ml-framework-keras`.
Select NN56, this NN64, the new Python/Go workflow-selector tests, the exact
`code/scripts/portfolio_checks.d/keras-warrant-ci.json` catalogue entry and its
consumed `code/scripts/portfolio_checks.py` dispatcher. Preserve NN57's full
compiler source/locked metadata/fixture/ct-compare/shared-tsconfig and existing
registry/workflow/test inputs. Ordinary Keras Python edits alone do not imply
source-bound model verification. Test known-empty affected sets, exact inputs,
real Git consumed-helper deletion/rename, forced runs, draft/backup/sibling and
ordinary Python negatives. Nil affected means unknown/full build, not empty.

Both new steps use package cwd `code/packages/python/ml-framework-keras` and
an explicit current-job absolute compiler entry
`${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js`.
Run `node tools/validate_embedding_model.mjs <compiler>` and
`node --experimental-test-coverage --test-coverage-include='**/tools/embedding_model_contract.mjs' tests/test_embedding_warrant.mjs <compiler>`.
The reviewed test script already combines 32 actual CLI/evaluator/direct-helper
tests; preserve its argv[2] compiler convention, exact seven results/six
examples/one claim, seed20261213/128 and four intended zero-host failures.
Do not redo completed model-admission hardening or change the host boundary.

## Required metadata binding and failure propagation

Register the new stdlib-only Python guard in the existing portfolio catalogue.
The exact sole command is unittest discover for `test_keras_warrant_ci_gate.py`;
missing/redirected entries, extra arguments and shell masking tokens are
rejected. The actual required metadata job and metadata step remain
unconditional without continue-on-error. Its admitted executable prefix through
`python3 code/scripts/portfolio_checks.py` remains exact and unmasked; changes
to that prefix require review. Reject removed/redirected dispatcher calls,
`if: false`, continue-on-error and `|| true` at the catalogue/dispatcher call.
Use the real catalogue loader/dispatcher under a minimal Python profile without
ambient PyYAML; no new checker dependency is introduced.

Self-registration alone is insufficient: redirecting that catalogue command
would prevent its checker from executing. An unconditional independent
`Verify Keras model CI binding` preflight in the selected model job therefore
runs `python3 -S code/scripts/tests/test_keras_warrant_ci_gate.py` from repository
root after explicit Python 3.13.17 setup using the repository neural workflow's
commit-pinned setup-python v7 action. No third-party Python dependency is needed.
The named `Set up Python for model CI binding` step is unique, precedes the
preflight and has exactly the admitted setup-python action, nested `with`
block and Python3.13.17 pin. Conditional, continue-on-error, hidden/flow-profile
forms, changed action/version, missing/duplicate/reordered setup and a second
Python setup that could override it are rejected. The shared job admits only
plain named steps. Its three action steps are exactly the known checkout,
Node setup and Python setup declarations/profiles; every other admitted step
is a plain scalar run with optional plain working-directory. Existing npm and
preflight commands remain admitted, and additional independent `node ...`
model runs remain supported. Additional plain `Verify <model> model CI binding`
steps may run only `python3 -S code/scripts/tests/test_<model>_warrant_ci_gate.py`
with the literal safe lowercase/underscore test basename, no shell suffix or
other Python invocation. This grammar admission does not execute or qualify
the other package's guard. A single additional Node helper shape may carry an
environment mapping: the plain named `Test normalization model helper admission`
step, exactly one plain `NN60_WARRANT_COMPILER` entry whose value is
`${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js`,
and the exact scalar `node --test --experimental-test-coverage --test-coverage-include='**/normalization_model_contract.mjs' code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs`
command, in that order. This admits the known normalization helper's grammar,
not its execution or model assurance. Other keys/values, extra entries, env on
Python preflights or other runs, quoted/flow/escaped/alias forms and changed
helper commands are rejected. No generic environment authority or PATH override
is admitted. Quoted/escaped action keys or values, flow steps,
anchors/aliases/merge profiles and unrecognized actions are unsupported and
fail closed, rather than being missed by a substring count. This restricted
profile is not a general YAML parser or arbitrary-workflow proof. Finding the
action and version as unrelated substrings is insufficient. Other independent model
steps may still share the job and compiler.

The metadata-invoked guard pins this preflight's exact unsuppressed
payload, while the preflight pins the metadata job/step/dispatcher/catalogue.
A single removed/redirected catalogue entry, skipped metadata step or masked
metadata call cannot disable both execution paths. Test the actual selected
preflight payload under the minimal profile after a valid portfolio baseline;
rejecting a mutation in a helper that never runs is not enough. This is a
bounded two-path contract, not proof against arbitrary simultaneous removal of
all verification infrastructure.

New Node steps remain unconditional inside the selected existing job, have no
continue-on-error and use exactly the admitted command payload. Execute their
actual shell payload with successful and failing child outcomes and require
failure propagation. Existing exact-head, complete-plan, needs/result and
always-running selected/unselected/malformed roll-up semantics remain unchanged.
Include actual negative controls for missing registration, redirection, metadata
suppression, catalogue masking and payload masking; a disabled checker cannot
count as evidence.

## Delivery and limits

Commit this specification before tests/code and retain an actual failing
workflow/selector/catalogue regression before implementation. Setup failures
are not RED. Execute actual selected-job commands with one locked compiler,
unchanged Torch validator, Keras model and all32 admission tests, affected CI
and full registry tests, Go cigates tests/vet, scoped Ruff, metadata/docs and
lessons. Missing full-Go/PowerShell/platform/proof tooling remains incomplete.

Local dependency composition uses actual Keras squash merge including its
bounded huge-ID IndexError fix, curated NN57 six commits and only the four
reviewed Keras runner commits after277c. It does not depend on unpublished
Norm/NN58/TF-adoption branches. Future publication replays only new adoption
commits after the frozen stack base, plus still-needed runner commits after
actual predecessor qualification; never replay dependency parents. Semantically
union then-public model steps/selectors rather than copying this old snapshot.
Independent exact-head code/security review and protected CI follow fresh-main
promotion. This is bounded integer model CI evidence, not Python/Tensor/source
binding, binary64, SAT/typecheck, all-input/CWE absence or Mac/native proof.

## Typed NN58 environment composition on the reviewed local stack

The historical LOCAL foundation was reviewed TF43e, including reviewed Norm,
NN58 and NN59 lanes. Fresh-main promotion uses the actually merged TensorFlow
foundation and its current Python 3.13.17 bootstrap. Preserve every foreign payload, environment, selector,
registration and independent activation route, the jsonschema-only metadata
bootstrap, and one pinned Python3.13.17 setup before both model preflights.
This earlier LOCAL record is not current-main or public producer qualification;
fresh qualification must bind the actual promoted HEAD.

The Keras accepted-step profile must additionally admit exactly the two existing
NN58 steps: `Test NN58 model admission` and `Validate NN58 scalar VM Warrant
model`. Each has only its current plain `WARRANT_COMPILER_ENTRY` environment
bound to `${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js`
and its exact existing Node command, with no working-directory/header additions.
Do not grant generic environment or PATH authority. Reject changed commands,
keys, compiler paths, extra/duplicate fields, suppression, masking and encoded
forms; retain the already admitted canonical Norm helper and independent plain
model/preflight shapes. This finite observer profile is not a YAML/shell engine.

Commit an actual positive composed-workflow regression that fails before this
extension, then pair it with focused wrong-binding controls and a deterministic
bounded malformed-value corpus. Run actual registered Keras and independent
preflight routes on the real composition, not a restored disabled checker.
Preserve the merged Keras runtime8a665 huge-ID fix; old253/runtime source evidence
is not current qualification. Existing seven-result seed20261213/128-sample
model, zero-host semantic witnesses and32 admission methods remain separate
from Python runtime/source/typecheck/SAT/general-CWE and hosted/public claims.
Future public curation excludes all local foundation/dependency commits.

## Shared selector oracle composition

A sibling model's explicitly consumed validator must select this shared gate.
In the current TF foundation, `ml-framework-tf/tools/validate_warrant.mjs` is a
required positive input, not an unconsumed sibling negative. Retain the actual
committed negative-oracle failure before correcting that obsolete fixture, and
add an independent foreign-validator positive. Use genuinely unconsumed ordinary
TF Python source for the sibling negative. Preserve all registry paths, planner
behavior, known-empty affected-set semantics, forced selection and actual
Keras helper deletion/rename controls; this correction grants no broader gate.

## Fresh-main bootstrap composition after TensorFlow delivery

The TensorFlow CI delivery is actually merged as
`942e565c967c9ca0b5a978842f0451aebab1bc74`. Curate only the nineteen Keras-owned
paths after exclusive LOCAL `43e3f319d0c2812c0dd8967e6091fec75938d37c` through
`1be3fa1a6de662dc95ce03e42acf9afc0e650121` onto the measured fresh main.
Keep every incoming TF, Torch, Norm, NN58 and NN59 selector, guard, payload and
environment; combine the workflow and registry semantically. Do not replay any
dependency parent or replace a current shared file with a historical snapshot.

The unique shared Python bootstrap and both Keras guard profiles now require
Python 3.13.17, matching the merged TensorFlow contract. The former 3.12.16
bootstrap must fail with the specific bootstrap/profile assertion, while the
actual 3.13.17 composed workflow passes. Commit and retain that genuine stale-
bootstrap expected-refusal regression before repairing the Keras checker.
A missing worktree, inherited bare setting, CLI flag error or import failure
is setup evidence and cannot stand in for this semantic RED.

Historical LOCAL source/compiler results retain their original identities.
Reuse the one locked compiler only after all fourteen current source inputs,
the actual tool and eight artifact bytes match; execute the affected composed
payloads and tests anew. New exact-head independent code/security review and
protected hosted CI remain separate gates before full public readiness.

## Owned Git fixture command environments

Every NN64 Go fixture Git launch, including the init/config/add/commit helper
and the final no-renames diff, receives an explicit command-owned environment.
The application boundary supplies the ambient environment as data. A narrow
constructor copies permitted non-Git entries, preserving PATH, HOME and proxy,
CA and TLS settings, without changing process-global environment or imported
state. Drop all inherited GIT_* entries, including case variants and unknown
routing/configuration keys; an empty input must not revert to implicit ambient
inheritance. Bind only the constructor's explicit fixed Git policy afterward.

Disable system/global configuration and system attributes; disable replacement
objects, lazy fetching and interactive prompts. Bind discovery to the owned
fixture root and disable hooks and transports for these local fixture commands.
Both launch sites use the same constructor. This attenuates inherited command
context; it does not attest the host Git executable or provide an OS sandbox.

Before implementing filtering, retain an actual pure command-construction RED.
A narrow DI extraction may preserve the old inherited-entry behavior so tests
can inspect the resulting command without running it. Use invocation-owned
synthetic routing/configuration entries, require a valid clean-input baseline,
and assert absence of inherited Git authority before any Git execution. Never
execute a redirected repository as a reproduction or modify global environment.
Pair the regression with nil/empty/duplicate/case/unknown-key and non-Git
preservation controls; requalify the complete affected cigates suite and vet
after the minimal repair. Preserve historical e4 results as old-head evidence.
