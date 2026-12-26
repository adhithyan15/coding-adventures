# CI: Skip runner allocation only for a proven Books no-op

## Status and scope

The runnerless no-op shortcut described below is **unqualified and disabled**
by [the required-context repair contract](CI-books-required-context-identity.md)
under #21402. Native skipped job151140557203 on #21394 retained the unevaluated
name expression, leaving the required Books PR context absent despite a passing
workflow. Current behavior restores `if: always()` and real runner-backed tuple
verification while retaining detector/cancellation hardening. The sections below
retain the attempted optimization design and its research/negative-control
requirements; they do not authorize re-enabling it without a new reviewed
contract and native required-context identity/acceptance proof.

The attempted design passed extracted-shell and workflow-contract checks. This
native context-identity observation failed rollout acceptance; other native
scheduling/rollout cases remain unqualified.
Baseline: `270a073790b73404b7c93518df48e0ad2c4e1d80`, file
`.github/workflows/human-languages-books.yml`. This contract changes only the
detector's output validation and the final `books-gate` admission/verdict. It
removes the final Ubuntu runner request for a proven irrelevant change; it does
not remove the detector, selected work, or the required check context.

The measured motivating case had detector success, `books=false`, and all
three worker jobs skipped, followed by another runnerless gate request. This
is evidence of avoidable gate allocation, not a diagnosis of GitHub capacity,
concurrency, or provider scheduling. No processing/queue saving or whole-PR
latency target is established by this specification.

## Preserved workflow boundary

Keep job ID `books-gate`, its `ubuntu-latest` runner for admitted executions,
and its exact name expression:

```yaml
name: ${{ github.event_name == 'pull_request' && 'Human Languages Books gate' || 'Human Languages Books push gate' }}
```

Keep `needs: [detect, build, bash_compat, windows_shard_boundary]`. Publication
and `publication_preflight` remain outside this verdict's dependencies. A
push-context check must never substitute for the pull-request required check.

Preserve the entire existing trigger configuration: main-only path-filtered
push, all pull requests targeting main, and workflow dispatch. Preserve every
detector diff/history/deletion check, output-producing branch, relevant-path
list, sparse checkout and action pin. Preserve all selected commands/tests,
worker conditions, dependencies and runner selectors: Ubuntu full books,
Ubuntu Bash compatibility with `fail-fast: false`, and Windows shard
boundary. The macOS half of Bash compatibility is not part of this gate:
hosted macOS runners are too scarce to hold a required check on, so the same
steps run daily (and on demand) in `human-languages-books-macos.yml`, and a
test keeps the two step lists byte-identical. Preserve concurrency and cancellation policy, permissions, token
handling, caches, artifacts, publication preflight, release and Pages behavior.
Do not add workflow-level path filtering for pull requests, a new permission,
API check publisher, check mutation, branch-rule change, or superseded-head
exception. Cancellation is conservatively non-success even on an obsolete run;
this contract does not authenticate which PR head is current.

## Canonical detector producer

Keep the detector job output bound directly to the existing producer:

```yaml
outputs:
  books: ${{ steps.changes.outputs.books }}
```

Add a mandatory Bash validation step after `Detect relevant paths`. Its env
value must reference that same producer directly:

```yaml
env:
  BOOKS_RELEVANT: ${{ steps.changes.outputs.books }}
run: |
  set -euo pipefail
  case "$BOOKS_RELEVANT" in
    true|false) ;;
    *) echo "::error::Book change detection did not produce canonical true or false."; exit 1 ;;
  esac
```

Call the validated producer P=`steps.changes.outputs.books` and the transported
job output B=`needs.detect.outputs.books`. No conditional bypass or
`continue-on-error` is permitted for validation. A successful `detect` therefore
implies P is exactly the case-sensitive ASCII string `true` or `false`.
GitHub evaluates job outputs at job end and can omit/redact an output then,
even after validation succeeded. Thus B can be canonical or missing/empty;
detect success alone does not establish that B was delivered. Missing, empty,
whitespace, newline, numeric, expression-like and case-variant P values fail detection; do
not trim, lowercase, coerce, replace, or reconstruct a second output. Pass
untrusted output through env and quoted shell expansion, never expression
interpolation into shell source. Existing changes-step failure still fails
the detector whether or not a validation step subsequently runs. These
producer rejection rules apply to P; missing/empty B after transport instead
requires the admitted gate verifier to fail closed.

This producer invariant is necessary: GitHub expression string equality
ignores case. An expression comparing the output with `'false'` alone also
matches `FALSE`; such a value must never qualify for job skipping. The
`detect.result == 'success'` condition below depends on mandatory validation.

## Supported job and step conditions

Replace only the gate job's `if` with this predicate:

```yaml
if: >-
  always() && !(
    !cancelled() &&
    needs.detect.result == 'success' &&
    needs.detect.outputs.books == 'false' &&
    needs.build.result == 'skipped' &&
    needs.bash_compat.result == 'skipped' &&
    needs.windows_shard_boundary.result == 'skipped'
  )
```

The direct `needs.detect.outputs.books` reference and all four dependencies
are mandatory. `always()` overrides the implicit success dependency filter;
failure, missing evidence or observed cancellation must not enter the no-op
shortcut. Do not replace this with `always() && !cancelled()`.

Retain the existing complete shell tuple verifier, env bindings, detector
success check and diagnostic behavior. Add `id: verify` and `if: always()` to
that same step. It accepts exactly these two tuples after detector success:

```text
true:success:success:success
false:skipped:skipped:skipped
```

The tuple fields are books/build/bash_compat/windows_shard_boundary, in that
order. Keep the false tuple even though normal non-cancelled no-op jobs now
skip; it must not become an unconditional fallback or hide an inconsistent
worker result. Do not weaken any failure, cancelled, skipped, missing or
malformed case currently rejected by this verifier.

Append this as the LAST step in the gate job:

```yaml
- name: Reject cancellation or missing book verification
  if: ${{ always() && (cancelled() || steps.verify.outcome != 'success') }}
  shell: bash
  run: exit 1
```

Neither verifier nor guard may use `continue-on-error`; the job must not use
it either. No later step can overwrite or bypass the verdict. Use the raw
`outcome`, not a conclusion adjusted by `continue-on-error`. A missing,
skipped, failed or cancelled verifier makes the guard run, even if some other
step succeeded. The guard also rejects cancellation when the old false tuple
would otherwise pass the shell verifier.

Status functions belong in the documented job/step `if` locations. In
particular, `${{ cancelled() }}` in `steps.env` is unsupported by the official
context table and runner `step-env` schema; do not manufacture an env witness
or replace it with `job.status`. The approved design uses the final step `if`.

## Complete state partition and cancellation boundary

Let D be `detect.result`, B the transported job output defined above, and W
the ordered three worker results. Let Cj and Cg mean cancellation observed at
job-condition and final-guard evaluation respectively. Results are platform strings; the
verifier treats every unlisted string, including empty/missing, as invalid.

| State | Gate admission | Verifier if reached | Required verdict |
| --- | --- | --- | --- |
| Not Cj, D=success, B=false, W=skipped/skipped/skipped | Skip job | Does not run | Legitimate skipped no-op context only |
| No cancellation, D=success, B=true, W=success/success/success | Run | Pass | Success after final guard condition |
| Cancellation observed at job or final guard, including either otherwise valid tuple | Run when observed at job; guard refuses when observed there | May pass a valid tuple | Non-success; never use no-op acceptance |
| D is failure/cancelled/skipped/empty/other, any B or W | Run | Fail detector check | Non-success |
| P missing/empty/noncanonical, any W | Detector validation must fail; D cannot legitimately be success | Fail detector check | Non-success through failed detector |
| D=success, B missing/empty after output omission/redaction, any W | Run | Fail tuple | Non-success despite successful producer validation |
| D=success, B nonempty noncanonical, any W | Impossible with validated P and preserved direct binding | Fail if reached | Not a supported producer/transport state |
| D=success, B=true, any W except all success | Run | Fail tuple | Non-success |
| D=success, B=false, any W except all skipped | Run | Fail tuple | Non-success |
| Any admitted state with verify outcome absent/skipped/failure/cancelled/other | Run | Not successful | Final guard refuses |

These rows partition every valid producer/transport/result combination; malformed
producer states are negative controls rather than permitted scheduler inputs.
If a fixture forges D=success together with B=`FALSE` and all workers skipped,
the expression alone can skip the gate because equality ignores case. That is
the required counterexample to a condition-only design, not a supported
producer state: the mandatory real detector validator must reject it first.
One worker success among skipped workers is not a no-op, and one worker skip
among selected workers is not completion. Matrix job results remain the
existing GitHub aggregate; no matrix child or platform test is removed.

Cancellation sampling is bounded to the job condition and, for admitted jobs,
the final guard. If
cancellation reaches those evaluations, no passing no-op/success verdict is
authorized. Cancellation can also prevent execution or terminate a job; that
is non-success, not a positive test. There is a race after the final guard
condition is evaluated and before GitHub finalizes the job; this design does
not cover that later race or promise to revoke a finalized check. It does not
promise to execute a guard after forced termination, runner loss or timeout.
For a no-op job there is no final guard evaluation; cancellation after its
skip-condition evaluation is likewise outside the sampled boundary, even if
GitHub has not finalized that skipped check yet. Record actual platform
conclusions rather than claiming every cancellation
must specifically produce `failure` instead of `cancelled`.

## Local contract checks and hosted rollout acceptance

Implementation requires actual extracted shell tests and parsed workflow
structure checks, not a copied predicate alone. Prove producer validation
with `true`, `false`, empty/missing, `TRUE`, `FALSE`, mixed case, whitespace,
newlines, `0`, `1` and expression/shell-looking data. Assert that the validated
producer and job output remain the same direct reference. Test both accepted
verifier tuples and replace each detector/worker field individually with
success/failure/cancelled/skipped/empty/unknown to cover every partition.
Include canonical P with D=success but B omitted/redacted to missing/empty:
the gate must run and the real tuple verifier must fail, for any worker tuple.
Enumerate the symbolic predicate's complete result cross-product; include
the case-insensitive expression counterexample and verify producer rejection
is what excludes it. Check verifier ID/always, last-guard exact expression,
exit 1, absence of error suppression, and unchanged preserved workflow fields.

Local shell/model/YAML/schema checks cannot qualify GitHub scheduling,
required-context identity or cancellation. Before declaring rollout accepted,
retain native GitHub evidence on exact implementation head(s), identifying
workflow blob, event, run ID/attempt, source head and actual tested merge SHA
where applicable, required-context name/app, detector raw output/validation,
each worker result, gate job state, steps and final branch-protection/check
rollup observation. Never represent an absent/pending workflow as a skipped
job. No synthetic API success publication or branch-rule mutation is allowed.

Required hosted cases are:

1. An unrelated pull request with detector success/canonical false and all
   workers skipped: the exact `Human Languages Books gate` context is present,
   terminal skipped/accepted by the repository's existing required-check rule,
   with no gate runner/steps allocated. Observe the real context/app on the
   exact head; a passing model or another head's green badge is insufficient.
2. A relevant pull request: canonical true, complete existing Ubuntu/
   Windows workload and all-books build pass, then verifier and required gate
   succeed. Workflow edits are relevant by the existing detector, so this
   case cannot stand in for case 1. Keep PR and main-push context separation.
3. Bounded GitHub-hosted negative fixtures for malformed producer, omitted/
   redacted transported output after successful producer validation, failed/
   cancelled/skipped selected worker, inconsistent false tuple, and missing/
   skipped/failed verifier. Required behavior is non-success. Do not disable
   production tests or change production detector values to inject fixtures.
4. Native cancellation fixtures covering cancellation before gate evaluation
   and while the verifier is executing, including the otherwise-valid false
   tuple. Record when cancellation was requested/observed and actual guard/
   job outcomes. A cancellation after final-guard evaluation does not prove
   the bounded cancellation contract. Do not cancel unrelated live runs.
5. An actual fork `pull_request` observation under existing token restrictions
   and approval policy, with the same detector/output/check identity contract;
   no `pull_request_target`, secrets, new write authority or permission change.
   Also retain existing relevant main-push publication and distinct push-gate
   evidence before claiming publication parity.

Use separately authorized disposable native fixtures for abnormal states;
they do not substitute for the actual required-context observation. If fork
approval, required-context behavior or another hosted case is unavailable,
report it as pending and do not claim rollout completion. A later unrelated
PR is necessary when the workflow-edit PR itself selects books. If a skipped
required context is absent or not accepted under actual rules, the optimization
is not qualified: retain/restore the original runner-backed gate by ordinary
reviewed workflow change rather than adding a publisher or relaxing protection.
This specification authorizes no push, fixture run, cancellation or rollout.

## Ownership and source trail

Related open issues inspected on 2026-12-12: [#18010](https://github.com/adhithyan15/coding-adventures/issues/18010)
(runnerless Books jobs), [#19330](https://github.com/adhithyan15/coding-adventures/issues/19330)
(runnerless main push gates), and [#20792](https://github.com/adhithyan15/coding-adventures/issues/20792)
(broad required-PR processing target). None is closed or causally diagnosed by
this contract. The inspected CODEOWNERS has no Books workflow/spec match;
protected release-signoff/Warrant sources remain out of scope. Prior lessons
about cancellation-aware required gates and PR/push context separation still
apply; this contract deliberately does not add authenticated supersession.

Official sources, inspected 2026-12-12:

- [Job conditions](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-jobs-with-conditions): skipped jobs report success for required checks; this differs from a filtered-out workflow.
- [Context availability](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#context-availability): job/step if status functions and unsupported step-env status functions; raw step outcome semantics.
- [Expressions](https://docs.github.com/en/actions/reference/workflows-and-actions/expressions): case-insensitive string equality, implicit success filter, always and cancelled behavior.
- [Job outputs](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idoutputs): job-end evaluation and secret-related output redaction/omission can leave transported B missing despite validated producer P.
- [Required status troubleshooting](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks): latest SHA/test-merge identity, skipped workflows versus skipped jobs and expected check sources.
- [Runner schema at 75697f7](https://github.com/actions/runner/blob/75697f7df6b1104a47f8109b276e38f700fd921f/src/Sdk/DTPipelines/workflow-v1.0.json): `job-if`, `step-if`, `step-env` allowed function contexts. This parser evidence does not replace hosted semantics.
