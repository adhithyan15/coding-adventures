## Unreleased - git runs on native Windows

### Fixed

- `GitExec.pm` now captures git's output through temporary files and a
  polled `waitpid(WNOHANG)` on native Windows, where `select()` cannot watch
  a pipe. Before, every call there spun to its deadline and reported
  `timed_out`, so each diff fell back to a full rebuild. The
  `capture => 'files' | 'pipes'` option of `run_git` and `diff_commits`
  selects the path (default: 'files' on Windows only), so Linux tests
  exercise it too. It is an option, not a package variable, so tests choose
  it without reaching into the module (CI-S16 R4).
- `t/18-gitexec.t` gains a subtest running the file-capture path.

### Security

- The file-capture path resolves git itself: absolute PATH entries only,
  never one inside the checkout or the current directory, because Windows
  would otherwise search the current directory first and could run a
  planted `git.exe`.
- A failed seek, read or close of git's output is now a failure, not an
  empty answer with `ok=1` (which would have built less).
- The reap after a timeout kill is bounded too, so a kill that fails cannot
  hold the build tool past its deadline.

