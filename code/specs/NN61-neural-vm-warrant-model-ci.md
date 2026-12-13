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

Retain actual empty/weakened-suite CLI REDs and actual production-selector and
job-contract REDs before implementation. Execute real evaluator and actual
roll-up shell controls, full registry disk predicates with tracked markers,
Go tests/vet, compiler18, Torch7 plus both host mutants, and NN58 twelve checks
plus both semantic mutants. Measure pure-helper Node coverage separately from
CLI/subprocess behavior. Packaging/platform/source/SAT/CWE lanes not executed
remain explicitly incomplete. Independent exact-head code/security review is
required before any push; current work stays local until actual prerequisites.
