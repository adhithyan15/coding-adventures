---
category: CI & GitHub Actions
---

# A zero-job workflow failure can leave no check annotations

**What happened.** The SafeX qualification workflow failed on pull request
21535 before creating any jobs. The workflow-run API showed a failed run, but
the associated check-runs endpoint returned `total_count: 0`, so it had no
annotations explaining the failure. The pinned actionlint comparison was useful:
the current-main workflow passed, while the candidate produced three errors for
using `runner.temp` in the job-level `env` block.

**How to diagnose it.** Preserve the run and check-run responses separately,
then compare the workflow on the exact candidate with its base using a pinned
actionlint version. A failed workflow with no jobs is not evidence that a test
job ran and failed; report the absence of jobs and annotations explicitly.

**Fix.** Keep run-specific environment paths out of job-level `env`. Initialize
them in the first Bash step by writing values derived from `$RUNNER_TEMP`,
`$GITHUB_RUN_ID`, and `$GITHUB_RUN_ATTEMPT` to `$GITHUB_ENV`. This makes the
paths available to later checkout, toolchain, and profile steps while leaving
the valid selector and test controls at job level.
