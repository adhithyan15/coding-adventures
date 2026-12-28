---
category: CI & GitHub Actions
---

# A publish lane held only by the deploy job does not order builds, so an older slow build can publish last

A job-level concurrency group on the deploy job stops two publishers writing
`gh-pages` at once, but the order they arrive in is the order their builds
finish. Run A (older) builds slowly, run B (newer) builds fast and publishes,
then A publishes over it. The stale re-run check does not help: A is a first
attempt.

Hold a group from build to publish. A push-only workflow takes the shared lane
at workflow level (and no job takes it again, which would deadlock). A workflow
with a `pull_request` trigger takes a per-ref group at workflow level and the
shared lane on the deploy job. `test_deploy_workflows_drop_checkout_credentials.py`
checks both shapes.
