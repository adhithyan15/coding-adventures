# NN11 — Go vector GRU checkpoint V1

The bounded [NN11 Go GRU](NN11-go-vector-gru-training.md) supports portable
binary snapshots of its immutable architecture and parameters. Marshal
returns a detached record. Parsing a complete byte slice returns a new
immutable model whose parameters preserve every input binary64 bit.
Checkpoints contain neither a recurrent runtime state nor an optimizer
cursor. Each call still starts the sequence from zero, and the caller's
sequence, target, and rate fully specify the next SGD step.

## Binary layout

All fields wider than one byte are little-endian. The record is exactly
`16 + 8 × 3 × H × (H + 2)` bytes for hidden width `H`.

| Offset | Bytes | Field |
| --- | --- | --- |
| 0 | 8 | ASCII magic `NGRUVEC0` |
| 8 | 2 | Unsigned integer version, exactly 1 |
| 10 | 2 | Unsigned sequence length, 1–16 |
| 12 | 2 | Unsigned hidden width, 1–8 |
| 14 | 2 | Reserved, both bytes zero |
| 16 | Variable | Reset gate, update gate, candidate gate |

A gate contains `H` input weights, `H × H` recurrent weights in
source-major order, then `H` biases. Each weight occupies eight
bytes as its IEEE 754 binary64 bit pattern. Both zeros and subnormals
in [−2, 2] are admissible and round trip exactly. Nonfinite or
out-of-domain parameters are invalid. No alignment, implicit
padding, trailers, checksums or variable-width integers are present.

## Go semantics and resource limits

`(*GRU).MarshalBinary()` returns the canonical V1 record or an error for
a nil or zero-value model. `ParseGRUCheckpoint(data []byte)` accepts
exactly one complete V1 record with no extra bytes. It rejects empty,
truncated, oversized, wrongly versioned, and shape/size-inconsistent
records before any allocation. The header is exactly 16 bytes.
The maximum accepted size is 1,936 bytes. Only a fully valid record
allocates the model. The receiver and parser never mutate or retain the
caller-owned bytes. Errors return `ErrGRUCheckpoint` and no model or
partially written record.

Marshalling immediately after parsing preserves every record byte. Given
identical sequences, targets and rates on the same Go floating-point
implementation, training through an uninterrupted run and training from a
checkpoint produce byte-identical parameters and equal subsequent gradients
and predictions. A consumer in another language can decode the same
weights and dimensions with no Go dependency and apply the NN11 recurrence.
