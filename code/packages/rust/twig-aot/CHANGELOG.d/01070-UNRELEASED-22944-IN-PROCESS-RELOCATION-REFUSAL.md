## Unreleased — #22944: refuse unresolved in-process ARM64 relocations

- Both ARM64 byte APIs return a typed `UnresolvedInProcessRelocations` error
  instead of discarding external branch or global address relocation records.
- In-process output contains only user functions, preserving checked internal
  calls without exposing object-only GC entry/registration code. Object output
  retains its wrappers and linker metadata.
- Architecture-neutral controls cover real untyped Twig, runtime I/O, global
  loads/stores, forward/backward internal calls and a finite operation matrix.
  They inspect compilation results without executing unresolved code.
