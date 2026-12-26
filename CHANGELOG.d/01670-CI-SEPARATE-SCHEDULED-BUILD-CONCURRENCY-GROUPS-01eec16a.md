### CI: the daily cross-OS and 6-hourly Linux full builds no longer share a queue

- The two scheduled full builds in `.github/workflows/ci.yml` now resolve to
  different workflow concurrency groups: the daily `0 0 * * *` run (Linux,
  macOS and Windows) uses `CI-refs/heads/main-schedule-cross-os`, the 6-hourly
  Linux run uses `CI-refs/heads/main-schedule-linux`. Both used to be
  `CI-refs/heads/main-schedule`. A cross-OS run waiting most of a day for
  macOS arm64 runners held that group, and every 6-hourly Linux run queued
  behind it and was cancelled by the next (GitHub keeps only the newest pending
  run per group); no scheduled Linux full build finished after 2026-12-21.
  Root cause #2 of #22497.
- The group keys on `github.event.schedule`, the event's cron string, compared
  to the same literal detect-main uses for `cross_os_full`. Push, pull-request
  and dispatch groups, and `cancel-in-progress`, are unchanged.
- `code/specs/build-plan-sharding.md`: new "Scheduled full builds: one
  concurrency group each" section.
- New `code/scripts/tests/test_ci_schedule_concurrency.py` evaluates the real
  group expression for every event, with negative controls (equal schedule
  groups, the pre-fix expression, cron drift, changed push/PR/dispatch groups);
  registered as the `ci-schedule-concurrency` portfolio check.
