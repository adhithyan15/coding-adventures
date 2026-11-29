# B+ tree internal page

This package stores an ordered separator list and its child-page links in a canonical fixed-width DBSP page. Slot zero carries the DBBI header and leftmost child. Each later live slot contains a DB10c separator record whose eight-byte value identifies its right child.

`Encode` validates the complete directory and payload budget before allocating record buffers. `Decode` preserves lower codec errors, validates child links in physical order, and returns detached separator keys. The package is a pure Go codec.

Run `sh BUILD` from this directory.
