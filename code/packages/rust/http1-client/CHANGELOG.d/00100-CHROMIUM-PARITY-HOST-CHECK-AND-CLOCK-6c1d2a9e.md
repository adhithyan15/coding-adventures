- Chromium parity, host check and deadline clock.

  ### Changed (breaking)

  - A bare CR now ends a header line, as in Chromium, so
    `X: a\rContent-Length: 1` sets the length. It used to read as a space.
  - New variant `MultipleLocation`: differing `Location` headers are refused.
  - New variant `NulInResponseHead`: a NUL anywhere in a response head refuses
    the whole response, as in Chromium.

  ### Changed

  - Up to 4 bytes of CR and LF before a status line are skipped.
  - Header values and the reason phrase are ISO-8859-1. Non-UTF-8 bytes used to
    fail the response; UTF-8 text now arrives one `char` per byte.
  - An empty `Location` is not followed. Bytes from 0x80 up in a `Location` are
    percent-encoded.

  ### Fixed

  - A `Location` or URL whose host held white space, a control byte or `%` was
    connected to and sent in `Host`. It is now refused first.
  - A clock that stepped back froze the deadline until it passed its old value.

  ### Tests

  - The fault suite reuses the client after each fault, its wrong-connector case
    really lies, and the clock is leapt, stalled and stepped back at every
    reading.
  - Limit controls for CWE-400 and CWE-789, one error variant per hostile case,
    more address ranges in the CWE-918 test policy, and CWE-1335 declared with no
    control.
