## Unreleased — the lost-directory case runs under coverage

- `tests/run.sh --coverage` runs the instrumented library, whose END block
  needs `-v covfile`. The `lost-dir` case did not pass it, so awk exited
  non-zero and the case failed under `BUILD`.
