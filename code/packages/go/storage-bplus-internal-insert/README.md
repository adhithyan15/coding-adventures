# B+ tree internal separator insertion

`Insert` decodes a canonical internal page, finds the unsigned lexicographic position for a promoted separator, and encodes the updated page at the original width. The existing leftmost child and all existing routes are preserved. Inputs remain caller-owned and successful output is detached.

Run `sh BUILD` from this directory.
