# HWEB19 — Historical Web profiles in Swift

This port independently implements HWEB00's `http-0.9` and `html-tags-1992`
profiles in pure Swift. It does not implement the later HTML 2.0 paragraph
slice. The package is `swift/historical-web`, with module `HistoricalWeb`.

## Public API

The module exports `HistoricalWebErrorKind`, `HistoricalWebError`,
`HtmlNodeKind`, `HtmlNode`, `HtmlAttribute`, `HtmlDocument`,
`encodeHttp09Request`, `parseHttp09Request`, `decodeHttp09Response`,
`parseHtmlTags1992`, and total indexed accessors `node(at:)` and
`attribute(at:)` on `HtmlDocument`.

```swift
enum HistoricalWebErrorKind { case invalidAddress, invalidRequest, invalidResponse }
struct HistoricalWebError { let kind: HistoricalWebErrorKind; let offset: Int? }
enum HtmlNodeKind { case text, element }
struct HtmlNode {
  let kind: HtmlNodeKind
  let parentIndex, firstChildIndex, nextSiblingIndex: Int
  let tag, text: String?
  let firstAttributeIndex, attributeCount: Int
}
struct HtmlAttribute { let name: String; let value: String? }
struct HtmlDocument {
  let nodes: [HtmlNode]; let attributes: [HtmlAttribute]
  let rootCount, firstRoot: Int
  func node(at index: Int) -> HtmlNode?
  func attribute(at index: Int) -> HtmlAttribute?
}
func encodeHttp09Request(_ address: [UInt8]) throws -> [UInt8]
func parseHttp09Request(_ wire: [UInt8]) throws -> [UInt8]
func decodeHttp09Response(_ body: [UInt8]) throws -> String
func parseHtmlTags1992(_ input: String) -> HtmlDocument
```

HTTP interfaces operate on octets, not signed character types. Encoding accepts
a nonempty printable ASCII address (`0x21...0x7e`) and emits exactly `GET`
plus space, the address, and CRLF. Parsing accepts one such request line with
LF or CRLF and returns the address verbatim. Response decoding accepts ASCII
octets, preserving every accepted character and line ending. HTTP errors
carry the first zero-based offset in the original input bytes where applicable.
An empty encoded address has no offset. Request parsing checks its prefix first,
then its final LF, nonempty address, and address octets in that order.

Swift `String` contains valid Unicode scalar values; isolated surrogate code
points cannot be supplied through this API, so HTML parsing has no reachable
Unicode-validation error. It performs CRLF-to-LF normalization only. HTML
scanner positions and any future validation offsets are zero-based Unicode
scalar positions in the original input. No other Unicode normalization is
performed. Swift string equality can treat canonically equivalent strings as
equal; preservation requirements are defined over the stored Unicode scalar
sequence.

`HtmlDocument` is a value snapshot with immutable node and attribute arrays.
Its accessors return `nil` for every negative or out-of-range index. Links and
indexes are zero-based; absent links use -1. Roots form a sibling chain in
source order. A nil attribute value means valueless; an empty string means an
explicitly empty value. Values returned from HTTP byte operations and stored
HTML fields do not retain parser scratch buffers or mutable caller-owned
storage.

## HTML Tags 1992 behavior

The parser matches HWEB00. Adjacent text in one parent coalesces. Tag and
attribute names use ASCII-only case folding, and tag whitespace is ASCII
space, tab, LF, CR, or form feed. Anchors accept single-quoted, double-quoted,
unquoted, and valueless recognized attributes; the first `name`, `href`, or
`type` wins. Archived `&lt;`, `&gt;`, and `&amp;` references decode once in
text and anchor values; other references remain literal. Earlier recognized
attributes survive a malformed later attribute sequence.

Containers, implied list and glossary item closure, heading closure, empty
`p` and `isindex`, comments, unknown tags, malformed `<`, matched end tags,
and `xmp`, `listing`, and `plaintext` raw-text behavior follow HWEB00. The
scanner uses indexed input and indexed open scopes; arena construction and
text accumulation must not repeatedly copy growing prefixes. The flat snapshot
does not recursively own a tree, so input nesting does not induce recursive
traversal. The package is pure: no I/O, networking, URL resolution, DTD or
external entity processing, rendering, or cross-language calls.
