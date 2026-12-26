## A run is named by a nonce too; the space budget is exact

- `open` and `open_on` take a `NonceSource`; a token carries the run's nonce and
  `ended` requires it (a salvage of a log with a rotted segment header can issue
  sequence numbers again). New errors: `NoNonce`; `Stale` is now `StaleToken`.
- The snapshot budget counts all three holds, the log's real 40-byte segment
  header, and the records in the order they are written; it could be one segment
  short.
- The no-test-hooks gate refuses `debug_assert` and `debug_assertions` in every
  file the library is built from.
