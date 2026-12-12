### Unreleased — immutable change-shard package experiment

- Add the KILN07 opt-in bitset pilot: JSON change shards with human notes
  generate a temporary native Kiln BUILD without a checked-in generated file.
- Separate pure per-key history replay and action identities from the Go SDK
  adapter and host-side content store. Disjoint edits commute; unresolved
  same-key tips, stale hashes and unrecorded glob additions fail explicitly.
- Emit a derived sorted snapshot and content-addressed source/tool/action
  objects. Preserve existing CI and native sandbox admission. The native
  digest-only receipt does not supply reusable output blobs.
- Add focused reducer, adapter and non-language graph checks, plus a fixed
  static Go build/test tool. This is a pilot, not production package migration,
  cache reuse, Warrant integration or an observed CI performance improvement.
