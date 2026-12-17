# Changelog

## [0.1.0] - 2026-12-17

### Added

- `Git`, a `ChangeProvider` backed by git and run through an injected
  `Runner`.
  - Runs with a hardened environment and options that disable fsmonitor,
    hooks, external diff, textconv, diff order files, relative paths and
    submodule hiding.
  - Places `--end-of-options` before the range.
  - Accepts only a safe revision alphabet: no leading `-`, no `..`, no
    reflog or path syntax.
- `ParseNameStatus`, a strict `--name-status -z` parser that translates git
  statuses to the port's three neutral kinds. Renames become deleted plus
  added, copies become added, and type changes become modified.
- Errors as values: a closed `Problem` enum and `*Error`. Underlying runner
  and port errors are reachable through `errors.Is` and `errors.As`. There
  is no `fmt`.
- `tokens.go`, which holds git's arguments and status letters, and
  `messages.go`, an English catalog.
- `gittest`: a scripted `Runner` (output, exit code, error, hang, or
  ignoring the output limit).
- Tests:
  - unit tests;
  - a fuzz target;
  - an import allowlist and an inline-text check;
  - a real-git integration test, with a negative control showing that
    planted config hooks fire for a plain diff but not through the adapter.
