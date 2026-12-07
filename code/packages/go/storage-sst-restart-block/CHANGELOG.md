# Changelog

## Unreleased

- Add a standalone encoder for prefix-compressed SSTable restart-block payloads
  with checked interval, entry-count, and total-size limits.
- Add fixed wire vectors, an independent encoder model, boundary tests, and
  guided property coverage.
# Changelog

## Unreleased

- Added validated opening and independent sequential cursors for uncompressed
  restart blocks. Opening checks the complete footer and entry stream and owns
  the encoded bytes. Cursor results own their key and value bytes.
- Added an incremental bounded builder that retains packed entry bytes and the
  most recent key, preserves its state on refused appends, and snapshots the
  same wire format as `Encode`.
- Add immutable `Block.EntryCount` and `Block.RestartCount` metadata captured
  during `Open` validation without reconstructing keys.
