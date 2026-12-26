---
category: CI & GitHub Actions
---

# Gating every pull request on hosted macOS runners starves the queue, so per-change macOS belongs in the daily build

In the week to 2026-12-22, `ci.yml` asked for 81 macOS jobs across about 100
runs. 47 were cancelled, 29 passed and 5 failed. The cancelled ones were not
GitHub refusing a runner: they sat in the queue for between 5 minutes and 5.4
hours, then a newer push to the same pull request superseded the run and
cancelled them, and the new run went to the back of the same queue. Even the
jobs that passed waited about 1h40m (median) and up to about 3h20m for a
runner. Two of the three macOS jobs per PR (`Go build-tool resolver` and
`Flutter platform library`) ran for 2-3 minutes after waiting 1-3 hours.

Hosted macOS concurrency per account is small and fixed. Every PR whose diff
touched a "platform-sensitive" language (Rust, Swift, C, .NET, OCaml), any
`ci.yml` edit, and every main push for the two small jobs all queued for it,
on top of the daily cross-OS full build's own 15 macOS shards. So the
required `CI gate` waited on a queue, not on code.

The fix: no pull request, merge-queue run or main push waits on a hosted macOS
runner, with no exceptions. `ci.yml` emits no macOS row for a pull request
(the `build-macos-os-suites` gate that used to add one is gone; its suites are
gated on `runner.os` and run in the daily shards). Every other workflow that
used to run on a Mac per change now does so only on its daily schedule or a
manual dispatch (Swift apps, the Rust napi/Python bindings, the books Bash
check, the OCaml rows), or only for a real release (the Engram and TaskApp
macOS payloads). The daily cross-OS full build (`cross_os_full`, 00:00 UTC) is
where macOS coverage lives, and a macOS-only regression is fixed forward from
it. `code/scripts/tests/test_macos_daily_only_ci.py` reads every workflow and
fails when a job can reach a macOS runner from a change-driven event.

What to do differently: before adding a per-change job or matrix row on a
scarce runner class (macOS, arm, GPU), measure that class's queue time with
`gh api .../actions/runs/<id>/jobs` (`created_at` versus `started_at`, and
`runner_name` empty on cancelled jobs), and put it on a schedule instead. A
narrow per-PR exception still holds the PR for hours when it fires, so do not
add one. When a matrix row must move to a schedule, prefer a separate
daily-only job with literal YAML rows (plus a test that its steps match) over
a `fromJSON` string, if the rows carry toolchain versions: `toolchain_pins.py`
checks literal matrix values and cannot see inside a JSON string.
