# FTL terminal owner (Go)

`ftlterminalowner` checks one logical publication replay owner against its
selected physical NAND block and page. It follows the configured layout and
permanent read-fault profile, validates only the selected evidence, then
returns either a detached readable page or a typed unreadable-owner result.
This is a qualification query: it does not mutate media, replay history, or
release a block.

```go
qualified, err := ftlterminalowner.QualifyOwner(media, layout, faults, owner)
if err != nil {
    return err
}
if qualified.Kind == ftlterminalowner.ReadableOwner {
    consume(qualified.Bytes)
}
```

`OwnerKind(0)` and a zero `QualifiedOwner` represent refusal.
`UnreadableOwner` retains the scalar owner and has nil bytes, allowing a caller
to distinguish permanent unreadability from malformed or stale physical
evidence. `ReadableOwner` owns a copy of the selected page bytes. Unconfigured
layout and read-fault errors are forwarded from their source packages; other
validation stages have package-specific typed errors.

The runtime is a pure query over the supplied `MediaObservation`, metadata
layout, read-fault profile, and replay owner. Its admitted dependencies are the
existing Go replay-owner, metadata-layout, NAND relocation observation, and
in-service read-fault packages. Tests exercise actual replay plus media capture,
bounded coordinate/evidence models, and permanent unreadability.

Run `sh BUILD` from this module with Go 1.26 and `GOTOOLCHAIN=local`. The
Windows command list is `BUILD_windows`. Native Windows execution is reported
separately from cross-compilation.

Verified with Go 1.26.1 on Linux/amd64: native tests, race detection and vet
passed with 98.0% statement coverage. Four deterministic 1,000-step evidence
histories and a 5-second guided selected-evidence campaign passed; the latter
completed 269,320 executions. Linux/386 tests passed under QEMU and Windows
amd64 cross-compilation passed. Four clean-controlled mutations detected
metadata admission, stale erase generation, permanent-unreadability handling,
and page-byte aliasing faults. Native Windows execution was not run.
