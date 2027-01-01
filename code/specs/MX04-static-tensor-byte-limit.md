# MX04 — Check a placed graph's tensor byte limit

A caller with the `ComputeGraph` it intends to dispatch can call
`graph.check_tensor_byte_limit(max_bytes)` with an explicit inclusive limit.
The limit applies separately to each tensor declared in `graph.tensors`.
The check visits that table in order, including descriptors that no operation
references. It returns the first failure and reports that tensor's declared ID.

| Result | Meaning |
| --- | --- |
| `Ok(())` | Every tensor's byte extent is representable and at most the supplied limit. An empty table satisfies the check. |
| `TensorByteLimitError::Overflow { tensor }` | Computing the descriptor's logical byte extent overflowed `u64`. |
| `TensorByteLimitError::LimitExceeded { tensor, required_bytes, max_bytes }` | The representable extent exceeded the supplied limit. |

Byte extent is `Shape::byte_size(dtype)`, the same checked calculation used
by the native dispatch fronts. A scalar counts as one element. The shape
product visits dimensions in order. A zero reduces a representable prefix to
zero, and a later zero cannot recover a prefix that already overflowed.
The final multiplication by the dtype width is checked separately. A
representable zero-byte tensor is admissible under a zero-byte limit.

The check borrows the table, uses constant auxiliary space, and performs no
execution or data allocation. The ordinary graph validator still owns
structure and residency. The runtime memory budget still owns the peak sum of
simultaneously live logical buffers. A graph can satisfy this per-tensor limit
and exceed a live-memory budget. Existing callers select their own dispatch
limits and keep their existing wire behavior.
