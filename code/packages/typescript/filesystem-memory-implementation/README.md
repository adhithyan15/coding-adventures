# `@coding-adventures/filesystem-memory-implementation`

In-memory `Map`-backed implementation of `code/specs/contracts/filesystem/filesystem.warrant` (`VER37` §6, §9 / `VER39`).

- Exports **only** `createMemoryFileSystemFactory()` (plus the sealed `MEMORY_FILESYSTEM_CERTIFICATE` artifact); no concrete class is exported (`VER37` D17).
- Ships a certificate built from 23 unit and promise checks, 200 seeded property trials, 256 fuzz trials, and suites for five CWE classes. It records separate DRAT proofs for bounded filesystem models.

The certificate pins the contract source, sorted fully qualified operation names (one
per LF-terminated line), the declared runtime contract helpers, the test kit,
and the implementation. Source sets are hashed as ordered JSON arrays of path
and text pairs, with the conformance test and issuance script appended to the
test-kit inputs. The generated runtime certificate module is outside its own
source digest. The issuer checks the resolved dependency paths and compares the
source inputs before compilation and after evidence collection.

After installing the BUILD dependencies, use `npm run issue:certificate` with the
repository's pinned Node and Rust toolchains to compile the sources, run the
implementation tests with coverage, verify the model proofs with DRAT, and
write the certificate and runtime pin. `npm run check:certificate` repeats
those checks and compares their result with both committed files. The regular
`npm test` checks the implementation evidence. The Constraint VM integration
test replays all certified model records independently.

The proof records attest to the formulas generated from the bounded models.
The implementation evidence covers the executed tests and measured coverage.
