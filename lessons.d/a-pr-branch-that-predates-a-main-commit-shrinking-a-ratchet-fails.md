---
category: CI & GitHub Actions
---

# A PR branch that predates a main commit shrinking a ratchet fails that ratchet until main is merged in

PR #22670 failed `Repo-wide metadata contracts` with `code/packages/typescript/cli-builder/package.json: shard is new relative to origin/main; the legacy inventory may only shrink`. The PR never touched `cli-builder`.

What went wrong: after the branch last merged main, #22616 moved `cli-builder`'s tests and deleted its legacy shard under `code/specs/data/vitest-legacy/`. `vitest_legacy_policy.py check --base-ref origin/main` compares the checked-out tree with main as it is now. The branch still had the shard, so to the ratchet it looked newly added. The same applies to any shrink-only ratchet checked against a moving base. A branch that predates the shrink fails, whether or not its own diff is related.

The fix: merge `origin/main` into the branch, then rerun `python3 code/scripts/vitest_legacy_policy.py check --base-ref origin/main` locally. It reported `legacy test-tooling inventory matches 61 manifests.`. Don't "fix" it by touching the unrelated package or its shard.

What to do differently: when a ratchet failure names a file the PR never touched, check `git merge-base --is-ancestor <main commit that touched it> <PR head>` first. If the PR head lacks that commit, merge main. Then check the other open PRs the same way, because every branch that predates the shrink will fail the same check.
