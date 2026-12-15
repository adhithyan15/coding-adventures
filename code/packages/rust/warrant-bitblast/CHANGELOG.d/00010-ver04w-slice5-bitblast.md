# Bit-blast `Bits<N>` models (VER04w slice 5)

New crate. `Backend` trait, `AigBackend` over `bit-blaster`, `lower`, `blast_model`,
`W0812` and `W0813`, the differential against the evaluator (24.5 million exhaustive
cases, sampled above 16 input bits), 13 circuit and 12 source mutants, the hostile and
fuzz tests, and the controls of VER04w 13.3. See `code/specs/VER04w-warrant-bits.md`
slice 5 for the divergences from the sketch.
