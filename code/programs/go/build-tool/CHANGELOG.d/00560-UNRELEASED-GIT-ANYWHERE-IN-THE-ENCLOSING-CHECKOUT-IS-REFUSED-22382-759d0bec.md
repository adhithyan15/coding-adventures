### Unreleased - git anywhere in the enclosing checkout is refused (#22382)

- **A git anywhere in the enclosing checkout is refused.** "Inside the
  repository" now means inside any work tree that holds the root (each
  directory above it with a `.git` entry), as resolved and as given, not only
  inside the root. A submodule, a nested worktree or a `--root` subdirectory
  no longer leaves the rest of the outer checkout trusted. Same walk as the
  TypeScript tool.
- **Tests.** Submodule, subdirectory-root and aliased-root cases. A test with
  a relative `PATH` entry that really reaches a git (the old case used a fake
  that returned no path). Layers 1 to 3 moved into `endsOutside`, so the
  spelling check and each identity check have a test that fails without it.
