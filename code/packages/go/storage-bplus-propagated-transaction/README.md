# B+ propagated transaction

`Upsert` captures the current catalog-to-leaf path, prepares the bottom-up B+ update, verifies every consumed allocation is blank, then commits the ordered page images through the Ready WAL transaction. It returns the planned root, consumed allocation count, and the lower layer's exact receipt and error.

A refusal before commit returns a zero result without writer effects. A commit error preserves the proposed plan and exact lower receipt; after a lost acknowledgement, restart and reopen the WAL before reading the catalog.

Run `sh BUILD` or the equivalent command list in `BUILD_windows` from this directory.
