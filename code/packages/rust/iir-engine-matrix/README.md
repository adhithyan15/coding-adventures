# iir-engine-matrix

Cross-engine IIR execution agreement matrix: every case is one `IIRModule`
executed by `vm-core` (the oracle, in-process) and by each registered
native driver. A driver that disagrees with the oracle fails loudly.

Why IIR and not Nib: `nib_conformance` already pins language-level behavior
against the `nib_semantics` oracle, but Nib amounts live in unsigned slots and
N4 defines the language result — engine-level amount handling (clamp vs mask
vs trap) is invisible there. This matrix feeds IIR directly, so the contract
it pins is the engines' own (`#24431`).
