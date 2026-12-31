## [Unreleased] — Security hardening of the IRC engine (#22884)

### Security

- **Breaking:** `serialize` returns `Result<Vec<u8>, SerializeError>`. It
  rejects CR, LF and NUL in the prefix, command and every param (CWE-93), a
  malformed command, prefix or middle param and more than 15 params (CWE-20),
  and a line over 512 bytes including CRLF (CWE-400). Nothing is stripped.
- New: `SerializeError`, `Field`, `MAX_LINE_BYTES`.
- CWE-labelled tests with a seeded property test and fake-writer fault
  injection in `tests/cwe_outbound.rs`.
