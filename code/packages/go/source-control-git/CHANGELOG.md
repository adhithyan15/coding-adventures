# Changelog

## [Unreleased]

### Fixed

- The BUILD fuzz passes are bounded by executions, not by a clock (#22702):
  `FuzzParseNameStatus` 200000x. Under Go 1.26.1 a `-fuzztime` duration that
  expires can fail the run with `context deadline exceeded` and no failing
  input. A failing input still fails the build.

### Tests

- `TestRealGitGraftsCannotHideACommit` forges a DAG (#22524). Its one graft
  line, `base X`, where X's real parent is base, made the two each other's
  ancestors, and git's date-ordered merge-base walk then answered by which
  second each commit landed in. X now also gets base's own parent. The
  entry below blamed the macOS runner's git. The cycle explains what it
  saw, so that conclusion was unsupported; no macOS binary has been retested.
- The graft is checked with `rev-list --parents`. If it did not take, the
  test fails unless `BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS=1`, which turns it
  into a SKIP. It used to SKIP by itself.
- New `TestRealGitReplaceRefsCannotHideACommit`: the same forgery with
  `git replace --graft`. Its negative control always runs.
- `TestRealGitGraftsCannotHideACommit` decides whether the graft trap took
  with the command the attack is about, the adapter's own command minus
  `GIT_GRAFT_FILE`, instead of `rev-list --parents` (#22505). The macOS
  runner's git 2.56.1 applied the graft to `rev-list` but not to the diff,
  so the negative control was "not fooled" and the test failed on every PR
  that built this package there. Fooled (only `y.txt`) shows the attack, and
  the adapter must still answer both files. Both files means this git did
  not apply the graft to the diff: the test checks the adapter's answer and
  then SKIPs visibly. Any other answer fails. On Linux the control is still
  fooled. With `GIT_GRAFT_FILE` removed from the adapter, the test still
  fails (checked by hand).

### Security

- "No merge base" is no longer trusted on its own (security review of
  #21781). Before git 2.45, `merge-base` that cannot read a commit it walks
  (a deleted loose object, a damaged pack) prints `error: Could not read`
  and exits 1, exactly as for unrelated histories; the direct diff then
  silently dropped the changes To shares with From's later commits.
  - A new step, `StepReadableHistory`, runs
    `rev-list --count --end-of-options FROM TO --` (room 21 bytes) before
    the direct diff. Only exit 0, a bare count and a quiet standard error
    count as proof; a missing commit makes it exit 128.
  - `Result` gains `Quiet`: the Runner watched standard error and git wrote
    nothing. Both checks require it, so a Runner that does not watch makes
    unrelated histories fall back instead of being answered.
  - The Runner contract now says output is returned whatever the exit
    status, so "printed nothing" cannot pass because a Runner dropped it.
  - `HistoryCheck` returns the exact command. `gittest.Runner` answers the
    step (`History`, `HistoryExitCode`, `HistoryReadable`) and scripts
    standard error per step (`Noisy`).
  - `TestRealGitUnreadableCommitIsNotUnrelated` reproduces the case on a
    real repository, with a Runner that sees git's complaint and one that
    claims git was quiet; it fails without the walk. The scripted tests
    fail with either check removed.

### Added

- `Environment(repoRoot)` returns a fresh copy of the complete environment
  every command carries: the hardened variables plus
  `GIT_CEILING_DIRECTORIES`, nothing from the host (issue #22197). The Go
  build tool's remaining direct git passes use it, instead of inheriting
  the build tool's environment. `Git.command` now builds its environment
  through it, so the two cannot drift; an unclean root is still
  `ProblemInvalidConfig`. `TestEnvironmentIsTheCommandsEnvironment` checks
  that it equals a command's environment, is a copy, and refuses the same
  roots.
- Revisions with no common ancestor are answered, not refused (issue
  #21781, KILN19 §3 and §6.1).
  - Git refuses `FROM...TO` when the two share no history, such as an
    orphan base. The port's answer for that case is "compare with From
    itself", the same as for a store without ancestry.
  - Only after the diff exits non-zero, the adapter runs
    `merge-base --end-of-options FROM TO` (new `StepSharedPoint`). Only
    git's exact "no merge base" answer (exit 1, no output) leads to the
    direct comparison `diff … --end-of-options FROM TO --` (new
    `StepDirectDiff`). Every other answer keeps the original failure, so an
    unknown revision or a missing object still falls back to "everything
    changed".
  - Both commands carry the same global options and environment as the
    diff; the direct diff differs from it only in the range argument.
  - The shallow check still runs first, so a shallow repository is refused
    before git is asked about a merge base.
  - This replaces the Go build tool's own retry of any failed three-dot
    diff as a two-dot diff, which `gitdiff` dropped when it moved onto the
    port.
- `SharedPointCheck` and `DirectCommand` return the exact commands, like
  `Command` and `ShallowCheck`.
- `gittest.Runner` answers the two new steps (`SharedPoint`,
  `SharedPointExitCode`, `Direct`, `DirectExitCode`), with
  `SharedPointFound` and `NoSharedPoint`.

### Security

- `.git/info/grafts` can no longer rewrite the parents git sees.
  - Grafts could make a branch commit look like an ancestor of the base.
    The merge base then moved past it, its changes dropped out of
    `FROM...TO`, and git still exited 0.
  - The environment now sets `GIT_GRAFT_FILE` to the null device.
  - `-c advice.graftFileDeprecated=false` keeps the hint git prints about
    that setting off stderr.
- `-c core.commitGraph=false` stops `.git/objects/info/commit-graph` from
  doing the same.
  - Git trusts the parents recorded in that file for commits it reaches by
    walking, without checking the file's checksum. Twenty forged bytes hide
    a commit.
  - `GIT_TEST_COMMIT_GRAPH` is not needed: the adapter's environment is
    built from nothing, so it cannot inherit a value that turns the graph
    back on.
- The adapter refuses to answer for a shallow repository, with the new
  `ProblemShallowRepository`.
  - `.git/shallow` makes the commits it lists parentless, and no setting
    turns it off. A cut can move the merge base back, so committed changes
    vanish from `FROM...TO` while git exits 0. An honest shallow CI clone
    can do this by accident.
  - Before the diff, `Changes` now runs `rev-parse
    --is-shallow-repository`, with the same global options and environment.
    Only the exact answer `false\n` lets the diff run.
  - New API for this:
    - `Git.ShallowCheck`, the exact check command;
    - `Command.Step` with `StepShallowCheck` and `StepDiff`;
    - `gittest.Runner.Shallow` and `ShallowExitCode`, with
      `gittest.FullRepository` as the default answer.
  - The global options moved into their own list, so the check and the diff
    share them.
- Real-git tests (`ancestry_test.go`) cover the grafts, the forged
  commit-graph and `.git/shallow` (forged, and an honest `--depth 1` clone).
  - Each first runs a negative control that must be fooled: the adapter's
    own command minus the one setting (for `.git/shallow`, the bare diff)
    answers less and exits 0.
  - Each then shows that the adapter answers every change or, for a
    shallow repository, refuses.
  - The commit-graph forger (`forgeGraphParents`) now changes only the
    parents and keeps the rest of the file consistent with them. It
    recomputes every commit's topological level, its corrected commit
    date (the `GDA2` chunk, or `GDAT` in gits before 2.36) and the
    trailing checksum. On CI's git 2.56.1 the plain git exited 128 on the
    earlier, parents-only forgery, which proved nothing.
  - The test first forges with no changes and requires the file to come
    back byte for byte as git wrote it. That checks the recomputation
    against git's own values.
  - The forger fails the test on any chunk it would leave stale (such as
    Bloom filters or a split chain), on a corrected date that needs the
    overflow chunk, and on a truncated file.
  - The forger also makes git's read-only file writable first, so the
    test runs as a non-root user.
  - A negative control that fails now shows git's stderr. The grafts test
    creates `.git/info` itself, for a git installed without templates.
- The package docs now state the threat-model limit. With the shallow
  check, these settings cover repository config and info files. A `.git`
  that is rewritten outright (refs, packed-refs, loose objects, pack
  indexes, `multi-pack-index`, alternates) can still make an answer say
  less. What holds even then is that no program runs and nothing is
  fetched.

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
