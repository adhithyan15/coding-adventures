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
- The hardened environment also sets:
  - `GIT_NO_LAZY_FETCH=1` and an empty `GIT_ALLOW_PROTOCOL`, so a partial
    clone cannot make `git diff` fetch and run config-named programs;
  - `GIT_NO_REPLACE_OBJECTS=1`;
  - `GIT_CEILING_DIRECTORIES`, set to the parent of `RepoRoot`.
- `MaxStdoutBytes` is `MaxInput + 1`, and output that fills it is refused,
  so a truncating Runner cannot produce a precise but incomplete answer.
- `ParseNameStatus` reads one field at a time and stops at the change
  limit, so its memory is bounded by the limits rather than the input size.
- Real-git tests, each with a negative control, for the partial-clone fetch
  trap and the repository ceiling.
- A `RepoRoot` that is not clean is refused, so the ceiling cannot be
  silently ignored by git. Not clean means a trailing separator, an empty,
  `.` or `..` segment, or a `:` or `;` after the drive.
- Tests:
  - unit tests;
  - a fuzz target;
  - an import allowlist and an inline-text check;
  - a real-git integration test, with a negative control showing that
    planted config hooks fire for a plain diff but not through the adapter.
