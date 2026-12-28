# Initial native-diagnostic input freeze

The model, 72 synthetic pattern configurations and 432 scope/text cells are
independent of the frontend and VM outputs. The byte-oriented independent review
passes. Ten model/encoding tests pass; the initial constructor-selector assertion
error is retained separately. No frozen fixture data changed to fix that test.
The Rust harness is formatted, hash-bound and independently reviewable; it has
not yet been compiled, linked, executed or timed. Source qualification, a checked
native build/preflight and a separate quiet-window decision still precede timing.

The harness's `opcodes` records are **limited public instruction metadata**:
PC, opcode name, modelled program weight and thread charge. The count is the
validated VM instruction count. No raw operand, target, table, literal or native
instruction is exposed. Equal records do not establish full executable or
program-byte identity. Separately reviewed private core tests compare complete
program instructions/tables; matching this independent fixture establishes only
its finite semantic observations. Runtime execution receipts separately confirm
the entered Reference backend, rather than inferring entry from these records.

The model bounds already-owned finite descriptions; it is not a hostile JSON
decoder or VM permission mechanism. Its retry/WholeText/Unicode controls qualify
the diagnostic model only. Prefix continuation and mixed-class families test
core VM behavior beyond the current restricted frontend profiles. No population,
frequency, language-coverage, GPU/SIMD or speed claim follows from this freeze.
