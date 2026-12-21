- Duplicate argument keys resolve to the first occurrence, matching what the
  schema validator reads. Taking the last would let a caller show one value to
  validation and a different one to the vault.

