# HWEB22 — HTML 2.0 paragraph slice in Go

This package adds a Go port of HWEB06's `html2-paragraphs-1995` profile to
`go/historical-web`. It is separate from HWEB02's `html-tags-1992` parser and
does not change that parser or the `http-0.9` profile.

## Public API and results

```go
func ParseHTML2Paragraphs1995(source string) ([]Node, error)

type HTML2ParagraphsErrorKind string

const (
    HTML2UnsupportedMarkup       HTML2ParagraphsErrorKind = "unsupported markup"
    HTML2TextOutsideElement      HTML2ParagraphsErrorKind = "text outside P or H1"
    HTML2UnmatchedEndTag         HTML2ParagraphsErrorKind = "unmatched end tag"
    HTML2ParagraphInsideHeading  HTML2ParagraphsErrorKind = "P cannot start inside H1"
    HTML2NestedHeading           HTML2ParagraphsErrorKind = "H1 elements cannot nest"
    HTML2UnclosedHeading         HTML2ParagraphsErrorKind = "H1 requires an explicit closing tag"
)

type HTML2ParagraphsError struct {
    Kind   HTML2ParagraphsErrorKind
    Offset int
}
```

The result is an ordered `[]Node` containing `Element` values whose tags are
`p` or `h1`, whose `Attributes` maps are empty, and whose children are
`TextNode` values only. Whitespace outside elements is discarded. Empty
paragraphs and headings are retained. A successful empty input returns an
empty result. On every parse error the function returns a nil result and a
non-nil `*HTML2ParagraphsError`; no partial tree escapes.

The exported error `Offset` is a zero-based byte index into the original Go
string. Unsupported markup points at its opening `<`; disallowed outside text
points at the first byte that is not an allowed ASCII separator; invalid end
tags and invalid start-tag transitions point at that tag's `<`. An unclosed
H1 points at `len(source)`. The error `Kind` identifies those six cases above.
There is no Unicode validation: Go strings are byte sequences, so content bytes
are preserved. For valid UTF-8 sources, output text agrees with HWEB06's Python
string content after its documented CRLF and archived-entity transformations.

## Recognized source

Only four simple tags are recognized: `<P>`, `</P>`, `<H1>`, and `</H1>`, with
ASCII case-insensitive letters. No whitespace, attributes, declarations,
comments, self-closing syntax, or other markup is accepted. Every other `<`
construct, including an incomplete candidate, returns
`HTML2UnsupportedMarkup` rather than being guessed at or discarded.

Outside an element, only ASCII space, tab, LF, CR, and form feed are allowed.
That separator whitespace is discarded. Any other byte outside `P` or `H1`
returns `HTML2TextOutsideElement`. Inside an element, text remains in source
order and is not trimmed or collapsed. CRLF becomes LF in returned text; bare
CR remains CR. The parser scans original bytes because none of the four fixed
tag spellings contains a line break, so this produces the same accepted tag
stream as whole-source CRLF normalization while keeping diagnostics in original
byte coordinates.

The archived `&lt;`, `&gt;`, and `&amp;` references decode once in text. Unknown
references remain literal, and decoded `<` bytes are text rather than markup.
The decoder preserves all other bytes, including valid UTF-8 sequences.

## Paragraph and heading transitions

`P` requires a start tag and has an optional end tag. An open paragraph closes
on `</P>`, the next `<P>`, the next `<H1>`, or EOF. A new `<P>` always creates a
new element, including when the preceding paragraph is empty. An unmatched
`</P>` is an error. Starting H1 while P is open closes P because the RFC 1866
section 9.1 DTD excludes headings from P's `%text` content model.

`H1` requires both start and end tags. It may be empty, but EOF with H1 open is
an error. P cannot start inside H1; H1 cannot nest; and an unmatched `</H1>` is
an error. A small typed transition helper is called by the parser for each
accepted tag and for EOF, keeping the active mode limited to outside, P, or
H1. Tree construction is atomic if a transition fails.

The scan is iterative and linear in source bytes. It holds at most one active
block and uses fixed recognition for the four tags. Range checks compare tag
width with the remaining input before indexing; no index is formed by adding
an unchecked tag width. Returned text is built into detached strings and does
not retain the caller's source buffer. No general SGML/DTD processing,
rendering, network, filesystem, or modern HTML recovery is included.

RFC 1866 (November 1995), sections 4.2.1, 5.5.1, and 9.1, defines archived
entities, text-bearing paragraphs, and P's optional end tag. HWEB06 is the
language-neutral profile contract and Python reference.
