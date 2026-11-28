# Historical Web profiles (Kotlin/JVM)

This package implements two small, in-memory slices of the early Web: CERN's
1991 HTTP/0.9 request/response conventions and the archived November 1992 HTML
Tags vocabulary. It does not fetch, render, or resolve anything.

## Why these profiles

HTTP/0.9 has a request line with no version or headers. HTML Tags 1992 is an
SGML-era vocabulary with implied ends, case-insensitive names, and raw-text
elements. Those rules are useful to compare with the repository's XML parser,
which requires explicit and case-sensitive matching, and with current
WHATWG-oriented HTML builders, which model a much larger living standard.

The 1992 document is an archived draft-era profile, not a substitute for the
later HTML 2.0 specification. See `code/specs/HWEB00-historical-web-profiles.md`
and the Kotlin-specific contract in `code/specs/HWEB13-historical-web-kotlin.md`.

## Use

```kotlin
import com.codingadventures.historicalwebkt.HtmlTags1992
import com.codingadventures.historicalwebkt.Http09

val wire = Http09.encodeRequest("/index.html".toByteArray(Charsets.US_ASCII))
val address = Http09.parseRequest(wire)
val body = Http09.decodeResponse("Hello".toByteArray(Charsets.US_ASCII))
val document = HtmlTags1992.parse("<TITLE>Notes</TITLE><P>Hello")
```

HTTP APIs consume and return byte arrays. The HTML parser accepts valid
Unicode scalar text, normalizes CRLF to LF, and returns an immutable flat
arena whose parent, child, and sibling links are integer indexes. This keeps
both parsing and document ownership safe for deeply nested input.

Only three named references are decoded (`&lt;`, `&gt;`, and `&amp;`); the
parser is not a modern browser parser. Malformed `<` remains text, unknown
well-formed tags are skipped, and raw `XMP`, `LISTING`, and `PLAINTEXT` content
is preserved according to the archived profile.
