### Narrow what release write jobs can run

- The Bookmarks and Hello World extension releases are split: a
  `contents: read` job runs `npm ci` and builds the zips, and a
  `contents: write` job publishes them from an artifact.
- The Engram, Journal and TaskApp publish jobs check out only `code/scripts`.
  TaskApp's publish checkout no longer persists credentials.
- Journal and TaskApp release-note sources arrive as a data artifact, checked
  against a SHA-256 the validate job passes as a job output. This guards only
  against a later job replacing that artifact: not against a compromised
  validate job, and it does not cover the binary payloads.
- `release-workflow-actions` now allowlists what a release job with
  `contents: write` may use and run, and fails on shell it cannot classify.
  It reads workflow text, not what the called scripts do.
- This does not close the problem. Build jobs still produce the shipped
  files. `deploy-*.yml` is handled separately: another branch splits 17 of
  them, and `deploy-blog`, `deploy-products` and `deploy-root` remain.
