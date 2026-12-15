---
category: Testing & coverage
---

# A mutant of a trait primitive is unreachable through a backend that overrides the derived operators; also wrap primitives only, or the mutation test passes vacuously

In warrant-bitblast the `SliceOffByOne` mutant of the `slice` primitive could not be killed: the
mutating wrapper forwarded every method to `AigBackend`, which overrides the derived operators
(`bit`, `extract`, ...) with its own wiring, so the broken primitive was never called. The fix was
a second wrapper (`SabotagedPrimitives`) that forwards only the primitives, so the trait's default
bodies run over the mutated primitive; a mutant counts as killed if either wrapper is caught.
Next time: for each mutant, confirm by test that SOME public entry point reaches the mutated
method, and add the primitives-only wrapper from the start. Also: tarpaulin flags the argument
lines of a multi-line call as uncovered, so collapse error constructors onto one line.
