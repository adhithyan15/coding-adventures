# B+ leaf deletion

`Delete` removes one exact unsigned-lexicographic byte key from a canonical persisted leaf. It decodes the full page before searching, preserves the successor link and remaining values, and returns a detached canonical page only when a key is removed. Absence is a zero result with no error. Occupancy policy belongs to parent-aware callers.

Run `sh BUILD` or the equivalent commands in `BUILD_windows` from this directory.
