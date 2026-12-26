## Unreleased - names, result text and .step re-reading are bounded

### Security

- Names repeat in every result record and were unlimited: a 160 KB deck ran for
  a minute and failed with "Invalid string length", and a 20 KB one produced 303
  MB of JSON (CWE-770). Names, `write`/`wrdata`/`set` lines and the estimated
  text of names in the results are now limited.
- Every `.step` run re-reads the whole deck, comments and `.options` lines
  included, with no limit (CWE-407). Runs times deck characters is now limited.
- `.end;comment` did not end `.control` collection (CWE-436).

### Added

- `NetlistLimits` takes `nameLength`, `controlLineLength`, `outputCharacters`
  and `reparsedCharacters`; `parseNetlist` and `inspectNetlistJson` accept it.

### Changed

- A name over 256 characters, including an expanded subcircuit path, is refused.
- `;` comments are dropped from `.control` lines, so markers no longer echo them.
