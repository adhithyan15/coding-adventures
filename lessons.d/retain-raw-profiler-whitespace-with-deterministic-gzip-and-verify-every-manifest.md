---
category: Testing & coverage
---

# Retain raw profiler whitespace with deterministic gzip and verify every manifest member is tracked

A draft retention script compressed only large profiler records. Small text
`.out` profiles were ignored by a generic output rule, while uncompressed raw
annotations/logs tripped `git diff --check` on tool-emitted trailing whitespace.
The all-member staged-manifest check caught this before any finishing commit.

Keep original raw artifacts immutable. Compress every retained `.out`, annotation
and log with deterministic gzip, regardless of size; do not strip whitespace or
silently force-add an extension meant for build artifacts. Bind both compressed
retained-byte and original-byte hashes. Verify every outer-manifest member is
tracked and hash-equal, then run the diff check on the intended staged tree.
The abandoned retention copy can be preserved outside the repository while the
corrected deterministic bundle is regenerated from frozen sources.
