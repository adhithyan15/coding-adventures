# Historical Web (Java 21)

A standard-library-only Java 21 library for CERN's 1991 HTTP/0.9 wire profile
and the archived HTML Tags vocabulary dated November 3, 1992. The codecs and
parser work in memory and have no network, filesystem, or rendering behavior.

## Example

```java
import com.codingadventures.historicalweb.HtmlDocument;
import com.codingadventures.historicalweb.HtmlNode;
import com.codingadventures.historicalweb.HtmlTags1992;
import com.codingadventures.historicalweb.Http09;
import java.nio.charset.StandardCharsets;

byte[] request = Http09.encodeRequest("/index.html".getBytes(StandardCharsets.US_ASCII));
byte[] address = Http09.parseRequest(request);
String response = Http09.decodeResponse("<TITLE>Hello</TITLE>".getBytes(StandardCharsets.US_ASCII));

HtmlDocument page = HtmlTags1992.parse("<TITLE>Early &amp; Web</TITLE>");
HtmlNode title = page.nodeAt(page.firstRoot());
System.out.println(title.tag()); // title
```

HTTP APIs use byte arrays so address validation and CRLF framing are explicit.
The caller must not mutate an input array during a call. Returned arrays are
fresh copies. `HistoricalWebException` includes a stable error kind and an
optional offset: byte index for HTTP input, UTF-16 code-unit index for
unpaired-surrogate errors.

## Archived HTML profile

The November 1992 source is a list of element and entity names, not a complete
HTML grammar or a modern browser recovery algorithm. This implementation
recognizes the HWEB00 containers, lists and glossaries, paragraph/index
markers, anchor attributes, comments, and literal text modes. It reproduces
the profile's implied heading/list/glossary ends, raw-text behavior, small
entity set, malformed-tag recovery, and ASCII-only name folding.

The result is an immutable flat arena. Each node links to its parent, first
child, and next sibling by index; a document with deep nesting has no recursive
object ownership. `List.copyOf` protects the public ordered node and attribute
lists from mutation. A null anchor value means the recognized attribute was
valueless; an empty string means it was explicitly empty.

This is a historical teaching model, not a renderer, URL resolver, declaration
or DTD processor, external entity loader, or current WHATWG parser. Compare the
archive's omitted tags and case-insensitive names with XML's explicit,
case-sensitive matching tags and the repository's current WHATWG-oriented
builder.

See [HWEB00](../../../specs/HWEB00-historical-web.md) and
[HWEB12](../../../specs/HWEB12-historical-web-java.md) for full semantics and
API details. Also see the repository [XML parser](../../../specs/XML01-xml-parser.md)
and [WHATWG-oriented tree builder](../../../specs/BR03-html-tree-builder.md).
