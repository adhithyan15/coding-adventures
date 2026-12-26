## Unreleased - stepValues and subcircuit expansion are costed

### Security

- The result-text estimate counted a stepped parameter name once per point, but
  `stepValues` is written again in every analysis, output, measure and file
  entry: a small deck produced 78 MB or a raw `RangeError` (CWE-770). Every copy
  is now charged, and names are measured as JSON escapes them.
- Subcircuit expansion was redone for every `.step` run and never costed: empty
  nested subcircuits took two minutes (CWE-407). Expanded text and instances now
  count against the re-read and element limits.
- `.step` combinations were listed before the limits were checked (CWE-407).
- Documented these estimates as best-effort, with two known bypasses
  ([#23048](https://github.com/adhithyan15/coding-adventures/issues/23048)); the real bound is planned in [#22991](https://github.com/adhithyan15/coding-adventures/issues/22991).

### Changed

- A `RangeError` while building `run --json` output is a `NetlistLimitError`.
- `ParsedNetlist` has `subcircuitInstances` and `expandedCharacters`;
  `runNetlistJson` takes an optional `stringify`.
