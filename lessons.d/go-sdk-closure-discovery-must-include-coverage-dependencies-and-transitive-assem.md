---
category: BUILD files & dependency management
---

# Go SDK closure discovery must include coverage dependencies and transitive assembler headers

The first real bitset adapter build failed despite a successful ordinary
`go list -deps -test`: runtime assembly included a header under runtime/cgo
that was not in the package's HFiles, and coverage introduced runtime/coverage
and internal/coverage/cfile imports absent from the ordinary dependency list.

Discover with the actual coverage profile (`go list -cover -deps -test`) and
follow literal assembler includes transitively. Treat go_asm.h as a generated
compiler intermediate, not an upstream source file. The corrected declared
closure compiled the real instrumented bitset test binary and its tests passed
with 95.5% statement coverage in an explicitly unconfined adapter diagnostic.
That diagnostic does not establish native sandbox acceptance, which was
separately blocked by the host's read-only-root mount refusal.
