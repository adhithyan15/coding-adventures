### Respect live CUDA tensor residency

- Resolve unary, binary and MatMul inputs from their live CUDA residency.
- Keep compute output birth locations separate, reject a stale transfer source,
  and invalidate only bindings to the residency actually freed.
- Reject incomplete and oversized copies before publishing a relocated tensor.
- Verify release, reuse and chained movement of placed tensor buffers.
