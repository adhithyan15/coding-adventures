### Run workflow checks when a local action or pinned requirements change

- `release-task-app.yml` now lists `.github/actions/setup-uv/**` and the Python
  constraints file in its pull request path filter (#24126).
- The release workflow action policy refuses a `paths:` filter that omits a
  local action, local reusable workflow or pinned requirements file the
  workflow uses.
