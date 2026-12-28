## [Unreleased] — Read byte-packed stack-map arrays safely

- Read all five C ABI stack-map element arrays with unaligned scalar loads,
  matching inline tables emitted at byte offsets after variable-length code.
  Do not construct aligned Rust slices from these foreign pointers.
- Preserve every PC, frame size, callee-saved mask, count and slot, including
  null optional arrays, zero-slot null flat arrays, and negative-count clamping.
- Check count byte extents and cumulative slot arithmetic before pointer
  traversal. Add offset-1/2/3 packed-array controls with nonempty slot lists and
  null/zero-count controls. The original collector reclamation assertion stays
  unchanged.
