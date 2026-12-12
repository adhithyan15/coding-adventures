# B+ path deletion plan

`Delete` validates a captured catalog-to-leaf route, then produces at most one detached replacement image for the selected leaf. A miss is a zero result. Parent images, catalog state, leaf links and occupancy are left to their owning contracts. The package performs no device I/O.

Run `sh BUILD` or the equivalent commands in `BUILD_windows` from this directory.
