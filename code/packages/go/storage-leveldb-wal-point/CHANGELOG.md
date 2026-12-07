# Changelog

## Unreleased

- Resolve snapshot reads across an ordered set of immutable recovered WAL runs.
- Preserve sequence, value-versus-deletion, and later-log tie precedence while
  returning detached values and typed query validation errors.
- Expose the pure `Choose` winner rule and reuse it from `Lookup`.
