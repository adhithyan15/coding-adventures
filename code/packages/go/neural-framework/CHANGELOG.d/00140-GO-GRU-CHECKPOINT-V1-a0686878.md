### Go GRU checkpoint V1

- Restore bounded GRU dimensions and exact binary64 gate words from an owned
  canonical little-endian checkpoint with no partial parse or trailing bytes.
- Verify zero-allocation rejected records and byte-identical resumed SGD.
