## 2026-12-26 (Name-mismatch refusals are bounded and escaped)

- The refusal now reads `component name mismatch: mosmodel says 'Card',
  moslayout says 'Other'`, the same sentence as the other backends, and each name
  is escaped to ASCII and cut after 80 characters; two different names never
  read alike (#23592).

