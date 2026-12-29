## Unreleased — the differential test separates the interpreter's release

- BVM22 migration step 1. The interpreter now releases everything a faulted
  run holds before it returns; an ejected C function still leaves that to the
  firmware around it (documented in `native_c` and recorded as a step-1 gap in
  BVM22). The differential test takes the program's part of the
  interpreter's trace for the comparison and checks the release part on its
  own: exactly one close for each pin open at the injected failure.
