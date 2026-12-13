---
category: CI & GitHub Actions
---

# Set GET explicitly when GitHub API form flags are used for inventory calls

I intended this command to read the workflow-run inventory:

```sh
gh api --paginate repos/adhithyan15/coding-adventures/actions/runs \
  -f branch=codex/kiln-books-fixture-21370-core -F per_page=100
```

When `gh api` receives `-f` or `-F` fields, it defaults to `POST` unless the
method is explicitly set. The command therefore sent a POST to the Actions
runs collection and returned `gh: Not Found (HTTP 404)`. This was not a
workflow dispatch request and consumed no fixture attempt. Do not infer an
authentication failure or that the GET endpoint is unavailable from that
response.

For an inventory read, set `--method GET` explicitly and encode filters in the
URL. The supported corrected form was:

```sh
gh api --method GET --paginate \
  'repos/adhithyan15/coding-adventures/actions/runs?branch=codex%2Fkiln-books-fixture-21370-core&event=workflow_dispatch&per_page=100'
```

Preserve the original failed command and error, stop before any dependent
write, then confirm the explicit GET returns the complete paginated inventory.
Do not retry a workflow dispatch or weaken the inventory requirement to work
around a malformed read command.
