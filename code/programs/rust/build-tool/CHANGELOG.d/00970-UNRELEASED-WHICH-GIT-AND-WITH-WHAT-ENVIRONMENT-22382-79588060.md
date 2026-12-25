## Unreleased - which git, and with what environment (#22382)

- **Git found by the tool itself.** `gitexec.rs` looks git up only in absolute
  `PATH` entries (`git.exe` on Windows), instead of `Command::new("git")`, which
  searched `PATH` at start time. It starts the file with every symlink resolved.
- **A git the repository holds or chose is refused**, not skipped for a later
  one. The checks mirror the Go build tool's `resolveGit`: spellings on whole
  path components with case ignored, resolved paths, device and inode at every
  directory above the program, and a walk of the lookup one name and one
  symlink hop at a time. Every step that cannot answer refuses, and the run
  then builds more.
- **Environment built from nothing.** Git no longer inherits the build tool's
  environment, so a caller's `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_CONFIG_PARAMETERS` or `GIT_EXEC_PATH` cannot reach it. It gets the old
  hardening plus `GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL=/dev/null`,
  `GIT_PAGER=cat`, `LC_ALL=C`, `GIT_CEILING_DIRECTORIES` at the resolved root's
  parent (a parent holding `:` or `;` is refused) and, on Windows,
  `SYSTEMROOT`. It starts in that same resolved root.
- **Behaviour change:** the operator's system and global git configuration,
  including `safe.directory`, is no longer read, as in the other ports. In a
  checkout owned by another user git now fails, and the build tool falls back
  to its hash cache (`.build-cache.json`); with no cache it builds everything.
- Stable Rust exposes no file identity on Windows, so there the identity check
  compares canonical paths instead of volume and file index.
