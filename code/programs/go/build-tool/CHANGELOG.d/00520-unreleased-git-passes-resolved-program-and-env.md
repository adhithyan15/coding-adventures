# Every git pass runs the resolved git with an environment built from nothing (#22197)

Follow-up to the source-control port move (#22198). The change list already
ran an absolute git with the adapter's environment built from nothing; the
build tool's other git passes did not, and the check that refuses a git
inside the repository compared path spellings.

## Security

- `resolveGit` (`change_source.go`) now compares places, not spellings. A
  git, or a `PATH` entry, that is a symlink into the repository, a path
  that reaches the repository through a symlinked parent, and a repository
  root spelled through a symlink are all refused. Three layers, any of
  which refuses:
  - the spellings, as found and as resolved, case-insensitively and on
    whole path components (`/work/repo2` is still not inside `/work/repo`);
  - the `filepath.EvalSymlinks` results for the program and the root (on
    Windows these also expand 8.3 short names and correct case);
  - identity: the resolved program and every directory above it are
    compared with the root by `os.SameFile`, which also sees
    case-insensitive disks, Unicode normalisation, bind mounts and subst
    drives.
  Each layer also looks at the found file's directory, with its symlinks
  resolved. Without that, a `PATH` alias outside the repository that leads
  into it (`/x/link` pointing to the repository), whose git is itself a
  symlink back out, would pass. The Perl port's security review (#22401)
  found it. The root as given is made absolute first, so a relative root
  still compares.
  A fourth layer walks the found path as the kernel resolves it, one name
  and one symlink hop at a time. Every directory a name is read from must
  pass the spelling and identity layers. Before, two cases passed:
  - a chain that passes through the repository part-way and ends outside
    (`/opt/bin/git` → `repo/tools/git` → `/tmp/x`);
  - a `PATH` directory under an alias that the repository turns into a
    symlink out (`/x/link/out`, with `repo/out` → `/tmp`).
  In both, the repository chose the program. A loop, a failed `lstat`, a
  junction or a drive-relative target refuses.
  A path that cannot be resolved or stat'ed refuses (no provider; the run
  builds more). The resolved path is what runs, so the file checked is the
  file started.
- The BUILD-front `-G` pass, the CI-workflow `--unified=0` patch and the
  three `ls-files` validators no longer run a bare `git`. Each call used to
  search `PATH` again and inherit the build tool's environment, so
  `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`,
  `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_CONFIG_*`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` could make git succeed with a
  smaller answer. They now run the git `main` resolved once, with
  `gitadapter.Environment(repoRoot)`.

## Changed

- `internal/gitexec` exposes `Git{Program, Env}` with `Command`,
  `CommandContext` and `Environment` methods, in place of the package-level
  `Command`, `CommandContext` and `Env`. It reads no environment variable
  and searches no `PATH`. A non-absolute `Program` gives a command that
  fails with `ErrNoProgram`; a nil `Env` is empty, never inherited. Its own
  hardening variables are still appended last.
- `main` builds that value once (`newHostGit`) and passes it to the
  adapter (`newChangeSource(git, repoRoot, diagnostics)`), to
  `gitdiff.Source.Git` (the `-G` pass), to
  `gitdiff.AnalyzeCIWorkflowChanges(git, repoRoot, diffBase)` and to
  `validator.ValidateNoTrackedNodeModules`, `ValidateNoExecutedMetadata`
  and `ValidateBuildFrontInvocations`, which take it as their first
  argument.
- With no trustworthy git (the zero `Git`), every pass fails closed: no
  change list, every changed BUILD front ordinary, every toolchain for a
  ci.yml edit, and each validator fails instead of passing.

## Behaviour that differs

- These passes no longer read the operator's global or system git config,
  `safe.directory` included, exactly as the change list has not since
  #22198. No CI job runs in a container.
- The validators now fail when the only git on `PATH` lies inside the
  repository; before, they ran it.

## Tests

- Each pass ignores a redirect set in the test's own environment
  (`GIT_DIR` with `GIT_WORK_TREE` for all; `GIT_INDEX_FILE` for the
  validators; `GIT_OBJECT_DIRECTORY` for the ci.yml patch), each with a
  plain-git negative control that proves the redirect is live.
- Each pass runs an injected wrapper program and never a git planted on
  `PATH`; the zero `Git` fails each pass closed.
- End to end through `run()`: an inherited `GIT_INDEX_FILE` does not hide
  a tracked `node_modules` file from `-validate-build-files`, and an
  inherited `GIT_DIR` does not hide a shared ci.yml edit.
- `resolveGit` refuses a symlinked git, a symlinked parent and a git
  inside a symlinked root, fails closed on unresolvable paths, and keeps a
  `repo2` sibling outside `repo`.
