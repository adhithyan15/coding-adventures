### CI: main pushes build every merge since the last green main run

- A push to `main` now diffs against the head of the newest successful `main`
  push run of `ci.yml` (the "catch-up base"), not `github.event.before`.
  GitHub keeps only the newest waiting run in a concurrency group, so the runs
  for merges that landed during a busy `main` run were dropped and their
  changes were never built on `main`; 87 of the last 100 `main` push runs had
  ended cancelled. A failed run does not move the base, so a red streak keeps
  the broken merge in range until `main` is green again.
- Every value from the Actions API is untrusted: it reaches the script through
  `env:` only, must be a 40-character lowercase hex SHA, present locally
  (after one bounded `git fetch` by the workflow, never by the build tool), an
  ancestor of `HEAD` and of `github.event.before`, 1 to 50 first-parent commits
  behind `HEAD`, and diffable without lazy fetching. Otherwise the step warns
  and falls back to `github.event.before`, then `HEAD~1`. A range over the cap
  falls back too, and the 6-hourly scheduled Linux full build covers the rest.
  No path selects `-force` or a full build (owner decision, 2026-12-22).
- Only the detect job gains `actions: read`. Full-build paths, the
  pull-request base, the concurrency group and `main`'s Linux-only matrix are
  unchanged.
- The workflow header no longer claims main pushes run the full forced build.
- `code/specs/build-plan-sharding.md`: new "Main push catch-up base" section.
- New `code/scripts/tests/test_ci_main_catch_up_diff_base.py` runs the real
  step against temporary repositories, a stub `gh` that returns its runs in a
  freshly shuffled order, and hostile API answers; the contracts job runs it.
