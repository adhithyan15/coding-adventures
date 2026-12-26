## Unreleased - which git, and with what environment (#22382)

- `capture`'s reader threads are made by `quiet_reader`, which sets
  `report_on_exception = false`. When `drain` closes a pipe that someone
  else holds open, the read ends in `IOError`. `drain` already handles that
  at join, but Ruby also printed "terminated with exception" on standard
  error. macOS CI showed it.
- `test_walks_outside` checks both spellings of the root, as `resolve_git`
  does. On macOS the temp dir is under a symlink (`/var` → `/private/var`).
  The walk resolves it, so a lambda that knew only the unresolved spelling
  never saw the repository, and the walk raised `ENOENT` further on. The
  code was right; the test was not.
- The inside checks also look at the found file's directory, with its
  symlinks resolved, both by spelling and by identity. A `PATH` entry can
  reach the checkout through an alias outside it (`/x/link` pointing at the
  repository). Before, a git there that was itself a symlink back out
  passed every check, because neither the found spelling nor the resolved
  file was inside. The Perl port's security review found this (#22401).
- `walks_outside?` also walks the found path the way the kernel resolves
  it, one name and one symlink hop at a time. Every directory a name is
  read from must be outside the root by spelling and by identity. Two cases
  passed before, though in both the repository chose the program:
  - a chain that passes through the repository part-way and ends outside
    it (`/opt/bin/git` → `repo/tools/git` → `/tmp/x`);
  - a `PATH` directory under an alias that the repository turns into a
    symlink out (`/x/link/out`, with `repo/out` → `/tmp`).

  A loop, a failed `lstat` or `readlink`, or a drive-relative target
  refuses. Drive prefixes are parsed only on Windows.
- `GitExec` now finds git itself, and only in absolute `PATH` entries. Before,
  it started a bare `"git"`. A relative `PATH` entry, or Windows' implicit
  current directory, would find a git checked into the repository. On
  Windows only `git.exe` is accepted.
- The git that runs is the resolved file (`File.realpath`). It runs through
  the `[program, argv0]` form, so there is no shell and no second `PATH`
  search. On Windows the resolved file must also be an `.exe`.
- A git that is, or lies under, the repository root is refused. Any one of
  three checks refuses:
  - the spelling, case ignored, on whole path components;
  - the resolved path;
  - file identity, by `File.identical?` after a `File.stat` that must
    succeed, because `File.identical?` answers false on an error.

  A step that cannot answer also refuses. With no trustworthy git, every
  command returns a failed `Result`, as if git were not installed, and
  every caller already builds more.
- The environment is built from nothing and passed with `unsetenv_others`.
  Before, it was merged over the inherited one. It holds:
  - the old hardening;
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and
    `GIT_PAGER=cat`;
  - `GIT_CEILING_DIRECTORIES` set to the resolved root's parent. A parent
    holding `:` or `;` is refused, because git splits the list there.
  - `SYSTEMROOT`, on Windows only.

  A caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` no longer reaches git. The
  operator's global `safe.directory` is not read either, as in the Go build
  tool (#22197).
- `git_env` now takes the repository root and returns the whole environment,
  or `nil`.
- New tests:
  - each redirect variable is shown to move plain git's answer, and not
    the build tool's;
  - the ceiling stops at the root, also under an `a:b` parent;
  - a planted git is refused whether reached through `PATH`, a symlink or a
    symlinked root, and an end-to-end change list falls back without
    running it;
  - each inside check refuses on its own;
  - the identity walk raises rather than answering false;
  - the program, argv0, environment and `unsetenv_others` are exactly as
    built.
- Negative controls, each caught by at least one test:
  - inheriting the environment;
  - dropping the ceiling;
  - running a bare `git`;
  - disabling the inside checks;
  - accepting relative entries;
  - dropping the separator check;
  - dropping the `.exe` check;
  - skipping either `File.stat`.
- Tests stub with a small local helper, because Minitest 6 dropped
  `minitest/mock`.

