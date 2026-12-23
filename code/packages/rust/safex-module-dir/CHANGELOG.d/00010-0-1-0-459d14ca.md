## 0.1.0

- Added `DirectoryLoader`, the SAFEX23 §7.3 reference directory loader: one
  directory handle, a segment-by-segment `openat` walk that refuses every
  symbolic link, regular files only (checked on the opened handle), and reads
  capped at the caller's `max_bytes` plus one. Unix only; elsewhere `open`
  fails.
