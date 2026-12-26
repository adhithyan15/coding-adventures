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
| `concurrency`, workflow or job level: at most one member of a group runs; by default at most one is pending and a newer one cancels it; `cancel-in-progress`; names ignore case | `data/reusables/actions/actions-group-concurrency.md`, `section-using-concurrency-jobs.md` |
| `queue: max`: "Up to 100 jobs or workflow runs can be `pending`"; FIFO "according to the time each one started waiting", and "ordering is not guaranteed"; with `cancel-in-progress: true` a "workflow validation error" | `actions-group-concurrency.md` |
| A run is cancelled after 35 days, including "time spent on waiting and approval"; no queue-time limit is listed for GitHub-hosted runners, and `timeout-minutes` limits execution only | Reference, "Actions limits" (`content/actions/reference/limits.md`) |
| Artifacts are scoped to the run; a second upload of a name fails unless `overwrite`; expired artifacts cannot be downloaded | "Storing and sharing data from a workflow"; `upload-artifact` / `download-artifact` READMEs |
| Re-runs: see "Re-runs" below | `content/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs.md`, `reference/workflows-and-actions/contexts.md` |
| `push` with `branches` and `paths` filters; `workflow_dispatch` runs on whichever ref is chosen | "Events that trigger workflows", `push` and `workflow_dispatch` |

### Re-runs

Documented: "Re-run failed jobs" also re-runs the jobs that depend on them;
"jobs that aren't included keep their outputs from the previous attempt"; a
re-run uses the same `GITHUB_SHA` and `GITHUB_REF`; it is possible "up to 30
days after its initial run", at most 50 times. `github.run_attempt` "begins at
1 for the workflow run's first attempt, and increments with each re-run".

So every job that executes in attempt 2 sees 2. "Re-run all jobs" executes
every job again; a job kept by "Re-run failed jobs" does not execute, and keeps
its result.

UNRESOLVED (the trace says so when one matters):

- whether "Re-run failed jobs" re-evaluates a skipped job that depends on
  nothing that failed, such as a `refuse-rerun` job. The fake takes
  `rerun_skipped`, and the scenarios try both;
- whether "failed jobs" includes cancelled ones (assumed yes);
- whether a re-run may upload an artifact name an earlier attempt used. The
  fake takes `rerun_replaces`, and the scenarios try both.

Re-running one chosen job is documented but not modelled.

Two guard shapes are recognised rather than executed: a script of `echo` lines
ending in `exit N` always fails; the one-line
`if [ "${{ github.run_attempt }}" != "1" ]; then ...; exit N; fi` fails from
attempt 2. Any other script that mentions `run_attempt` is UNRESOLVED.

### Waiting for a runner

A job takes its job-level group, then waits for a runner, then runs. Only the
run is timed. A "runner never assigned" fault leaves the job queued until the
35-day limit cancels the run. The docs do not say whether a job waiting for a
runner holds its concurrency group; the fake assumes it does and says
UNRESOLVED when that decides something.

### Other points the documentation does not settle

- The queue limit's outcome: the concurrency page says excess runs "are
  canceled", the limits page "will be rejected", and the observed runs
  concluded as failed with no jobs (the default here). All are non-success.
- Whether the running member counts toward the 100. The text says 100
  `pending`; the limit is a parameter of the fake.
- What job-level `cancel-in-progress` cancels, and a job sharing its group
  with its own workflow: both UNRESOLVED.
- A `peaceiris/actions-gh-pages` push that is not a fast-forward fails the step
  and is not retried.
- A failed build step may leave a partial `dist` behind.

## Not modelled (reported as UNRESOLVED when a workflow uses them)

Matrices and `strategy`, `environment` (protection rules could block a
publish), `services`, `container`, reusable workflows, job outputs, `env`
expressions, re-running a single job, actions other than checkout, `setup-*`,
rust-toolchain, upload-artifact, download-artifact and actions-gh-pages,
`paths-ignore` and negated path patterns, expressions beyond the grammar below,
a job with no `permissions` in a workflow with none (the repository default is
unknown), and dependents of a job with `continue-on-error`.

Not modelled and not detectable from the workflow: what a `run:` script
actually does, repository or organisation settings (branch protection,
environment rules, default token permissions), GitHub Pages' own build after
the push, runner images, caches, billing limits and how long a runner really
takes to be assigned.

### Expression grammar

    or    := and ('||' and)*
    and   := unary ('&&' unary)*
    unary := '!' unary | cmp
    cmp   := atom (('==' | '!=') atom)?
    atom  := status '(' ')' | 'github.ref' | 'github.run_attempt' | 'string'
           | number | true | false | '(' or ')'

Input is limited to 1000 characters and 32 levels. `eval` is never used.

## The shared group: what was observed

Twenty `deploy-*.yml` workflows use one group, `gh-pages-deployment`, with
`cancel-in-progress: false` and `queue: max`. On `main`:

- the group held 93 `pending` and 6 `queued` deploy runs, about 99 against the
  documented 100;
- its head, Code39 run 51700048679 (created 2026-12-25 01:14Z), still had a
  `queued` job about 33 hours later, waiting for a runner;
- the 2026-12-26 04:40Z runs of ENIAC (51898049656) and Transistors
  (51898049608) failed with zero jobs.

So one job starved of a runner blocks every site, and new runs are rejected.
`timeout-minutes` does not help: the job never started. A test reproduces 99
pending and one rejected, using a limit of 99 pending (the reading in which the
head also counts).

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
| the queue is full: the run is rejected (documented) | CWE-400 |
| a runner is never assigned to build or publish | CWE-400 |
| re-run all, or failed jobs, after a failed build or publish | CWE-754 |
| the platform fails a run with no jobs | CWE-703 |
| a build step tries to write with a read-only token | CWE-250 |

## Invariants

| Id | Statement | Checked by |
|---|---|---|
| I1 | Nothing is published unless build and `check-dist` succeeded in the same run, for the same commit | simulation, SAT |
| I2 | Publish is all-or-nothing: no partial build output, and no run that publishes part of a site and then fails to publish the rest | simulation |
| I3 | An older commit never overwrites a newer one | simulation only (time) |
| I4 | A job that checks out or runs repository code never holds write permission | simulation, SAT |
| I5 | Every injected failure ends in a non-success conclusion; a re-run never publishes, and never ends green without publishing | simulation, SAT |
| I6 | Every job declares `timeout-minutes` (the 360-minute default is not a chosen bound) and no job outlives it | simulation only (time) |
| I7 | Only `main` content is ever published | simulation, SAT |
| I8 | One app never delays or cancels another app's deploy; a delay is reported with its length | simulation only (time) |
| I9 | A queued, dropped or failed run shows a non-success without waiting for the 35-day limit | simulation only (time) |

Each invariant has a negative control: a deliberately bad workflow that the
simulator must report.

## SAT proofs

The encoder is a pure function from a workflow model to CNF (DIMACS text).
Its free variables are, per step, "fails if it runs", "the runner is lost
during it", "the job's time runs out during it" and, when the jobs form a
single chain, "the run is cancelled during it"; plus "the ref is `main`" when
another ref can start the workflow. Jobs, steps, `needs`, `if`,
`continue-on-error`, permissions, artifacts and the publish directory are
gates over those variables. Timeout and runner loss are per step because where
they strike decides what was already published and what an `always()` step
still does. As in the simulator, a time-out leaves the job `cancelled` and a
lost runner leaves it `failure`, even on a `continue-on-error` step.

For I1, I4, I5 and I7 the encoder asserts the negation. A "proved" answer
covers exactly what its note lists:

- I1, I5, I7: one run on its first attempt, with any combination of the four
  step events above (cancellation only for a chain of jobs) and, where it can
  differ, the ref. Not covered: empty build output, artifact-service and
  remote faults, waiting and queueing, interaction between runs.
- I4: a static statement about the permissions and steps of **every** job,
  including jobs that only a re-run would run.

Before I1 or I7 is reported proved, the solver must also find a run in which
something is published. Otherwise the answer is `unresolved` with the note
"vacuous: publish unreachable". Every SAT model is replayed as a concrete fault
injection, and a disagreement between solver and simulator is an error. On
small graphs, exhaustive enumeration in the simulator must agree with the
solver, and a mutation harness breaks the status-function rules one at a time
and requires that some comparison notices.

The build and the output check are recognised only in the shapes the deploy
checker requires. A script that mentions either in any other shape, a custom
`shell:`, or `defaults.run.shell`/`working-directory` makes the workflow
`unresolved`.

The model keeps one build output per job and believes the check covers it, so
only the plain shape is ever proved. The workflow is `unresolved`, in the
prover and in the simulator's verdicts, when a job

- uploads anything but exactly the `dist` of the one app it builds or checks;
- runs any script after the check other than a recognised guard, including a
  package build;
- builds or checks more than one app; or
- downloads an artifact after the check into that `dist`, a parent or a child
  of it, or a path outside the workspace;
- publishes something that is neither that `dist` nor a downloaded directory.

What a proof still assumes, and nothing here checks: the build writes only its
app's `dist`; `check-dist` inspects all of it; no action, and no process left
running by an earlier step, changes it afterwards; a downloaded directory
holds only the artifact; and the actions do what their documentation says.

The solver is injected: `solve(cnf)` returns `Sat(model)`, `Unsat()` or
`Unknown(reason)`. `cdcl.CdclSolver` adapts `coding-adventures-sat-solver`.
`Unknown` is not a proof, and neither is a `SatError` (including
`SolverPoisoned`), which the adapter reports as `Unknown`. Every query gets a
fresh solver and a conflict budget. Each proof first asks for a model of the circuit
alone; if there is none the encoding is vacuous, which is an error. A
brute-force solver remains in the tests only, as a second opinion.

For I1, I5 and I7, jobs that cannot run on attempt 1 and that nothing needs are
left out of the circuit. I4 keeps them.

### Fail-closed dependencies

The scenario suite needs PyYAML. Without it the import fails and the command
exits 1; it never skips and reports success.

## Three designs for the concurrency group

A: one shared workflow-level group with `queue: max` (today). B: a per-app
workflow-level group without `queue`, plus a job-level `gh-pages-deployment` group
without `queue`. C: the per-app group only. "B-queued" is B with `queue: max`
on the publish group. Each cell lists what the simulator found broken.

| Story | A | B | B-queued | C |
|---|---|---|---|---|
| same app, order not kept | I3 | none | none | none |
| two or three apps at once | I8 (waits) | I8 (waits; a third cancels the second) | I8 (waits) | losers of the push race go red |
| build never gets a runner | I8, I9: every app blocked | I9: that app only | I9: that app only | I9: that app only |
| publish never gets a runner | I8, I9: every app blocked | I8, I9: every publish blocked | I8, I9: every publish blocked | I9: that app only |
| one commit triggers all nine split deploys: published | 9 | 3 | 9 | 2 |

In the last row ML Learning, which has one more job, publishes later than the
other eight, so it is one of the survivors under B and C.

I5 held everywhere: a lost or cancelled publish was never green. The B and
B-queued publish-starvation rows rest on an assumption the docs do not settle
(a job waiting for a runner holds its group).

**Decision (the repository owner's): B-queued.** `queue` is documented for
job-level groups: `jobs.<job_id>.concurrency` is defined by
`section-using-concurrency-jobs.md`, which includes
`actions-group-concurrency.md`, where `queue` applies to "jobs or workflow
runs". No job-level example there uses it.

The nine split workflows and the generator template use it. The workflow group
is `deploy-<app>`, from the file name, and the checker requires it exactly.

### One lock for every writer of gh-pages

The publish job's group is `gh-pages-deployment`, the name the unsplit
workflows use at workflow level and the other deploys use on a job. GitHub
documents the scope as the repository, across jobs and workflows alike: "if
another job or workflow using the same concurrency group in the repository is
in progress, the queued job or workflow will be `pending`"
(`data/reusables/actions/actions-group-concurrency.md`), and names are case
insensitive. So the split publishes and the other writers take turns.

The cost, which the scenarios record:

- An exempt workflow holds the lock for its whole run, build included. A slow
  or starved exempt build delays every split publish.

The deploy checker holds every workflow to this: whoever takes the lock sets
`queue: max` and `cancel-in-progress: false`, and no workflow uses another's
`deploy-` group.

### Rollout: drain the old queue first

A run already waiting in `gh-pages-deployment` builds its own commit. The new
publish jobs queue behind it, but GitHub says first-in-first-out "ordering is
not guaranteed", and a newer run that published first would be overwritten by
the old one. So the change lands only when
`python3 code/scripts/deploy_queue_drained.py <owner>/<repo>` exits 0. It reads
the API through `gh`; anything it cannot read counts as not drained.

The pull request must **not** use auto-merge. Update `main`, run
`python3 code/scripts/deploy_queue_drained.py adhithyan15/coding-adventures`
immediately before merging by hand, and merge nothing else in between.

A newer run of an app replaces its pending run even when the newer one is a
branch dispatch or a re-run, which publishes nothing. The pushed commit then
waits for another run. It shows as cancelled, never green.

## Known gaps in the workflows

The scenario suite records each gap it finds as an expected failure, naming the
gap. Fixing a workflow makes the test pass, which fails the run until the
marker is removed.

With per-app groups, I1, I4, I5 and I7 are proved, and I2, I3 and I6 and I8
for another app's build hold in simulation. What remains: I9 behind a stuck run
of the same app; publishes taking turns (I8, briefly); and a publish job that
never gets a runner, which blocks every publish. Until the exempt workflows are
split, their builds also hold up every split publish.
