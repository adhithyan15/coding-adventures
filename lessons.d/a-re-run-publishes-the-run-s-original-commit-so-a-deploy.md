---
category: CI & GitHub Actions
---

# A re-run publishes the run's original commit, so a deploy job must compare it with main's tip

"Re-run jobs" keeps the original `github.sha` and ref. A deploy job re-run
after `main` has moved therefore replaces the live site with an older build, and
a dispatched feature branch could publish too. Every Pages writer job now runs
only on `refs/heads/main`, and on `github.run_attempt != '1'` compares
`git ls-remote origin refs/heads/main` with `github.sha` before publishing.
Do not block all re-runs: an expired artifact is recovered by re-running all
jobs while `main` is unmoved.

Two things to know before adding a step to such a job. A release write job (the
Books `publish` job) is held to the command allowlist in
`code/scripts/release_write_jobs.py`: a new git form or an uppercase variable
inside `run:` fails `check_release_workflow_actions.py`. And a site that
deploys only on `push` (blog, root, books) cannot be recovered by dispatching,
so the refusal message must not promise that: it says to dispatch from `main`
where the workflow allows it, or to wait for the next push to `main` that
touches its paths.
