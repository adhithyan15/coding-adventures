## Unreleased - which git, and with what environment (#22382)

- The inside checks also look at the found file's directory, with its
  symlinks resolved, both by spelling and by identity. Suppose a `PATH`
  entry reaches the checkout through an alias outside it (`/x/link` points
  to the repository), and its git is itself a symlink back out. Before,
  that passed: neither the found spelling nor the resolved file was inside.
  The Perl port's security review found this (#22401).
- **The path is also walked the way the kernel resolves it,** one name and
  one symlink hop at a time. Every directory a name is read from must be
  outside the root by spelling and by identity.
  - **What this catches.** A chain that passes through the repository
    part-way and ends outside it (`/opt/bin/git` → `repo/tools/git` →
    `/tmp/x`). A `PATH` directory under an alias that the repository turns
    into a symlink out (`/x/link/out`, where `repo/out` → `/tmp`). Both
    passed before, yet the repository chose the program.
  - **What refuses.** A loop, a failed `lstat` or `readlink`, a junction
    or other non-symlink reparse point, or a drive-relative target.
  - **Windows link targets.** `os.readlink` returns an absolute target
    with the verbatim prefix (`\\?\C:\...`, `\\?\UNC\...`). The walk
    drops it before comparing, so the spelling check sees `C:\...` as the
    root is written. Windows CI caught this: with the prefix kept, a hop
    into the repository passed the spelling check alone. The identity
    check in `resolve_git` still refused it. Only a drive form
    (`\\?\C:\`) or a UNC server and share is rewritten. The walk refuses
    any other verbatim or device form (`\\?\Volume{...}`,
    `\\?\GLOBALROOT`, a bare `\\?\UNC`, `\\.\`). It also refuses a
    component the kernel and Win32 would read differently, the UNC server
    and share included: empty, `.`, `..`, a trailing dot or space, `/`,
    `:`, `?` or `*`, or a DOS device name (`NUL`, `nul .txt`, `COM¹`).
- `gitexec` now finds git itself, and only in absolute `PATH` entries.
  Before, it started a bare `"git"`. On Windows, process start searches
  the current directory first, which is usually the repository root.
  A relative `PATH` entry (`""`, `.`, `bin`) would also find a git
  checked into the repository. On Windows only `git.exe` is accepted: a
  `.bat` or `.cmd` would run through `cmd.exe`.
- The git that runs is the resolved file (`os.path.realpath`,
  `strict=True`). It is refused when it is, or lies under, the repository
  root. Three checks compare them, and any one of them refuses:
  - the spelling of each path, case ignored, on whole path components;
  - the paths with symlinks resolved;
  - file identity, by `os.stat` of the program and each directory above
    it.

  A path that cannot be resolved, or a stat that fails, also refuses. With
  no trustworthy git, `run_git` and `diff_commits` raise
  `FileNotFoundError`, as if git were not installed. Every caller already
  builds more in that case.
- The environment is built from nothing instead of inherited. It holds:
  - the old hardening;
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and
    `GIT_PAGER=cat`;
  - `GIT_CEILING_DIRECTORIES` set to the parent of the resolved root, so
    git never borrows an enclosing repository;
  - `SYSTEMROOT`, on Windows only.

  A caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` can no longer redirect a pass
  or start a program. The operator's global `safe.directory` is no longer
  read either, as in the Go build tool (#22197). A checkout owned by
  another user now makes git refuse, and the run builds more.
- `git_env` now takes the repository root. It returns `None` when the root
  cannot be resolved, is a file-system root, or has a parent holding `:`
  or `;`. Git splits `GIT_CEILING_DIRECTORIES` at those characters, so
  such a parent would silently stop being a ceiling. The Go adapter
  refuses the same characters.
- On Windows the resolved program must itself be an `.exe`: a `git.exe`
  symlink could resolve to a `.cmd` that `cmd.exe` runs. The image is also
  passed as `executable=`, so Windows never re-parses the command line to
  choose the program.
- New tests:
  - each redirect variable is shown to move plain git's answer, and not
    the build tool's;
  - the ceiling stops at the root;
  - a git planted in the checkout, reached through `PATH`, a symlink or a
    symlinked root, is refused, and an end-to-end change list falls back
    without running it;
  - each inside check refuses on its own;
  - the program that runs is the resolved path, with exactly the built
    environment.
- Negative controls: inheriting the environment, dropping the ceiling,
  running a bare `git`, disabling the inside checks, accepting relative
  `PATH` entries, dropping the ceiling-separator check, dropping the
  Windows `.exe` check, and dropping `executable=` each fail at least one
  test.

