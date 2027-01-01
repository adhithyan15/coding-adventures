# MX01 — Operation tensor ID remapping

A consumer that builds a new tensor table can apply its old-to-new ID mapping
to each MatrixIR operation. The operation owns references to tensor IDs, while
the caller owns the old and new tables.

Rust exposes the operation transform as
`Op::try_remap_tensor_ids(self, ids: &[Option<TensorId>]) -> Result<Op, TensorId>`.
Position `i` in the mapping describes old `TensorId(i)`. A `Some` entry
supplies the replacement, including when the replacement is zero.

The transform visits input positions in logical order, then the output.
Binary ops visit left then right, matrix multiply visits A then B, and
`Where` visits predicate, true value, then false value. `Concat` visits its
stored input vector in order, including repeated positions. `Const` visits
only its output. An absent entry or a `None` entry returns the first missing
old ID as an error. An error returns no partially mapped operation.

Each occurrence of the same old ID receives the same new ID. Multiple old
IDs may map to one new ID. This preserves operand order, repetitions and
input/output aliases. The caller decides whether the resulting references are
valid in the destination table. The transform consumes the operation and
reuses the storage that it owns.

The variant and every non-ID field keep their original values, including the
`Const.constant` index into the literal table. Callers handle declarations,
literal data and literal-table indexes separately. Existing graph validation,
op tags and MX03 wire encoding are unchanged.
