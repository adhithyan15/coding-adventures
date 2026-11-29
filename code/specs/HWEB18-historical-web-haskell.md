# HWEB18 — Historical Web profiles in Haskell

This port independently implements HWEB00's `http-0.9` and
`html-tags-1992` profiles in pure Haskell. It does not implement the later
HTML 2.0 paragraph slice. The library package is `haskell/historical-web`,
with exposed module `HistoricalWeb`. It has no runtime authority or I/O and
no cross-language calls.

## Public API

The module exports `HistoricalWebErrorKind(..)`, `HistoricalWebError(..)`,
`HtmlNodeKind(..)`, `HtmlNode(..)`, `HtmlAttribute(..)`, `HtmlDocument(..)`,
`encodeHttp09Request`, `parseHttp09Request`, `decodeHttp09Response`,
`parseHtmlTags1992`, `nodeAt`, and `attributeAt`. The profile identifiers are
exactly `http-0.9` and `html-tags-1992`, independently versioned as defined
in HWEB00.

```haskell
data HistoricalWebErrorKind
  = InvalidAddress | InvalidRequest | InvalidResponse | InvalidUnicode

data HistoricalWebError = HistoricalWebError
  { errorKind :: HistoricalWebErrorKind
  , errorOffset :: Maybe Int
  } deriving (Eq, Show)

data HtmlNodeKind = HtmlText | HtmlElement
  deriving (Eq, Show)

data HtmlNode = HtmlNode
  { nodeKind :: HtmlNodeKind
  , parentIndex :: Int
  , firstChildIndex :: Int
  , nextSiblingIndex :: Int
  , nodeTag :: Maybe String
  , nodeText :: Maybe String
  , firstAttributeIndex :: Int
  , nodeAttributeCount :: Int
  } deriving (Eq, Show)

data HtmlAttribute = HtmlAttribute
  { attributeName :: String
  , attributeValue :: Maybe String
  } deriving (Eq, Show)

data HtmlDocument = HtmlDocument
  { documentNodes :: Array Int HtmlNode
  , documentAttributes :: Array Int HtmlAttribute
  , rootCount :: Int
  , firstRoot :: Int
  } deriving (Eq, Show)

encodeHttp09Request :: ByteString -> Either HistoricalWebError ByteString
parseHttp09Request :: ByteString -> Either HistoricalWebError ByteString
decodeHttp09Response :: ByteString -> Either HistoricalWebError String
parseHtmlTags1992 :: String -> Either HistoricalWebError HtmlDocument
nodeAt :: HtmlDocument -> Int -> Maybe HtmlNode
attributeAt :: HtmlDocument -> Int -> Maybe HtmlAttribute
```

HTTP functions operate on strict `ByteString` octets. Evaluating a successful
HTTP call to its outer `Right` constructor forces the copied byte-string
payload before constructing `Right`; returned bytes do not retain a slice of the
caller's backing buffer. Response decoding fully forces its returned `String`
before constructing `Right`. Encoding accepts a nonempty address of printable
ASCII octets `0x21..0x7e` and emits exactly
`GET SP address CRLF`. Parsing accepts exactly one `GET SP address` line
terminated by LF or CRLF and returns its address verbatim. Response decoding
accepts ASCII octets and preserves every accepted character and line ending;
an empty body decodes to empty text. A byte offset is zero-based in the
original supplied bytes. Empty encoded address has no offset. Request parsing
checks the `GET ` prefix first; the first differing byte or, for a short
prefix, input length is reported. Once the prefix is valid, a missing final
LF reports input length, an empty address reports byte 4, and invalid address
bytes report their first request offset. Non-ASCII response bytes report
their first offset above `0x7f`.

HTML input is a Haskell `String`; every `Char` is checked as a Unicode scalar
before any normalization. A surrogate code point in `0xd800..0xdfff` returns
`InvalidUnicode` with its zero-based Haskell `Char` index. This check precedes
CRLF-to-LF conversion. Valid scalar values, including NUL and U+10FFFF, are
accepted. The returned document is a strict, immutable flat ordered arena:
`documentNodes` and `documentAttributes` are immutable boxed arrays from the
GHC boot `array` package, indexed by `Int`. The exported helpers `nodeAt` and
`attributeAt` are total and return `Nothing` for every negative or out-of-range
index. Evaluating a successful HTML
call to its outer `Right` constructor forces every node and attribute array
element and every stored text, tag, and attribute string, so no lazy payload
retains the parser state or source array. The module exports these
helpers alongside the six public types and four profile functions listed above.
Node and attribute links are zero-based; absent links use -1. Roots
form a sibling chain in the same order as source. `Nothing` attribute values
mean valueless attributes and `Just ""` means explicitly empty values.

## HTML Tags 1992 behavior

`parseHtmlTags1992` implements HWEB00 exactly: CRLF becomes LF, adjacent text
coalesces, and tag and attribute names use ASCII-only case folding. Tag
whitespace is ASCII space, tab, LF, CR, or form feed. Anchors accept
single-quoted, double-quoted, and unquoted values, retain previously parsed
recognized attributes after a malformed attribute sequence, and keep the
first `name`, `href`, or `type`. Archived `&lt;`, `&gt;`, and `&amp;` references
decode once in regular text and anchor values; other references stay literal.

Containers, implicit list and glossary item closure, heading closure, empty
`p` and `isindex`, comment removal, unknown-tag skipping, malformed `<`
retention, matched end-tag stack behavior, and `xmp`, `listing`, and
`plaintext` raw-text behavior follow HWEB00. HWEB00 is the normative source for
all underspecified recovery details.

The scanner traverses characters in a bounded number of passes, and each open
element is pushed and popped once; nearest-open scope indexes avoid scanning
all open frames for each token. Arena appends and parent-link updates use
`Data.Sequence` and `IntMap`, so structural construction is worst-case
O(n log n) in the number of nodes. Scanner and close operations use tail
recursion compiled by the pinned GHC toolchain; constant stack use across
compilers is not promised. The implementation does not recursively freeze or
traverse the input-derived tree, or concatenate output strings repeatedly.
The library performs no I/O, URL resolution, network access, DTD processing,
external entity access, or rendering.
