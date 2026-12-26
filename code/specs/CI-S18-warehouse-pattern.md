# CI-S18: The warehouse pattern — keep working while CI is congested

## Status

A working agreement for agents and contributors. Nothing enforces it
mechanically: no gate counts open pull requests or refuses a push. It holds
because whoever is about to push reads it.

## 1. The problem

A factory that keeps producing when the loading dock is full does not throw
goods onto the road. It stacks them in the warehouse, labelled and in order,
and ships the oldest pallet when a truck arrives. This repository needs the
same habit.

- CI runs on GitHub Actions' **free plan**, which gives a small number of
  concurrent runners. Paying for more is not an option today.
- Many agents open pull requests (PRs) at the same time.
- When the queue backs up, runs sit `queued` or `pending` for hours. Observed
  on 2026-12-26: about 60 runs queued, about 110 pending, only 2 to 4 in
  progress, and some PR runs had waited more than five hours.
- Opening more PRs then only deepens the queue. Each new PR adds runs, and each
  push to an open PR restarts that PR's CI, putting it at the back of the line.

Waiting for CI must not mean waiting to work. Work continues, and branches are
still pushed; only the *opening of pull requests* is throttled.

## 2. Backpressure signals

Any one of these is a sign that CI is congested:

- runs stay `queued` or `pending`;
- new runs or jobs do not start at all (CI is refusing work);
- the open-PR count is at or above the threshold of 50.

The signs do not always agree: the open-PR count can fall below 50 while the
run queue is still deep. For deciding whether to open a new PR, section 3 is the
rule: the count and whether CI is accepting jobs decide, and queue depth is
context.

Measure them with `gh api` (REST only):

```bash
# Open PRs
gh api -X GET search/issues \
  -f q='repo:adhithyan15/coding-adventures is:pr is:open' --jq .total_count

# Queue depth, one status at a time
for s in queued pending in_progress; do
  gh api -X GET repos/adhithyan15/coding-adventures/actions/runs \
    -f status="$s" -f per_page=1 --jq .total_count
done
```

A measurement that fails or prints nothing is **not** a green light. Treat
unknown as congested.

A job that waited for hours and then shows `cancelled` with no runner name and
no steps was starved, not broken. See the
[queue-starvation lesson](../../lessons.d/a-ci-job-cancelled-at-six-hours-with-no-runner-and-no.md)
before debugging it.

## 3. The rule

The owner's words: "You can always push branches up to GitHub. You just don't
have to open PRs." What costs CI time is a `pull_request` event, not a branch.

| Situation | Push a branch with no PR | Open a new PR | Push fixes to an open PR |
|---|---|---|---|
| Fewer than 50 open PRs, jobs starting | yes | yes | yes, batched |
| 50 or more open PRs | yes | hold | yes, batched |
| CI refuses to start new jobs | yes | hold | hold |

- **Open a new PR only when fewer than 50 PRs are open.** 50 is the owner's
  chosen "sweet spot": below it, pounce.
- Otherwise keep working, and keep pushing branches.
- A push to a branch that **already has an open PR** restarts that PR's CI, so
  **batch** fixes. Five pushes are five restarts; one push with five commits is
  one.
- **Never** spam re-runs, push empty commits, or close and reopen a PR to kick
  CI. Each adds load to the queue you are waiting on.

This overrides the "create PRs as soon as a branch has meaningful work" habit
in `CLAUDE.md` for exactly as long as CI is congested.

### 3.1 Why a branch push is free, and how to re-check

A check of `origin/main` on 2026-12-26 found that every `push:` trigger in
`.github/workflows` was restricted to `main` (or `master`) or to tags. So a
push to any other branch started no workflow runs.

That is a fact about the workflow files, and it can stop being true. A new
`push:` trigger with no branch filter, a broad `branches` pattern, or an
`on: create` trigger would break it. GitHub reads the workflows from the ref
being pushed, so **re-check the branch you are about to push**, not only
`main`:

```bash
# Set branch to the ref to be pushed. Exit status 0 means a branch push is free.
branch=claude/your-branch
python3 -I - "$branch" <<'EOF'
import subprocess, sys, yaml
ref = sys.argv[1]
def git(*a):
    return subprocess.run(["git", *a], check=True, capture_output=True, text=True).stdout
bad = []
for f in git("ls-tree", "--name-only", ref, ".github/workflows/").split():
    if not f.endswith((".yml", ".yaml")):
        continue
    doc = yaml.safe_load(git("show", f"{ref}:{f}"))
    on = doc.get("on", doc.get(True))  # YAML 1.1 reads a bare `on` as True
    if isinstance(on, str): on = {on: None}
    if isinstance(on, list): on = dict.fromkeys(on)
    bad += [(f, e) for e in ("create", "delete") if e in on]
    if "push" in on:
        push = on["push"] or {}
        branches = push.get("branches")
        tags_only = (branches is None and "branches-ignore" not in push
                     and ("tags" in push or "tags-ignore" in push))
        if not (tags_only or (branches and set(branches) <= {"main", "master"})):
            bad.append((f, "push"))
print(bad or "no branch-push triggers")
sys.exit(1 if bad else 0)
EOF
```

If it reports anything, stop treating branch pushes as free: hold the branch
locally, or remove the trigger in its own reviewed change. The check reads
workflow files only; it cannot see GitHub Apps or external services that react
to pushes.

## 4. Durable storage

"Warehoused" means **committed and pushed**. A change that exists only in an
editor, an uncommitted tree or a stash is not in the warehouse, and a commit
that exists only on this machine is lost when the container is reclaimed.

- Every unit of work is committed on a **named branch**, in its own git
  worktree under `.claude/worktrees/<name>` (or `.codex/worktrees/<name>`).
- Never keep work only in a stash or an uncommitted tree. The stash stack is
  [one list shared by every worktree and session](../../lessons.d/git-stash-is-one-list-shared-across-every-worktree-in-this-repo.md).
- A branch is **ready** only when it has passed:
  1. the local checks (build, tests, lint, the policy scripts it touches);
  2. an independent security review;
  3. an accuracy review of its documentation and changelog.
- **Push every ready branch to origin straight away**, after the check in
  section 3.1. Do not open its PR yet. `CLAUDE.md`'s rule still holds: no
  push before the security review passes.
- Save the PR body to a file next to the worktree, such as
  `.claude/worktrees/<name>-body.md`, so the PR can be opened later without
  reconstructing context. That file is not part of the branch and is not
  pushed, so write commit messages that would let someone rewrite it.

Readiness is recorded against a head SHA. If the head moves, the branch is not
ready until the checks that the change could affect have run again.

## 5. Stacking

New work that depends on a warehoused branch is branched **on top of it**. Do
not wait for the merge.

```
origin/main ── A (extension split)
                \── B (builds on A)
                     \── C (builds on B)
```

- Record each branch's **base SHA**: the head of the branch it was cut from.
- This repository squash-merges. After `A` merges, `main` holds one new commit
  with `A`'s content, not `A`'s commits. A plain merge or rebase of `B` would
  drag them along. Move only `B`'s own commits:

  ```bash
  # Set old_base to the recorded base SHA and branch to the child branch.
  git fetch origin main
  git rebase --onto origin/main "$old_base" "$branch"
  ```

- Before deleting a merged branch locally, confirm GitHub kept its head at
  `refs/pull/N/head`, and that the SHA is the one you expect:

  ```bash
  git ls-remote origin refs/pull/N/head
  ```

- If the remote branch holds an older head (for example, a restack of an
  already-pushed branch), push with
  `--force-with-lease="$branch:$old_sha"`, where `old_sha` is the head you
  expect on origin. Never plain `--force`.
- **Only rewrite branches in the warehouse queue that you or your coordinating
  agent created.** Never rewrite another contributor's or another session's
  branch, by force-push or `--force-with-lease`.

## 6. Draining: first in, first out

The branches are already on GitHub. Draining means opening their PRs. When the
open-PR count drops under 50:

1. Open the PR for the **oldest base first**: the branch that others are stacked on.
   Everything above it is blocked until it merges.
2. Then take independent branches in the order they became ready.
3. A stacked child **waits** until its parent has merged. Then restack it onto
   `main` (section 5), refresh it (section 7), push it, and open its PR.
4. Open each PR as ready for review, enable squash auto-merge, and go back to
   other work. After opening or pushing to a PR you must still monitor it, as
   `CLAUDE.md` requires: run `/babysit-pr`, or use a PR-activity subscription
   that does the same job (watching CI status and merge conflicts until the PR
   is green).
5. **Re-count after each PR.** The threshold applies to the total number of
   open PRs, including the one just opened and those opened by others.

A refresh or restack rewrites or extends a branch that origin already holds.
Where history was rewritten, push with
`--force-with-lease="$branch:$old_sha"`. Only rewrite branches in the warehouse
queue that you or your coordinating agent created, never another contributor's
or session's branch.

Every push still needs the security review that `CLAUDE.md` requires.

## 7. Refresh just before opening the PR

`main` moves quickly, and a branch that sat in the warehouse is stale. Some
checks compare the branch against the **current** `main`, so results from last
night prove little. Right before opening the PR, merge `origin/main` (or restack onto
it) and re-run the base-relative checks.

Three failures of this kind, all real, from 2026-12-26:

- **The vitest legacy ratchet.**
  `python3 code/scripts/vitest_legacy_policy.py check --base-ref origin/main`
  failed because `main` had deleted legacy shard files that the branch still
  carried. To the ratchet, the branch was adding them.
- **The append-only shard gate** (in the human-language books workflow) failed
  because a branch had renamed an existing `CHANGELOG.d` shard to a new rank.
  A rename counts as a deletion. **Never rename or delete an existing shard.**
  Duplicate ranks are tolerated, so there is no reason to. See the
  [append-only shard lesson](../../lessons.d/markdown-history-shards-are-append-only-so-an-id-collision-cannot-be.md).
  Before opening the PR, this must print nothing:

  ```bash
  git diff --no-renames --diff-filter=D --name-only origin/main...HEAD -- \
    '*CHANGELOG.d/*' '*BACKLOG.d/*'
  ```

- **Shard filenames** must be `<rank>-<SLUG>-<8 hex>.md`:
  - the digest is the first 8 hex characters of the SHA-256 of the shard's
    first line (without its newline);
  - the SLUG is that line with every run of non-alphanumeric characters turned
    into a hyphen, then trimmed of hyphens, upper-cased, cut to 60 characters,
    and stripped of any trailing hyphen.

  `docSlug` and `headingDigest` in
  `code/packages/typescript/human-language-data/src/doc-shard.ts` are the
  reference.

## 8. Waiting without burning effort

An agent that re-asks "is it free yet?" in a loop of its own spends effort to
learn nothing. Let a small program wait:

```bash
#!/usr/bin/env bash
# Poll every 5 minutes; exit when the repository has fewer than 50 open PRs.
while true; do
  n=$(gh api -X GET search/issues -f q='repo:adhithyan15/coding-adventures is:pr is:open' --jq .total_count 2>/dev/null)
  q=$(gh api "repos/adhithyan15/coding-adventures/actions/runs?status=queued&per_page=1" --jq .total_count 2>/dev/null)
  echo "$(date -u +%H:%M:%SZ) open_prs=${n:-?} queued_runs=${q:-?}"
  if [[ "$n" =~ ^[0-9]+$ ]] && (( n < 50 )); then echo "POUNCE: open PRs = $n"; exit 0; fi
  sleep 300
done
```

The script watches the open-PR count and only prints the queue depth. When it
exits, check that CI is actually starting jobs (section 2) before opening PRs.

- Keep hourly check-ins as a safety net, in case the poller dies.
- Watch already-open PRs through **PR-activity subscriptions**, not by polling.

## 9. Local limits

Disk is the only real limit on how much can be worked on at once, and pushing
relieves it.

- Each worktree plus its build output takes 1 to 20 GB. On 2026-12-26, about
  10 worktrees left only about 5 GB free.
- Once the checks have passed, delete the build-output directories
  (`node_modules`, `dist`, `target`) inside your own worktree. Delete only the
  ones git reports as untracked or ignored, never a tracked directory that
  happens to have one of those names, and never anything in another worktree.
- **Once a branch is pushed and its worktree is clean, remove the worktree and
  keep the branch.** From the main checkout:

  ```bash
  # Set worktree to its path and branch to its branch name.
  git -C "$worktree" status --porcelain         # must print nothing
  git rev-parse "$branch"                       # must match the next line
  git ls-remote origin "refs/heads/$branch"
  git worktree remove "$worktree"
  ```

  Do not `git branch -d` the branch yet: the PR is not open. A new worktree can be
  added for the branch whenever it needs more work. Never remove a worktree
  that is locked or that another session is using.
- This is earlier than the cleanup rule in `CLAUDE.md`, which waits for the PR
  to merge. It is safe for the same reason that rule asks for: nothing is lost
  when every commit is on a remote branch.
- Check `df -h` before starting a new worktree.

## 10. Roles

- **One coordinating agent** keeps the warehouse queue: which branches are
  ready, their head and base SHAs, their PR body files, and their order.
- **Worker agents** build and verify branches. They do not push or open PRs.
- The coordinator pushes each branch once it is ready, and opening PRs is its
  FIFO decision. A single decision-maker is what stops ten agents from each
  seeing "49 open" and opening PRs at once.

A queue entry needs no special format, only the facts:

| order | branch | head | base | body file | state |
|---|---|---|---|---|---|
| 1 | `claude/a` | `1a2b3c4` | `origin/main` | `.claude/worktrees/a-body.md` | ready |
| 2 | `claude/b` | `5d6e7f8` | `claude/a` at `1a2b3c4` | `.claude/worktrees/b-body.md` | waits for 1 |

Keep the live queue out of shared tracked files, which concurrent PRs would
collide on.

## 11. Non-goals

- This does **not** bypass checks. Every PR still runs full CI before merging.
- It does **not** lower the review bar.
- **Never** skip, disable or quarantine tests to get through faster.
