---
category: Testing & coverage
---

# Admission assemblers may return installed members rather than source mappings

The new core-profile test compared _admit_codec's second return value with its
original-source fixture. That assembler intentionally returns the inspected
archive members after checking the source separately: normalized Cargo.toml
differs from the original and three generated entries are included. Read the
callee's return contract before writing integration assertions. Compare the
returned members with the archive fixture, then test source correspondence
through deliberate module drift and profile mismatches.
