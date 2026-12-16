## 0.2.0

- File backend plus selector factory. `FileBackend` stores blobs at the
  shared `root/algorithm/hex` layout with exclusive-create staging, flush
  before publication, and symlink refusal; `openBackend` selects `file`,
  `memory`, or `auto` behind `ObjectBackend`. Documented deltas versus the
  descriptor-held Linux profile (re-checked root, rename publication).
- Cross-language conformance against `cas-addresses-v1` vectors (hashlib
  ground truth) through the repo's Dart sha256 lane and the real facade.
- Tests: file backend (layout, no-replace, refusals, staging races),
  factory selection, and shared-vector conformance.
