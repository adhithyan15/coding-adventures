# CI: The warehouse pattern — keep producing while CI is contended

## Status

Active process rule, effective 2026-12-26. It binds every agent working in this
repository. **Must** and **should** are used deliberately: a must has no
exceptions beyond the ones written here; a should may be set aside with a stated
reason.

It is a manual process. No tool enforces it (see section 12).

Where this spec and the `CLAUDE.md` habit "push early and often" disagree, this
spec wins **while CI is contended** (section 7.3). Nothing here relaxes a quality
rule: a warehoused change meets the same bar as a pushed one.

## 1. Problem and constraints

The repository runs GitHub Actions on the free plan, and the owner cannot
currently pay for more. The repository is public, so standard-runner minutes are
not the bill; the scarce thing is **concurrent job slots**. GitHub's documented
limit for the free plan at the time of writing is 20 concurrent standard jobs,
of which 5 may be macOS. The queue and the limit belong to the account, not to
one repository. One pull request here can fan out into many jobs
(`.github/workflows/ci.yml`), so a few PRs can fill the account.

Symptoms of contention:

- the queued workflow-run count stays above about 50 for long periods;
- a PR's CI run sits at status `pending` with no jobs started;
- zero runs are in progress anywhere in the repository while runs are queued;
- other repositories on the same account (for example the Tiny Tapeout mirror)
  stall at the same time, which shows that the limit is account-wide.

On 2026-12-26 CI accepted no jobs for about 4.5 hours.

CI capacity is the scarce resource. Local compute is not, and neither is local
storage up to the size of the disk. **The only local limit is disk space**
(section 10).

## 2. Principle

1. An agent **must never** sit idle waiting on CI.
2. It **must** keep producing complete, PR-ready work locally. That stock of
   finished work is the warehouse.
3. It **must** release that work to CI only as fast as CI can absorb it: it
   opens PRs at that rate, while backing the branches up to `origin` at once.

Backpressure is a reason to stop **opening and updating PRs**, not a reason to
stop **working**. Babysitting already-open PRs is not a full-time job: check
them, then go back to producing.

## 3. Definitions

| Term | Meaning |
|---|---|
| **Warehouse** | The set of branches that are push-ready and have no PR yet. |
| **Crate** | One push-ready unit: a branch, its PR body, its review record and its check record. (Not a Rust crate.) |
| **Base** | What a branch is built on: `origin/main`, or another warehoused branch. |
| **Stack** | A branch built on another warehoused branch, and so on upward. |
| **Backup** | Pushing a crate to `origin` without opening a PR (section 5.4). |
| **Drain** | Releasing crates to CI: opening their PRs. |

Placeholders in this document are not free text. `<slug>` **must** match
`^[a-z0-9][a-z0-9-]*$`, and `<n>` is an integer. In shell snippets, paths and
refs are **always** double-quoted; set the values first, for example
`slug=my-change`. Validate them before the first use of `$slug` or `$n`:

```sh
LC_ALL=C   # so that [a-z] means ASCII lower case only
case "$slug" in ''|-*|*[!a-z0-9-]*) echo "bad slug" >&2; exit 1;; esac
case "$n" in ''|*[!0-9]*) echo "bad PR number" >&2; exit 1;; esac  # once a PR exists
```

## 4. The crate checklist

A branch is push-ready only when everything needed to open its PR **already
exists locally**. Draining a crate should be minutes of re-verification, not a
work session.

### 4.1 Branch and commits

- The commits **must** be on a uniquely named branch, `claude/<slug>`.
- Commit messages **must** follow `type(scope): description` and carry the
  trailers your session requires.
- Nothing may remain only in a working tree or a stash. The stash is shared by
  every worktree and other sessions can pop it.

### 4.2 Build and checks

- `origin/main` **must** have been fetched and merged recently.
- Every affected package's BUILD **must** pass. Prefer the repository's build
  tool (`code/programs/go/build-tool/`), which is what CI uses. It runs each
  BUILD line as its own `sh -c <line>` and stops at the first failure
  (`internal/executor/executor.go` in that directory). If you run a BUILD by
  hand, use `sh -e BUILD` from the package directory (`bash -e` only for a file
  written for bash), and remember that this is an approximation: by hand, a `cd`
  carries to the next line; in the build tool it does not.
- Tests and coverage **must** meet the bar in `CLAUDE.md`.
- The pre-push checks below **must** pass. Run them from the repository root
  unless stated. The source of truth for what CI runs is the "Verify repo-wide
  metadata contracts" step and its neighbours in `.github/workflows/ci.yml`.

| Check | Run it |
|---|---|
| `python3 code/scripts/build_tool_conformance.py sync-boundary --check` | Always; it takes about a second. It must print that the boundary is in sync. |
| `python3 code/scripts/lessons.py validate` | When `lessons.d/` changed. |
| `python3 code/scripts/compiler_ir_freeze.py check --base-ref origin/main` | When a package manifest or dependency changed. |
| `python3 code/scripts/third_party_dependency_policy.py check --ecosystem cargo --base-ref origin/main` | When a manifest changed. Use the matching `--ecosystem` for npm, python, ruby, go, elixir or maven (and the `-tools` variants for install commands in scripts and workflows). |
| `cargo metadata --locked --offline --format-version 1 >/dev/null` | When a Rust manifest or version changed. Run it in `code/packages/rust` **and** in every standalone program with its own `Cargo.lock` that depends on the changed package. |
| `python3 code/scripts/cargo_lockfiles.py check --changed-since origin/main` | When a Rust manifest or lockfile changed. |
| `python3 code/scripts/vitest_legacy_policy.py check --base-ref origin/main` | When a `package.json` changed. |
| `python3 -m unittest discover -s code/scripts/tests -p 'test_safex_rust_qualification.py'` | When an input of the `safex-rust-qualification` gate in `code/specs/data/ci-gates.json` changed. It needs the pinned Rust 1.100.0; with another `rustc`, some tests fail for that reason alone. |

The same CI step also runs other gates (for example `silent_skip_policy.py` and
`rust_build_test_policy.py`, both `check --base-ref origin/main`). Every check
whose trigger condition matches the change **must** run and pass, and a skipped
check counts as a failed check.

`code/scripts/build_tool_boundary_sync.py --check` is **not** a check: that file
is a helper module with no command-line entry point, so running it exits 0
without doing anything
(`lessons.d/a-zero-exit-from-a-helper-module-does-not-prove-its-cli.md`).

### 4.3 Review

- The security review required by `CLAUDE.md` (`/security-review`) **must** have
  passed. The agent that wrote the code **may not** attest its own review.
- The record **must** cite the security-review sub-agent's report: its verdict
  line, the report text or a path to it, and the full head sha it reviewed (the
  `reviewed:` field). A bare "passed" is not a review record.
- The record **must** note the branch's own patch-id, so that a later merge of
  main can be told apart from a real change:

  ```sh
  git diff "$(git merge-base "origin/main" HEAD)" HEAD | git patch-id --stable
  ```

  For a stacked branch, use the base branch in place of `origin/main`.

### 4.4 Documentation and PR text

- CHANGELOG and README **must** be updated, and the spec **must** match the
  implementation.
- The PR title and body **must** be drafted, with `Closes #<n>` or
  `Part of #<n>` where an issue exists, and a test plan.

## 5. Durability

### 5.1 Commit early

Commit as soon as there is something worth keeping. A work-in-progress commit is
fine. A branch with WIP commits is not yet a crate, but it is safe.

### 5.2 Branches are cheap, worktrees are not

A worktree plus its build output is 1-20 GB. A branch costs almost nothing. A
worktree **may** be removed only after its branch is backed up to `origin`
(section 5.4), or after the owner has acknowledged that the branch stays
local-only. You **must not** remove a worktree whose branch has commits that are
not on `origin`, unless that acknowledgement covers it. Once removal is allowed,
you **should** remove it (`git worktree remove "$path"`, only when the gate below
passes) and re-add it when it is time to drain
(`git worktree add "$path" "claude/$slug"`). `CLAUDE.md` says to clean up the
worktree once its PR merges or is closed; under the warehouse pattern, an agent
may also remove it earlier, once the branch is backed up and the removal gate
below passes.

**The removal gate.** `git worktree remove` also deletes ignored files, which
plain `git status --porcelain` does not list. Run this in the worktree:

```sh
git status --porcelain --ignored
```

It **must** list nothing but ignored paths (`!!`), and every one of them **must**
be regenerable build output of a kind named here: `target/`, `node_modules/` or
`__pycache__/`. Otherwise stop and ask. Never pass `--force`.

You **must not** delete a warehoused branch before its PR has merged, and you
**must not** remove a worktree that is locked or in use by another session.

### 5.3 The crate record

Metadata **must** live somewhere that outlasts the worktree. The recommended place is a `warehouse/` directory inside the
shared Git directory, which every worktree sees and which is never tracked.
Wherever the record directory is, it **must** be private: `chmod 700` it, and
check that `stat -c %a` (BSD and macOS: `stat -f %Lp`) returns `700`:

```sh
W="$(git rev-parse --git-common-dir)/warehouse"
umask 077
mkdir -p "$W" && chmod 700 "$W"
[ "$(stat -c %a "$W")" = 700 ] || { echo "record directory is not 0700" >&2; exit 1; }
# "$W/$slug.md"      the crate record
# "$W/$slug.pr.md"   the PR body, ready for `gh pr create --body-file`
```

There it survives exactly as long as the local branches do. If your harness
forbids writing there, use another directory outside the tree, such as one under
`$HOME` or the session scratchpad, and say where in your report. The scratchpad
is allowed because it is per-session and isolated, though it may not outlast the
session. Never use a shared or world-readable path.

Records **must not** contain raw command output that may hold tokens, such as
`gh api` responses with headers or environment dumps. Record the command and its
result.

Record template:

```markdown
branch: claude/<slug>
base: origin/main            # or claude/<other-slug>
head: <full sha>
title: feat(scope): ...
issues: Part of #<n>
security-review: <sub-agent verdict line>, <date>
review-report: <report text, or path to it>
reviewed: <full head sha the security review covered>
patch-id: <id, section 4.3>
checks: <command> -> <result>, one per line, with the date
created: <date>
state: ready                 # wip | ready | pushed (PR open) | merged
backed-up: <sha on origin, or no>
open-questions: none
```

The inventory can always be rebuilt from Git alone, oldest first:

```sh
git for-each-ref --sort=committerdate \
  --format='%(committerdate:iso8601) %(refname:short) %(subject)' "refs/heads/claude/"
```

`committerdate` is the date of the branch's latest commit, so a merge of main
moves a branch later in that list. FIFO age is the `created` date in the record.
The list also includes pushed and unfinished branches; `state` tells them apart.

### 5.4 Back every crate up to origin

The owner's rule (2026-12-26): "You can always push branches up to Github. You
just don't have to open PRs."

The local disk does **not** survive the reclaiming of a cloud or otherwise
ephemeral container. So a remote backup is the default: every crate **must** be
pushed to `origin` as soon as it is committed and has passed its security
review, **without opening a PR**. Admission control (section 7) gates opening
the PR, not the backup.

This starts no workflow run. In `.github/workflows/`, every `push` trigger is
limited to `branches: [main]` or to release tags; the other triggers are
`pull_request`, `schedule`, `workflow_dispatch`, `workflow_call` and `release`.
**Opening the PR is what costs CI.** Re-check this if workflows have changed.

Conditions:

- **Only branches with no open PR.** A push to a branch that has an open PR
  starts CI again (the `pull_request` `synchronize` event). That is not a backup;
  section 8 applies.
- **Security review first.** The repository is public, so a backup publishes the
  code, and `CLAUDE.md` requires the review before any push. Until it has
  passed, a branch stays local.
- **At most 2 refs per `git push`.** The repository rejects a push that updates
  more than 2 branches or tags (error `GH013`), and it rejects the whole batch.
  Push one or two branches at a time.
- A push uses the workflow files on the pushed branch. A branch that edits a
  workflow's triggers **must** be checked before it is backed up. Never push a
  release tag as a backup.
- If your harness opens a PR on every push, or your instructions forbid pushing
  (implementer agents, section 11), hand the branch to the coordinator for backup.

**Before every backup push, the branch head must be the reviewed head.** Set
`reviewed` to the record's `reviewed:` sha:

```sh
[ "$(git rev-parse "claude/$slug")" = "${reviewed:?}" ] || { echo "head was not reviewed" >&2; exit 1; }
git push -u origin "claude/$slug:refs/heads/claude/$slug"
```

On a mismatch, refuse the push, have the security review run again on the delta
(`git diff "$reviewed" "claude/$slug"`), and record the new head.

A backed-up branch has been pushed, so section 6 applies to it: merge, do not
rebase.

## 6. Stacking

- You **may** branch from a warehoused branch and keep working. The record
  **must** name the base.
- Stacks drain **bottom-up**. Open a stacked branch's PR only after its base has
  merged into main; then merge `origin/main` into it. Because main takes squash
  merges, check that `git diff origin/main...HEAD` now shows only the stacked
  branch's own change.
- If the base changes while it waits or while its PR is open, merge the new base
  into every branch above it.
- Rewrites (amend, rebase) after a security review are forbidden unless the
  review is run again. A branch may be rewritten only if it has never been pushed
  and nothing is stacked on it. Once pushed, **merge, do not rebase**. Never
  force-push a shared branch.
- Keep stacks shallow where you can. Independent branches drain independently;
  one failing base blocks everything above it.

## 7. Draining

### 7.1 Order

1. A fix for a red main, and whatever the owner has prioritised, go first.
2. Otherwise drain the dependency graph in topological order: the oldest common
   base, the one that others branch from, goes first.
3. Among crates that are all eligible, first in, first out.

### 7.2 Admission rule

Set by the owner on 2026-12-26. Measure the queued runs:

```sh
gh api "repos/adhithyan15/coding-adventures/actions/runs?status=queued&per_page=1" --jq .total_count
```

When the number is **below 50**, open the PR for the next crate: **one crate per
check**. At 50 or above, open none.

### 7.3 Backpressure

CI is **contended** when any of these holds:

- the queued count is 50 or more;
- your own PR's run sits `pending` with no jobs started;
- nothing is in progress repository-wide while runs are queued
  (`...actions/runs?status=in_progress&per_page=1`).

Then open no PR and push nothing to an open one, re-check in about an hour, and
**keep producing crates** in the meantime. Backups of branches with no open PR
continue. A PR with merge conflicts may get no `pull_request` run at all, so
rule that out before blaming the queue. An empty queue with nothing running is
not contention.

### 7.4 Before opening each PR

1. Fetch and merge current `origin/main`.
2. Recompute the patch-id (section 4.3). If it changed, have the
   security-review sub-agent review the delta. When main was merged in, a
   matching patch-id is not enough: the sub-agent **must** also review
   `git diff "$reviewed" HEAD`, which covers the merge's effect on the branch's
   code. After a passing review, record its report, the new `reviewed:` head and
   the patch-id (section 4.3).
3. Re-run the affected BUILDs and the applicable checks of section 4.2.
4. Look for an existing PR for the same work, so that you do not duplicate it.
5. Push the branch if it has commits that `origin` lacks, after the reviewed-head
   check of section 5.4.

### 7.5 After the push

1. Open the PR from the drafted title and body.
2. Enable auto-merge with squash, **only where the owner has instructed it**. In
   this repository the owner has, as a standing instruction: "Please set the PRs
   to auto-merge when all checks pass". Auto-merge merges only once every
   required check passes, so before enabling it, re-read the branch protection's
   required contexts and confirm that they still gate the merge:

   ```sh
   gh api "repos/{owner}/{repo}/branches/main" --jq .protection.required_status_checks.contexts
   ```

   They are expected to be `CI gate` and `Human Languages Books gate`. If they
   are missing or you cannot read them, do not enable auto-merge; ask. Then:

   ```sh
   gh pr merge "$n" --auto --squash
   ```

   In sessions where `gh pr` and GraphQL are unavailable, the Claude Code cloud
   environment's GitHub proxy provides a REST route instead. It does not exist
   elsewhere. It only enables auto-merge; it never merges directly:

   ```sh
   gh api -X PUT "repos/{owner}/{repo}/pulls/$n/ccr/auto_merge" -f merge_method=squash
   ```

3. Subscribe to or monitor the PR (`/babysit-pr`). Monitoring must not stop
   production.
4. Set the record's `state` to `pushed`.

### 7.6 Must not

Whatever CI is doing, an agent **must not**:

- push to `main`, or push tags;
- run `gh pr merge --admin`;
- pass `--no-verify`;
- edit or remove required checks or branch protection to get a merge through;
- force-push a shared branch.

## 8. Keeping CI cheap once a PR is open

- Every push to an open PR starts CI again. For `ci.yml`, `concurrency` with
  `cancel-in-progress` on non-main refs cancels the superseded run, but queue
  position and finished job time are lost. Some workflows do not cancel (for
  example `deploy-root.yml`, `deploy-blog.yml`, `deploy-products.yml`) or set no
  `concurrency` at all.
- You **should** batch fixes into one push.
- Merge main into an open PR **only when needed**: there is a conflict, a ratchet
  that compares against `origin/main` fails, or a fix that the PR needs has
  landed on main.
- Re-run failed jobs **at most once per head**. A second failure is a fact to
  investigate.
- You **must not** close and reopen a PR, or push an empty commit, to kick CI.

## 9. Staleness and drift

Main moves while crates wait, so a check result has a date and **must** be
re-verified at drain time.

- **Ratchets compare against `origin/main`.** For example,
  `code/scripts/vitest_legacy_policy.py` fails on any shard that is absent from
  the base ref but present in the tree. If main removes a shard while a branch
  waits, the older branch still carries it and fails until main is merged in.
- **Local tools can differ from CI's pins.** `ci.yml` pins, for example,
  `cargo-tarpaulin` 0.37.2, and a local install may be newer. A local pass or
  failure under another version does not settle what CI will do. Treat CI's pins
  as the reference.

## 10. Capacity

Disk is the only limit on the warehouse.

- Check with `df -h .` before starting a crate and before a large build.
- Agents **must** keep at least **7 GB** free. The coordinator treats **6 GB** as
  its hard floor: below it, stop starting work and clean up first.
- Delete your build output after each crate is checked. Delete only untracked,
  regenerable build output, and never another session's. Before deleting, verify
  all of this:
  - the path is inside your own worktree, or is a `CARGO_TARGET_DIR` that you
    created under your own scratchpad;
  - for a path inside the worktree, `git check-ignore -q "$path"` succeeds;
  - for a path inside the worktree, you have reviewed what `git clean -n -X`
    lists (a dry run; it deletes nothing).
- **Never** run `git clean` without `-n`.
- Before any `rm -rf`, the path **must** be set, must not be a symlink, and must
  resolve to somewhere inside your worktree or your scratchpad. Set `scratchpad`
  to your scratchpad's resolved path, and give `path` no trailing slash:

  ```sh
  : "${path:?}" "${scratchpad:?}"
  [ ! -L "$path" ] || { echo "refusing a symlink" >&2; exit 1; }
  real="$(realpath "$path")"
  case "$real" in
    "$(git rev-parse --show-toplevel)"/?*|"$scratchpad"/?*) rm -rf -- "$real" ;;
    *) echo "outside the worktree and scratchpad" >&2; exit 1 ;;
  esac
  ```
- Remove the worktrees of finished crates, through the removal gate of section
  5.2 and never with `--force`.
- Cap the number of parallel agents by free disk, not by CI.

## 11. Roles

- **The coordinator** owns the warehouse inventory, the backups, the drain
  order, the admission check and the pushes.
- **Implementer agents** produce crates in their own worktrees. They **do not
  push**. Each reports its branch, base, head, check results, review status and
  open questions.
- An agent working alone holds both roles.

## 12. Future tooling (non-normative)

A `code/scripts/warehouse.py` could list the crates, their stacking graph, which
are ready, and the drain order. It does not exist and is not part of this spec.
