### Security

- A non-publishing job's `uses:` must be pinned to a commit, or be
  `actions/checkout@v7` or `actions/setup-node@v7`.
- Artifact names that differ only in case make a workflow `unresolved`.

### Changed

- CI-S25 and `shapes.py` no longer say a job without write permission cannot
  affect the publication, and list what a proof still assumes.
