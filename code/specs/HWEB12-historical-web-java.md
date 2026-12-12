# HWEB12 — Historical Web profiles in Java 21

This port implements HWEB00 `http-0.9` and `html-tags-1992` using only Java 21
and the standard library. It does not implement the later HTML 2.0 paragraph
slice from HWEB06. The package is `code/packages/java/historical-web`, the Java
package is `com.codingadventures.historicalweb`, and the Gradle coordinates are
`com.codingadventures:historical-web:0.1.0`.

## API, diagnostics, and ownership

HTTP operations consume explicit byte arrays and never retain the caller's
array:

```java
public final class Http09 {
    public static byte[] encodeRequest(byte[] address);
    public static byte[] parseRequest(byte[] request);
    public static String decodeResponse(byte[] body);
}

public final class HtmlTags1992 {
    public static HtmlDocument parse(String source);
}
```

The caller must keep each input array stable for the duration of a call. Null
array/string arguments raise `NullPointerException`. Successful request and
address outputs are fresh arrays; response output is an immutable string, and
HTML output is an immutable `HtmlDocument` containing immutable strings and
records. Request output length uses `Math.addExact` before allocating, so an
integer overflow raises `ArithmeticException`, distinct from malformed input.

`HistoricalWebException` extends `IllegalArgumentException` and exposes
`HistoricalWebErrorKind kind()` plus `OptionalInt offset()`. HTTP offsets count
bytes; invalid HTML Unicode offsets count UTF-16 code units. Kinds are
`INVALID_ADDRESS`, `INVALID_REQUEST`, `INVALID_RESPONSE`, and `INVALID_UNICODE`.
Empty encoded address has no offset. Request validation checks the exact `GET `
prefix first: mismatch reports the first differing byte and a short prefix
reports input length. Once the prefix is valid, missing final LF reports input
length; with framing present, an empty address reports byte 4 and a bad address
byte reports its first position. Response decoding reports the first byte
above `0x7f`. An unpaired high or low surrogate reports its UTF-16 code-unit
index, including a high surrogate at EOF.

HTTP encoding accepts a nonempty address of printable ASCII bytes `0x21..0x7e`
and emits `GET SP address CRLF`. Parsing accepts only one request terminated
by CRLF or LF and returns its address bytes. The response decoder accepts
ASCII and preserves all bytes as text; an empty body returns the empty string.

HTML input is a Java UTF-16 string. Valid Unicode scalar sequences, including
NUL, are accepted. Unpaired surrogates raise `INVALID_UNICODE`; null source
raises `NullPointerException`. `HtmlDocument` owns immutable lists of flat
`HtmlNode` and `HtmlAttribute` records. Record fields are immutable, and lists
are copied into unmodifiable storage; no writable arrays or collection views
escape. Parent, first-child, and next-sibling links are integer indexes, so
deep markup does not produce recursive tree ownership. `nodes()` and
`attributes()` expose the ordered arena lists; `firstRoot()` returns index 0 or
`-1`, and `rootCount()`, `nodeCount()`, and `attributeCount()` expose counts.
`nodeAt()` and `attributeAt()` throw `IndexOutOfBoundsException` for invalid
indexes. An element with no recognized attributes has
`firstAttributeIndex() == -1` and `attributeCount() == 0`. A null recognized
attribute value means valueless, while `""` is explicitly empty.

## HTML Tags 1992 behavior

`HtmlTags1992.parse` follows the Python HWEB00 reference. It normalizes CRLF to
LF, coalesces adjacent text within a parent, applies ASCII-only folding to
names, and decodes `&lt;`, `&gt;`, and `&amp;` once in ordinary text and anchor
values. Tag whitespace is ASCII space, tab, LF, CR, and form feed. Anchors
accept single-quoted, double-quoted, and unquoted values. The first recognized
`name`, `href`, or `type` attribute wins; malformed attribute sequences retain
earlier recognized values.

Containers include titles, addresses, anchors, headings, lists, and glossaries.
Paragraph and `isindex` create empty markers. A new heading closes the newest
open heading. A new `li` closes the newest `li` newer than the newest `ul`,
`menu`, or `dir`; when no list boundary is open, it closes the newest orphan
`li`. A new `dt`/`dd` closes the newest entry newer than the newest `dl`, or
the newest orphan when no `dl` is open. A matching explicit end closes through
the nearest same-name element; unmatched ends are ignored and open scopes
remain until EOF. `xmp` and `listing` preserve literal text through their exact
ASCII-case-insensitive end tag. `plaintext` preserves text through EOF.
Comments disappear, unknown well-formed tags are skipped, and malformed `<`
candidates remain text. HWEB00 defines the complete shared profile.

This is a teaching model of archived markup, not a modern browser parser. It
does no rendering, DTD or entity-declaration processing, URL resolution,
network or filesystem I/O, or external-resource lookup. Its omitted end tags
and case-insensitive names make a useful contrast with XML's explicit,
case-sensitive tags and the repository's modern WHATWG-oriented tree builder.
