## Unreleased - git anywhere in the enclosing checkout is refused (#22382)

- **A git anywhere in the enclosing checkout is refused.** "Inside the
  repository" now means inside any work tree that holds the root (each
  directory above it with a `.git` entry), as resolved and as given, not only
  inside the root. A submodule, a nested worktree or a `--root` subdirectory
  no longer leaves the rest of the outer checkout trusted. Same walk as the
  TypeScript tool.
- **Tests isolate each refusal layer.** The relative-entry case was vacuous
  (nothing was reachable through `.`); it now plants a git a relative entry
  reaches from the test's working directory. Layers 1 to 3 moved into
  `ends_outside`, so removing the identity check on the program, the spelling
  check or the absolute-entry filter each fails a test.
- **Documented limit.** Stable Rust exposes no file identity on Windows, so an
  alias that canonicalising keeps, such as a UNC admin share into the
  checkout, is not recognised there.
