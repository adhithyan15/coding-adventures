---
category: CI & GitHub Actions
---

# One concurrency group for two schedules lets the slow schedule starve the fast one

**What went wrong.** `ci.yml` has two crons on `main`: a 6-hourly Linux-only
full build and a daily (00:00 UTC) build that also runs every shard on macOS
and Windows. Both resolved to one workflow concurrency group,
`CI-refs/heads/main-schedule`. On `main`, `cancel-in-progress` is false, and
GitHub keeps only the newest *pending* run in a group, cancelling older
pending ones. macOS arm64 hosted runners were short, so the daily run waited
up to about 20 hours (run 50723490048: one macOS shard queued 19.8 h, four
never acquired). For that whole time it held the group. Each 6-hourly Linux
run queued behind it and was cancelled, with 0 jobs, when the next one
arrived. No scheduled Linux full build finished after 2026-12-21, and 26 of
113 scheduled runs ended cancelled (#22497). Nothing failed, so nothing went
red: the safety net simply stopped running.

**Fix.** Give each schedule its own group, keyed on `github.event.schedule`
(the cron string of a scheduled event) and compared with the same literal the
workflow already uses to pick the cross-OS build:
`github.event_name == 'schedule' && (github.event.schedule == '0 0 * * *' &&
'schedule-cross-os' || 'schedule-linux') || ...`.
`code/scripts/tests/test_ci_schedule_concurrency.py` evaluates the expression
for every event and fails if the two schedules share a group.

**Next time.** A concurrency group serializes everything in it at the speed
of its slowest member. That costs nothing for one run type with predictable
timing. When runs of different cost or different runner pools (macOS, GPU,
self-hosted) land in one group, ask what happens if the slow one waits a day:
with `cancel-in-progress: false`, the fast ones are not delayed but cancelled.
Key the group on whatever separates them (`github.event.schedule`, an input,
the matrix leg) and pin the separation with a test. `timeout-minutes` does not
help here: it starts when a job gets a runner, not while it waits for one.
