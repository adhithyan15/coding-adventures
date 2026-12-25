## Unreleased - git anywhere in the enclosing checkout is refused (#22382)

- **A git anywhere in the enclosing checkout is refused.** "Inside the
  repository" now means inside any work tree that holds the root (each
  directory above it with a `.git` entry), as resolved and as given, not only
  inside the root. A submodule, a nested worktree or a `--root` subdirectory
  no longer leaves the rest of the outer checkout trusted. Same walk as the
  TypeScript tool.
- **Tests.** Submodule, subdirectory-root and aliased-root cases, and one test
  each that fails without the spelling check on the found path or the identity
  check on the program.
- **Documented limit.** Where `stat` reports no inode numbers (older Windows
  Perls), the identity check abstains, so an alias no spelling undoes, such
  as a UNC admin share into the checkout, is not recognised.
