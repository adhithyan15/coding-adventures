## Unreleased CDATA sections after the diagnostic cap

- A `<![CDATA[` section is recognised from `HtmlLexer::diagnostic_count`,
  not from the stored diagnostics, which the lexer now caps at 4096.

