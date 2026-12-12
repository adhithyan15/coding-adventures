# B+ device image validation

`Validate` opens a fixed page reservation, reads its catalog, then validates only the pages reachable through the B+ tree. It preserves page-I/O and tree-validator errors, follows their deterministic depth-first read order, and returns the shared scalar report. Validation performs no writes or flushes. The tests run the same image through memory and the fixed 32-block HDD after restart, including before-first-sector and all-media/lost-ack cuts. Run `sh BUILD` or the equivalent commands in `BUILD_windows` from this directory.
