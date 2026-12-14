# NN61: NN58 model admission and batched required CI

## Boundary and dependencies

This increment composes reviewed NN58 and NN57 inputs locally. Its dependency
merge is not a public release. Publication requires their actual merges, then
replaying only commits after the recorded composition base onto actual main.
The model is an integer projection: it does not bind Python source, binary64,
VM execution, SAT, native behavior or general CWE absence.

## Exact NN58 admission

The package runner retains `WARRANT_COMPILER_ENTRY` as its explicit trusted
compiler-module input. The CLI reads its package-local Warrant and reports to
stdout; a pure helper receives source text and parser/evaluator functions.
That helper imports no host services. Development bindings, dependency effect
analysis and confinement remain manual/incomplete; no production grant changes.

Admit these examples, in evaluator order: affine_prediction, squared_error,
active_weight_contribution, active_bias_contribution, weight_accumulation,
bias_accumulation, weight_sgd_projection, disabled_parameter_has_no_contribution.
Then admit claims bias_derivative_is_twice_residual,
weight_derivative_scales_by_input, disabled_contribution_is_zero and
bounded_integer_weight_contribution. Names, kinds and strict boolean/verdict
success must match; missing, extra, duplicated, reordered, renamed, downgraded
or contradictory results fail. Every evaluator call receives frozen seed58 and
claimSamples128. This finite sampling is not universal proof.

Two actual unique model edits provide semantic negative controls. Halving
`weight_gradient` must fail active_weight_contribution as example-mismatch,
weight_derivative_scales_by_input and bounded_integer_weight_contribution as
claim-counterexample. Reversing the SGD subtraction must fail only
weight_sgd_projection as example-mismatch. Every other result must pass.
Parser/import/evaluator exceptions, unapplied edits and unrelated failures are
not successful mutant rejection.

## One existing CI path

Preserve job/gate key torch-embedding-warrant-model, output, exact detect/plan
equality guard and always-required roll-up. Extend its human description and
selectors, not its required-result semantics. One pinned Node22.23.5 job uses
locked npm ci --ignore-scripts, builds/tests the actual compiler once, then
runs Torch's existing validator, NN58 admission tests and NN58 model runner.
Every command must succeed; there is no per-model skip or continue-on-error.
No additional workflow, generic engine or Python BUILD Node dependency.

Add exact NN58 model, runner, pure helper, admission tests, NN58/NN61 specs,
new Go selector tests and Python wiring tests to consumed inputs. Retain all
NN57 compiler/source/lock/fixture/tsconfig/workflow/registry selectors.
Ordinary neural-graph-vm Python and similarly named backup files remain outside
this source-unbound lane. Deletion/rename and forced runs select correctly.

Selected success alone passes roll-up. Missing, malformed, failure, cancelled,
skipped, pending and unknown selected outcomes fail; unselected skipped/success
pass and unexpected failure fails. Existing head/plan and other gates remain.

## Evidence

### Composable named payloads and the NN60 binding

Local delivery may use the published, still pending Norm head as an explicit
dependency base. Preserve its canonical three normalization payloads, the
independent Torch/metadata observers, the complete dependency-bootstrap header
whitelist, and all incoming selectors. This does not imply that Norm has merged.
Only the six NN58 feature commits and fourteen NN61 adoption commits belong to
the initial combined range; subsequent integration repairs are recorded apart.

The NN58 observer must not count all Node commands in the shared job as three.
Dispatch failure probes only to the named Torch payload and the two named NN58
payloads, in actual workflow order. Additional independent plain model steps
are compatible; they still execute in the real production job. A grammar
compatibility fixture does not establish implementation of another model.

Admit the NN60 helper environment only with its exact canonical step name,
plain command and sole current-job `NN60_WARRANT_COMPILER` entry. Admit each
NN58 environment only on its unique canonical own step with the exact plain
command and sole current-job `WARRANT_COMPILER_ENTRY` entry. Unknown, duplicate,
quoted, merged, conditional, masked or redirected own mappings fail closed.
Retain the standard-library-only import boundary; this bounded text profile is
not a general YAML parser or arbitrary-shell proof.

Commit this amendment before running the actual composed source regression.
Retain its genuine count/observer failure and valid additional-model/own-field
negative controls before repair. Parser/setup failures are not semantic RED.

Retain actual empty/weakened-suite CLI REDs and actual production-selector and
job-contract REDs before implementation. Execute real evaluator and actual
roll-up shell controls, full registry disk predicates with tracked markers,
Go tests/vet, compiler18, Torch7 plus both host mutants, and NN58 twelve checks
plus both semantic mutants. Measure pure-helper Node coverage separately from
CLI/subprocess behavior. Packaging/platform/source/SAT/CWE lanes not executed
remain explicitly incomplete. Independent exact-head code/security review is
required before any push; current work stays local until actual prerequisites.

## Required wiring-guard registration

The canonical portfolio entry
`code/scripts/portfolio_checks.d/nn58-warrant-ci-guard.json` must register exactly
`-m unittest discover -s code/scripts/tests -p test_nn58_warrant_ci_gate.py`.
The existing unconditional repo-wide metadata step runs `portfolio_checks.py`,
whose actual catalogue loader and runner must execute that guard. Merely listing
the guard as a selector input or running it manually does not register it.

The independently required `test_portfolio_checks.py` catalogue tests pin this
entry and exact target. Missing registration, a redirect to another valid test,
or removal/conditional bypass of the required catalogue invocation must fail.
The registration and its independent assurance test are declared selector inputs.
No workflow clone, new generic runner or Python BUILD Node dependency is added.

Retain actual missing-registration RED before adding the canonical JSON. Verify
the actual catalogue loader/runner, plus private removal and valid-target redirect
controls. With the dedicated NN58 payload step removed privately, the registered
NN58 guard must fail even while the Node admission-test step remains. This proves
required wiring assurance, not absence of every alternative model execution or
an observed GitHub CI bypass. Preserve existing Torch/NN58 model inputs, stable
job/output/roll-up contracts and all unrelated catalogue entries.

The newly required Python guards must import using the standard library and
already present repository helpers; registration must not rely on undeclared
PyYAML in the metadata job. Preserve exact payload/env and failure-propagation
checks by reusing the existing Torch/metadata workflow-block extractors. An
isolated import probe denies `yaml` and must load both the catalogue tests and
NN58 guard, independently of developer-machine installed packages.

The guard pins named steps with plain scalar `run` fields and known unquoted
job/step mapping keys. Quoted conditions, merge/alias fields, unnamed steps and
other run representations fail closed until explicitly reviewed. This is a
check of this workflow contract, not a general YAML parser.

## Metadata failure-suppression profile

The required repo-wide metadata step uses its exact reviewed name and block
`run` body without any additional step header keys. The independent catalogue
oracle rejects `continue-on-error`, conditional `if`, merge/alias fields and
other unreviewed metadata headers. Both required catalogue and independent-test
invocations must remain exact plain command lines; appending `|| true` to the
catalogue invocation fails this profile. This is bounded wiring assurance of
these recognized forms, not an arbitrary shell or general YAML proof.

Retain actual checker acceptance RED for the private `continue-on-error: true`
metadata-step mutation before fixing the oracle. The unchanged baseline must
pass; continue-on-error, conditional and exact-command-suppression controls must
produce assertion failures rather than setup errors.

## Composed selector uniqueness

Combining independently reviewed model inputs must retain each distinct consumed
path exactly once. Duplicate path globs are rejected by the production Go registry
loader; the required NN58 observer also checks uniqueness so the Python metadata
lane cannot report a composed registry as valid before selection starts. Retain
the actual composed Go loader failure and a committed observer regression before
removing duplicate entries; never remove a distinct predecessor input.

## Independent activation of portfolio registration assurance

The already required metadata-consumer observer must independently require exactly
one canonical, plain, unsuppressed direct invocation of `test_portfolio_checks.py`
in the repo-wide metadata step. The portfolio test suite may pin NN58's canonical
catalogue registration, but cannot establish activation by checking only its own
invocation. Preserve the catalogue and existing Torch observer pins.

Retain actual source-dispatched baseline and omission, masking, and valid redirect
controls before repairing the independent observer. The mutated route derives its
commands from the mutated workflow; never manually restore the omitted portfolio
suite and credit that diagnostic as activation protection. Limit this claim to
the reviewed relevant observer route, not all GitHub CI execution or arbitrary
YAML/shell representations. All distinct consumed inputs and named model payloads
remain required; the metadata observer is already a selected consumed input.

## Finite reciprocal activation pair

The direct portfolio assurance suite must also pin exactly one canonical plain,
unsuppressed `test_ci_metadata_consumer_split.py` invocation. The already direct
metadata suite pins portfolio activation; this reciprocal pin establishes the
requested finite pair against one-suite omission, masking or valid target
redirection. Retain actual source-derived baseline and all three controls before
the fix, without manually restoring the omitted suite.

This contract covers these two existing directly invoked suites and the reviewed
plain command profile. It does not protect every checker, combined removal of
both suites, arbitrary shell/YAML rewrites, or whole hosted CI execution. Preserve
all valid existing metadata commands, consumed selectors and model payloads.
