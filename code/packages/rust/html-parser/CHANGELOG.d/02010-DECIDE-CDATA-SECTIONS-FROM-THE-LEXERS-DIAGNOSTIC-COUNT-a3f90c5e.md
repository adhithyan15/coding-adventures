## Decide CDATA sections from the lexer's diagnostic count

### Fixed

- A `<![CDATA[` section is recognised from
  `HtmlLexer::diagnostic_count`, not from the stored diagnostics, which the
  lexer now caps.
- Counting them no longer rescans every diagnostic for each such comment, which
  was quadratic in the number of comments (#23698).
