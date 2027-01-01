# `@coding-adventures/filesystem-memory-implementation`

In-memory `Map`-backed implementation of `code/specs/contracts/filesystem/filesystem.warrant` (`VER37` §6, §9 / `VER39`).

- Exports **only** `createMemoryFileSystemFactory()` (plus the sealed `MEMORY_FILESYSTEM_CERTIFICATE` artifact); no concrete class is exported (`VER37` D17).
- Passes `100%` of `filesystem-test-kit`'s downward verification ladder (24 unit/promise checks, 200 stateful PBT trials, 256 hostile fuzz inputs, and 5 CWE closure suites) and carries `filesystem-memory-implementation.warrant.cert` binding live source hashes and `drat-check`-verified `constraint-vm` UNSAT proof digests.
