# DB21o2 — Open an SST directory through ReaderAt

Add `storage-sst-open-directory`. Given an io.ReaderAt and its signed
whole-file size, use the fixed footer size to find the last 48 bytes.
Reject a missing reader or an undersized file before I/O. Read the
footer with the checked exact-read primitive using a private buffer.
Decode the canonical footer and resolve the directory using the two
admitted codec and range packages. A failure returns a zero directory
and preserves the typed lower error. No index, metaindex or data block
bytes are read by opening the directory.

Check the tail read against both a real file and independent traced
readers, including unrepresentable handles, invalid magic and
padding, overlap, signed boundaries, short reads and joined media
errors carried alongside a full read. Verify exactly one 48-byte
read for all calls that reach the device. Qualify both build recipes,
Linux/386 execution, Windows compilation, fuzz, race and mutation
controls against the exact dependency graph.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
