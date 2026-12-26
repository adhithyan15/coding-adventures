# CI-S19: The warehouse pattern, or how to keep working while CI is saturated

## Status

Adopted 2026-12-26 at the owner's request. It is the standard way for every
agent and contributor to work when GitHub Actions is the bottleneck. It
formalizes a habit earlier agents had (the lessons at the end already say
"warehouse") but never wrote down. A first draft was numbered CI-S18; this
document replaces it, because S18 was also taken by the Mosaic capability gate
(PR #23708).

The procedure is followed by hand. No tool or CI check enforces it.

## Why

The repository is on GitHub Actions' free plan and the owner cannot pay for
more capacity yet, so contention is the normal state, not an incident. Every
pull request starts a large fan-out of jobs. An agent that finishes a change
and then waits for the queue produces nothing for hours.

In the owner's words:

> "The idea is that code is committed locally in a durable fashion. Pretty
> much anything you need to make a PR is committed locally and you can branch
> on top of it to keep working locally. Once CI catches up you can go in FIFO
> order for example. Start with the oldest commit/branch that everyone has
> branched off of and then push it and keep working locally. The only limit
> locally is disk space."

**CI is a delivery queue, not a work queue.** A busy queue, or CI refusing to
start jobs at all, is backpressure on delivery. It never stops work. A red
`main` or nightly is acceptable and is not a reason to stop either.

## Definitions

| Term | Meaning |
|---|---|
| **Warehouse branch** | A branch holding one PR's worth of work, with no open PR. Named `warehouse/<agent>-<topic>` (or the branch name the session was told to use). |
| **Base** | The commit a warehouse branch was started from: a commit on `main`, or the head of another warehouse branch it depends on (its **parent**). |
| **Stack** | Warehouse branches linked parent to child. |
| **Ledger** | The record of the stack and its order. It is not a file: it is trailers in commit messages, read back with git. |
| **Release** | Opening a PR for a warehouse branch, or pushing to an open one. Release is what spends CI. |

## Why a PR-less branch is free

On `origin/main` at `bc26a17c76f` (2026-12-26) we parsed the `on:` key of all
60 files in [`.github/workflows/`](../../.github/workflows/):

| Event | Workflows | What it means for a branch without a PR |
|---|---|---|
| `push` | 45 | 40 are limited to `branches: [main]`; 5 to tags (`release-{bookmarks-extension,hello-world-extension,twig-vscode,venture,visicalc}.yml`). None matches another branch. |
| `pull_request` | 26 | Needs a PR. |
| `schedule` | 11 | Runs from the default branch. |
| `workflow_dispatch` | 51 | Manual. |
| `workflow_call` | 3 | `kiln-pilot.yml`, `kiln-sandbox.yml`, `neural-framework.yml`; run only when another workflow calls them. |
| `release` | 1 | `publish.yml`, when a release is published. |
| `create`, `delete`, `workflow_run`, `merge_group`, `pull_request_target`, `issue_comment` | 0 | Absent. |

So **pushing a branch that has no open PR runs zero CI.** Eleven such
`warehouse`-named branches on the remote showed zero runs the same day.

The limits of that statement:

- GitHub reads `push` triggers from the workflow file **in the pushed
  commit**. A warehouse branch that adds or widens a push trigger can run CI.
  Check any branch that touches `.github/workflows/`.
- Never push a tag from the warehouse; tags matching the five patterns above
  start releases.
- GitHub also runs workflows that are not files here (Dependabot, dependency
  graph, Pages). The Pages source branch could not be read from a cloud
  session. Do not use `gh-pages` or `dependabot/*` as a warehouse name.

## Commit discipline

Everything the PR needs is committed on the branch: code, tests, `CHANGELOG.d`
shards, README, specs, lessons. **Nothing lives only in a working tree or a
stash.** Delivery may happen in a different session with no memory of this one.

A branch records itself in commit messages.

**Its first commit** carries two trailers (use `git commit --allow-empty` if
there is nothing to commit yet):

```
Warehouse-Branch: warehouse/claude-parser
Warehouse-Parent: warehouse/claude-lexer@<full sha>
```

A branch with no parent writes `Warehouse-Parent: main@<full sha>`.

**When the branch is finished**, add an empty *ready note*. Its subject is the
PR title, its body is the PR body, and it ends with:

```
Warehouse-Ready: warehouse/claude-parser
Security-Review: passed, 1 round, at <sha of the reviewed head>
```

A branch is *ready* when its touched packages' BUILD steps, tests (with
coverage bars), linters and repository policy scripts pass **on this branch**,
CLAUDE.md's documents are updated, and `/security-review` has passed. A branch
held by the three-round review limit gets no ready note.

Keep all trailers in the message's last paragraph, together with any
attribution lines, or git will not parse them.

**Why trailers and not a ledger file.** A shared file in the repository would
make every concurrent PR conflict (CLAUDE.md rule 9, and
[`lessons.d/_meta.md`](../../lessons.d/_meta.md) on why lessons are one file
each). A file kept only in the clone, such as under `.git/`, dies with the
container. Trailers travel with the branch when it is pushed.

## Durability, and the security review

Cloud sessions run in ephemeral containers; the disk is lost when the
container is reclaimed. **Durable means committed and pushed to a remote
branch with no PR.** A local commit alone is not durable there.

CLAUDE.md says: run `/security-review` before pushing code, and do not push
until it passes. The warehouse does not weaken that:

> **Rule: code goes to origin only after it has passed review. Unreviewed
> work in progress stays local. There is no checkpoint exception.**

The trade-off: a reclaimed container loses whatever has not been reviewed.
The alternative, pushing unreviewed work as a backup, publishes it in a public
repository, possibly including the vulnerability or secret the review exists
to catch, and a pushed commit cannot be reliably withdrawn. Bound the loss
instead: cut work into small increments and review and push each one.

A **reviewed checkpoint** is a head whose diff since the last reviewed head
has passed. Push it immediately:

```bash
git push -u origin HEAD
```

A Markdown-only change contains no code and may be pushed after you have read
the diff for secrets and private data. A change to a workflow, script or
config is code.

Two practical limits, recorded by the first backup run on 2026-12-26: GitHub
refused more than five new branches in one push, so push one branch at a time;
and a session restricted to named branches asks the owner before pushing
others. Such a session keeps its work on the branch it was given.

## Stacking

Branch new work from what it actually depends on. With no dependency, branch
from `origin/main`: independent branches can be released in any order.

```bash
# independent
git switch -c warehouse/claude-docs origin/main
# depends on warehouse/claude-lexer
git switch -c warehouse/claude-parser warehouse/claude-lexer
git commit --allow-empty -m "chore: open parser stack level

Warehouse-Branch: warehouse/claude-parser
Warehouse-Parent: warehouse/claude-lexer@$(git rev-parse warehouse/claude-lexer)"
```

A branch has **at most one parent**. If work needs two unreleased branches,
stack one on the other first (the second merges the first) and record that.

**When a parent changes, the child merges it. Never rebase, amend or
force-push a pushed branch.**

```bash
git switch warehouse/claude-parser
git merge warehouse/claude-lexer
```

To test several independent branches together, merge them into a throwaway
local branch. Never commit a fix only there: fix the branch that owns the
code. A pass on the combination does not validate any one branch.

### Deriving the stack from git

```bash
git fetch origin --prune
for ref in $(git for-each-ref --format='%(refname:short)' refs/remotes/origin/warehouse/); do
  b=${ref#origin/}
  parent=$(git log "$ref" --grep="^Warehouse-Branch: $b\$" --format='%(trailers:key=Warehouse-Parent,valueonly)' | head -1)
  ready=$(git log "$ref" --grep="^Warehouse-Ready: $b\$" --format='%cI' | tail -1)
  printf '%s\t%s\t%s\n' "${ready:--}" "$b" "${parent:--}"
done | sort
```

Each line is: when the branch first became ready, its name, its parent. Search
by the branch's own name because a child's history contains its ancestors'
trailers too. A branch showing `-` for parent predates this spec; set `ref` to
it and ask git which branches it contains:

```bash
git for-each-ref --format='%(refname:short)' refs/remotes/origin/warehouse/ |
  while read -r p; do
    [ "$p" != "$ref" ] && git merge-base --is-ancestor "$p" "$ref" && echo "$p"
  done
```

(`--is-ancestor` on tips stops matching once a parent gains commits the child
has not merged. That is why the trailer is the record.) Local branches not yet
pushed are under `refs/heads/`.

## Release order

**Oldest base first.** Among ready branches whose parent is `main` or already
merged, release the one that others are stacked on; among equals, the earliest
ready note (FIFO). **A child opens its PR only after its parent's PR has
merged.** Before that, its PR would contain the parent's changes and pay CI
for them twice.

One PR per independently mergeable unit. Release from the warehouse branch
itself; do not copy it to another name.

### After the parent's squash merge

PRs merge by squash, so `main` receives one new commit `S` whose content is
the parent's but whose identity is new. The child **merges** `origin/main`:

```bash
git fetch origin main
git switch warehouse/claude-parser
git merge origin/main
```

Where the child did not touch the parent's lines, both sides made the same
change and git resolves it. Where the child **did** edit lines the parent
added, git reports a conflict although nothing disagrees. Do not resolve that
by hand. Record that the child already contains `S`:

```bash
S=<the parent's squash commit on main>
git fetch origin refs/pull/<parent PR number>/head
P=$(git rev-parse FETCH_HEAD)            # the exact head that was squashed
git merge --abort                        # if the plain merge is in progress
git merge "$P"                           # child now has the parent's final head
# must print the same tree twice:
git merge-tree --write-tree "$S^" "$P" | head -1; git rev-parse "$S^{tree}"
git merge "$S^"                          # main up to just before the squash
git merge -s ours "$S" -m "Merge squash $S, already contained via $P"
git merge origin/main                    # everything since
```

`-s ours` discards the other side's content, so it is correct **only** when
both checks hold: the child contains `P`, and `S` is exactly `S^` plus `P`
(the two trees match). If the trees differ, do not use it. Run a plain
`git merge origin/main`, and resolve each conflict keeping `main`'s version of
the parent's work plus the child's own change. Then check that
`git diff origin/main...HEAD` shows only the child's change, and repeat its
tests and security review.

After any such merge, check for repeated `CHANGELOG.d` shard ranks against the
new base and pick ranks when you release (CLAUDE.md rule 12, which says
"after a rebase"; the warehouse merges instead).

## Spending CI

### The gate

**Release only while the repository's queued run count is at or below 75.**

```bash
gh api 'repos/adhithyan15/coding-adventures/actions/runs?status=queued&per_page=1' --jq .total_count
```

This section is the one place the number is written. When the owner changes it,
change it here. A newer instruction from the owner to your session wins over
the text; update the text.

- Check immediately before each release. Release at most two branches per open
  gate, re-checking in between: new runs take a while to appear in the count.
- While it is closed, schedule a later check (`send_later`, 30 to 60 minutes)
  and start the next piece of work in the same turn. **A gate check is never
  the only thing a session does.**

### Each push to a PR costs a full cycle

[`ci.yml`](../../.github/workflows/ci.yml) cancels a PR's in-progress run when
a new commit arrives (`cancel-in-progress` for every ref but `main`) and queues
a new one. Not every workflow cancels, so old runs can also pile up.

- **Batch.** A push carries everything known at that moment. Low and nit
  findings ride the next push that is happening anyway; they never cause one.
- Fixes you are not ready to spend CI on go to a side branch,
  `<branch>-next` (free), and are merged in with the next push.
- **Never push only to change text.** Edit the PR body through the API, which
  starts no run:
  `gh api -X PATCH repos/adhithyan15/coding-adventures/pulls/<n> -f body="$(cat body.md)"`
- Do not open a PR, draft or not, whose parent has not merged. Drafts run CI
  too.
- Open ready PRs with squash auto-merge.

## Disk is the only local limit

- Give each active line of work its own worktree and its own build output
  (`target/`, `node_modules`, `dist/`). Sharing a target directory between
  worktrees mixes their artifacts.
- Delete build output as soon as a verification has passed. It is regenerable
  and is most of the space.
- A waiting branch needs no worktree at all. Remove it, keep the branch.
- Remove worktrees of merged PRs, following
  [CLAUDE.md, "Clean up your worktree"](../../CLAUDE.md).
- Watch `df -h .` before large builds. Cloud sessions have a fixed writable
  allowance: "Avail 0" with low "Used" means it is spent. Deletes still work.

## Failure modes

| What happens | What to do |
|---|---|
| Container reclaimed with unpushed commits | They are gone. Prevent it: push at every reviewed checkpoint. A new session runs the derivation loop and carries on. |
| Parent changes after the child was reviewed | Child merges the parent, reruns affected checks, and reviews the delta, including any conflict resolution. |
| Two stacks conflict | The one released first wins. The other merges `origin/main` afterwards and resolves it, then re-verifies. Find it early with a throwaway combined branch. |
| CI is red on a parent | Fix it on the parent. Children get the fix by merging. Never patch the same bug separately in a child. |
| Parent is closed unmerged | The child cannot be released as is. Either it takes over the parent's commits as one unit, or the dependency is removed with a revert commit. |
| Stale warehouse branches | After the content is on `main`: `git push origin --delete <branch>`, **only** for branches you created. Merged PR branches are deleted by GitHub. |

## How this fits the other rules

- **CLAUDE.md, "create PRs as soon as a branch has meaningful work".** Under
  contention, "push early and often" means push *the warehouse branch*. The PR
  waits for the gate.
- **Feature branches, no commits to `main`, small commits, specs first:**
  unchanged.
- **`/security-review`:** before the first push of any code. Review a stacked
  branch against its parent (`git diff <parent>...HEAD`); the three-round limit
  applies.
- **`/babysit-pr`:** after every release. It takes priority over new
  releases, not over new local work. Its fixes follow the batching rule.
- **Owner approval** is still needed for publishing, releases, making things
  public and anything irreversible.

## Worked example

Three stacked changes: a lexer, a parser that uses it, a CLI that uses the
parser.

```bash
git fetch origin

# 1. lexer
git worktree add -b warehouse/claude-lexer .claude/worktrees/lexer origin/main
cd .claude/worktrees/lexer
git commit --allow-empty -m "chore: open lexer

Warehouse-Branch: warehouse/claude-lexer
Warehouse-Parent: main@$(git rev-parse origin/main)"
# ... implement, test, commit, /security-review ...
git commit --allow-empty -F ready-lexer.txt     # PR title, body, Warehouse-Ready trailers
git push -u origin HEAD                         # free: no PR

# 2. parser, on top (same worktree is fine)
git switch -c warehouse/claude-parser
git commit --allow-empty -m "chore: open parser

Warehouse-Branch: warehouse/claude-parser
Warehouse-Parent: warehouse/claude-lexer@$(git rev-parse warehouse/claude-lexer)"
# ... implement, test, commit, review, ready note ...
git push -u origin HEAD

# 3. CLI, on top of the parser: the same steps, parent warehouse/claude-parser
```

Keep the ready-note text files outside the repository (or delete them after
committing). Release order is lexer, parser, CLI.

```bash
repo=repos/adhithyan15/coding-adventures
gh api "$repo/actions/runs?status=queued&per_page=1" --jq .total_count   # must be <= 75

# release the lexer
note=$(git log origin/warehouse/claude-lexer --grep='^Warehouse-Ready: warehouse/claude-lexer$' -1 --format=%H)
gh api "$repo/pulls" -f head=warehouse/claude-lexer -f base=main \
  -f title="$(git log -1 --format=%s $note)" -f body="$(git log -1 --format=%b $note)"
gh api -X PUT "$repo/pulls/<n>/ccr/auto_merge" -f merge_method=squash
# cloud sessions use the route above; elsewhere: gh pr merge <n> --squash --auto
# then /babysit-pr, and go back to working on the parser or CLI
```

When the lexer has merged, run "After the parent's squash merge" on the parser
(`S` is the PR's `merge_commit_sha`), verify it, push once, and open its PR if
the gate is open. Then merge the updated parser into the CLI. When the parser
merges, repeat for the CLI.

## Verification

An agent is following the pattern if every answer is yes:

```bash
git status --porcelain            # empty in every worktree
git stash list                    # nothing of yours
git log --oneline @{u}..          # empty once the head is reviewed
gh api "repos/adhithyan15/coding-adventures/actions/runs?branch=$(git branch --show-current)&per_page=1" --jq .total_count
                                  # 0 for a branch that never had a PR
```

- Does the derivation loop list each of your branches with a parent?
- Does every open PR of yours have a merged (or `main`) parent?
- Was the count at or below the gate at your last release?
- Did this session produce work, and not only gate checks?

## Possible follow-ups

Neither exists today: a test that fails a workflow change adding a `push`
trigger outside `main` and tags, so warehouse pushes stay free; and a small
`code/scripts/warehouse.py` wrapping the gate check, derivation loop and
squash-merge recipe.

## Lessons this builds on

- [`a-warehouse-pass-does-not-validate-a-smaller-extracted-pr`](../../lessons.d/a-warehouse-pass-does-not-validate-a-smaller-extracted-pr.md)
- [`keep-warehouse-only-fixture-prerequisites-separate-from-main-availability`](../../lessons.d/keep-warehouse-only-fixture-prerequisites-separate-from-main-availability.md)
- [`resolve-warehouse-references-and-paths-from-the-selected-revision-before-reading`](../../lessons.d/resolve-warehouse-references-and-paths-from-the-selected-revision-before-reading.md)
- [`restore-delivery-files-before-reading-them-in-a-new-worktree`](../../lessons.d/restore-delivery-files-before-reading-them-in-a-new-worktree.md)
