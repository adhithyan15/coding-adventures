# DB22zl Stop checked manifest replay inside the first report

Use the qualified rejecting callback from
`storage-leveldb-log-replay-stream` in the existing
`storage-leveldb-manifest-replay` package. When the lower reader
reports physical corruption or a logical drop, return the existing
`CorruptionError` containing that exact Report to the lower reader.
Return the same error from the public manifest Next and preserve
sticky behavior, zero Record, false, and ErrLogCorruption matching.

Preserve constructor validation order, stable source ownership,
bounded limits, existing terminal behavior, wire decoding errors and
successful record offsets. Do not issue a later read or consume a
record that would have followed the rejecting report within that
Next call. Retain first-error behavior when an earlier source read
already failed. The original compatibility policy remains available
through the reusable lower reader constructors.

Include a checksum refusal in the first block with distinct data
or an injected fault in the second. Verify that checked manifest
replay and held recovery only read the first block and report the
same physical error, even across repeated Next. Qualify logical
corruption beside an otherwise readable record in the same frame,
wire decoding precedence and log tail behavior. Run original
manifest and held file conformance, fuzz, mutation, race, actual
i386, Windows compile and exact dependency plans.

[Report policy](DB22zk-go-leveldb-log-replay-report-policy.md)
[Backlog](https://github.com/adhithyan15/coding-adventures/issues/20846)
