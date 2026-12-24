## Unreleased - which git, and with what environment (#22382)

- **Git found by the tool itself.** `GitExec` looks git up only in absolute
  `PATH` entries, on both capture paths. Before, the pipe path exec'd a bare
  `git`, which searched `PATH` at exec time. A relative entry, or a
  `PATH` that a build step had edited, could reach a git checked into the
  repository. On Windows only `git.exe` is looked for, and the file it
  resolves to must be an `.exe`.
- **The resolved file is what runs.** The program run is the file found with
  every symlink resolved (`Cwd::abs_path`), exec'd by absolute path: no
  shell, and no second search. It is returned in the platform's own spelling
  (`File::Spec->canonpath`), so on Windows `C:\...` rather than the `C:/...`
  that `abs_path` writes, as the other ports return it. The first absolute entry holding a git
  decides. If that git is inside the repository it is refused, not skipped,
  so a planted git cannot steer the search to a later entry.
- **Three inside checks, and any one refuses** a git that is, or lies under,
  the repository root. Each looks at the file as found, the file resolved,
  and the found file's directory resolved, so a `PATH` alias outside the
  checkout that leads into it is caught. The root is compared both as given
  (made absolute, so the default `.` compares) and resolved. The checks
  are:
  - the spelling as found;
  - the resolved spelling, with slashes unified, case ignored and whole
    components compared;
  - `stat` identity at every directory above the program.

  A failed `stat` refuses. Where `stat` reports no inode numbers, the
  identity check abstains.
- **Refusal is a failed result.** With no trustworthy git every call returns
  a failed result, as if git were missing, and callers build more.
- **No current-directory check.** The old file-capture path also skipped
  `PATH` entries under the current directory. That check is gone: the
  search never depends on the current directory, and when run from `/` it
  refused every entry.
- **Environment built from nothing.** Both paths replace the whole
  environment. Before, the hardening was merged over the inherited
  environment. The new environment is:
  - the old hardening;
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and
    `GIT_PAGER=cat`;
  - `GIT_CEILING_DIRECTORIES` set to the resolved root's parent. A parent
    holding `:` or `;` is refused, because git splits the list there.
  - `SYSTEMROOT`, on Windows.
- **`_walks_outside` resolves the found path as the kernel does,** one name
  and one symlink hop at a time. Every directory a name is read from must
  be outside the root by spelling and by identity. Two cases passed every
  other check, although in both the repository chose the program:
  - a chain that passes through the repository part-way and ends outside
    (`/opt/bin/git` → `repo/tools/git` → `/tmp/x`);
  - a `PATH` directory under an alias that the repository turns into a
    symlink out (`/x/link/out`, with `repo/out` → `/tmp`).

  A loop, a failed `lstat` or `readlink`, or a drive-relative target
  refuses. Drive prefixes are parsed only on Windows.
- **`GIT_ALLOW_PROTOCOL` is now `none`, not empty.** Git allows only the
  names listed, and `none` names no transport. On Windows, Perl passes a
  child no variable at all for an empty value, so the repository's
  `protocol.*.allow` settings applied again there.

  A caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` no longer reaches git. The
  operator's global `safe.directory` is no longer read either, as in the Go
  tool (#22197).
- **API change.** `git_env($root)` now takes the repository root. It returns
  the whole environment, or the empty list when the root has no ceiling.
  `resolve_git($root, @search)` replaces `_git_program`.
- **New tests:**
  - each redirect variable moves plain git's answer and not the build
    tool's;
  - the ceiling stops at the root, and a root under an `a:b` parent gets
    no git;
  - a planted git is refused whether reached through `PATH`, a symlink, a
    symlinked search entry or a symlinked root, and an end-to-end change
    list falls back without running it;
  - each of the three inside checks refuses where the other two do not;
  - an identity step that cannot stat dies rather than answering "outside";
  - a stand-in git that prints its environment sees exactly the built
    environment, on both paths.
- **Negative controls,** each caught by at least one test:
  - inheriting the environment, on either path;
  - dropping the ceiling;
  - exec'ing a bare `git`;
  - dropping either spelling check, or the identity check;
  - letting the identity check fail open;
  - accepting relative entries;
  - skipping a planted git instead of refusing it;
  - dropping the separator or `.exe` check;
  - ignoring a failed `stat`.

