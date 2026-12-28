## Cost figures from a wider search, and three smaller corrections

- **Several §6 cost figures were not the worst found.** A wider hill-climb over
  every built-in, validating and searching, raised `email_address` search from
  42 to 52, `mime_type_text` search from 42 to 51, `full_date_text` search from
  12 to 17, `ipv4_address` search from 25 to 29, `http_url` search from 84 to
  93 and others. They are still not bounds.
- `tests/costs.rs` now also holds a shape for each significant path (build
  metadata, parameters, escapes, ports, leap days), pins every figure to a
  tenth of a step a byte and whether the text matched. A look-ahead planted in
  semver's build list, which passed before, now fails it.
- The README calls its splitting rule sufficient, not exact, and names LF and
  CR where it said "line break": items can hold U+2028 and U+0085.
- The export test reads each module's snippets as `safex-lang` parses them and
  fails if it finds none.
