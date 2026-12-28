# SAFEX32 — Receipt result materialization probe

## Question and scope

The held five-argument literal-entry experiment at
`30f2fb933ebdf39b1b0b2dfc53cc26c3ca5c069c` joins
`Result<Option<Found>, MatchError>` from its recorded and unreported arms before
propagating the error. Its retained native disassembly shows a payload copy
before testing the successful Option. This probe asks whether propagating the
same error inside each arm makes LLVM join only `Option<Found>` and removes
that copy. The held experiment remains held; this is no default change.

## Exact experiment

1. Freeze this specification before producing candidate source or binaries.
2. Extract two identical safex-vm source snapshots from that immutable commit.
   Apply only the already prepared per-arm-`?` patch to one snapshot. Record
   complete source hashes, Git identities, patch hash, compiler and commands.
3. Build both libraries and the unchanged retained benchmark with identical
   Rust 1.100.0 flags, metadata and pinned reference dependency files. Keep all
   artifacts in a new directory; never overwrite the previous measurements.
   Do not run timed or instrumented benchmarks during this stage.
4. Inspect emitted scan and literal-entry functions. Compare instruction bytes
   and relocations as well as function/frame sizes and result-handling blocks;
   symbol address changes alone establish no code change. Record unsuccessful
   transformations as negative results.
5. If the relevant generated code is unchanged, stop the experiment and retain
   that evidence without another timing campaign or full BUILD. If it changes,
   require independent source review, affected functional/budget/receipt checks
   and a separate measurement plan before considering a speed claim or release.

## Safety contract and interpretation

The source change may move `?` into the two existing match arms and nowhere
else. It preserves the same call, arguments, order, early-error propagation,
visitor and every safety, runtime budget and reporting decision. No decoder,
length shortcut, cache, authority, annotation, allocation policy or public API
change is permitted. A textually simple refactor is still unqualified source
until reviewed and checked; no shipping acceptance follows from disassembly.

Dependency hashes bind the files used for linking, not a complete loader or
toolchain attestation. Code size and instruction differences are compiler
observations on this host, not measured latency or general portability claims.
Evidence must identify this extracted-source experiment separately from the
repository branch delivering this document. Neither an unchanged hot function
nor a native speedup would qualify the already mixed held receipt candidate.
