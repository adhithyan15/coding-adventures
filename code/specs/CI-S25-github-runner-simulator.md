# CI-S25: A fake GitHub Actions runner for deploy workflows

## Status

Specified and implemented in `code/packages/python/github-actions-simulator`.
The scenario suite is `code/scripts/tests/test_deploy_workflow_simulation.py`.

It was first numbered CI-S18; the Mosaic capability gate (PR #23708) claims
that number.

## Why

A deploy workflow's failure handling can only be observed on GitHub by
breaking something for real: taking the registry down, losing a runner, racing
two pushes. This spec describes a deterministic, in-process stand-in that reads
the real `.github/workflows/deploy-*.yml` files, runs their job graph, injects
faults through fakes, and checks what was published. The library never runs a
process, a network call or a git command. The scenario suite does run git and
bash, on a throwaway local repository only, to check that the fake publisher
behaves like the real one (see "The publisher").

A simulator is evidence about a model, not about GitHub. Where the model
cannot decide, the answer is `UNRESOLVED`, never a pass.

## Capabilities

The library takes workflow text as a string and receives every collaborator as
a parameter: a step executor, a clock, an artifact store, a fake `gh-pages`
remote, main's tip, a concurrency controller and (for proofs) a SAT solver. It opens no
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

Three guard shapes are recognised rather than executed. A script of `echo`
commands ending in `exit N`, with N from 1 to 255, always fails (bash takes the
status modulo 256, so `exit 256` succeeds). It is read as shell tokens, never
as text, so a `#` that comments out the `exit` is seen; only words, plain
double-quoted strings, newlines, `;` and `&&` are accepted. A script of lines
that start with `echo` or `exit`, mentions `exit`, and is not of that shape is
UNRESOLVED. The one-line
`if [ "${{ github.run_attempt }}" != "1" ]; then ...; fi` around such a script
fails from attempt 2 (in simulations only: its `${{` makes the workflow
UNRESOLVED for proofs). The "Refuse a stale re-run" script (`set -euo pipefail`,
`git ls-remote` of main, compare with `RUN_SHA`, `exit 1`) fails when main's
tip, injected as `MainBranch`, is not the run's commit. The repository form asks
`origin` and so needs the publisher checkout; the generator's form asks
`REMOTE_URL`. Any other script that mentions `run_attempt` is UNRESOLVED.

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
- A failed build step may leave a partial `dist` behind.

## Not modelled (reported as UNRESOLVED when a workflow uses them)

Matrices and `strategy`, `environment` (protection rules could block a
publish), `services`, `container`, reusable workflows, job outputs, `env`
expressions, re-running a single job, actions other than checkout, `setup-*`,
rust-toolchain, upload-artifact and download-artifact, any publisher but the
two below,
`paths-ignore` and negated path patterns, expressions beyond the grammar below,
a job with no `permissions` in a workflow with none (the repository default is
unknown), and dependents of a job with `continue-on-error`.

`npm run deploy` (Forme: the blog, root and products workflows) publishes
through repository code, not through either publisher, and is outside this
model, as are `retire-language-ladder` and the Books release job.

Not modelled and not detectable from the workflow: what a `run:` script
actually does, repository or organisation settings (branch protection,
environment rules, default token permissions), GitHub Pages' own build after
the push, runner images, caches, billing limits and how long a runner really
takes to be assigned.

### Conditions a proof may rest on

A general expression evaluator can differ from GitHub in ways not yet noticed,
so no proof depends on one. An `if:` supports a proof only when its raw YAML
value is exactly one of these, optionally inside a `${{ }}` that spans the
whole value (nothing outside it, not even a newline):

    github.ref == 'refs/heads/main'
    github.run_attempt != '1'

The list holds only texts that a proved workflow actually uses, and the test
over the real workflows fails on one that none uses. Adding a shape is a small
change with a test.

No listed shape calls a status function, so every provable condition carries
GitHub's implicit `success()`. `success()`, `failure()`, `always()`,
`cancelled()` and `!cancelled()` are simulated, never proved.

Each has a meaning written by hand (`conditions.py`). Anything else makes the
workflow UNRESOLVED. In the same way:

- a concurrency group is a literal name, optionally followed by
  `-${{ github.ref }}`; `cancel-in-progress` is a literal boolean; group names
  are compared without regard to case;
- every publishing job, and every job it waits for, has a literal `runs-on` of
  `ubuntu-latest` or `ubuntu-NN.NN` (optionally `-arm`). macOS treats
  `Code/Scripts` and `code/scripts` as one directory, and Windows uses
  PowerShell.

### Jobs a proof may rest on

The model sees a few facts per step: builds, checks, uploads, downloads,
publishes. Anything else a job does is invisible to it, so arbitrary jobs are
not reasoned about. The job that publishes and the job that uploads what it
downloads must each be, step for step, one of the sequences the real workflows
use (`shapes.py`); step keys, inputs and values are exact.

Publishing job (keys `needs`, `if`, `runs-on: ubuntu-latest`,
`permissions: {contents: write}`, `concurrency`, `timeout-minutes`, `name`):

    checkout code/scripts, re-run check (origin form), download, publisher
    re-run check (token form), download, inline publisher        (generator)

The checkout and the download are pinned to commits; the checkout takes only
`persist-credentials: false` and `sparse-checkout: code/scripts`; the one
download takes a `name` and `path: site`; the re-run check carries exactly
`if: github.run_attempt != '1'`; the publisher's command and `env` names are
exact. There is no other step, `run:` or `uses:`.

Build job (keys `needs`, `runs-on: ubuntu-latest`,
`permissions: {contents: read}` or none, `timeout-minutes`, `name`):

    checkout, setup-node, 2 installs, build, upload
    checkout, setup-node, 2 installs, build, check, upload
    checkout, setup-node, 3 installs, build, upload
    checkout, setup-node, install, build with VITE_BASE, upload
    checkout, setup-node, fixture validation, 2 installs, build, check, upload

An install step only changes into a package and runs `npm ci` or
`npm install`. Build, check and upload name one app; the upload takes exactly
its `dist`. Node versions are `20`, `20.20.2` and `22.23.5`. Some real build
jobs name `actions/checkout@v7` and `actions/setup-node@v7` by tag. Those two
tags are accepted in build jobs and other non-publishing jobs, never in a
publishing job. Every other `uses:` in a non-publishing job is pinned to a
40-character commit.

The downloaded name must be uploaded by exactly one job, which the publishing
job needs. Every other job may run what the rest of the model understands,
with no write permission and its actions pinned as above. That does not show
it cannot affect the publication: `permissions:` does not govern the runner's
artifact and cache tokens (see "What a proof still assumes"). Two artifact
names in one workflow that differ only in case are UNRESOLVED, as is any
artifact name outside ASCII (how the service compares such names is not
documented) and any job without steps. The workflow has no keys but
`name`, `on`, `permissions`, `concurrency` and `jobs`, so no `env`, `defaults`
or `run-name`.

In every workflow, whatever its shape, these are UNRESOLVED: any mention of
`secrets` other than `secrets.GITHUB_TOKEN`; the characters U+0085, U+2028 and
U+2029, which end a line for PyYAML (YAML 1.1) and not for GitHub (YAML 1.2);
and two downloads in one job whose directories are equal or nested.

A workflow outside these shapes is UNRESOLVED: nothing is proved and the
simulator's verdicts never say "held". `load_workflow(text, shapes=None)`
drops only this requirement, for tests of the encoder's own rules; its answers
say nothing about GitHub.

Seven real workflows are outside the shapes and are therefore not proved:

| Workflow | Why |
|---|---|
| `engram` | build scripts set `shell:`; uploads `public-engram`, not an app `dist` |
| `journal` | `shell:` and `working-directory`; a build in an unknown shape; uploads `public-journal` |
| `macsyma`, `unix-history` | `pull_request` trigger; a build written with `working-directory`, a shape not recognised |
| `mosaic-docs` | `pull_request` trigger; `shell:`; uploads `public-mosaic` from a Rust and Go build |
| `task-app` | `shell:`; a build in an unknown shape; uploads `public-task-app` |
| `visicalc` | `pull_request` trigger; uploads `site` |

### Where an expression may appear

GitHub replaces every `${{ }}` in a string before using it. In a script this
happens to the raw text, before the shell reads it, so an expression in a
comment or a here-document is expanded too: a commit message with a newline in
`# ${{ github.event.head_commit.message }}` ends the comment and runs. So `${{`
anywhere in any workflow makes it UNRESOLVED, except in these positions. The
rule holds with or without the job shapes.

| Position | What may sit there | Why it is safe |
|---|---|---|
| `if:` of a job or step | a listed condition, optionally wrapped | it is evaluated as an expression, never turned into shell text |
| `concurrency` group | `name-${{ github.ref }}` | names a queue; nothing runs it |
| `env` of a publisher step | `GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}` | the value is passed as an environment variable, not pasted into the script |
| `env` of the re-run check | `github.sha`, and for the generator `github.token`, `github.server_url`, `github.repository`, each in its own named variable | the same; the values are GitHub's own, not chosen by a contributor, and the script quotes them |
| `with: token` | `${{ secrets.GITHUB_TOKEN }}` | an action input, not a script |

No `run:` may contain `${{` at all: not in a command, a comment, a quoted
string or a here-document.

### Expression grammar (simulation only)

Unlisted conditions are still evaluated in simulations, where a mistake can
raise a false alarm but never a proof:

    or    := and ('||' and)*
    and   := cmp ('&&' cmp)*
    cmp   := unary (('==' | '!=') unary)?
    unary := '!' unary | atom
    atom  := status '(' ')' | 'github.ref' | 'github.run_attempt'
           | 'github.event_name' | 'string' | number | true | false
           | '(' or ')'

`!` binds tighter than `==`. Text outside `${{ }}` is not evaluated. Input is
limited to 1000 characters and 32 levels. `eval` is never used.
`run_attempt` compared with a string of digits is compared as a number, as
GitHub coerces it.

## The publisher

The publish step is recognised in two shapes only, and a script that merely
looks like a publisher makes the workflow UNRESOLVED:

- `python3 [-I] code/scripts/deploy_gh_pages.py --publish-dir D
  --destination-dir N`, with `GH_TOKEN` from `secrets.GITHUB_TOKEN`, in a job
  that made the sparse, credential-free checkout of `code/scripts`;
- the scaffold generator's inline git, pinned by the SHA-256 of its commands.

A recogniser is only as good as its idea of a line, so it uses bash's: a line
ends at `\n`, only spaces and tabs are blank, and comment lines are dropped
before continuations are joined. A `run:` script with a control character other
than tab and newline, an unusual separator, a blank or comment line after a
backslash, or a `#` on a continued line is UNRESOLVED.

Action `with:` inputs are read as the action reads them: names ignore case, a
YAML null is the empty string, values are trimmed as JavaScript trims, and an
empty value is unset. A name given twice or a value that is not a scalar is
UNRESOLVED.

In a job that publishes, these are UNRESOLVED too:

- a download, or a checkout other than the publisher's sparse one, whose target
  may touch `code/scripts` (for the inline publisher, `pages`). A second full
  checkout counts, though it fetches the same commit;
- a publisher checkout with `repository`, `ref` or `path`;
- step `env` anywhere but the publisher (which may set `GH_TOKEN` and the
  variables its command names) and the re-run check (exactly its own);
- any workflow-level or job-level `env`. The allowlist of names is empty: the
  deploy workflows and the generator's template set none.

Modelled from the script, not from its description:

1. Shallow clone of the branch tip. A missing `gh-pages` is an error for the
   script; the inline publisher creates it.
2. Copy the built files over the destination, keeping existing files, and
   commit. Nothing to commit means success with no push.
3. Push, which the fake remote accepts only as a fast-forward. At most five
   attempts; the script waits 2, 4, 8 and 16 s, the inline publisher 1 to 4 s.
4. After a failed push, fetch. If our commit is the tip, that is success. If
   the destination directory changed, fail. If only other directories changed,
   replay onto the new tip. Otherwise (or if the fetch fails) push again.

The clock and the waits are injected: the publisher is a coroutine that yields
each wait to the simulator, so backoff counts against job timeouts and
cancellation. The scenario suite runs the real script (with an injected git
runner) and the real inline shell (with a `git` shim on a child `PATH`) against
a throwaway repository and requires the same verdict, number of pushes, waits
and resulting branch as the fake, for named and seeded random fault stories.

## The shared group: what was observed

The `deploy-*.yml` workflows use one group, `gh-pages-deployment`, with
`cancel-in-progress: false` and `queue: max`. Before the job split, on `main`:

- the group held 93 `pending` and 6 `queued` deploy runs, about 99 against the
  documented 100;
- its head, Code39 run 51700048679 (created 2026-12-25 01:14Z), still had a
  `queued` job about 33 hours later, waiting for a runner;
- the 2026-12-26 04:40Z runs of ENIAC (51898049656) and Transistors
  (51898049608) failed with zero jobs.

So one job starved of a runner blocks every site, and new runs are rejected.
`timeout-minutes` does not help: the job never started. Tests reproduce the
observed shape.

A per-app group removes cross-app blocking. The price is that several apps can
then push `gh-pages` at once. The publisher replays onto the new tip, so two or
three concurrent apps all succeed, but its five attempts are not enough for
every app at once (see the table below).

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
| the publisher's clone fails | CWE-703 |
| the push is refused (403), or the network fails before or after the ref update | CWE-703 |
| a concurrent writer of another directory, or of the same one | CWE-367 |
| the fetch after a failed push fails | CWE-703 |
| a stale re-run of an older commit | CWE-362 |
| `workflow_dispatch` on a ref that is not `main` | CWE-284 |
| one app's run is slow or never ends and holds a shared group | CWE-400 |
| the queue is full: the run is rejected (documented) | CWE-400 |
| a runner is never assigned to build or deploy | CWE-400 |
| re-run all, or failed jobs, after a failed build or publish | CWE-754 |
| the platform fails a run with no jobs | CWE-703 |
| a build step tries to write with a read-only token | CWE-250 |

A fault the publisher recovers from (a lost reply, a writer elsewhere) must end
green with the site published; every other fault must end non-success.

## Invariants

| Id | Statement | Checked by |
|---|---|---|
| I1 | Only output that was built in this run for this commit is published, and checked too where the workflow has a `check-dist` step | simulation, SAT |
| I2 | Publish is all-or-nothing: no partial build output, and no run that publishes part of a site and then fails to publish the rest | simulation |
| I3 | An older commit never overwrites a newer one | simulation only (time) |
| I4 | A job with write permission runs only the publisher: the sparse credential-free checkout, the re-run check, the download and the publish | simulation, SAT |
| I5 | A failure the publisher did not recover from never ends green; a re-run publishes only after checking that its commit is main's tip, and never ends green on main with the site unpublished | simulation, SAT |
| I5r | No second attempt (all jobs or failed jobs) publishes a commit that was not main's tip when the publishing job checked | SAT |
| I6 | Every job declares `timeout-minutes` and no job outlives it | simulation only (time) |
| I7 | Only `main` content is ever published | simulation, SAT |
| I8 | One app never delays or cancels another app's deploy; a delay is reported with its length | simulation only (time) |
| I9 | A queued, dropped or failed run shows a non-success without waiting for the 35-day limit | simulation only (time) |
| I10 | No lost update: the newest publication to each destination is still on the branch | simulation; the retry loop also by SAT |

Each invariant has a negative control: a deliberately bad workflow or remote
that the simulator must report.

The re-run check looks at one moment: main may move between it and the push. It
narrows the window from days to the length of the job; the shared group, not
the check, is what keeps queued deploys apart.

### Claims that changed with the new publisher

| Before (`peaceiris/actions-gh-pages`) | Now |
|---|---|
| Publish only after build and `check-dist` | `check-dist` is asked for only where the workflow has the step. Arithmetic, ARM1, Busicom, CommonMark, electronics visualizers, Engram docs, ENIAC, Lattice docs, logic gates and transistors have none on `main`; the list is pinned by a test |
| A job with write access runs no repository code | It runs `deploy_gh_pages.py` from a sparse, credential-free checkout, and nothing else from the repository |
| A re-run never publishes | A re-run publishes only if main's tip is its commit when the publishing job checks; proved only for a check inside that job |
| A non-fast-forward push is never retried | It is retried up to five times, and replayed only if the destination is untouched |
| Every injected fault is red | Faults the publisher recovers from are green. A reply lost and followed by another writer is red although published (fails closed) |

## SAT proofs

The encoder is a pure function from a workflow model to CNF (DIMACS text).
Its free variables are, per step, "fails if it runs", "the runner is lost
during it", "the job's time runs out during it" and, when the jobs form a
single chain, "the run is cancelled during it"; plus "the ref is `main`" when
another ref can start the workflow; plus whether main's tip is this run's commit. Jobs, steps, `needs`, `if`,
`continue-on-error`, permissions, artifacts and the publish directory are
gates over those variables. Timeout and runner loss are per step because where
they strike decides what was already published. As in the simulator, a
time-out leaves the job `cancelled` and a lost runner leaves it `failure`, even on a `continue-on-error` step.

For I1, I4, I5, I5r and I7 the encoder asserts the negation. A "proved" answer
covers exactly what its note lists:

- I1, I5, I7: one run on its first attempt, with any combination of the four
  step events above (cancellation only for a chain of jobs) and, where it can
  differ, the ref. Not covered: empty build output, artifact-service and
  remote faults, waiting and queueing, interaction between runs.
- I5r: a second attempt, after main may have moved. Proved only when every
  publish step has the re-run check before it **in its own job**. The circuit
  runs every job again ("Re-run all jobs"). "Re-run failed jobs" runs only the
  failed job and its dependents, so a check elsewhere would be skipped; a
  check in the publishing job runs whenever that job does, which is why both
  kinds of re-run are covered. Otherwise the answer is `unresolved` (or a
  counterexample). "Re-run this job" behaves as failed jobs does; a tip that
  moves between the check and the push is not covered.
- I4: a static statement about the permissions and steps of **every** job,
  including jobs that only a re-run would run.

Before I1, I7 or I5r is reported proved, the solver must also find a run in which
something is published. Otherwise the answer is `unresolved` with the note
"vacuous: publish unreachable". Every SAT model is replayed as a concrete fault
injection, and a disagreement between solver and simulator is an error. On
small graphs, exhaustive enumeration in the simulator must agree with the
solver, and a mutation harness breaks the implicit `success()` rules one at a
time and requires that some comparison notices.

The build and the output check are recognised only in the shapes the deploy
checker requires. A script that mentions either in any other shape, a custom
`shell:`, or `defaults.run.shell`/`working-directory` makes the workflow
`unresolved`.

The model keeps one build output per job and believes the check covers it, so
only the plain shape is ever proved. The workflow is `unresolved`, in the
prover and in the simulator's verdicts, when a job

- uploads anything but exactly the `dist` of the one app it builds or checks;
- runs any script after the check other than a recognised guard or publisher,
  including a package build;
- builds or checks more than one app; or
- downloads an artifact after the check into that `dist`, a parent or a child
  of it, or a path outside the workspace;
- publishes something that is neither that `dist` nor a downloaded directory.

#### What a proof still assumes

Nothing here checks any of these:

- the build writes only its app's `dist`, `check-dist` inspects all of it, and
  no action, or process left running by an earlier step, changes it afterwards;
- a downloaded directory holds only the artifact, and the actions do what
  their documentation says;
- no code or action in **any** job of the run tampers with artifacts or caches
  through the runner's own tokens, which `permissions:` does not govern;
- `code/scripts/deploy_gh_pages.py` and `check-dist`, as they are at the run's
  commit, behave as modelled; the workflow proof does not read their contents;
- GitHub behaves as its documentation says, and the runner image is sound.

The solver is injected: `solve(cnf)` returns `Sat(model)`, `Unsat()` or
`Unknown(reason)`. `cdcl.CdclSolver` adapts `coding-adventures-sat-solver`.
`Unknown` is not a proof, and neither is a `SatError` (including
`SolverPoisoned`), which the adapter reports as `Unknown`. Every query gets a
fresh solver and budgets for conflicts, decisions and propagation steps. A
workflow with more than 128 upload, download and publish steps is unresolved.
Each proof first asks for a model of the circuit alone; if there is none the encoding is vacuous, which is an error. A
brute-force solver remains in the tests only, as a second opinion.

### The retry loop

`publish_sat` unrolls the five pushes into a circuit over every server
behaviour (a writer elsewhere or in our directory, 403, loss before or after
the ref update, a writer after the push, a failed fetch, and a failed clone)
and proves:

- green means published;
- our directory is never overwritten after another deploy changed it;
- red although published happens only after a lost reply;
- our commit lands at most once;
- writers of other directories alone never make it fail.

The same equations on booleans are compared with the fake publisher for every
two-push history and for random five-push histories, and a deliberately broken
loop must yield a counterexample.

For I1, I5 and I7, jobs that cannot run on attempt 1 and that nothing needs are
left out of the circuit. I4 keeps them.

### Fail-closed dependencies

The scenario suite needs PyYAML, git and bash. Without PyYAML the import fails
and the command exits 1. The conformance tests are skipped where git or bash is
missing or the system is not POSIX; the CI job that runs the suite has both.

## Which workflows are covered

- Modelled whole: arithmetic, arm1-web, busicom, code39, commonmark, crypto,
  electronics-visualizers, engram-docs, eniac, lattice-docs, logic-gates,
  ml-learning, nib-web, transistors, and the scaffold generator's template.
- UNRESOLVED, neither proved nor run by the scenarios: engram, journal,
  macsyma, mosaic-docs, task-app, unix-history, visicalc (see "Jobs a proof may
  rest on").
- Not modelled: human-languages-books (release job, job outputs), and the Forme
  workflows blog, root and products.

A test fails if a workflow that calls the publisher is in none of these lists.

## Three designs for the concurrency group

A: one shared workflow-level group with `queue: max` (today). B: a per-app
workflow-level group without `queue`, plus a job-level `gh-pages-publish` group
without `queue`. C: the per-app group only. "B-queued" is B with `queue: max`
on the publish group. Each cell lists what the simulator found broken.

| Story | A | B | B-queued | C |
|---|---|---|---|---|
| same app, order not kept | I3 | none | none | none |
| two or three apps at once | I8 (waits) | I8 (waits) | I8 (waits) | none |
| build never gets a runner | I8, I9: every app blocked | I9: that app only | I9: that app only | I9: that app only |
| deploy never gets a runner | I8, I9: every app blocked | I8, I9: every publish blocked | I8, I9: every publish blocked | I9: that app only |
| one commit triggers all fourteen modelled deploys: published | 14 | 3 | 14 | 10 (four red) |

The B and B-queued deploy-starvation cells rest on an assumption the docs do not
settle (a job waiting for a runner holds its group). The last row depends on
how close together the fourteen pushes land.

B-queued keeps a starved build to one app and loses nothing. Its weak point is a
deploy job that never gets a runner. The choice is the repository owner's.

## Known gaps in the workflows

The scenario suite records each gap it finds as an expected failure or an
asserted violation, naming the gap. Fixing a workflow fails the suite until the
marker is removed.

On the modelled workflows I1, I4, I5, I5r and I7 are proved, and stale re-runs
and dispatches from a branch are refused. What remains:

- `queue: max` does not guarantee order, so an older commit can publish last
  (I3).
- The shared group makes apps wait for each other (I8), and a queued run can
  stay pending for up to 35 days (I9).
- The generated workflow, and `deploy-macsyma`, `deploy-unix-history` and
  `deploy-visicalc`, queue only the deploy job. A slow older build can then
  publish after a newer one (I3). Simulation shows this for the generated
  template only; the three workflows share its structure, by inspection. It
  has not been observed.
