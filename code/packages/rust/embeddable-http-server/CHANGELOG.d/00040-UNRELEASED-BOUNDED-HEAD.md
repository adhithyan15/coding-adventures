## Unreleased — bounded request head

### Fixed

- Leading blank lines kept a head unfinished while the size limit applied only
  without a head terminator, so a client could grow the buffer without bound.
  Any unfinished head longer than `max_request_head_bytes` is now refused
  (413), and strict framing refuses a leading CR or LF at once.
- The end of a head is looked for from where the last search stopped, so a
  head sent in small pieces is no longer rescanned from the start each time.
