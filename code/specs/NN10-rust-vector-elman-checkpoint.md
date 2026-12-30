# NN10 Rust consumer for vector Elman V1

The Rust `neural_framework::vector_elman_checkpoint` module reads the
vector Elman V1 records emitted by the Go CPU trainer for
[#20853](https://github.com/adhithyan15/coding-adventures/issues/20853).
Consumption requires only the standard Rust byte-stream interface. A
checkpoint stores a fixed tanh encoder's parameter snapshot and an SGD
cursor that the caller can use to choose its next example. The reader
has no access to the caller's files, optimizer schedule, data, or model
execution.

## Wire record

All integers and IEEE 754 binary64 words are little-endian. Field bounds
and offsets belong to the wire, independent of host memory layout.

| Offset | Size | Field |
|---|---:|---|
| 0 | 8 | ASCII `NVELMVEC` |
| 8 | 1 | Version `1`, fixed tanh profile |
| 9 | 3 | Reserved zero bytes |
| 12 | 2 | Unsigned sequence length T, 1 through 64 |
| 14 | 2 | Unsigned hidden width H, 1 through 16 |
| 16 | 8 | Unsigned committed step, 0 through 2⁵³−1 |
| 24 | 8·H | Input weights |
| 24 + 8·H | 8·H² | Recurrent weights in row-major order, source state first |
| 24 + 8·H + 8·H² | 8·H | Biases |

The complete record has `24 + 8·H·(H + 2)` bytes, at most 2,328.
Truncation and trailing data are refused. An unsupported version or any
nonzero reserved byte is an invalid header. Nonfinite parameter words
are refused. Preserve all other parameter bits, including either sign
of zero and subnormal values. The V1 vector wire and the scalar Elman
record have distinct magic values and profiles.

## Native interface

- `VectorElmanCheckpoint::decode(&[u8])` returns one owned record after
  validating envelope, header, dimensions, count, extent and every
  parameter. Allocation is bounded by the validated width.
- `VectorElmanCheckpoint::read_from(&mut impl Read)` also accepts `&mut dyn Read`.
  It pulls at most 2,329 bytes with a single extra byte available to
  detect trailing data in the largest valid record. A zero read means
  EOF. Short reads can continue. IO failures, including interruption,
  return their error kind. An impossible byte count is invalid data.
  Consumed bytes stay consumed. The caller can reopen or rewind after a
  failure while retaining its previous owned record.
- `sequence_length()`, `state_width()`, and `step()` report the
  admitted integer fields. `input_weights()`, `recurrent_weights()`,
  and `biases()` borrow immutable parameter slices. Recurrent offset
  `i * H + j` holds the coefficient from source `i` to destination `j`.
- `encode()` serializes the owned record in canonical V1 form. Every
  admitted byte string re-encodes exactly, without numeric conversion
  or access to the source buffer.

Errors use closed variants for envelope or length, header, dimensions,
step, parameters, and reader kind. Errors contain no source input or
reader-provided messages. No replacement record is returned on failure.

## Qualification

Verify externally authored golden bytes, boundary dimensions and counters,
every truncated size, malformed headers and parameter words, adversarial
reader results, and deterministic seeded finite bit patterns. Require
native fuzz and byte-exact Go→Rust→Go replay from an actually trained Go
checkpoint. From matching decoded parameters, independently evaluate the
same ordered examples in the two runtimes with a documented tolerance
for native tanh rounding. Execution or training in Rust may use other
entry points and is outside the checkpoint reader contract.
