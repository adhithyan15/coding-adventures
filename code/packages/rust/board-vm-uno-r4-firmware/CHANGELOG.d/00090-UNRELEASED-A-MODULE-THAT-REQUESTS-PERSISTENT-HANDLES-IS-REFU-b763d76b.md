## Unreleased — a module that requests persistent handles is refused

- BVM22, "Run entry state". `run_without_host` releases everything before
  each run, so a module flagged `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`
  (entry depth 1) could never start: every run would be refused at its
  entry depth. Such a module is now refused when the ejected program is
  checked (`parse_checked_ejected_program`, after the CRC check) with the new
  `FirmwareSmokeError::PersistentHandlesUnsupported` (kind
  `persistent_handles_unsupported`), and `run_without_host` refuses it too,
  before touching the board.
- Test: a flagged blink is refused by the image check and by the run, and
  the runtime holds nothing.
