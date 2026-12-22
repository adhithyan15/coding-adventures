# Change detection through the source-control port (#21781)

Change detection no longer runs git itself. `internal/gitdiff` asks the
source-control port (`go/source-control`, KILN19) which paths changed, and
`main` wires in the git adapter (`go/source-control-git`) with an absolute
git and a new process Runner, `internal/gitrunner` (KILN18, KILN19 §6.1).

## Changed

- `gitdiff.GetChangedFiles` and `GetChangedFilesWithStatus` now take a
  `context.Context` and a `gitdiff.Source{Provider, Recorder}`. The provider
  is the port's `ChangeProvider`; `gitdiff` imports no adapter and starts no
  process for the name-status question. A failure is a `*gitdiff.DiffError`
  carrying the port's `Outcome`, its `Problem` and the provider's error. Its
  text comes from a new `messages.go` catalog and still names the base.
- Statuses are the port's three kinds: `A`, `M`, `D`.
- `main` (`change_source.go`) resolves `git` on `PATH` to an absolute path and
  refuses a `git` inside the repository (from #21855). It bounds detection by
  a 5-minute deadline, which also reaches the BUILD-front `-G` pass, so a
  configuration include pointed at a FIFO can no longer hang it.
- `internal/gitrunner` runs the adapter's commands exactly: absolute program,
  given directory, exactly the given environment (never inherited), bounded
  stdout (an overflow is an error, never a truncated answer), null stdin.
  It returns stdout whatever the exit status and sets `Result.Quiet` only
  when git wrote nothing to standard error, which the adapter needs before
  it treats two histories as unrelated. When git fails, up to 512 bytes of its standard error go to the build
  tool's standard error, which is how a log keeps git's own reason.

## Behaviour that differs, all toward building more or the same

- **Shallow clones.** The adapter refuses a shallow repository, whose cut
  history can hide committed changes while git exits 0. Detection then has
  no answer and the run falls back (hash cache, or a full plan). The old
  code diffed shallow clones anyway. CI's detect job fetches full history,
  and the plan-less fallbacks unshallow first, so CI is unaffected; local
  shallow clones now build more.
- **No blanket two-dot retry.** The old code retried any failed `BASE...HEAD`
  as `BASE HEAD`. Now only a base that shares no history with `HEAD` is
  compared directly, by the adapter, and only after git has both said "no
  merge base" and walked both histories without an unreadable commit
  (`rev-list --count`; before git 2.45 a missing commit also reads as "no
  merge base"). An unknown base, a missing object or any other failure is
  no answer.
- **No global or system git config.** The adapter's environment is built
  from nothing. A repository that needs `safe.directory` from the user's
  global config (a checkout owned by another user) now fails detection and
  falls back.
- **Path rules.** The port refuses an answer with a path that is not portable
  (for example a `:`, `\`, `?`, a Windows device name, or a trailing dot), and
  then everything is treated as changed.
- **Type changes.** The port reports git's `T` as modified. `main`'s new
  `change_kinds.go` vetoes a modified path unless its checked-out entry is
  shown to be a regular file, so a metadata file that became a symlink or a
  submodule still propagates. A missing entry or any `Lstat` error is
  vetoed too (security review, LOW): not knowing only adds work, so a
  sparse checkout or an unreadable entry now propagates. A symlink whose
  target was edited now propagates too; a symlink that became a regular
  file may stay package-local.
- **The `-G` marker pass** asks only about `base...HEAD`. If that fails
  for any reason (an unrelated base included), every changed BUILD front is
  ordinary. The old code retried the two tips, which could miss a marker
  the branch removed when the base's later commits removed it too, and so
  keep that front package-local (security review, LOW).
  `TestMarkerPassNeverFallsBackToTheTips` pins this; restoring the retry
  fails it.

## Removed

- `gitdiff`'s own `--name-status -z` parser (`parseNameStatus`) and
  `runGit`. The adapter's strict parser refuses everything it refused; a test
  replays those inputs through the adapter.

## Tests

- The hostile-repository tests from #21848 run against the adapter path, with
  the production Runner, and pass unchanged, including the orphan-base
  commit-graph forgery.
- New: port-level tests with the simulated provider (`port_test.go`), a
  FIFO-include deadline test for detection, the Runner's contract with
  negative controls (`internal/gitrunner`), the composer's wiring, and an
  end-to-end type-change test whose negative control is the classifier
  without the veto.
- `TestUnreadableCommitCannotHideBranchChanges` deletes a commit object
  between the base and its merge base with the branch, where git 2.43's
  `merge-base` says "no merge base" and a direct diff drops the branch's own
  file; detection through the production assembly must fail. Its negative
  controls: the direct diff in the test, and the adapter with both of its
  checks removed (the test then sees only main's edit).
- A ratchet in `internal/gitrunner` fails if any non-test file other than
  package `main` imports the Runner or the git adapter, so reusable code
  stays on the port.
- `gitdiff` has no `fmt` import and no inline sentence in `gitdiff.go`; tests
  enforce both. `fmt` uses left in the files this change touched: 0 in
  `internal/gitdiff`, 0 in `internal/gitrunner`, 0 in `change_source.go` and
  `change_kinds.go`, and 146 in `main.go` (one call site changed; no `fmt`
  added).
