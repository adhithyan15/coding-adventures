## 0.1.1

- Add value equality to `ClientCipherSuiteOffer` (ordered
  wire identifiers plus the copied policy), mirroring the
  reference derived `PartialEq`. Required by the
  retry-selection continuity binding, which rejects
  substituted offers by exact comparison.
