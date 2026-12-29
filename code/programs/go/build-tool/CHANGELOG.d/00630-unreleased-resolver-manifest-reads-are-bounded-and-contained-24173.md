## Unreleased - resolver manifest reads are bounded and contained (#24173)

- The dependency resolver read every package manifest with `os.ReadFile`
  before anything had validated it, so a committed
  `pyproject.toml -> /dev/zero` ran the tool out of memory, and a link could
  read a file outside the checkout. It now reads only through an injected
  `resolver.RepoFiles` (in the command, `internal/buildfile` rooted at the
  repository): regular files, inside the repository, at most 1 MiB.
- A manifest that is present but refused stops the run and is named
  (`METADATA_UNREADABLE`, or the existing Cargo and Mosaic errors). Only an
  absent file means "declares nothing".
- The exemption ledger, `evidence.bindings`, the CI gate registry (1 MiB), the
  shard weights (4 MiB), the build cache (16 MiB; refused means a warning and
  a full rebuild), `adj-package.json` and the executor's `package.json` are
  read the same way.
- `ResolveWithTestTriggersAgainst` now takes the repository root and reader.
  `ResolveDependencies`, `ResolveWithTestTriggers` and `BuildKnownNames` were
  only used by tests and are now test helpers. A new test that calls
  `resolver.ResolveDependencies` should call `resolveDependencies`.
- The child-process tests cap the child's address space on Linux as well as
  its run time.
