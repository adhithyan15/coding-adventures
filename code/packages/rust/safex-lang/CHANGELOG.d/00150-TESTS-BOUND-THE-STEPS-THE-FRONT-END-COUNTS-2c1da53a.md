## Tests bound the steps the front end counts

- With the test-only `observe` feature the front end counts its scans, parse
  tree walks, checker, linker and lowerer visits and split-check work, and
  `observe::steps` reports them. The hostile-source, memory, module and fuzz
  tests bound the count by the size of the source; a fuzz input over the bound
  is a timeout.
- The count sees only the places that report it. A new loop that does not, and
  time inside the shared lexer and parser or the VM, is not measured.
- A watchdog of 600 seconds per test fails a loop that never ends.
- This corrects "No test judges wall-clock time any more" (entry 00130): no
  test passes or fails on how fast the machine is, but the watchdog, and the
  60 second one in `safex-module-dir`, do stop work that does not end.
- The hostile-source tests also go through `parse_bytes`.
- The replay tool's notes now name Android, say that a name swapped for a pipe
  can block the open on other systems, and that directory parts of a path are
  followed.
