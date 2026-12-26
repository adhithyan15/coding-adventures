### Publish the blog, products and root sites apart from the write token

- `deploy-blog.yml`, `deploy-products.yml` and `deploy-root.yml` no longer
  install or run npm in the job that holds `contents: write`. That job now
  checks out `code/scripts`, downloads the Forme deploy input and publishes it.
- New `code/scripts/deploy_forme_pages.py` (standard library and `git` only)
  verifies every file against the deploy manifest and keeps Forme's ownership
  records and overwrite and delete rules. Each workflow also names the only
  paths its site may write (`--allow`), so a tampered build cannot reach a
  sibling site.
- Post-deploy checks moved to a read-only `verify-live` job. The deploy input
  artifact is now kept for 7 days.
- CI now runs `test_deploy_gh_pages.py` and `test_deploy_forme_pages.py`.
