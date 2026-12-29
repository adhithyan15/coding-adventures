## Unreleased — the launcher and shown text are hardened

- Security review (LOW): when `mkdir <tmpname>.d` failed, the launcher still
  removed `<tmpname>.d/responses` and `<tmpname>.d`. In a shared /tmp another
  user could put a link at that name first and have one of the user's files
  removed. Now a failed mkdir removes only the reserved file, which is ours.
- Security review (LOW): `%XX` decoding let a board put control characters
  (terminal escape sequences, newlines) into error messages, board and
  runtime names and capability names, which programs print.
  `protocol.display` maps every byte outside printable ASCII to `?`, as the
  AWK client does: re-review found that matching only C0 controls let UTF-8
  C1 (U+009B, a one-character CSI) and U+202E through. `string:` return
  values keep every byte.
- Tests: the mkdir-failure case removes only `/tmp/x`; a board name, runtime,
  error message and capability name carrying ESC, BEL, LF, U+009B and
  U+202E come out with `?`, and a
  returned string keeps its ESC. Negative controls: the old tidy and plain
  `decode` each fail one test. 36 tests, 100% line coverage.
