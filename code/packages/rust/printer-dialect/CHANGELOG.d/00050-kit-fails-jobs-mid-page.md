### Fixed

- Conformance kit: a failure was only injected before the first byte and probed
  once, so an encoder that started the job again after a source error passed
  (and would print twice). The kit now fails a page on opening, on a row, by
  ending early and by a spare row, on the first and the last page, the latter
  after bytes have left; the same error must come back on four later calls, the
  faulty page must never be ended and the bytes sent must not be a whole job.
  New `Check::DiP7`. A fixture too small to fail mid-job is refused.

### Changed

- DI-P6: every later call returns the *same* error.
