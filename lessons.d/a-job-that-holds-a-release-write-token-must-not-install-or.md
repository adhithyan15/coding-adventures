---
category: Supply chain & CI pinning
---

# A job that holds a release write token must not install or build anything

**What went wrong.** The extension release workflows ran `npm install`, with
lifecycle scripts, and the build in the same `contents: write` job that
published. `persist-credentials: false` did not help: a malicious dependency
could still wait for the token, alter the zips or rewrite the publish script
before it ran.

**The fix.** Build in a `contents: read` job and upload the files. Publish in a
`contents: write` job that checks out only `code/scripts` and downloads the
artifacts into their own directory. `check_release_workflow_actions.py` now
enforces this for every release workflow.

**What to do differently.** Treat the write token as belonging to every program
in its job. If the publish job needs other repository files as data, upload them
from a read-only job and check them against a digest passed as a job output,
because a later job can replace an artifact but not another job's output.
