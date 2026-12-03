# Changelog

## 0.1.0

- Compute signed jump targets with checked index arithmetic relative to the
  next instruction pointer; preserve exact-end targets and reject underflow,
  out-of-bounds targets, and targets inside operands.
