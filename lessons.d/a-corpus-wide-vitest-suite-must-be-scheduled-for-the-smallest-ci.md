---
category: CI & GitHub Actions
---

# A corpus-wide vitest suite must be scheduled for the smallest CI runner's memory, not the developer's

**What went wrong.** #21106 only added three entries to `DOC_SHARD_PLANS` in
`human-language-data`, but that made the PR rebuild the package on every OS.
Its `build (macos-latest)` job failed three runs in a row on per-test
timeouts: `hash.test.ts`, `plan-cli.test.ts`, `script-pace.test.ts`,
`loader-guards.test.ts`, and once `language-ladder`'s `bookhashes.test.ts`.
Each time Ubuntu, Windows and the books build passed. The package took
3,042 s on macOS against 929 s on Ubuntu. The recently merged PRs that touched
the package ran its tests on Ubuntu only, so nobody had seen this.

**Why.** The suite walks the whole curriculum corpus, and `vitest.config.ts`
lets every worker grow to 4 GB (`--max-old-space-size=4096`) while the parent
holds the `globalSetup` corpus. The `macos-latest` runner has 7 GB of RAM, so
more than one worker pages, and every corpus walk slows together until the
unchanged 30 s and 120 s budgets run out. Re-running does not help: it is the
same machine and the same arithmetic.

**Fix.** Schedule one test file at a time on macOS (`maxWorkers: 1`), exactly as
Windows already did for disk contention (#18751). No test, timeout or coverage
threshold changes.

**Do differently.** When a timeout fails only on one OS and the passing OSes
have more memory or cores, compare the package's wall time per OS before
blaming the runner. A 3x gap on every run is a resource limit, not a flake.
Fix the schedule; do not raise the budgets.
