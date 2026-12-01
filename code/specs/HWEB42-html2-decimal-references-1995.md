# HWEB42 — HTML 2.0 decimal character references (1995)

This profile adds one historical text transformation to the Python
`historical_web` package. Its identifier is
`html2-decimal-references-1995` and its public entry point is:

```python
decode_html2_decimal_references_1995(source: str) -> str
```

The argument must have exact built-in type `str`; other values, including
subclasses, raise `TypeError`. The function returns a string. Recognized
numeric references are decoded in one forward pass. It is a text transform,
not an HTML parser, and does not tokenize markup or normalize line endings.

## Reference recognition

Only the raw two-character prefix `&#` followed immediately by one or more
ASCII digits `0` through `9` begins a numeric reference. The maximal digit run
is its decimal value. Leading zeroes are allowed without a fixed digit-count
limit. The implementation checks the value against 255 before each
multiply-and-add, so very long runs cannot overflow an integer or rely on
Python's integer-string conversion limit.

A semicolon immediately after the digit run is consumed when present. Without
that semicolon, the reference ends only at end of input or before a character
outside the ASCII SGML name-continuation set `[A-Za-z0-9.-]`. A recognized
decimal reference with an ambiguous missing semicolon is invalid and raises
`ValueError`.

Text that does not start a recognized numeric reference is copied unchanged.
This includes named references such as `&amp;`, hexadecimal-looking text such
as `&#x41;`, a bare `&#`, and ordinary ampersands. Raw markup, Unicode text,
CRLF, LF, and every other non-reference character are preserved exactly.

## HTML document character set

RFC 1866 §13 defines the HTML document character positions through the SGML
declaration in §9.5. Values 9, 10, 13, 32 through 126, and 160 through 255
are assigned. Values 0 through 8, 11 through 12, 14 through 31, and 127
through 159 are unused. Values above 255 are outside this document character
set. A recognized decimal reference to an unused or out-of-range value raises
`ValueError`.

Successful references map to the character at that document position. The
decoder emits the character directly into its output and never scans emitted
characters again. For example, `&#38;#60;` produces the literal text `&#60;`,
not `<`.

## Historical boundaries

RFC 1866 §3.2.1 describes numeric character references, gives `&#60;` as a
less-than example, and explains the conditional semicolon rule. Section 9.5
declares the SGML name characters used for reference termination. Section 13
assigns the document character positions listed above. This profile handles
decimal numeric references only. It does not resolve named entity declarations
or decode the archived HWEB00 names `&lt;`, `&gt;`, and `&amp;`.

The repository's [XML parser](XML01-xml-parser.md) is a distinct grammar. It
requires semicolons and supports both decimal and hexadecimal Unicode
character references. HWEB42 intentionally remains limited to RFC 1866's
1995 HTML document character set and SGML reference termination.

See [RFC 1866](https://www.rfc-editor.org/rfc/rfc1866), sections 3.2.1, 9.5,
and 13.
