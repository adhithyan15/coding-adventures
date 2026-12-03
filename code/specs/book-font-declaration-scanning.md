# Books: bounded font-declaration scanning

Issue: #20430. Both the font loader and glyph wrapper measurement must use one
forward-only scanner for static `newfontfamily` declarations. This replaces the
loader's ambiguous regex and the glyph helper's repeated suffix searches.

## Accepted static form

Read a `newfontfamily` control word, optional whitespace/comments, a bare
font-family control sequence, an optional bracketed options argument, and a
braced static font name. Preserve the declared family and trimmed font name.
Support whitespace/comments between arguments and grouped braces within options.
Comments and escaped control symbols must not create declarations. Existing
wrapper recognition remains unchanged. A referenced font without measured
coverage stays explicitly unmeasured in the glyph report and cannot print the
healthy "every character renders" message.

The scanner is not a TeX evaluator. Unsupported declaration shapes, missing
arguments, unterminated options/names, and another family declaration inside
an unfinished argument produce a bounded diagnostic with its source offset.
They must not disappear into an empty, apparently clean font inventory.

## Work bound

The cursor advances monotonically. No failure may restart an option/name scan
at each declaration head or repeat a search over the same unbounded suffix.
Command comparisons, whitespace/comment handling and delimiter inspection must
have total work proportional to input length, including repeated malformed
heads and many heads sharing a distant closing delimiter. Avoid recursive
parsing of author-controlled nesting.

An optional internal inspection observer lets tests count actual character
inspections without elapsed-time assumptions. Exercise the scanner through
both production callers and retain the existing hostile input sizes. Valid
input and malformed refusal both have deterministic linear inspection bounds.

## Compatibility and acceptance

- Preserve all 23 registered books' font-family and wrapper inventories.
- Preserve their actual missing-glyph observations, including unmeasured fonts.
- Cover valid options, comments, both wrapper forms, missing closing brackets
  and braces, long whitespace, nested malformed heads, and distant delimiters.
- Keep working invalid/valid controls: a parser that refuses every declaration
  must fail the tests. A parser that ignores malformed declarations must also
  fail. Do not remove hostile cases or replace them with a larger time budget.
- Share the same implementation between `loadBookFonts` and `scriptWrappers`.

This is host-side parsing/availability work. It does not establish the native
PDF-reader isolation tracked separately by #20405.
