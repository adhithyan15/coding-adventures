### Added

- `kiln pilot run <language>/<package> --no-skip` (KILN22 slice 1): replays the
  package change log, stages each action's declared inputs in a fresh tree, runs
  it and judges it through a compiled-in pack. There is no skipping.
- The change log reducer in Go, checked against the Python one by shared
  vectors, and `@actions:action:<name>` keys in both.
- `@file:<path>` records with roles and `null` tombstones in both reducers.
  Action inputs and outputs are exact paths.
- The `undeclared-file`, `declared-file-missing`, `tombstoned-file-present` and
  `judged-bytes-differ` checks.
- From the security review: process groups are killed after each command,
  reads of a tree and of the log are bounded, links through links and staged
  outputs are refused, host variables go to Windows only, and the report is
  written by rename and states that network isolation is not enforced.
- From the second review: a fetch uses no other action, and a `.git` that is a
  dangling link no longer selects folder mode.
- The 95/95 gate counts lines, branches and functions as Node reports them
  (every function must be called), so it catches missing tests but not code
  deliberately hidden on a line inside a called function; a range-based judge
  using raw V8 coverage is tracked as follow-up work.
- A core string check: no core source names a language or its tools.

### Changed

- The dependency test also allows `replace` targets under `code/kiln/plugins/`.
- The Kiln BUILD files need the Node toolchain.
