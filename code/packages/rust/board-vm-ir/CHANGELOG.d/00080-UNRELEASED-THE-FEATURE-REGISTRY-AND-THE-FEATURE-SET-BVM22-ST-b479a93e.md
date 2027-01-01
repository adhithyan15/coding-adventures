## Unreleased — the feature registry and the feature set (BVM22 step 2)

- New module `features`: `Feature`, the one append-only registry of board
  features (bits 0 to 20); `call_feature`, the one bit each `CAP_*` call id
  needs; and `FeatureSet`, 64 bits with its `HELLO_ACK` codec (a word count,
  then that many little-endian `u64` words). Decoding refuses a short or a
  long payload with a typed `FeatureSetError`; bits this code does not know
  are accepted and never admit a call.
- Nothing uses it yet: `validate` still takes `CapabilitySet`, and no
  message carries the set. That is migration step 3.
- The three `dns.exchange_udp*` calls need only the `dns` bit here, where
  `CapabilitySet` also needs UDP. The rule that `dns` requires `udp` is to be
  asserted where a board's set is built, in step 3.
- Tests (`tests/features.rs`, P5 and P7): the registry against a checked-in
  snapshot and against both of BVM22's tables; every `CAP_*` constant and
  every `u16` id; agreement with `CapabilitySet`; every word count, every
  truncation and arbitrary bytes.
- Refreshed the Warrant evidence manifest: only the source digest changed.
