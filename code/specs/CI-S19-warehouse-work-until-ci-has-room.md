# CI-S19 — Warehouse work until CI has room

Status: phase 1 (convention, followed by hand). Phase 2 is a script.
Related: CI-S16 (no monkey patching), CI-S18 (local checks with
reconciliation on main, not new global checks).

## 1. Why

This repository runs GitHub Actions on the free plan. That means a fixed,
small pool of runners shared by every person and every agent. The queue of
waiting workflow runs is rarely below about 50. The owner does not expect
that to change soon.

Each pull request, and each push to a pull request's branch, starts many
runs: the build is sharded per operating system and fans out to every
package the change touches. If an agent opens a PR the moment its work is
done, four things go wrong:

1. **Everyone waits longer.** Every extra run sits in the queue ahead of
   other people's runs.
2. **Runs are wasted.** A PR opened on a stale base, or before the fix it
   depends on, burns runners on a failure everyone already knows about.
3. **Work stalls.** An agent that waits for CI before starting its next
   task does nothing for hours.
4. **CI pushes back.** When the queue is deep, GitHub stops starting new
   jobs. More PRs then make the stall longer for everybody.

The fix comes from noticing what is free and what is not:

| Action | Starts CI? | Why |
|---|---|---|
| `git commit` | no | local |
| `git push` of a branch with no PR | **no** | every `push:` trigger is limited to `main` (§4.1) |
| opening a PR | yes | `pull_request` triggers |
| pushing to a branch that has an open PR | yes | `pull_request` `synchronize` |
| merging to `main` | yes | `push` to `main` |

So finished work is **warehoused**:
- committed;
- verified locally;
- pushed as a branch, for durability;
- kept off the CI queue until there is room.

It is **released**, which means it becomes a PR, only when the queue is
below its limit. Releases go in FIFO order, oldest base first. Meanwhile
the agent keeps working on new branches stacked on top of what it
warehoused. The only local limit is disk space.

## 2. Terms

- **Warehoused branch.** A branch whose work is complete for one PR. It is
  committed, verified (§5) and pushed to `origin`, and it has **no open
  PR**. Everything needed to open the PR is in git: the code, tests,
  changelog shard, spec change and the release metadata (§3).
- **Stacked branch.** A warehoused branch built on another warehoused
  branch rather than on `main`. That other branch is its **base**.
- **Release.** Turning a warehoused branch into a PR:
  1. bring it onto the current `main` (§6.2);
  2. re-verify it;
  3. push it;
  4. open the PR;
  5. enable squash auto-merge.
- **Queue depth.** The repository-wide number of workflow runs with status
  `queued`, from `GET /repos/{owner}/{repo}/actions/runs?status=queued`.
  Runs queued for more than 24 hours are **zombies**: they hold no runner
  and are left out of the count.
- **Room.** The queue depth is **at most 49**. The owner's rule
  (2026-12-26) is that CI never drops below about 50, so any number under
  50 means there is room.
- **In flight.** One agent's own open PRs whose current head still has CI
  runs queued or running.

## 3. The ledger is git

A warehouse that lives only in one agent's scratch files dies with its
container. The durable record is therefore the branches themselves.

- **W1. Push every warehoused branch.** As soon as a branch is verified,
  push it to `origin` without opening a PR. This costs no CI (§4.1). It
  also survives the loss of the container or disk, and any agent can pick
  it up.
- **W2. A warehoused branch describes itself, and opts in.** A branch is
  warehoused only if its own commits carry a `Warehouse-Title` trailer.
  Without one it is somebody's work in progress: it is never picked and
  never released. Its own commits carry git
  trailers, read with `git interpret-trailers --parse`. A trailer may sit
  on any of them, and when two of them carry the same key, the later
  commit's value wins. So a branch can correct its own release metadata
  with a new commit, without rewriting history.

  | Trailer | Meaning |
  |---|---|
  | `Warehouse-Title: <PR title>` | **required**: marks the branch as warehoused, and is the PR title at release |
  | `Warehouse-After: #<PR> \| <branch>` | release only after this has merged; repeatable |
  | `Warehouse-Base: <full sha>` | for a stacked branch: the base tip it was built on, needed to replay it after a squash merge (§6.2) |
  | `Warehouse-Closes: #<issue>` | issues the PR closes |

  Git reads trailers only from a message's **last paragraph**. Keep the
  `Warehouse-*` lines in the same block as any attribution lines, with no
  blank line between them. A `Warehouse-*` line anywhere else is ignored by
  git, so the script blocks such a branch until a later commit states the
  same key and value correctly.

  A branch's **own commits** are `origin/main..<branch>`, less everything
  reachable from its base (see "Stacks" below). Without that exclusion a
  stacked branch would inherit its base's title, dependencies and age.

  The PR body comes from the branch's own commit messages, oldest first:
  `git log --reverse --format=%B origin/main..<branch>`. So commit
  messages must already explain what changed and why. CLAUDE.md asks for
  that anyway. Merge commits are left out of the body, and so are the
  `Warehouse-*` trailers; `Warehouse-Closes` becomes `Closes #n` lines at
  the end.
- **W3. Warehoused branches are the titled agent branches with no PR.**
  An agent finds them by listing `refs/remotes/origin/claude/*` (or its
  own prefix), keeping the branches that have a `Warehouse-Title` (W2), and
  dropping each branch that has a PR, open or merged
  (`GET /repos/{o}/{r}/pulls?head=<owner>:<branch>&state=all`). There is
  no separate list to keep in sync. This also follows CLAUDE.md rule 9: a
  shared markdown table would conflict exactly like the old `lessons.md`.
  `list --all` also shows the untitled branches, without asking GitHub
  whether they have a PR, marked "not
  warehoused", so unfinished work stays discoverable.

  **Stacks.** A branch's base is decided in this order:

  1. **Explicit.** `Warehouse-Base: <full sha>` names it.
     `Warehouse-Base: none` says there is none. Either one always wins.
  2. **Implicit.** Otherwise, another branch under the prefix is the base
     if its tip is a proper ancestor of this branch's tip and is not on
     `origin/main`. It need not have a title or lack a PR. When several
     qualify, the closest one (most commits of its own) is the base.

  With an implicit base, the branch's own commits exclude the base's, and it
  is not releasable until the base branch has a PR merged into `main`.
  Because a base's trailers are inherited through git history, a
  `Warehouse-Base` counts as this branch's own only if it is on a commit
  above the implicit base.

  Implicit detection is a safety net, not a ledger. It is lost as soon as
  the base branch gains a commit the upper branch lacks (a fix, or merging
  `main` into it before release). So **record `Warehouse-Base` whenever you
  stack.**

  **Shared commits block.** Where the script cannot tell which branch a
  commit belongs to, it does not guess. A branch is not releasable while
  its own commits (those not on `origin/main`, less its base's) include a
  commit that another branch under the prefix also has, unless that other
  branch is stacked on this one. It is stacked on this one when this
  branch's tip is a proper ancestor of its tip, or its base is one of this
  branch's commits and nothing above that base is shared.

  | The other branch | Reason and remedy | Does `Warehouse-Base: none` clear it? |
  |---|---|---|
  | has no PR, or only PRs closed without merging | shares N unmerged commits with `<branch>`; record `Warehouse-Base: <sha>` or `Warehouse-Base: none` | yes |
  | has an open PR | the same, naming the PR; wait for it, or record it as the base | no |
  | has a PR merged into `main` | carries N commits of `<branch>`, merged as PR #M; replay onto `origin/main` (O4) | no |

  The last case holds even if the other branch is stacked on this one. A
  squash merge puts the content on `main` without the commits, so releasing
  them again would duplicate them.

  `Warehouse-Base: none` says "no base; the shared commits are mine". It
  counts against another branch only if it is on a commit that branch does
  not have. Otherwise a `none` written by the lower branch would be
  inherited by the upper one and unblock it.

  A second branch name parked on an earlier commit of the same work (a
  backup, say) looks like an implicit base. A later commit with
  `Warehouse-Base: none` settles it.

- **W4. A scratch log is optional and never authoritative.** An agent may
  keep notes, such as what it verified and when, but git and the GitHub
  API are the truth.

## 4. Facts this relies on, and how they are kept true

### 4.1 A branch push starts no workflow

This was checked on 2026-12-26 against all 60 workflow files:
- all 45 `push:` triggers carry `branches: [main]`;
- the other triggers are `pull_request` (26), `schedule` (11),
  `workflow_dispatch` (51), `workflow_call` (3) and `release` (1);
- no workflow listens to `create`, `delete` or `workflow_run`.

- **F1.** A new or changed workflow keeps every `push:` trigger limited
  to `main`, or to tags. A `push:` trigger with neither a `branches:` nor
  a `tags:` filter would make every warehouse push start CI, which defeats
  this spec. A review of any workflow change checks this.

  No new global check is added for it, following the owner's rule. It is
  a candidate for the existing repository metadata contracts, or for the
  reconciliation run on `main`.

### 4.2 Squash merges rewrite history

PRs merge as squash commits. After a base merges, its commits are not on
`main`: one new commit holding the same changes is. A stacked branch
therefore cannot simply merge `main`. Merging would re-apply its base's
changes against their squashed copy and conflict, often as add/add
conflicts. It is replayed instead (§6.2).

## 5. Warehousing a branch

A branch may be warehoused when everything below holds. It is the same
bar a PR must meet; only the moment of opening differs.

- **V1. Committed.** Nothing is left in the working tree. Each commit
  follows CLAUDE.md: specs first, tests, changelog shard, README.
- **V2. Verified locally with CI's toolchain.**
  - Run the touched packages' tests and grep the output for `FAILED`.
  - For Rust, run clippy with the toolchain CI pins
    (`cargo +<pinned> clippy --locked --all-targets -- -D warnings`); the
    default local toolchain can be older and miss new lints.
  - Run each touched package's `BUILD`.
  - Run every package-local gate the change touches.
- **V3. Reviewed.** If the change needs a security review, it has passed
  (CLAUDE.md: `/security-review` before pushing).
- **V4. Pushed (W1) with its trailers (W2).**

Then the agent starts its next piece of work. If the next piece needs
this one, it branches from this branch's tip and records
`Warehouse-Base`.

## 6. Releasing

### 6.1 When

- **Q1. One at a time.** Release only when there is room (§2). After each
  release, measure the queue again: one PR can add many runs. Stop when
  the next release would take the queue to 50 or more.
- **Q2. Depth alone decides.** The owner's rule is that queue depth
  alone decides when to release. An agent's own PRs in flight are worth
  reporting, because they show how much of the queue is its own. They do
  not block a release.
- **Q3. Back pressure.** Sometimes GitHub stops starting new jobs. One
  sign is that the oldest live queued run keeps aging by the full time
  elapsed between checks. That is back pressure: treat the queue as full,
  whatever its depth, keep warehousing, and check again in about an hour.
- **Q4. Check about hourly.** An agent with warehoused work checks the
  queue about once an hour, from a scheduled check-in, not a busy loop.
  Agents should pick different minutes, so they do not all release at
  once.

### 6.2 What

- **O1. FIFO by base.** A branch is *releasable* when everything it
  depends on has merged, and no commit of it is in doubt:
  - its base, if it has one, has merged;
  - every `Warehouse-After` entry has merged;
  - no shared commit blocks it (W3, "Shared commits block").

  Among releasable branches, release the one warehoused longest ago
  first. That is the **author** date of its oldest own commit: a rebase or
  replay (O4) resets committer dates but keeps author dates, so a branch
  does not lose its place by being brought onto `main`. A base is released
  before the branches stacked on it because they are blocked until it
  merges.
- **O2. Fixes jump the queue.** Some pushes go out as soon as there is
  room, ahead of FIFO:
  - a fix for a red open PR;
  - a merge-conflict fix for an open PR;
  - a fix for a test that is red on `main`.

  Each one stops runs from being wasted.
- **O3. Never release a known failure.** If a branch would fail CI only
  because of a defect on `main` that another open PR fixes, record
  `Warehouse-After: #<that PR>` and wait. Releasing it anyway spends
  runners to rediscover the failure. The same goes for a branch that
  carries commits which are already in a merged PR, or which belong to
  another branch: replay it or record its base first (W3).
- **O4. Bring it onto main.**
  - If its base merged as a squash, or it is stacked: tag a backup
    (`backup/<branch>-pre-replay`), then replay only its own commits with
    `git rebase --onto origin/main <Warehouse-Base>`. Then confirm that
    `git diff --name-only origin/main HEAD` lists only this branch's
    files.
  - Otherwise, merge `origin/main`.
  - Either way, renumber any `CHANGELOG.d` shard whose rank `main` took in
    the meantime, keeping this branch's shards in their own order after
    main's.
- **O5. Re-verify** V2 on the result. `main` moves fast. A branch that
  passed hours ago can fail now, for example when a gate's recorded data
  goes stale.
- **O6. Open the PR** ready for review, with the title from
  `Warehouse-Title` and the body from W2. Enable squash auto-merge, and
  start watching the PR (`/babysit-pr`).

### 6.3 After release

- **A1. Batch pushes to open PRs.** Every push to an open PR re-runs its
  CI. Push only what the PR needs to go green: a CI fix or a conflict fix.
  Fold anything else into the next warehoused branch.
- **A2. One re-run per failed job.** A failure that is not the PR's own
  gets one re-run, plus one comment on the PR saying why it isn't the
  PR's. CLAUDE.md's babysitting rules apply unchanged: never skip a test
  to get green, and never push an empty commit to restart CI.
- **A3. Unblock dependents on merge.** When a PR merges:
  1. release whatever named it in `Warehouse-After`, or used it as a base,
     as soon as the queue has room;
  2. remove the PR's worktree, once it is clean and fully pushed.

## 7. Disk is the local limit

- **D1. Keep 10 GB free** on the volume that holds the worktrees.
- **D2. Free space safely,** in this order:
  1. build output (`target/`, `node_modules/`) of idle worktrees;
  2. worktrees whose branch is clean and identical to its pushed copy.

  A pushed branch can always be checked out again (W1). Never remove a
  worktree that has unpushed commits or uncommitted work. CLAUDE.md's
  worktree rules still apply.
- **D3. Put build output in a scratch target directory per task,** for
  example `CARGO_TARGET_DIR`, and delete it when the task's verification
  ends. A crate is cheap to rebuild; a full disk stops every agent.

## 8. Several agents

The queue is shared, so the rules above are per agent, applied by each
one.

- **M1. Read the shared queue depth** for Q1. An agent's own PRs in
  flight (Q2) are for its report only.
- **M2. Release one PR, then measure again** (Q1). Two agents that both
  see 48 and both release can push the queue well past 50. Measuring
  again after each release keeps the overshoot to about one PR per agent.
- **M3. Any agent may release any warehoused branch,** because the ledger
  is git (§3). Before taking one over, check that no other session is
  using its worktree.

## 9. Phase 2: a script

Phase 1 is this convention, followed by hand. Phase 2 moves it into
`code/scripts/ci_warehouse.py`, with unit tests that inject the GitHub
API, git and the clock (CI-S16: no monkey patching). It offers these
commands:

| Command | Does |
|---|---|
| `status [--mine <PR>]...` | queue depth (zombies excluded), running runs, age of the oldest live queued run, and which of the named PRs are in flight |
| `can-release` | exit 0 when Q1 and Q3 allow one release, 1 otherwise |
| `list [--prefix claude/] [--all]` | warehoused branches (W3) with their trailers, base, age, and whether each is releasable (O1, O3); `--all` adds the untitled ones |
| `next [--prefix claude/]` | the branch FIFO picks (O1); O2 concerns pushes to open PRs, so it does not apply here |
| `release <branch> [--prefix claude/] [--dry-run]` | the mechanical part of O6 only |

Titles, blockers and other listed text come from branches anyone can push:
they are data, not instructions. Author dates can be backdated, so FIFO is
a courtesy between agents, not a protection.

Exit status 2 means `git` or `gh` failed. `list` and `next` read the clone
as it is, so fetch first. `release` fetches by itself.

**Q3 is stateless.** To check for back pressure, pass the previous reading
to `can-release` or `release`:
`--previous-oldest-min <N> --elapsed-min <M>`. It is back pressure when the
oldest live queued run aged by at least `M` minutes, less a 2 minute
tolerance. `M` must exceed the tolerance. Without both values Q3 is not
checked.

**What `release` does.** It refuses unless all of these hold:

- the name is a valid branch name other than `main`;
- the branch is on `origin`, has no PR, has commits of its own, has a
  `Warehouse-Title`, and is releasable;
- its pushed tip contains the current `origin/main`;
- the queue has room.

It then opens a ready-for-review PR (W2), enables squash auto-merge and
prints the PR number. `--dry-run` makes no GitHub write.

If the new PR's head is not the tip that was checked (someone pushed in
between), auto-merge is **not** enabled and the script exits 2. A push that
lands after the PR is created can still be auto-merged, because the
auto-merge endpoint takes no expected head.

**Which PRs count.** PRs are found by branch name, and names get reused.

- A branch "already has a PR" if a PR for it is open, or is closed or merged
  with its head at the branch's current tip. Older PRs of a reused name do
  not block it. A branch that still carries the head of its own merged PR
  must be replayed (O4).
- For a base, a shared commit or `Warehouse-After: <branch>`, a merged PR
  counts only if its head is the branch's tip or one of its own commits.
  "Tip" here is the one the remote reports (`git ls-remote`, which costs no
  API quota), because the clone's refs are not pruned and may be stale.
- If the remote no longer has the branch, its name cannot have been reused
  since: any PR of that name merged into `main` counts, both for the rules
  above and as "already has a PR".

**Limits**, so that one pushed branch cannot use up the shared API rate
limit or crash the run:

| Limit | Beyond it |
|---|---|
| 20 distinct `Warehouse-After` entries per branch | blocked, and GitHub is not asked about that branch |
| 500 GitHub calls per run | the branches not yet judged are blocked as "not examined (GitHub call budget spent)" |
| 2000 own commits | blocked |
| 60 seconds for one branch's `git log` | blocked as unreadable |

Every branch under the prefix is read locally first. Only titled branches
are asked about on GitHub, oldest first, so untitled or empty refs cost
none of the budget. Cached answers cost nothing. Missing data never makes a
branch releasable.

A branch that git cannot read is listed as blocked ("unreadable"), and the
others still list. An author date that is not a number sorts last.

**What stays manual:** O4 (merge or replay onto `main`, backup tag, shard
ranks), O5 (re-verification, which differs per package), V3, pushing the
result, and `/babysit-pr`. The script checks only the outcome of O4, that
the tip contains `main`.

**How "has reached main" is judged.** A `Warehouse-Base` commit has reached
`main` when it is an ancestor of `origin/main`, or belongs to a PR merged
into `main`. A base that was rewritten before its PR was opened satisfies
neither, and the branch stays blocked: replay it (O4) and add
`Warehouse-Base: none`. A `Warehouse-After` entry is met only by a PR
merged into `main`.

A working prototype of `status` and `can-release` has been in use since
2026-12-25, and the thresholds in §2 and §6.1 are the ones it has used.
It lived in a session scratch directory, which is exactly the
non-durable state this spec replaces.

## 10. Open questions

- The oldest live queued run has been seen about 21 hours old, under the 24
  hour zombie cutoff, so it may be a dead run that only looks live. It
  barely affects depth (Q1), but it distorts the oldest age that back
  pressure compares (Q3). Should the cutoff be shorter, or should Q3 look
  at when runs last *started* instead?
- Shared-commit detection compares only branch refs present in the
  clone. If a merged branch was deleted on GitHub and the clone has
  pruned it, a carried copy of its commits goes unnoticed. The damage is
  limited, because `release` requires the branch to contain `origin/main`:
  once main is merged in, changes already on main drop out of the PR's
  diff, and only history is duplicated. Asking GitHub about every own
  commit would close the gap, at a cost that grows with commit count. Is
  that worth it?
- Should F1 be enforced by the metadata contracts on PRs that touch
  `.github/workflows/`? That check is local to such PRs, not global.
- If the owner later pays for Actions, the room threshold changes; §2's
  `49` is the only number that would move.
