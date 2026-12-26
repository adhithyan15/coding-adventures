## Unreleased - git runs with an environment built from nothing (#22382)

Ports the Python build tool's `git_env` to `src/gitexec.ts`.

- **The environment is built from nothing instead of inherited.** Before,
  `gitEnv()` was `{ ...process.env, ...HARDENED_ENV }`, so every variable
  the hardening did not override reached git: `GIT_DIR`, `GIT_WORK_TREE`,
  `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_CONFIG_PARAMETERS`,
  `GIT_CONFIG_COUNT`/`KEY_n`/`VALUE_n`, `GIT_EXTERNAL_DIFF`,
  `GIT_EXEC_PATH`, `GIT_CEILING_DIRECTORIES`, and `HOME`, which locates
  the global configuration. Git now gets exactly:
  - the old hardening;
  - `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null` and
    `GIT_PAGER=cat`, the same `HARDENED_ENV` as the Python port.
    `--no-pager` already kept the pager off; `GIT_PAGER` is a second layer.
    Without `HOME` git would not find the global file anyway; the two
    config variables say so outright;
  - `GIT_CEILING_DIRECTORIES` set to the parent of the resolved root
    (`fs.realpathSync.native`, now shared with `resolveGit` as
    `realPath`), so git never borrows an enclosing repository;
  - `SYSTEMROOT`, on Windows only.

  `PATH` is not passed: git is started by the absolute path `resolveGit`
  chose and finds its own helpers through its built-in exec path. The
  operator's system and global configuration, `safe.directory` included,
  are no longer read, as in the Go and Python build tools. A checkout owned
  by another user now makes git refuse, and the run builds more.
- `gitEnv` now takes the repository root (and, for tests, whether to apply
  the Windows rule). It returns `undefined` when the root cannot be
  resolved, is a file-system root, or has a parent holding `:` or `;` after
  the drive: git splits `GIT_CEILING_DIRECTORIES` at those characters, so
  such a parent would silently stop being a ceiling. `capture()` then fails
  closed with "no git ceiling for this repository root" before spawning,
  because `spawnSync` with `env: undefined` would hand git all of
  `process.env`.
- New tests:
  - `GIT_DIR`, `GIT_INDEX_FILE`, `GIT_WORK_TREE`, `GIT_CONFIG_PARAMETERS`
    and `GIT_CONFIG_COUNT` set in `process.env` each move plain git's
    answer (the negative control), and not `runGit`'s or `diffCommits`'s;
  - a sentinel and every variable above do not reach `gitEnv`'s result,
    whose keys are exactly the expected set, nor a child started with it;
  - `SYSTEMROOT` is kept on Windows only, checked on every platform;
  - the ceiling is the parent of the resolved root, through a symlink too,
    and a subdirectory that is not a repository does not borrow the
    enclosing one;
  - a missing root, a file-system root and a parent holding `:` or `;`
    give no environment, and `runGit` refuses before spawning.
- Tests that run one hardening layer by itself now start the git
  `resolveGit` trusts with `gitEnv(root)`, exactly as `capture()` does,
  instead of `git` by name with the inherited environment.
- Git starts in the resolved repository directory: the same realpath the
  ceiling is measured from. Before, git started in the directory as the
  caller spelled it. On Windows, a junction in that spelling would put git's
  walk-up outside the ceiling. On every platform, a symlink swapped between
  the two reads had the same effect. Found by this change's security review
  (LOW).
- The submodule layer test now checks that git ran (`status === 0`), and
  that with both layers dropped the same spawn does start the child diff.

