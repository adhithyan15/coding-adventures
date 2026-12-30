## Batch bit-preserving Slice and Concat

- Add stride-aware F32 word movement for Slice and Concat. Validate every operand before recording movement, and reuse the selected Metal queue and existing typed completion path.
