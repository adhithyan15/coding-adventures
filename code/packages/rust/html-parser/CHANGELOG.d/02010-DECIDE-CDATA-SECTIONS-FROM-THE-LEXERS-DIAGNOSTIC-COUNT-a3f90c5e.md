- A `<![CDATA[` section is now recognised from the lexer's
  `diagnostic_count`, not from its stored diagnostics, which are capped. This
  also stops every such comment rescanning all diagnostics, which was
  quadratic in the number of comments (#23698).
