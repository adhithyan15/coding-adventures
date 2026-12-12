# ftl-metadata-lead-checkpoint-record (Go)

This package encodes and decodes version-two `FTLC` checkpoint frames whose
final mixed-stream record is a durable `FTLR` checkpoint-lead erase intent.
It preserves the existing geometry, ordered mapping-owner projection, and
version-one FTLC framing errors. Owner publication ranks must precede the
terminal FTLR sequence.

`DeclaredLength` validates only the fixed 12-byte header. `Encode` and
`Decode` return canonical frames and detached record data. A version-two
`FTCA` authority can bind the exact FTLC length, final sequence, and checksum.

Run `sh BUILD` with Go 1.26.
