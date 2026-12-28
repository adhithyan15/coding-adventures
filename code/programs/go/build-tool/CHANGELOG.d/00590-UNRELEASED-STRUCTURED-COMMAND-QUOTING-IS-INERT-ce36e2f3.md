## Unreleased - structured command quoting is inert

- `internal/cmdrender` now renders inertly: every token single-quoted for
  `sh`, and for `cmd.exe` double-quoted with `"`, `%`, `!` and control
  characters refused. The old double quoting left `$(...)` and backticks live.
  It takes the target shell as a parameter and rejects empty, non-list and
  invalid command lists. The build tool does not call it yet, so no build
  changes (#24106, Spec 15 slice 1).
