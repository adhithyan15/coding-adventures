# B+ catalog lookup

`Lookup` reads and decodes the root catalog page for each call. A vacant catalog returns a miss; a present, distinct root is passed to point traversal. `CapturePath` returns a detached snapshot of the catalog image and selected root-to-leaf path. It reports `ErrVacantCatalog` when the catalog is empty. Read and decode errors are returned unchanged, refusals return a zero snapshot, and both operations perform no writes or flushes.

Run `sh BUILD` from this directory.
