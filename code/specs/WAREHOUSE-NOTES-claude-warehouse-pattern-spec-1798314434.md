# Warehouse notes from CI-S21 (superseded by PR #23728, CI-S19)

The owner asked us (2026-12-26) to converge on one warehouse spec. PR #23728 is
that spec. CI-S21 on this branch is **withdrawn as a spec** and will not get a
PR. This note lists what CI-S21 has that #23728 lacks, for the consolidated
review.

Author: coordinator session `session_01AFQKxa9Wo1ufTXk82x9pP8`.

## 1. Tested tools, offered as CI-S19 follow-ups

Both have 97–98% coverage, four security-review rounds, and injected fakes
with no monkey patching.

### `code/scripts/ci_queue_gate.py`

A read-only gauge of the CI queue.

- It excludes "ghost" runs, queued for more than 24 hours and never started.
  There were 11–12 of them on 2026-12-26.
- It detects backpressure: at most one run in progress, with either at least
  20 queued or the oldest queued for at least 30 minutes. These defaults can
  be changed with flags.
- It fails closed on API errors and on malformed or wrong-shaped JSON.
- It pages through results and stops only on a well-formed short page.
- It validates the repository name taken from `origin`.

### `code/scripts/ci_push_triggers.py`

This is #23723. It fails if any workflow can run when a branch other than
`main` is pushed or created. It also refuses:

- `branches-ignore`, `'**'`, and a `push` filtered only by `paths`;
- empty or malformed `tags`;
- duplicate YAML keys at any depth, including the `on`/`true` pair and the
  `!!value` and `!!merge` spellings;
- non-scalar keys;
- more than 16 aliases, and files over 1 MiB;
- any parse failure, naming the file.

The later revision is `claude/ci-s21-followups-1798315818` @ `9e726e73c5b`.

## 2. Run the trigger check before every branch-only push

A security review found that a branch which adds a workflow triggered by
`push` would run that workflow, with the repository's secrets and without PR
review, on a plain branch push. So `ci_push_triggers.py` must pass in the
branch's worktree, at the reviewed commit, before **every** branch-only push.

## 3. Check that what is pushed is what was reviewed

All three must hold before a push; otherwise review again:

1. `git merge-base --is-ancestor <reviewed-sha> HEAD`
2. `git log --no-merges <reviewed-sha>..HEAD --not origin/main` is empty
3. `git show --remerge-diff <merge>` is empty for every merge after the
   reviewed commit

## 4. Early disclosure

The repository is public, so pushing a reviewed security fix to a branch
reveals the hole before the fix merges.

This is accepted while nothing is published. Once packages are published,
security fixes skip the early branch push and go straight to a PR when the
gate opens. The same applies to any live site a deploy workflow serves.

## 5. Review before a branch-only push (conflicts with #23728)

CI-S21 requires a full `/security-review`, in the wording of CLAUDE.md, before
**any** branch push. #23728 accepts a secret scan only. These conflict. The
owner's exact words decide, and CI-S21 has no owner quote relaxing the rule.

## 6. The gate threshold (conflicts with #23728's 75)

CI-S21 opens the gate below 50 queued runs, with ghost runs excluded. Ghost
exclusion is the coordinator's own decision, not the owner's.

## Owner quotes CI-S21 relied on (all 2026-12-26)

- About 06:55Z: "CI will never drop below 50. So, once you find CI below 50,
  go ahead and push. There is just a lot of work happening in CI at the moment"
- "Sometimes CI might refuse to start new jobs. That is your indication that
  it is applying backpressure. In that case, keep working locally and
  warehousing changes until CI is ready. I would wait an hour to check"
- "You also need to make sure that you become a smart CI scheduler … adopt
  the warehousing pattern where you can keep working locally, create branches
  and stockpile PRs … once CI is free, you can start pushing changes up."
- "If no one ever wrote down the warehouse pattern, formalize it. … Once CI
  catches up you can go in FIFO order … The only limit locally is disk space.
  … I don't have the money yet to pay for actions."
- "You can always push branches up to Github. You just don't have to open PRs."

## Numbering

Branch `claude/forme-publisher-spec-1798284606` holds an unrelated spec,
`CI-S19-forme-checked-publisher.md`, which also uses CI-S19. It will be
renumbered, and CI-S19 stays with the warehouse spec.
