---
category: CI & GitHub Actions
---

# When an agent cannot re-run a CI job, merge origin/main into the branch and push

Agent sessions cannot re-run CI. `POST /repos/{owner}/{repo}/actions/runs/{id}/rerun-failed-jobs`
(and `.../rerun`) answers `403 Resource not accessible by integration`. More
than once, a PR then sat idle behind a comment asking the owner to click
"Re-run failed jobs". On #21858, a `build (macos-latest)` job waited 3h14m
for a runner and was cancelled with no steps and no log. The `CI gate` then
read `build=abandoned` and failed, though every other job had passed. #21779
waited hours the same way on run 50007334619.

The owner's standing instruction: don't wait for them. Re-run CI by merging
the latest `origin/main` into the PR branch and pushing. The merge is real
content, not an empty commit, and it starts a fresh run on the new head. The
branch also needed to catch up with main anyway.

What to do:
- **When.** A job is cancelled or abandoned (no runner, a runner timeout), or
  a failure is shown not to be this PR's: it is red on main too, or it names
  something the diff does not touch. Try the re-run API once if you like. On
  403, do this instead of commenting and waiting.
- **How.**
  1. `git fetch origin main && git merge --no-edit origin/main` in the PR's
     worktree.
  2. Check that `git diff --stat origin/main...HEAD` still shows only the
     PR's own files.
  3. Run that package's tests.
  4. Re-read the PR to confirm its head is still your local parent, then
     `git push`.
  5. Confirm auto-merge is still on.
- **Not when the failure is main's own breakage.** If a fix for main is
  still open, merging main only reproduces the failure. Wait for the fix to
  merge, then merge main and push.
- **Never an empty commit, and never close and reopen** to kick CI. The merge
  works because it carries main's real changes.
- **Watch the cost.** A new head runs the whole affected suite again,
  including macOS. Do it once per cancelled run, not in a loop. If the same
  job is abandoned again, report runner exhaustion rather than pushing again.
