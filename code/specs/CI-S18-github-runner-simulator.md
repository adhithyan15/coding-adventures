# CI-S18: A fake GitHub Actions runner for deploy workflows

## Status

Specified and implemented in `code/packages/python/github-actions-simulator`.
The scenario suite is `code/scripts/tests/test_deploy_workflow_simulation.py`.

## Why

A deploy workflow's failure handling can only be observed on GitHub by
breaking something for real: taking the registry down, losing a runner, racing
two pushes. This spec describes a deterministic, in-process stand-in that reads
the real `.github/workflows/deploy-*.yml` files, runs their job graph, injects
faults through fakes, and checks what was published. No process, network or
git command is ever run.

A simulator is evidence about a model, not about GitHub. Where the model
cannot decide, the answer is `UNRESOLVED`, never a pass.

## Capabilities

The library takes workflow text as a string and receives every collaborator as
a parameter: a step executor, a clock, an artifact store, a fake `gh-pages`
remote, a concurrency controller and (for proofs) a SAT solver. It opens no
files, starts no processes and reads no environment. Its
`required_capabilities.json` declares none.

## Modelled semantics

Section names refer to the GitHub Actions documentation at docs.github.com.
docs.github.com was not reachable from the build environment. The concurrency
rows were checked against the page sources in the public `github/docs`
repository. **The other rows were written from the author's knowledge and have
not been re-verified.**

| Behaviour | Documentation section |
|---|---|
| `needs`: a failed or skipped job skips its dependents unless their `if` says otherwise; `success()` looks at all ancestors | Workflow syntax, `jobs.<job_id>.needs`; Expressions, "Status check functions" |
| `success()`, `failure()`, `always()`, `cancelled()`; an `if` without a status function gets an implicit `success() &&` | Expressions, "Status check functions" |
| Step `continue-on-error`: a failed step's conclusion becomes success | Contexts, `steps.<id>.conclusion`; Workflow syntax, `steps[*].continue-on-error` |
| Job `continue-on-error`: the job failing does not fail the run | Workflow syntax, `jobs.<job_id>.continue-on-error` |
| `timeout-minutes`, default 360, after which the job is cancelled | Workflow syntax, `jobs.<job_id>.timeout-minutes` |
| `permissions`: job level replaces workflow level entirely; unlisted scopes are none | Workflow syntax, `permissions` and `jobs.<job_id>.permissions` |
| `concurrency`: by default only one run is pending per group and a newer one cancels it; `cancel-in-progress` | Concepts, "Concurrency" |
| `queue: max`: queued runs wait and "execute in order"; "up to 100 jobs or workflow runs can be queued per concurrency group"; "Runs beyond this limit will be rejected." | Concepts, "Concurrency"; Reference, "Actions limits", "Concurrency group queue" |
| Artifacts are scoped to the run; a second upload of a name fails unless `overwrite`; expired artifacts cannot be downloaded | "Storing and sharing data from a workflow"; `upload-artifact` / `download-artifact` READMEs |
| Re-running failed jobs reruns them and their dependents at the same commit and ref, with the same run's artifacts | "Re-running workflows and jobs" |
| `push` with `branches` and `paths` filters; `workflow_dispatch` runs on whichever ref is chosen | "Events that trigger workflows", `push` and `workflow_dispatch` |

### Assumptions the documentation does not settle

- How a run rejected by a full queue concludes. The fake assumes `failure`,
  and the run is reported UNRESOLVED.
- The I3 result depends on the documented start order, so the fake takes the
  order as a parameter to show what breaks without it.
- A second upload of the same artifact name fails across attempts of one run.
- A `peaceiris/actions-gh-pages` push that is not a fast-forward fails the step
  and is not retried.
- A failed build step may leave a partial `dist` behind.

## Not modelled (reported as UNRESOLVED when a workflow uses them)

Matrices and `strategy`, `environment` (protection rules could block a
publish), `services`, `container`, reusable workflows, job outputs, `env`
expressions, job-level `concurrency`, actions other than checkout, `setup-*`,
rust-toolchain, upload-artifact, download-artifact and actions-gh-pages,
`paths-ignore` and negated path patterns, expressions beyond the grammar below,
a job with no `permissions` in a workflow with none (the repository default is
unknown), and dependents of a job with `continue-on-error`.

Not modelled and not detectable from the workflow: what a `run:` script
actually does, repository or organisation settings (branch protection,
environment rules, default token permissions), GitHub Pages' own build after
the push, runner images, caches, billing limits and queue starvation.

### Expression grammar

    or    := and ('||' and)*
    and   := unary ('&&' unary)*
    unary := '!' unary | cmp
    cmp   := atom (('==' | '!=') atom)?
    atom  := status '(' ')' | 'github.ref' | 'string' | true | false | '(' or ')'

Input is limited to 1000 characters and 32 levels. `eval` is never used.

## The shared group: what was observed

Twenty `deploy-*.yml` workflows use one group, `gh-pages-deployment`, with
`cancel-in-progress: false` and `queue: max`. On `main`:

- ENIAC deploy runs from 2026-12-25 07:49Z, 12:33Z and 21:07Z were still
  `pending`.
- The 2026-12-26 04:40Z runs of ENIAC (51898049656) and Transistors
  (51898049608) failed with zero jobs and the message "likely failed because
  of a workflow file issue". The ENIAC file was unchanged since 2026-11-17 and
  had succeeded on 12-12 and 12-17.

The cause is **not established**. A saturated queue is one hypothesis; the
documentation says excess runs are rejected but not how that appears, and
three pending runs of one workflow do not show the group held 100. The
simulator therefore reproduces the observation as a fault of its own, "the
platform fails a run with no jobs", and marks the full-queue outcome
UNRESOLVED.

A per-app group removes cross-app blocking. The price is that two apps can then
push `gh-pages` at once. `peaceiris/actions-gh-pages` at the pinned commit
runs one `git push origin <branch>` (`src/git-utils.ts`), with no retry, pull
or rebase, and `action.yml` documents no input for any. The loser fails with a
non-fast-forward rejection and has to be re-run.

## Fault catalogue

| Fault | Class |
|---|---|
| `npm ci` fails: registry down, or lock drift | CWE-703 |
| build, `check-dist`, upload or any other step fails | CWE-754 |
| a step hangs until the job timeout | CWE-400 |
| runner lost mid-job | CWE-703 |
| run cancelled by hand or by concurrency | CWE-703 |
| two runs race to publish; the older finishes last | CWE-362 |
| artifact missing, empty, name taken, or expired before a re-run | CWE-754 |
| push rejected as non-fast-forward | CWE-367 |
| token gets 403; network fails before or after the ref update | CWE-703 |
| `workflow_dispatch` on a ref that is not `main` | CWE-284 |
| one app's run is slow or never ends and holds a shared group | CWE-400 |
| the queue is full | CWE-400 |
| the platform fails a run with no jobs | CWE-703 |
| a build step tries to write with a read-only token | CWE-250 |

## Invariants

| Id | Statement | Checked by |
|---|---|---|
| I1 | Nothing is published unless build and `check-dist` succeeded in the same run, for the same commit | simulation, SAT |
| I2 | Publish is all-or-nothing: no partial build output, and no run that publishes part of a site and then fails to publish the rest | simulation |
| I3 | An older commit never overwrites a newer one | simulation only (time) |
| I4 | A job that checks out or runs repository code never holds write permission | simulation, SAT |
| I5 | Every injected failure ends in a non-success run conclusion | simulation, SAT |
| I6 | Every job declares `timeout-minutes` (the 360-minute default is not a chosen bound) and no job outlives it | simulation only (time) |
| I7 | Only `main` content is ever published | simulation, SAT |
| I8 | One app's stuck or slow deploy does not keep another app from deploying | simulation only (time) |
| I9 | A run the platform queues, drops or fails ends with a visible non-success, never as silent loss | simulation only (time) |

Each invariant has a negative control: a deliberately bad workflow that the
simulator must report.

## SAT proofs

The encoder is a pure function from a workflow model to CNF (DIMACS text).
Its free variables are, per step, "this step fails if it runs" and, when the
jobs form a single chain, "the run is cancelled during this step"; plus "the
ref is `main`" when `workflow_dispatch` is present. Jobs, steps, `needs`,
`if`, `continue-on-error`, permissions, artifacts and the publish directory are
gates over those variables.

For I1, I4, I5 and I7 the encoder asserts the negation. UNSAT proves the
invariant over every combination of the encoded faults; it says nothing about
timeouts, runner loss, remote or artifact-service faults, or interleaving
between runs. Every SAT model is replayed as a concrete fault injection, and a
disagreement between solver and simulator is an error. On small graphs,
exhaustive enumeration in the simulator must agree with the solver.

The solver is injected: `solve(cnf)` returns `Sat(model)` or `Unsat()`.
`coding-adventures-sat-solver` is to be wired in once it is available.

## Known gaps in the workflows

The scenario suite records each gap it finds as an expected failure, naming the
gap. Fixing a workflow makes the test pass, which fails the run until the
marker is removed.
