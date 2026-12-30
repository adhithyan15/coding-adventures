## Unreleased - hardened git (#21847)

### Security

- Every git command now goes through the new `GitExec.pm`. The repository's
  own `.git/config` and info files can no longer make the build tool's git:
  - **run a program:** external diff, textconv, fsmonitor, hooks, or a clean
    filter (diffs compare two commit ids, never the working tree);
  - **fetch:** a lazy fetch from a partial clone, or any transport. This
    covers https, where `http.*` keys could overwrite a file through a cookie
    jar;
  - **answer with less:** through color, a binary attribute,
    `core.worktree`, `diff.relative`, `.git/info/grafts`, a forged
    commit-graph, `diff.interHunkContext` or a submodule's own config.
- The arguments and environment match the Go, Python, Ruby, TypeScript and
  Rust build tools. Revisions are resolved to commit ids first
  (`rev-parse --verify --end-of-options <rev>^{commit}`), so a revision
  spelled like an option is refused. Git reads the null device as standard
  input and starts without a shell, and every call has a 30-second deadline.
  A blocked git costs one deadline, not one per step.
- On Unix, git starts in a session of its own, with no controlling
  terminal, and every inherited descriptor above 2 is closed. So a config
  include of `/dev/tty` or `/dev/fd/N` cannot read the build tool's input.
  Python's `close_fds=True` does the same.

### Fixed

- **A shared `ci.yml` edit was read as no change.** The ci.yml patch was read
  through a shell command whose `-C` argument held a literal `\Q...\E`, so
  git always failed. The empty answer then read as "no toolchain changed":
  a shared edit (`runs-on:`, say) rebuilt nothing. The shell command also
  interpolated `--diff-base` unquoted.
- **An unreadable `ci.yml` patch now means a full rebuild with every
  toolchain.** This covers no answer, an empty patch for a listed file, a
  timeout, or a header with no hunk (binary, mode-only).
- **A changed `ci.yml` line that looks like a file header is now
  classified.** Inside a hunk, a removed `-- x` reads `--- x` and an added
  `++ x` reads `+++ x`. These were skipped as headers, so the edit went
  unread. Only lines between `diff --git` and the first `@@` are skipped
  now.
- **No change list now means a full rebuild.** Before, a git failure (an
  unknown `--diff-base`, a missing object) printed "No packages changed"
  and built nothing. The new `GitDiff::change_list` returns undef for "no
  answer" and `[]` for "nothing changed"; `changed_files` keeps its list
  form.

### Added

- `t/18-gitexec.t` adds 33 tests. Each trap is planted in a real repository
  and first fools a plain git (the negative control). Layer tests show each
  setting holds on its own, and a ratchet allows only `GitExec.pm` and
  `Executor.pm` to start programs.

