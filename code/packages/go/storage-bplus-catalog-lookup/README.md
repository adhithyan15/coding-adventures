# B+ catalog lookup

`Lookup` reads and decodes the root catalog page for each call. A vacant catalog returns a miss; a present, distinct root is passed to point traversal. Read and decode errors are returned unchanged, and lookup performs no writes or flushes.

Run `sh BUILD` from this directory.
