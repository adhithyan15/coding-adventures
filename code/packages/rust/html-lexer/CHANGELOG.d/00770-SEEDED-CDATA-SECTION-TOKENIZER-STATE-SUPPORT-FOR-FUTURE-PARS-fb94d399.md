- Seeded CDATA section tokenizer-state support for future parser-controlled
  foreign-content tokenization, keeping markup and character references literal
  until the `]]>` delimiter returns the lexer to data state.
