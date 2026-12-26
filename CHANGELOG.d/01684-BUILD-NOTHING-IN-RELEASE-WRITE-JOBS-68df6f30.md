### Build nothing in the jobs that can write releases

- The Bookmarks and Hello World extension releases are split: a
  `contents: read` job runs `npm ci` and builds the zips, and a
  `contents: write` job publishes them from an artifact.
- The Engram, Journal and TaskApp publish jobs check out only `code/scripts`.
  Journal and TaskApp release-note sources arrive as a data artifact, checked
  against a digest recorded by the validate job. TaskApp's publish checkout no
  longer persists credentials.
- `release-workflow-actions` now fails a release job with `contents: write`
  that runs a package manager or build tool, checks out more than
  `code/scripts`, persists credentials, downloads artifacts over the checkout,
  or uses an unlisted action.
