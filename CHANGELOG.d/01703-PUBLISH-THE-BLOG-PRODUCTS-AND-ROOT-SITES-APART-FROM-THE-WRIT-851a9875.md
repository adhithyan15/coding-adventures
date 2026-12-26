### Publish the blog, products and root sites apart from the write token

- `deploy-blog.yml`, `deploy-products.yml` and `deploy-root.yml` no longer
  install or run npm in the job that holds `contents: write`. That job now
  checks out `code/scripts`, downloads the Forme deploy input and publishes it.
- New `code/scripts/deploy_forme_pages.py` (standard library and `git` only)
  verifies every file against the deploy manifest and keeps Forme's ownership
  records and overwrite and delete rules. Each workflow also names the only
  paths its site may write (`--allow`), so a tampered build cannot reach a
  sibling site. Output paths follow Forme's `validateOutputPath`.
- An old run no longer rolls a site back. Each publish records the workflow's
  run number in `.forme/publish-order/<owner>.json`; a lower-numbered run
  publishes nothing and says so. Every new run therefore commits to `gh-pages`,
  even when the site's files are unchanged.
- A push that lands although `git` reports an error is no longer reported as a
  failure, and `git` output that is not UTF-8 gives a plain error.
- Post-deploy checks moved to a read-only `verify-live` job. The deploy input
  artifact is still kept for 1 day.
- CI now runs `test_deploy_gh_pages.py` and `test_deploy_forme_pages.py`.
