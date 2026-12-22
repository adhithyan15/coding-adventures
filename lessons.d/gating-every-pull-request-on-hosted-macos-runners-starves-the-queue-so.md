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

The fix: pull requests and main pushes no longer get macOS rows, except the
narrow `build-macos-os-suites` registry gate whose suites run only on a Mac.
The daily cross-OS full build (`cross_os_full`, 00:00 UTC) is where macOS
coverage lives, and a macOS-only regression is fixed forward from it.

What to do differently: before adding a per-change job or matrix row on a
scarce runner class (macOS, arm, GPU), measure that class's queue time with
`gh api .../actions/runs/<id>/jobs` (`created_at` versus `started_at`, and
`runner_name` empty on cancelled jobs), and prefer a scheduled lane unless
the code under test can run nowhere else. Keep the exceptions path-narrow,
and keep the steps gated only on `runner.os` covered (see the lesson on the
macOS and Windows legs being PR-only).
