# ftl-metadata-checkpoint-record (Go)

This package encodes and decodes the bounded `FTLC` recovery checkpoint frame.
It retains geometry, the exact last canonical mixed metadata record, and a
logical-order owner table. `DeclaredLength` reads only the fixed 12-byte header to compute a bounded expected
frame width. `Decode` reuses that framing rule after preserving its full-input
length check. It checks the outer Castagnoli checksum before admitting embedded
records and returns detached owner and erase-mask data.

Lower record, replay, and page-map packages remain the source of their typed
validation errors. The codec does not inspect media or perform checkpoint-bank
publication.

`testdata/golden.json` retains portable byte frames for empty state, a final
MaxUint64 publication, loss, an obsolete intent, and the maximum 64-owner
checkpoint. Every uint64 fixture field uses a fixed-width hexadecimal string.

Run `sh BUILD` with Go 1.26.
