# Hardened git invocations (#21793)

Every git command the build tool runs now goes through the new
`internal/gitexec` package. Before, the seven call sites each started `git`
themselves:
- the name-status diff and its two-dot fallback;
- the BUILD-front `-G` marker pass;
- the per-file `--unified=0` diff in CI-workflow toolchain detection;
- the three `ls-files` validators.

A repository's own `.git/config` could make those commands run programs:
- the patch-mode and `-G` diffs ran `diff.external` and textconv drivers;
- any of them could trigger `core.fsmonitor`;
- in a repository claiming to be a partial clone, a diff lazily fetched a
  missing object, which ran `remote.*.uploadpack`.

`gitexec.Command` closes all of these:
- it prepends `--no-pager -c core.fsmonitor=false -c core.hooksPath=/dev/null`;
- it adds `--no-ext-diff --no-textconv` to every `diff`;
- it appends `GIT_NO_LAZY_FETCH=1`, an empty `GIT_ALLOW_PROTOCOL`,
  `GIT_TERMINAL_PROMPT=0` and `GIT_OPTIONAL_LOCKS=0` to the inherited
  environment.

Command-line `-c` settings and these variables take precedence over
repository configuration. The user's own system and global configuration
(for example `safe.directory`) are still read.

Tests:
- Two real-git tests plant the traps and run the build tool's own entry
  points. Each has a negative control showing that a plain git command trips
  the trap.
  - `GetChangedFilesWithStatus` (with a BUILD-front change, so the `-G` pass
    runs) and `getFileDiff` against `diff.external`, `core.fsmonitor` and a
    textconv driver.
  - The same entry points against a partial clone with a missing tree and a
    planted upload-pack.
- A ratchet test fails if any non-test file outside `internal/gitexec` calls
  `exec.Command("git", ...)`. A planted call confirmed it fails.

The neutral, injected source-control port (`go/source-control`, KILN19)
replaces this package once change detection is routed through it (#21781).
