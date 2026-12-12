# HWEB17 — Historical Web profiles in Dart

This port independently implements HWEB00's `http-0.9` and `html-tags-1992`
profiles in pure Dart 3.12. It does not include the later HTML 2.0 paragraph
slice. The publishable package is `dart/historical-web`, its import library is
`package:historical_web/historical_web.dart`, and it has no runtime
dependencies.

## Public API and errors

The package exports:

```dart
Uint8List encodeHttp09Request(Uint8List address);
Uint8List parseHttp09Request(Uint8List wire);
String decodeHttp09Response(Uint8List body);
HtmlDocument parseHtmlTags1992(String source);
```

HTTP inputs and outputs are byte arrays. Calls synchronously snapshot input
octets before validation; returned bytes are detached copies. The caller's
arrays are never retained or changed. Encoding accepts a nonempty address of
printable ASCII octets `0x21..0x7e` and emits exactly `GET SP address CRLF`.
Parsing accepts exactly one `GET SP address` request line ending in LF or
CRLF and returns a copy of its address. Response decoding accepts ASCII
octets and returns a string with the same ASCII characters and line endings.
Empty addresses and invalid
octets raise `HistoricalWebException` with `HistoricalWebErrorKind` and an
optional zero-based byte `offset`.

An empty encoded address has no offset. Request validation checks the `GET `
prefix first: a mismatch reports its first differing byte, and a short prefix
reports the input length. Once the prefix is valid, missing final LF reports
the input length; an empty address reports byte 4; invalid address bytes
report their first request offset. Invalid response bytes report their first
octet above `0x7f`. Non-ASCII wire inputs are represented directly by octets,
so HTTP offsets always index the original supplied array.

HTML strings are validated as sequences of Unicode scalar values before
parsing. Dart strings are UTF-16; an isolated high or low surrogate raises
`invalidUnicode` at its zero-based UTF-16 code-unit index. A valid surrogate
pair advances the validator by two code units. Scalar values including NUL
are accepted.

`HtmlDocument` is an immutable flat arena. It exposes `nodeCount`,
`attributeCount`, `rootCount`, `firstRoot`, `nodeAt`, `attributeAt`, `nodes`,
and `attributes`. Each node carries `kind`, `parentIndex`, `firstChildIndex`,
`nextSiblingIndex`, `tag`, `text`, `firstAttributeIndex`, and `attributeCount`.
Each attribute carries `name` and nullable `value`; null denotes a valueless
attribute while the empty string denotes an explicitly empty value. Links and
indexes are zero-based, absent links and roots use -1, and invalid lookup
indexes return null. Public lists and records are immutable snapshots. Root
nodes form a `nextSiblingIndex` chain just like children of an element.

## HTML Tags 1992 behavior

Parsing matches HWEB00: CRLF becomes LF; adjacent text coalesces; tag and
attribute names use ASCII-only case folding; tag whitespace is ASCII space,
tab, LF, CR, or form feed. Anchors accept single-quoted, double-quoted, and
unquoted values. The first recognized `name`, `href`, or `type` wins. The
archived `&lt;`, `&gt;`, and `&amp;` references decode once in text and anchor
values; all other references remain literal. Malformed anchor attributes keep
earlier recognized attributes.

Containers include title, address, anchors, headings, lists, glossary terms
and definitions, `xmp`, and `listing`. New headings imply the previous open
heading's end. A new `li` closes the most recent item in the nearest list
scope, or the newest orphan item if there is no list. A new `dt` or `dd`
similarly closes an entry in the nearest glossary scope, or an orphan entry.
`p` and `isindex` are empty markers. A matching end tag closes through the
nearest open matching element; unmatched ends are ignored, and open scopes
remain at EOF. `xmp` and `listing` consume literal text up to their matching
ASCII-case-insensitive end tag; `plaintext` consumes through EOF. Comments
disappear, unknown well-formed tags are skipped, and malformed `<` remains
text. See HWEB00 for the complete profile definition.

The implementation uses indexed nearest-open scopes rather than repeatedly
searching the open stack, buffers adjacent text before coalescing, and builds
the final arena without recursive node ownership. It performs no I/O, network
access, DTD processing, external entity access, or URL resolution. There are
no runtime package dependencies or cross-language calls.
