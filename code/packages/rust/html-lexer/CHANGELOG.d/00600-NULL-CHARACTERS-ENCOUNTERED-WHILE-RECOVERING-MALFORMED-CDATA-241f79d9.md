- NULL characters encountered while recovering malformed `<![CDATA` openers now
  report `unexpected-null-character` and append U+FFFD before continuing as
  bogus comments.
