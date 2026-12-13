# CI: Preserve Books required-gate identity across events

## Status and scope

The existing required-gate name expression produced a literal expression string
for a skipped no-op PR gate, so the exact `Human Languages Books gate` context
was absent. The two-static-job proposal was rejected during independent design
review: `workflow_dispatch` may target an arbitrary PR head, and its ineligible
PR-named job could still emit a skipped check under the protected PR context.
Job-condition partitioning does not partition check-name identity.

The reviewed conservative repair keeps one `books-gate` job with the original
event-dependent name expression and original verifier. It changes job
admission to `always()` so a healthy no-op still starts the short gate runner
and executes the verifier. This explicitly withdraws the runnerless
optimization; no runner, queue, latency, or cost saving is claimed. The source
change does not prove that GitHub resolves the dynamic name as intended for an
admitted job. Exact hosted PR and dispatch observations remain required before
claiming the required-check identity is repaired.

Baseline: fresh `main` `9236272a14fbd6a948f5103189b0f72038d96fda`, file
`.github/workflows/human-languages-books.yml`. Preserve the detector's
canonical output validation and worker behavior. This repair changes only the
final gate admission and its check identity handling; publication is unrelated.

## Gate and event boundary

Keep exactly one roll-up job, ID `books-gate`, with its existing name
expression:

```yaml
name: ${{ github.event_name == 'pull_request' && 'Human Languages Books gate' || 'Human Languages Books push gate' }}
```

Keep `needs: [detect, build, bash_compat, windows_shard_boundary]`,
`runs-on: ubuntu-latest`, the verifier, and the final cancellation/missing
verification guard. Set the gate job condition to:

```yaml
if: always()
```

The job is admitted for pull requests, main pushes, and workflow dispatch.
The existing event-dependent name must keep a PR context distinct from push
and dispatch contexts. Do not add a second static-name job: even an ineligible
job can produce a skipped check with its configured static name. In particular,
a dispatch against a PR head must not create the protected PR context as a
skipped check.

The detector output validator remains mandatory and directly bound to
`steps.changes.outputs.books`. Workers retain their existing conditions and
complete selected work. For a proven no-op PR, the three workers remain
skipped, while the admitted `books-gate` runner executes the existing shell
verifier, accepts the exact false/skipped tuple, then the final guard is
skipped because verification succeeded and cancellation was not observed.
This deliberately gives up the previous no-runner optimization. Do not add a
check publisher, API mutation, branch-rule change, policy bypass, or
superseded-head exception.

Preserve the entire existing trigger configuration: main-only path-filtered
push, all pull requests targeting main, and workflow dispatch. Preserve every
detector diff/history/deletion check, output-producing branch, relevant-path
list, sparse checkout and action pin. Preserve all selected commands/tests,
worker conditions, dependencies and runner selectors: Ubuntu full books,
Ubuntu/macOS Bash compatibility with `fail-fast: false`, and Windows shard
boundary. Preserve concurrency and cancellation policy, permissions, token
handling, caches, artifacts, publication preflight, release and Pages behavior.
Cancellation is conservatively non-success even on an obsolete run; this
contract does not authenticate which PR head is current.

## Canonical detector producer

Keep the detector job output bound directly to the existing producer:

```yaml
outputs:
  books: ${{ steps.changes.outputs.books }}
```

Keep the mandatory Bash validation step after `Detect relevant paths`. Its env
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
whitespace, newline, numeric, expression-like and case-variant P values fail
detection; do not trim, lowercase, coerce, replace, or reconstruct a second
output. Pass untrusted output through env and quoted shell expansion, never
expression interpolation into shell source. Existing changes-step failure still
fails the detector whether or not a validation step subsequently runs. These
producer rejection rules apply to P; missing/empty B after transport instead
requires the admitted gate verifier to fail closed.

GitHub expression string equality ignores case. An expression comparing B
with `false` would also match `FALSE`; the old no-op condition relied on the
mandatory real detector validation to exclude that unsupported state. The
repaired job uses `always()` and does not use B in its admission expression, so
malformed or omitted transported output reaches the verifier and fails closed.

## Verifier and final guard

Retain the existing complete shell tuple verifier, env bindings, detector
success check and diagnostic behavior. Keep `id: verify` and `if: always()` on
that same step. It accepts exactly these tuples after detector success:

```text
true:success:success:success
false:skipped:skipped:skipped
```

The tuple fields are books/build/bash_compat/windows_shard_boundary, in that
order. The false tuple is the expected healthy no-op state: the gate runs, the
three workers are skipped, and the verifier succeeds. Do not weaken any
failure, cancelled, skipped, missing or malformed case currently rejected by
the verifier.

Keep this as the LAST step in the gate job:

```yaml
- name: Reject cancellation or missing book verification
  if: ${{ always() && (cancelled() || steps.verify.outcome != 'success') }}
  shell: bash
  run: exit 1
```

Neither verifier nor guard may use `continue-on-error`; the job must not use it
either. No later step can overwrite or bypass the verdict. Use the raw
`outcome`, not a conclusion adjusted by `continue-on-error`. A missing,
skipped, failed or cancelled verifier makes the guard run, even if some other
step succeeded. The guard also rejects cancellation when either valid tuple
would otherwise pass the shell verifier.

Status functions belong in the documented job/step `if` locations. In
particular, `${{ cancelled() }}` in `steps.env` is unsupported by the official
context table and runner `step-env` schema; do not manufacture an env witness
or replace it with `job.status`.

## State partition and cancellation boundary

Let D be `detect.result`, B the transported job output, and W the ordered three
worker results. The job condition is always true; all inconsistent states
reach verification if the runner is available. Cancellation is sampled only
by the last-step guard when its condition is evaluated, in addition to any
platform interruption or job termination.

| State | Gate admission | Verifier if reached | Required verdict |
| --- | --- | --- | --- |
| Any supported event, D=success, B=false, W=skipped/skipped/skipped, no cancellation at guard | Run | Pass | Guard condition is false, so guard is skipped; job succeeds |
| Any supported event, D=success, B=true, W=success/success/success, no cancellation at guard | Run | Pass | Guard condition is false, so guard is skipped; job succeeds |
| Cancellation observed by the final guard, including either valid tuple | Run | May pass a valid tuple | Guard runs and exits 1; non-success |
| D is failure/cancelled/skipped/empty/other, any B or W | Run | Fail detector check | Non-success |
| P missing/empty/noncanonical, any W | Detector validation must fail; D cannot legitimately be success | Fail detector check | Non-success through failed detector |
| D=success, B missing/empty after output omission/redaction, any W | Run | Fail tuple | Non-success despite successful producer validation |
| D=success, B nonempty noncanonical, any W | Impossible with validated P and preserved direct binding | Fail if reached | Not a supported producer/transport state |
| D=success, B=true, any W except all success | Run | Fail tuple | Non-success |
| D=success, B=false, any W except all skipped | Run | Fail tuple | Non-success |
| Any admitted state with verify outcome absent/skipped/failure/cancelled/other | Run | Not successful | Final guard refuses |

These rows partition every valid producer/transport/result combination;
malformed producer states are negative controls rather than permitted scheduler
inputs. If a fixture forges D=success together with B=`FALSE` and all workers
skipped, the shell verifier rejects it; producer validation independently
rejects uppercase P. One worker success among skipped workers is not a no-op,
and one worker skip among selected workers is not completion. Matrix job
results remain the existing GitHub aggregate; no matrix child or platform test
is removed.

Cancellation sampling is bounded to the final guard condition. On a healthy
successful verifier step, `cancelled()` is false and the guard is skipped; the
overall job succeeds. If cancellation is observed when the guard condition is
evaluated, the guard runs and exits 1. Cancellation can also prevent execution
or terminate a job before the guard; that is non-success, not a positive test.
There is a race after the final guard condition is evaluated and before GitHub
finalizes the job; this design does not cover that later race or promise to
revoke a finalized check. It does not promise to execute a guard after forced
termination, runner loss or timeout. Record actual platform conclusions
rather than claiming every cancellation must specifically produce `failure`
instead of `cancelled`.

## Local checks and hosted acceptance

Local implementation checks must execute the actual embedded validator and
verifier shell and parse both workflow job structure and event-dependent name
expression. Prove producer validation with `true`, `false`, empty/missing,
`TRUE`, `FALSE`, mixed case, whitespace, newlines, `0`, `1` and
expression/shell-looking data. Assert that the validated producer and job
output remain the same direct reference. Test both accepted verifier tuples and
replace each detector/worker field individually with
success/failure/cancelled/skipped/empty/unknown to cover every partition.
Include canonical P with D=success but B omitted/redacted to missing/empty: the
gate must run and the real tuple verifier must fail. Check verifier ID/always,
last-guard exact expression, exit 1, absence of error suppression, exact
single-gate presence and unchanged preserved workflow fields. The test must
prove the healthy false/skipped tuple admits the gate and is accepted by the
actual verifier. Do not model a skipped no-op gate as desired behavior.

Local shell/model/YAML/schema checks cannot qualify GitHub scheduling,
required-context identity or cancellation. Before declaring the check identity
repaired, retain native GitHub evidence on exact implementation head(s),
identifying workflow blob, event, run ID/attempt, source head and actual tested
merge SHA where applicable, required-context name/app, detector raw
output/validation, each worker result, gate job state, steps and final
branch-protection/check rollup observation. Never represent an absent/pending
workflow as a skipped job. No synthetic API success publication or
branch-rule mutation is allowed.

Required hosted cases are:

1. An unrelated pull request with detector success/canonical false and all
   workers skipped: the gate runner starts, the exact `Human Languages Books
   gate` context is present, verifier accepts the false/skipped tuple, and the
   final guard is skipped after verifier success and the job succeeds. Observe
   the real context/app on the exact head; a
   passing model or another head's green badge is insufficient.
2. A relevant pull request: canonical true, complete existing Ubuntu/macOS/
   Windows workload and all-books build pass, then verifier and required gate
   succeed. Workflow edits are relevant by the existing detector, so this
   case cannot stand in for case 1.
3. A dispatch observation on an arbitrary feature/PR head verifies that the
   dynamic name resolves to the push context and does not emit or satisfy the
   protected PR context. Verify the normal main-push publication and distinct
   push-context behavior before claiming event parity.
4. Bounded hosted negative fixtures for malformed producer, omitted/redacted
   transported output after successful producer validation, failed/cancelled/
   skipped selected worker, inconsistent false tuple, and missing/skipped/
   failed verifier. Required behavior is non-success. Do not disable production
   tests or change production detector values to inject fixtures.
5. Native cancellation fixtures covering cancellation before gate evaluation
   and while the verifier is executing, including the otherwise-valid false
   tuple. Record when cancellation was requested/observed and actual guard/job
   outcomes. A cancellation after final-guard evaluation does not prove the
   bounded cancellation contract. Do not cancel unrelated live runs.
6. An actual fork `pull_request` observation under existing token restrictions
   and approval policy, with the same detector/output/check identity contract;
   no `pull_request_target`, secrets, new write authority or permission change.

Use separately authorized disposable native fixtures for abnormal states;
they do not substitute for the actual required-context observation. If fork
approval, required-context behavior, dynamic event-name evaluation or another
hosted case is unavailable, report it as pending and do not claim rollout
completion. No-op runner allocation remains part of this conservative repair;
the runnerless optimization is withdrawn. This specification authorizes no
push, fixture run, cancellation or rollout.

## Ownership and source trail

Related open issues inspected on 2026-12-12: [#18010](https://github.com/adhithyan15/coding-adventures/issues/18010)
(runnerless Books jobs), [#19330](https://github.com/adhithyan15/coding-adventures/issues/19330)
(runnerless main push gates), and [#20792](https://github.com/adhithyan15/coding-adventures/issues/20792)
(broad required-PR processing target). None is closed or causally diagnosed by
this contract. The inspected CODEOWNERS has no Books workflow/spec match;
protected release-signoff/Warrant sources remain out of scope. The rejected
two-static-job prototype is not used by the final workflow; its intermediate
commits remain in this branch's history, which is now remotely advertised.
Those intermediate commits are not qualified as a hosted release. Prior
lessons about cancellation-aware required gates and PR/push context separation
still apply; this contract does not add authenticated supersession.

Official sources, inspected 2026-12-12:

- [Job conditions](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-jobs-with-conditions): skipped jobs report success for required checks; this differs from a filtered-out workflow.
- [Context availability](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#context-availability): job/step if status functions and unsupported step-env status functions; raw step outcome semantics.
- [Expressions](https://docs.github.com/en/actions/reference/workflows-and-actions/expressions): case-insensitive string equality, implicit success filter, always and cancelled behavior.
- [Job outputs](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idoutputs): job-end evaluation and secret-related output redaction/omission can leave transported B missing despite validated producer P.
- [Required status troubleshooting](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks): latest SHA/test-merge identity, skipped workflows versus skipped jobs and expected check sources.
- [Runner schema at 75697f7](https://github.com/actions/runner/blob/75697f7df6b1104a47f8109b276e38f700fd921f/src/Sdk/DTPipelines/workflow-v1.0.json): `job-if`, `step-if`, `step-env` allowed function contexts. This parser evidence does not replace hosted semantics.
