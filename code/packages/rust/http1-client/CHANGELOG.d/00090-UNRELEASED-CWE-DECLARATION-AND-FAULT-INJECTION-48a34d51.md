- CWE declaration, exploit tests and fault injection.

  ### Changed (breaking)

  - `Transfer-Encoding` with `Content-Length` is refused, and so is a coding
    other than `chunked` on a read-to-end body
    (`UnsupportedTransferCoding`).
  - New variants `UnsupportedTransferCoding` and `OutOfMemory`.

  ### Changed

  - A bare CR in the head reads as SP (RFC 9112 §2.2). A header line with no
    colon, or no name, is skipped rather than refused.

  ### Fixed

  - A folded line was read as a header of its own, so it could set the length.
    Folds are now unfolded into the value above (RFC 9112 §5.2).
  - A name ending in other white space, such as a vertical tab, matched
    `Content-Length`. Names that are not tokens are now dropped.
  - Parse errors quoted server bytes.
  - A clock that stepped back returned time to the deadline.
  - The response buffer is grown fallibly.

  ### Added

  - `code/specs/http1-client.hardening.json` with an exploit test per class,
    no-panic and numeric lints, `forbid(unsafe_code)`, and fault injection:
    every call, seeded schedules, lies and a jittering clock.
