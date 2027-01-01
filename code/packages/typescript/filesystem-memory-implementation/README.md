# `@coding-adventures/filesystem-memory-implementation`

In-memory `Map`-backed implementation of `code/specs/contracts/filesystem/filesystem.warrant` (`VER37` §6, §9 / `VER39`).

- Exports **only** `createMemoryFileSystemFactory()` (plus the sealed `MEMORY_FILESYSTEM_CERTIFICATE` artifact); no concrete class is exported (`VER37` D17).
- Passes `100%` of `filesystem-test-kit`'s downward verification ladder (24 unit/promise checks, 200 stateful PBT trials, 256 hostile fuzz inputs, and 5 CWE closure suites) and ships a certificate that pairs the test evidence with `drat-check`-verified proofs for bounded filesystem models.

The certificate pins the contract source, sorted fully qualified operation names (one
per LF-terminated line), the test kit's `src` files (an ordered JSON array of path and
text pairs), and the implementation source. The conformance test recomputes these
digests against the reviewed certificate body.
