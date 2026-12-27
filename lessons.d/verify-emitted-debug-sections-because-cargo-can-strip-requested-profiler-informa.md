---
category: Testing & coverage
---

# Verify emitted debug sections because Cargo can strip requested profiler information

The first profiler build requested `-C debuginfo=1` in RUSTFLAGS, but the
release profile still stripped DWARF. Named function symbols remained, so
Callgrind and DHAT produced valid function-level data while source locations
were `???`. Requested flags are not evidence that line information survived.

Set the Cargo release profile explicitly (`CARGO_PROFILE_RELEASE_DEBUG=1`,
`CARGO_PROFILE_RELEASE_STRIP=none`, and the intended split-debug setting),
then inspect the emitted artifact for `.debug_info` and `.debug_line` before
claiming source-level coverage. Keep both binaries immutable and record their
hashes and exact settings. A source-preserving documentation correction does
not retroactively add debug sections to an older measured binary.
