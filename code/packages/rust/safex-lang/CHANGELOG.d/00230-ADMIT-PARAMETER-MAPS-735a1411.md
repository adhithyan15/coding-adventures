# Admit host parameter maps before diagnostic and adapter work

- Bound supplied entry count and key byte lengths before iteration, lookup,
  module loading or diagnostic allocation.
- Enforce existing per-value byte limits before linking, cloning, lowering or
  report construction across public entry points, preserving declared spans.
- Use bounded quoted names in errors and a borrowed ordered declaration index
  for unknown-name checks; retain at most one such error per admitted entry.
- Add ordinary count/key/value boundaries, UTF-8 byte checks, cross-entry-point
  coverage and bounded diagnostic formatting checks.
