### Publish releases without third-party actions

- `softprops/action-gh-release` is removed from all six release workflows. Five
  call `code/scripts/publish_github_release.py`; the books publish job, which
  checks out nothing, calls `gh release create` inline. Both use the
  preinstalled `gh`.
- `release-twig-vscode.yml` and `release-venture.yml` now grant
  `contents: write` only to the job that creates the release.
- New portfolio check `release-workflow-actions`: a publishing workflow may use
  a third-party action only if
  `code/scripts/config/release-third-party-actions.json` lists it for that
  workflow.
