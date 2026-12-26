### Publish the blog, products and root sites apart from the write token

- `deploy-blog.yml`, `deploy-products.yml` and `deploy-root.yml` no longer
  install or run npm in the job that holds `contents: write`. That job now
  checks out `code/scripts`, downloads the Forme deploy input and publishes it.
- New `code/scripts/deploy_forme_pages.py` (standard library and `git` only)
  verifies every file against the deploy manifest and keeps Forme's ownership
  records and overwrite and delete rules. Each workflow also names the only
  paths its site may write (`--allow`), so a tampered build cannot reach a
  sibling site. Output paths follow Forme's `validateOutputPath`.
- An old run no longer rolls a site back. Each publish records the workflow
  file and run number in `.forme/publish-order/<owner>.json`; a lower-numbered
  run publishes nothing and warns, and a run of another workflow file fails.
  Deleting the record on `gh-pages` resets the guard (needed after renaming the
  workflow file, or renaming or transferring the repository).
- For the owner: every run now commits to `gh-pages` and triggers a Pages build
  (products has a daily schedule); re-runs of older runs are skipped with a
  warning; to roll back, revert on `main`; re-runs of runs created before this
  merges use the old workflow, without the guard.
- A push that lands although `git` reports an error is no longer reported as a
  failure, and `git` output that is not UTF-8 gives a plain error.
- Error messages escape text from the branch, the deploy input and `git`, so
  none of it can be read as a GitHub Actions log command.
- Post-deploy checks moved to a read-only `verify-live` job. The deploy input
  artifact is still kept for 1 day.
- CI now runs `test_deploy_gh_pages.py` and `test_deploy_forme_pages.py`.
