# HWEB13 — Historical Web profiles in Kotlin/JVM

This port implements HWEB00 `http-0.9` and `html-tags-1992` as an independent
Kotlin/JVM 21 library using the Kotlin standard library and JDK APIs, with no
additional runtime package dependencies. It does not include
the later HTML 2.0 paragraph slice from HWEB06. The package is
`code/packages/kotlin/historical-web`, namespace
`com.codingadventures.historicalwebkt`, and Gradle coordinates
`com.codingadventures:historical-web-kt:0.1.0`. The distinct namespace and
artifact name allow this JVM implementation to coexist with the Java port.

## API, diagnostics, and ownership

The HTTP object uses explicit JVM byte arrays and does not retain them:

```kotlin
object Http09 {
    fun encodeRequest(address: ByteArray): ByteArray
    fun parseRequest(request: ByteArray): ByteArray
    fun decodeResponse(body: ByteArray): String
}

object HtmlTags1992 {
    fun parse(source: String): HtmlDocument
}
```

The caller keeps input arrays stable during each synchronous call. Null arrays
or source strings raise `NullPointerException`. Successful request and address
outputs are fresh arrays. Request output size uses `Math.addExact` before
allocation; integer overflow raises `ArithmeticException`, separate from
malformed input. Signed Kotlin `Byte` values are widened as unsigned octets
before ASCII checks.

`HistoricalWebException` extends `IllegalArgumentException` and exposes
`kind: HistoricalWebErrorKind` and nullable `offset: Int?`. HTTP offsets count
bytes. Invalid HTML Unicode offsets count UTF-16 code units. Kinds are
`INVALID_ADDRESS`, `INVALID_REQUEST`, `INVALID_RESPONSE`, and `INVALID_UNICODE`.
An empty encoded address has no offset. Request validation checks `GET ` first:
a mismatch reports the first different byte; a short prefix reports input
length. With the prefix valid, missing final LF reports input length. With
framing present, an empty address reports byte 4 and an invalid address byte
reports its first index. A non-ASCII response reports its first byte above
`0x7f`. An unpaired high or low surrogate reports that code-unit index,
including a high surrogate at EOF.

HTTP encoding accepts nonempty printable ASCII address bytes `0x21..0x7e` and
emits `GET SP address CRLF`. Parsing accepts exactly one request terminated by
CRLF or LF and returns a copy of the address. Response decoding accepts ASCII
and preserves bytes as text; an empty body yields the empty string.

HTML input is UTF-16 text. Valid Unicode scalar sequences, including NUL, are
accepted; unpaired surrogates raise `INVALID_UNICODE`. `HtmlDocument` contains
immutable data records in flat parent/first-child/next-sibling index order, so
deep documents do not build or destroy a recursive tree. Kotlin's `List` is a
read-only interface, not an immutable snapshot, so the document copies each
arena and wraps it with `java.util.Collections.unmodifiableList`. Neither the
backing arrays nor mutable list aliases are returned. `firstRoot` is 0 or -1,
and count properties plus `nodeAt`/`attributeAt` expose indexed access.
Out-of-range access throws `IndexOutOfBoundsException`. No recognized
attributes means index -1 and count 0. `HtmlAttribute.value == null` means
valueless; `""` means an explicitly empty value.

## HTML Tags 1992 behavior

`HtmlTags1992.parse` matches the Python HWEB00 reference: CRLF becomes LF,
adjacent text coalesces, tag/attribute names use ASCII-only folding, and only
`&lt;`, `&gt;`, and `&amp;` decode once in normal text and anchor values. Tag
whitespace is ASCII space, tab, LF, CR, and form feed. Anchor values can be
single-quoted, double-quoted, or unquoted. The first recognized `name`, `href`,
or `type` attribute wins; malformed attribute sequences keep earlier
recognized attributes.

Containers include title, address, anchor, headings, lists, and glossaries.
Paragraph and `isindex` are empty markers. New headings imply the previous
heading's end. A new `li` closes the newest `li` newer than the newest open
`ul`, `menu`, or `dir`; without a list boundary it closes the newest orphan
`li`. A new `dt`/`dd` closes the newest entry newer than the newest `dl`, or
the newest orphan entry when no `dl` is open. Matching end tags close through
the nearest matching element; unmatched ends are ignored and open scopes
remain at EOF. `xmp`/`listing` consume literal text up to their exact
ASCII-case-insensitive end tag; `plaintext` consumes through EOF. Comments
disappear, unknown well-formed tags are skipped, and malformed `<` remains
text. HWEB00 is the complete shared profile contract.

The parser does not render, resolve URLs, process DTDs or external entities,
fetch resources, or access network and filesystem services. The archive's
omitted ends and case-insensitive names contrast with XML's explicit,
case-sensitive tag matching and the repository's modern WHATWG-oriented
builder.
