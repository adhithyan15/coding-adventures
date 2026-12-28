## Unreleased - Starlark BUILD files get _ctx and stop on evaluation errors

- `_ctx` (spec 15) is predeclared, so `cmd.star` loads (#24128).
- A `load()` label that leaves the repository is refused, and a runtime or
  limit error stops the run instead of falling back to the shell.

