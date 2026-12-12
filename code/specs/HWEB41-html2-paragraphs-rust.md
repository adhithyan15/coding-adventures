# HWEB41 — Rust HTML 2.0 paragraph slice (1995)

This profile ports the bounded vocabulary of
[HWEB06](HWEB06-html2-paragraph-slice.md) to the Rust historical-web crate.
Its identifier is `html2-paragraphs-1995-rust`, and its public entry point is:

```rust
parse_html2_paragraphs_1995(source: &str) -> Result<HtmlDocument, Html2ParagraphsError>
```

The result uses the crate's existing flat arena: `HtmlDocument.nodes` stores
`HtmlNode` values, element child vectors and `HtmlDocument.roots` store stable
node indices, and `HtmlDocument::node` provides indexed lookup. Elements have
lowercase `p` or `h1` tags, no attributes, and only text children. Text nodes
contain normalized and decoded text. `Html2ParagraphsError::InvalidMarkup`
reports malformed or unsupported profile input. The existing
`HtmlParseError::InvalidTreeState` continues to represent impossible arena
invariants. Parsing either returns a complete document or an error; it does
not expose a partial tree.

## Input and scanner

Rust `&str` supplies valid Unicode input. The parser first applies the HWEB06
source convention that each contiguous CRLF becomes LF, then scans the
normalized UTF-8 bytes with a forward-only cursor. It recognizes only the
complete tags `<P>`, `</P>`, `<H1>`, and `</H1>`, with ASCII case-insensitive
letters. Whitespace, attributes, self-closing forms, comments, declarations,
inline elements, malformed tag candidates, and every other markup form are
unsupported and produce `InvalidMarkup`.

Outside an element, ASCII space, tab, LF, CR, and form feed are accepted and
discarded. Other outside text is invalid. Text inside an element is retained
in order without trimming or whitespace collapsing. The archived `&lt;`,
`&gt;`, and `&amp;` references decode once; unknown references remain literal.
Decoded characters stay text and are never re-tokenized as markup. The parser
is iterative and builds the result in the existing flat arena, so nesting
depth does not induce recursive parsing or recursive document ownership.

## Element transitions

`<P>` creates a new `p` element, including when it is empty. A paragraph closes
on `</P>`, a following `<P>`, a following `<H1>`, or EOF. `</P>` without an
open paragraph is invalid. H1 requires an explicit `</H1>` and may be empty.
An H1 cannot nest, contain a paragraph, or be implicitly closed at EOF. An
unmatched `</H1>` is invalid. The profile rejects any nested or other element
markup instead of implementing the full HTML 2.0 DTD.

The syntax and text rules match the HWEB06 Python profile. This port does not
change `parse_html_tags_1992`, HWEB00 behavior, or the shared HWEB06 canonical
fixture. It does not implement other HTML 2.0 elements, general SGML
minimization, rendering, or modern WHATWG HTML parsing.

## Historical source

RFC 1866 §5.5.1 permits omission of a paragraph end tag, and §9.1 declares
`P` as `<!ELEMENT P - O (%text)*>`. The §9.1 heading declaration requires
both tags, including for H1. This slice preserves that distinction while
narrowing content to plain text. See [RFC 1866](https://www.rfc-editor.org/rfc/rfc1866).
