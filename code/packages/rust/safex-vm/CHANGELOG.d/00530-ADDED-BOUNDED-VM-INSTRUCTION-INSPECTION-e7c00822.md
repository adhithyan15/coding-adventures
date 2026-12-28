### Added - bounded VM instruction inspection

Added explicit inspection of actual checked VM instructions through an injected
`InstructionVisitor`, with a per-call record limit and typed visitor refusal.
Read-only records expose PC, opcode name and logical costs without raw pattern
payloads, input or captures. Inspection allocates nothing in the core, retains
no visitor and changes no execution selection, matching state or usage.

Tests cover ordered metadata, class/capture charges, exact and exhausted limits,
every refusal position, cap-before-callback ordering, and matching equivalence.
This is VM metadata, not native disassembly or evidence of SIMD execution.
No runtime dependency or host capability is added.
