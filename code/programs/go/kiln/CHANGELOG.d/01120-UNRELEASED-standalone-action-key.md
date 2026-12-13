### Unreleased — standalone action-key brick

- Compose Kiln with the reusable Go `action-key` module for the existing
  KILN02 schema-1 encoder and KILN04 traced digest operations. The internal
  `key` import remains compatible through type/constant aliases and ordinary
  forwarding functions, with one implementation of protocol computations.
- Preserve key bytes, exact errors and the single unchanged committed vector
  corpus. Keep vector JSON helpers, native file admission and the explicit
  maintenance generator internal; move pure white-box assertions with their
  owning implementation.
- This changes component ownership and test boundaries only. It adds no native
  action mapping, input-bound receipt, tool tag, cache/reuse policy, execution
  skip, source-hasher rule or Warrant/release authority.
