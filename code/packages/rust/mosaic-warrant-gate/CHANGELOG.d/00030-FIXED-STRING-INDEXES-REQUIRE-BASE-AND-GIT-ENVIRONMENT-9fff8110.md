### Fixed — string indexes, --require-base and the git environment

- A string literal directly inside `[...]` in a layout expression is refused:
  it is a member read spelt as an index.
- `--require-base` without `--base` is now a usage error (exit 2).
- No `GIT_*` variable reaches `git`.
