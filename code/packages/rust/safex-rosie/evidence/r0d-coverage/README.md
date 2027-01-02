# R0d isolated source-bound unit coverage

One standalone native unit executable at source/test checkpoint
`e756b1194e72e542ab117e799f29f42d76e1e89a` passed all 32 units
with one fresh profile. It instruments only this crate; hash-bound Cargo dependency
rlibs remain noninstrumented. The ordinary complete BUILD separately passed 32
units, 13 integration tests and 3 doctests. Compiler and every LLVM diagnostic
stream are empty. No branch instrumentation was requested.

| Source | LLVM counted lines | LLVM functions | LLVM regions | Unique annotated rows |
| --- | ---: | ---: | ---: | ---: |
| `choices.rs` | 234/242 (96.69%) | 14/17 | 238/264 | 232/237 |
| `cpu.rs` | 283/286 (98.95%) | 31/31 | 270/276 | 274/277 |
| `cpu/choice.rs` | 146/148 (98.65%) | 14/15 | 148/158 | 144/145 |
| `lib.rs` | 467/479 (97.49%) | 32/37 | 462/495 | 459/466 |

These source-file metrics include interleaved owned cfg(test) hooks. External
test modules, generated grammar tables and dependency coverage are excluded.
Function/closure source extents overlap: LLVM source-extent sums and unique
annotated rows are distinct metrics. `reconciliation.json` reproduces both from
the retained full export, selected source records and annotations. The frozen
ordinary-region assumptions are checked by the inherited pure reconciler; this
does not replace LLVM's general algorithm. No pure-production, branch, transitive
capability, safety-proof or performance percentage is claimed.

The first 31-unit standalone attempt omitted test from explicit check-cfg names
and emitted 107 compiler warnings; its collector rejected the empty-diagnostics
guard. Its exact collector/binary/profile/export/diagnostic hashes remain in the
warning-attempt manifest and local paths. The corrected second 31-unit attempt
was clean. One later test-only checkpoint exercises typed public error-chain and
Display contracts; this final clean 32-unit run binds it. No production code was
changed to repair coverage or suppress a warning. All three attempts remain
separately labeled and preserved.

The native ordinary/unit binaries, raw/merged profiles and dependency rlibs
remain outside Git at hash-bound paths; no permanent binary/profile archive is
implied. The final ordinary executable has its own retained copy. Historical
original Cargo paths can be overwritten by later Cargo builds, so the copied
SHA-named executables in each attempt are the durable local identity for that
attempt. Old R0c worktree/target/profile/export paths were never reused or changed.

`retained-manifest.json` hashes this inert bundle. The original `manifest.json`
records source/git/tool/dependency/binary/profile identities and exact argv.
The `.py.txt` collectors/reconciler are inert development application recipes,
not frontend runtime dependencies or host-service implementations.
