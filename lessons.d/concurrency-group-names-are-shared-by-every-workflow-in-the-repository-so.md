---
category: CI & GitHub Actions
---

# Concurrency group names are shared by every workflow in the repository, so prefix them with the workflow's own file name

`deploy-visicalc.yml` was given the group `visicalc-${{ github.ref }}`, which
`visicalc.yml` (the CI workflow for the same app) already used. Groups are one
namespace for the whole repository, and both run on overlapping paths, so a CI
run could cancel a pending deploy with nothing marked as failed.

Name a per-ref group after the workflow file (`deploy-visicalc-...`).
`ConcurrencyGroupNameTests` evaluates every group under each kind of event and
allows one string in two files only for a lane it lists by name.

In the same change, the deploy job of `deploy-mosaic-docs.yml` had its
`download-artifact` step pinned to a commit SHA. That is a tightening, but it
is an edit inside a deploy job, so "deploy jobs untouched" does not hold for
that workflow.
